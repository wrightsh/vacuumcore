//! Running a scenario through a kind's real `step`, and what the runs of
//! a kind show together: transitions, what a fault leaves on the outputs,
//! and what no scenario reaches (Goal 16, D168).
//!
//! There is no bus, simulator, thread, or clock here: bus time is counted
//! from 0 in cycles of [`CYCLE_MS`].

use std::collections::BTreeSet;

use vc_api::{DeviceCommand, DeviceKind, DeviceStatus, registry};
use vc_config::{Curve, DeviceSpec, KeyType, device_keys};
use vc_device::{
    BusDuration, BusTime, Contactor, ContactorCommand, ContactorInputs, CryoCommand, CryoInputs,
    CryoPump, Drive, DriveCommand, DriveInputs, Gauge, GaugeInputs, Geneva, GenevaCommand,
    GenevaInputs, Mfc, MfcCommand, MfcInputs, RfCommand, RfGenerator, RfInputs, RfMatch,
    RfMatchCommand, RfMatchInputs, TemperatureCommand, TemperatureController, TemperatureInputs,
    ThrottleValve, ThrottleValveCommand, ThrottleValveInputs, Turbo, TurboCommand, TurboInputs,
    TwoPosition, TwoPositionCommand, TwoPositionInputs, Valve, ValveCommand, ValveInputs,
};

use crate::markdown::{code, number};
use crate::scenario::{Action, CYCLE_MS, Input, Scenario};

/// What a scenario did: a row for each cycle in which something changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    pub name: String,
    pub title: String,
    pub changes: Vec<(String, String)>,
    /// The device's output signals, in the order of [`Row::outputs`].
    pub outputs: Vec<&'static str>,
    /// The readings of a device with no output, in the order of
    /// [`Row::readings`]: what it reads is all it does. So too for an
    /// indexer, whose state does not say which pocket. Empty for others.
    pub readings: Vec<&'static str>,
    pub rows: Vec<Row>,
    pub transitions: Vec<Transition>,
    /// The state before the first cycle.
    initial: &'static str,
    accepted: Vec<&'static str>,
    all_off: bool,
    bus_lost: bool,
    on_fault: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub t_ms: u64,
    /// The inputs that changed, in words.
    pub input: String,
    /// The command given, and why it was refused if it was.
    pub command: String,
    pub state: &'static str,
    pub outputs: Vec<String>,
    pub readings: Vec<String>,
    pub fault: Option<&'static str>,
}

/// A change of state in one cycle.
#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    pub from: &'static str,
    pub to: &'static str,
    /// The command given in that cycle, or the input that changed, or
    /// "time".
    pub on: String,
    pub fault: Option<&'static str>,
    /// The outputs before and after.
    pub before: Vec<String>,
    pub after: Vec<String>,
}

/// The inputs as they stand, one value for each of the device's.
struct Inputs {
    values: Vec<(&'static str, f32)>,
    valid: bool,
    bus_lost: bool,
}

impl Inputs {
    fn set(&mut self, input: Input) {
        let (role, value) = match input {
            Input::Digital(role, on) => (role, f32::from(u8::from(on))),
            Input::Analog(role, value) => (role, value),
            Input::Valid(valid) => {
                self.valid = valid;
                return;
            }
            Input::BusLost(lost) => {
                self.bus_lost = lost;
                return;
            }
        };
        for (r, v) in &mut self.values {
            if *r == role {
                *v = value;
            }
        }
    }

    fn analog(&self, role: &str) -> f32 {
        let value = self.values.iter().find(|(r, _)| *r == role);
        value.map_or(f32::NAN, |(_, v)| *v)
    }

    /// A digital input, asserted or not; off when it is not wired, as in
    /// the cyclic task.
    fn digital(&self, role: &str) -> bool {
        self.values.iter().any(|(r, v)| *r == role && *v != 0.0)
    }

    /// The device has this input.
    fn wired(&self, role: &str) -> bool {
        self.values.iter().any(|(r, _)| *r == role)
    }

    /// As in the cyclic task, no input is valid while the bus is lost.
    fn valid(&self) -> bool {
        self.valid && !self.bus_lost
    }
}

/// A kind's state machine under its device-file and registry words: the
/// one place here that a new kind is added to.
enum Machine {
    TwoPosition(TwoPosition),
    Gauge(Gauge),
    Mfc(Mfc),
    Turbo(Turbo),
    Rf {
        machine: RfGenerator,
        /// With a regulation output: it is off for load, and on for forward.
        load_when_off: Option<bool>,
    },
    ThrottleValve(ThrottleValve),
    Temperature {
        machine: TemperatureController,
        /// The set point's slot, which keeps what it has until one is given.
        slot: f32,
    },
    Contactor(Contactor),
    Match {
        machine: RfMatch,
        /// It has the two set position outputs.
        positioned: bool,
    },
    Valve(Valve),
    Cryo {
        machine: CryoPump,
        curve: Option<Curve>,
    },
    Drive(Drive),
    Geneva {
        machine: Geneva,
        /// It has a direction output.
        reverse: bool,
    },
}

impl Machine {
    fn new(spec: &DeviceSpec) -> Result<Self, String> {
        match spec {
            DeviceSpec::TwoPosition { config, .. } => {
                Ok(Machine::TwoPosition(TwoPosition::new(*config)))
            }
            DeviceSpec::Gauge { config, .. } => Ok(Machine::Gauge(Gauge::new(*config))),
            DeviceSpec::Mfc { config, .. } => Ok(Machine::Mfc(Mfc::new(*config))),
            DeviceSpec::Valve { config, .. } => Ok(Machine::Valve(Valve::new(*config))),
            DeviceSpec::CryoPump { config, curve, .. } => Ok(Machine::Cryo {
                machine: CryoPump::new(*config),
                curve: curve.clone(),
            }),
            DeviceSpec::RotationDrive { config, .. } => Ok(Machine::Drive(Drive::new(*config))),
            DeviceSpec::GenevaIndexer {
                config, reverse, ..
            } => Ok(Machine::Geneva {
                machine: Geneva::new(*config),
                reverse: reverse.is_some(),
            }),
            DeviceSpec::TurboPump { config, .. } => Ok(Machine::Turbo(Turbo::new(*config))),
            DeviceSpec::RfGenerator {
                config,
                mode_output,
                ..
            } => Ok(Machine::Rf {
                machine: RfGenerator::new(*config),
                load_when_off: mode_output.map(|(_, load_when_off)| load_when_off),
            }),
            DeviceSpec::ThrottleValve { config, .. } => {
                Ok(Machine::ThrottleValve(ThrottleValve::new(*config)))
            }
            DeviceSpec::TemperatureController { config, .. } => Ok(Machine::Temperature {
                machine: TemperatureController::new(*config),
                slot: 0.0,
            }),
            DeviceSpec::Contactor { config, .. } => Ok(Machine::Contactor(Contactor::new(*config))),
            DeviceSpec::RfMatch {
                config, setpoints, ..
            } => Ok(Machine::Match {
                machine: RfMatch::new(*config),
                positioned: setpoints.is_some(),
            }),
        }
    }

