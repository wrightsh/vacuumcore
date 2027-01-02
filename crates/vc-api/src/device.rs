use vc_device::{
    ContactorCommand, ContactorStatus, CryoCommand, CryoStatus, DriveCommand, DriveStatus,
    GaugeState, GaugeStatus, GenevaCommand, GenevaStatus, MfcCommand, MfcStatus, RfCommand,
    RfMatchCommand, RfMatchStatus, RfMode, RfStatus, TemperatureCommand, TemperatureStatus,
    ThrottleValveCommand, ThrottleValveStatus, TurboCommand, TurboStatus, TwoPositionCommand,
    TwoPositionStatus, ValveCommand, ValveStatus,
};

use crate::SignalId;

/// A device: an index into [`IoDescription::devices`](crate::IoDescription)
/// and into [`Snapshot::devices`](crate::Snapshot).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceId(pub u16);

impl DeviceId {
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    TwoPosition,
    Valve,
    Gauge,
    Mfc,
    TurboPump,
    RfGenerator,
    ThrottleValve,
    TemperatureController,
    Contactor,
    RfMatch,
    CryoPump,
    GenevaIndexer,
    RotationDrive,
}

/// What a client may ask of a device. Each kind accepts some of these; see
/// [`DeviceKind::accepts`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DeviceCommand {
    Actuate,
    Return,
    Open,
    Close,
    Reset,
    /// Flow in the device's unit; zero is off. Clamped to the device's
    /// range by the cyclic task; not a finite number is rejected.
    SetFlow(f32),
    /// Start a turbo pump, or a cryo pump's compressor.
    Start,
    Stop,
    /// Watts; stored while RF is off. Clamped to the device's range; not a
    /// finite number is rejected.
    SetPower(f32),
    RfOn,
    RfOff,
    /// Forward or load regulation, for an RF generator whose mode is
    /// selectable; only while RF is off.
    SetMode(RfMode),
    /// A throttle valve's pressure set point, in its pressure unit. Zero opens
    /// the valve. Clamped to the device's range; not a finite number is
    /// rejected.
    SetPressure(f32),
    /// A temperature controller's set point in °C, and run. Zero is a
    /// temperature like any other. Clamped to the device's range; not a
    /// finite number is rejected.
    SetTemperature(f32),
    /// Stop a temperature controller. It may still be hot.
    TempOff,
    /// Close a contactor.
    SwitchOn,
    /// Open a contactor.
    SwitchOff,
    /// Let an RF match go: it tunes by itself.
    MatchAuto,
    /// Hold an RF match, at its set positions if it has them.
    MatchHold,
    /// Where an RF match holds its load capacitor, in % of travel. Not a
    /// finite number is rejected.
    SetLoad(f32),
    /// The same for its tune capacitor.
    SetTune(f32),
    /// Send an indexer to a pocket, numbered from 1. Not a whole number, or
    /// not one of its pockets, is rejected.
    GoTo(f32),
    /// Turn a rotation drive at this speed, in the unit of its output. One it
    /// does not turn at is rejected.
    StartAt(f32),
    /// Turn a rotation drive to its sensor, and stop there.
    Park,
}

impl DeviceCommand {
    /// The value of a command that takes one.
    pub fn value(self) -> Option<f32> {
        match self {
            DeviceCommand::SetFlow(v)
            | DeviceCommand::SetPower(v)
            | DeviceCommand::SetPressure(v)
            | DeviceCommand::SetTemperature(v)
            | DeviceCommand::SetLoad(v)
            | DeviceCommand::SetTune(v)
            | DeviceCommand::GoTo(v)
            | DeviceCommand::StartAt(v) => Some(v),
            _ => None,
        }
    }

    /// The same command with `value`, for a command that takes one.
    pub fn with_value(self, value: f32) -> Self {
        match self {
            DeviceCommand::SetFlow(_) => DeviceCommand::SetFlow(value),
            DeviceCommand::SetPower(_) => DeviceCommand::SetPower(value),
            DeviceCommand::SetPressure(_) => DeviceCommand::SetPressure(value),
            DeviceCommand::SetTemperature(_) => DeviceCommand::SetTemperature(value),
            DeviceCommand::SetLoad(_) => DeviceCommand::SetLoad(value),
            DeviceCommand::SetTune(_) => DeviceCommand::SetTune(value),
            DeviceCommand::GoTo(_) => DeviceCommand::GoTo(value),
            DeviceCommand::StartAt(_) => DeviceCommand::StartAt(value),
            other => other,
        }
    }

