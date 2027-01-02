//! One group per slave, generated from the bus description, a Devices
//! section, the serial ports, and a status bar.
//!
//! The panel reads the latest snapshot every frame and sends commands. It
//! never touches the backend and never waits on the cyclic thread. Nothing
//! here knows a terminal type: what is drawn for a signal follows from its
//! direction and kind.

use egui::{
    self, Align, Button, CollapsingHeader, Color32, DragValue, Grid, Layout, Response, RichText,
    ScrollArea, Sense, Slider, TextStyle, TextWrapMode, Ui, Vec2, WidgetInfo, WidgetText,
};
use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, OwnerStatus, RunStatus};
use vc_api::{
    BusState, Command, DeviceId, Direction, InstrumentLink, InterlockAction, IoDescription,
    OutputMode, PortCounters, SignalDescription, SignalId, SignalKind, SlaveState, Snapshot,
    toggle,
};

use crate::overrides::{overrides_line, release_dialog};
use vc_gateway::{Denial, Gateway, Session, Tab};

use crate::{devices, ports};

const DEFAULT_HZ: f64 = 1.0;
const OUTPUT_ON: Color32 = Color32::from_rgb(230, 160, 40);
const INPUT_ON: Color32 = Color32::from_rgb(70, 190, 90);

pub struct Panel {
    cycle_rate_hz: f64,
    description: IoDescription,
    /// Signal indices of each slave, in bus order.
    by_slave: Vec<Vec<usize>>,
    /// Toggle frequency entered per signal, kept while in manual mode.
    pub requested_hz: Vec<f64>,
    /// Analog setpoint entered per signal. `None` follows the value the
    /// cyclic task reports, so the field is right after "All off".
    setpoints: Vec<Option<f32>>,
    /// Value entered per device for a command that takes one. `None`
    /// follows the device's own setpoint.
    device_values: Vec<[Option<f32>; 2]>,
    /// The snapshot shown in the current frame.
    pub snapshot: Snapshot,
    /// Last problem worth telling the operator about.
    notice: Option<String>,
    /// Commands drawn this frame, sent by [`Panel::flush`].
    outbox: Vec<Command>,
    /// Why each command is not allowed now, from [`Panel::set_access`].
    access: Access,
    /// The device whose interlock override waits for a second click.
    confirm_override: Option<usize>,
    /// The device whose Release waits for its answer (D252).
    confirm_release: Option<usize>,
    /// The overrides that are on, with who set them, as a line and a list.
    overrides: Option<(String, String)>,
    /// The behavior picked in each owner's row, indexed like
    /// [`IoDescription::owners`].
    picked: Vec<usize>,
    /// The recipe each owner runs or ran last, with its steps' names
    /// (Goal 9), as the gateway last said.
    recipes: Vec<Option<(String, Vec<String>)>>,
}

/// Why each command the panel can send is not allowed now; `None` where
/// it is. Empty until [`Panel::set_access`] is called, and then only the
/// device's own state disables a device command.
#[derive(Debug, Default)]
struct Access {
    /// Per device, per command in its list. A flow is checked above zero,
    /// where an interlock can block it.
    devices: Vec<Vec<Option<String>>>,
    /// Per device: Flow off, a flow of zero, which no interlock blocks.
    flow_off: Vec<Option<String>>,
    /// Per device: Override, then Release (Goal 6).
    latch: Vec<[Option<String>; 2]>,
    /// Per signal.
    set_digital: Vec<Option<String>>,
    toggle: Vec<Option<String>>,
    set_analog: Vec<Option<String>>,
    /// Per owner (Goal 7).
    owners: Vec<OwnerAccess>,
}

/// Why each command of an owner's row is not allowed now.
#[derive(Debug, Default)]
struct OwnerAccess {
    /// To Manual, then to Behavior. Both `None` for the tool, which has no
    /// mode.
    mode: [Option<String>; 2],
    /// Start, per behavior.
    start: Vec<Option<String>>,
    /// Abort, Retry, and Halt of the behavior running or last run
    /// (Goal 11).
    act: [Option<String>; 3],
}

/// How wide the questions about an override are.
pub const DIALOG_WIDTH: f32 = 420.0;

/// The three buttons that act on a running behavior, in the order
/// [`OwnerAccess::act`] keeps their reasons.
const ACTS: [(BehaviorAction, &str); 3] = [
    (BehaviorAction::Abort, "Abort behavior"),
    (BehaviorAction::Retry, "Retry behavior"),
    (BehaviorAction::Halt, "Halt behavior"),
];

impl Access {
    fn device(&self, device: usize, command: usize) -> Option<&str> {
        self.devices.get(device)?.get(command)?.as_deref()
    }

    fn latch(&self, device: usize, action: InterlockAction) -> Option<&str> {
        let n = usize::from(action == InterlockAction::Release);
        self.latch.get(device)?.get(n)?.as_deref()
    }

    fn signal(list: &[Option<String>], signal: usize) -> Option<&str> {
        list.get(signal)?.as_deref()
    }
}

impl Panel {
    /// A panel for the bus in `description`. `cycle_rate_hz` turns toggle
    /// frequencies into cycles.
    pub fn new(description: IoDescription, cycle_rate_hz: f64) -> Self {
        let signals = description.signals.len();
        let devices = description.devices.len();
        let owners = description.owners.len();
        let snapshot = Snapshot::for_description(&description);
        let mut by_slave = vec![Vec::new(); description.slaves.len()];
        for (n, signal) in description.signals.iter().enumerate() {
            if let Some(slave) = by_slave.get_mut(signal.slave) {
                slave.push(n);
            }
        }
        Self {
            cycle_rate_hz,
            description,
            by_slave,
            requested_hz: vec![DEFAULT_HZ; signals],
            setpoints: vec![None; signals],
            device_values: vec![[None; 2]; devices],
            snapshot,
            notice: None,
            outbox: Vec::new(),
            access: Access::default(),
            confirm_override: None,
            confirm_release: None,
            overrides: None,
            picked: vec![0; owners],
            recipes: Vec::new(),
        }
    }

    /// Ask `check` about every command the panel can send, for this frame:
    /// `Some(reason)` disables it and shows the reason on hover.
    pub fn set_access(&mut self, check: impl Fn(&Command) -> Option<String>) {
        let signal = |n: usize| SignalId(u16::try_from(n).unwrap_or(u16::MAX));
        let device = |n: usize| DeviceId(u16::try_from(n).unwrap_or(u16::MAX));
        let d = &self.description;
        let snapshot = &self.snapshot;
        self.access = Access {
            devices: d
                .devices
                .iter()
                .enumerate()
                .map(|(n, info)| {
                    info.commands
                        .iter()
                        .map(|c| {
                            let command = match c {
                                vc_api::DeviceCommand::SetFlow(_) => {
                                    vc_api::DeviceCommand::SetFlow(1.0)
                                }
                                other => *other,
                            };
                            check(&Command::Device {
                                device: device(n),
                                command,
                            })
                        })
                        .collect()
                })
                .collect(),
            flow_off: (0..d.devices.len())
                .map(|n| {
                    check(&Command::Device {
                        device: device(n),
                        command: vc_api::DeviceCommand::SetFlow(0.0),
                    })
                })
                .collect(),
            latch: (0..d.devices.len())
                .map(|n| {
                    [InterlockAction::Override, InterlockAction::Release].map(|action| {
                        check(&Command::Interlock {
                            device: device(n),
                            action,
                        })
                    })
                })
                .collect(),
            set_digital: (0..d.signals.len())
                .map(|n| {
                    check(&Command::SetDigital {
                        signal: signal(n),
                        mode: OutputMode::Manual { on: true },
                    })
                })
                .collect(),
            toggle: (0..d.signals.len())
                .map(|n| {
                    check(&Command::SetDigital {
                        signal: signal(n),
                        mode: OutputMode::Toggle {
                            half_period_cycles: 1,
                        },
                    })
                })
                .collect(),
            set_analog: (0..d.signals.len())
                .map(|n| {
                    check(&Command::SetAnalog {
                        signal: signal(n),
                        value: 0.0,
                    })
                })
                .collect(),
            owners: d
                .owners
                .iter()
                .enumerate()
                .map(|(n, o)| {
                    let behavior = |b: usize, action| Command::Behavior {
                        owner: o.owner,
                        behavior: BehaviorId(u8::try_from(b).unwrap_or(u8::MAX)),
                        action,
                        recipe: None,
                    };
                    OwnerAccess {
                        mode: [Mode::Manual, Mode::Behavior].map(|mode| match o.owner {
                            Owner::System(system) => check(&Command::System { system, mode }),
                            Owner::Tool => None,
                        }),
                        start: (0..o.behaviors.len())
                            .map(|b| check(&behavior(b, BehaviorAction::Start)))
                            .collect(),
                        act: ACTS.map(|(action, _)| {
                            // The one running, which the gateway checks
                            // against its own snapshot.
                            let b = snapshot
                                .owners
                                .get(n)
                                .and_then(|s| s.behavior)
                                .map_or(0, |b| usize::from(b.0));
                            check(&behavior(b, action))
                        }),
                    }
                })
                .collect(),
        };
    }

    /// [`Panel::set_access`] from `gateway`'s answers for `session` on
    /// `tab`.
    pub fn set_access_from(&mut self, gateway: &Gateway, session: &Session, tab: Option<Tab>) {
        self.set_access(|c| gateway.check(session, tab, c).err().map(|d| d.to_string()));
    }

    /// Take the snapshot `gateway` last polled.
    pub fn refresh(&mut self, gateway: &Gateway) {
        let losses = self.snapshot.bus_losses;
        self.snapshot = gateway.snapshot().clone();
        self.overrides = overrides_line(gateway);
        self.recipes = (0..self.description.owners.len())
            .map(|n| {
                gateway
                    .running_recipe(n)
                    .map(|r| (r.name.clone(), r.steps.clone()))
            })
            .collect();
        if self.snapshot.bus_losses > losses {
            // The task has switched everything off; forget the setpoints
            // so the panel does not suggest otherwise.
            self.setpoints.fill(None);
            self.device_values.fill([None; 2]);
            self.notice = Some(
                "process data lost: every output was switched off and stays off until commanded"
                    .to_owned(),
            );
        }
    }

    /// Tell the operator something, in the status bar.
    pub fn set_notice(&mut self, text: impl Into<String>) {
        self.notice = Some(text.into());
    }

    /// Send what the last frame asked for, through `gateway`, for
    /// `session` on `tab` (`None` outside the operator application).
    pub fn flush(&mut self, gateway: &mut Gateway, session: &Session, tab: Option<Tab>) {
        for command in std::mem::take(&mut self.outbox) {
            match gateway.submit(session, tab, command) {
                Ok(_) => {}
                Err(Denial::QueueFull) => {
                    self.notice = Some("command queue full; command dropped".to_owned());
                }
                Err(denial) => self.notice = Some(format!("not sent: {denial}")),
            }
        }
    }

