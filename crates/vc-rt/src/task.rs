use vc_api::behavior::{
    AbortCause, BehaviorAction, BehaviorEvent, BehaviorId, EventKind, HaltCause, Load, Mode, Owner,
    RecipeKey,
};
use vc_api::interlock::MAX_INTERLOCKS;
use vc_api::local::{EventSender, RowSender};
use vc_api::{
    Command, CommandResult, CycleStats, DeviceCommand, DeviceId, DeviceKind, DeviceStatus, Discard,
    InterlockAction, InterlockStatus, Outcome, OutcomeSink, OutputMode, RejectReason, Request,
    SignalId, Snapshot, toggle,
};
use vc_config::{
    Condition, Curve, DeviceSpec, Direction, ResolvedBehaviors, ResolvedBus, ResolvedDevices,
    ResolvedInterlock, Scale, SignalKind,
};
use vc_device::{
    BusDuration, BusTime, Contactor, ContactorCommand, ContactorInputs, CryoCommand, CryoInputs,
    CryoPump, Drive, DriveCommand, DriveInputs, Gauge, GaugeInputs, Geneva, GenevaCommand,
    GenevaInputs, Mfc, MfcCommand, MfcInputs, RfCommand, RfGenerator, RfInputs, RfMatch,
    RfMatchCommand, RfMatchInputs, TemperatureCommand, TemperatureController, TemperatureInputs,
    ThrottleValve, ThrottleValveCommand, ThrottleValveInputs, Turbo, TurboCommand, TurboInputs,
    TwoPosition, TwoPositionCommand, TwoPositionInputs, Valve, ValveCommand, ValveInputs,
};
use vc_io::{InstrumentChange, IoBackend, Ports};
use vc_system::{Devices, System, Taken, Tool};

/// A device state machine.
#[derive(Clone)]
enum Machine {
    TwoPosition(TwoPosition),
    Valve(Valve),
    Gauge(Gauge),
    Mfc(Mfc),
    Turbo(Turbo),
    Rf(RfGenerator),
    ThrottleValve(ThrottleValve),
    Temperature(TemperatureController),
    Contactor(Contactor),
    Match(RfMatch),
    Cryo {
        machine: CryoPump,
        /// Its sensor's, when the input is in volts (D204).
        curve: Option<Curve>,
    },
    Geneva(Geneva),
    Drive(Drive),
}

/// What a device does in this cycle, or in the next one that exchanges.
#[derive(Clone, Copy, PartialEq)]
enum Pending {
    Nothing,
    Command(DeviceCommand),
    /// "All off": leave the output off.
    AllOff,
}

/// The most inputs (an RF match's) and outputs a device has.
const INPUTS: usize = 7;
const OUTPUTS: usize = 3;

/// How an analog output's value becomes raw, and the raw range of its type.
type OutputScale = Option<(Scale, (i32, i32))>;

/// A state machine and its connection to the process image.
#[derive(Clone)]
struct Device {
    machine: Machine,
    kind: DeviceKind,
    /// Image slots of the outputs, `None` for one the device lacks. An RF
    /// generator has RF on, its setpoint, then its regulation mode; a
    /// throttle valve its set point, then the open and close lines; a
    /// temperature controller its set point, then run or stop; an RF match
    /// hold, then its load and tune set positions; an indexer its motor,
    /// then its direction; others have one at most.
    outputs: [Option<usize>; OUTPUTS],
    output_scales: [OutputScale; OUTPUTS],
    /// Digital outputs that are on when the device asks for off.
    invert_outputs: [bool; OUTPUTS],
    /// Image slots of the inputs, `None` for one the device lacks. Rest then
    /// actuated for a two-position device; open then closed for a valve;
    /// the analog input for a gauge or an MFC; at speed then accelerating
    /// for a turbo pump; forward, reflected, then the four status inputs
    /// for an RF generator; pressure, position, then the open and closed
    /// limit switches for a throttle valve; temperature, alarm, then power
    /// for a temperature controller; the load and tune positions, tuning,
    /// failed, then the DC bias and the two errors for an RF match;
    /// temperature then running for a cryo pump; the index, then the pocket
    /// sensors, lowest bit first, for an indexer; the once-a-turn sensor for a rotation
    /// drive.
    inputs: [Option<usize>; INPUTS],
    /// How each analog input's raw value becomes engineering units.
    scales: [Option<Scale>; INPUTS],
    /// Digital inputs that read 0 when asserted.
    invert: [bool; INPUTS],
    /// Inputs that are only shown: one that is not valid is no fault.
    shown: [bool; INPUTS],
    pending: Pending,
    /// The request that set `pending` to a command, for its outcome.
    pending_seq: Option<u32>,
    /// A behavior tree set `pending` (Goal 7). Its result goes to `taken`
    /// instead of an outcome.
    from_tree: bool,
    /// What became of the last command a tree handed over, for its
    /// `command` node to read on its next tick.
    taken: Option<Taken>,
    /// It went to Fault by this cycle's inputs: a Reset in the same cycle
    /// was not sent for that fault and is refused (D236).
    new_fault: bool,
    /// The device's system, as an index into the task's systems, when the
    /// system can run behaviors.
    system: Option<usize>,
    /// The raw value of each output the device last asked for.
    raw: [i32; OUTPUTS],
    /// What blocks its commands (Goal 6). Allocated at startup; the cycle
    /// only reads it.
    interlocks: Box<[ResolvedInterlock]>,
    /// The override latch (D67): interlocks that can be overridden are not
    /// checked. All off and a lost bus clear it.
    overridden: bool,
    /// When each interlock with `on_lost` was first seen not to hold, for
    /// its delay (Goal 8). `None` while it holds or is overridden.
    lost_since: [Option<BusTime>; MAX_INTERLOCKS],
    /// A bit per interlock that has sent its `on_lost` command, until the
    /// device next takes a command from a person or a tree.
    tripped: u16,
    /// A bit per interlock whose `on_lost` command another interlock of
    /// the device blocks (D93).
    held: u16,
}

fn scale_of(bus: &ResolvedBus, signal: usize) -> Option<Scale> {
    bus.signals.get(signal).and_then(|s| s.scale.clone())
}

fn output_scale(bus: &ResolvedBus, signal: usize) -> OutputScale {
    bus.signals
        .get(signal)
        .and_then(|s| s.scale.clone().map(|scale| (scale, s.raw_type.range())))
}

impl Device {
    fn with(machine: Machine, kind: DeviceKind) -> Self {
        Device {
            machine,
            kind,
            outputs: [None; OUTPUTS],
            output_scales: [None, None, None],
            invert_outputs: [false; OUTPUTS],
            inputs: [None; INPUTS],
            scales: Default::default(),
            invert: [false; INPUTS],
            shown: [false; INPUTS],
            pending: Pending::Nothing,
            pending_seq: None,
            from_tree: false,
            taken: None,
            new_fault: false,
            system: None,
            raw: [0; OUTPUTS],
            interlocks: Box::default(),
            overridden: false,
            lost_since: [None; MAX_INTERLOCKS],
            tripped: 0,
            held: 0,
        }
    }

    fn new(spec: &DeviceSpec, bus: &ResolvedBus) -> Self {
        match spec {
            DeviceSpec::TwoPosition {
                config,
                output,
                rest_input,
                actuated_input,
            } => {
                let mut d = Self::with(
                    Machine::TwoPosition(TwoPosition::new(*config)),
                    DeviceKind::TwoPosition,
                );
                d.outputs[0] = Some(*output);
                d.inputs[..2].copy_from_slice(&[*rest_input, *actuated_input]);
                d
            }
            DeviceSpec::Valve {
                config,
                output,
                open_input,
                closed_input,
            } => {
                let mut d = Self::with(Machine::Valve(Valve::new(*config)), DeviceKind::Valve);
                d.outputs[0] = Some(*output);
                d.inputs[..2].copy_from_slice(&[*open_input, *closed_input]);
                d
            }
            DeviceSpec::Gauge { config, input, .. } => {
                let mut d = Self::with(Machine::Gauge(Gauge::new(*config)), DeviceKind::Gauge);
                d.inputs[0] = Some(*input);
                d.scales[0] = scale_of(bus, *input);
                d
            }
            DeviceSpec::Mfc {
                config,
                setpoint,
                flow,
                ..
            } => {
                let mut d = Self::with(Machine::Mfc(Mfc::new(*config)), DeviceKind::Mfc);
                d.outputs[0] = Some(*setpoint);
                d.output_scales[0] = output_scale(bus, *setpoint);
                d.inputs[0] = Some(*flow);
                d.scales[0] = scale_of(bus, *flow);
                d.raw[0] = d.to_raw(0, 0.0);
                d
            }
            DeviceSpec::TurboPump {
                config,
                output,
                at_speed_input,
                accelerating_input,
            } => {
                let mut d = Self::with(Machine::Turbo(Turbo::new(*config)), DeviceKind::TurboPump);
                d.outputs[0] = Some(*output);
                d.inputs[..2].copy_from_slice(&[Some(*at_speed_input), *accelerating_input]);
                d
            }
            DeviceSpec::RfGenerator {
                config,
                rf_on,
                setpoint,
                forward,
                reflected,
                status,
                active_low,
                mode_output,
                ..
            } => {
                let mut d = Self::with(
                    Machine::Rf(RfGenerator::new(*config)),
                    DeviceKind::RfGenerator,
                );
                d.outputs = [Some(*rf_on), Some(*setpoint), mode_output.map(|(s, _)| s)];
                d.invert_outputs[2] = mode_output.is_some_and(|(_, inverted)| inverted);
                d.output_scales[1] = output_scale(bus, *setpoint);
                d.inputs[0] = Some(*forward);
                d.inputs[1] = Some(*reflected);
                d.scales[0] = scale_of(bus, *forward);
                d.scales[1] = scale_of(bus, *reflected);
                d.inputs[2..6].copy_from_slice(status);
                d.invert[2..6].copy_from_slice(active_low);
                d.raw[1] = d.to_raw(1, 0.0);
                d
            }
            DeviceSpec::ThrottleValve {
                config,
                setpoint,
                pressure,
                position,
                open_output,
                close_output,
                open_input,
                closed_input,
                ..
            } => {
                let mut d = Self::with(
                    Machine::ThrottleValve(ThrottleValve::new(*config)),
                    DeviceKind::ThrottleValve,
                );
                d.outputs = [Some(*setpoint), Some(*open_output), Some(*close_output)];
                d.output_scales[0] = output_scale(bus, *setpoint);
                d.inputs[..4].copy_from_slice(&[
                    Some(*pressure),
                    Some(*position),
                    Some(*open_input),
                    Some(*closed_input),
                ]);
                d.scales[0] = scale_of(bus, *pressure);
                d.scales[1] = scale_of(bus, *position);
                d.raw[0] = d.to_raw(0, 0.0);
                d
            }
            DeviceSpec::TemperatureController {
                config,
                setpoint,
                temperature,
                run_output,
                alarm_input,
                power,
            } => {
                let mut d = Self::with(
                    Machine::Temperature(TemperatureController::new(*config)),
                    DeviceKind::TemperatureController,
                );
                d.outputs[..2].copy_from_slice(&[Some(*setpoint), Some(*run_output)]);
                d.output_scales[0] = output_scale(bus, *setpoint);
                d.inputs[..3].copy_from_slice(&[Some(*temperature), *alarm_input, *power]);
                d.scales[0] = scale_of(bus, *temperature);
                d.scales[2] = power.and_then(|p| scale_of(bus, p));
                d.shown[2] = true;
                d.raw[0] = d.to_raw(0, 0.0);
                d
            }
            DeviceSpec::Contactor {
                config,
                output,
                contact_input,
            } => {
                let mut d = Self::with(
                    Machine::Contactor(Contactor::new(*config)),
                    DeviceKind::Contactor,
                );
                d.outputs[0] = Some(*output);
                d.inputs[0] = *contact_input;
                d
            }
            DeviceSpec::CryoPump {
                config,
                compressor,
                temperature,
                curve,
                running_input,
            } => {
                let machine = Machine::Cryo {
                    machine: CryoPump::new(*config),
                    curve: curve.clone(),
                };
                let mut d = Self::with(machine, DeviceKind::CryoPump);
                d.outputs[0] = Some(*compressor);
                d.inputs[..2].copy_from_slice(&[Some(*temperature), *running_input]);
                d.scales[0] = scale_of(bus, *temperature);
                d
            }
            DeviceSpec::RotationDrive {
                config,
                speed,
                turn_input,
                ..
            } => {
                let machine = Machine::Drive(Drive::new(*config));
                let mut d = Self::with(machine, DeviceKind::RotationDrive);
                d.outputs[0] = Some(*speed);
                d.output_scales[0] = output_scale(bus, *speed);
                d.inputs[0] = Some(*turn_input);
                d.raw[0] = d.to_raw(0, 0.0);
                d
            }
            DeviceSpec::GenevaIndexer {
                config,
                run,
                reverse,
                index_input,
                position_inputs,
            } => {
                let machine = Machine::Geneva(Geneva::new(*config));
                let mut d = Self::with(machine, DeviceKind::GenevaIndexer);
                d.outputs[..2].copy_from_slice(&[Some(*run), *reverse]);
                d.inputs[0] = Some(*index_input);
                for (slot, s) in d.inputs[1..].iter_mut().zip(position_inputs) {
                    *slot = Some(*s);
                }
                d
            }
            DeviceSpec::RfMatch {
                config,
                hold,
                setpoints,
                positions,
                status,
                active_low,
                readings,
            } => {
                let mut d = Self::with(Machine::Match(RfMatch::new(*config)), DeviceKind::RfMatch);
                d.outputs[0] = Some(*hold);
                for (n, s) in setpoints.iter().flatten().enumerate() {
                    d.outputs[n + 1] = Some(*s);
                    d.output_scales[n + 1] = output_scale(bus, *s);
                    d.raw[n + 1] = d.to_raw(n + 1, 0.0);
                }
                d.inputs[..2].copy_from_slice(&positions.map(Some));
                d.inputs[2..4].copy_from_slice(status);
                d.inputs[4..].copy_from_slice(readings);
                d.invert[2..4].copy_from_slice(active_low);
                for n in 0..INPUTS {
                    d.scales[n] = d.inputs[n].and_then(|s| scale_of(bus, s));
                }
                // Nothing acts on that the motors run, nor on the readings
                // (D194, D195).
                for n in [2, 4, 5, 6] {
                    d.shown[n] = true;
                }
                d
            }
        }
    }