    /// The device's output signals.
    fn outputs(&self) -> Vec<&'static str> {
        match self {
            Machine::Gauge(_) => Vec::new(),
            Machine::Mfc(_) => vec!["setpoint"],
            Machine::Cryo { .. } => vec!["compressor"],
            Machine::Drive(_) => vec!["speed"],
            Machine::Geneva { reverse: false, .. } => vec!["run"],
            Machine::Geneva { reverse: true, .. } => vec!["run", "reverse"],
            Machine::TwoPosition(_)
            | Machine::Turbo(_)
            | Machine::Valve(_)
            | Machine::Contactor(_) => vec!["output"],
            Machine::Rf { load_when_off, .. } => {
                let mut outputs = vec!["rf_on", "setpoint"];
                outputs.extend(load_when_off.map(|_| "regulation_output"));
                outputs
            }
            Machine::ThrottleValve(_) => vec!["setpoint", "open_output", "close_output"],
            Machine::Temperature { .. } => vec!["setpoint", "run_output"],
            Machine::Match { positioned, .. } => match positioned {
                true => vec!["hold", "load_setpoint", "tune_setpoint"],
                false => vec!["hold"],
            },
        }
    }

    /// One cycle, as the cyclic task makes it: All off clears the outputs
    /// at once and asks the device to go to rest in the same cycle. Returns
    /// the values written to [`outputs`](Self::outputs).
    fn step(&mut self, now: BusTime, inputs: &Inputs, action: Option<Action>) -> Vec<String> {
        match self {
            Machine::TwoPosition(m) => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(TwoPositionCommand::Return)
                    }
                    Some(Action::Command(DeviceCommand::Actuate)) => {
                        Some(TwoPositionCommand::Actuate)
                    }
                    Some(Action::Command(DeviceCommand::Return)) => {
                        Some(TwoPositionCommand::Return)
                    }
                    Some(Action::Command(DeviceCommand::Reset)) => Some(TwoPositionCommand::Reset),
                    // A scenario file has only its kind's commands.
                    Some(Action::Command(_)) | None => None,
                };
                let inputs = TwoPositionInputs {
                    rest: inputs.digital("rest_input"),
                    actuated: inputs.digital("actuated_input"),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                vec![on_off(m.step(now, inputs, command).output)]
            }
            // No output and no command: All off has nothing to do.
            Machine::Gauge(m) => {
                m.step(GaugeInputs {
                    value: inputs.analog("input"),
                    valid: inputs.valid(),
                });
                Vec::new()
            }
            Machine::Mfc(m) => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(MfcCommand::SetFlow(0.0))
                    }
                    Some(Action::Command(DeviceCommand::SetFlow(v))) => {
                        Some(MfcCommand::SetFlow(v))
                    }
                    Some(Action::Command(DeviceCommand::Reset)) => Some(MfcCommand::Reset),
                    Some(Action::Command(_)) | None => None,
                };
                let inputs = MfcInputs {
                    flow: inputs.analog("flow"),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                vec![number(m.step(now, inputs, command).output)]
            }
            Machine::Drive(m) => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(DriveCommand::Stop)
                    }
                    Some(Action::Command(DeviceCommand::StartAt(v))) => {
                        Some(DriveCommand::Start(v))
                    }
                    Some(Action::Command(DeviceCommand::Park)) => Some(DriveCommand::Park),
                    Some(Action::Command(DeviceCommand::Stop)) => Some(DriveCommand::Stop),
                    Some(Action::Command(DeviceCommand::Reset)) => Some(DriveCommand::Reset),
                    Some(Action::Command(_)) | None => None,
                };
                let inputs = DriveInputs {
                    turn: inputs.digital("turn_input"),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                vec![number(m.step(now, inputs, command).speed)]
            }
            Machine::Geneva {
                machine: m,
                reverse,
            } => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(GenevaCommand::Stop)
                    }
                    Some(Action::Command(DeviceCommand::GoTo(v))) => Some(GenevaCommand::Go(v)),
                    Some(Action::Command(DeviceCommand::Stop)) => Some(GenevaCommand::Stop),
                    Some(Action::Command(DeviceCommand::Reset)) => Some(GenevaCommand::Reset),
                    Some(Action::Command(_)) | None => None,
                };
                let inputs = GenevaInputs {
                    index: inputs.digital("index_input"),
                    // What the sensors read together, as the task adds up.
                    code: inputs.analog("position_inputs") as u8,
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                let r = m.step(now, inputs, command);
                let mut out = vec![on_off(r.run)];
                if *reverse {
                    out.push(on_off(r.reverse));
                }
                out
            }
            Machine::Cryo { machine: m, curve } => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(CryoCommand::Stop)
                    }
                    Some(Action::Command(DeviceCommand::Start)) => Some(CryoCommand::Start),
                    Some(Action::Command(DeviceCommand::Stop)) => Some(CryoCommand::Stop),
                    Some(Action::Command(DeviceCommand::Reset)) => Some(CryoCommand::Reset),
                    Some(Action::Command(_)) | None => None,
                };
                let value = inputs.analog("temperature");
                let inputs = CryoInputs {
                    temperature: match curve {
                        Some(curve) => curve.kelvin(value),
                        None => Some(value),
                    },
                    // None for a pump with no such input, as in the task.
                    running: inputs
                        .wired("running_input")
                        .then(|| inputs.digital("running_input")),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                vec![on_off(m.step(now, inputs, command).compressor)]
            }
            Machine::Turbo(m) => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(TurboCommand::Stop)
                    }
                    Some(Action::Command(DeviceCommand::Start)) => Some(TurboCommand::Start),
                    Some(Action::Command(DeviceCommand::Stop)) => Some(TurboCommand::Stop),
                    Some(Action::Command(DeviceCommand::Reset)) => Some(TurboCommand::Reset),
                    Some(Action::Command(_)) | None => None,
                };
                let inputs = TurboInputs {
                    at_speed: inputs.digital("at_speed_input"),
                    // None for a pump with no such input, as in the task.
                    accelerating: inputs
                        .wired("accelerating_input")
                        .then(|| inputs.digital("accelerating_input")),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                vec![on_off(m.step(now, inputs, command).output)]
            }
            Machine::Rf {
                machine: m,
                load_when_off,
            } => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(RfCommand::RfOff)
                    }
                    Some(Action::Command(DeviceCommand::SetPower(v))) => {
                        Some(RfCommand::SetPower(v))
                    }
                    Some(Action::Command(DeviceCommand::RfOn)) => Some(RfCommand::RfOn),
                    Some(Action::Command(DeviceCommand::RfOff)) => Some(RfCommand::RfOff),
                    Some(Action::Command(DeviceCommand::SetMode(mode))) => {
                        Some(RfCommand::SetMode(mode))
                    }
                    Some(Action::Command(DeviceCommand::Reset)) => Some(RfCommand::Reset),
                    Some(Action::Command(_)) | None => None,
                };
                // None for a status input that is not wired, as in the task.
                let status = |role: &str| inputs.wired(role).then(|| inputs.digital(role));
                let inputs = RfInputs {
                    forward: inputs.analog("forward"),
                    reflected: inputs.analog("reflected"),
                    rf_status: status("rf_status"),
                    ac_on: status("ac_on"),
                    overtemp: status("overtemp"),
                    at_limit: status("at_limit"),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                let r = m.step(now, inputs, command);
                let mut outputs = vec![on_off(r.rf_on), number(r.setpoint)];
                // The level on the terminal, inverted as the task does.
                outputs.extend(load_when_off.map(|inverted| on_off(r.load_mode != inverted)));
                outputs
            }
            Machine::ThrottleValve(m) => {
                let command = match action {
                    // Not a command: there is none that leaves it idle.
                    Some(Action::AllOff) => {
                        m.clear_output();
                        m.rest();
                        None
                    }
                    Some(Action::Command(DeviceCommand::Open)) => Some(ThrottleValveCommand::Open),
                    Some(Action::Command(DeviceCommand::Close)) => {
                        Some(ThrottleValveCommand::Close)
                    }
                    Some(Action::Command(DeviceCommand::SetPressure(v))) => {
                        Some(ThrottleValveCommand::SetPressure(v))
                    }
                    Some(Action::Command(DeviceCommand::Reset)) => {
                        Some(ThrottleValveCommand::Reset)
                    }
                    Some(Action::Command(_)) | None => None,
                };
                let inputs = ThrottleValveInputs {
                    pressure: inputs.analog("pressure"),
                    position: inputs.analog("position"),
                    open: inputs.digital("open_input"),
                    closed: inputs.digital("closed_input"),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                let r = m.step(now, inputs, command);
                vec![number(r.setpoint), on_off(r.open), on_off(r.close)]
            }
            Machine::Contactor(m) => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(ContactorCommand::Off)
                    }
                    Some(Action::Command(DeviceCommand::SwitchOn)) => Some(ContactorCommand::On),
                    Some(Action::Command(DeviceCommand::SwitchOff)) => Some(ContactorCommand::Off),
                    Some(Action::Command(DeviceCommand::Reset)) => Some(ContactorCommand::Reset),
                    Some(Action::Command(_)) | None => None,
                };
                let inputs = ContactorInputs {
                    contact: inputs.digital("contact_input"),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                vec![on_off(m.step(now, inputs, command).output)]
            }
            Machine::Match {
                machine: m,
                positioned,
            } => {
                let command = match action {
                    // Not a command, as for a throttle valve.
                    Some(Action::AllOff) => {
                        m.clear_output();
                        m.rest();
                        None
                    }
                    Some(Action::Command(DeviceCommand::MatchAuto)) => Some(RfMatchCommand::Auto),
                    Some(Action::Command(DeviceCommand::MatchHold)) => Some(RfMatchCommand::Hold),
                    Some(Action::Command(DeviceCommand::SetLoad(v))) => {
                        Some(RfMatchCommand::SetLoad(v))
                    }
                    Some(Action::Command(DeviceCommand::SetTune(v))) => {
                        Some(RfMatchCommand::SetTune(v))
                    }
                    Some(Action::Command(DeviceCommand::Reset)) => Some(RfMatchCommand::Reset),
                    Some(Action::Command(_)) | None => None,
                };
                // None for one that is not wired or not valid, as in the
                // task; there each input has a validity of its own.
                let known = |role: &str| inputs.wired(role) && inputs.valid();
                let reading = |role: &str| known(role).then(|| inputs.analog(role));
                let inputs = RfMatchInputs {
                    load_position: inputs.analog("load_position"),
                    tune_position: inputs.analog("tune_position"),
                    tuning: known("tuning").then(|| inputs.digital("tuning")),
                    failed: inputs.wired("failed").then(|| inputs.digital("failed")),
                    dc_bias: reading("dc_bias"),
                    mag_error: reading("mag_error"),
                    phase_error: reading("phase_error"),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                let r = m.step(now, inputs, command);
                let mut outputs = vec![on_off(r.hold)];
                if *positioned {
                    outputs.extend([number(r.load_setpoint), number(r.tune_setpoint)]);
                }
                outputs
            }
            Machine::Temperature { machine: m, slot } => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(TemperatureCommand::Off)
                    }
                    Some(Action::Command(DeviceCommand::SetTemperature(v))) => {
                        Some(TemperatureCommand::SetTemperature(v))
                    }
                    Some(Action::Command(DeviceCommand::TempOff)) => Some(TemperatureCommand::Off),
                    Some(Action::Command(DeviceCommand::Reset)) => Some(TemperatureCommand::Reset),
                    Some(Action::Command(_)) | None => None,
                };
                // None for one that is not wired or not valid, as in the
                // task; there each input has a validity of its own.
                let known = |role: &str| inputs.wired(role) && inputs.valid();
                let inputs = TemperatureInputs {
                    temperature: inputs.analog("temperature"),
                    alarm: known("alarm_input").then(|| inputs.digital("alarm_input")),
                    power: known("power").then(|| inputs.analog("power")),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                let r = m.step(now, inputs, command);
                *slot = r.setpoint.unwrap_or(*slot);
                vec![number(*slot), on_off(r.run)]
            }
            Machine::Valve(m) => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(m.rest_command())
                    }
                    Some(Action::Command(DeviceCommand::Open)) => Some(ValveCommand::Open),
                    Some(Action::Command(DeviceCommand::Close)) => Some(ValveCommand::Close),
                    Some(Action::Command(DeviceCommand::Reset)) => Some(ValveCommand::Reset),
                    Some(Action::Command(_)) | None => None,
                };
                let inputs = ValveInputs {
                    open: inputs.digital("open_input"),
                    closed: inputs.digital("closed_input"),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                vec![on_off(m.step(now, inputs, command).output)]
            }
        }
    }

    fn status(&self, now: BusTime) -> DeviceStatus {
        match self {
            Machine::TwoPosition(m) => DeviceStatus::TwoPosition(m.status(now)),
            Machine::Gauge(m) => DeviceStatus::Gauge(m.status()),
            Machine::Mfc(m) => DeviceStatus::Mfc(m.status(now)),
            Machine::Turbo(m) => DeviceStatus::TurboPump(m.status(now)),
            Machine::Cryo { machine, .. } => DeviceStatus::CryoPump(machine.status(now)),
            Machine::Geneva { machine, .. } => DeviceStatus::GenevaIndexer(machine.status(now)),
            Machine::Drive(m) => DeviceStatus::RotationDrive(m.status(now)),
            Machine::Rf { machine, .. } => DeviceStatus::RfGenerator(machine.status(now)),
            Machine::ThrottleValve(m) => DeviceStatus::ThrottleValve(m.status(now)),
            Machine::Contactor(m) => DeviceStatus::Contactor(m.status(now)),
            Machine::Match { machine, .. } => DeviceStatus::RfMatch(machine.status(now)),
            Machine::Temperature { machine, .. } => {
                DeviceStatus::TemperatureController(machine.status(now))
            }
            Machine::Valve(m) => DeviceStatus::Valve(m.status(now)),
        }
    }
}