    /// One whole frame: poll and refresh, the status bar at the bottom, the
    /// body in the rest, and send the commands for `session`.
    /// `cyclic_stopped`: the cyclic thread has exited.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        gateway: &mut Gateway,
        session: &Session,
        backend_label: &str,
        cyclic_stopped: bool,
    ) {
        gateway.poll();
        self.refresh(gateway);
        self.set_access_from(gateway, session, None);
        if cyclic_stopped {
            self.set_notice("cyclic thread stopped; outputs are off");
        }
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui, backend_label));
        egui::CentralPanel::default().show(ui, |ui| self.body_with(ui, true));
        self.flush(gateway, session, None);

        // Repaint at display rate; the snapshot changes every cycle.
        ui.ctx().request_repaint();
    }

    /// The "All off" button, the Devices section, a group per slave, and
    /// the serial ports.
    pub fn body(&mut self, ui: &mut Ui) {
        self.body_with(ui, false);
    }

    /// [`body`](Self::body), with the Systems section above the devices
    /// when `systems` is set: `vc-bench` shows it, the operator
    /// application has its Behaviors tab instead.
    fn body_with(&mut self, ui: &mut Ui, systems: bool) {
        ui.horizontal(|ui| {
            if ui.button("All off").clicked() {
                self.all_off();
            }
            // The operator application has its own, on every tab.
            if systems && let Some((line, list)) = &self.overrides {
                ui.colored_label(ui.visuals().warn_fg_color, RichText::new(line).strong())
                    .on_hover_text(list);
            }
        });
        ui.add_space(4.0);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if systems {
                self.systems_section(ui);
            }
            self.devices_section(ui);
            for slave in 0..self.by_slave.len() {
                self.slave(ui, slave);
            }
            self.ports_section(ui);
        });
    }

    /// Every output to its safe value.
    pub fn all_off(&mut self) {
        self.setpoints.fill(None);
        self.send(Command::AllOff);
    }

    /// Command a device.
    pub fn device_command(&mut self, device: DeviceId, command: vc_api::DeviceCommand) {
        self.send(Command::Device { device, command });
    }

    /// The device or the serial port that owns `signal`, by name.
    fn owner_name(&self, signal: usize) -> Option<&str> {
        let signal = self.description.signals.get(signal)?;
        if signal.port {
            return Some("the serial port");
        }
        let owner = signal.owner?;
        self.description
            .devices
            .get(owner.index())
            .map(|d| d.name.as_str())
    }

    /// One row per device: state, timing, and a button per command. A
    /// diagnostic view; the Manual tab of the operator application is
    /// Goal 4.
    fn devices_section(&mut self, ui: &mut Ui) {
        if self.description.devices.is_empty() {
            return;
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Devices").heading());
        let mut commands = Vec::new();
        let mut latches = Vec::new();
        grid(
            ui,
            ("devices", 0),
            &[
                "Device",
                "State",
                "Timing",
                "Last",
                "Commands",
                "Interlocks",
            ],
            |ui| {
                for (n, info) in self.description.devices.iter().enumerate() {
                    let Some(status) = self.snapshot.devices.get(n) else {
                        continue;
                    };
                    let text = devices::text(status);
                    ui.label(format!("{} ({})", info.name, kind_text(info.kind)));
                    match &text.fault {
                        Some(cause) => ui.colored_label(
                            ui.visuals().error_fg_color,
                            format!("{}: {cause}", text.state),
                        ),
                        None => ui.label(&text.state),
                    };
                    match devices::value_text(
                        status,
                        &info.unit,
                        devices::PressureDisplay::default(),
                    ) {
                        Some(value) => ui.label(value),
                        None => ui.label(&text.timing),
                    };
                    ui.weak(&text.last);
                    ui.horizontal(|ui| {
                        for (i, command) in info.commands.iter().enumerate() {
                            let reason: Option<String> = match self.access.devices.is_empty() {
                                true => status.refusal(*command).map(str::to_owned),
                                false => self.access.device(n, i).map(str::to_owned),
                            };
                            let enabled = reason.is_none();
                            let mut command = *command;
                            // Enter in the setpoint field sends it, as the
                            // button beside it does (and as in the tray).
                            let mut submitted = false;
                            if command.value().is_some() {
                                let own = status.setpoint(command).unwrap_or(0.0);
                                let entered = value_slot(&mut self.device_values, n, command);
                                let mut value = entered.as_ref().and_then(|v| **v).unwrap_or(own);
                                let (lo, hi) = info.range.unwrap_or((0.0, f32::MAX));
                                value = value.max(lo);
                                let label = ui.label("setpoint");
                                let field = ui
                                    .add_enabled(
                                        enabled,
                                        DragValue::new(&mut value)
                                            .range(lo..=hi)
                                            .max_decimals(usize::from(!command.is_whole()))
                                            .suffix(suffix(&info.unit)),
                                    )
                                    .labelled_by(label.id);
                                submitted = enabled
                                    && field.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if field.changed()
                                    && let Some(slot) = entered
                                {
                                    *slot = Some(value);
                                }
                                command = command.with_value(value);
                            }
                            let button =
                                Button::new(vc_api::registry::device_label(info.kind, command));
                            let mut response = ui.add_enabled(enabled, button);
                            if let Some(reason) = &reason {
                                response = response.on_disabled_hover_text(reason);
                            }
                            if (response.clicked() || submitted)
                                && let Ok(id) = u16::try_from(n)
                            {
                                if let Some(slot) = value_slot(&mut self.device_values, n, command)
                                {
                                    *slot = None;
                                }
                                commands.push((DeviceId(id), command));
                            }
                            // A setpoint of zero, as its own button.
                            if let vc_api::DeviceCommand::SetFlow(_) = command {
                                let idle = matches!(
                                    status,
                                    vc_api::DeviceStatus::Mfc(s)
                                        if s.state == vc_device::MfcState::Idle
                                );
                                let off_ok = match self.access.devices.is_empty() {
                                    true => enabled,
                                    false => {
                                        self.access.flow_off.get(n).is_none_or(Option::is_none)
                                    }
                                };
                                let off = Button::new("Flow off");
                                if ui.add_enabled(off_ok && !idle, off).clicked()
                                    && let Ok(id) = u16::try_from(n)
                                {
                                    commands
                                        .push((DeviceId(id), vc_api::DeviceCommand::SetFlow(0.0)));
                                }
                            }
                        }
                    });
                    if let Some(latch) = interlock_cell(
                        ui,
                        n,
                        info,
                        &self.snapshot,
                        &self.access,
                        &mut self.confirm_override,
                    ) {
                        latches.push(latch);
                    }
                    ui.end_row();
                }
            },
        );
        for (device, command) in commands {
            self.device_command(device, command);
        }
        for (device, action) in latches {
            match action {
                InterlockAction::Override => self.send(Command::Interlock { device, action }),
                InterlockAction::Release => self.confirm_release = Some(device.index()),
            }
        }
        self.ask_release(ui.ctx());
    }
}

impl Panel {
    /// One row per owner with behaviors (Goal 7): its mode with the
    /// switch, its state, the behavior running or last run and how it
    /// stands, a picker, Start behavior, and Abort, Retry, and Halt
    /// behavior (Goal 11). No canvas: that is the operator application's
    /// Behaviors tab.
    fn systems_section(&mut self, ui: &mut Ui) {
        let d = &self.description;
        let shown: Vec<usize> = (0..d.owners.len())
            .filter(|n| {
                let o = &d.owners[*n];
                matches!(o.owner, Owner::System(_)) || !o.behaviors.is_empty()
            })
            .collect();
        if shown.is_empty() {
            return;
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Systems").heading());
        let mut asked = Vec::new();
        grid(
            ui,
            ("systems", 0),
            &["System", "Mode", "State", "Behavior", "Run"],
            |ui| {
                for n in shown {
                    let (d, access) = (&self.description, &self.access);
                    let owner = &d.owners[n];
                    let status = self.snapshot.owners.get(n).copied().unwrap_or_default();
                    let mine = access.owners.get(n);
                    let title = owner_title(d, n);
                    ui.label(&title);
                    match owner.owner {
                        Owner::System(system) => {
                            ui.horizontal(|ui| {
                                for (k, (label, mode)) in [
                                    ("Manual mode", Mode::Manual),
                                    ("Behavior mode", Mode::Behavior),
                                ]
                                .into_iter()
                                .enumerate()
                                {
                                    let on = status.mode == mode;
                                    let reason = mine.and_then(|a| a.mode[k].clone());
                                    let enabled = !on && reason.is_none();
                                    let mut response =
                                        ui.add_enabled(enabled, Button::selectable(on, label));
                                    if let Some(reason) = &reason
                                        && !on
                                    {
                                        response = response.on_disabled_hover_text(reason);
                                    }
                                    if response.clicked() {
                                        asked.push(Command::System { system, mode });
                                    }
                                }
                            });
                        }
                        Owner::Tool => {
                            ui.label("—");
                        }
                    }
                    let state = status
                        .state
                        .and_then(|s| owner.states.get(usize::from(s.0)))
                        .map_or(vc_api::behavior::UNKNOWN, String::as_str);
                    ui.label(state);
                    let mut run = run_text(d, n, &status);
                    if let Some(recipe) = recipe_text(self.recipes.get(n), &status) {
                        run.push_str(&format!(" · {recipe}"));
                    }
                    match status.run {
                        RunStatus::Failed => ui.colored_label(ui.visuals().error_fg_color, run),
                        _ => ui.label(run),
                    };
                    ui.horizontal(|ui| {
                        let Some(picked) = self.picked.get_mut(n) else {
                            return;
                        };
                        let name = |b: &vc_api::behavior::BehaviorDescription| {
                            b.title.clone().unwrap_or_else(|| b.name.clone())
                        };
                        let shown = owner.behaviors.get(*picked).map(name).unwrap_or_default();
                        let label = ui.label("behavior");
                        egui::ComboBox::from_id_salt(("behavior picker", n))
                            .selected_text(shown)
                            .show_ui(ui, |ui| {
                                for (b, behavior) in owner.behaviors.iter().enumerate() {
                                    ui.selectable_value(picked, b, name(behavior));
                                }
                            })
                            .response
                            .labelled_by(label.id);
                        let behavior = BehaviorId(u8::try_from(*picked).unwrap_or(u8::MAX));
                        let start_reason = match mine {
                            Some(a) => a.start.get(*picked).cloned().flatten(),
                            None => status
                                .run
                                .is_active()
                                .then(|| "a behavior is running".to_owned()),
                        };
                        let start_reason = start_reason.or_else(|| {
                            owner
                                .behaviors
                                .is_empty()
                                .then(|| "no behaviors".to_owned())
                        });
                        let response =
                            ui.add_enabled(start_reason.is_none(), Button::new("Start behavior"));
                        let response = match &start_reason {
                            Some(r) => response.on_disabled_hover_text(r),
                            None => response,
                        };
                        if response.clicked() {
                            asked.push(Command::Behavior {
                                owner: owner.owner,
                                behavior,
                                action: BehaviorAction::Start,
                                recipe: None,
                            });
                        }
                        for (k, (action, text)) in ACTS.into_iter().enumerate() {
                            let reason = match mine {
                                Some(a) => a.act[k].clone(),
                                None => (!status.run.is_active())
                                    .then(|| "no behavior is running".to_owned()),
                            };
                            let response = ui.add_enabled(reason.is_none(), Button::new(text));
                            let response = match &reason {
                                Some(r) => response.on_disabled_hover_text(r),
                                None => response,
                            };
                            if response.clicked() {
                                asked.push(Command::Behavior {
                                    owner: owner.owner,
                                    behavior: status.behavior.unwrap_or(behavior),
                                    action,
                                    recipe: None,
                                });
                            }
                        }
                    });
                    ui.end_row();
                }
            },
        );
        for command in asked {
            self.send(command);
        }
    }
}

/// `Tool`, or the system's title.
fn owner_title(description: &IoDescription, n: usize) -> String {
    let Some(owner) = description.owners.get(n) else {
        return String::new();
    };
    match owner.owner {
        Owner::Tool => "Tool".to_owned(),
        Owner::System(s) => description
            .systems
            .get(usize::from(s))
            .map_or_else(|| owner.name.clone(), |s| s.title.clone()),
    }
}

/// The behavior owner `n` is running or last ran, and how it stands:
/// `exercise: Running`, `exercise: Failed at Open v2: …`,
/// `cycle: Halted (halt)`; `—` when nothing has run.
/// The recipe of a run, and the step it is in: `oxide_etch, step 2 of 3:
/// Etch` (Goal 9). `None` for a run on no recipe.
fn recipe_text(
    recipe: Option<&Option<(String, Vec<String>)>>,
    status: &OwnerStatus,
) -> Option<String> {
    status.recipe?;
    let (name, steps) = recipe?.as_ref()?;
    let mut text = name.clone();
    if let (RunStatus::Running, Some(step)) = (status.run, status.step) {
        text.push_str(&format!(", step {} of {}", step + 1, status.steps));
        if let Some(step_name) = steps.get(usize::from(step)) {
            text.push_str(&format!(": {step_name}"));
        }
    }
    Some(text)
}

fn run_text(description: &IoDescription, n: usize, status: &OwnerStatus) -> String {
    let Some(owner) = description.owners.get(n) else {
        return String::new();
    };
    let Some(behavior) = status
        .behavior
        .and_then(|b| owner.behaviors.get(usize::from(b.0)))
    else {
        return "—".to_owned();
    };
    let name = &behavior.name;
    match status.run {
        RunStatus::Idle => "—".to_owned(),
        RunStatus::Running => format!("{name}: Running"),
        RunStatus::Succeeded => format!("{name}: Succeeded"),
        RunStatus::Held | RunStatus::Aborting | RunStatus::Aborted | RunStatus::Halted => {
            let word = match status.run {
                RunStatus::Held => "Held",
                RunStatus::Aborting => "Aborting",
                RunStatus::Aborted => "Aborted",
                _ => "Halted",
            };
            match vc_gateway::log::run_detail(description, behavior, status) {
                Some(detail) => format!("{name}: {word} ({detail})"),
                None => format!("{name}: {word}"),
            }
        }
        RunStatus::Failed => match status.failure {
            Some(failure) => {
                let why = vc_gateway::log::failure_text(description, failure.reason);
                match behavior.nodes.get(usize::from(failure.node)) {
                    Some(node) => format!("{name}: Failed at {node}: {why}"),
                    None => format!("{name}: Failed: {why}"),
                }
            }
            None => format!("{name}: Failed"),
        },
    }
}

impl Panel {
    /// The question before a Release, until it is answered or the override has
    /// ended.
    fn ask_release(&mut self, ctx: &egui::Context) {
        let Some(n) = self.confirm_release else {
            return;
        };
        let interlocks = self.snapshot.interlocks.get(n).copied().unwrap_or_default();
        let (Some(info), Some(status), true) = (
            self.description.devices.get(n),
            self.snapshot.devices.get(n),
            interlocks.overridden,
        ) else {
            self.confirm_release = None;
            return;
        };
        let Some(release) = release_dialog(ctx, info, interlocks, status, DIALOG_WIDTH) else {
            return;
        };
        self.confirm_release = None;
        if release && let Ok(id) = u16::try_from(n) {
            self.send(Command::Interlock {
                device: DeviceId(id),
                action: InterlockAction::Release,
            });
        }
    }

