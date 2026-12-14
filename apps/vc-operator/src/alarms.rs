//! The Alarms tab: the devices that need attention right now, which is
//! those in fault, gauges with no valid reading, and devices an interlock
//! has moved or is kept from moving (Goal 8). A live view of the
//! snapshot; history and acknowledgement are the Alarms goal, a future
//! goal (D130).

use chrono::{DateTime, Local};
use eframe::egui::{Button, Grid, RichText, Ui};
use vc_api::{DeviceCommand, DeviceId, IoDescription, Snapshot};
use vc_theme::Theme;

/// When each device was first seen in its current alarm, by the clock of
/// the computer showing it.
pub struct Alarms {
    since: Vec<Option<DateTime<Local>>>,
    /// The same for its trips.
    tripped_since: Vec<Option<DateTime<Local>>>,
}

/// An interlock has moved device `n`, or is kept from it.
fn trip_shown(snapshot: &Snapshot, n: usize) -> bool {
    snapshot
        .interlocks
        .get(n)
        .is_some_and(|s| s.tripped != 0 || s.held != 0)
}

/// How many devices are listed.
pub fn count(snapshot: &Snapshot) -> usize {
    snapshot
        .devices
        .iter()
        .enumerate()
        .filter(|(n, d)| d.is_alarm() || trip_shown(snapshot, *n))
        .count()
}

fn follow(since: &mut Option<DateTime<Local>>, on: bool, now: DateTime<Local>) {
    match (on, *since) {
        (true, None) => *since = Some(now),
        (false, _) => *since = None,
        (true, Some(_)) => {}
    }
}

fn time_text(since: &[Option<DateTime<Local>>], device: usize) -> String {
    since
        .get(device)
        .copied()
        .flatten()
        .map_or_else(String::new, |t| t.format("%H:%M:%S").to_string())
}

impl Alarms {
    pub fn new(devices: usize) -> Self {
        Alarms {
            since: vec![None; devices],
            tripped_since: vec![None; devices],
        }
    }

    /// Follow the snapshot. Called every frame, whichever tab is showing.
    pub fn update(&mut self, snapshot: &Snapshot) {
        self.update_at(snapshot, Local::now());
    }

    /// [`update`](Self::update) with the time of day given.
    pub fn update_at(&mut self, snapshot: &Snapshot, now: DateTime<Local>) {
        for (since, status) in self.since.iter_mut().zip(&snapshot.devices) {
            follow(since, status.is_alarm(), now);
        }
        for (n, since) in self.tripped_since.iter_mut().enumerate() {
            follow(since, trip_shown(snapshot, n), now);
        }
    }

    /// When `device`'s alarm began, as the screen saw it: `14:03:27`.
    fn time_text(&self, device: usize) -> String {
        time_text(&self.since, device)
    }

    /// Draw the list. Returns the device whose Reset was clicked. `check`
    /// says why a device's Reset may not be sent now, if it may not.
    pub fn show(
        &self,
        ui: &mut Ui,
        description: &IoDescription,
        snapshot: &Snapshot,
        theme: &Theme,
        check: &dyn Fn(DeviceId) -> Option<String>,
    ) -> Option<(DeviceId, DeviceCommand)> {
        ui.heading("Alarms");
        ui.add_space(theme.space.s);
        if count(snapshot) == 0 {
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
                    let (Some(info), Ok(id)) =
                        (description.devices.get(n), u16::try_from(n).map(DeviceId))
                    else {
                        continue;
                    };
                    let short = info.name.rsplit('.').next().unwrap_or(&info.name);
                    let system = description
                        .systems
                        .iter()
                        .find(|s| s.devices.contains(&id))
                        .map_or("", |s| s.title.as_str());
                    let trips = snapshot.interlocks.get(n).copied().unwrap_or_default();
                    for cause in info.trip_texts(trips) {
                        ui.label(short);
                        ui.label(system);
                        ui.colored_label(theme.color.interlock.tripped, cause);
                        ui.label(time_text(&self.tripped_since, n));
                        ui.weak(if trips.tripped != 0 {
                            "Clears at its next command"
                        } else {
                            "Clears by itself"
                        });
                        ui.end_row();
                    }
                    if !status.is_alarm() {
                        continue;
                    }
                    let text = vc_panel::device_text(status);
                    ui.label(short);
                    ui.label(system);
                    let cause = text.fault.unwrap_or_else(|| "No valid reading".to_owned());
                    ui.colored_label(theme.color.error.text, cause);
                    ui.label(self.time_text(n));
                    // Only a latched fault has a Reset; an invalid gauge
                    // leaves the list by itself.
                    if status.is_fault() {
                        let reason = check(id);
                        let mut reset = ui.add_enabled(reason.is_none(), Button::new("Reset"));
                        if let Some(reason) = reason {
                            reset = reset.on_disabled_hover_text(reason);
                        }
                        if reset.clicked() {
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

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use vc_api::{DeviceKind, DeviceStatus};
    use vc_device::{GaugeState, GaugeStatus};

    use super::*;

    #[test]
    fn an_alarm_keeps_the_time_it_began_and_forgets_it_when_it_clears() {
        let at = |h, m, s| Local.with_ymd_and_hms(2026, 11, 24, h, m, s).unwrap();
        let mut snap = Snapshot {
            devices: vec![DeviceStatus::initial(DeviceKind::Gauge)].into(),
            ..Snapshot::default()
        };
        let mut alarms = Alarms::new(1);
        alarms.update_at(&snap, at(14, 3, 27));
        alarms.update_at(&snap, at(14, 9, 0));
        assert_eq!(alarms.time_text(0), "14:03:27");
        snap.devices[0] = DeviceStatus::Gauge(GaugeStatus {
            state: GaugeState::Ok,
            pressure: Some(1.0),
        });
        alarms.update_at(&snap, at(14, 10, 0));
        assert_eq!(alarms.time_text(0), "");
        snap.devices[0] = DeviceStatus::initial(DeviceKind::Gauge);
        alarms.update_at(&snap, at(9, 5, 1));
        assert_eq!(alarms.time_text(0), "09:05:01");
    }
}
