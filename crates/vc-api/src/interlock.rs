//! Which device commands an interlock can block, which device states an
//! interlock's condition can name (Goal 6, D66), and which commands an
//! interlock can send when its conditions are lost (Goal 8, D92).
//!
//! The device file, the gateway, and the cyclic task all read these
//! lists, so they cannot disagree. A new [`DeviceKind`] fills in all
//! three (the add-device skill says how).

use vc_device::{
    ContactorState, CryoState, DriveState, GaugeState, GaugeStatus, GenevaState, MfcState,
    RfMatchState, RfState, TemperatureState, ThrottleValveState, TurboState, TwoPositionState,
    ValveState,
};

use crate::{DeviceCommand, DeviceKind, DeviceStatus};

/// Most interlocks one device can have. The cyclic task keeps them in
/// fixed arrays.
pub const MAX_INTERLOCKS: usize = 16;

/// Most conditions one interlock can have.
pub const MAX_CONDITIONS: usize = 8;

/// The longest `on_lost_delay_ms` (D92).
pub const MAX_TRIP_DELAY_MS: u32 = 60_000;

/// A command an interlock can send when its conditions are lost
/// (`on_lost` in the device file, D92).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trip {
    /// What is sent. A flow is sent as zero.
    pub command: DeviceCommand,
    /// The commands it undoes, which the interlock blocks while its
    /// conditions are lost whether or not the file lists them. A value
    /// command has a placeholder value and stands for every value above
    /// zero.
    pub blocks: &'static [DeviceCommand],
}

impl Trip {
    /// `status` is already where [`command`](Self::command) takes the
    /// device, or on its way there, so there is nothing to send. A device
    /// in fault is not: whether to leave it alone is the caller's
    /// ([`DeviceStatus::is_fault`]).
    pub fn done(&self, status: &DeviceStatus) -> bool {
        use DeviceCommand as C;
        match (self.command, status) {
            (C::Close, DeviceStatus::Valve(s)) => {
                matches!(s.state, ValveState::Closed | ValveState::Closing)
            }
            (C::Open, DeviceStatus::Valve(s)) => {
                matches!(s.state, ValveState::Open | ValveState::Opening)
            }
            (C::Return, DeviceStatus::TwoPosition(s)) => matches!(
                s.state,
                TwoPositionState::Rest | TwoPositionState::Returning
            ),
            (C::SetFlow(_), DeviceStatus::Mfc(s)) => s.state == MfcState::Idle,
            (C::Stop, DeviceStatus::TurboPump(s)) => {
                matches!(s.state, TurboState::Stopped | TurboState::Decelerating)
            }
            (C::RfOff, DeviceStatus::RfGenerator(s)) => s.state == RfState::Off,
            (C::TempOff, DeviceStatus::TemperatureController(s)) => {
                s.state == TemperatureState::Off
            }
            (C::SwitchOff, DeviceStatus::Contactor(s)) => {
                matches!(s.state, ContactorState::Off | ContactorState::SwitchingOff)
            }
            (C::Stop, DeviceStatus::CryoPump(s)) => s.state == CryoState::Off,
            (C::Stop, DeviceStatus::RotationDrive(s)) => matches!(
                s.state,
                DriveState::Stopped | DriveState::Stopping | DriveState::Parked
            ),
            // Its motor is off in every state but one.
            (C::Stop, DeviceStatus::GenevaIndexer(s)) => {
                matches!(s.state, GenevaState::AtPosition | GenevaState::Unknown)
            }
            _ => false,
        }
    }
}

/// Where a tree reads a number from a recipe on a device (Goal 9, D96):
/// what bounds a parameter bound there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ValuePlace {
    /// The value of a command that takes one (any value of its variant).
    Command(DeviceCommand),
    /// A threshold on what the device measures, in its unit: one of
    /// [`DeviceKind::threshold_keys`].
    Threshold,
}

impl ValuePlace {
    /// The same place: for a command, the same variant whatever the value.
    pub fn same(self, other: ValuePlace) -> bool {
        match (self, other) {
            (ValuePlace::Command(a), ValuePlace::Command(b)) => {
                std::mem::discriminant(&a) == std::mem::discriminant(&b)
            }
            (ValuePlace::Threshold, ValuePlace::Threshold) => true,
            _ => false,
        }
    }

    /// A number read here must be a whole one.
    pub fn is_whole(self) -> bool {
        matches!(self, ValuePlace::Command(c) if c.is_whole())
    }
}