    /// Nobody answers a question of the person who has logged out.
    pub fn forget_questions(&mut self) {
        self.confirm_override = None;
        self.confirm_release = None;
    }
}

/// The Interlocks cell of device `n`: what does not hold, whether it is
/// overridden, and Override (with a second click to confirm) or Release.
/// Returns what was asked for; a Release is asked about first.
fn interlock_cell(
    ui: &mut Ui,
    n: usize,
    info: &vc_api::DeviceDescription,
    snapshot: &Snapshot,
    access: &Access,
    confirm_override: &mut Option<usize>,
) -> Option<(DeviceId, InterlockAction)> {
    if info.interlocks.is_empty() {
        ui.label("");
        return None;
    }
    let status = snapshot.interlocks.get(n).copied().unwrap_or_default();
    let id = DeviceId(u16::try_from(n).ok()?);
    let mut out = None;
    ui.vertical(|ui| {
        let unmet: Vec<&str> = info
            .interlocks
            .iter()
            .enumerate()
            .filter(|(k, _)| status.is_unmet(*k))
            .map(|(_, i)| i.reason.as_str())
            .collect();
        if unmet.is_empty() {
            ui.label("all met");
        } else {
            ui.label(format!("not met: {}", unmet.join("; ")));
        }
        for interlock in &info.interlocks {
            if let Some(text) = interlock.on_lost_text(info.kind) {
                ui.weak(text);
            }
        }
        for text in info.trip_texts(status) {
            ui.colored_label(ui.visuals().warn_fg_color, text);
        }
        if !info.can_override() {
            return;
        }
        let action = if status.overridden {
            ui.colored_label(ui.visuals().warn_fg_color, "overridden");
            InterlockAction::Release
        } else {
            InterlockAction::Override
        };
        let reason = access.latch(n, action).map(str::to_owned);
        let confirming = *confirm_override == Some(n);
        let label = match (action, confirming) {
            (InterlockAction::Release, _) => "Release",
            (InterlockAction::Override, false) => "Override",
            (InterlockAction::Override, true) => "Confirm override",
        };
        let mut response = ui.add_enabled(reason.is_none(), Button::new(label));
        if let Some(reason) = &reason {
            response = response.on_disabled_hover_text(reason);
        }
        if response.clicked() {
            match (action, confirming) {
                (InterlockAction::Override, false) => *confirm_override = Some(n),
                _ => {
                    *confirm_override = None;
                    out = Some((id, action));
                }
            }
        }
    });
    out
}

impl Panel {
    /// Command an analog output, in engineering units.
    pub fn set_analog(&mut self, signal: SignalId, value: f32) {
        if let Some(setpoint) = self.setpoints.get_mut(signal.index()) {
            *setpoint = Some(value);
        }
        self.send(Command::SetAnalog { signal, value });
    }

    /// Queue a command; it goes out at the end of the frame.
    pub fn send(&mut self, command: Command) {
        self.outbox.push(command);
    }

    /// Signals of `slave` with the given direction and kind.
    fn signals_of(&self, slave: usize, direction: Direction, kind: SignalKind) -> Vec<usize> {
        let matches = |n: &&usize| {
            let s = &self.description.signals[**n];
            s.direction == direction && s.kind == kind
        };
        self.by_slave[slave]
            .iter()
            .filter(matches)
            .copied()
            .collect()
    }

    /// The signal's name without its slave prefix.
    fn short_name(&self, signal: usize) -> String {
        let s = &self.description.signals[signal];
        let slave = self.description.slaves.get(s.slave);
        let prefix = slave.map(|slave| format!("{}.", slave.name));
        let short = prefix.and_then(|p| s.name.strip_prefix(p.as_str()));
        short.unwrap_or(&s.name).to_owned()
    }