    /// Its value counts something, and must be a whole number.
    pub fn is_whole(self) -> bool {
        matches!(self, DeviceCommand::GoTo(_))
    }

    /// A value outside its device's range is refused. The others hold it to
    /// the range.
    pub fn refuses_out_of_range(self) -> bool {
        matches!(self, DeviceCommand::GoTo(_) | DeviceCommand::StartAt(_))
    }
}

impl DeviceKind {
    /// The commands this kind accepts, in the order a panel shows them.
    pub fn commands(self) -> &'static [DeviceCommand] {
        match self {
            DeviceKind::TwoPosition => &[
                DeviceCommand::Actuate,
                DeviceCommand::Return,
                DeviceCommand::Reset,
            ],
            DeviceKind::Valve => &[
                DeviceCommand::Open,
                DeviceCommand::Close,
                DeviceCommand::Reset,
            ],
            DeviceKind::Gauge => &[],
            // The value of a command in this list means nothing.
            DeviceKind::Mfc => &[DeviceCommand::SetFlow(0.0), DeviceCommand::Reset],
            DeviceKind::TurboPump | DeviceKind::CryoPump => &[
                DeviceCommand::Start,
                DeviceCommand::Stop,
                DeviceCommand::Reset,
            ],
            DeviceKind::RfGenerator => &[
                DeviceCommand::SetPower(0.0),
                DeviceCommand::RfOn,
                DeviceCommand::RfOff,
                DeviceCommand::SetMode(RfMode::Forward),
                DeviceCommand::SetMode(RfMode::Load),
                DeviceCommand::Reset,
            ],
            DeviceKind::ThrottleValve => &[
                DeviceCommand::Open,
                DeviceCommand::Close,
                DeviceCommand::SetPressure(0.0),
                DeviceCommand::Reset,
            ],
            DeviceKind::TemperatureController => &[
                DeviceCommand::SetTemperature(0.0),
                DeviceCommand::TempOff,
                DeviceCommand::Reset,
            ],
            DeviceKind::Contactor => &[
                DeviceCommand::SwitchOn,
                DeviceCommand::SwitchOff,
                DeviceCommand::Reset,
            ],
            DeviceKind::RfMatch => &[
                DeviceCommand::MatchAuto,
                DeviceCommand::MatchHold,
                DeviceCommand::SetLoad(0.0),
                DeviceCommand::SetTune(0.0),
                DeviceCommand::Reset,
            ],
            DeviceKind::RotationDrive => &[
                DeviceCommand::StartAt(0.0),
                DeviceCommand::Stop,
                DeviceCommand::Park,
                DeviceCommand::Reset,
            ],
            DeviceKind::GenevaIndexer => &[
                DeviceCommand::GoTo(1.0),
                DeviceCommand::Stop,
                DeviceCommand::Reset,
            ],
        }
    }

    /// The kind accepts commands of this variant, whatever their value.
    pub fn accepts(self, command: DeviceCommand) -> bool {
        let variant = std::mem::discriminant(&command);
        self.commands()
            .iter()
            .any(|c| std::mem::discriminant(c) == variant)
    }
}

/// Sent once, with the bus description.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceDescription {
    /// `<system>.<name>`, or `<name>` for a device with no system.
    pub name: String,
    pub kind: DeviceKind,
    pub commands: Vec<DeviceCommand>,
    /// Role name to signal, e.g. `("open_input", di.ch2)`.
    pub signals: Vec<(String, SignalId)>,
    /// The unit of the device's main value; empty when it has none.
    pub unit: String,
    /// Lowest and highest value for a command that takes one, such as
    /// `SetFlow`; `None` for a device with no such command.
    pub range: Option<(f32, f32)>,
    /// What blocks its commands (Goal 6), in device-file order: bit `n` of
    /// [`InterlockStatus::unmet`](crate::InterlockStatus) is interlock `n`.
    pub interlocks: Vec<InterlockDescription>,
}