/// A settled device state that an interlock's condition can require.
/// Moving states (opening, accelerating, …) and faults cannot be named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConditionState {
    /// Valve, throttle valve.
    Open,
    /// Valve, throttle valve.
    Closed,
    /// Two-position device.
    Actuated,
    /// Two-position device.
    Rest,
    /// MFC with its flow off.
    Idle,
    /// MFC at its setpoint; throttle valve at its pressure set point.
    Controlling,
    /// Turbo pump.
    Stopped,
    /// Turbo pump.
    AtSpeed,
    /// RF generator; contactor; temperature controller, which is told to
    /// stop and may still be hot; cryo pump, which may still be cold.
    Off,
    /// RF generator; contactor.
    On,
    /// Temperature controller at its set point.
    AtTemperature,
    /// Cryo pump that pumps: its compressor runs and it is cold enough.
    Cold,
    /// Indexer at rest in a pocket, whichever it is.
    AtPosition,
    /// Rotation drive that turns, its pulses coming in time.
    Running,
    /// Rotation drive stopped at its sensor.
    Parked,
    /// RF match left to tune by itself.
    Auto,
    /// RF match held, where it was told to be.
    Holding,
    /// RF match in `auto` or `holding`: not a state, but a word for both,
    /// since a condition names one and a strike goes from one to the other
    /// with RF on (D195).
    Ready,
}

/// One device's interlocks in a snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InterlockStatus {
    /// Bit `n` is set while interlock `n` (in device-file order) does not
    /// hold.
    pub unmet: u16,
    /// The device's override is on (Goal 6 step 6.4).
    pub overridden: bool,
    /// Bit `n` is set once interlock `n` has sent its `on_lost` command
    /// (Goal 8), until the device next takes a command from a person or a
    /// behavior, All off, or a lost bus.
    pub tripped: u16,
    /// Bit `n` is set while interlock `n` would send its `on_lost`
    /// command and another interlock of the device blocks it (D93).
    pub held: u16,
}

impl InterlockStatus {
    /// Interlock `n` does not hold.
    pub fn is_unmet(self, n: usize) -> bool {
        n < 16 && self.unmet & (1 << n) != 0
    }

    /// Interlock `n` has moved the device.
    pub fn is_tripped(self, n: usize) -> bool {
        n < 16 && self.tripped & (1 << n) != 0
    }

    /// Interlock `n` is kept from moving the device by another one.
    pub fn is_held(self, n: usize) -> bool {
        n < 16 && self.held & (1 << n) != 0
    }
}

impl ConditionState {
    /// `status` is in this state. A device of another kind never is, nor
    /// is one in fault or still moving.
    pub fn holds(self, status: &DeviceStatus) -> bool {
        use ConditionState as S;
        match (self, status) {
            (S::Open, DeviceStatus::Valve(s)) => s.state == ValveState::Open,
            (S::Closed, DeviceStatus::Valve(s)) => s.state == ValveState::Closed,
            (S::Actuated, DeviceStatus::TwoPosition(s)) => s.state == TwoPositionState::Actuated,
            (S::Rest, DeviceStatus::TwoPosition(s)) => s.state == TwoPositionState::Rest,
            (S::Idle, DeviceStatus::Mfc(s)) => s.state == MfcState::Idle,
            (S::Controlling, DeviceStatus::Mfc(s)) => s.state == MfcState::Controlling,
            (S::Stopped, DeviceStatus::TurboPump(s)) => s.state == TurboState::Stopped,
            (S::AtSpeed, DeviceStatus::TurboPump(s)) => s.state == TurboState::AtSpeed,
            (S::Off, DeviceStatus::RfGenerator(s)) => s.state == RfState::Off,
            (S::On, DeviceStatus::RfGenerator(s)) => s.state == RfState::On,
            (S::Open, DeviceStatus::ThrottleValve(s)) => s.state == ThrottleValveState::Open,
            (S::Closed, DeviceStatus::ThrottleValve(s)) => s.state == ThrottleValveState::Closed,
            (S::Controlling, DeviceStatus::ThrottleValve(s)) => {
                s.state == ThrottleValveState::Controlling
            }
            (S::Off, DeviceStatus::TemperatureController(s)) => s.state == TemperatureState::Off,
            (S::Off, DeviceStatus::Contactor(s)) => s.state == ContactorState::Off,
            (S::On, DeviceStatus::Contactor(s)) => s.state == ContactorState::On,
            (S::AtTemperature, DeviceStatus::TemperatureController(s)) => {
                s.state == TemperatureState::AtTemperature
            }
            (S::Off, DeviceStatus::CryoPump(s)) => s.state == CryoState::Off,
            (S::Cold, DeviceStatus::CryoPump(s)) => s.state == CryoState::Cold,
            (S::AtPosition, DeviceStatus::GenevaIndexer(s)) => s.state == GenevaState::AtPosition,
            (S::Stopped, DeviceStatus::RotationDrive(s)) => s.state == DriveState::Stopped,
            (S::Running, DeviceStatus::RotationDrive(s)) => s.state == DriveState::Running,
            (S::Parked, DeviceStatus::RotationDrive(s)) => s.state == DriveState::Parked,
            (S::Auto, DeviceStatus::RfMatch(s)) => s.state == RfMatchState::Auto,
            (S::Holding, DeviceStatus::RfMatch(s)) => s.state == RfMatchState::Holding,
            (S::Ready, DeviceStatus::RfMatch(s)) => s.state.is_ready(),
            _ => false,
        }
    }