    fn slave(&mut self, ui: &mut Ui, slave: usize) {
        let info = &self.description.slaves[slave];
        let title = format!("{} · {} — {}", info.position, info.name, info.terminal);
        ui.add_space(6.0);
        let state = self.snapshot.slaves.get(slave).copied().unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).heading());
            let text = slave_text(&state);
            if state.operational {
                ui.weak(text);
            } else {
                ui.colored_label(ui.visuals().warn_fg_color, text);
            }
        });
        if self.by_slave[slave].is_empty() {
            ui.weak("No process data.");
            return;
        }

        let digital_out = self.signals_of(slave, Direction::Output, SignalKind::Digital);
        let analog_out = self.signals_of(slave, Direction::Output, SignalKind::Analog);
        let analog_in = self.signals_of(slave, Direction::Input, SignalKind::Analog);
        let digital_in = self.signals_of(slave, Direction::Input, SignalKind::Digital);

        if !digital_out.is_empty() {
            let titles = ["Output", "State", "Mode", "Frequency", "Actual", ""];
            grid(ui, ("digital out", slave), &titles, |ui| {
                for signal in &digital_out {
                    self.digital_output_row(ui, *signal);
                    ui.end_row();
                }
            });
        }
        // The bytes of a serial port's handshake say nothing to most
        // readers; keep them out of the way of the instruments' registers.
        let is_port = |signal: &usize| self.description.signals[*signal].port;
        let (port_out, own_out): (Vec<_>, Vec<_>) = analog_out.iter().partition(|s| is_port(s));
        let (port_in, own_in): (Vec<_>, Vec<_>) = analog_in.iter().partition(|s| is_port(s));
        self.analog_grids(ui, slave, &own_out, &own_in);
        if !port_out.is_empty() || !port_in.is_empty() {
            CollapsingHeader::new("Port data")
                .id_salt(("port data", slave))
                .show(ui, |ui| self.analog_grids(ui, slave, &port_out, &port_in));
        }
        if !digital_in.is_empty() {
            // On a terminal with analog signals the one-bit inputs are
            // status bits; keep them out of the way.
            if analog_in.is_empty() && analog_out.is_empty() {
                self.lamps(ui, &digital_in);
            } else {
                CollapsingHeader::new("Status bits")
                    .id_salt(("status bits", slave))
                    .show(ui, |ui| self.lamps(ui, &digital_in));
            }
        }
    }

    /// The analog outputs, then the analog inputs, a row each.
    fn analog_grids(&mut self, ui: &mut Ui, slave: usize, outputs: &[usize], inputs: &[usize]) {
        if !outputs.is_empty() {
            let titles = ["Output", "Setpoint", "Actual", "Raw"];
            grid(ui, ("analog out", slave), &titles, |ui| {
                for signal in outputs {
                    self.analog_output_row(ui, *signal);
                    ui.end_row();
                }
            });
        }
        if !inputs.is_empty() {
            let titles = ["Input", "Value", "Raw", "Status"];
            grid(ui, ("analog in", slave), &titles, |ui| {
                for signal in inputs {
                    self.analog_input_row(ui, *signal);
                    ui.end_row();
                }
            });
        }
    }

    /// A row per serial port and one per instrument (Goal 17): whether it
    /// answers, and its counters since the start. Nothing for a bus without
    /// a port.
    fn ports_section(&self, ui: &mut Ui) {
        let d = &self.description;
        if d.ports.is_empty() {
            return;
        }
        let port_name = |port: usize| {
            let slave = d.ports.get(port).and_then(|p| d.slaves.get(p.slave));
            slave.map_or("", |s| s.name.as_str())
        };
        // A counter of errors stands out once it is not 0.
        let errors = |ui: &mut Ui, n: u32, text: String| {
            if n > 0 {
                ui.colored_label(ui.visuals().warn_fg_color, text);
            } else {
                ui.weak(text);
            }
        };

        ui.add_space(6.0);
        ui.label(RichText::new("Serial ports").heading());
        let mut titles = vec!["Port", "State", "Starts"];
        titles.extend(ports::port_errors(&PortCounters::default()).map(|(title, _)| title));
        grid(ui, ("ports", 0), &titles, |ui| {
            for port in 0..d.ports.len() {
                let counters = self.snapshot.ports.get(port).copied().unwrap_or_default();
                let (state, well) = ports::port_state(d, &self.snapshot, port);
                ui.label(port_name(port));
                if well {
                    ui.label(state);
                } else {
                    ui.colored_label(ui.visuals().warn_fg_color, state);
                }
                ui.label(counters.inits.to_string());
                for (_, n) in ports::port_errors(&counters) {
                    errors(ui, n, n.to_string());
                }
                ui.end_row();
            }
        });

        ui.add_space(6.0);
        ui.label(RichText::new("Instruments").heading());
        let titles = [
            "Instrument",
            "Port",
            "State",
            "Poll time",
            "Requests",
            "No answer",
            "Bad check",
            "Malformed",
            "Refused",
        ];
        grid(ui, ("instruments", 0), &titles, |ui| {
            for (n, info) in d.instruments.iter().enumerate() {
                let status = self.snapshot.instruments.get(n).copied();
                let status = status.unwrap_or_default();
                ui.label(format!("{} ({})", info.name, info.instrument_type));
                ui.label(format!(
                    "{}, address {}",
                    port_name(info.port),
                    info.address
                ));
                let state = ports::link_text(status.link);
                match status.link {
                    InstrumentLink::Answering => ui.label(state),
                    InstrumentLink::Starting => ui.weak(state),
                    InstrumentLink::Lost => ui.colored_label(ui.visuals().error_fg_color, state),
                };
                ui.label(ports::round_text(&status));
                ui.label(status.polls.to_string());
                for n in [status.timeouts, status.crc_errors, status.malformed] {
                    errors(ui, n, n.to_string());
                }
                let refused = status.exceptions.iter().any(|n| *n > 0);
                errors(ui, refused.into(), ports::refused_text(&status.exceptions));
                ui.end_row();
            }
        });
    }

    fn digital_output_row(&mut self, ui: &mut Ui, signal: usize) {
        let Ok(id) = u16::try_from(signal).map(SignalId) else {
            return;
        };
        let info = &self.description.signals[signal];
        let limit = info.max_toggle_hz.map(f64::from);
        let name = info.name.clone();
        let mode = self.snapshot.modes.get(signal).copied().unwrap_or_default();
        let lit = self.snapshot.is_on(id);
        let requested = self.requested_hz[signal];
        let setting = toggle::setting_limited(requested, self.cycle_rate_hz, limit);

        ui.label(self.short_name(signal));

        // A device owns this output: it is the only writer, so show it
        // read-only with the owner's name.
        if let Some(owner) = self.owner_name(signal) {
            ui.weak(format!("owned by {owner}"));
            ui.label("");
            ui.label("");
            ui.label("");
            lamp(ui, lit, OUTPUT_ON, &name);
            return;
        }

        // On/off: only meaningful in manual mode.
        let manual_on = match mode {
            OutputMode::Manual { on } => Some(on),
            OutputMode::Toggle { .. } => None,
        };
        let set = Access::signal(&self.access.set_digital, signal).map(str::to_owned);
        let toggle = Access::signal(&self.access.toggle, signal).map(str::to_owned);
        let hover = |r: Response, reason: &Option<String>| match reason {
            Some(reason) => r.on_disabled_hover_text(reason),
            None => r,
        };
        let text = if manual_on == Some(true) { "On" } else { "Off" };
        let button =
            Button::selectable(manual_on == Some(true), text).min_size(Vec2::new(44.0, 0.0));
        let response = ui.add_enabled(manual_on.is_some() && set.is_none(), button);
        if hover(response, &set).clicked() {
            let on = !manual_on.unwrap_or(false);
            self.send(Command::SetDigital {
                signal: id,
                mode: OutputMode::Manual { on },
            });
        }

        // Mode selector. Leaving toggle mode turns the output off.
        ui.horizontal(|ui| {
            let manual = ui.add_enabled(
                set.is_none(),
                Button::selectable(manual_on.is_some(), "Manual"),
            );
            if hover(manual, &set).clicked() && manual_on.is_none() {
                self.send(Command::SetDigital {
                    signal: id,
                    mode: OutputMode::Manual { on: false },
                });
            }
            let toggling = ui.add_enabled(
                toggle.is_none(),
                Button::selectable(manual_on.is_none(), "Toggle"),
            );
            if hover(toggling, &toggle).clicked() && manual_on.is_some() {
                self.send(Command::SetDigital {
                    signal: id,
                    mode: setting.mode(),
                });
            }
        });

        // Frequency. While toggling, a change that moves the half period is
        // sent at once; one that rounds to the same half period is not, so
        // the phase is not restarted for nothing.
        let field = DragValue::new(&mut self.requested_hz[signal])
            .range(toggle::MIN_HZ..=1000.0)
            .speed(0.1)
            .max_decimals(2)
            .suffix(" Hz");
        if ui.add_enabled(toggle.is_none(), field).changed() {
            let new = toggle::setting_limited(self.requested_hz[signal], self.cycle_rate_hz, limit);
            if let OutputMode::Toggle { half_period_cycles } = mode
                && half_period_cycles != new.half_period_cycles
            {
                self.send(Command::SetDigital {
                    signal: id,
                    mode: new.mode(),
                });
            }
        }

        ui.label(actual_text(&setting, requested));
        lamp(ui, lit, OUTPUT_ON, &name);
    }

    fn analog_output_row(&mut self, ui: &mut Ui, signal: usize) {
        let Ok(id) = u16::try_from(signal).map(SignalId) else {
            return;
        };
        let info = &self.description.signals[signal];
        let unit = info.unit.clone();
        let (lo, hi) = info.range.unwrap_or((0.0, 1.0));
        let actual = self.snapshot.eng.get(signal).copied().unwrap_or(0.0);
        let raw = self.snapshot.raw.get(signal).copied().unwrap_or(0);

        let name = ui.label(self.short_name(signal));
        // A device owns this output: it is the only writer, so show it
        // read-only with the owner's name. A slider here would also follow
        // the device's value and send it back as an edit.
        if let Some(owner) = self.owner_name(signal) {
            ui.weak(format!("owned by {owner}"));
            ui.label(value_text(actual, &unit));
            ui.weak(format!("{raw}"));
            return;
        }
        let mut value = self.setpoints[signal].unwrap_or(actual);
        let reason = Access::signal(&self.access.set_analog, signal).map(str::to_owned);
        // Beside the slider a field of its own: the slider's sends each digit
        // as it is typed, so that 0.405 would be 0 V first, and loses the
        // digits after it when the value comes back rounded.
        let mut sent = None;
        ui.horizontal(|ui| {
            let slider = Slider::new(&mut value, lo..=hi)
                .max_decimals(3)
                .show_value(false);
            let mut slid = ui.add_enabled(reason.is_none(), slider);
            let mut entered = value;
            let field = DragValue::new(&mut entered)
                .range(lo..=hi)
                .max_decimals(3)
                .speed(f64::from(hi - lo) / 1000.0)
                .suffix(suffix(&unit))
                .update_while_editing(false);
            let mut field = ui.add_enabled(reason.is_none(), field).labelled_by(name.id);
            if let Some(reason) = &reason {
                slid = slid.on_disabled_hover_text(reason);
                field = field.on_disabled_hover_text(reason);
            }
            // Dragged, or typed and Enter; clicking away sends nothing.
            let left = field.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Enter));
            if slid.changed() {
                sent = Some(value);
            } else if field.changed() && !left {
                sent = Some(entered);
            }
        });
        if let Some(value) = sent {
            self.set_analog(id, value);
        }
        ui.label(value_text(actual, &unit));
        ui.weak(format!("{raw}"));
    }

    fn analog_input_row(&self, ui: &mut Ui, signal: usize) {
        let info = &self.description.signals[signal];
        let value = self.snapshot.eng.get(signal).copied().unwrap_or(0.0);
        let raw = self.snapshot.raw.get(signal).copied().unwrap_or(0);
        let problem = self.problem(signal, info);

        ui.label(self.short_name(signal));
        let text = value_text(value, &info.unit);
        match &problem {
            // Greyed: the last value, not to be trusted.
            Some(_) => ui.weak(text),
            None => ui.label(text),
        };
        ui.weak(format!("{raw}"));
        match problem {
            Some(reason) => ui.colored_label(ui.visuals().warn_fg_color, reason),
            None => ui.weak("ok"),
        };
    }

    /// Why an input's value should not be trusted, if it should not.
    fn problem(&self, signal: usize, info: &SignalDescription) -> Option<String> {
        if self.snapshot.valid.get(signal).copied().unwrap_or(false) {
            return None;
        }
        if !self.snapshot.bus.wkc_ok {
            return Some("no process data".to_owned());
        }
        let set: Vec<String> = info
            .fault
            .iter()
            .filter(|f| self.snapshot.is_on(**f))
            .map(|f| {
                let short = self.short_name(f.index());
                // Of `stale.2`, an instrument's second read, the word.
                let word = |part: &&str| part.parse::<u32>().is_err();
                short.rsplit('.').find(word).unwrap_or(&short).to_owned()
            })
            .collect();
        Some(if set.is_empty() {
            "invalid".to_owned()
        } else {
            set.join(", ")
        })
    }

    fn lamps(&self, ui: &mut Ui, signals: &[usize]) {
        // Along the top: centred, each would stand lower than the one before.
        let row = Layout::left_to_right(Align::Min).with_main_wrap(true);
        let size = Vec2::new(ui.available_width(), 0.0);
        ui.allocate_ui_with_layout(size, row, |ui| {
            for signal in signals {
                let Ok(id) = u16::try_from(*signal).map(SignalId) else {
                    continue;
                };
                let info = &self.description.signals[*signal];
                // As wide as its name, so that one with no room left goes to
                // the next line.
                let name = WidgetText::from(self.short_name(*signal));
                let name = name.into_galley(
                    ui,
                    Some(TextWrapMode::Extend),
                    f32::INFINITY,
                    TextStyle::Body,
                );
                let size = Vec2::new(name.size().x, 0.0);
                ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                    ui.label(name);
                    lamp(ui, self.snapshot.is_on(id), INPUT_ON, &info.name);
                    // An instrument's bit is the last one read.
                    if !info.fault.is_empty()
                        && let Some(reason) = self.problem(*signal, info)
                    {
                        ui.colored_label(ui.visuals().warn_fg_color, reason);
                    }
                    if let Some(owner) = self.owner_name(*signal) {
                        ui.weak(owner);
                    }
                });
                ui.add_space(8.0);
            }
        });
    }

    /// Bus state, cycle timing, and counters.
    pub fn status_bar(&self, ui: &mut Ui, backend_label: &str) {
        let s = &self.snapshot;
        let t = &s.timing;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Backend: {backend_label}"));
            ui.separator();
            let bus = bus_text(&s.bus);
            if s.bus.is_operational() {
                ui.label(format!("Bus: {bus}"));
            } else {
                ui.colored_label(ui.visuals().warn_fg_color, format!("Bus: {bus}"));
            }
            ui.separator();
            ui.label(format!(
                "Cycle {:.2} ms (mean {:.2})",
                ms(t.nominal_period_ns),
                ms(t.period_mean_ns)
            ));
            ui.separator();
            ui.label(format!("Max latency {} µs", t.latency_max_ns / 1000));
            ui.separator();
            ui.label(format!("Overruns {}", t.overruns));
            if s.bus_losses > 0 {
                ui.separator();
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("Bus losses {}", s.bus_losses),
                );
            }
            if s.rejected_commands > 0 {
                ui.separator();
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("Rejected commands {}", s.rejected_commands),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.monospace(format!("#{}", s.cycle));
            });
        });
        if let Some(notice) = &self.notice {
            ui.colored_label(ui.visuals().error_fg_color, notice);
        }
    }
}

/// A striped grid with a header row.
fn grid(ui: &mut Ui, id: (&str, usize), titles: &[&str], rows: impl FnOnce(&mut Ui)) {
    Grid::new(id)
        .num_columns(titles.len())
        .spacing([12.0, 6.0])
        .striped(true)
        .show(ui, |ui| {
            for title in titles {
                ui.label(RichText::new(*title).strong());
            }
            ui.end_row();
            rows(ui);
        });
}

