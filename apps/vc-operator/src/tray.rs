//! The tray: everything about the selected device, built from its
//! description and status.

use eframe::egui::{Button, CollapsingHeader, DragValue, Grid, Key, RichText, Ui};
use vc_api::{
    DeviceCommand, DeviceId, DeviceKind, Direction, InterlockAction, IoDescription, SignalId,
    SignalKind, Snapshot,
};
use vc_theme::Theme;

use crate::icons;

/// Why a command may not be sent now (the session's level, the device's
/// state, an interlock), or `None` if it may.
pub type Check<'a> = &'a dyn Fn(DeviceCommand) -> Option<String>;

/// The same for the interlock override (Goal 6).
pub type LatchCheck<'a> = &'a dyn Fn(InterlockAction) -> Option<String>;

/// What the operator clicked in the tray.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Device(DeviceCommand),
    /// Override asks for confirmation first; Release is sent at once.
    Latch(InterlockAction),
}

/// The value a value command is checked with: an interlock blocks a flow
/// only above zero, so the setpoint button is checked as a flow, and Flow
/// off on its own.
fn checked_as(command: DeviceCommand) -> DeviceCommand {
    match command {
        DeviceCommand::SetFlow(_) => DeviceCommand::SetFlow(1.0),
        other => other,
    }
}

/// Draw the tray for `device`. Returns what the operator clicked. `check`
/// and `latch_check` decide which controls are enabled.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    device: DeviceId,
    description: &IoDescription,
    snapshot: &Snapshot,
    theme: &Theme,
    pressure: vc_panel::PressureDisplay,
    check: Check<'_>,
    latch_check: LatchCheck<'_>,
) -> Option<Action> {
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
    ui.label(kind_title(info.kind));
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

    // A value for a device that has one, then timing for a device that is
    // timed, as text: both lines are always there, so nothing below them
    // moves when a timer starts or ends.
    if let Some(value) = vc_panel::value_text(status, &info.unit, pressure) {
        ui.label(RichText::new(value).size(theme.font.value));
    }
    if info.kind != DeviceKind::Gauge {
        ui.label(if text.timing.is_empty() {
            " "
        } else {
            text.timing.as_str()
        });
        ui.weak(&text.last);
    }
    ui.add_space(theme.space.m);

    // Commands. Reset appears only when there is something to reset. A
    // command that takes a value has its field first.
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        // A match's two set positions have a line each.
        let own_line =
            |c: &DeviceCommand| matches!(c, DeviceCommand::SetLoad(_) | DeviceCommand::SetTune(_));
        let mut after_own_line = false;
        for command in &info.commands {
            // Reset shows only when the device has something to reset;
            // whether this session may press it is `check`'s.
            if *command == DeviceCommand::Reset && status.refusal(*command).is_some() {
                continue;
            }
            if own_line(command) || after_own_line {
                ui.end_row();
            }
            after_own_line = own_line(command);
            let mut reason = check(checked_as(*command));
            // The generator takes the mode it is in, with RF off, and does
            // nothing (D103); a person pressing it would expect a change.
            if let (DeviceCommand::SetMode(m), vc_api::DeviceStatus::RfGenerator(rf)) =
                (command, status)
                && *m == rf.mode
            {
                reason = reason.or(Some("already in this mode".to_owned()));
            }
            if command.value().is_some() {
                if let Some(value) =
                    setpoint_field(ui, device, info, status, *command, reason.as_deref())
                {
                    clicked = Some(Action::Device(command.with_value(value)));
                }
                if let DeviceCommand::SetFlow(_) = command
                    && flow_off_button(ui, status, check(DeviceCommand::SetFlow(0.0)).as_deref())
                {
                    clicked = Some(Action::Device(DeviceCommand::SetFlow(0.0)));
                }
                continue;
            }
            let button = Button::new(vc_api::registry::device_label(info.kind, *command));
            let mut response = ui.add_enabled(reason.is_none(), button);
            if let Some(reason) = reason {
                response = response.on_disabled_hover_text(reason);
            }
            if response.clicked() {
                clicked = Some(Action::Device(*command));
            }
        }
    });
    ui.add_space(theme.space.m);

    if let Some(action) = interlocks(ui, device, info, snapshot, theme, latch_check) {
        clicked = Some(Action::Latch(action));
    }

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