/// A digital output's level in a timeline.
fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.into()
}

fn command_text(kind: DeviceKind, action: Action) -> String {
    match action {
        Action::AllOff => code("all_off"),
        Action::Command(c) => {
            let id = registry::device_command_id(kind, c).map_or("", |i| i.as_str());
            match c.value() {
                Some(v) => format!("{} {}", code(id), number(v)),
                None => code(id),
            }
        }
    }
}

fn input_text(input: Input) -> String {
    match input {
        Input::Digital(role, on) => format!("{} {}", code(role), if on { "on" } else { "off" }),
        Input::Analog(role, v) => format!("{} {}", code(role), number(v)),
        Input::Valid(true) => "inputs valid".into(),
        Input::Valid(false) => "inputs invalid".into(),
        Input::BusLost(true) => "bus lost".into(),
        Input::BusLost(false) => "bus back".into(),
    }
}

/// What a transition is put down to, in the words of a diagram's label.
fn trigger(kind: DeviceKind, inputs: &[Input], action: Option<Action>) -> String {
    match action {
        Some(Action::AllOff) => return "all_off".into(),
        Some(Action::Command(c)) => {
            let id = registry::device_command_id(kind, c).map_or("", |i| i.as_str());
            // Zero is a different command in all but name: it is off.
            return match c.value() {
                Some(0.0) => format!("{id} 0"),
                _ => id.into(),
            };
        }
        None => {}
    }
    if inputs.is_empty() {
        return "time".into();
    }
    let words: Vec<String> = inputs
        .iter()
        .map(|i| match i {
            Input::Digital(..) => input_text(*i).replace('`', ""),
            Input::Analog(role, _) => (*role).to_owned(),
            Input::Valid(_) | Input::BusLost(_) => input_text(*i),
        })
        .collect();
    words.join(", ")
}