/// A round indicator, exposed to accessibility (and tests) as
/// "`name` on" / "`name` off".
fn lamp(ui: &mut Ui, on: bool, color: Color32, name: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
    let visuals = ui.visuals();
    let fill = if on {
        color
    } else {
        visuals.widgets.inactive.bg_fill
    };
    ui.painter().circle(
        rect.center(),
        8.0,
        fill,
        visuals.widgets.noninteractive.bg_stroke,
    );
    let label = format!("{name} {}", if on { "on" } else { "off" });
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &label));
    response
}

/// Where the value entered for `command` of device `n` is kept until it is
/// sent. An RF match has two commands that take one.
fn value_slot(
    values: &mut [[Option<f32>; 2]],
    n: usize,
    command: vc_api::DeviceCommand,
) -> Option<&mut Option<f32>> {
    let [first, second] = values.get_mut(n)?;
    Some(match command {
        vc_api::DeviceCommand::SetTune(_) => second,
        _ => first,
    })
}

fn kind_text(kind: vc_api::DeviceKind) -> &'static str {
    match kind {
        vc_api::DeviceKind::TwoPosition => "two-position",
        vc_api::DeviceKind::Valve => "valve",
        vc_api::DeviceKind::Gauge => "gauge",
        vc_api::DeviceKind::Mfc => "MFC",
        vc_api::DeviceKind::TurboPump => "turbo pump",
        vc_api::DeviceKind::RfGenerator => "RF generator",
        vc_api::DeviceKind::ThrottleValve => "throttle valve",
        vc_api::DeviceKind::TemperatureController => "temperature controller",
        vc_api::DeviceKind::Contactor => "contactor",
        vc_api::DeviceKind::RfMatch => "RF match",
        vc_api::DeviceKind::CryoPump => "cryo pump",
        vc_api::DeviceKind::GenevaIndexer => "Geneva indexer",
        vc_api::DeviceKind::RotationDrive => "rotation drive",
    }
}

/// " V", or nothing for a signal without a unit.
fn suffix(unit: &str) -> String {
    if unit.is_empty() {
        String::new()
    } else {
        format!(" {unit}")
    }
}

/// "5.000 V".
fn value_text(value: f32, unit: &str) -> String {
    format!("{value:.3}{}", suffix(unit))
}

/// "16.67 Hz", with a note when the request was out of range or over the
/// output's toggle limit.
fn actual_text(setting: &toggle::ToggleSetting, requested_hz: f64) -> String {
    let note = if !setting.clamped {
        ""
    } else if requested_hz > setting.actual_hz {
        " (max)"
    } else {
        " (min)"
    };
    format!("{:.2} Hz{note}", setting.actual_hz)
}

/// Short state of one slave for its heading.
pub fn slave_text(state: &SlaveState) -> String {
    if !state.online {
        return "offline".to_owned();
    }
    let al = match state.al_state {
        BusState::AL_INIT => "INIT",
        BusState::AL_PREOP => "PREOP",
        BusState::AL_SAFEOP => "SAFEOP",
        BusState::AL_OP => "OP",
        _ => "unknown state",
    };
    if state.operational {
        al.to_owned()
    } else {
        format!("{al}, not operational")
    }
}