    /// The raw value for analog output `n` at `value` in engineering units.
    fn to_raw(&self, n: usize, value: f32) -> i32 {
        match &self.output_scales[n] {
            Some((scale, (lo, hi))) => scale.to_raw(value).clamp(*lo, *hi),
            // `as` saturates.
            None => value.round() as i32,
        }
    }

    /// Switch the machine's outputs off. In fault that is all it takes: the
    /// state stays, and the next step writes them.
    fn clear_output(&mut self) {
        match &mut self.machine {
            Machine::TwoPosition(m) => m.clear_output(),
            Machine::Valve(m) => m.clear_output(),
            Machine::Gauge(_) => {}
            Machine::Mfc(m) => m.clear_output(),
            Machine::Turbo(m) => m.clear_output(),
            Machine::Rf(m) => m.clear_output(),
            Machine::ThrottleValve(m) => m.clear_output(),
            Machine::Temperature(m) => m.clear_output(),
            Machine::Contactor(m) => m.clear_output(),
            Machine::Match(m) => m.clear_output(),
            Machine::Cryo { machine, .. } => machine.clear_output(),
            Machine::Geneva(m) => m.clear_output(),
            Machine::Drive(m) => m.clear_output(),
        }
    }

    /// The outputs go off now; the machine follows at its next step.
    fn all_off(&mut self) {
        self.pending = Pending::AllOff;
        self.from_tree = false;
        self.overridden = false;
        self.forget_trips();
        self.clear_output();
        if let Machine::Temperature(_) = self.machine {
            // Stop, and the set point stays.
            self.raw[1] = 0;
            return;
        }
        self.raw = [0; OUTPUTS];
        if let Machine::Mfc(_) | Machine::ThrottleValve(_) | Machine::Drive(_) = self.machine {
            self.raw[0] = self.to_raw(0, 0.0);
        }
        if let Machine::Rf(_) | Machine::Match(_) = self.machine {
            self.raw[1] = self.to_raw(1, 0.0);
        }
        if let Machine::Match(_) = self.machine {
            self.raw[2] = self.to_raw(2, 0.0);
        }
    }

    /// All off and a lost bus: nothing is tripped or held, and every
    /// delay starts again.
    fn forget_trips(&mut self) {
        self.lost_since = [None; MAX_INTERLOCKS];
        self.tripped = 0;
        self.held = 0;
    }

    fn status(&self, now: BusTime) -> DeviceStatus {
        match &self.machine {
            Machine::TwoPosition(m) => DeviceStatus::TwoPosition(m.status(now)),
            Machine::Valve(m) => DeviceStatus::Valve(m.status(now)),
            Machine::Gauge(m) => DeviceStatus::Gauge(m.status()),
            Machine::Mfc(m) => DeviceStatus::Mfc(m.status(now)),
            Machine::Turbo(m) => DeviceStatus::TurboPump(m.status(now)),
            Machine::Rf(m) => DeviceStatus::RfGenerator(m.status(now)),
            Machine::ThrottleValve(m) => DeviceStatus::ThrottleValve(m.status(now)),
            Machine::Temperature(m) => DeviceStatus::TemperatureController(m.status(now)),
            Machine::Contactor(m) => DeviceStatus::Contactor(m.status(now)),
            Machine::Match(m) => DeviceStatus::RfMatch(m.status(now)),
            Machine::Cryo { machine, .. } => DeviceStatus::CryoPump(machine.status(now)),
            Machine::Geneva(m) => DeviceStatus::GenevaIndexer(m.status(now)),
            Machine::Drive(m) => DeviceStatus::RotationDrive(m.status(now)),
        }
    }

    /// The first step of a cycle: take the inputs, with no command, so that
    /// what the device was doing is judged, and everyone sees it, before
    /// anything is decided (D235, D236). All off is the exception. It is
    /// taken here, or an output held on by a fault in this cycle would stay
    /// on.
    fn observe(
        &mut self,
        now: BusTime,
        image: &[i32],
        input_ok: impl Fn(usize) -> bool,
        bus_lost: bool,
    ) {
        let was_fault = self.status(now).is_fault();
        let pending = match self.pending {
            Pending::AllOff => Pending::AllOff,
            Pending::Nothing | Pending::Command(_) => Pending::Nothing,
        };
        self.step(now, image, input_ok, bus_lost, pending);
        self.new_fault = !was_fault && self.status(now).is_fault();
    }

    /// The pending command, if there is one: a second step at the same time,
    /// so no filter or timer runs on between the two. Returns whether it was
    /// rejected.
    fn take_command(
        &mut self,
        now: BusTime,
        image: &[i32],
        input_ok: impl Fn(usize) -> bool,
    ) -> bool {
        match std::mem::replace(&mut self.pending, Pending::Nothing) {
            Pending::Nothing | Pending::AllOff => false,
            Pending::Command(DeviceCommand::Reset) if self.new_fault => true,
            command => self.step(now, image, input_ok, false, command),
        }
    }

