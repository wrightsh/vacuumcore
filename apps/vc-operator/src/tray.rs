//! The tray: everything about the selected device, built from its
//! description and status.

use eframe::egui::{Button, CollapsingHeader, Grid, ProgressBar, RichText, Ui};
use vc_api::{
    DeviceCommand, DeviceId, DeviceKind, Direction, IoDescription, SignalId, SignalKind, Snapshot,
};
use vc_theme::Theme;

use crate::icons;

/// Draw the tray for `device`. Returns the command the operator clicked.
pub fn show(
    ui: &mut Ui,
    device: DeviceId,
    description: &IoDescription,
    snapshot: &Snapshot,
    theme: &Theme,
    pressure: vc_panel::PressureDisplay,
) -> Option<DeviceCommand> {
    let info = description.devices.get(device.index())?;
    let status = snapshot.devices.get(device.index())?;
    let text = vc_panel::device_text(status);
    let system = description
        .systems
        .iter()
        .find(|s| s.devices.contains(&device));

    // Name, kind, system.
    let short = info.name.rsplit('.').next().unwrap_or(&info.name);
    ui.heading(short);
    ui.label(match info.kind {
        DeviceKind::Valve => "Valve",
        DeviceKind::TwoPosition => "Two-position device",
        DeviceKind::Gauge => "Pressure gauge",
    });
    if let Some(system) = system {
        ui.weak(format!("System: {}", system.title));
    }
    if icons::position_assumed(info) {
        ui.weak("Position assumed: no switch on at least one end");
    }
    ui.add_space(theme.space.m);

    // State, and the cause when faulted.
    match &text.fault {
        Some(cause) => {
            ui.colored_label(
                theme.color.error.text,
                RichText::new(format!("Fault: {cause}")).strong(),
            );
        }
        None => {
            ui.label(RichText::new(&text.state).strong());
        }
    }

    // A value for a device that has one. Otherwise timing: the bar and both
    // lines are always there, so nothing below them moves when a timer
    // starts or ends.
    if let Some(value) = vc_panel::value_text(status, &info.unit, pressure) {
        ui.label(RichText::new(value).size(theme.font.value));
    } else {
        ui.add(ProgressBar::new(text.progress.unwrap_or(0.0)).fill(theme.color.accent.default));
        ui.label(if text.timing.is_empty() {
            " "
        } else {
            text.timing.as_str()
        });
        ui.weak(&text.last);
    }
    ui.add_space(theme.space.m);

    // Commands. Reset appears only when there is something to reset.
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        for command in &info.commands {
            let refusal = status.refusal(*command);
            if *command == DeviceCommand::Reset && refusal.is_some() {
                continue;
            }
            let button = Button::new(vc_panel::command_label(*command));
            let mut response = ui.add_enabled(refusal.is_none(), button);
            if let Some(reason) = refusal {
                response = response.on_disabled_hover_text(reason);
            }
            if response.clicked() {
                clicked = Some(*command);
            }
        }
    });
    ui.add_space(theme.space.m);

    // The signals it owns, with live values.
    CollapsingHeader::new("Signals")
        .id_salt(("tray signals", device.0))
        .default_open(false)
        .show(ui, |ui| {
            Grid::new(("tray signal grid", device.0))
                .num_columns(3)
                .show(ui, |ui| {
                    for (role, signal) in &info.signals {
                        ui.weak(role);
                        let name = description
                            .signals
                            .get(signal.index())
                            .map_or("?", |s| s.name.as_str());
                        ui.label(name);
                        ui.label(value(description, snapshot, *signal));
                        ui.end_row();
                    }
                });
        });
    clicked
}

/// A signal's live value, as text.
fn value(description: &IoDescription, snapshot: &Snapshot, signal: SignalId) -> String {
    let Some(info) = description.signals.get(signal.index()) else {
        return String::new();
    };
    let shown = match info.kind {
        SignalKind::Digital => if snapshot.is_on(signal) { "on" } else { "off" }.to_owned(),
        SignalKind::Analog => {
            let eng = snapshot.eng.get(signal.index()).copied().unwrap_or(0.0);
            format!("{eng:.3} {}", info.unit).trim_end().to_owned()
        }
    };
    let valid = snapshot.valid.get(signal.index()).copied().unwrap_or(false);
    if info.direction == Direction::Input && !valid {
        format!("{shown} (invalid)")
    } else {
        shown
    }
}