/// Short bus description for the status bar.
pub fn bus_text(bus: &BusState) -> String {
    if !bus.link_up {
        return "link down".to_owned();
    }
    if bus.slaves_responding == 0 {
        return "no slaves responding".to_owned();
    }
    let names = [
        (BusState::AL_INIT, "INIT"),
        (BusState::AL_PREOP, "PREOP"),
        (BusState::AL_SAFEOP, "SAFEOP"),
        (BusState::AL_OP, "OP"),
    ];
    let states: Vec<&str> = names
        .iter()
        .filter(|(bit, _)| bus.al_states & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    let states = if states.is_empty() {
        "unknown state".to_owned()
    } else {
        states.join("+")
    };
    let wkc = if bus.wkc_ok {
        ""
    } else {
        ", working counter error"
    };
    format!("{states}, {} slaves{wkc}", bus.slaves_responding)
}

fn ms(ns: u64) -> f64 {
    ns as f64 / 1e6
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::{Duration, Instant};

    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use vc_api::local;
    use vc_config::{BENCH_CONFIG, Catalogue, resolve};
    use vc_rt::RunnerConfig;
    use vc_sim::SimBackend;

    use std::ops::{Deref, DerefMut};

    use super::*;

    const RATE_HZ: f64 = 100.0;

    /// A panel over a real runner, as `vc-bench` hosts it.
    struct BenchApp {
        panel: Panel,
        gateway: Gateway,
        session: Session,
        /// Dropped with the app; dropping it runs the shutdown cycles.
        _runner: Option<vc_rt::RunnerHandle>,
        label: String,
    }

    impl BenchApp {
        fn new(
            client: vc_api::local::ClientEnd,
            runner: Option<vc_rt::RunnerHandle>,
            label: String,
            cycle_rate_hz: f64,
        ) -> Self {
            BenchApp {
                panel: Panel::new(client.description().clone(), cycle_rate_hz),
                gateway: Gateway::new(
                    client,
                    vc_gateway::Policy::defaults(),
                    "test",
                    cycle_rate_hz,
                ),
                session: Session::login(vc_api::Level::Admin),
                _runner: runner,
                label,
            }
        }

        fn show(&mut self, ui: &mut Ui) {
            self.panel
                .show(ui, &mut self.gateway, &self.session, &self.label, false);
        }
    }

    impl Deref for BenchApp {
        type Target = Panel;
        fn deref(&self) -> &Panel {
            &self.panel
        }
    }

    impl DerefMut for BenchApp {
        fn deref_mut(&mut self) -> &mut Panel {
            &mut self.panel
        }
    }

    /// The panel over a real runner on a simulated bus with loopback.
    /// `forced` holds inputs at a raw value.
    fn harness_for(
        text: &str,
        catalogue: &Catalogue,
        forced: &[(&str, i32)],
    ) -> Harness<'static, BenchApp> {
        let bus = resolve("test.toml", text, catalogue).unwrap();
        let mut sim = SimBackend::new(&bus, true);
        for (name, raw) in forced {
            sim.force_input(bus.signal(name).unwrap(), Some(*raw));
        }
        harness_on(sim, &bus)
    }

    /// The panel over a real runner on `sim`.
    fn harness_on(sim: SimBackend, bus: &vc_config::ResolvedBus) -> Harness<'static, BenchApp> {
        let (client, core) = local::link(vc_io::describe(bus), 64);
        let config = RunnerConfig::for_bus(bus);
        let runner = vc_rt::spawn(sim, bus, core, config).unwrap();
        let app = BenchApp::new(client, Some(runner), "sim (loopback)".into(), RATE_HZ);
        Harness::builder()
            .with_size(Vec2::new(800.0, 1500.0))
            .build_ui_state(|ui, app: &mut BenchApp| app.show(ui), app)
    }

    /// The bench bus.
    fn harness() -> Harness<'static, BenchApp> {
        harness_for(BENCH_CONFIG, &Catalogue::builtin().unwrap(), &[])
    }

    fn id(h: &Harness<'static, BenchApp>, name: &str) -> SignalId {
        h.state().description.signal(name).unwrap()
    }

    /// Step frames until `done` holds for the shown snapshot. It gives up
    /// after 500 cycles, 5 s at their rate, however long a slow machine takes
    /// for them; or when no cycle has come for 10 s, as the thread has stopped.
    fn settle(h: &mut Harness<'static, BenchApp>, done: impl Fn(&Snapshot) -> bool) {
        let last_cycle = h.state().snapshot.cycle + 500;
        let (mut cycle, mut came) = (0, Instant::now());
        loop {
            h.step();
            let s = &h.state().snapshot;
            if done(s) {
                h.step();
                return;
            }
            assert!(s.cycle < last_cycle, "not in 500 cycles: {s:?}");
            if s.cycle != cycle {
                (cycle, came) = (s.cycle, Instant::now());
            }
            let still = came.elapsed();
            assert!(still < Duration::from_secs(10), "no more cycles: {s:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn every_slave_has_a_group() {
        let mut h = harness();
        settle(&mut h, |s| s.cycle > 0);
        for title in [
            "0 · coupler — EK1100",
            "1 · do — EL2008",
            "2 · di — EL1008",
            "3 · ai — EL3062",
            "4 · ao — EL4002",
            "5 · tc — EL3314",
            "6 · relay — EL2624",
        ] {
            h.get_by_label(title);
        }
        h.get_by_label("No process data.");
        // Twelve digital outputs, all off.
        assert_eq!(h.get_all_by_label("Off").count(), 12);
        assert_eq!(h.get_all_by_label("Status bits").count(), 2);
    }

    #[test]
    fn clicking_an_output_lights_its_loopback_input() {
        let mut h = harness();
        settle(&mut h, |s| s.cycle > 0);
        let (di1, di6) = (id(&h, "di.ch1"), id(&h, "di.ch6"));

        h.get_all_by_label("Off").next().unwrap().click();
        settle(&mut h, |s| s.is_on(di1));
        h.get_by_label("do.ch1 on");
        h.get_by_label("di.ch1 on");
        // Not inputs 2 and 3: they are the switches of a valve on output 1.
        h.get_by_label("di.ch4 off");
        h.get_by_label("On").click();
        settle(&mut h, |s| !s.is_on(di1));
        h.get_by_label("do.ch1 off");

        // The second relay is the tenth output and is wired to input 6.
        h.get_all_by_label("Off").nth(9).unwrap().click();
        settle(&mut h, |s| s.is_on(di6));
        h.get_by_label("relay.ch2 on");
        h.get_by_label("di.ch6 on");
    }

    #[test]
    fn toggling_shows_actual_frequency() {
        let mut h = harness();
        let (do1, do2, do3) = (id(&h, "do.ch1"), id(&h, "do.ch2"), id(&h, "do.ch3"));
        let (relay1, di1) = (id(&h, "relay.ch1"), id(&h, "di.ch1"));
        h.state_mut().requested_hz[do1.index()] = 16.7;
        h.state_mut().requested_hz[do2.index()] = 80.0;
        h.state_mut().requested_hz[do3.index()] = 0.001;
        // A relay is limited to 1 Hz by its catalogue entry.
        h.state_mut().requested_hz[relay1.index()] = 20.0;
        h.step();
        h.get_by_label("16.67 Hz");
        h.get_by_label("50.00 Hz (max)");
        h.get_by_label("0.01 Hz (min)");
        h.get_by_label("1.00 Hz (max)");

        h.get_all_by_label("Toggle").next().unwrap().click();
        let toggling = OutputMode::Toggle {
            half_period_cycles: 3,
        };
        settle(&mut h, |s| s.modes[do1.index()] == toggling);
        // Toggling at 16.67 Hz: the loopback input changes level.
        let seen = [Cell::new(false), Cell::new(false)];
        settle(&mut h, |s| {
            seen[usize::from(s.is_on(di1))].set(true);
            seen.iter().all(Cell::get)
        });

        // Back to manual leaves the output off.
        h.get_all_by_label("Manual").next().unwrap().click();
        settle(&mut h, |s| {
            s.modes[do1.index()] == OutputMode::Manual { on: false } && !s.is_on(do1)
        });

        // The relay toggles at its limit, not at the 20 Hz asked for.
        h.get_all_by_label("Toggle").nth(8).unwrap().click();
        let limited = OutputMode::Toggle {
            half_period_cycles: 50,
        };
        settle(&mut h, |s| s.modes[relay1.index()] == limited);
    }

    #[test]
    fn analog_output_reads_back_in_engineering_units() {
        let mut h = harness();
        settle(&mut h, |s| s.cycle > 0);
        let (ao1, ai1, ai2) = (
            id(&h, "ao.ch1.value"),
            id(&h, "ai.ch1.value"),
            id(&h, "ai.ch2.value"),
        );
        h.state_mut().set_analog(ao1, 7.5);
        settle(&mut h, |s| (s.eng[ai1.index()] - 7.5).abs() < 0.001);
        let s = &h.state().snapshot;
        assert!((s.eng[ao1.index()] - 7.5).abs() < 0.001);
        assert_eq!(s.raw[ai2.index()], 0);
        // Shown once as the output's actual value and once as the input.
        assert_eq!(h.get_all_by_label("7.500 V").count(), 2);
    }

    /// Typed digit by digit, a value goes to the output once, whole, on
    /// Enter; Esc or clicking away sends nothing.
    #[test]
    fn a_typed_analog_output_is_sent_whole_on_enter() {
        let mut h = harness();
        settle(&mut h, |s| s.cycle > 0);
        let ao1 = id(&h, "ao.ch1.value");
        let typed = |h: &mut Harness<'static, BenchApp>, text: &str, end: Option<egui::Key>| {
            let field = egui::accesskit::Role::SpinButton;
            h.get_by_role_and_label(field, "ch1.value").focus();
            h.step();
            h.step();
            let before = h.state().setpoints[ao1.index()];
            for c in text.chars() {
                let focused = h.get_by(|n| n.is_focused());
                focused.type_text(&c.to_string());
                // Long enough for the task to have it, were it sent.
                for _ in 0..5 {
                    h.step();
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert_eq!(h.state().setpoints[ao1.index()], before, "sent at {c}");
            }
            match end {
                Some(key) => h.key_press(key),
                None => h.get_by_label("4 · ao — EL4002").click(),
            }
            h.step();
            h.step();
        };
        typed(&mut h, "0.405", Some(egui::Key::Enter));
        settle(&mut h, |s| (s.eng[ao1.index()] - 0.405).abs() < 0.001);
        assert_eq!(h.state().setpoints[ao1.index()], Some(0.405));
        typed(&mut h, "9.5", Some(egui::Key::Escape));
        assert_eq!(h.state().setpoints[ao1.index()], Some(0.405));
        typed(&mut h, "9.5", None);
        assert_eq!(h.state().setpoints[ao1.index()], Some(0.405));
        typed(&mut h, "0.411", Some(egui::Key::Enter));
        assert_eq!(h.state().setpoints[ao1.index()], Some(0.411));
    }

    #[test]
    fn all_off_clears_everything() {
        let mut h = harness();
        settle(&mut h, |s| s.cycle > 0);
        let (do1, do5, ao2) = (id(&h, "do.ch1"), id(&h, "do.ch5"), id(&h, "ao.ch2.value"));
        h.get_all_by_label("Off").next().unwrap().click();
        h.step();
        h.get_all_by_label("Toggle").nth(4).unwrap().click();
        h.state_mut().set_analog(ao2, 10.0);
        settle(&mut h, |s| {
            s.is_on(do1)
                && matches!(s.modes[do5.index()], OutputMode::Toggle { .. })
                && s.raw[ao2.index()] == 32767
        });

        h.get_by_label("All off").click();
        settle(&mut h, |s| {
            s.modes
                .iter()
                .all(|m| *m == OutputMode::Manual { on: false })
                && !s.is_on(do1)
                && s.raw[ao2.index()] == 0
        });
        assert_eq!(h.state().setpoints[ao2.index()], None);
    }

    #[test]
    fn an_input_with_a_fault_bit_set_is_shown_invalid_with_the_reason() {
        let forced = [("tc.ch3.error", 1), ("tc.ch1.value", 281)];
        let mut h = harness_for(BENCH_CONFIG, &Catalogue::builtin().unwrap(), &forced);
        let (tc1, tc3) = (id(&h, "tc.ch1.value"), id(&h, "tc.ch3.value"));
        settle(&mut h, |s| s.raw[tc1.index()] == 281);
        assert!(h.state().snapshot.valid[tc1.index()]);
        assert!(!h.state().snapshot.valid[tc3.index()]);
        h.get_by_label("28.100 °C");
        // One channel shows the fault bit's name; the other five analog
        // inputs are fine.
        h.get_by_label("error");
        assert_eq!(h.get_all_by_label("ok").count(), 5);
    }

    #[test]
    fn a_different_bus_and_a_new_terminal_type_need_no_code() {
        // A terminal type that is not in the built-in catalogue.
        let mut catalogue = Catalogue::builtin().unwrap();
        let loop_card = r#"
            name = "ACME-2AO"
            vendor_id = 0x999
            product_code = 0x2
            [[sync]]
            index = 2
            direction = "output"
            watchdog = true
            [[sync.pdo]]
            index = 0x1600
            entries = [
                { index = 0x7000, sub = 1, bits = 16, signal = "loop1" },
                { index = 0x7000, sub = 2, bits = 1, signal = "enable" },
            ]
            [signal.loop1]
            type = "u16"
            scale = { raw = [0, 65535], eng = [4.0, 20.0], unit = "mA" }
        "#;
        catalogue.add_str("acme.toml", loop_card).unwrap();
        let text = r#"
            [[slave]]
            position = 0
            type = "EL1008"
            name = "switches"
            [[slave]]
            position = 1
            type = "ACME-2AO"
            name = "valve"
            [slave.signal.loop1]
            name = "position"
            [[sim.link]]
            from = "valve.enable"
            to = "switches.ch8"
        "#;
        let mut h = harness_for(text, &catalogue, &[]);
        settle(&mut h, |s| s.cycle > 0);
        h.get_by_label("0 · switches — EL1008");
        h.get_by_label("1 · valve — ACME-2AO");
        h.get_by_label_contains("Bus: OP, 2 slaves");
        // The analog output rests at the bottom of its 4-20 mA range.
        h.get_by_label("4.000 mA");
        let position = id(&h, "valve.position");
        h.state_mut().set_analog(position, 12.0);
        settle(&mut h, |s| s.raw[position.index()] == 32768);
        h.get_by_label("12.000 mA");

        // Its one digital output is the only one on this bus.
        let switch = id(&h, "switches.ch8");
        h.get_by_label("Off").click();
        settle(&mut h, |s| s.is_on(switch));
        h.get_by_label("valve.enable on");
        h.get_by_label("switches.ch8 on");
    }

    #[test]
    fn status_bar() {
        let mut h = harness();
        settle(&mut h, |s| s.cycle > 0);
        h.get_by_label_contains("Backend: sim (loopback)");
        h.get_by_label_contains("Bus: OP, 7 slaves");
        h.get_by_label_contains("Cycle 10.00 ms");
        h.get_by_label_contains("Overruns");
        assert!(h.query_by_label_contains("Rejected commands").is_none());

        // A command for a signal that does not exist is counted and shown.
        let bad = Command::SetAnalog {
            signal: SignalId(9999),
            value: 1.0,
        };
        h.state_mut().send(bad);
        settle(&mut h, |s| s.rejected_commands == 1);
        h.get_by_label_contains("Rejected commands 1");
    }

    #[test]
    fn a_lost_bus_is_reported_and_outputs_go_off() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use vc_api::{BusState, OutputMode};
        use vc_io::IoBackend;

        /// The simulator, with the working counter under the test's control.
        struct Pullable {
            sim: SimBackend,
            plugged: Arc<AtomicBool>,
        }
        impl IoBackend for Pullable {
            fn receive(&mut self) {
                self.sim.receive();
            }
            fn read_inputs(&self, image: &mut [i32]) {
                self.sim.read_inputs(image);
            }
            fn write_outputs(&mut self, image: &[i32]) {
                self.sim.write_outputs(image);
            }
            fn send(&mut self) {
                self.sim.send();
            }
            fn bus_state(&self) -> BusState {
                let plugged = self.plugged.load(Ordering::Relaxed);
                BusState {
                    link_up: plugged,
                    wkc_ok: plugged,
                    ..self.sim.bus_state()
                }
            }
            fn bus_time(&self) -> vc_io::BusTime {
                self.sim.bus_time()
            }
        }

        let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
        let plugged = Arc::new(AtomicBool::new(true));
        let backend = Pullable {
            sim: SimBackend::new(&bus, true),
            plugged: Arc::clone(&plugged),
        };
        let (client, core) = local::link(vc_io::describe(&bus), 64);
        let runner = vc_rt::spawn(backend, &bus, core, RunnerConfig::for_bus(&bus)).unwrap();
        let app = BenchApp::new(client, Some(runner), "sim".into(), RATE_HZ);
        let mut h = Harness::builder()
            .with_size(Vec2::new(800.0, 1500.0))
            .build_ui_state(|ui, app: &mut BenchApp| app.show(ui), app);

        let out = id(&h, "do.ch1");
        h.state_mut().send(Command::SetDigital {
            signal: out,
            mode: OutputMode::Manual { on: true },
        });
        settle(&mut h, |s| s.is_on(out));
        assert!(h.query_by_label_contains("Bus losses").is_none());

        plugged.store(false, Ordering::Relaxed);
        settle(&mut h, |s| s.bus_losses == 1);
        assert!(!h.state().snapshot.is_on(out));
        h.get_by_label_contains("Bus: link down");
        h.get_by_label_contains("Bus losses 1");
        h.get_by_label_contains("every output was switched off");

        // Back again: still off until commanded.
        plugged.store(true, Ordering::Relaxed);
        settle(&mut h, |s| s.bus.wkc_ok);
        let cycle = h.state().snapshot.cycle;
        settle(&mut h, |s| s.cycle > cycle + 5);
        assert!(!h.state().snapshot.is_on(out));
    }

    #[test]
    fn slave_headings_show_their_state() {
        let mut h = harness();
        settle(&mut h, |s| s.slaves.iter().all(|s| s.operational));
        h.get_by_label_contains("5 · tc — EL3314");
        assert!(h.query_by_label_contains("not operational").is_none());

        let op = SlaveState::OP;
        assert_eq!(slave_text(&op), "OP");
        assert_eq!(slave_text(&SlaveState::default()), "offline");
        let preop = SlaveState {
            operational: false,
            al_state: BusState::AL_PREOP,
            ..op
        };
        assert_eq!(slave_text(&preop), "PREOP, not operational");
    }

    #[test]
    fn bus_text_cases() {
        let op = BusState {
            link_up: true,
            slaves_responding: 3,
            al_states: BusState::AL_OP,
            wkc_ok: true,
        };
        assert_eq!(bus_text(&op), "OP, 3 slaves");
        assert_eq!(
            bus_text(&BusState {
                wkc_ok: false,
                ..op
            }),
            "OP, 3 slaves, working counter error"
        );
        assert_eq!(
            bus_text(&BusState {
                al_states: BusState::AL_PREOP | BusState::AL_OP,
                ..op
            }),
            "PREOP+OP, 3 slaves"
        );
        assert_eq!(
            bus_text(&BusState { al_states: 0, ..op }),
            "unknown state, 3 slaves"
        );
        assert_eq!(
            bus_text(&BusState {
                slaves_responding: 0,
                ..op
            }),
            "no slaves responding"
        );
        assert_eq!(bus_text(&BusState::default()), "link down");
    }

    #[test]
    fn actual_text_cases() {
        let text = |hz: f64, limit| actual_text(&toggle::setting_limited(hz, RATE_HZ, limit), hz);
        assert_eq!(text(10.0, None), "10.00 Hz");
        assert_eq!(text(500.0, None), "50.00 Hz (max)");
        assert_eq!(text(0.0, None), "0.01 Hz (min)");
        assert_eq!(text(5.0, Some(1.0)), "1.00 Hz (max)");
        assert_eq!(text(0.5, Some(1.0)), "0.50 Hz");
    }

    // --- devices ---

    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use vc_config::BENCH_DEVICES;
    use vc_io::IoBackend;

    /// The simulator, with `signal` held at 0 while `hold` is set.
    struct Held {
        sim: SimBackend,
        signal: usize,
        hold: Arc<AtomicBool>,
    }

    impl IoBackend for Held {
        fn receive(&mut self) {
            let hold = self.hold.load(Ordering::Relaxed);
            self.sim.force_input(self.signal, hold.then_some(0));
            self.sim.receive();
        }
        fn read_inputs(&self, image: &mut [i32]) {
            self.sim.read_inputs(image);
        }
        fn write_outputs(&mut self, image: &[i32]) {
            self.sim.write_outputs(image);
        }
        fn send(&mut self) {
            self.sim.send();
        }
        fn bus_state(&self) -> BusState {
            self.sim.bus_state()
        }
        fn bus_time(&self) -> vc_io::BusTime {
            self.sim.bus_time()
        }
    }

    /// The bench with its valve. `hold` holds the open switch off.
    fn device_harness(open_timeout_ms: u32) -> (Harness<'static, BenchApp>, Arc<AtomicBool>) {
        let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
        let text = BENCH_DEVICES.replace(
            "open_timeout_ms = 2000",
            &format!("open_timeout_ms = {open_timeout_ms}"),
        );
        let devices = vc_config::resolve_devices("devices.toml", &text, &bus).unwrap();
        let hold = Arc::new(AtomicBool::new(false));
        let backend = Held {
            sim: SimBackend::new(&bus, true),
            signal: bus.signal("di.ch2").unwrap(),
            hold: Arc::clone(&hold),
        };
        let (client, core) = local::link(vc_io::describe_with_devices(&bus, &devices), 64);
        let runner =
            vc_rt::spawn_with_devices(backend, &bus, &devices, core, RunnerConfig::for_bus(&bus))
                .unwrap();
        let app = BenchApp::new(client, Some(runner), "sim".into(), RATE_HZ);
        let h = Harness::builder()
            .with_size(Vec2::new(1200.0, 1500.0))
            .build_ui_state(|ui, app: &mut BenchApp| app.show(ui), app);
        (h, hold)
    }

    fn valve_state(s: &Snapshot) -> Option<vc_device::ValveState> {
        match s.devices.first() {
            Some(vc_api::DeviceStatus::Valve(v)) => Some(v.state),
            _ => None,
        }
    }

    fn button<'h>(h: &'h Harness<'static, BenchApp>, label: &'h str) -> egui_kittest::Node<'h> {
        h.get_by_role_and_label(egui::Role::Button, label)
    }

    fn state_label<'h>(
        h: &'h Harness<'static, BenchApp>,
        label: &'h str,
    ) -> egui_kittest::Node<'h> {
        h.get_by_role_and_label(egui::Role::Label, label)
    }

    #[test]
    fn clicking_open_shows_opening_then_open_with_a_time() {
        use vc_device::ValveState;
        let (mut h, _hold) = device_harness(2000);
        settle(&mut h, |s| s.cycle > 0);
        h.get_by_label("Devices");
        h.get_by_label("v1 (valve)");
        state_label(&h, "Closed");
        // Only the commands the valve takes, Reset not yet usable.
        assert!(!button(&h, "Open").accesskit_node().is_disabled());
        assert!(button(&h, "Reset").accesskit_node().is_disabled());

        button(&h, "Open").click();
        settle(&mut h, |s| valve_state(s) == Some(ValveState::Opening));
        state_label(&h, "Opening");
        h.get_by_label_contains(" / 2.00 s");
        settle(&mut h, |s| valve_state(s) == Some(ValveState::Open));
        state_label(&h, "Open");
        h.get_by_label_contains("open 0.30 s");
        // The simulated switch lamps follow.
        h.get_by_label("di.ch2 on");
        h.get_by_label("di.ch3 off");

        button(&h, "Close").click();
        settle(&mut h, |s| valve_state(s) == Some(ValveState::Closed));
        h.get_by_label_contains("open 0.30 s · close 0.30 s");
    }

    #[test]
    fn a_held_switch_shows_the_fault_and_only_reset_works() {
        use vc_device::ValveState;
        let (mut h, hold) = device_harness(200);
        settle(&mut h, |s| s.cycle > 0);
        hold.store(true, Ordering::Relaxed);

        button(&h, "Open").click();
        settle(&mut h, |s| valve_state(s) == Some(ValveState::Fault));
        state_label(&h, "Fault: OpenTimeout");
        h.get_by_label_contains("timed out after 0.20 s");
        assert!(button(&h, "Open").accesskit_node().is_disabled());
        assert!(button(&h, "Close").accesskit_node().is_disabled());
        assert!(!button(&h, "Reset").accesskit_node().is_disabled());

        // Switch released: Reset returns the valve to service.
        hold.store(false, Ordering::Relaxed);
        button(&h, "Reset").click();
        settle(&mut h, |s| valve_state(s) == Some(ValveState::Closed));
        assert!(!button(&h, "Open").accesskit_node().is_disabled());
        assert!(button(&h, "Reset").accesskit_node().is_disabled());
    }

    #[test]
    fn a_devices_signals_are_read_only_with_the_owners_name() {
        let (mut h, _hold) = device_harness(2000);
        settle(&mut h, |s| s.cycle > 0);
        h.get_by_label("owned by v1");
        // Twelve output rows, one of them owned: eleven have an On/Off button.
        assert_eq!(h.get_all_by_label("Off").count(), 11);
        // The two switch lamps name their owner.
        assert_eq!(h.get_all_by_label("v1").count(), 2);
        h.get_by_label("do.ch1 off");
    }

    /// The registers of an instrument are commanded from here; the bytes of
    /// the port's handshake are not (Goal 17).
    #[test]
    fn a_serial_ports_own_outputs_are_read_only() {
        let text = r#"
            [[slave]]
            position = 0
            type = "EL6021"
            name = "com"
            port = { protocol = "modbus-rtu", baud = 9600, frame = "8E1" }
            [[instrument]]
            name = "tc_chuck"
            port = "com"
            address = 1
            type = "E5CC"
            param = { decimals = 1 }
        "#;
        let mut h = harness_for(text, &Catalogue::builtin().unwrap(), &[]);
        settle(&mut h, |s| {
            s.instruments[0].link == vc_api::InstrumentLink::Answering
        });
        // The control word and the 22 bytes, folded away until asked for.
        assert!(h.query_by_label("owned by the serial port").is_none());
        h.get_by_label("Port data").click();
        for _ in 0..30 {
            h.step();
        }
        assert_eq!(h.get_all_by_label("owned by the serial port").count(), 23);
        // `run` is the one digital output.
        h.get_by_label("Off").click();
        let run = id(&h, "tc_chuck.run");
        settle(&mut h, |s| s.is_on(run));
    }

    /// Goal 17 step 17.11: two instruments, one of them without power. The
    /// one is lost and what was read from it is marked; the other answers.
    #[test]
    fn ports_and_instruments_say_which_one_is_lost() {
        let text = r#"
            [[slave]]
            position = 0
            type = "EL6021"
            name = "com"
            port = { protocol = "modbus-rtu", baud = 9600, frame = "8E1" }
            [[instrument]]
            name = "tc_chuck"
            port = "com"
            address = 1
            type = "E5CC"
            param = { decimals = 1 }
            [[instrument]]
            name = "tc_lid"
            port = "com"
            address = 2
            type = "E5CC"
            param = { decimals = 1 }
        "#;
        let bus = resolve("test.toml", text, &Catalogue::builtin().unwrap()).unwrap();
        let mut sim = SimBackend::new(&bus, true);
        let silent = vc_sim::Fault::on_instrument(1, vc_sim::FaultKind::Silent, None);
        sim.set_fault(silent).unwrap();
        let mut h = harness_on(sim, &bus);
        h.set_size(Vec2::new(1000.0, 1200.0));
        settle(&mut h, |s| {
            s.instruments[0].link == InstrumentLink::Answering
                && s.instruments[0].round.0 > 0
                && s.instruments[1].link == InstrumentLink::Lost
        });
        h.get_by_label("Serial ports");
        h.get_by_label("1 of 2 answering");
        h.get_by_label("tc_chuck (E5CC)");
        h.get_by_label("com, address 1");
        h.get_by_label("Answering");
        h.get_by_label("tc_lid (E5CC)");
        h.get_by_label("com, address 2");
        h.get_by_label("Lost");
        // Only the lost one has no poll time.
        h.get_by_label("—");
        let status = h.state().snapshot.instruments[1];
        assert!(status.timeouts > 0);

        // Its bits are marked as its values are.
        let marked = h.query_all_by_label("stale").count();
        assert!(marked > 0);
        h.get_by_label("Status bits").click();
        // The section opens with an animation.
        for _ in 0..30 {
            h.step();
        }
        assert!(h.query_all_by_label("stale").count() > marked);
        // Every bit is inside the window, on as many lines as it takes.
        let bits = h.query_all_by_label_contains("tc_lid.status.");
        let right = bits.map(|b| b.rect().right()).fold(0.0, f32::max);
        assert!(right > 0.0 && right <= 1000.0, "{right}");
    }

    #[test]
    fn without_a_port_there_is_no_serial_section() {
        let mut h = harness();
        settle(&mut h, |s| s.cycle > 0);
        assert!(h.query_by_label("Serial ports").is_none());
        assert!(h.query_by_label("Instruments").is_none());
    }

    #[test]
    fn without_devices_there_is_no_devices_section() {
        let mut h = harness();
        settle(&mut h, |s| s.cycle > 0);
        assert!(h.query_by_label("Devices").is_none());
        assert!(h.query_by_label_contains("owned by").is_none());
    }

    #[test]
    fn enter_in_an_mfc_rows_setpoint_sends_it() {
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bench-mfc.toml", vc_config::BENCH_MFC_CONFIG, &catalogue).unwrap();
        let devices =
            vc_config::resolve_devices("mfc.toml", vc_config::BENCH_MFC_DEVICES, &bus).unwrap();
        let (client, core) = local::link(vc_io::describe_with_devices(&bus, &devices), 64);
        let sim = SimBackend::new(&bus, true);
        let runner =
            vc_rt::spawn_with_devices(sim, &bus, &devices, core, RunnerConfig::for_bus(&bus))
                .unwrap();
        let app = BenchApp::new(client, Some(runner), "sim".into(), RATE_HZ);
        let mut h = Harness::builder()
            .with_size(Vec2::new(1200.0, 1500.0))
            .build_ui_state(|ui, app: &mut BenchApp| app.show(ui), app);
        settle(&mut h, |s| s.cycle > 0);
        let field = || egui::Role::SpinButton;
        h.get_by_role_and_label(field(), "setpoint").focus();
        h.step();
        h.get_by_role_and_label(field(), "setpoint").type_text("80");
        h.step();
        // The field still has focus: Enter goes to it.
        h.key_press(egui::Key::Enter);
        let setpoint = |s: &Snapshot| match s.devices.first() {
            Some(vc_api::DeviceStatus::Mfc(m)) => m.setpoint,
            _ => 0.0,
        };
        settle(&mut h, |s| setpoint(s) == 80.0);
        let ids: Vec<_> = h
            .state()
            .gateway
            .records()
            .iter()
            .map(|r| (r.command.map(vc_api::CommandId::as_str), r.value))
            .collect();
        assert_eq!(
            ids,
            [(Some("mfc.set_flow"), Some(80.0))],
            "sent once, by Enter"
        );
    }

    #[test]
    fn an_mfc_row_sends_the_setpoint_typed_beside_its_button() {
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bench-mfc.toml", vc_config::BENCH_MFC_CONFIG, &catalogue).unwrap();
        let devices =
            vc_config::resolve_devices("mfc.toml", vc_config::BENCH_MFC_DEVICES, &bus).unwrap();
        let (client, core) = local::link(vc_io::describe_with_devices(&bus, &devices), 64);
        let sim = SimBackend::new(&bus, true);
        let runner =
            vc_rt::spawn_with_devices(sim, &bus, &devices, core, RunnerConfig::for_bus(&bus))
                .unwrap();
        let app = BenchApp::new(client, Some(runner), "sim".into(), RATE_HZ);
        let mut h = Harness::builder()
            .with_size(Vec2::new(1200.0, 1500.0))
            .build_ui_state(|ui, app: &mut BenchApp| app.show(ui), app);
        settle(&mut h, |s| s.cycle > 0);
        h.get_by_label("mfc1 (MFC)");
        h.get_by_label("0.0 / 0.0 sccm");
        h.get_by_role_and_label(egui::Role::SpinButton, "setpoint")
            .focus();
        h.step();
        h.get_by_role_and_label(egui::Role::SpinButton, "setpoint")
            .type_text("125");
        h.step();
        button(&h, "Set flow").click();
        let mfc = |s: &Snapshot| match s.devices.first() {
            Some(vc_api::DeviceStatus::Mfc(m)) => Some(*m),
            _ => None,
        };
        settle(&mut h, |s| {
            mfc(s).is_some_and(|m| m.state == vc_device::MfcState::Controlling)
        });
        assert_eq!(mfc(&h.state().snapshot).unwrap().setpoint, 125.0);
        h.get_by_label_contains("settled in");

        // The MFC owns its setpoint output: shown read-only, and moving it
        // sends nothing of the panel's own (found on the target, 5.9).
        h.get_by_label("owned by mfc1");
        let records = h.state().gateway.records();
        let ids: Vec<_> = records
            .iter()
            .map(|r| r.command.map(vc_api::CommandId::as_str))
            .collect();
        assert_eq!(ids, [Some("mfc.set_flow")], "{records:?}");
        assert_eq!(h.state().snapshot.rejected_commands, 0);
    }

    /// The bench as a small tool with its behaviors (Goal 7).
    fn systems_harness() -> Harness<'static, BenchApp> {
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bench-mfc.toml", vc_config::BENCH_MFC_CONFIG, &catalogue).unwrap();
        let devices =
            vc_config::resolve_devices("devices.toml", vc_config::BENCH_TOOL_DEVICES, &bus)
                .unwrap();
        let sources: Vec<_> = vc_config::BENCH_BEHAVIORS
            .iter()
            .map(|(owner, text)| vc_config::BehaviorSource {
                owner,
                file: owner,
                text,
            })
            .collect();
        let behaviors = vc_config::resolve_behaviors(&sources, &devices, &bus).unwrap();
        let description = vc_io::describe_tool(&bus, &devices, &behaviors);
        let (client, core) = local::link(description, 64);
        // v1's closed switch held on, as the bench plays it from do.ch3:
        // otherwise v1 times out closing and its fault fails every
        // behavior of the system (D76).
        let mut sim = SimBackend::new(&bus, true);
        sim.force_input(bus.signal("di.ch3").unwrap(), Some(1));
        let runner = vc_rt::spawn_with_behaviors(
            sim,
            &bus,
            &devices,
            &behaviors,
            core,
            RunnerConfig::for_bus(&bus),
        )
        .unwrap();
        let app = BenchApp::new(client, Some(runner), "sim".into(), RATE_HZ);
        Harness::builder()
            .with_size(Vec2::new(1600.0, 2000.0))
            .build_ui_state(|ui, app: &mut BenchApp| app.show(ui), app)
    }

    fn bench_status(s: &Snapshot) -> OwnerStatus {
        // The tool comes first, then the bench system.
        s.owners.get(1).copied().unwrap_or_default()
    }

    /// The behavior the picker shows.
    fn picker(h: &Harness<'static, BenchApp>) -> Option<String> {
        h.get_by_role_and_label(egui::Role::ComboBox, "behavior")
            .accesskit_node()
            .value()
    }

    #[test]
    fn a_system_row_switches_mode_and_starts_and_stops_a_behavior() {
        let mut h = systems_harness();
        settle(&mut h, |s| s.cycle > 0);
        h.get_by_label("Systems");
        h.get_by_label("Bench");
        state_label(&h, "unknown");
        // The tool has no behaviors on the bench: no row of its own.
        assert!(h.query_by_label("Tool").is_none());
        // In Manual the system runs nothing.
        assert!(button(&h, "Start behavior").accesskit_node().is_disabled());
        for act in ["Abort behavior", "Retry behavior", "Halt behavior"] {
            assert!(button(&h, act).accesskit_node().is_disabled(), "{act}");
        }
        assert!(
            h.get_all_by_label("Open")
                .all(|b| !b.accesskit_node().is_disabled())
        );

        h.get_by_label("Behavior mode").click();
        settle(&mut h, |s| bench_status(s).mode == Mode::Behavior);
        // In Behavior people's device commands are refused.
        assert!(
            h.get_all_by_label("Open")
                .all(|b| b.accesskit_node().is_disabled())
        );
        assert!(!button(&h, "Start behavior").accesskit_node().is_disabled());

        // The first behavior is picked: Exercise once.
        assert_eq!(picker(&h).as_deref(), Some("Exercise once"));
        button(&h, "Start behavior").click();
        settle(&mut h, |s| bench_status(s).run == RunStatus::Running);
        h.get_by_label("exercise: Running");
        assert!(!button(&h, "Abort behavior").accesskit_node().is_disabled());
        assert!(!button(&h, "Halt behavior").accesskit_node().is_disabled());
        // Nothing is held.
        assert!(button(&h, "Retry behavior").accesskit_node().is_disabled());
        settle(&mut h, |s| bench_status(s).run == RunStatus::Succeeded);
        h.get_by_label("exercise: Succeeded");
        state_label(&h, "stopped");

        // Pick the other one and stop it while it runs.
        h.get_by_role_and_label(egui::Role::ComboBox, "behavior")
            .click();
        h.step();
        h.step();
        h.get_by_label("Cycle forever").click();
        h.step();
        h.step();
        assert_eq!(picker(&h).as_deref(), Some("Cycle forever"));
        button(&h, "Start behavior").click();
        settle(&mut h, |s| bench_status(s).run == RunStatus::Running);
        state_label(&h, "cycling");
        button(&h, "Halt behavior").click();
        settle(&mut h, |s| bench_status(s).run == RunStatus::Halted);
        h.get_by_label("cycle: Halted (halt)");

        // Again, and abort it: it has no on_abort, so it ends at once.
        button(&h, "Start behavior").click();
        settle(&mut h, |s| bench_status(s).run == RunStatus::Running);
        button(&h, "Abort behavior").click();
        settle(&mut h, |s| !bench_status(s).run.is_active());
        h.get_by_label("cycle: Halted (abort with no on_abort)");

        h.get_by_label("Manual mode").click();
        settle(&mut h, |s| bench_status(s).mode == Mode::Manual);
        assert!(
            h.get_all_by_label("Open")
                .all(|b| !b.accesskit_node().is_disabled())
        );
    }

    /// The demo tool's interlocks in the device rows: what does not hold,
    /// and Override with a second click to confirm (Goal 6).
    #[test]
    fn override_in_the_device_rows_takes_a_second_click() {
        use vc_config::{DEMO_BUS, DEMO_DEVICES};
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        let devices = vc_config::resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
        let (client, core) = local::link(vc_io::describe_with_devices(&bus, &devices), 64);
        // The chamber held at 1 mTorr (3 V), so the gate valve's interlock
        // holds without pumping down first.
        let mut sim = SimBackend::new(&bus, true);
        sim.force_input(bus.signal("ai.ch1.value").unwrap(), Some(9830));
        let runner =
            vc_rt::spawn_with_devices(sim, &bus, &devices, core, RunnerConfig::for_bus(&bus))
                .unwrap();
        let app = BenchApp::new(client, Some(runner), "sim".into(), RATE_HZ);
        let mut h = Harness::builder()
            .with_size(Vec2::new(1600.0, 3000.0))
            .build_ui_state(|ui, app: &mut BenchApp| app.show(ui), app);
        let h2 = devices
            .devices
            .iter()
            .position(|d| d.full_name() == "chamber.v_h2")
            .unwrap();
        let o2 = h2 - 1;
        assert_eq!(devices.devices[o2].full_name(), "chamber.v_o2");
        settle(&mut h, |s| {
            matches!(s.devices[h2], vc_api::DeviceStatus::Valve(v) if v.state == vc_device::ValveState::Closed)
                && s.interlocks[o2].unmet == 0
        });
        h.state_mut().panel.device_command(
            DeviceId(u16::try_from(h2).unwrap()),
            vc_api::DeviceCommand::Open,
        );
        settle(&mut h, |s| s.interlocks[o2].unmet == 1);
        h.get_by_label("not met: H2 valve must be closed");
        // Eleven devices can be overridden: the roughing and gate valves,
        // oxygen third, hydrogen, both MFCs, the turbo, RF, the foreline
        // valve, and the load lock's vent and roughing valves.
        let overrides: Vec<_> = h.get_all_by_label("Override").collect();
        assert_eq!(overrides.len(), 11);
        overrides[2].click();
        drop(overrides);
        h.step();
        h.step();
        assert!(!h.state().panel.snapshot.interlocks[o2].overridden);
        h.get_by_label("Confirm override").click();
        settle(&mut h, |s| s.interlocks[o2].overridden);
        h.get_by_label("overridden");
        // Beside All off, with who set it.
        h.get_by_label_contains("Interlock overridden: chamber.v_o2, by admin since ");
        h.get_by_label("Release").click();
        h.step();
        h.step();
        h.get_by_label("Nothing will move.");
        assert!(h.state().panel.snapshot.interlocks[o2].overridden);
        h.get_by_label("Release override").click();
        settle(&mut h, |s| !s.interlocks[o2].overridden);
    }

    #[test]
    fn a_system_row_names_the_recipe_and_the_step() {
        let mut status = OwnerStatus {
            run: RunStatus::Running,
            recipe: Some(vc_api::behavior::RecipeKey(3)),
            step: Some(1),
            steps: 3,
            ..OwnerStatus::default()
        };
        let recipe = Some((
            "oxide_etch".to_owned(),
            vec!["Strike".into(), "Etch".into()],
        ));
        assert_eq!(
            recipe_text(Some(&recipe), &status).as_deref(),
            Some("oxide_etch, step 2 of 3: Etch")
        );
        status.run = RunStatus::Succeeded;
        assert_eq!(
            recipe_text(Some(&recipe), &status).as_deref(),
            Some("oxide_etch")
        );
        status.recipe = None;
        assert_eq!(
            recipe_text(Some(&recipe), &status),
            None,
            "a run on no recipe"
        );
    }
}