impl DeviceDescription {
    /// The device has an interlock its override bypasses, so
    /// `interlock.override` and `interlock.release` apply to it.
    pub fn can_override(&self) -> bool {
        self.interlocks.iter().any(|i| i.overridable)
    }

    /// What the interlocks have done to the device, or are kept from
    /// doing, in words (Goal 8): "Tripped: chamber below 0.1 Torr", and
    /// for a held one, what holds it.
    pub fn trip_texts(&self, status: crate::InterlockStatus) -> Vec<String> {
        let mut out = Vec::new();
        for (k, i) in self.interlocks.iter().enumerate() {
            if status.is_held(k) {
                let by = self.held_by(k, status).map_or("", |h| h.reason.as_str());
                out.push(format!("Held: {} (waiting: {by})", i.reason));
            } else if status.is_tripped(k) {
                out.push(format!("Tripped: {}", i.reason));
            }
        }
        out
    }

    /// What moves if the device's override is released now (D252), as the
    /// cyclic task decides it. Empty if nothing does.
    pub fn release_effects(
        &self,
        interlocks: crate::InterlockStatus,
        status: &DeviceStatus,
    ) -> Vec<ReleaseEffect> {
        let released = crate::InterlockStatus {
            overridden: false,
            ..interlocks
        };
        let mut out: Vec<ReleaseEffect> = Vec::new();
        for (k, i) in self.interlocks.iter().enumerate() {
            let Some(command) = i.on_lost else { continue };
            // One that cannot be overridden trips with the override on too.
            if !i.overridable || !released.is_unmet(k) {
                continue;
            }
            // In fault there is only an output to switch off.
            let nothing_to_do = match status.is_fault() {
                true => !status.is_driving(),
                false => self.kind.trip(command).is_none_or(|t| t.done(status)),
            };
            if nothing_to_do {
                continue;
            }
            let what = trip_label(self.kind, command);
            let text = match (self.held_by(k, released), i.on_lost_delay_ms) {
                (Some(by), _) => format!("{what} will wait for: {}", by.reason),
                (None, 0) => format!("Release will send {what} at once"),
                (None, ms) => format!("Release will send {what} after {ms} ms"),
            };
            match out.iter_mut().find(|e| e.text == text) {
                Some(same) => same.not_met.push(i.reason.clone()),
                None => out.push(ReleaseEffect {
                    text,
                    not_met: vec![i.reason.clone()],
                }),
            }
        }
        out
    }

    /// The interlock that blocks what interlock `n` would send, as the
    /// cyclic task decides it.
    fn held_by(&self, n: usize, status: crate::InterlockStatus) -> Option<&InterlockDescription> {
        let command = self.interlocks.get(n)?.on_lost?;
        self.interlocks
            .iter()
            .enumerate()
            .find(|(k, i)| {
                let bypassed = status.overridden && i.overridable;
                !bypassed && status.is_unmet(*k) && i.blocks(command)
            })
            .map(|(_, i)| i)
    }
}

/// One thing that a Release does ([`DeviceDescription::release_effects`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseEffect {
    /// "Release will send Close at once", or after a delay, or what the
    /// command will wait for.
    pub text: String,
    /// The reasons of the interlocks that send it: what is not met.
    pub not_met: Vec<String>,
}

/// The name of a trip's command on screen. A flow is sent as zero.
pub fn trip_label(kind: DeviceKind, command: DeviceCommand) -> &'static str {
    match command {
        DeviceCommand::SetFlow(_) => "Flow off",
        other => crate::registry::device_label(kind, other),
    }
}

/// One interlock of a device, for the screens and the gateway.
#[derive(Clone, Debug, PartialEq)]
pub struct InterlockDescription {
    /// The device's commands it blocks; a value command has a placeholder
    /// value and stands for every value above zero.
    pub commands: Vec<DeviceCommand>,
    /// The device file's reason, or one made from the conditions.
    pub reason: String,
    /// The device's override bypasses it.
    pub overridable: bool,
    /// The command it sends when its conditions are lost (`on_lost`,
    /// Goal 8). [`commands`](Self::commands) then holds the command this
    /// undoes, listed in the file or not.
    pub on_lost: Option<DeviceCommand>,
    /// How long the conditions must fail before `on_lost` is sent.
    pub on_lost_delay_ms: u32,
}