/// What a row is a change of: the state, the fault, the outputs, and the
/// readings.
type Shown = (&'static str, Option<&'static str>, Vec<String>, Vec<String>);

/// Run one scenario.
pub fn run(kind: DeviceKind, scenario: &Scenario) -> Result<Timeline, String> {
    let mut machine = Machine::new(&scenario.spec)
        .map_err(|problem| format!("scenario `{}`: {problem}", scenario.name))?;
    let mut inputs = Inputs {
        values: scenario.inputs.iter().map(|(r, _)| (*r, 0.0)).collect(),
        valid: true,
        bus_lost: false,
    };
    let outputs = machine.outputs();
    let readings = if outputs.is_empty() || kind.has_pockets() {
        kind.readings()
    } else {
        &[]
    };
    let mut before = machine.status(BusTime::default());
    let mut out = Timeline {
        name: scenario.name.clone(),
        title: scenario.title.clone(),
        changes: scenario.changes.clone(),
        outputs,
        readings: readings.iter().map(|r| r.name()).collect(),
        rows: Vec::new(),
        transitions: Vec::new(),
        initial: before.state_name(),
        accepted: Vec::new(),
        all_off: false,
        bus_lost: false,
        on_fault: scenario.on_fault(kind),
    };
    let mut steps = scenario.steps.iter().peekable();
    let mut last: Option<Shown> = None;
    for cycle in 0..=scenario.until_ms / CYCLE_MS {
        let t_ms = cycle * CYCLE_MS;
        let now = BusTime(BusDuration::from_millis(t_ms).as_nanos());
        let step = steps.next_if(|s| s.at_ms == t_ms);
        let changed: &[Input] = step.map_or(&[], |s| &s.inputs);
        let action = step.and_then(|s| s.action);
        for input in changed {
            inputs.set(*input);
        }
        out.bus_lost |= inputs.bus_lost;
        let mut command = String::new();
        if let Some(action) = action {
            command = command_text(kind, action);
            match action {
                Action::AllOff => out.all_off = true,
                Action::Command(c) => match before.refusal(c) {
                    Some(why) => command.push_str(&format!(", refused: \"{why}\"")),
                    None => out
                        .accepted
                        .extend(registry::device_command_id(kind, c).map(|i| i.as_str())),
                },
            }
        }
        let outputs = machine.step(now, &inputs, action);
        let status = machine.status(now);
        let read = readings
            .iter()
            .map(|r| status.reading(*r).map_or_else(|| "none".into(), number))
            .collect();
        let shown: Shown = (status.state_name(), status.fault_name(), outputs, read);
        if before.state_name() != shown.0 {
            out.transitions.push(Transition {
                from: before.state_name(),
                to: shown.0,
                on: trigger(kind, changed, action),
                fault: shown.1,
                before: last.as_ref().map_or_else(Vec::new, |l| l.2.clone()),
                after: shown.2.clone(),
            });
        }
        if step.is_some() || last.as_ref() != Some(&shown) || t_ms == scenario.until_ms {
            let input: Vec<String> = changed.iter().map(|i| input_text(*i)).collect();
            out.rows.push(Row {
                t_ms,
                input: input.join(", "),
                command,
                state: shown.0,
                outputs: shown.2.clone(),
                readings: shown.3.clone(),
                fault: shown.1,
            });
        }
        last = Some(shown);
        before = status;
    }
    Ok(out)
}

