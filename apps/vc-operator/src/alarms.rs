//! The Alarms tab: the devices that need attention right now, which is
//! those in fault and gauges with no valid reading. A live view of the
//! snapshot; history and acknowledgement are Goal 6.

use eframe::egui::{Grid, RichText, Ui};
use vc_api::{DeviceCommand, DeviceId, IoDescription, Snapshot};
use vc_theme::Theme;

/// When each device was first seen in its current alarm, in cycles.
pub struct Alarms {
    since: Vec<Option<u64>>,
}

impl Alarms {
    pub fn new(devices: usize) -> Self {
        Alarms {
            since: vec![None; devices],
        }
    }

    /// Follow the snapshot. Called every frame, whichever tab is showing.
    pub fn update(&mut self, snapshot: &Snapshot) {
        for (since, status) in self.since.iter_mut().zip(&snapshot.devices) {
            match (status.is_alarm(), *since) {
                (true, None) => *since = Some(snapshot.cycle),
                (false, _) => *since = None,
                (true, Some(_)) => {}
            }
        }
    }

    /// Seconds of bus time `device` has been in alarm, as far as the
    /// screen has seen.
    fn seconds(&self, device: usize, snapshot: &Snapshot) -> f64 {
        let cycles = self
            .since
            .get(device)
            .copied()
            .flatten()
            .map_or(0, |since| snapshot.cycle.saturating_sub(since));
        cycles as f64 * snapshot.timing.nominal_period_ns as f64 / 1e9
    }

    /// Draw the list. Returns the device whose Reset was clicked.
    pub fn show(
        &self,
        ui: &mut Ui,
        description: &IoDescription,
        snapshot: &Snapshot,
        theme: &Theme,
    ) -> Option<(DeviceId, DeviceCommand)> {
        ui.heading("Alarms");
        ui.add_space(theme.space.s);
        if !snapshot.devices.iter().any(|d| d.is_alarm()) {
            ui.label("No alarms.");
            return None;
        }
        let mut clicked = None;
        Grid::new("alarms")
            .num_columns(5)
            .striped(true)
            .spacing([theme.space.l, theme.space.s])
            .show(ui, |ui| {
                for title in ["Device", "System", "Cause", "Time", ""] {
                    ui.label(RichText::new(title).strong());
                }
                ui.end_row();
                for (n, status) in snapshot.devices.iter().enumerate() {
                    let (true, Some(info), Ok(id)) = (
                        status.is_alarm(),
                        description.devices.get(n),
                        u16::try_from(n).map(DeviceId),
                    ) else {
                        continue;
                    };
                    let text = vc_panel::device_text(status);
                    ui.label(info.name.rsplit('.').next().unwrap_or(&info.name));
                    let system = description
                        .systems
                        .iter()
                        .find(|s| s.devices.contains(&id))
                        .map_or("", |s| s.title.as_str());
                    ui.label(system);
                    let cause = text.fault.unwrap_or_else(|| "No valid reading".to_owned());
                    ui.colored_label(theme.color.error.text, cause);
                    ui.label(format!("{:.1} s", self.seconds(n, snapshot)));
                    // Only a latched fault has a Reset; an invalid gauge
                    // leaves the list by itself.
                    if status.is_fault() {
                        if ui.button("Reset").clicked() {
                            clicked = Some((id, DeviceCommand::Reset));
                        }
                    } else {
                        ui.weak("Clears by itself");
                    }
                    ui.end_row();
                }
            });
        clicked
    }
}