impl InterlockDescription {
    /// "Close when lost after 50 ms", for an interlock with `on_lost` on a
    /// device of `kind`.
    pub fn on_lost_text(&self, kind: DeviceKind) -> Option<String> {
        let label = trip_label(kind, self.on_lost?);
        Some(match self.on_lost_delay_ms {
            0 => format!("{label} when lost"),
            ms => format!("{label} when lost after {ms} ms"),
        })
    }

    /// It blocks `command`. `SetFlow` is blocked only above zero.
    pub fn blocks(&self, command: DeviceCommand) -> bool {
        if let DeviceCommand::SetFlow(v) = command
            && v.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
        {
            return false;
        }
        let variant = std::mem::discriminant(&command);
        self.commands
            .iter()
            .any(|c| std::mem::discriminant(c) == variant)
    }
}

/// A named group of devices. It has no behaviour until Goal 7.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemDescription {
    /// Empty for the implicit group of a file that declares no systems.
    pub name: String,
    pub title: String,
    pub devices: Vec<DeviceId>,
}

/// One per device in every snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DeviceStatus {
    TwoPosition(TwoPositionStatus),
    Valve(ValveStatus),
    Gauge(GaugeStatus),
    Mfc(MfcStatus),
    TurboPump(TurboStatus),
    RfGenerator(RfStatus),
    ThrottleValve(ThrottleValveStatus),
    TemperatureController(TemperatureStatus),
    Contactor(ContactorStatus),
    RfMatch(RfMatchStatus),
    CryoPump(CryoStatus),
    GenevaIndexer(GenevaStatus),
    RotationDrive(DriveStatus),
}

impl DeviceStatus {
    /// The device is in `Fault`.
    pub fn is_fault(&self) -> bool {
        match self {
            DeviceStatus::TwoPosition(s) => s.fault.is_some(),
            DeviceStatus::Valve(s) => s.fault.is_some(),
            // Invalid or out of range is a reading, not a latched fault.
            DeviceStatus::Gauge(_) => false,
            DeviceStatus::Mfc(s) => s.fault.is_some(),
            DeviceStatus::TurboPump(s) => s.fault.is_some(),
            DeviceStatus::RfGenerator(s) => s.fault.is_some(),
            DeviceStatus::ThrottleValve(s) => s.fault.is_some(),
            DeviceStatus::TemperatureController(s) => s.fault.is_some(),
            DeviceStatus::Contactor(s) => s.fault.is_some(),
            DeviceStatus::RfMatch(s) => s.fault.is_some(),
            DeviceStatus::CryoPump(s) => s.fault.is_some(),
            DeviceStatus::GenevaIndexer(s) => s.fault.is_some(),
            DeviceStatus::RotationDrive(s) => s.fault.is_some(),
        }
    }

    /// It has an output on, or an analog one above zero.
    pub fn is_driving(&self) -> bool {
        match self {
            DeviceStatus::TwoPosition(s) => s.output,
            DeviceStatus::Valve(s) => s.output,
            DeviceStatus::Gauge(_) => false,
            DeviceStatus::Mfc(s) => s.output != 0.0,
            DeviceStatus::TurboPump(s) => s.output,
            DeviceStatus::RfGenerator(s) => s.rf_on,
            DeviceStatus::ThrottleValve(s) => s.open_output || s.close_output || s.output != 0.0,
            DeviceStatus::TemperatureController(s) => s.run,
            DeviceStatus::Contactor(s) => s.output,
            // Its set position outputs keep their values in auto, where the
            // match does not look at them.
            DeviceStatus::RfMatch(s) => s.hold,
            DeviceStatus::CryoPump(s) => s.compressor,
            DeviceStatus::GenevaIndexer(s) => s.run || s.reverse,
            DeviceStatus::RotationDrive(s) => s.speed != 0.0,
        }
    }

    /// The device needs the operator's attention: it is in fault, or it is
    /// a gauge with no valid reading. A fault stays until Reset; an invalid
    /// gauge clears by itself when its input is valid again.
    pub fn is_alarm(&self) -> bool {
        match self {
            DeviceStatus::Gauge(s) => s.state == vc_device::GaugeState::Invalid,
            _ => self.is_fault(),
        }
    }