/// The runs of a kind's scenarios.
#[derive(Clone, Debug, PartialEq)]
pub struct Runs {
    pub kind: DeviceKind,
    pub timelines: Vec<Timeline>,
    pub reactions: Vec<Reaction>,
}

/// What a fault leaves on the outputs.
#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    pub fault: &'static str,
    pub on: String,
    pub scenario: String,
    /// For each word of `on_fault`, or once for a kind with no such key:
    /// the outputs before the fault and in it.
    pub outputs: Vec<(Option<&'static str>, Vec<String>, Vec<String>)>,
}

/// An edge of the state diagram, with the scenarios that show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub from: &'static str,
    pub to: &'static str,
    pub on: String,
    pub shown_by: Vec<String>,
}

fn on_fault_words(kind: DeviceKind) -> &'static [&'static str] {
    let key = device_keys(kind).iter().find(|k| k.name == "on_fault");
    match key.map(|k| k.ty) {
        Some(KeyType::Choice(words)) => words,
        _ => &[],
    }
}

impl Runs {
    pub fn of(kind: DeviceKind, scenarios: &[Scenario]) -> Result<Self, String> {
        let timelines = scenarios
            .iter()
            .map(|s| run(kind, s))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Runs {
            kind,
            reactions: reactions(kind, scenarios, &timelines)?,
            timelines,
        })
    }

    /// The states the machine starts in, before its first cycle. It may
    /// depend on how the device is set up.
    pub fn initial(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for t in &self.timelines {
            if !out.contains(&t.initial) {
                out.push(t.initial);
            }
        }
        out
    }

    /// Every transition shown, in the order of the kind's states.
    pub fn edges(&self) -> Vec<Edge> {
        let mut edges: Vec<Edge> = Vec::new();
        for timeline in &self.timelines {
            for t in &timeline.transitions {
                let on = match t.fault {
                    Some(fault) => format!("{}, {fault}", t.on),
                    None => t.on.clone(),
                };
                let edge = edges
                    .iter_mut()
                    .find(|e| (e.from, e.to, &e.on) == (t.from, t.to, &on));
                match edge {
                    Some(edge) if edge.shown_by.contains(&timeline.name) => {}
                    Some(edge) => edge.shown_by.push(timeline.name.clone()),
                    None => edges.push(Edge {
                        from: t.from,
                        to: t.to,
                        on,
                        shown_by: vec![timeline.name.clone()],
                    }),
                }
            }
        }
        let place = |name: &str| self.kind.states().iter().position(|s| *s == name);
        edges.sort_by_key(|e| (place(e.from), place(e.to)));
        edges
    }

    /// What no scenario reaches, each a line that names it.
    pub fn uncovered(&self) -> Vec<String> {
        let kind = self.kind;
        let mut out = Vec::new();
        let mut need = |reached: bool, what: String| {
            if !reached {
                out.push(format!("{}: no scenario {what}", kind.word()));
            }
        };
        let rows = || self.timelines.iter().flat_map(|t| &t.rows);
        let states: BTreeSet<&str> = rows().map(|r| r.state).collect();
        let faults: BTreeSet<&str> = rows().filter_map(|r| r.fault).collect();
        for state in kind.states() {
            need(states.contains(state), format!("reaches `{state}`"));
        }
        for fault in kind.faults() {
            need(
                faults.contains(fault),
                format!("reaches the fault `{fault}`"),
            );
        }
        for command in kind.commands() {
            let id = registry::device_command_id(kind, *command).map_or("", |i| i.as_str());
            let accepted = self.timelines.iter().any(|t| t.accepted.contains(&id));
            // A Reset is accepted only in fault, so this is a Reset too.
            need(accepted, format!("has `{id}` accepted"));
        }
        for word in on_fault_words(kind) {
            let shown = self.timelines.iter().any(|t| {
                t.on_fault.as_deref() == Some(*word) && t.rows.iter().any(|r| r.fault.is_some())
            });
            need(
                shown,
                format!("reaches a fault with `on_fault = \"{word}\"`"),
            );
        }
        need(
            self.timelines.iter().any(|t| t.bus_lost),
            "loses the bus".into(),
        );
        need(
            self.timelines.iter().any(|t| t.all_off),
            "has All off".into(),
        );
        out
    }
}