    /// One step with `pending`. `input_ok` says whether a slot can be
    /// believed. Returns whether a command was rejected.
    fn step(
        &mut self,
        now: BusTime,
        image: &[i32],
        input_ok: impl Fn(usize) -> bool,
        bus_lost: bool,
        pending: Pending,
    ) -> bool {
        let ok = |n: usize| self.inputs[n].is_none_or(&input_ok);
        // Without process data nothing a device reads is valid, including a
        // device with no inputs at all (a valve with travel times), so a
        // lost bus faults every device and its outputs stay off when the
        // bus comes back.
        let valid = !bus_lost && (0..INPUTS).all(|n| self.shown[n] || ok(n));
        let raw_of = |n: usize| self.inputs[n].and_then(|slot| image.get(slot)).copied();
        // A digital input, asserted or not; `None` when not wired.
        let digital = |n: usize| raw_of(n).map(|v| (v != 0) != self.invert[n]);
        let on = |n: usize| digital(n).unwrap_or(false);
        let analog = |n: usize| {
            raw_of(n).map_or(f32::NAN, |raw| match &self.scales[n] {
                Some(scale) => scale.to_eng(raw),
                None => raw as f32,
            })
        };
        let (raw, rejected) = match &mut self.machine {
            Machine::TwoPosition(m) => {
                let command = match pending {
                    Pending::AllOff | Pending::Command(DeviceCommand::Return) => {
                        Some(TwoPositionCommand::Return)
                    }
                    Pending::Command(DeviceCommand::Actuate) => Some(TwoPositionCommand::Actuate),
                    Pending::Command(DeviceCommand::Reset) => Some(TwoPositionCommand::Reset),
                    // Commands of other kinds never get this far.
                    Pending::Nothing | Pending::Command(_) => None,
                };
                let inputs = TwoPositionInputs {
                    rest: on(0),
                    actuated: on(1),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                ([i32::from(r.output), 0, 0], r.command_rejected)
            }
            Machine::Valve(m) => {
                let command = match pending {
                    Pending::AllOff => Some(m.rest_command()),
                    Pending::Command(DeviceCommand::Open) => Some(ValveCommand::Open),
                    Pending::Command(DeviceCommand::Close) => Some(ValveCommand::Close),
                    Pending::Command(DeviceCommand::Reset) => Some(ValveCommand::Reset),
                    Pending::Nothing | Pending::Command(_) => None,
                };
                let inputs = ValveInputs {
                    open: on(0),
                    closed: on(1),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                ([i32::from(r.output), 0, 0], r.command_rejected)
            }
            Machine::Gauge(m) => {
                m.step(GaugeInputs {
                    value: analog(0),
                    valid,
                });
                ([0; OUTPUTS], false)
            }
            Machine::Mfc(m) => {
                let command = match pending {
                    Pending::AllOff => Some(MfcCommand::SetFlow(0.0)),
                    Pending::Command(DeviceCommand::SetFlow(v)) => Some(MfcCommand::SetFlow(v)),
                    Pending::Command(DeviceCommand::Reset) => Some(MfcCommand::Reset),
                    Pending::Nothing | Pending::Command(_) => None,
                };
                let inputs = MfcInputs {
                    flow: analog(0),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                ([self.to_raw(0, r.output), 0, 0], r.command_rejected)
            }
            Machine::Turbo(m) => {
                let command = match pending {
                    Pending::AllOff | Pending::Command(DeviceCommand::Stop) => {
                        Some(TurboCommand::Stop)
                    }
                    Pending::Command(DeviceCommand::Start) => Some(TurboCommand::Start),
                    Pending::Command(DeviceCommand::Reset) => Some(TurboCommand::Reset),
                    Pending::Nothing | Pending::Command(_) => None,
                };
                let inputs = TurboInputs {
                    at_speed: on(0),
                    accelerating: digital(1),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                ([i32::from(r.output), 0, 0], r.command_rejected)
            }
            Machine::Rf(m) => {
                let command = match pending {
                    Pending::AllOff | Pending::Command(DeviceCommand::RfOff) => {
                        Some(RfCommand::RfOff)
                    }
                    Pending::Command(DeviceCommand::RfOn) => Some(RfCommand::RfOn),
                    Pending::Command(DeviceCommand::SetPower(v)) => Some(RfCommand::SetPower(v)),
                    Pending::Command(DeviceCommand::SetMode(m)) => Some(RfCommand::SetMode(m)),
                    Pending::Command(DeviceCommand::Reset) => Some(RfCommand::Reset),
                    Pending::Nothing | Pending::Command(_) => None,
                };
                let inputs = RfInputs {
                    forward: analog(0),
                    reflected: analog(1),
                    rf_status: digital(2),
                    ac_on: digital(3),
                    overtemp: digital(4),
                    at_limit: digital(5),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                let mode = r.load_mode != self.invert_outputs[2];
                (
                    [
                        i32::from(r.rf_on),
                        self.to_raw(1, r.setpoint),
                        i32::from(mode),
                    ],
                    r.command_rejected,
                )
            }
            Machine::ThrottleValve(m) => {
                let command = match pending {
                    Pending::AllOff => {
                        m.rest();
                        None
                    }
                    Pending::Command(DeviceCommand::Open) => Some(ThrottleValveCommand::Open),
                    Pending::Command(DeviceCommand::Close) => Some(ThrottleValveCommand::Close),
                    Pending::Command(DeviceCommand::SetPressure(v)) => {
                        Some(ThrottleValveCommand::SetPressure(v))
                    }
                    Pending::Command(DeviceCommand::Reset) => Some(ThrottleValveCommand::Reset),
                    Pending::Nothing | Pending::Command(_) => None,
                };
                let inputs = ThrottleValveInputs {
                    pressure: analog(0),
                    position: analog(1),
                    open: on(2),
                    closed: on(3),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                (
                    [
                        self.to_raw(0, r.setpoint),
                        i32::from(r.open),
                        i32::from(r.close),
                    ],
                    r.command_rejected,
                )
            }
            Machine::Contactor(m) => {
                let command = match pending {
                    Pending::AllOff | Pending::Command(DeviceCommand::SwitchOff) => {
                        Some(ContactorCommand::Off)
                    }
                    Pending::Command(DeviceCommand::SwitchOn) => Some(ContactorCommand::On),
                    Pending::Command(DeviceCommand::Reset) => Some(ContactorCommand::Reset),
                    Pending::Nothing | Pending::Command(_) => None,
                };
                let inputs = ContactorInputs {
                    contact: on(0),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                ([i32::from(r.output), 0, 0], r.command_rejected)
            }
            Machine::Match(m) => {
                let command = match pending {
                    Pending::AllOff => {
                        m.rest();
                        None
                    }
                    Pending::Command(DeviceCommand::MatchAuto) => Some(RfMatchCommand::Auto),
                    Pending::Command(DeviceCommand::MatchHold) => Some(RfMatchCommand::Hold),
                    Pending::Command(DeviceCommand::SetLoad(v)) => Some(RfMatchCommand::SetLoad(v)),
                    Pending::Command(DeviceCommand::SetTune(v)) => Some(RfMatchCommand::SetTune(v)),
                    Pending::Command(DeviceCommand::Reset) => Some(RfMatchCommand::Reset),
                    Pending::Nothing | Pending::Command(_) => None,
                };
                // None for one that is not wired, or not valid: that is no
                // fault, as nothing acts on it.
                let reading =
                    |n: usize| (self.inputs[n].is_some() && !bus_lost && ok(n)).then(|| analog(n));
                let inputs = RfMatchInputs {
                    load_position: analog(0),
                    tune_position: analog(1),
                    tuning: digital(2).filter(|_| !bus_lost && ok(2)),
                    failed: digital(3),
                    dc_bias: reading(4),
                    mag_error: reading(5),
                    phase_error: reading(6),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                let set = |n: usize, v: f32| self.outputs[n].map_or(0, |_| self.to_raw(n, v));
                (
                    [
                        i32::from(r.hold),
                        set(1, r.load_setpoint),
                        set(2, r.tune_setpoint),
                    ],
                    r.command_rejected,
                )
            }
            Machine::Cryo { machine: m, curve } => {
                let command = match pending {
                    Pending::AllOff | Pending::Command(DeviceCommand::Stop) => {
                        Some(CryoCommand::Stop)
                    }
                    Pending::Command(DeviceCommand::Start) => Some(CryoCommand::Start),
                    Pending::Command(DeviceCommand::Reset) => Some(CryoCommand::Reset),
                    Pending::Nothing | Pending::Command(_) => None,
                };
                let inputs = CryoInputs {
                    // Off its curve it is no temperature.
                    temperature: match curve {
                        Some(curve) => curve.kelvin(analog(0)),
                        None => Some(analog(0)),
                    },
                    running: digital(1),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                ([i32::from(r.compressor), 0, 0], r.command_rejected)
            }
            Machine::Drive(m) => {
                let command = match pending {
                    Pending::AllOff | Pending::Command(DeviceCommand::Stop) => {
                        Some(DriveCommand::Stop)
                    }
                    Pending::Command(DeviceCommand::StartAt(v)) => Some(DriveCommand::Start(v)),
                    Pending::Command(DeviceCommand::Park) => Some(DriveCommand::Park),
                    Pending::Command(DeviceCommand::Reset) => Some(DriveCommand::Reset),
                    Pending::Nothing | Pending::Command(_) => None,
                };
                let inputs = DriveInputs {
                    turn: on(0),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                ([self.to_raw(0, r.speed), 0, 0], r.command_rejected)
            }
            Machine::Geneva(m) => {
                let command = match pending {
                    Pending::AllOff | Pending::Command(DeviceCommand::Stop) => {
                        Some(GenevaCommand::Stop)
                    }
                    Pending::Command(DeviceCommand::GoTo(v)) => Some(GenevaCommand::Go(v)),
                    Pending::Command(DeviceCommand::Reset) => Some(GenevaCommand::Reset),
                    Pending::Nothing | Pending::Command(_) => None,
                };
                let inputs = GenevaInputs {
                    index: on(0),
                    code: (1..INPUTS).fold(0, |code, n| code | u8::from(on(n)) << (n - 1)),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                (
                    [i32::from(r.run), i32::from(r.reverse), 0],
                    r.command_rejected,
                )
            }
            Machine::Temperature(m) => {
                let command = match pending {
                    Pending::AllOff | Pending::Command(DeviceCommand::TempOff) => {
                        Some(TemperatureCommand::Off)
                    }
                    Pending::Command(DeviceCommand::SetTemperature(v)) => {
                        Some(TemperatureCommand::SetTemperature(v))
                    }
                    Pending::Command(DeviceCommand::Reset) => Some(TemperatureCommand::Reset),
                    Pending::Nothing | Pending::Command(_) => None,
                };
                let inputs = TemperatureInputs {
                    temperature: analog(0),
                    alarm: digital(1).filter(|_| !bus_lost && ok(1)),
                    power: (self.inputs[2].is_some() && !bus_lost && ok(2)).then(|| analog(2)),
                    valid,
                    bus_lost,
                };
                let r = m.step(now, inputs, command);
                // The slot keeps what it has until a set point is given.
                let setpoint = r.setpoint.map_or(self.raw[0], |v| self.to_raw(0, v));
                ([setpoint, i32::from(r.run), 0], r.command_rejected)
            }
        };
        self.raw = raw;
        // "All off" asks a device in `Fault` to return; that is not a
        // mistake to count.
        rejected && pending != Pending::AllOff
    }
}

/// What the task does with a signal each cycle.
#[derive(Clone, Copy, Debug)]
enum Role {
    Input,
    DigitalOutput {
        mode: OutputMode,
        /// Cycle at which the current toggle phase started.
        phase_origin: u64,
        /// Shortest half period the hardware should be asked for.
        min_half_period_cycles: u32,
    },
    AnalogOutput {
        /// The commanded raw value.
        raw: i32,
    },
}

#[derive(Clone, Debug)]
struct Signal {
    role: Role,
    scale: Option<Scale>,
    /// Image slots of the status bits that mark this input invalid.
    fault: Box<[usize]>,
    /// Lowest and highest raw value of the signal's type.
    range: (i32, i32),
    /// Raw value for "all off" and shutdown.
    safe: i32,
    /// A device owns this signal and is its only writer.
    owned: bool,
    /// It is part of a serial port's handshake, and the port is its only
    /// writer.
    port: bool,
}

impl Signal {
    /// The raw value to write this cycle; `None` for inputs.
    fn output(&self, cycle: u64) -> Option<i32> {
        match self.role {
            Role::Input => None,
            Role::AnalogOutput { raw } => Some(raw),
            Role::DigitalOutput {
                mode: OutputMode::Manual { on },
                ..
            } => Some(i32::from(on)),
            Role::DigitalOutput {
                mode: OutputMode::Toggle { half_period_cycles },
                phase_origin,
                ..
            } => {
                let half = u64::from(half_period_cycles.max(1));
                Some(i32::from((cycle - phase_origin) / half % 2 == 0))
            }
        }
    }

    fn all_off(&mut self) {
        match &mut self.role {
            Role::Input => {}
            Role::DigitalOutput { mode, .. } => *mode = OutputMode::Manual { on: self.safe != 0 },
            Role::AnalogOutput { raw } => *raw = self.safe,
        }
    }

    /// Go on from the value an instrument has.
    fn adopt(&mut self, value: i32) {
        match &mut self.role {
            Role::Input => {}
            Role::DigitalOutput { mode, .. } => *mode = OutputMode::Manual { on: value != 0 },
            Role::AnalogOutput { raw } => *raw = value,
        }
    }
}

/// Consecutive cycles without complete process data after which the bus
/// counts as lost and every output is switched to its safe value: 30 ms
/// at 10 ms, well inside the 100 ms sync-manager watchdog of the output
/// terminals. A single lost frame does not switch anything off.
pub const BUS_LOSS_CYCLES: u32 = 3;

/// One cycle of I/O work over a backend: exchange the process image,
/// apply commands, drive the outputs, scale to engineering units.
///
/// All state is sized in [`CyclicTask::new`]; [`CyclicTask::step`] does
/// not allocate or block.
///
/// Output commands are accepted only while process data is being
/// exchanged. When it stops for [`BUS_LOSS_CYCLES`] cycles every output
/// goes to its safe value and stays there until commanded again, so a
/// bus that comes back (a cable re-plugged) comes back with outputs off.
///
/// Dropping the task (including during a panic
/// unwind) writes every output's safe value and sends once more.
pub struct CyclicTask<B: IoBackend> {
    backend: B,
    /// The serial ports (Goal 17), between the backend and the image.
    ports: Ports,
    cycle: u64,
    signals: Box<[Signal]>,
    /// The process image, one raw value per signal.
    image: Box<[i32]>,
    rejected: u64,
    outcomes_lost: u64,
    /// Consecutive cycles without complete process data.
    bad_cycles: u32,
    /// Process data has been exchanged since the start or the last loss.
    exchanged: bool,
    bus_losses: u64,
    /// The bus was declared lost and process data has not come back.
    bus_lost: bool,
    devices: Box<[Device]>,
    /// The systems that can run behaviors (Goal 7): one per declared
    /// system, in the device file's order. Ticked before the devices.
    systems: Box<[System]>,
    /// For each system of the device file, its place in `systems`.
    system_slots: Box<[Option<usize>]>,
    /// For each of `systems`, its place among the device file's systems.
    system_numbers: Box<[u16]>,
    /// The tool as an owner, when the task was given behaviors. Ticked
    /// before the systems.
    tool: Option<Tool>,
    /// Where behavior events go; without it they are dropped uncounted.
    events: Option<EventSender>,
    /// Behavior events that found the ring full, or did not fit in an
    /// owner's room for one cycle.
    events_lost: u64,
    /// Where process data rows go (Goal 12); without it they are dropped
    /// uncounted.
    rows: Option<RowSender>,
    /// Rows that found the ring full.
    rows_lost: u64,
}

impl<B: IoBackend> CyclicTask<B> {
    /// A task for `bus` with no devices and every output at its safe value.
    /// `backend` must have been built for the same bus. `cycle_rate_hz` is
    /// used to turn toggle limits into cycles.
    pub fn new(backend: B, bus: &ResolvedBus, cycle_rate_hz: f64) -> Self {
        Self::with_devices(backend, bus, &ResolvedDevices::default(), cycle_rate_hz)
    }

    /// [`new`](Self::new), with `devices` stepped every cycle. Device `n`
    /// is [`DeviceId`]`(n)`. Signals a device owns are written only by it.
    pub fn with_devices(
        backend: B,
        bus: &ResolvedBus,
        devices: &ResolvedDevices,
        cycle_rate_hz: f64,
    ) -> Self {
        let none = ResolvedBehaviors::default();
        Self::with_behaviors(backend, bus, devices, &none, cycle_rate_hz)
    }

    /// [`with_devices`](Self::with_devices), with the behaviors of
    /// `behaviors`, which must have been resolved against the same
    /// devices. Each of its systems starts in Manual with its state
    /// `unknown`; a system it does not list stays manual for good.
    pub fn with_behaviors(
        backend: B,
        bus: &ResolvedBus,
        devices: &ResolvedDevices,
        behaviors: &ResolvedBehaviors,
        cycle_rate_hz: f64,
    ) -> Self {
        let mut system_slots = vec![None; devices.systems.len()];
        let mut system_numbers = Vec::new();
        let mut systems = Vec::new();
        for owner in &behaviors.owners {
            let Owner::System(n) = owner.owner else {
                continue;
            };
            let Some(system) = devices.systems.get(usize::from(n)) else {
                continue;
            };
            let ids: Vec<DeviceId> = system
                .devices
                .iter()
                .filter_map(|d| u16::try_from(*d).ok().map(DeviceId))
                .collect();
            let trees = owner
                .behaviors
                .iter()
                .map(vc_config::ResolvedBehavior::behavior)
                .collect();
            system_slots[usize::from(n)] = Some(systems.len());
            system_numbers.push(n);
            let mut system = System::new(&ids, owner.states.len(), trees);
            // Its settings' defaults until a settings file's values are
            // loaded (Goal 13, D142).
            if let Some(table) = vc_api::behavior::SettingsTable::new(&owner.default_numbers()) {
                system.load_settings(&table);
            }
            systems.push(system);
        }
        let tool = behaviors
            .owners
            .iter()
            .find(|o| o.owner == Owner::Tool)
            .map(|owner| {
                let trees = owner.behaviors.iter().map(|b| b.behavior()).collect();
                Tool::new(owner.states.len(), trees, &system_slots)
            });
        let slot_of = |device: usize| {
            let system = devices
                .systems
                .iter()
                .position(|s| s.devices.contains(&device))?;
            system_slots[system]
        };
        let signals: Box<[Signal]> = bus
            .signals
            .iter()
            .enumerate()
            .map(|(index, s)| {
                let role = match (s.direction, s.kind()) {
                    (Direction::Input, _) => Role::Input,
                    (Direction::Output, SignalKind::Digital) => Role::DigitalOutput {
                        mode: OutputMode::Manual { on: s.safe != 0 },
                        phase_origin: 0,
                        min_half_period_cycles: s.max_toggle_hz.map_or(1, |hz| {
                            toggle::min_half_period_cycles(f64::from(hz), cycle_rate_hz)
                        }),
                    },
                    (Direction::Output, SignalKind::Analog) => Role::AnalogOutput { raw: s.safe },
                };
                Signal {
                    role,
                    scale: s.scale.clone(),
                    fault: s.fault.clone().into(),
                    range: s.raw_type.range(),
                    safe: s.safe,
                    owned: devices.owner(index).is_some(),
                    port: bus.port_of(index).is_some(),
                }
            })
            .collect();
        Self {
            backend,
            ports: Ports::new(bus),
            cycle: 0,
            image: vec![0; signals.len()].into(),
            signals,
            rejected: 0,
            outcomes_lost: 0,
            bad_cycles: 0,
            exchanged: false,
            bus_losses: 0,
            bus_lost: false,
            devices: devices
                .devices
                .iter()
                .enumerate()
                .map(|(n, d)| Device {
                    interlocks: d.interlocks.clone().into(),
                    system: slot_of(n),
                    ..Device::new(&d.spec, bus)
                })
                .collect(),
            systems: systems.into(),
            system_slots: system_slots.into(),
            system_numbers: system_numbers.into(),
            tool,
            events: None,
            events_lost: 0,
            rows: None,
            rows_lost: 0,
        }
    }

    /// A task that goes on from where this one is, and of its own: what one
    /// does the other does not see. It has no rings: give it its own with
    /// [`set_events`](Self::set_events) and [`set_rows`](Self::set_rows).
    /// For the trials (D224): it allocates. An application uses it only to
    /// make a trial ready to replay (D226), before its thread starts.
    pub fn copy(&self) -> Self
    where
        B: Clone,
    {
        Self {
            backend: self.backend.clone(),
            ports: self.ports.clone(),
            cycle: self.cycle,
            signals: self.signals.clone(),
            image: self.image.clone(),
            rejected: self.rejected,
            outcomes_lost: self.outcomes_lost,
            bad_cycles: self.bad_cycles,
            exchanged: self.exchanged,
            bus_losses: self.bus_losses,
            bus_lost: self.bus_lost,
            devices: self.devices.clone(),
            systems: self.systems.clone(),
            system_slots: self.system_slots.clone(),
            system_numbers: self.system_numbers.clone(),
            tool: self.tool.clone(),
            events: None,
            events_lost: self.events_lost,
            rows: None,
            rows_lost: self.rows_lost,
        }
    }

    /// The cycle number the next [`step`](Self::step) will run as.
    pub fn next_cycle(&self) -> u64 {
        self.cycle
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Run one cycle: receive, apply `requests`, read inputs and let every
    /// device take them, withdraw the states they end, tick the trees, then
    /// each device's trips, interlocks, and command in turn, write outputs,
    /// send. Overwrites every field of `snapshot`, carrying
    /// `timing` through unchanged. `snapshot` should have been made with
    /// [`Snapshot::new`] for this bus; slots it lacks are skipped.
    ///
    /// Pushes one outcome per request into `outcomes`, in this cycle. An
    /// outcome that does not fit is dropped and counted in
    /// [`Snapshot::outcomes_lost`].
    pub fn step(
        &mut self,
        requests: impl IntoIterator<Item = Request>,
        timing: CycleStats,
        snapshot: &mut Snapshot,
        outcomes: &mut impl OutcomeSink,
    ) {
        self.backend.receive();
        let now = self.backend.bus_time();
        let bus = self.backend.bus_state();
        if bus.wkc_ok {
            self.bus_lost = false;
            self.bad_cycles = 0;
            self.exchanged = true;
        } else {
            self.bad_cycles = self.bad_cycles.saturating_add(1);
            // A bus still starting up is not lost: nothing could have been
            // switched on yet.
            if self.bad_cycles == BUS_LOSS_CYCLES && self.exchanged {
                self.exchanged = false;
                self.bus_lost = true;
                self.signals.iter_mut().for_each(Signal::all_off);
                self.devices.iter_mut().for_each(|d| {
                    d.overridden = false;
                    d.forget_trips();
                });
                // Every behavior stops and every system goes to Manual;
                // nothing restarts when the bus returns (D75).
                self.release(HaltCause::BusLost);
                self.ports.reset();
                self.bus_losses += 1;
            }
        }
        // Everything that is taken with an All off, and comes after it, is
        // refused (D241): the link gives All off first.
        let mut all_off = false;
        for request in requests {
            if request.command == Command::AllOff {
                all_off = true;
            } else if all_off {
                self.rejected += 1;
                let outcome = Outcome {
                    seq: request.seq,
                    cycle: self.cycle,
                    result: CommandResult::Rejected(RejectReason::OverriddenByAllOff),
                };
                report(outcomes, &mut self.outcomes_lost, outcome);
                continue;
            }
            self.apply(request, bus.wkc_ok, now, outcomes);
        }
        self.backend.read_inputs(&mut self.image);
        self.receive_ports(now, bus.wkc_ok);

        // Every device takes its inputs before anything is decided, so no
        // decision depends on its place in the file (D231, D235). Not while
        // process data is briefly missing or the bus is still starting up;
        // their outputs then stay as they were. A lost bus faults them.
        if bus.wkc_ok || self.bus_lost {
            let (signals, image) = (&self.signals, &self.image);
            let input_ok = |slot: usize| input_valid(signals, image, slot, bus.wkc_ok);
            for device in self.devices.iter_mut() {
                device.observe(now, image, input_ok, !bus.wkc_ok);
            }
        }

        // The tool, then the systems: each ticks its running behavior. The
        // tool's reads system states and starts system behaviors, which
        // have their first tick below. A system's reads the devices and the
        // inputs as they are in this cycle, and hands its commands to the
        // devices for the loop below (D79).
        if bus.wkc_ok {
            let mut devices = TaskDevices {
                devices: &mut self.devices,
                signals: &self.signals,
                image: &self.image,
                now,
            };
            // A state that a new fault or trip ends is gone before the tool
            // reads it (D238).
            for system in self.systems.iter_mut() {
                system.withdraw(&devices);
            }
            if let Some(tool) = self.tool.as_mut() {
                tool.tick(now, &mut self.systems);
            }
            for system in self.systems.iter_mut() {
                system.tick(now, &mut devices);
            }
        }

        // Then each device in turn: its trips, its interlocks, its command.
        // All off has been taken above, and without process data there is
        // neither a trip nor a command.
        if bus.wkc_ok || self.bus_lost {
            let (signals, image) = (&self.signals, &self.image);
            let input_ok = |slot: usize| input_valid(signals, image, slot, bus.wkc_ok);
            for n in 0..self.devices.len() {
                // An interlock whose conditions are lost sends its
                // `on_lost` command first, in place of whatever was
                // pending (Goal 8). Not without process data: nothing is
                // known to be lost then.
                if bus.wkc_ok {
                    let cycle = self.cycle;
                    let owner = self.devices[n]
                        .system
                        .and_then(|slot| self.system_numbers.get(slot))
                        .map_or(Owner::Tool, |number| Owner::System(*number));
                    let (events, events_lost) = (&mut self.events, &mut self.events_lost);
                    let mut event = |kind| {
                        if let Some(ring) = events.as_mut()
                            && !ring.push(BehaviorEvent { cycle, owner, kind })
                        {
                            *events_lost += 1;
                        }
                    };
                    let displaced = trip(&mut self.devices, n, now, &input_ok, image, &mut event);
                    if let Some(seq) = displaced {
                        self.rejected += 1;
                        if let Some(seq) = seq {
                            let result = CommandResult::Rejected(RejectReason::Interlocked);
                            let outcome = Outcome { seq, cycle, result };
                            report(outcomes, &mut self.outcomes_lost, outcome);
                        }
                    }
                }
                // Interlocks are checked just before the device takes its
                // command, against the others as they are now: those
                // earlier in the loop have already taken theirs, so two
                // commands in one cycle cannot both pass (D65).
                if let Pending::Command(command) = self.devices[n].pending
                    && let Some(interlock) =
                        blocked(&self.devices, n, command, now, &input_ok, image)
                {
                    let device = &mut self.devices[n];
                    device.pending = Pending::Nothing;
                    self.rejected += 1;
                    if std::mem::take(&mut device.from_tree) {
                        device.taken = Some(Taken::Rejected {
                            reason: RejectReason::Interlocked,
                            interlock: u8::try_from(interlock).ok(),
                        });
                    }
                    if let Some(seq) = device.pending_seq.take() {
                        let result = CommandResult::Rejected(RejectReason::Interlocked);
                        let outcome = Outcome {
                            seq,
                            cycle: self.cycle,
                            result,
                        };
                        report(outcomes, &mut self.outcomes_lost, outcome);
                    }
                }
                let device = &mut self.devices[n];
                let from_tree = std::mem::take(&mut device.from_tree);
                let rejected = device.take_command(now, image, input_ok);
                if rejected {
                    self.rejected += 1;
                }
                // A command from a person or a tree that the device took
                // ends what a trip left showing.
                if (from_tree || device.pending_seq.is_some()) && !rejected {
                    device.tripped = 0;
                }
                if from_tree {
                    device.taken = Some(if rejected {
                        Taken::Rejected {
                            reason: RejectReason::RefusedByDevice,
                            interlock: None,
                        }
                    } else {
                        Taken::Applied
                    });
                }
                if let Some(seq) = device.pending_seq.take() {
                    let result = if rejected {
                        CommandResult::Rejected(RejectReason::RefusedByDevice)
                    } else {
                        CommandResult::Applied
                    };
                    let outcome = Outcome {
                        seq,
                        cycle: self.cycle,
                        result,
                    };
                    report(outcomes, &mut self.outcomes_lost, outcome);
                }
            }
        }
        for device in &self.devices {
            for (output, raw) in device.outputs.iter().zip(device.raw) {
                if let Some(slot) = output.and_then(|o| self.image.get_mut(o)) {
                    *slot = raw;
                }
            }
        }
        for (slot, signal) in self.image.iter_mut().zip(&self.signals) {
            if signal.owned || signal.port {
                continue;
            }
            if let Some(raw) = signal.output(self.cycle) {
                *slot = raw;
            }
        }
        self.ports.send(now, bus.wkc_ok, &mut self.image);
        self.backend.write_outputs(&self.image);
        self.backend.send();

        // Process data (Goal 12): after the devices have stepped, so each
        // row holds this cycle's values. A row that does not fit is
        // counted and never waited for (D135).
        let devices = &self.devices;
        let status = |d: DeviceId| devices.get(usize::from(d.0)).map(|x| x.status(now));
        let (ring, rows_lost) = (&mut self.rows, &mut self.rows_lost);
        for (system, n) in self.systems.iter_mut().zip(self.system_numbers.iter()) {
            system.rows(now, *n, status, |row| {
                if let Some(ring) = ring.as_mut()
                    && !ring.push(row)
                {
                    *rows_lost += 1;
                }
            });
        }

        snapshot.cycle = self.cycle;
        snapshot.now = now;
        snapshot.rejected_commands = self.rejected;
        snapshot.outcomes_lost = self.outcomes_lost;
        for (status, device) in snapshot.devices.iter_mut().zip(&self.devices) {
            *status = device.status(now);
        }
        let input_ok = |slot: usize| input_valid(&self.signals, &self.image, slot, bus.wkc_ok);
        for (n, status) in snapshot.interlocks.iter_mut().enumerate() {
            let mut unmet = 0u16;
            if let Some(device) = self.devices.get(n) {
                for (k, interlock) in device.interlocks.iter().enumerate() {
                    // Without process data nothing is known to hold, even
                    // a state inferred from travel time. Commands are
                    // refused then anyway (`NotExchanging`).
                    if !bus.wkc_ok || !holds(&self.devices, interlock, now, &input_ok, &self.image)
                    {
                        unmet |= 1 << k;
                    }
                }
            }
            let device = self.devices.get(n);
            *status = InterlockStatus {
                unmet,
                overridden: device.is_some_and(|d| d.overridden),
                tripped: device.map_or(0, |d| d.tripped),
                held: device.map_or(0, |d| d.held),
            };
        }
        self.report_events();
        snapshot.events_lost = self.events_lost;
        snapshot.rows_lost = self.rows_lost;
        // Owner 0 is the tool; then the systems.
        if let (Some(status), Some(tool)) = (snapshot.owners.first_mut(), self.tool.as_ref()) {
            tool.fill(status);
        }
        for (status, system) in snapshot.owners.iter_mut().skip(1).zip(&self.systems) {
            system.fill(status);
        }
        snapshot.bus_losses = self.bus_losses;
        snapshot.bus = bus;
        self.backend.slave_states(&mut snapshot.slaves);
        self.ports
            .fill(&mut snapshot.ports, &mut snapshot.instruments);
        snapshot.timing = timing;
        snapshot
            .raw
            .iter_mut()
            .zip(&self.image)
            .for_each(|(s, raw)| *s = *raw);
        let signals = self.signals.iter().zip(&self.image);
        for (eng, (signal, raw)) in snapshot.eng.iter_mut().zip(signals.clone()) {
            *eng = match &signal.scale {
                Some(scale) => scale.to_eng(*raw),
                None => *raw as f32,
            };
        }
        for (valid, (signal, _)) in snapshot.valid.iter_mut().zip(signals) {
            *valid = match signal.role {
                Role::Input => {
                    // A fault slot that does not exist counts as set.
                    let fault = |slot: &usize| self.image.get(*slot) != Some(&0);
                    bus.wkc_ok && !signal.fault.iter().any(fault)
                }
                _ => true,
            };
        }
        for (mode, signal) in snapshot.modes.iter_mut().zip(&self.signals) {
            *mode = match signal.role {
                Role::DigitalOutput { mode, .. } => mode,
                _ => OutputMode::default(),
            };
        }
        self.cycle += 1;
    }

    /// A cycle that ignores requests and forces every output to its safe
    /// value. Used on the way out so the final frames carry it. Its All off
    /// is the task's own and has no outcome. An instrument whose outputs
    /// were adopted is not told of it (D178).
    pub fn shutdown_step(&mut self, timing: CycleStats, snapshot: &mut Snapshot) {
        self.ports.let_go();
        self.step([Command::AllOff.into()], timing, snapshot, &mut Discard);
    }

    /// `exchanging`: process data came back complete this cycle.
    fn apply(
        &mut self,
        request: Request,
        exchanging: bool,
        now: BusTime,
        outcomes: &mut impl OutcomeSink,
    ) {
        // Nothing is logged in the cycle; rejected commands are counted and
        // reported as outcomes. A device command accepted here gets its
        // outcome when the device steps, later in the cycle.
        let cycle = self.cycle;
        let result = match request.command {
            Command::AllOff => {
                for device in self.devices.iter_mut() {
                    if let Some(seq) = device.pending_seq.take() {
                        self.rejected += 1;
                        let result = CommandResult::Rejected(RejectReason::OverriddenByAllOff);
                        let outcome = Outcome { seq, cycle, result };
                        report(outcomes, &mut self.outcomes_lost, outcome);
                    }
                }
                self.signals.iter_mut().for_each(Signal::all_off);
                self.devices.iter_mut().for_each(Device::all_off);
                self.ports.commanded(None);
                // Every behavior stops and every system goes to Manual
                // (D75).
                self.release(HaltCause::AllOff);
                Some(Ok(()))
            }
            // To Manual and Halt are never refused for want of a bus.
            Command::System {
                system,
                mode: Mode::Manual,
            } => Some(self.set_mode(system, Mode::Manual)),
            // An Abort, a Retry, or a Halt acts on the behavior running,
            // and only when the command names it (Goal 11 step 11.13).
            Command::Behavior {
                owner,
                behavior,
                action: BehaviorAction::Halt | BehaviorAction::Abort | BehaviorAction::Retry,
                ..
            } if !self.is_running_behavior(owner, behavior) => Some(Err(RejectReason::NotRunning)),
            Command::Behavior {
                owner,
                action: BehaviorAction::Halt,
                ..
            } => Some(self.halt_behavior(owner)),
            _ if !exchanging => Some(Err(RejectReason::NotExchanging)),
            Command::System { system, mode } => Some(self.set_mode(system, mode)),
            Command::Behavior {
                owner,
                action: BehaviorAction::Abort,
                ..
            } => Some(self.abort_behavior(owner)),
            Command::Behavior {
                owner,
                action: BehaviorAction::Retry,
                ..
            } => Some(self.retry_behavior(owner, now)),
            Command::Behavior {
                owner,
                behavior,
                recipe,
                action: BehaviorAction::Start,
            } => Some(self.start_behavior(owner, behavior, recipe, request.behavior_version, now)),
            Command::SetDigital { signal, mode } => Some(self.set_digital(signal, mode)),
            Command::SetAnalog { signal, value } => Some(self.set_analog(signal, value)),
            Command::Device { device, command } => self
                .device_command(device, command, request.seq)
                .err()
                .map(Err),
            Command::Interlock { device, action } => Some(self.interlock(device, action)),
        };
        let Some(result) = result else { return };
        let result = match result {
            Ok(()) => CommandResult::Applied,
            Err(reason) => {
                self.rejected += 1;
                CommandResult::Rejected(reason)
            }
        };
        let outcome = Outcome {
            seq: request.seq,
            cycle,
            result,
        };
        report(outcomes, &mut self.outcomes_lost, outcome);
    }

    fn device_command(
        &mut self,
        device: DeviceId,
        command: DeviceCommand,
        seq: u32,
    ) -> Result<(), RejectReason> {
        let d = self
            .devices
            .get_mut(device.index())
            .ok_or(RejectReason::UnknownTarget)?;
        if !d.kind.accepts(command) {
            return Err(RejectReason::WrongKind);
        }
        // In Behavior mode the system's trees command its devices, and
        // people do not (D75).
        if in_behavior(&self.systems, d) {
            return Err(RejectReason::SystemInBehavior);
        }
        if d.pending != Pending::Nothing {
            return Err(RejectReason::AlreadyPending);
        }
        d.pending = Pending::Command(command);
        d.pending_seq = Some(seq);
        Ok(())
    }

    /// Apply `load` whole, or not at all, and say which in its `result`
    /// (D79). It is refused if it would change a behavior that is
    /// running, or the states of an owner that is running one, or the
    /// recipe slot of a system running a behavior that needs a recipe
    /// (Goal 9), or the settings of a system running one (Goal 13). What each slot held is left in the load, for its sender
    /// to free. Call it between two cycles. Never blocks, allocates, or
    /// frees.
    pub fn load(&mut self, load: &mut Load) {
        let states_of = |owner: Owner| load.states.iter().any(|(o, _)| *o == owner);
        let mut refused = None;
        let owners = load
            .entries
            .iter()
            .map(|e| (e.owner, Some(e.slot)))
            .chain(load.states.iter().map(|(o, _)| (*o, None)));
        for (owner, slot) in owners {
            // An owner's states alone are checked against slot 0, which
            // every owner has.
            let slot = slot.unwrap_or(BehaviorId(0));
            let states = states_of(owner);
            let ok = match owner {
                Owner::Tool => self.tool.as_ref().map(|t| t.can_load(slot, states)),
                Owner::System(n) => self
                    .system_slots
                    .get(usize::from(n))
                    .copied()
                    .flatten()
                    .and_then(|s| self.systems.get(s))
                    .map(|s| s.can_load(slot, states)),
            };
            match ok {
                Some(true) => {}
                Some(false) => refused = refused.or(Some(RejectReason::BehaviorRunning)),
                None => refused = Some(RejectReason::UnknownTarget),
            }
        }
        for entry in &load.recipes {
            match self
                .system_slots
                .get(usize::from(entry.system))
                .copied()
                .flatten()
                .and_then(|s| self.systems.get(s))
                .map(System::can_load_recipe)
                // Nor while the tool runs a behavior that passes its recipe
                // to this system (Goal 9).
                .map(|ok| {
                    ok && !self
                        .tool
                        .as_ref()
                        .is_some_and(|t| t.holds_recipe(entry.system))
                }) {
                Some(true) => {}
                Some(false) => refused = refused.or(Some(RejectReason::BehaviorRunning)),
                None => refused = Some(RejectReason::UnknownTarget),
            }
        }
        // Settings never change under a run (Goal 13, D142).
        for entry in &load.settings {
            match self
                .system_slots
                .get(usize::from(entry.system))
                .copied()
                .flatten()
                .and_then(|s| self.systems.get(s))
                .map(System::can_load_settings)
            {
                Some(true) => {}
                Some(false) => refused = refused.or(Some(RejectReason::BehaviorRunning)),
                None => refused = Some(RejectReason::UnknownTarget),
            }
        }
        if let Some(reason) = refused {
            load.result = Some(Err(reason));
            return;
        }
        for entry in &load.settings {
            if let Ok(system) = self.system_mut(entry.system) {
                system.load_settings(&entry.table);
            }
        }
        for entry in load.recipes.iter_mut() {
            if let Ok(system) = self.system_mut(entry.system) {
                system.load_recipe(&mut entry.table);
            }
        }
        let version = load.version;
        for entry in load.entries.iter_mut() {
            match entry.owner {
                Owner::Tool => {
                    if let Some(tool) = self.tool.as_mut() {
                        tool.load(entry.slot, &mut entry.behavior, version);
                    }
                }
                Owner::System(n) => {
                    if let Ok(system) = self.system_mut(n) {
                        system.load(entry.slot, &mut entry.behavior, version);
                    }
                }
            }
        }
        for (owner, states) in load.states.iter() {
            match *owner {
                Owner::Tool => {
                    if let Some(tool) = self.tool.as_mut() {
                        tool.set_states(*states);
                    }
                }
                Owner::System(n) => {
                    if let Ok(system) = self.system_mut(n) {
                        system.set_states(*states);
                    }
                }
            }
        }
        load.result = Some(Ok(()));
    }

    /// Report behavior events on `events` from now on (Goal 7). Call it
    /// before the first cycle.
    pub fn set_events(&mut self, events: EventSender) {
        self.events = Some(events);
    }

    /// Send process data rows on `rows` from now on (Goal 12). Call it
    /// before the first cycle.
    pub fn set_rows(&mut self, rows: RowSender) {
        self.rows = Some(rows);
    }

    /// Step the serial ports with this cycle's inputs, report each
    /// instrument lost or back, and take over what each output that is
    /// adopted was left at.
    fn receive_ports(&mut self, now: BusTime, exchanging: bool) {
        let cycle = self.cycle;
        let (ring, lost) = (&mut self.events, &mut self.events_lost);
        let report = |change: InstrumentChange| {
            let instrument = u16::try_from(change.instrument).unwrap_or(u16::MAX);
            let status = change.status;
            let kind = if change.lost {
                EventKind::InstrumentLost { instrument, status }
            } else {
                EventKind::InstrumentBack { instrument, status }
            };
            let owner = Owner::Tool;
            if let Some(ring) = ring.as_mut()
                && !ring.push(BehaviorEvent { cycle, owner, kind })
            {
                *lost += 1;
            }
        };
        let signals = &mut self.signals;
        let adopt = |signal: usize, raw| {
            if let Some(signal) = signals.get_mut(signal) {
                signal.adopt(raw);
            }
        };
        self.ports
            .receive(now, exchanging, &mut self.image, report, adopt);
    }

    /// Hand what the owners did this cycle to the event ring: the tool's,
    /// then each system's. Never waits: what does not fit is counted.
    fn report_events(&mut self) {
        let cycle = self.cycle;
        let mut ring = self.events.as_mut();
        let mut lost = 0u64;
        let mut send = |owner: Owner, kind| {
            // With nobody listening the owners' lists are emptied all
            // the same, and nothing is counted.
            if let Some(ring) = ring.as_mut()
                && !ring.push(BehaviorEvent { cycle, owner, kind })
            {
                lost += 1;
            }
        };
        let mut unsent = 0u64;
        if let Some(tool) = self.tool.as_mut() {
            unsent += u64::from(tool.drain_events(|kind| send(Owner::Tool, kind)));
        }
        for (system, n) in self.systems.iter_mut().zip(self.system_numbers.iter()) {
            unsent += u64::from(system.drain_events(|kind| send(Owner::System(*n), kind)));
        }
        self.events_lost += lost + unsent;
    }

    /// All off, or a lost bus: every behavior stops, every system goes to
    /// Manual, and every state becomes `unknown` (D75). The systems
    /// first, so each records `cause` and not the tool's stopping.
    fn release(&mut self, cause: HaltCause) {
        self.systems.iter_mut().for_each(|s| s.release(cause));
        if let Some(tool) = self.tool.as_mut() {
            tool.release(cause, &mut self.systems);
        }
    }

    /// The system at `system` of the device file, if it can run behaviors.
    fn system_mut(&mut self, system: u16) -> Result<&mut System, RejectReason> {
        self.system_slots
            .get(usize::from(system))
            .copied()
            .flatten()
            .and_then(|slot| self.systems.get_mut(slot))
            .ok_or(RejectReason::UnknownTarget)
    }

    fn set_mode(&mut self, system: u16, mode: Mode) -> Result<(), RejectReason> {
        let slot = self
            .system_slots
            .get(usize::from(system))
            .copied()
            .flatten()
            .ok_or(RejectReason::UnknownTarget)?;
        let devices = &self.devices;
        let overridden = |d: DeviceId| devices.get(d.index()).is_some_and(|d| d.overridden);
        self.systems
            .get_mut(slot)
            .ok_or(RejectReason::UnknownTarget)?
            .set_mode(mode, overridden)
    }

    /// `version`: what the gateway checked. A start names a slot, and a load
    /// that came first may have put another behavior there (Goal 25).
    fn start_behavior(
        &mut self,
        owner: Owner,
        behavior: BehaviorId,
        recipe: Option<RecipeKey>,
        version: Option<u32>,
        now: BusTime,
    ) -> Result<(), RejectReason> {
        let there = match owner {
            Owner::Tool => self.tool.as_ref().map(|t| t.version(behavior)),
            Owner::System(system) => Some(self.system_mut(system)?.version(behavior)),
        };
        if version.is_some() && there.is_some() && version != there {
            return Err(RejectReason::BehaviorChanged);
        }
        match owner {
            Owner::Tool => self
                .tool
                .as_mut()
                .ok_or(RejectReason::UnknownTarget)?
                .start(behavior, recipe, now, &self.systems),
            Owner::System(system) => self.system_mut(system)?.start_with(behavior, recipe, now),
        }
    }

    fn is_running_behavior(&self, owner: Owner, behavior: BehaviorId) -> bool {
        match owner {
            Owner::Tool => self
                .tool
                .as_ref()
                .is_some_and(|t| t.is_running_behavior(behavior)),
            Owner::System(system) => self
                .system_slots
                .get(usize::from(system))
                .copied()
                .flatten()
                .and_then(|slot| self.systems.get(slot))
                .is_some_and(|s| s.is_running_behavior(behavior)),
        }
    }

    fn halt_behavior(&mut self, owner: Owner) -> Result<(), RejectReason> {
        match owner {
            // The system behaviors its `run` nodes started halt with it.
            Owner::Tool => self
                .tool
                .as_mut()
                .ok_or(RejectReason::UnknownTarget)?
                .halt(HaltCause::Person, &mut self.systems),
            Owner::System(system) => self.system_mut(system)?.halt(HaltCause::Person),
        }
    }

    /// Run the behavior's `on_abort` from this cycle's tick (D116). The
    /// tool's aborts the system behaviors it started first (D121).
    fn abort_behavior(&mut self, owner: Owner) -> Result<(), RejectReason> {
        match owner {
            Owner::Tool => self
                .tool
                .as_mut()
                .ok_or(RejectReason::UnknownTarget)?
                .abort(AbortCause::Person, &mut self.systems),
            Owner::System(system) => self.system_mut(system)?.abort(AbortCause::Person),
        }
    }

    /// Answer a system's hold with Retry (D118): its faulted devices take
    /// a Reset in this cycle.
    fn retry_behavior(&mut self, owner: Owner, now: BusTime) -> Result<(), RejectReason> {
        let Owner::System(system) = owner else {
            return self
                .tool
                .as_mut()
                .ok_or(RejectReason::UnknownTarget)?
                .retry();
        };
        let slot = self
            .system_slots
            .get(usize::from(system))
            .copied()
            .flatten()
            .ok_or(RejectReason::UnknownTarget)?;
        let mut devices = TaskDevices {
            devices: &mut self.devices,
            signals: &self.signals,
            image: &self.image,
            now,
        };
        self.systems
            .get_mut(slot)
            .ok_or(RejectReason::UnknownTarget)?
            .retry(&mut devices)
    }

    /// Set or clear device `device`'s override latch.
    fn interlock(&mut self, device: DeviceId, action: InterlockAction) -> Result<(), RejectReason> {
        let d = self
            .devices
            .get_mut(device.index())
            .ok_or(RejectReason::UnknownTarget)?;
        if !d.interlocks.iter().any(|i| i.overridable) {
            return Err(RejectReason::NothingToOverride);
        }
        // An override stays a person's decision made in Manual (D75).
        if in_behavior(&self.systems, d) {
            return Err(RejectReason::SystemInBehavior);
        }
        d.overridden = action == InterlockAction::Override;
        Ok(())
    }

    fn set_digital(&mut self, signal: SignalId, requested: OutputMode) -> Result<(), RejectReason> {
        let cycle = self.cycle;
        let s = self
            .signals
            .get_mut(signal.index())
            .ok_or(RejectReason::UnknownTarget)?;
        let Signal {
            role:
                Role::DigitalOutput {
                    mode,
                    phase_origin,
                    min_half_period_cycles,
                },
            owned,
            port,
            ..
        } = s
        else {
            return Err(RejectReason::WrongKind);
        };
        if *port {
            return Err(RejectReason::OwnedByPort);
        }
        if *owned {
            return Err(RejectReason::OwnedByDevice);
        }
        *mode = match requested {
            OutputMode::Manual { on } => OutputMode::Manual { on },
            OutputMode::Toggle { half_period_cycles } => OutputMode::Toggle {
                half_period_cycles: half_period_cycles.max(*min_half_period_cycles).max(1),
            },
        };
        *phase_origin = cycle;
        self.ports.commanded(Some(signal.index()));
        Ok(())
    }

    fn set_analog(&mut self, signal: SignalId, value: f32) -> Result<(), RejectReason> {
        let s = self
            .signals
            .get_mut(signal.index())
            .ok_or(RejectReason::UnknownTarget)?;
        let Signal {
            role: Role::AnalogOutput { raw },
            scale,
            range: (lo, hi),
            owned,
            port,
            ..
        } = s
        else {
            return Err(RejectReason::WrongKind);
        };
        if *port {
            return Err(RejectReason::OwnedByPort);
        }
        if *owned {
            return Err(RejectReason::OwnedByDevice);
        }
        if value.is_nan() {
            return Err(RejectReason::NotANumber);
        }
        *raw = match scale {
            Some(scale) => scale.to_raw(value),
            // `as` saturates.
            None => value.round() as i32,
        }
        .clamp(*lo, *hi);
        self.ports.commanded(Some(signal.index()));
        Ok(())
    }
}

/// Push `outcome`, or count it as lost if there is no room. Never waits.
/// A digital or analog input can be trusted: process data came back and
/// none of its fault bits is set. A fault slot that does not exist counts
/// as set.
fn input_valid(signals: &[Signal], image: &[i32], slot: usize, wkc_ok: bool) -> bool {
    let fault = |f: &usize| image.get(*f) != Some(&0);
    signals
        .get(slot)
        .is_some_and(|s| wkc_ok && !s.fault.iter().any(fault))
}

/// Every condition of `interlock` holds, with the devices as they are now.
fn holds(
    devices: &[Device],
    interlock: &ResolvedInterlock,
    now: BusTime,
    input_ok: &impl Fn(usize) -> bool,
    image: &[i32],
) -> bool {
    interlock.require.iter().all(|c| match *c {
        Condition::State { device, state } => devices
            .get(device)
            .is_some_and(|d| state.holds(&d.status(now))),
        Condition::Threshold {
            device,
            above,
            below,
        } => devices
            .get(device)
            .is_some_and(|d| d.status(now).within(above, below)),
        Condition::Position { device, position } => devices
            .get(device)
            .is_some_and(|d| d.status(now).at_pocket(position)),
        Condition::Signal { signal, on } => {
            input_ok(signal) && image.get(signal).is_some_and(|raw| (*raw != 0) == on)
        }
    })
}

/// The device's system is in Behavior mode.
fn in_behavior(systems: &[System], device: &Device) -> bool {
    device
        .system
        .and_then(|slot| systems.get(slot))
        .is_some_and(|s| s.mode() == Mode::Behavior)
}

/// The devices and inputs as a system's trees see them (Goal 7).
struct TaskDevices<'a> {
    devices: &'a mut [Device],
    signals: &'a [Signal],
    image: &'a [i32],
    now: BusTime,
}

impl Devices for TaskDevices<'_> {
    fn status(&self, device: DeviceId) -> Option<DeviceStatus> {
        self.devices.get(device.index()).map(|d| d.status(self.now))
    }

    fn input(&self, signal: SignalId) -> Option<bool> {
        let slot = signal.index();
        // Trees are ticked only while process data is exchanged.
        input_valid(self.signals, self.image, slot, true)
            .then(|| self.image.get(slot).is_some_and(|raw| *raw != 0))
    }

    fn command(&mut self, device: DeviceId, command: DeviceCommand) -> Result<(), RejectReason> {
        let d = self
            .devices
            .get_mut(device.index())
            .ok_or(RejectReason::UnknownTarget)?;
        if !d.kind.accepts(command) {
            return Err(RejectReason::WrongKind);
        }
        if d.pending != Pending::Nothing {
            return Err(RejectReason::AlreadyPending);
        }
        d.pending = Pending::Command(command);
        d.pending_seq = None;
        d.from_tree = true;
        d.taken = None;
        Ok(())
    }

    fn taken(&self, device: DeviceId) -> Option<Taken> {
        self.devices.get(device.index()).and_then(|d| d.taken)
    }

    fn tripped(&self, device: DeviceId) -> u16 {
        self.devices.get(device.index()).map_or(0, |d| d.tripped)
    }

    fn trip_lost(&self, device: DeviceId) -> u16 {
        self.devices.get(device.index()).map_or(0, |d| {
            d.lost_since
                .iter()
                .enumerate()
                .filter(|(_, since)| since.is_some())
                .fold(0u16, |bits, (k, _)| bits | (1 << k))
        })
    }
}

/// The interlock of device `n` that blocks `command`, by its place among
/// the device's: it names the command, one of its conditions does not
/// hold, and the device's override does not bypass it. `SetFlow` is
/// blocked only above zero, since zero is off.
fn blocked(
    devices: &[Device],
    n: usize,
    command: DeviceCommand,
    now: BusTime,
    input_ok: &impl Fn(usize) -> bool,
    image: &[i32],
) -> Option<usize> {
    // Zero, below zero (clamped to zero), and not a number (refused by
    // the device) are never blocked.
    let above_zero = |v: f32| v.partial_cmp(&0.0) == Some(std::cmp::Ordering::Greater);
    if let DeviceCommand::SetFlow(v) = command
        && !above_zero(v)
    {
        return None;
    }
    let d = devices.get(n)?;
    d.interlocks.iter().position(|i| {
        let bypassed = d.overridden && i.overridable;
        !bypassed && i.blocks(command) && !holds(devices, i, now, input_ok, image)
    })
}

/// Send the `on_lost` command of each interlock of device `n` whose
/// conditions have been lost for its delay (Goal 8, D92 and D93). The
/// command becomes the device's pending one, for the Goal 6 check and the
/// device's step that follow in the same cycle. `event` is called once
/// when a trip sends its command and once when it is first held.
///
/// A device in fault takes no command. If its fault left an output on
/// (`on_fault = "hold"`), the trip switches the output off instead (D173).
///
/// Returns `Some` when a pending command was displaced: its request's
/// number if a person sent it, `None` inside if a tree did (which then
/// finds `Interlocked` in `taken`).
fn trip(
    devices: &mut [Device],
    n: usize,
    now: BusTime,
    input_ok: &impl Fn(usize) -> bool,
    image: &[i32],
    event: &mut impl FnMut(EventKind),
) -> Option<Option<u32>> {
    let count = devices.get(n)?.interlocks.len().min(MAX_INTERLOCKS);
    for k in 0..count {
        let interlock = &devices[n].interlocks[k];
        let Some(command) = interlock.on_lost else {
            continue;
        };
        let delay = BusDuration::from_millis(u64::from(interlock.on_lost_delay_ms));
        let overridable = interlock.overridable;
        let lost = !holds(devices, interlock, now, input_ok, image);
        let bit = 1u16 << k;
        let device = &mut devices[n];
        // While it holds, and while the override suspends it, there is
        // nothing to send and no delay running (D93).
        if !lost || (device.overridden && overridable) {
            device.lost_since[k] = None;
            device.held &= !bit;
            continue;
        }
        let since = *device.lost_since[k].get_or_insert(now);
        if now.since(since) < delay {
            continue;
        }
        // A device in fault takes no commands: there is only an output to
        // switch off, if the fault held it on. One already where the
        // command leads, or on its way, needs none.
        let status = device.status(now);
        let fault = status.is_fault();
        let nothing_to_do = if fault {
            !status.is_driving()
        } else {
            device.kind.trip(command).is_none_or(|t| t.done(&status))
                || device.pending == Pending::Command(command)
        };
        if nothing_to_do {
            device.held &= !bit;
            continue;
        }
        // All off wins.
        if device.pending == Pending::AllOff {
            continue;
        }
        // A trip is a command, not a fault reaction: another interlock of
        // the device can block it. It is tried again every cycle.
        if let Some(by) = blocked(devices, n, command, now, input_ok, image) {
            let device = &mut devices[n];
            if device.held & bit == 0 {
                device.held |= bit;
                event(EventKind::Trip {
                    device: DeviceId(n as u16),
                    interlock: k as u8,
                    command,
                    held_by: u8::try_from(by).ok(),
                });
            }
            continue;
        }
        let device = &mut devices[n];
        let displaced = match device.pending {
            // What is pending goes on to the device, which refuses all but
            // Reset, and Reset finds the output off.
            _ if fault => None,
            Pending::Command(_) => {
                if std::mem::take(&mut device.from_tree) {
                    device.taken = Some(Taken::Rejected {
                        reason: RejectReason::Interlocked,
                        interlock: Some(k as u8),
                    });
                }
                Some(device.pending_seq.take())
            }
            _ => None,
        };
        if fault {
            // A trip's command never drives an output on (D95), so off is
            // where it leads. One more step at this time writes it.
            device.clear_output();
            device.step(now, image, input_ok, false, Pending::Nothing);
        } else {
            device.pending = Pending::Command(command);
            device.pending_seq = None;
            device.from_tree = false;
        }
        device.tripped |= bit;
        device.held &= !bit;
        event(EventKind::Trip {
            device: DeviceId(n as u16),
            interlock: k as u8,
            command,
            held_by: None,
        });
        // Every trip of a device sends the same command (D92).
        return displaced;
    }
    None
}

fn report(outcomes: &mut impl OutcomeSink, lost: &mut u64, outcome: Outcome) {
    if !outcomes.push(outcome) {
        *lost += 1;
    }
}

impl<B: IoBackend> Drop for CyclicTask<B> {
    fn drop(&mut self) {
        // Backstop for every exit path, panics included. The clean path has
        // already run shutdown cycles; this is then a no-op on the bus.
        for (slot, signal) in self.image.iter_mut().zip(&self.signals) {
            if !matches!(signal.role, Role::Input) {
                *slot = signal.safe;
            }
        }
        self.backend.write_outputs(&self.image);
        self.backend.send();
    }
}

#[cfg(test)]
mod tests {
    use vc_api::{BusState, toggle};
    use vc_config::{Catalogue, resolve};
    use vc_sim::SimBackend;

    use super::*;

    fn reqs(commands: impl IntoIterator<Item = Command>) -> impl Iterator<Item = Request> {
        commands.into_iter().map(Request::from)
    }

    const RATE_HZ: f64 = 100.0;

    /// The bench terminals, with every digital output looped to an input.
    fn bus_text() -> String {
        let mut text = String::new();
        for (position, (ty, name)) in [
            ("EK1100", "coupler"),
            ("EL2008", "do"),
            ("EL1008", "di"),
            ("EL4002", "ao"),
            ("EL3062", "ai"),
            ("EL2624", "relay"),
            ("EL3314", "tc"),
        ]
        .iter()
        .enumerate()
        {
            text +=
                &format!("[[slave]]\nposition = {position}\ntype = \"{ty}\"\nname = \"{name}\"\n");
        }
        for n in 1..=8 {
            text += &format!("[[sim.link]]\nfrom = \"do.ch{n}\"\nto = \"di.ch{n}\"\n");
        }
        for n in 1..=2 {
            text += &format!("[[sim.link]]\nfrom = \"ao.ch{n}.value\"\nto = \"ai.ch{n}.value\"\n");
        }
        text
    }

    struct Rig {
        bus: ResolvedBus,
        task: CyclicTask<SimBackend>,
        snap: Snapshot,
    }

    fn rig_from(text: &str, loopback: bool) -> Rig {
        let bus = resolve("test.toml", text, &Catalogue::builtin().unwrap()).unwrap();
        Rig {
            task: CyclicTask::new(SimBackend::new(&bus, loopback), &bus, RATE_HZ),
            snap: Snapshot::new(bus.signals.len(), bus.slaves.len()),
            bus,
        }
    }

    fn rig(loopback: bool) -> Rig {
        rig_from(&bus_text(), loopback)
    }

    impl Rig {
        fn id(&self, name: &str) -> SignalId {
            SignalId(u16::try_from(self.bus.signal(name).unwrap()).unwrap())
        }

        fn step(&mut self, commands: &[Command]) -> &Snapshot {
            self.task.step(
                reqs(commands.iter().copied()),
                CycleStats::default(),
                &mut self.snap,
                &mut Discard,
            );
            &self.snap
        }

        fn digital(&self, name: &str, mode: OutputMode) -> Command {
            Command::SetDigital {
                signal: self.id(name),
                mode,
            }
        }

        fn analog(&self, name: &str, value: f32) -> Command {
            Command::SetAnalog {
                signal: self.id(name),
                value,
            }
        }

        fn on(&self, name: &str) -> bool {
            self.snap.is_on(self.id(name))
        }

        fn raw(&self, name: &str) -> i32 {
            self.snap.raw[self.id(name).index()]
        }

        fn eng(&self, name: &str) -> f32 {
            self.snap.eng[self.id(name).index()]
        }

        fn valid(&self, name: &str) -> bool {
            self.snap.valid[self.id(name).index()]
        }

        fn mode(&self, name: &str) -> OutputMode {
            self.snap.modes[self.id(name).index()]
        }

        /// Names of the digital outputs that are on.
        fn outputs_on(&self) -> Vec<&str> {
            let on = |(n, s): &(usize, &vc_config::ResolvedSignal)| {
                s.direction == Direction::Output
                    && s.kind() == SignalKind::Digital
                    && self.snap.raw[*n] != 0
            };
            let signals = self.bus.signals.iter().enumerate();
            signals.filter(on).map(|(_, s)| s.name.as_str()).collect()
        }

        /// The level of output `name` over `n` cycles, starting with the
        /// cycle that applies `command`.
        fn trace(&mut self, command: Command, name: &str, n: usize) -> Vec<bool> {
            self.step(&[command]);
            let mut levels = vec![self.on(name)];
            for _ in 1..n {
                self.step(&[]);
                levels.push(self.on(name));
            }
            levels
        }
    }

    fn manual(on: bool) -> OutputMode {
        OutputMode::Manual { on }
    }

    fn toggle_at(hz: f64) -> OutputMode {
        toggle::setting(hz, RATE_HZ).mode()
    }

    /// Cycle indices where the level changes.
    fn edges(levels: &[bool]) -> Vec<usize> {
        (1..levels.len())
            .filter(|&i| levels[i] != levels[i - 1])
            .collect()
    }

    #[test]
    fn starts_with_every_output_off() {
        let mut r = rig(false);
        let s = r.step(&[]);
        assert_eq!(s.cycle, 0);
        assert!(s.raw.iter().all(|raw| *raw == 0));
        assert!(s.modes.iter().all(|m| *m == manual(false)));
        assert!(s.bus.is_operational());
        assert_eq!(s.rejected_commands, 0);
    }

    #[test]
    fn manual_on_off_each_digital_output() {
        let mut r = rig(false);
        let names: Vec<String> = (1..=8)
            .map(|n| format!("do.ch{n}"))
            .chain((1..=4).map(|n| format!("relay.ch{n}")))
            .collect();
        for name in &names {
            let on = r.digital(name, manual(true));
            r.step(&[on]);
            assert_eq!(r.outputs_on(), [name.as_str()]);
            assert_eq!(r.task.backend().bus_output(r.id(name).index()), 1);
            let off = r.digital(name, manual(false));
            r.step(&[off]);
            assert!(r.outputs_on().is_empty());
        }
    }

    #[test]
    fn toggle_timing_exact_cycles() {
        // (requested Hz, expected half period in cycles)
        for (hz, half) in [
            (50.0, 1),
            (25.0, 2),
            (16.7, 3),
            (10.0, 5),
            (1.0, 50),
            (0.5, 100),
        ] {
            let setting = toggle::setting(hz, RATE_HZ);
            assert_eq!(setting.half_period_cycles, half, "{hz} Hz");

            let mut r = rig(false);
            let n = half as usize * 8;
            let command = r.digital("do.ch3", setting.mode());
            let levels = r.trace(command, "do.ch3", n);
            // High first, for exactly `half` cycles, then alternating.
            assert!(levels[0], "{hz} Hz starts high");
            let expected: Vec<usize> = (1..8).map(|k| k * half as usize).collect();
            assert_eq!(edges(&levels), expected, "{hz} Hz");
            // 50 % duty.
            assert_eq!(levels.iter().filter(|&&l| l).count(), n / 2, "{hz} Hz");
        }
    }

    #[test]
    fn several_outputs_toggle_independently() {
        let mut r = rig(false);
        let first = r.digital("do.ch1", toggle_at(50.0));
        r.step(&[first]);
        r.step(&[]);
        // Channel 8 enters toggle two cycles after channel 1: own phase.
        let second = r.digital("do.ch8", toggle_at(25.0));
        r.step(&[second]);
        let (mut ch1, mut ch8) = (vec![r.on("do.ch1")], vec![r.on("do.ch8")]);
        for _ in 0..7 {
            r.step(&[]);
            ch1.push(r.on("do.ch1"));
            ch8.push(r.on("do.ch8"));
        }
        assert_eq!(ch1, [true, false, true, false, true, false, true, false]);
        assert_eq!(ch8, [true, true, false, false, true, true, false, false]);
    }

    #[test]
    fn reentering_toggle_restarts_phase_high() {
        let mut r = rig(false);
        let command = r.digital("do.ch2", toggle_at(10.0));
        r.step(&[command]);
        for _ in 0..6 {
            r.step(&[]);
        }
        // Cycle 7 would be low; re-entering makes it high again.
        r.step(&[command]);
        assert_eq!(r.outputs_on(), ["do.ch2"]);
    }

    #[test]
    fn back_to_manual_off_stops_toggling() {
        let mut r = rig(false);
        let (start, stop) = (
            r.digital("do.ch5", toggle_at(50.0)),
            r.digital("do.ch5", manual(false)),
        );
        r.step(&[start]);
        r.step(&[stop]);
        assert_eq!(r.mode("do.ch5"), manual(false));
        for _ in 0..10 {
            assert!(r.outputs_on().is_empty());
            r.step(&[]);
        }
    }

    #[test]
    fn relay_toggle_is_slowed_to_its_limit() {
        // The EL2624 catalogue entry limits toggling to 1 Hz: 50 cycles
        // per half period at 100 Hz.
        let mut r = rig(false);
        let fast = r.digital("relay.ch1", toggle_at(50.0));
        let levels = r.trace(fast, "relay.ch1", 200);
        assert_eq!(edges(&levels), [50, 100, 150]);
        // The snapshot shows the mode in effect, not the one requested.
        assert_eq!(
            r.mode("relay.ch1"),
            OutputMode::Toggle {
                half_period_cycles: 50
            }
        );
        // A slower request is left alone, and manual switching is not
        // limited.
        let slow = r.digital("relay.ch1", toggle_at(0.25));
        r.step(&[slow]);
        assert_eq!(
            r.mode("relay.ch1"),
            OutputMode::Toggle {
                half_period_cycles: 200
            }
        );
        // An unlimited output keeps the fast request.
        let fast = r.digital("do.ch1", toggle_at(50.0));
        r.step(&[fast]);
        assert_eq!(
            r.mode("do.ch1"),
            OutputMode::Toggle {
                half_period_cycles: 1
            }
        );
    }

    #[test]
    fn analog_output_is_commanded_in_engineering_units() {
        let mut r = rig(true);
        let command = r.analog("ao.ch1.value", 5.0);
        r.step(&[command]);
        assert_eq!(r.raw("ao.ch1.value"), 16384);
        assert!((r.eng("ao.ch1.value") - 5.0).abs() < 0.001);
        assert_eq!(
            r.task.backend().bus_output(r.id("ao.ch1.value").index()),
            16384
        );
        // The value holds, and the looped-back input reads it a cycle
        // later, in volts.
        assert_eq!(r.raw("ai.ch1.value"), 0);
        r.step(&[]);
        assert_eq!(r.raw("ao.ch1.value"), 16384);
        assert!((r.eng("ai.ch1.value") - 5.0).abs() < 0.001);
        assert_eq!(r.raw("ao.ch2.value"), 0);
    }

    #[test]
    fn analog_output_is_clamped_to_its_range() {
        let mut r = rig(false);
        for (volts, raw) in [
            (12.0, 32767),
            (-3.0, 0),
            (f32::INFINITY, 32767),
            (10.0, 32767),
        ] {
            let command = r.analog("ao.ch2.value", volts);
            r.step(&[command]);
            assert_eq!(r.raw("ao.ch2.value"), raw, "{volts} V");
        }
        assert_eq!(r.snap.rejected_commands, 0);
    }

    #[test]
    fn rescaled_output_is_commanded_in_the_new_unit() {
        let text = bus_text().replace(
            "name = \"ao\"\n",
            "name = \"ao\"\n[slave.signal.\"ch1.value\"]\nname = \"flow\"\n\
             scale = { raw = [0, 32767], eng = [0.0, 500.0], unit = \"sccm\" }\n",
        );
        let text = text.replace("ao.ch1.value", "ao.flow");
        let mut r = rig_from(&text, true);
        let command = r.analog("ao.flow", 125.0);
        r.step(&[command]);
        // A quarter of full scale: 2.5 V on the wire.
        assert_eq!(r.raw("ao.flow"), 8192);
        r.step(&[]);
        assert!((r.eng("ao.flow") - 125.0).abs() < 0.01);
        assert!((r.eng("ai.ch1.value") - 2.5).abs() < 0.001);
    }

    #[test]
    fn inputs_are_scaled() {
        let mut r = rig(false);
        let tc = r.id("tc.ch1.value").index();
        r.task.backend_mut().force_input(tc, Some(281));
        r.step(&[]);
        assert_eq!(r.raw("tc.ch1.value"), 281);
        assert!((r.eng("tc.ch1.value") - 28.1).abs() < 1e-3);
        // Digital signals and status bits read the same raw and scaled.
        assert_eq!(r.eng("tc.ch1.error"), 0.0);
    }

    #[test]
    fn input_is_invalid_while_a_fault_bit_is_set() {
        let mut r = rig(false);
        r.step(&[]);
        assert!(r.valid("tc.ch3.value"));
        let error = r.id("tc.ch3.error").index();
        r.task.backend_mut().force_input(error, Some(1));
        r.step(&[]);
        assert!(!r.valid("tc.ch3.value"));
        // Only that channel, and the status bit itself stays valid.
        assert!(r.valid("tc.ch4.value"));
        assert!(r.valid("tc.ch3.error"));
        let state = r.id("tc.ch3.txpdo_state").index();
        r.task.backend_mut().force_input(error, None);
        r.task.backend_mut().force_input(state, Some(1));
        r.step(&[]);
        assert!(!r.valid("tc.ch3.value"));
        r.task.backend_mut().force_input(state, None);
        r.step(&[]);
        assert!(r.valid("tc.ch3.value"));
    }

    /// A backend whose working counter can be made incomplete.
    struct Flaky {
        sim: SimBackend,
        wkc_ok: bool,
    }

    impl IoBackend for Flaky {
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
            BusState {
                wkc_ok: self.wkc_ok,
                ..self.sim.bus_state()
            }
        }
        fn bus_time(&self) -> vc_io::BusTime {
            self.sim.bus_time()
        }
    }

    #[test]
    fn every_input_is_invalid_without_process_data() {
        let bus = resolve("test.toml", &bus_text(), &Catalogue::builtin().unwrap()).unwrap();
        let backend = Flaky {
            sim: SimBackend::new(&bus, true),
            wkc_ok: false,
        };
        let mut task = CyclicTask::new(backend, &bus, RATE_HZ);
        let mut snap = Snapshot::new(bus.signals.len(), bus.slaves.len());
        task.step(reqs([]), CycleStats::default(), &mut snap, &mut Discard);
        for (signal, valid) in bus.signals.iter().zip(&snap.valid) {
            let is_output = signal.direction == Direction::Output;
            assert_eq!(*valid, is_output, "{}", signal.name);
        }
        task.backend_mut().wkc_ok = true;
        task.step(reqs([]), CycleStats::default(), &mut snap, &mut Discard);
        assert!(snap.valid.iter().all(|v| *v));
    }

    fn flaky_rig() -> (ResolvedBus, CyclicTask<Flaky>, Snapshot) {
        let bus = resolve("test.toml", &bus_text(), &Catalogue::builtin().unwrap()).unwrap();
        let backend = Flaky {
            sim: SimBackend::new(&bus, false),
            wkc_ok: true,
        };
        let task = CyclicTask::new(backend, &bus, RATE_HZ);
        let snap = Snapshot::new(bus.signals.len(), bus.slaves.len());
        (bus, task, snap)
    }

    #[test]
    fn losing_the_bus_switches_outputs_off_until_commanded() {
        let (bus, mut task, mut snap) = flaky_rig();
        let id = |name: &str| SignalId(u16::try_from(bus.signal(name).unwrap()).unwrap());
        let (out, blink, ao) = (id("do.ch1"), id("do.ch2"), id("ao.ch1.value"));
        let commands = [
            Command::SetDigital {
                signal: out,
                mode: manual(true),
            },
            Command::SetDigital {
                signal: blink,
                mode: toggle_at(1.0),
            },
            Command::SetAnalog {
                signal: ao,
                value: 5.0,
            },
        ];
        let t = CycleStats::default();
        task.step(reqs(commands), t, &mut snap, &mut Discard);
        assert!(snap.is_on(out) && snap.is_on(blink));

        // Short of the limit, outputs hold.
        task.backend_mut().wkc_ok = false;
        for _ in 1..BUS_LOSS_CYCLES {
            task.step(reqs([]), t, &mut snap, &mut Discard);
            assert!(snap.is_on(out));
            assert_eq!(snap.bus_losses, 0);
        }
        task.backend_mut().wkc_ok = true;
        task.step(reqs([]), t, &mut snap, &mut Discard);

        // At the limit everything goes to its safe value, once.
        task.backend_mut().wkc_ok = false;
        for n in 1..=BUS_LOSS_CYCLES + 5 {
            task.step(reqs([]), t, &mut snap, &mut Discard);
            let lost = n >= BUS_LOSS_CYCLES;
            assert_eq!(snap.is_on(out), !lost, "cycle {n}");
            assert_eq!(snap.bus_losses, u64::from(lost));
        }
        assert!(snap.raw.iter().all(|raw| *raw == 0));
        assert!(snap.modes.iter().all(|m| *m == manual(false)));

        // While down, output commands are refused; all-off is not.
        let rejected = snap.rejected_commands;
        task.step(reqs(commands), t, &mut snap, &mut Discard);
        assert_eq!(snap.rejected_commands, rejected + 3);
        task.step(reqs([Command::AllOff]), t, &mut snap, &mut Discard);
        assert_eq!(snap.rejected_commands, rejected + 3);
        assert!(snap.raw.iter().all(|raw| *raw == 0));

        // Back up: outputs stay off until commanded.
        task.backend_mut().wkc_ok = true;
        for _ in 0..10 {
            task.step(reqs([]), t, &mut snap, &mut Discard);
            assert!(snap.raw.iter().all(|raw| *raw == 0));
        }
        task.step(reqs(commands), t, &mut snap, &mut Discard);
        assert!(snap.is_on(out));
        assert_eq!(snap.bus_losses, 1);

        // A second outage counts again.
        task.backend_mut().wkc_ok = false;
        for _ in 0..BUS_LOSS_CYCLES {
            task.step(reqs([]), t, &mut snap, &mut Discard);
        }
        assert_eq!(snap.bus_losses, 2);
        assert!(!snap.is_on(out));
    }

    #[test]
    fn a_bus_still_starting_up_is_not_lost() {
        let (bus, mut task, mut snap) = flaky_rig();
        let out = SignalId(u16::try_from(bus.signal("do.ch1").unwrap()).unwrap());
        let on = Command::SetDigital {
            signal: out,
            mode: manual(true),
        };
        task.backend_mut().wkc_ok = false;
        for _ in 0..BUS_LOSS_CYCLES * 4 {
            task.step(reqs([on]), CycleStats::default(), &mut snap, &mut Discard);
        }
        assert_eq!(snap.bus_losses, 0);
        assert!(snap.raw.iter().all(|raw| *raw == 0));
        assert_eq!(snap.rejected_commands, u64::from(BUS_LOSS_CYCLES * 4));
        task.backend_mut().wkc_ok = true;
        task.step(reqs([on]), CycleStats::default(), &mut snap, &mut Discard);
        assert!(snap.is_on(out));
    }

    #[test]
    fn all_off_returns_every_output_to_its_safe_value() {
        let mut r = rig(false);
        let commands = [
            r.digital("do.ch1", manual(true)),
            r.digital("do.ch2", toggle_at(1.0)),
            r.digital("relay.ch4", manual(true)),
            r.analog("ao.ch1.value", 7.5),
        ];
        r.step(&commands);
        assert_eq!(r.outputs_on(), ["do.ch1", "do.ch2", "relay.ch4"]);
        assert_ne!(r.raw("ao.ch1.value"), 0);
        let s = r.step(&[Command::AllOff]);
        assert!(s.raw.iter().all(|raw| *raw == 0));
        assert!(s.modes.iter().all(|m| *m == manual(false)));
    }

    #[test]
    fn a_command_behind_all_off_in_one_cycle_is_refused() {
        let mut r = rig(false);
        let commands = [
            r.digital("do.ch1", manual(true)),
            Command::AllOff,
            r.digital("do.ch2", manual(true)),
        ];
        r.step(&commands);
        assert!(r.outputs_on().is_empty());
        // The next cycle's is a new one: someone sent it with the tool off.
        let on = r.digital("do.ch2", manual(true));
        r.step(&[on]);
        assert_eq!(r.outputs_on(), ["do.ch2"]);
    }

    #[test]
    fn bad_commands_are_counted_and_harmless() {
        let mut r = rig(false);
        let on = manual(true);
        let commands = [
            // Unknown signal.
            Command::SetDigital {
                signal: SignalId(9999),
                mode: on,
            },
            Command::SetAnalog {
                signal: SignalId(9999),
                value: 1.0,
            },
            // An input.
            r.digital("di.ch1", on),
            r.analog("ai.ch1.value", 1.0),
            // The wrong kind.
            r.digital("ao.ch1.value", on),
            r.analog("do.ch1", 1.0),
            // Not a number.
            r.analog("ao.ch1.value", f32::NAN),
            // Accepted: half period 0 behaves as 1.
            r.digital(
                "do.ch4",
                OutputMode::Toggle {
                    half_period_cycles: 0,
                },
            ),
        ];
        r.step(&commands);
        assert_eq!(r.snap.rejected_commands, 7);
        assert_eq!(r.outputs_on(), ["do.ch4"]);
        assert_eq!(r.raw("ao.ch1.value"), 0);
        r.step(&[]);
        assert!(r.outputs_on().is_empty());
        r.step(&[]);
        assert_eq!(r.outputs_on(), ["do.ch4"]);
        assert_eq!(r.snap.rejected_commands, 7);
    }

    #[test]
    fn loopback_inputs_follow_outputs_one_cycle_late() {
        let mut r = rig(true);
        let (on, off) = (
            r.digital("do.ch6", manual(true)),
            r.digital("do.ch6", manual(false)),
        );
        r.step(&[on]);
        assert_eq!((r.on("do.ch6"), r.on("di.ch6")), (true, false));
        r.step(&[off]);
        assert_eq!((r.on("do.ch6"), r.on("di.ch6")), (false, true));
        r.step(&[]);
        assert!(!r.on("di.ch6"));
    }

    #[test]
    fn loopback_follows_fastest_toggle() {
        let mut r = rig(true);
        let command = r.digital("do.ch7", toggle_at(50.0));
        r.step(&[command]);
        let mut previous = r.on("do.ch7");
        for _ in 0..10 {
            r.step(&[]);
            assert_eq!(r.on("di.ch7"), previous);
            previous = r.on("do.ch7");
        }
    }

    #[test]
    fn shutdown_step_ignores_modes() {
        let mut r = rig(false);
        let commands = [
            r.digital("do.ch1", manual(true)),
            r.digital("do.ch2", toggle_at(50.0)),
            r.analog("ao.ch2.value", 10.0),
        ];
        r.step(&commands);
        r.task.shutdown_step(CycleStats::default(), &mut r.snap);
        assert!(r.snap.raw.iter().all(|raw| *raw == 0));
        for n in 0..r.bus.signals.len() {
            assert_eq!(r.task.backend().bus_output(n), 0);
        }
    }

    #[test]
    fn cycle_counter_and_timing_pass_through() {
        let mut r = rig(false);
        let timing = CycleStats {
            overruns: 7,
            ..CycleStats::default()
        };
        for n in 0..3 {
            assert_eq!(r.task.next_cycle(), n);
            r.task.step(reqs([]), timing, &mut r.snap, &mut Discard);
            assert_eq!(r.snap.cycle, n);
            assert_eq!(r.snap.timing, timing);
        }
    }

    #[test]
    fn a_snapshot_of_the_wrong_size_is_tolerated() {
        let mut r = rig(false);
        let mut short = Snapshot::new(3, 0);
        let on = r.digital("do.ch2", manual(true));
        r.task
            .step(reqs([on]), CycleStats::default(), &mut short, &mut Discard);
        assert_eq!(&short.raw[..], [0, 1, 0]);
        let mut long = Snapshot::new(r.bus.signals.len() + 5, 0);
        r.task
            .step(reqs([]), CycleStats::default(), &mut long, &mut Discard);
        assert_eq!(long.cycle, 1);
    }

    #[test]
    fn drop_writes_safe_values() {
        use std::cell::RefCell;
        use std::rc::Rc;

        /// Records every image sent.
        struct Recorder {
            sent: Rc<RefCell<Vec<Vec<i32>>>>,
            pending: Vec<i32>,
        }
        impl IoBackend for Recorder {
            fn receive(&mut self) {}
            fn read_inputs(&self, _: &mut [i32]) {}
            fn write_outputs(&mut self, image: &[i32]) {
                self.pending = image.to_vec();
            }
            fn send(&mut self) {
                self.sent.borrow_mut().push(self.pending.clone());
            }
            fn bus_state(&self) -> BusState {
                BusState {
                    wkc_ok: true,
                    ..BusState::default()
                }
            }
            fn bus_time(&self) -> vc_io::BusTime {
                vc_io::BusTime(0)
            }
        }

        let r = rig(false);
        let sent = Rc::new(RefCell::new(Vec::new()));
        let recorder = Recorder {
            sent: Rc::clone(&sent),
            pending: Vec::new(),
        };
        let mut task = CyclicTask::new(recorder, &r.bus, RATE_HZ);
        let mut snap = Snapshot::new(r.bus.signals.len(), r.bus.slaves.len());
        let commands = [
            r.digital("do.ch1", manual(true)),
            r.analog("ao.ch1.value", 10.0),
        ];
        task.step(
            reqs(commands),
            CycleStats::default(),
            &mut snap,
            &mut Discard,
        );
        let (out, ao) = (r.id("do.ch1").index(), r.id("ao.ch1.value").index());
        assert_eq!(sent.borrow().len(), 1);
        assert_eq!((sent.borrow()[0][out], sent.borrow()[0][ao]), (1, 32767));
        drop(task);
        assert_eq!(sent.borrow().len(), 2);
        assert!(sent.borrow()[1].iter().all(|raw| *raw == 0));
    }
}