    /// The name used in the device file, such as `closed`.
    pub fn name(self) -> &'static str {
        match self {
            ConditionState::Open => "open",
            ConditionState::Closed => "closed",
            ConditionState::Actuated => "actuated",
            ConditionState::Rest => "rest",
            ConditionState::Idle => "idle",
            ConditionState::Controlling => "controlling",
            ConditionState::Stopped => "stopped",
            ConditionState::AtSpeed => "at_speed",
            ConditionState::Off => "off",
            ConditionState::On => "on",
            ConditionState::AtTemperature => "at_temperature",
            ConditionState::Cold => "cold",
            ConditionState::AtPosition => "at_position",
            ConditionState::Running => "running",
            ConditionState::Parked => "parked",
            ConditionState::Auto => "auto",
            ConditionState::Holding => "holding",
            ConditionState::Ready => "ready",
        }
    }

    /// It stands for several settled states, and is not itself one.
    pub fn is_group(self) -> bool {
        self == ConditionState::Ready
    }
}

/// A gauge reads above `above` and below `below` (either may be left
/// out). An invalid reading fails both; a reading over the gauge's range
/// fails `below`, and one under it fails `above`, since the real pressure
/// is beyond what the gauge can say.
pub fn pressure_holds(status: &GaugeStatus, above: Option<f32>, below: Option<f32>) -> bool {
    let Some(p) = status.pressure else {
        return false;
    };
    if status.state == GaugeState::Invalid {
        return false;
    }
    let below_ok = below.is_none_or(|b| status.state != GaugeState::OverRange && p < b);
    let above_ok = above.is_none_or(|a| status.state != GaugeState::UnderRange && p > a);
    below_ok && above_ok
}

fn in_band(v: f32, above: Option<f32>, below: Option<f32>) -> bool {
    below.is_none_or(|b| v < b) && above.is_none_or(|a| v > a)
}

impl DeviceStatus {
    /// What the device measures is valid, above `above`, and below `below`
    /// (either may be left out), for a kind with
    /// [`threshold_keys`](DeviceKind::threshold_keys). False for any other.
    pub fn within(&self, above: Option<f32>, below: Option<f32>) -> bool {
        match self {
            DeviceStatus::Gauge(s) => pressure_holds(s, above, below),
            // None while the controller does not answer or its sensor is
            // open (Goal 17, D180).
            DeviceStatus::TemperatureController(s) => {
                s.temperature.is_some_and(|t| in_band(t, above, below))
            }
            // None off its sensor's curve (Goal 21, D203).
            DeviceStatus::CryoPump(s) => s.temperature.is_some_and(|t| in_band(t, above, below)),
            _ => false,
        }
    }

    /// It is an indexer at rest in pocket `position` (Goal 21, D205). False
    /// for any other kind, and while it moves or does not know.
    pub fn at_pocket(&self, position: u8) -> bool {
        matches!(self, DeviceStatus::GenevaIndexer(s)
            if s.state == GenevaState::AtPosition && s.pocket == Some(position))
    }
}

impl DeviceKind {
    /// A condition can require a certain pocket of a device of this kind,
    /// `position = 3`.
    pub fn has_pockets(self) -> bool {
        self == DeviceKind::GenevaIndexer
    }

    /// The words of a condition on what a device of this kind measures, for
    /// below and for above. `None` for a kind with no such condition. A
    /// temperature has words of its own, so that no file can take it for a
    /// pressure. It is in the device's own unit: °C, or K for a cryo pump
    /// (D203).
    pub fn threshold_keys(self) -> Option<(&'static str, &'static str)> {
        match self {
            DeviceKind::Gauge => Some(("below", "above")),
            DeviceKind::TemperatureController | DeviceKind::CryoPump => {
                Some(("temperature_below", "temperature_above"))
            }
            _ => None,
        }
    }