/// Each fault the scenarios show, by what brought it, with the outputs it
/// leaves for each `on_fault`: the first scenario that shows it is run
/// again with each word.
fn reactions(
    kind: DeviceKind,
    scenarios: &[Scenario],
    timelines: &[Timeline],
) -> Result<Vec<Reaction>, String> {
    let mut out: Vec<Reaction> = Vec::new();
    for (scenario, timeline) in scenarios.iter().zip(timelines) {
        for shown in &timeline.transitions {
            let Some(fault) = shown.fault else { continue };
            if out.iter().any(|r| r.fault == fault && r.on == shown.on) {
                continue;
            }
            let same = |t: &&Transition| t.fault == shown.fault && t.on == shown.on;
            let mut outputs = Vec::new();
            for word in on_fault_words(kind) {
                let again = run(kind, &scenario.with_on_fault(kind, word)?)?;
                if let Some(t) = again.transitions.iter().find(same) {
                    outputs.push((Some(*word), t.before.clone(), t.after.clone()));
                }
            }
            if on_fault_words(kind).is_empty() {
                outputs.push((None, shown.before.clone(), shown.after.clone()));
            }
            out.push(Reaction {
                fault,
                on: shown.on.clone(),
                scenario: timeline.name.clone(),
                outputs,
            });
        }
    }
    let place = |name: &str| kind.faults().iter().position(|f| *f == name);
    out.sort_by_key(|r| place(r.fault));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::parse_scenarios;

    const MFC: &str = include_str!("../../../docs/devices/mfc.scenarios.toml");

    fn runs(text: &str) -> Runs {
        let scenarios = parse_scenarios(DeviceKind::Mfc, text).unwrap();
        Runs::of(DeviceKind::Mfc, &scenarios).unwrap()
    }

    /// `(t, state, output, fault)` of each row of a scenario.
    fn rows<'r>(runs: &'r Runs, name: &str) -> Vec<(u64, &'r str, &'r str, Option<&'r str>)> {
        let timeline = runs.timelines.iter().find(|t| t.name == name).unwrap();
        timeline
            .rows
            .iter()
            .map(|r| (r.t_ms, r.state, r.outputs[0].as_str(), r.fault))
            .collect()
    }

    #[test]
    fn a_scenario_run_twice_is_the_same() {
        assert_eq!(runs(MFC), runs(MFC));
    }

    #[test]
    fn the_mfcs_scenarios_reach_everything() {
        assert_eq!(runs(MFC).uncovered(), Vec::<String>::new());
    }

    /// The question the goal's acceptance asks of the document: the output
    /// after a deviation held, and after a bus loss in that state.
    #[test]
    fn a_held_deviation_then_a_lost_bus() {
        let runs = runs(MFC);
        let deviation = Some("deviation");
        assert_eq!(
            rows(&runs, "deviation_held_then_bus_lost")[3..5],
            [
                (4000, "fault", "100", deviation),
                (5000, "fault", "0", deviation)
            ]
        );
    }

    const VALVE: &str = include_str!("../../../docs/devices/valve.scenarios.toml");

    fn valve_runs() -> Runs {
        let scenarios = parse_scenarios(DeviceKind::Valve, VALVE).unwrap();
        Runs::of(DeviceKind::Valve, &scenarios).unwrap()
    }

    #[test]
    fn the_valves_scenarios_reach_everything() {
        assert_eq!(valve_runs().uncovered(), Vec::<String>::new());
    }

    /// A valve starts on its way to the end it rests at.
    #[test]
    fn a_kind_starts_where_its_machine_does() {
        assert_eq!(runs(MFC).initial(), ["idle"]);
        assert_eq!(valve_runs().initial(), ["closing", "opening"]);
    }

    /// All off is the command that takes a valve to rest, as in the cyclic
    /// task: it closes one that is normally closed and opens the other.
    #[test]
    fn all_off_takes_a_valve_to_rest() {
        let runs = valve_runs();
        for (name, state) in [("all_off", "closing"), ("normally_open", "opening")] {
            let row = rows(&runs, name).into_iter().find(|r| r.0 == 2000);
            assert_eq!(row, Some((2000, state, "off", None)), "{name}");
        }
    }

    const TWO_POSITION: &str = include_str!("../../../docs/devices/two_position.scenarios.toml");

    fn two_position_runs() -> Runs {
        let scenarios = parse_scenarios(DeviceKind::TwoPosition, TWO_POSITION).unwrap();
        Runs::of(DeviceKind::TwoPosition, &scenarios).unwrap()
    }

    #[test]
    fn the_two_position_scenarios_reach_everything() {
        let runs = two_position_runs();
        assert_eq!(runs.uncovered(), Vec::<String>::new());
        assert_eq!(runs.initial(), ["returning"]);
    }

    /// All off returns a two-position device in the same cycle, and in a
    /// fault it switches off an output that `hold` left on.
    #[test]
    fn all_off_switches_a_two_position_device_off() {
        let runs = two_position_runs();
        let at = |name: &str, t: u64| rows(&runs, name).into_iter().find(|r| r.0 == t);
        assert_eq!(at("all_off", 2000), Some((2000, "returning", "off", None)));
        let fault = Some("actuate_timeout");
        let held = "all_off_in_a_held_fault";
        assert_eq!(at(held, 2100), Some((2100, "fault", "on", fault)));
        assert_eq!(at(held, 3000), Some((3000, "fault", "off", fault)));
    }

    const GAUGE: &str = include_str!("../../../docs/devices/gauge.scenarios.toml");

    fn gauge_runs() -> Runs {
        let scenarios = parse_scenarios(DeviceKind::Gauge, GAUGE).unwrap();
        Runs::of(DeviceKind::Gauge, &scenarios).unwrap()
    }

    /// `(t, state, pressure)` of each row: a gauge has no output, so its
    /// timeline shows what it reads.
    fn read<'r>(runs: &'r Runs, name: &str) -> Vec<(u64, &'r str, &'r str)> {
        let timeline = runs.timelines.iter().find(|t| t.name == name).unwrap();
        assert_eq!(
            (timeline.outputs.len(), &timeline.readings[..]),
            (0, &["pressure"][..])
        );
        let row = |r: &'r Row| (r.t_ms, r.state, r.readings[0].as_str());
        timeline.rows.iter().map(row).collect()
    }

    #[test]
    fn the_gauges_scenarios_reach_everything() {
        let runs = gauge_runs();
        assert_eq!(runs.uncovered(), Vec::<String>::new());
        assert_eq!(runs.initial(), ["invalid"]);
        assert_eq!(
            read(&runs, "invalid_input")[..3],
            [(0, "ok", "1"), (1000, "invalid", "none"), (2000, "ok", "1")]
        );
    }

    /// A gauge has nothing to switch off: All off leaves it as it was, as
    /// in the cyclic task.
    #[test]
    fn all_off_does_nothing_to_a_gauge() {
        let runs = gauge_runs();
        let rows = read(&runs, "all_off");
        assert_eq!(rows, [(0, "ok", "1"), (1000, "ok", "1"), (2000, "ok", "1")]);
    }

    /// A kind with an output shows that, and no reading.
    #[test]
    fn readings_are_shown_only_without_an_output() {
        assert!(runs(MFC).timelines.iter().all(|t| t.readings.is_empty()));
    }

    const TURBO: &str = include_str!("../../../docs/devices/turbo_pump.scenarios.toml");

    fn turbo_runs() -> Runs {
        let scenarios = parse_scenarios(DeviceKind::TurboPump, TURBO).unwrap();
        Runs::of(DeviceKind::TurboPump, &scenarios).unwrap()
    }

    #[test]
    fn the_turbo_pumps_scenarios_reach_everything() {
        let runs = turbo_runs();
        assert_eq!(runs.uncovered(), Vec::<String>::new());
        assert_eq!(runs.initial(), ["decelerating"]);
    }

    /// All off stops a turbo pump in the same cycle, and in a fault it
    /// switches off an output that `hold` left on.
    #[test]
    fn all_off_stops_a_turbo_pump() {
        let runs = turbo_runs();
        let at = |name: &str, t: u64| rows(&runs, name).into_iter().find(|r| r.0 == t);
        let stopping = Some((2000, "decelerating", "off", None));
        assert_eq!(at("all_off", 2000), stopping);
        let fault = Some("speed_lost");
        let held = "all_off_in_a_held_fault";
        assert_eq!(at(held, 2100), Some((2100, "fault", "on", fault)));
        assert_eq!(at(held, 3000), Some((3000, "fault", "off", fault)));
    }

    /// A pump with no accelerating input never has a conflict, and one with
    /// it does: an input that is not wired is none, not off.
    #[test]
    fn an_input_that_is_not_wired_is_none() {
        let runs = turbo_runs();
        let last = |name: &str| rows(&runs, name).pop().map(|r| (r.1, r.3));
        let (unseen, seen) = ("at_speed_stuck_on_unseen", "at_speed_stuck_on");
        assert_eq!(last(unseen), Some(("stopped", None)));
        assert_eq!(last(seen), Some(("fault", Some("input_conflict"))));
    }

    const RF: &str = include_str!("../../../docs/devices/rf_generator.scenarios.toml");

    fn rf_runs() -> Runs {
        let scenarios = parse_scenarios(DeviceKind::RfGenerator, RF).unwrap();
        Runs::of(DeviceKind::RfGenerator, &scenarios).unwrap()
    }

    /// `(state, outputs, fault)` in the row of a scenario at `t`.
    fn row_at<'r>(runs: &'r Runs, name: &str, t: u64) -> (&'r str, Vec<&'r str>, Option<&'r str>) {
        let timeline = runs.timelines.iter().find(|x| x.name == name).unwrap();
        let row = timeline.rows.iter().find(|r| r.t_ms == t).unwrap();
        let outputs = row.outputs.iter().map(String::as_str).collect();
        (row.state, outputs, row.fault)
    }

    #[test]
    fn the_rf_generators_scenarios_reach_everything() {
        let runs = rf_runs();
        assert_eq!(runs.uncovered(), Vec::<String>::new());
        assert_eq!(runs.initial(), ["off"]);
    }

    /// All off switches RF off, the setpoint to zero, and a selectable
    /// regulation back to forward, in the same cycle.
    #[test]
    fn all_off_switches_rf_off() {
        let runs = rf_runs();
        let off = |outputs| ("off", outputs, None);
        assert_eq!(row_at(&runs, "all_off", 2000), off(vec!["off", "0"]));
        let load = "all_off_in_load_regulation";
        assert_eq!(row_at(&runs, load, 2000), off(vec!["off", "0", "off"]));
    }

    /// The regulation output is shown only by a generator that has one, at
    /// the level the cyclic task writes.
    #[test]
    fn a_regulation_output_has_the_level_on_the_terminal() {
        let runs = rf_runs();
        let mode = |name, t| row_at(&runs, name, t).1.get(2).copied();
        assert_eq!(mode("all_off", 100), None);
        let (on, off) = ("regulation", "regulation_load_level_off");
        assert_eq!((mode(on, 0), mode(on, 100)), (Some("off"), Some("on")));
        assert_eq!((mode(off, 0), mode(off, 100)), (Some("on"), Some("off")));
    }

    const THROTTLE_VALVE: &str =
        include_str!("../../../docs/devices/throttle_valve.scenarios.toml");

    fn throttle_valve_runs() -> Runs {
        let scenarios = parse_scenarios(DeviceKind::ThrottleValve, THROTTLE_VALVE).unwrap();
        Runs::of(DeviceKind::ThrottleValve, &scenarios).unwrap()
    }

    #[test]
    fn the_throttle_valves_scenarios_reach_everything() {
        let runs = throttle_valve_runs();
        assert_eq!(runs.uncovered(), Vec::<String>::new());
        assert_eq!(runs.initial(), ["idle"]);
    }

    /// All off switches off the set point and both lines in the same cycle
    /// and leaves the valve idle, or in the fault it was in.
    #[test]
    fn all_off_leaves_a_throttle_valve_to_itself() {
        let runs = throttle_valve_runs();
        let off = || vec!["0", "off", "off"];
        let closed = "all_off_while_closed";
        let held = ("closed", vec!["0", "off", "on"], None);
        assert_eq!(row_at(&runs, "all_off", 500).1, ["100", "off", "off"]);
        assert_eq!(row_at(&runs, "all_off", 2000), ("idle", off(), None));
        assert_eq!(row_at(&runs, closed, 0), held);
        assert_eq!(row_at(&runs, closed, 1000), ("idle", off(), None));
        let fault = ("fault", off(), Some("travel_timeout"));
        assert_eq!(row_at(&runs, "all_off_in_a_fault", 3500), fault);
    }

    const TEMPERATURE: &str =
        include_str!("../../../docs/devices/temperature_controller.scenarios.toml");

    fn temperature_runs() -> Runs {
        let kind = DeviceKind::TemperatureController;
        let scenarios = parse_scenarios(kind, TEMPERATURE).unwrap();
        Runs::of(kind, &scenarios).unwrap()
    }

    #[test]
    fn the_temperature_controllers_scenarios_reach_everything() {
        let runs = temperature_runs();
        assert_eq!(runs.uncovered(), Vec::<String>::new());
        assert_eq!(runs.initial(), ["off"]);
    }

    /// All off asks for stop in the same cycle and leaves the set point, as
    /// in the cyclic task, also in a fault that holds.
    #[test]
    fn all_off_stops_a_temperature_controller_and_leaves_its_set_point() {
        let runs = temperature_runs();
        let held = "all_off_in_a_held_fault";
        assert_eq!(
            row_at(&runs, "all_off", 2000),
            ("off", vec!["80", "off"], None)
        );
        let fault = |run| ("fault", vec!["80", run], Some("io_invalid"));
        assert_eq!(row_at(&runs, held, 2000), fault("on"));
        assert_eq!(row_at(&runs, held, 3000), fault("off"));
    }

    const CONTACTOR: &str = include_str!("../../../docs/devices/contactor.scenarios.toml");

    /// All off opens a contactor in the same cycle.
    #[test]
    fn the_contactors_scenarios_reach_everything() {
        let kind = DeviceKind::Contactor;
        let scenarios = parse_scenarios(kind, CONTACTOR).unwrap();
        let runs = Runs::of(kind, &scenarios).unwrap();
        assert_eq!(runs.uncovered(), Vec::<String>::new());
        let opening = ("switching_off", vec!["off"], None);
        assert_eq!(row_at(&runs, "all_off", 1000), opening);
    }

    const CRYO: &str = include_str!("../../../docs/devices/cryo_pump.scenarios.toml");

    fn cryo_runs() -> Runs {
        let scenarios = parse_scenarios(DeviceKind::CryoPump, CRYO).unwrap();
        Runs::of(DeviceKind::CryoPump, &scenarios).unwrap()
    }

    #[test]
    fn the_cryo_pumps_scenarios_reach_everything() {
        let runs = cryo_runs();
        assert_eq!(runs.uncovered(), Vec::<String>::new());
        assert_eq!(runs.initial(), ["off"]);
    }

    /// All off stops the compressor in the same cycle, also one that a
    /// fault left running, which Reset does not.
    #[test]
    fn all_off_stops_a_cryo_pump_and_reset_does_not() {
        let runs = cryo_runs();
        assert_eq!(row_at(&runs, "all_off", 2000), ("off", vec!["off"], None));
        let held = ("fault", vec!["off"], Some("warm"));
        assert_eq!(row_at(&runs, "all_off_in_a_held_fault", 3000), held);
        let cooling = ("cooling", vec!["on"], None);
        assert_eq!(row_at(&runs, "warm", 5000), cooling);
    }

    const DRIVE: &str = include_str!("../../../docs/devices/rotation_drive.scenarios.toml");

    #[test]
    fn the_rotation_drives_scenarios_reach_everything() {
        let kind = DeviceKind::RotationDrive;
        let scenarios = parse_scenarios(kind, DRIVE).unwrap();
        let runs = Runs::of(kind, &scenarios).unwrap();
        assert_eq!(runs.uncovered(), Vec::<String>::new());
        assert_eq!(runs.initial(), ["stopping"]);
        // All off, and the pulse it parks at: zero in the same cycle.
        let zero = ("stopping", vec!["0"], None);
        assert_eq!(row_at(&runs, "all_off", 1000), zero);
        assert_eq!(row_at(&runs, "parks_from_rest", 4000), zero);
        // The first pulse is passed when it may be turning.
        let parking = ("parking", vec!["10"], None);
        assert_eq!(row_at(&runs, "parks_from_running", 2100), parking);
    }

    const GENEVA: &str = include_str!("../../../docs/devices/geneva_indexer.scenarios.toml");

    #[test]
    fn the_geneva_indexers_scenarios_reach_everything() {
        let kind = DeviceKind::GenevaIndexer;
        let scenarios = parse_scenarios(kind, GENEVA).unwrap();
        let runs = Runs::of(kind, &scenarios).unwrap();
        assert_eq!(runs.uncovered(), Vec::<String>::new());
        assert_eq!(runs.initial(), ["unknown"]);
        // All off: the motor and the direction in the same cycle.
        let off = ("unknown", vec!["off", "off"], None);
        assert_eq!(row_at(&runs, "all_off", 1800), off);
        // The motor goes off in the cycle of the index, and the pocket is
        // shown once it has stayed there.
        assert_eq!(
            row_at(&runs, "one_pocket", 1100),
            ("moving", vec!["off"], None)
        );
        let one = runs
            .timelines
            .iter()
            .find(|t| t.name == "one_pocket")
            .unwrap();
        assert_eq!(one.readings, ["setpoint", "pocket"]);
        assert_eq!(one.rows.last().unwrap().readings, ["2", "2"]);
    }

    const RF_MATCH: &str = include_str!("../../../docs/devices/rf_match.scenarios.toml");

    fn rf_match_runs() -> Runs {
        let scenarios = parse_scenarios(DeviceKind::RfMatch, RF_MATCH).unwrap();
        Runs::of(DeviceKind::RfMatch, &scenarios).unwrap()
    }

    #[test]
    fn the_rf_matchs_scenarios_reach_everything() {
        let runs = rf_match_runs();
        assert_eq!(runs.uncovered(), Vec::<String>::new());
        assert_eq!(runs.initial(), ["auto"]);
    }

    /// All off lets go in the same cycle, with the set positions at 0,
    /// which letting go by itself leaves as they are.
    #[test]
    fn all_off_lets_an_rf_match_go() {
        let runs = rf_match_runs();
        let row = |hold, load, tune| vec![hold, load, tune];
        assert_eq!(row_at(&runs, "all_off", 0).1, row("on", "40", "60"));
        let off = ("auto", row("off", "0", "0"), None);
        assert_eq!(row_at(&runs, "all_off", 1000), off);
        let let_go = ("auto", row("off", "40", "60"), None);
        assert_eq!(row_at(&runs, "strike", 2000), let_go);
    }

    #[test]
    fn a_reaction_is_shown_for_each_on_fault() {
        let runs = runs(MFC);
        let after = |fault: &str, on: &str| {
            let r = runs
                .reactions
                .iter()
                .find(|r| r.fault == fault && r.on == on);
            let outputs = &r.unwrap().outputs;
            outputs
                .iter()
                .map(|(word, _, after)| (word.unwrap(), after[0].clone()))
                .collect::<Vec<_>>()
        };
        let both = |zero: &str, hold: &str| vec![("zero", zero.into()), ("hold", hold.into())];
        assert_eq!(after("deviation", "time"), both("0", "100"));
        assert_eq!(after("io_invalid", "bus lost"), both("0", "0"));
    }

    /// A row for the first cycle, each change, and the last cycle, and none
    /// between.
    #[test]
    fn a_row_is_a_change() {
        let runs = runs(MFC);
        let times: Vec<u64> = rows(&runs, "settle").iter().map(|r| r.0).collect();
        assert_eq!(times, [0, 100, 300, 500, 1500, 3000, 3100]);
    }

    /// What is taken away is named.
    #[test]
    fn what_no_scenario_reaches_is_named() {
        let (head, _) = MFC.split_once("[[scenario]]").unwrap();
        let one = |steps: &str| {
            runs(&format!(
                "{head}[[scenario]]\nname = \"a\"\ntitle = \"A\"\nsteps = [{steps}]"
            ))
            .uncovered()
        };
        assert_eq!(
            one("{ until_ms = 100 }"),
            [
                "mfc: no scenario reaches `settling`",
                "mfc: no scenario reaches `controlling`",
                "mfc: no scenario reaches `fault`",
                "mfc: no scenario reaches the fault `settle_timeout`",
                "mfc: no scenario reaches the fault `deviation`",
                "mfc: no scenario reaches the fault `io_invalid`",
                "mfc: no scenario has `mfc.set_flow` accepted",
                "mfc: no scenario has `mfc.reset` accepted",
                "mfc: no scenario reaches a fault with `on_fault = \"zero\"`",
                "mfc: no scenario reaches a fault with `on_fault = \"hold\"`",
                "mfc: no scenario loses the bus",
                "mfc: no scenario has All off",
            ]
        );
        // A command that was refused does not count.
        let refused = one("{ at_ms = 0, command = \"mfc.reset\" }, { until_ms = 100 }");
        assert!(refused.iter().any(|p| p.contains("`mfc.reset` accepted")));
    }

    #[test]
    fn an_edge_is_one_line_with_all_that_show_it() {
        let edges = runs(MFC).edges();
        let edge = |from, on: &str| {
            edges
                .iter()
                .filter(|e| e.from == from && e.on == on)
                .count()
        };
        assert_eq!(edge("idle", "mfc.set_flow"), 1);
        assert_eq!(edge("controlling", "mfc.set_flow 0"), 1);
        assert_eq!(edge("controlling", "time, deviation"), 1);
        let first = &edges[0];
        assert!(first.from == "idle" && first.shown_by.len() > 3);
    }
}