    /// Why the device refuses `command` in its current state, or `None` if
    /// it accepts it. The rule is the state machine's own.
    pub fn refusal(&self, command: DeviceCommand) -> Option<&'static str> {
        const NOT_THIS_KIND: &str = "not a command of this device";
        match self {
            DeviceStatus::TwoPosition(s) => {
                let command = match command {
                    DeviceCommand::Actuate => TwoPositionCommand::Actuate,
                    DeviceCommand::Return => TwoPositionCommand::Return,
                    DeviceCommand::Reset => TwoPositionCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command)
            }
            DeviceStatus::Valve(s) => {
                let command = match command {
                    DeviceCommand::Open => ValveCommand::Open,
                    DeviceCommand::Close => ValveCommand::Close,
                    DeviceCommand::Reset => ValveCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command)
            }
            DeviceStatus::Gauge(_) => Some(NOT_THIS_KIND),
            DeviceStatus::Mfc(s) => {
                let command = match command {
                    DeviceCommand::SetFlow(v) => MfcCommand::SetFlow(v),
                    DeviceCommand::Reset => MfcCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command)
            }
            DeviceStatus::TurboPump(s) => {
                let command = match command {
                    DeviceCommand::Start => TurboCommand::Start,
                    DeviceCommand::Stop => TurboCommand::Stop,
                    DeviceCommand::Reset => TurboCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command)
            }
            DeviceStatus::RfGenerator(s) => {
                let command = match command {
                    DeviceCommand::SetPower(v) => RfCommand::SetPower(v),
                    DeviceCommand::RfOn => RfCommand::RfOn,
                    DeviceCommand::RfOff => RfCommand::RfOff,
                    DeviceCommand::SetMode(m) => RfCommand::SetMode(m),
                    DeviceCommand::Reset => RfCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command, s.selectable)
            }
            DeviceStatus::ThrottleValve(s) => {
                let command = match command {
                    DeviceCommand::Open => ThrottleValveCommand::Open,
                    DeviceCommand::Close => ThrottleValveCommand::Close,
                    DeviceCommand::SetPressure(v) => ThrottleValveCommand::SetPressure(v),
                    DeviceCommand::Reset => ThrottleValveCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command)
            }
            DeviceStatus::TemperatureController(s) => {
                let command = match command {
                    DeviceCommand::SetTemperature(v) => TemperatureCommand::SetTemperature(v),
                    DeviceCommand::TempOff => TemperatureCommand::Off,
                    DeviceCommand::Reset => TemperatureCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command)
            }
            DeviceStatus::Contactor(s) => {
                let command = match command {
                    DeviceCommand::SwitchOn => ContactorCommand::On,
                    DeviceCommand::SwitchOff => ContactorCommand::Off,
                    DeviceCommand::Reset => ContactorCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command)
            }
            DeviceStatus::RfMatch(s) => {
                let command = match command {
                    DeviceCommand::MatchAuto => RfMatchCommand::Auto,
                    DeviceCommand::MatchHold => RfMatchCommand::Hold,
                    DeviceCommand::SetLoad(v) => RfMatchCommand::SetLoad(v),
                    DeviceCommand::SetTune(v) => RfMatchCommand::SetTune(v),
                    DeviceCommand::Reset => RfMatchCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command, s.positioned)
            }
            DeviceStatus::CryoPump(s) => {
                let command = match command {
                    DeviceCommand::Start => CryoCommand::Start,
                    DeviceCommand::Stop => CryoCommand::Stop,
                    DeviceCommand::Reset => CryoCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command)
            }
            DeviceStatus::RotationDrive(s) => {
                let command = match command {
                    DeviceCommand::StartAt(v) => DriveCommand::Start(v),
                    DeviceCommand::Stop => DriveCommand::Stop,
                    DeviceCommand::Park => DriveCommand::Park,
                    DeviceCommand::Reset => DriveCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.refusal(command)
            }
            DeviceStatus::GenevaIndexer(s) => {
                let command = match command {
                    DeviceCommand::GoTo(v) => GenevaCommand::Go(v),
                    DeviceCommand::Stop => GenevaCommand::Stop,
                    DeviceCommand::Reset => GenevaCommand::Reset,
                    _ => return Some(NOT_THIS_KIND),
                };
                s.refusal(command)
            }
        }
    }