    /// An interlock can block `command` (any value of its variant) on a
    /// device of this kind. A command that moves the device away from its
    /// safe state can be interlocked; one that moves it towards it, and
    /// Reset, cannot. Valves and two-position devices can be interlocked in
    /// both directions, since either can be the dangerous one.
    ///
    /// `SetFlow` is interlockable, but only a value above zero is ever
    /// blocked: zero is off.
    pub fn interlockable(self, command: DeviceCommand) -> bool {
        use DeviceCommand as C;
        if !self.accepts(command) {
            return false;
        }
        match self {
            DeviceKind::Valve => matches!(command, C::Open | C::Close),
            DeviceKind::TwoPosition => matches!(command, C::Actuate | C::Return),
            DeviceKind::Mfc => matches!(command, C::SetFlow(_)),
            DeviceKind::TurboPump | DeviceKind::CryoPump => matches!(command, C::Start),
            // The regulation mode changes only while RF is off. Set power
            // reaches the output while RF is on, and is still not here:
            // `on_lost` on the interlock of RF on switches RF off (D175).
            DeviceKind::RfGenerator => matches!(command, C::RfOn),
            // Two-way, and a set point moves it too (D124).
            DeviceKind::ThrottleValve => matches!(command, C::Open | C::Close | C::SetPressure(_)),
            DeviceKind::TemperatureController => matches!(command, C::SetTemperature(_)),
            // Off cuts the power, so nothing keeps it from that (D182).
            DeviceKind::Contactor => matches!(command, C::SwitchOn),
            DeviceKind::GenevaIndexer => matches!(command, C::GoTo(_)),
            DeviceKind::RotationDrive => matches!(command, C::StartAt(_) | C::Park),
            // None brings a power on or opens anything (D195).
            DeviceKind::RfMatch => false,
            DeviceKind::Gauge => false,
        }
    }

    /// The commands an interlock of a device of this kind can send when
    /// its conditions are lost, each with the command it undoes. A trip
    /// takes the device to a settled state and needs no value; Reset is
    /// never one, nor is a command that switches an output on: the trip
    /// follows the level of its conditions, so it would switch the output
    /// back on after All off (D95). For a valve that is Open or Close by
    /// how it is made, so both are here and the device file refuses the
    /// one that energizes it.
    pub fn trips(self) -> &'static [Trip] {
        use DeviceCommand as C;
        const fn trip(command: DeviceCommand, blocks: &'static [DeviceCommand]) -> Trip {
            Trip { command, blocks }
        }
        const VALVE: [Trip; 2] = [trip(C::Close, &[C::Open]), trip(C::Open, &[C::Close])];
        const TWO_POSITION: [Trip; 1] = [trip(C::Return, &[C::Actuate])];
        // Flow zero; what it blocks is a flow above zero.
        const MFC: [Trip; 1] = [trip(C::SetFlow(0.0), &[C::SetFlow(0.0)])];
        const PUMP: [Trip; 1] = [trip(C::Stop, &[C::Start])];
        const RF: [Trip; 1] = [trip(C::RfOff, &[C::RfOn])];
        const TEMPERATURE: [Trip; 1] = [trip(C::TempOff, &[C::SetTemperature(0.0)])];
        const GENEVA: [Trip; 1] = [trip(C::Stop, &[C::GoTo(1.0)])];
        const CONTACTOR: [Trip; 1] = [trip(C::SwitchOff, &[C::SwitchOn])];
        // Both make it turn.
        const DRIVE: [Trip; 1] = [trip(C::Stop, &[C::StartAt(0.0), C::Park])];
        match self {
            DeviceKind::Valve => &VALVE,
            DeviceKind::TwoPosition => &TWO_POSITION,
            DeviceKind::Mfc => &MFC,
            DeviceKind::TurboPump | DeviceKind::CryoPump => &PUMP,
            DeviceKind::RfGenerator => &RF,
            DeviceKind::TemperatureController => &TEMPERATURE,
            DeviceKind::Contactor => &CONTACTOR,
            DeviceKind::GenevaIndexer => &GENEVA,
            DeviceKind::RotationDrive => &DRIVE,
            // Open and close both drive an output on (D95, D124).
            // No command of a match is interlockable, so none is undone.
            DeviceKind::ThrottleValve | DeviceKind::RfMatch | DeviceKind::Gauge => &[],
        }
    }

    /// This kind's trip that sends `command` (any value of its variant).
    pub fn trip(self, command: DeviceCommand) -> Option<Trip> {
        let variant = std::mem::discriminant(&command);
        self.trips()
            .iter()
            .copied()
            .find(|t| std::mem::discriminant(&t.command) == variant)
    }

    /// The states a condition can require of a device of this kind. Empty
    /// for a gauge, whose conditions are pressures.
    pub fn condition_states(self) -> &'static [ConditionState] {
        use ConditionState as S;
        match self {
            DeviceKind::Valve => &[S::Open, S::Closed],
            DeviceKind::TwoPosition => &[S::Actuated, S::Rest],
            DeviceKind::Mfc => &[S::Idle, S::Controlling],
            DeviceKind::TurboPump => &[S::Stopped, S::AtSpeed],
            DeviceKind::RfGenerator => &[S::Off, S::On],
            DeviceKind::ThrottleValve => &[S::Open, S::Closed, S::Controlling],
            DeviceKind::TemperatureController => &[S::Off, S::AtTemperature],
            DeviceKind::Contactor => &[S::Off, S::On],
            DeviceKind::CryoPump => &[S::Off, S::Cold],
            DeviceKind::GenevaIndexer => &[S::AtPosition],
            DeviceKind::RotationDrive => &[S::Stopped, S::Running, S::Parked],
            DeviceKind::RfMatch => &[S::Auto, S::Holding, S::Ready],
            DeviceKind::Gauge => &[],
        }
    }

    /// The state called `name` for this kind.
    pub fn condition_state(self, name: &str) -> Option<ConditionState> {
        self.condition_states()
            .iter()
            .copied()
            .find(|s| s.name() == name)
    }

    /// Where a tree can read a number from a recipe on a device of this
    /// kind (Goal 9, D96): the value of each command that takes one, and a
    /// gauge's thresholds. The device file gives each place its range on
    /// a given device. A value command comes with a placeholder value.
    pub fn value_places(self) -> &'static [ValuePlace] {
        use DeviceCommand as C;
        match self {
            DeviceKind::Mfc => &[ValuePlace::Command(C::SetFlow(0.0))],
            DeviceKind::RfGenerator => &[ValuePlace::Command(C::SetPower(0.0))],
            DeviceKind::ThrottleValve => &[ValuePlace::Command(C::SetPressure(0.0))],
            DeviceKind::TemperatureController => &[
                ValuePlace::Command(C::SetTemperature(0.0)),
                ValuePlace::Threshold,
            ],
            DeviceKind::RfMatch => &[
                ValuePlace::Command(C::SetLoad(0.0)),
                ValuePlace::Command(C::SetTune(0.0)),
            ],
            DeviceKind::Gauge | DeviceKind::CryoPump => &[ValuePlace::Threshold],
            DeviceKind::GenevaIndexer => &[ValuePlace::Command(C::GoTo(1.0))],
            DeviceKind::RotationDrive => &[ValuePlace::Command(C::StartAt(0.0))],
            DeviceKind::Valve
            | DeviceKind::TwoPosition
            | DeviceKind::TurboPump
            | DeviceKind::Contactor => &[],
        }
    }

    /// This kind's command whose registry id is `id`, such as `valve.open`.
    /// A value command comes back with a placeholder value.
    pub fn command_with_id(self, id: &str) -> Option<DeviceCommand> {
        self.commands().iter().copied().find(|c| {
            crate::registry::device_command_id(self, *c).is_some_and(|i| i.as_str() == id)
        })
    }
}