/// The Interlocks section, for a device that has any: each interlock with
/// whether it holds, then Override or Release. Returns the one clicked.
fn interlocks(
    ui: &mut Ui,
    device: DeviceId,
    info: &vc_api::DeviceDescription,
    snapshot: &Snapshot,
    theme: &Theme,
    latch_check: LatchCheck<'_>,
) -> Option<InterlockAction> {
    if info.interlocks.is_empty() {
        return None;
    }
    let status = snapshot
        .interlocks
        .get(device.index())
        .copied()
        .unwrap_or_default();
    ui.label(RichText::new("Interlocks").strong());
    let mut towards_rest = false;
    for (k, interlock) in info.interlocks.iter().enumerate() {
        let blocks: Vec<&str> = interlock
            .commands
            .iter()
            .map(|c| vc_api::registry::device_label(info.kind, *c))
            .collect();
        towards_rest |= interlock
            .commands
            .iter()
            .any(|c| matches!(c, DeviceCommand::Close | DeviceCommand::Return));
        // In words as well as colour.
        let held = !status.is_unmet(k);
        let mark = if held { "Met" } else { "Not met" };
        let text = format!("{mark}: {}", interlock.reason);
        if held {
            ui.label(text);
        } else {
            ui.colored_label(theme.color.interlock.blocked, RichText::new(text).strong());
        }
        let mut note = format!("Blocks {}", blocks.join(", "));
        if !interlock.overridable {
            note.push_str("; cannot be overridden");
        }
        ui.weak(note);
        if let Some(text) = interlock.on_lost_text(info.kind) {
            ui.weak(text);
        }
    }
    for text in info.trip_texts(status) {
        ui.colored_label(theme.color.interlock.tripped, RichText::new(text).strong());
    }
    if towards_rest {
        ui.weak("All off, a fault, or a lost bus still moves it: not a safety function");
    } else if info.interlocks.iter().any(|i| i.on_lost.is_some()) {
        ui.weak("Equipment protection: not a safety function");
    }
    if !info.can_override() {
        return None;
    }
    ui.add_space(theme.space.s);
    let action = if status.overridden {
        ui.colored_label(
            theme.color.interlock.overridden,
            RichText::new("Interlocks overridden").strong(),
        );
        InterlockAction::Release
    } else {
        InterlockAction::Override
    };
    let label = match action {
        InterlockAction::Override => "Override",
        InterlockAction::Release => "Release",
    };
    let reason = latch_check(action);
    let mut response = ui.add_enabled(reason.is_none(), Button::new(label));
    if let Some(reason) = reason {
        response = response.on_disabled_hover_text(reason);
    }
    response.clicked().then_some(action)
}

/// The setpoint field and its button. The field shows the setpoint the
/// device has until the operator edits it, and keeps the edit until it is
/// sent.
/// Returns the value when the button is clicked or Enter is pressed.
fn setpoint_field(
    ui: &mut Ui,
    device: DeviceId,
    info: &vc_api::DeviceDescription,
    status: &vc_api::DeviceStatus,
    command: DeviceCommand,
    reason: Option<&str>,
) -> Option<f32> {
    let enabled = reason.is_none();
    // A match has two, each with an edit of its own.
    let (name, slot) = match command {
        DeviceCommand::SetLoad(_) => ("Load setpoint", 0),
        DeviceCommand::SetTune(_) => ("Tune setpoint", 1),
        DeviceCommand::GoTo(_) => ("Pocket", 0),
        DeviceCommand::StartAt(_) => ("Speed", 0),
        _ => ("Setpoint", 0),
    };
    let id = ui.make_persistent_id(("tray setpoint", device.0, slot));
    let current = status.setpoint(command).unwrap_or(0.0);
    let mut value = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(current);
    let (lo, hi) = info.range.unwrap_or((0.0, f32::MAX));
    // An indexer that does not know its pocket has none to begin with.
    value = value.max(lo);
    let label = ui.label(name);
    let unit = if info.unit.is_empty() {
        String::new()
    } else {
        format!(" {}", info.unit)
    };
    let field = ui
        .add_enabled(
            enabled,
            DragValue::new(&mut value)
                .range(lo..=hi)
                .max_decimals(usize::from(!command.is_whole()))
                .speed(if command.is_whole() { 0.1 } else { 1.0 })
                .suffix(unit),
        )
        .labelled_by(label.id);
    // Until edited, the field follows the device.
    if field.changed() {
        ui.data_mut(|d| d.insert_temp(id, value));
    }
    let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let button = Button::new(vc_api::registry::device_label(info.kind, command));
    let mut button = ui.add_enabled(enabled, button);
    if let Some(reason) = reason {
        button = button.on_disabled_hover_text(reason);
    }
    if enabled && (button.clicked() || entered) {
        ui.data_mut(|d| d.remove::<f32>(id));
        Some(value)
    } else {
        None
    }
}

/// Flow off: a setpoint of zero, offered while there is a setpoint to
/// clear. Returns whether it was clicked.
fn flow_off_button(ui: &mut Ui, status: &vc_api::DeviceStatus, refusal: Option<&str>) -> bool {
    let idle = matches!(
        status,
        vc_api::DeviceStatus::Mfc(s) if s.state == vc_device::MfcState::Idle
    );
    let reason = refusal.or(idle.then_some("already off"));
    let mut response = ui.add_enabled(reason.is_none(), Button::new("Flow off"));
    if let Some(reason) = reason {
        response = response.on_disabled_hover_text(reason);
    }
    response.clicked()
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

/// A device's kind, as the tray and the layout editor name it.
pub(crate) fn kind_title(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Valve => "Valve",
        DeviceKind::TwoPosition => "Two-position device",
        DeviceKind::Gauge => "Pressure gauge",
        DeviceKind::Mfc => "Mass flow controller",
        DeviceKind::TurboPump => "Turbo pump",
        DeviceKind::RfGenerator => "RF generator",
        DeviceKind::ThrottleValve => "Throttle valve",
        DeviceKind::TemperatureController => "Temperature controller",
        DeviceKind::Contactor => "Contactor",
        DeviceKind::RfMatch => "RF match",
        DeviceKind::CryoPump => "Cryo pump",
        DeviceKind::GenevaIndexer => "Geneva indexer",
        DeviceKind::RotationDrive => "Rotation drive",
    }
}