    /// The setpoint a device holds that `command`, one that takes a value,
    /// would change. An RF match has two.
    pub fn setpoint(&self, command: DeviceCommand) -> Option<f32> {
        match self {
            DeviceStatus::RfMatch(s) => match command {
                DeviceCommand::SetLoad(_) => s.load_setpoint,
                DeviceCommand::SetTune(_) => s.tune_setpoint,
                _ => None,
            },
            DeviceStatus::Mfc(s) => Some(s.setpoint),
            DeviceStatus::RfGenerator(s) => Some(s.setpoint),
            DeviceStatus::ThrottleValve(s) => s.setpoint,
            DeviceStatus::TemperatureController(s) => s.setpoint,
            DeviceStatus::GenevaIndexer(s) => s.wanted.or(s.pocket).map(f32::from),
            DeviceStatus::RotationDrive(s) => Some(s.speed).filter(|v| *v != 0.0),
            _ => None,
        }
    }

    /// What a snapshot holds for a device before the first cycle.
    pub fn initial(kind: DeviceKind) -> Self {
        use vc_device::{TwoPositionState, ValveState};
        match kind {
            DeviceKind::TwoPosition => DeviceStatus::TwoPosition(TwoPositionStatus {
                state: TwoPositionState::Rest,
                fault: None,
                output: false,
                elapsed: None,
                timeout: None,
                last_actuate: None,
                last_return: None,
            }),
            DeviceKind::Valve => DeviceStatus::Valve(ValveStatus {
                state: ValveState::Closed,
                fault: None,
                output: false,
                elapsed: None,
                timeout: None,
                last_open: None,
                last_close: None,
            }),
            DeviceKind::Gauge => DeviceStatus::Gauge(GaugeStatus {
                state: GaugeState::Invalid,
                pressure: None,
            }),
            DeviceKind::Mfc => DeviceStatus::Mfc(MfcStatus {
                state: vc_device::MfcState::Idle,
                fault: None,
                setpoint: 0.0,
                output: 0.0,
                flow: None,
                elapsed: None,
                timeout: None,
                last_settle: None,
            }),
            DeviceKind::TurboPump => DeviceStatus::TurboPump(TurboStatus {
                state: vc_device::TurboState::Stopped,
                fault: None,
                output: false,
                at_speed: None,
                accelerating: None,
                elapsed: None,
                timeout: None,
                last_accel: None,
            }),
            DeviceKind::RfGenerator => DeviceStatus::RfGenerator(RfStatus {
                state: vc_device::RfState::Off,
                fault: None,
                rf_on: false,
                setpoint: 0.0,
                mode: RfMode::Forward,
                selectable: false,
                forward: None,
                reflected: None,
                rf_status: None,
                ac_on: None,
                overtemp: None,
                at_limit: None,
                elapsed: None,
                timeout: None,
                last_ramp: None,
            }),
            DeviceKind::ThrottleValve => DeviceStatus::ThrottleValve(ThrottleValveStatus {
                state: vc_device::ThrottleValveState::Idle,
                fault: None,
                setpoint: None,
                output: 0.0,
                open_output: false,
                close_output: false,
                pressure: None,
                position: None,
                elapsed: None,
                timeout: None,
                last_travel: None,
                last_settle: None,
            }),
            DeviceKind::RfMatch => DeviceStatus::RfMatch(RfMatchStatus {
                state: vc_device::RfMatchState::Auto,
                fault: None,
                hold: false,
                positioned: false,
                load_setpoint: None,
                tune_setpoint: None,
                load_position: None,
                tune_position: None,
                tuning: None,
                failed: None,
                dc_bias: None,
                mag_error: None,
                phase_error: None,
                elapsed: None,
                timeout: None,
                last_move: None,
            }),
            DeviceKind::CryoPump => DeviceStatus::CryoPump(CryoStatus {
                state: vc_device::CryoState::Off,
                fault: None,
                compressor: false,
                temperature: None,
                running: None,
                elapsed: None,
                timeout: None,
                last_cooldown: None,
            }),
            DeviceKind::RotationDrive => DeviceStatus::RotationDrive(DriveStatus {
                state: vc_device::DriveState::Stopping,
                fault: None,
                speed: 0.0,
                measured: None,
                min_speed: 0.0,
                max_speed: 0.0,
                parks: true,
                elapsed: None,
                timeout: None,
            }),
            DeviceKind::GenevaIndexer => DeviceStatus::GenevaIndexer(GenevaStatus {
                state: vc_device::GenevaState::Unknown,
                fault: None,
                run: false,
                reverse: false,
                pocket: None,
                wanted: None,
                pockets: 0,
                elapsed: None,
                last_move: None,
            }),
            DeviceKind::Contactor => DeviceStatus::Contactor(ContactorStatus {
                state: vc_device::ContactorState::Off,
                fault: None,
                output: false,
                elapsed: None,
                timeout: None,
                last_on: None,
                last_off: None,
            }),
            DeviceKind::TemperatureController => {
                DeviceStatus::TemperatureController(TemperatureStatus {
                    state: vc_device::TemperatureState::Off,
                    fault: None,
                    setpoint: None,
                    run: false,
                    temperature: None,
                    power: None,
                    alarm: None,
                    elapsed: None,
                    timeout: None,
                    last_settle: None,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use vc_device::{GaugeState, GaugeStatus, ValveFault, ValveState};

    use super::*;

    #[test]
    fn an_invalid_gauge_is_an_alarm_but_not_a_fault() {
        let gauge = |state, pressure| DeviceStatus::Gauge(GaugeStatus { state, pressure });
        let invalid = gauge(GaugeState::Invalid, None);
        assert!(invalid.is_alarm() && !invalid.is_fault());
        for state in [
            GaugeState::Ok,
            GaugeState::UnderRange,
            GaugeState::OverRange,
        ] {
            assert!(!gauge(state, Some(1.0)).is_alarm(), "{state:?}");
        }

        let DeviceStatus::Valve(closed) = DeviceStatus::initial(DeviceKind::Valve) else {
            unreachable!()
        };
        assert!(!DeviceStatus::Valve(closed).is_alarm());
        let faulted = DeviceStatus::Valve(ValveStatus {
            state: ValveState::Fault,
            fault: Some(ValveFault::IoInvalid),
            ..closed
        });
        assert!(faulted.is_alarm() && faulted.is_fault());
    }

    /// An RF match has two setpoints, and refuses both without the outputs
    /// for them (Goal 19, D192).
    #[test]
    fn a_match_has_a_setpoint_for_each_capacitor() {
        use DeviceCommand as C;
        let DeviceStatus::RfMatch(freezes) = DeviceStatus::initial(DeviceKind::RfMatch) else {
            unreachable!()
        };
        let positioned = DeviceStatus::RfMatch(RfMatchStatus {
            positioned: true,
            load_setpoint: Some(40.0),
            tune_setpoint: Some(60.0),
            ..freezes
        });
        assert_eq!(positioned.setpoint(C::SetLoad(0.0)), Some(40.0));
        assert_eq!(positioned.setpoint(C::SetTune(0.0)), Some(60.0));
        assert_eq!(positioned.setpoint(C::MatchHold), None);
        assert_eq!(positioned.refusal(C::SetLoad(1.0)), None);
        for c in [C::SetLoad(1.0), C::SetTune(1.0)] {
            assert!(DeviceStatus::RfMatch(freezes).refusal(c).is_some());
        }
        assert_eq!(DeviceStatus::RfMatch(freezes).refusal(C::MatchHold), None);
        assert!(positioned.refusal(C::RfOn).is_some());
    }

    #[test]
    fn a_kind_accepts_a_variant_whatever_its_value() {
        assert!(DeviceKind::Mfc.accepts(DeviceCommand::SetFlow(123.0)));
        assert!(DeviceKind::Mfc.accepts(DeviceCommand::Reset));
        assert!(!DeviceKind::Mfc.accepts(DeviceCommand::Open));
        assert!(!DeviceKind::Valve.accepts(DeviceCommand::SetFlow(1.0)));
        let idle = DeviceStatus::initial(DeviceKind::Mfc);
        assert_eq!(idle.refusal(DeviceCommand::SetFlow(50.0)), None);
        assert_eq!(idle.refusal(DeviceCommand::Reset), Some("not in fault"));
        assert!(idle.refusal(DeviceCommand::SetFlow(f32::NAN)).is_some());
        assert!(!idle.is_alarm());
    }
}