#[cfg(test)]
mod tests {
    use vc_device::RfMode;

    use super::*;
    use crate::registry::device_command_id;

    fn interlockable_ids(kind: DeviceKind) -> Vec<&'static str> {
        kind.commands()
            .iter()
            .filter(|c| kind.interlockable(**c))
            .map(|c| device_command_id(kind, *c).unwrap().as_str())
            .collect()
    }

    /// The table in the Goal 6 document, reviewed with the user (D66).
    #[test]
    fn interlockable_commands_match_the_goal_6_table() {
        assert_eq!(
            interlockable_ids(DeviceKind::Valve),
            ["valve.open", "valve.close"]
        );
        assert_eq!(
            interlockable_ids(DeviceKind::TwoPosition),
            ["two_position.actuate", "two_position.return"]
        );
        assert_eq!(interlockable_ids(DeviceKind::Mfc), ["mfc.set_flow"]);
        assert_eq!(interlockable_ids(DeviceKind::TurboPump), ["turbo.start"]);
        assert_eq!(interlockable_ids(DeviceKind::RfGenerator), ["rf.on"]);
        assert_eq!(
            interlockable_ids(DeviceKind::ThrottleValve),
            ["apc.open", "apc.close", "apc.set_pressure"]
        );
        // Goal 17 (D181).
        assert_eq!(
            interlockable_ids(DeviceKind::TemperatureController),
            ["temp.set"]
        );
        assert_eq!(interlockable_ids(DeviceKind::Contactor), ["contactor.on"]);
        // Goal 21 (D202).
        assert_eq!(interlockable_ids(DeviceKind::CryoPump), ["cryo.start"]);
        // The user, 2026-12-27.
        assert_eq!(interlockable_ids(DeviceKind::GenevaIndexer), ["geneva.go"]);
        assert_eq!(
            interlockable_ids(DeviceKind::RotationDrive),
            ["drive.start", "drive.park"]
        );
        // Goal 19 (D195).
        assert!(interlockable_ids(DeviceKind::RfMatch).is_empty());
        assert!(interlockable_ids(DeviceKind::Gauge).is_empty());
    }

    /// Every command that takes a value is a place a recipe can fill,
    /// and a kind with threshold words has thresholds (Goal 9, D96). A new kind with a
    /// value command must list it.
    #[test]
    fn every_value_command_is_a_value_place() {
        for kind in DeviceKind::ALL.iter().copied() {
            let places = kind.value_places();
            for command in kind.commands() {
                let place = ValuePlace::Command(*command);
                assert_eq!(
                    command.value().is_some(),
                    places.iter().any(|p| p.same(place)),
                    "{kind:?} {command:?}"
                );
            }
            assert_eq!(
                places.contains(&ValuePlace::Threshold),
                kind.threshold_keys().is_some(),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn no_reset_stop_or_off_can_be_interlocked() {
        use DeviceCommand as C;
        for kind in DeviceKind::ALL.iter().copied() {
            for command in [
                C::Reset,
                C::Stop,
                C::RfOff,
                C::TempOff,
                C::SwitchOff,
                C::SetPower(1.0),
                C::SetMode(RfMode::Forward),
                C::SetMode(RfMode::Load),
            ] {
                assert!(!kind.interlockable(command), "{kind:?} {command:?}");
            }
        }
    }

    /// The table in the Goal 8 document (D92): `(on_lost, blocks)`.
    #[test]
    fn trips_match_the_goal_8_table() {
        let ids = |kind: DeviceKind| -> Vec<(&str, &str)> {
            let id = |c| device_command_id(kind, c).unwrap().as_str();
            kind.trips()
                .iter()
                .flat_map(|t| t.blocks.iter().map(|b| (id(t.command), id(*b))))
                .collect()
        };
        assert_eq!(
            ids(DeviceKind::Valve),
            [("valve.close", "valve.open"), ("valve.open", "valve.close")]
        );
        assert_eq!(
            ids(DeviceKind::TwoPosition),
            [("two_position.return", "two_position.actuate")]
        );
        assert_eq!(ids(DeviceKind::Mfc), [("mfc.set_flow", "mfc.set_flow")]);
        assert_eq!(ids(DeviceKind::TurboPump), [("turbo.stop", "turbo.start")]);
        assert_eq!(ids(DeviceKind::CryoPump), [("cryo.stop", "cryo.start")]);
        assert_eq!(
            ids(DeviceKind::GenevaIndexer),
            [("geneva.stop", "geneva.go")]
        );
        // The user, 2026-12-27; both make it turn.
        assert_eq!(
            ids(DeviceKind::RotationDrive),
            [("drive.stop", "drive.start"), ("drive.stop", "drive.park")]
        );
        assert_eq!(ids(DeviceKind::RfGenerator), [("rf.off", "rf.on")]);
        assert_eq!(
            ids(DeviceKind::TemperatureController),
            [("temp.off", "temp.set")]
        );
        assert_eq!(
            ids(DeviceKind::Contactor),
            [("contactor.off", "contactor.on")]
        );
        assert!(ids(DeviceKind::ThrottleValve).is_empty());
        assert!(ids(DeviceKind::RfMatch).is_empty());
        assert!(ids(DeviceKind::Gauge).is_empty());
    }

    #[test]
    fn a_trip_is_the_kind_s_own_blocks_an_interlockable_command_and_is_never_reset() {
        for kind in DeviceKind::ALL.iter().copied() {
            for t in kind.trips() {
                assert!(kind.accepts(t.command), "{kind:?} {t:?}");
                assert!(!t.blocks.is_empty());
                for blocked in t.blocks {
                    assert!(kind.interlockable(*blocked), "{kind:?} {t:?}");
                }
                assert_ne!(t.command, DeviceCommand::Reset);
                assert_eq!(kind.trip(t.command), Some(*t));
            }
            assert_eq!(kind.trip(DeviceCommand::Reset), None);
        }
        // A flow is sent as zero, whatever value asks for it.
        let flow = DeviceKind::Mfc.trip(DeviceCommand::SetFlow(5.0)).unwrap();
        assert_eq!(flow.command, DeviceCommand::SetFlow(0.0));
        assert_eq!(DeviceKind::Valve.trip(DeviceCommand::Stop), None);
        assert_eq!(DeviceKind::TurboPump.trip(DeviceCommand::Start), None);
    }

    /// Each kind starts where its trip towards rest takes it, and no trip
    /// is done for a device of another kind.
    #[test]
    fn a_trip_is_done_where_it_leads_and_on_the_way_there() {
        use vc_device::ValveStatus;
        let DeviceStatus::Valve(closed) = DeviceStatus::initial(DeviceKind::Valve) else {
            unreachable!()
        };
        let valve = |state| DeviceStatus::Valve(ValveStatus { state, ..closed });
        let close = DeviceKind::Valve.trip(DeviceCommand::Close).unwrap();
        let open = DeviceKind::Valve.trip(DeviceCommand::Open).unwrap();
        for (state, close_done, open_done) in [
            (ValveState::Closed, true, false),
            (ValveState::Closing, true, false),
            (ValveState::Open, false, true),
            (ValveState::Opening, false, true),
            (ValveState::Fault, false, false),
        ] {
            assert_eq!(close.done(&valve(state)), close_done, "{state:?}");
            assert_eq!(open.done(&valve(state)), open_done, "{state:?}");
        }
        for kind in DeviceKind::ALL.iter().copied() {
            let initial = DeviceStatus::initial(kind);
            let done: Vec<_> = kind.trips().iter().filter(|t| t.done(&initial)).collect();
            if !kind.trips().is_empty() {
                assert_eq!(done.len(), 1, "{kind:?}");
            }
            assert!(!close.done(&initial) || kind == DeviceKind::Valve);
        }
    }

    #[test]
    fn a_command_of_another_kind_is_not_interlockable() {
        assert!(!DeviceKind::Valve.interlockable(DeviceCommand::Start));
        assert!(!DeviceKind::TurboPump.interlockable(DeviceCommand::Open));
    }

    #[test]
    fn condition_states_match_the_goal_6_table() {
        let names = |kind: DeviceKind| -> Vec<&str> {
            kind.condition_states().iter().map(|s| s.name()).collect()
        };
        assert_eq!(names(DeviceKind::Valve), ["open", "closed"]);
        assert_eq!(names(DeviceKind::TwoPosition), ["actuated", "rest"]);
        assert_eq!(names(DeviceKind::Mfc), ["idle", "controlling"]);
        assert_eq!(names(DeviceKind::TurboPump), ["stopped", "at_speed"]);
        assert_eq!(names(DeviceKind::RfGenerator), ["off", "on"]);
        assert_eq!(
            names(DeviceKind::ThrottleValve),
            ["open", "closed", "controlling"]
        );
        assert_eq!(
            names(DeviceKind::TemperatureController),
            ["off", "at_temperature"]
        );
        assert_eq!(names(DeviceKind::Contactor), ["off", "on"]);
        assert_eq!(names(DeviceKind::CryoPump), ["off", "cold"]);
        assert_eq!(names(DeviceKind::GenevaIndexer), ["at_position"]);
        assert_eq!(
            names(DeviceKind::RotationDrive),
            ["stopped", "running", "parked"]
        );
        assert_eq!(names(DeviceKind::RfMatch), ["auto", "holding", "ready"]);
        assert!(names(DeviceKind::Gauge).is_empty());
        assert_eq!(
            DeviceKind::Valve.condition_state("closed"),
            Some(ConditionState::Closed)
        );
        assert_eq!(DeviceKind::Valve.condition_state("opening"), None);
        assert_eq!(DeviceKind::Valve.condition_state("at_speed"), None);
    }

    /// Only at rest, and only in that pocket (Goal 21, D205).
    #[test]
    fn a_pocket_is_met_only_at_rest_in_it() {
        let DeviceStatus::GenevaIndexer(s) = DeviceStatus::initial(DeviceKind::GenevaIndexer)
        else {
            unreachable!()
        };
        let at = |state, pocket| {
            DeviceStatus::GenevaIndexer(vc_device::GenevaStatus { state, pocket, ..s })
        };
        assert!(at(GenevaState::AtPosition, Some(3)).at_pocket(3));
        assert!(!at(GenevaState::AtPosition, Some(3)).at_pocket(2));
        assert!(!at(GenevaState::Moving, Some(3)).at_pocket(3));
        assert!(!at(GenevaState::Unknown, None).at_pocket(3));
        assert!(!DeviceStatus::initial(DeviceKind::CryoPump).at_pocket(3));
    }

    #[test]
    fn a_state_holds_only_for_its_own_kind_and_settled_state() {
        use vc_device::ValveStatus;
        let DeviceStatus::Valve(closed) = DeviceStatus::initial(DeviceKind::Valve) else {
            unreachable!()
        };
        let valve = |state| DeviceStatus::Valve(ValveStatus { state, ..closed });
        assert!(ConditionState::Closed.holds(&valve(ValveState::Closed)));
        for state in [
            ValveState::Open,
            ValveState::Opening,
            ValveState::Closing,
            ValveState::Fault,
        ] {
            assert!(!ConditionState::Closed.holds(&valve(state)), "{state:?}");
        }
        assert!(ConditionState::Open.holds(&valve(ValveState::Open)));
        // Another kind's state never holds.
        assert!(!ConditionState::Stopped.holds(&valve(ValveState::Closed)));
        let pump = DeviceStatus::initial(DeviceKind::TurboPump);
        assert!(ConditionState::Stopped.holds(&pump));
        assert!(!ConditionState::Closed.holds(&pump));
        for kind in DeviceKind::ALL.iter().copied() {
            let initial = DeviceStatus::initial(kind);
            let resting = kind.condition_states().first();
            // Each kind starts at rest: closed, rest, idle, stopped, off,
            // auto.
            let at_rest = [
                ConditionState::Closed,
                ConditionState::Rest,
                ConditionState::Idle,
                ConditionState::Stopped,
                ConditionState::Off,
                ConditionState::Auto,
            ];
            let held: Vec<_> = kind
                .condition_states()
                .iter()
                .filter(|s| !s.is_group() && s.holds(&initial))
                .collect();
            if matches!(
                kind,
                DeviceKind::ThrottleValve | DeviceKind::GenevaIndexer | DeviceKind::RotationDrive
            ) {
                // Idle, left to itself, is no state a condition names; an
                // indexer does not know its pocket before its inputs show it,
                // and a drive may still be turning.
                assert!(held.is_empty());
            } else if resting.is_some() {
                assert_eq!(held.len(), 1, "{kind:?}");
                assert!(at_rest.contains(held[0]), "{kind:?}");
            }
        }
    }

    #[test]
    fn a_temperature_holds_only_when_it_is_known() {
        let DeviceStatus::TemperatureController(off) =
            DeviceStatus::initial(DeviceKind::TemperatureController)
        else {
            unreachable!()
        };
        let at = |temperature| {
            DeviceStatus::TemperatureController(vc_device::TemperatureStatus { temperature, ..off })
        };
        let warm = at(Some(60.0));
        assert!(warm.within(None, Some(60.1)) && !warm.within(None, Some(60.0)));
        assert!(warm.within(Some(59.9), None) && !warm.within(Some(60.0), None));
        assert!(warm.within(Some(50.0), Some(70.0)));
        assert!(!at(None).within(None, Some(1e9)) && !at(None).within(Some(-1e9), None));
        // Below zero is a temperature too.
        assert!(at(Some(-20.0)).within(None, Some(-10.0)));
        assert!(!DeviceStatus::initial(DeviceKind::Mfc).within(None, Some(1e9)));
    }

    #[test]
    fn a_pressure_holds_only_on_a_reading_that_says_so() {
        let gauge = |state, pressure| GaugeStatus { state, pressure };
        let ok = |p| gauge(GaugeState::Ok, Some(p));
        assert!(pressure_holds(&ok(0.05), None, Some(0.1)));
        assert!(!pressure_holds(&ok(0.1), None, Some(0.1)), "strictly below");
        assert!(!pressure_holds(&ok(0.5), None, Some(0.1)));
        assert!(pressure_holds(&ok(0.5), Some(0.1), None));
        assert!(pressure_holds(&ok(0.5), Some(0.1), Some(1.0)));
        assert!(!pressure_holds(&ok(2.0), Some(0.1), Some(1.0)));
        assert!(!pressure_holds(&ok(0.01), Some(0.1), Some(1.0)));
        // Invalid fails everything.
        let invalid = gauge(GaugeState::Invalid, None);
        assert!(!pressure_holds(&invalid, None, Some(1e9)));
        assert!(!pressure_holds(&invalid, Some(-1e9), None));
        // Over range (held at max, 1000) fails below, passes above.
        let over = gauge(GaugeState::OverRange, Some(1000.0));
        assert!(!pressure_holds(&over, None, Some(1e9)));
        assert!(pressure_holds(&over, Some(10.0), None));
        // Under range (held at min, 1e-6) passes below, fails above.
        let under = gauge(GaugeState::UnderRange, Some(1e-6));
        assert!(pressure_holds(&under, None, Some(1e-3)));
        assert!(!pressure_holds(&under, Some(1e-9), None));
    }

    #[test]
    fn interlock_bits() {
        let s = InterlockStatus {
            unmet: 0b101,
            overridden: false,
            tripped: 0b10,
            held: 0b100,
        };
        assert!(s.is_unmet(0) && !s.is_unmet(1) && s.is_unmet(2));
        assert!(!s.is_unmet(16));
        assert!(s.is_tripped(1) && !s.is_tripped(2) && !s.is_tripped(16));
        assert!(s.is_held(2) && !s.is_held(1) && !s.is_held(16));
    }

    #[test]
    fn every_command_is_found_by_its_id() {
        for kind in DeviceKind::ALL.iter().copied() {
            for command in kind.commands() {
                let id = device_command_id(kind, *command).unwrap();
                let found = kind.command_with_id(id.as_str()).unwrap();
                assert_eq!(
                    std::mem::discriminant(&found),
                    std::mem::discriminant(command)
                );
            }
        }
        assert_eq!(DeviceKind::Valve.command_with_id("turbo.start"), None);
        assert_eq!(DeviceKind::Valve.command_with_id("valve.nope"), None);
    }
}
