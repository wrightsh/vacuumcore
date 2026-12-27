//! Every device kind, and every state and fault of each, as lists (Goal
//! 16, D167).
//!
//! [`listed!`] writes a list and the `match` that names its entries from
//! one set of lines. The `match` has no wildcard, so a new kind, state, or
//! fault does not compile until it has a line here, and is then in the
//! list too.

use vc_device::{
    ContactorFault, ContactorState, CryoFault, CryoState, DriveFault, DriveState, FaultCause,
    GaugeState, GenevaFault, GenevaState, MfcFault, MfcState, RfFault, RfMatchFault, RfMatchState,
    RfState, TemperatureFault, TemperatureState, ThrottleValveFault, ThrottleValveState,
    TurboFault, TurboState, TwoPositionState, ValveFault, ValveState,
};

use crate::{DeviceKind, DeviceStatus};

/// The names, the values in the same order, and the name of a value. An
/// attribute goes on the values, which are wanted only by the tests for a
/// fault.
macro_rules! listed {
    ($(#[$attr:meta])* $ty:ident, $names:ident, $values:ident, $name:ident:
     $($variant:ident => $text:literal,)+) => {
        const $names: &[&str] = &[$($text),+];
        $(#[$attr])*
        const $values: &[$ty] = &[$($ty::$variant),+];
        const fn $name(value: $ty) -> &'static str {
            match value {
                $($ty::$variant => $text),+
            }
        }
    };
}

// The words of `type` in a device file.
listed! { DeviceKind, KIND_WORDS, KINDS, kind_word:
    TwoPosition => "two_position",
    Valve => "valve",
    Gauge => "gauge",
    Mfc => "mfc",
    TurboPump => "turbo_pump",
    RfGenerator => "rf_generator",
    ThrottleValve => "throttle_valve",
    TemperatureController => "temperature_controller",
    Contactor => "contactor",
    RfMatch => "rf_match",
    CryoPump => "cryo_pump",
    GenevaIndexer => "geneva_indexer",
    RotationDrive => "rotation_drive",
}

// A settled state's name is its `ConditionState`'s; a test compares them.
listed! { TwoPositionState, TWO_POSITION_STATES, TWO_POSITION_STATE_VALUES, two_position_state:
    Rest => "rest",
    Actuating => "actuating",
    Actuated => "actuated",
    Returning => "returning",
    Fault => "fault",
}
listed! { ValveState, VALVE_STATES, VALVE_STATE_VALUES, valve_state:
    Open => "open",
    Closed => "closed",
    Opening => "opening",
    Closing => "closing",
    Fault => "fault",
}
listed! { GaugeState, GAUGE_STATES, GAUGE_STATE_VALUES, gauge_state:
    Ok => "ok",
    UnderRange => "under_range",
    OverRange => "over_range",
    Invalid => "invalid",
}
listed! { MfcState, MFC_STATES, MFC_STATE_VALUES, mfc_state:
    Idle => "idle",
    Settling => "settling",
    Controlling => "controlling",
    Fault => "fault",
}
listed! { TurboState, TURBO_STATES, TURBO_STATE_VALUES, turbo_state:
    Stopped => "stopped",
    Accelerating => "accelerating",
    AtSpeed => "at_speed",
    Decelerating => "decelerating",
    Fault => "fault",
}
listed! { RfState, RF_STATES, RF_STATE_VALUES, rf_state:
    Off => "off",
    Ramping => "ramping",
    On => "on",
    Fault => "fault",
}
listed! { ThrottleValveState, THROTTLE_VALVE_STATES, THROTTLE_VALVE_STATE_VALUES,
          throttle_valve_state:
    Idle => "idle",
    Opening => "opening",
    Open => "open",
    Closing => "closing",
    Closed => "closed",
    Settling => "settling",
    Controlling => "controlling",
    Fault => "fault",
}

listed! { TemperatureState, TEMPERATURE_STATES, TEMPERATURE_STATE_VALUES, temperature_state:
    Off => "off",
    Settling => "settling",
    AtTemperature => "at_temperature",
    Fault => "fault",
}

listed! { ContactorState, CONTACTOR_STATES, CONTACTOR_STATE_VALUES, contactor_state:
    Off => "off",
    SwitchingOn => "switching_on",
    On => "on",
    SwitchingOff => "switching_off",
    Fault => "fault",
}

listed! { RfMatchState, RF_MATCH_STATES, RF_MATCH_STATE_VALUES, rf_match_state:
    Auto => "auto",
    Moving => "moving",
    Holding => "holding",
    Fault => "fault",
}

listed! { DriveState, DRIVE_STATES, DRIVE_STATE_VALUES, drive_state:
    Stopped => "stopped",
    Starting => "starting",
    Running => "running",
    Stopping => "stopping",
    Parking => "parking",
    Parked => "parked",
    Fault => "fault",
}
listed! { GenevaState, GENEVA_STATES, GENEVA_STATE_VALUES, geneva_state:
    Unknown => "unknown",
    Moving => "moving",
    AtPosition => "at_position",
    Fault => "fault",
}
listed! { CryoState, CRYO_STATES, CRYO_STATE_VALUES, cryo_state:
    Off => "off",
    Cooling => "cooling",
    Cold => "cold",
    Fault => "fault",
}

listed! { #[cfg(test)] FaultCause, TWO_POSITION_FAULTS, TWO_POSITION_FAULT_VALUES, two_position_fault:
    ActuateTimeout => "actuate_timeout",
    ReturnTimeout => "return_timeout",
    BothInputs => "both_inputs",
    PositionLost => "position_lost",
    IoInvalid => "io_invalid",
}
listed! { #[cfg(test)] ValveFault, VALVE_FAULTS, VALVE_FAULT_VALUES, valve_fault:
    OpenTimeout => "open_timeout",
    CloseTimeout => "close_timeout",
    BothInputs => "both_inputs",
    PositionLost => "position_lost",
    IoInvalid => "io_invalid",
}
listed! { #[cfg(test)] MfcFault, MFC_FAULTS, MFC_FAULT_VALUES, mfc_fault:
    SettleTimeout => "settle_timeout",
    Deviation => "deviation",
    IoInvalid => "io_invalid",
}
listed! { #[cfg(test)] TurboFault, TURBO_FAULTS, TURBO_FAULT_VALUES, turbo_fault:
    AccelTimeout => "accel_timeout",
    SpeedLost => "speed_lost",
    InputConflict => "input_conflict",
    IoInvalid => "io_invalid",
}
listed! { #[cfg(test)] RfFault, RF_FAULTS, RF_FAULT_VALUES, rf_fault:
    RampTimeout => "ramp_timeout",
    PowerDeviation => "power_deviation",
    ReflectedHigh => "reflected_high",
    Overtemp => "overtemp",
    NotReady => "not_ready",
    RfLost => "rf_lost",
    IoInvalid => "io_invalid",
}
listed! { #[cfg(test)] ThrottleValveFault, THROTTLE_VALVE_FAULTS, THROTTLE_VALVE_FAULT_VALUES,
          throttle_valve_fault:
    TravelTimeout => "travel_timeout",
    SettleTimeout => "settle_timeout",
    Deviation => "deviation",
    BothLimits => "both_limits",
    IoInvalid => "io_invalid",
}
listed! { #[cfg(test)] TemperatureFault, TEMPERATURE_FAULTS, TEMPERATURE_FAULT_VALUES,
          temperature_fault:
    SettleTimeout => "settle_timeout",
    Deviation => "deviation",
    Alarm => "alarm",
    IoInvalid => "io_invalid",
}
listed! { #[cfg(test)] ContactorFault, CONTACTOR_FAULTS, CONTACTOR_FAULT_VALUES, contactor_fault:
    OnTimeout => "on_timeout",
    OffTimeout => "off_timeout",
    ContactLost => "contact_lost",
    IoInvalid => "io_invalid",
}
listed! { #[cfg(test)] RfMatchFault, RF_MATCH_FAULTS, RF_MATCH_FAULT_VALUES, rf_match_fault:
    MoveTimeout => "move_timeout",
    PositionLost => "position_lost",
    MatchFailed => "match_failed",
    IoInvalid => "io_invalid",
}
listed! { #[cfg(test)] DriveFault, DRIVE_FAULTS, DRIVE_FAULT_VALUES, drive_fault:
    StartTimeout => "start_timeout",
    Stalled => "stalled",
    TurnsWhenStopped => "turns_when_stopped",
    IoInvalid => "io_invalid",
}
listed! { #[cfg(test)] GenevaFault, GENEVA_FAULTS, GENEVA_FAULT_VALUES, geneva_fault:
    MoveTimeout => "move_timeout",
    WrongPosition => "wrong_position",
    NoPosition => "no_position",
    Overran => "overran",
    PositionLost => "position_lost",
    IoInvalid => "io_invalid",
}
listed! { #[cfg(test)] CryoFault, CRYO_FAULTS, CRYO_FAULT_VALUES, cryo_fault:
    CooldownTimeout => "cooldown_timeout",
    Warm => "warm",
    CompressorLost => "compressor_lost",
    IoInvalid => "io_invalid",
}

impl DeviceKind {
    /// Every kind, in the order they are declared.
    pub const ALL: &'static [DeviceKind] = KINDS;

    /// The kind's word in a device file, such as `turbo_pump`. Not the
    /// word in its command ids, which is
    /// [`CommandSpec::kind_name`](crate::CommandSpec::kind_name).
    pub const fn word(self) -> &'static str {
        kind_word(self)
    }

    /// The kind a device file's `type` names.
    pub fn from_word(word: &str) -> Option<Self> {
        named(KIND_WORDS, KINDS, word)
    }

    /// The name of every state of this kind, moving ones and Fault
    /// included.
    pub fn states(self) -> &'static [&'static str] {
        match self {
            DeviceKind::TwoPosition => TWO_POSITION_STATES,
            DeviceKind::Valve => VALVE_STATES,
            DeviceKind::Gauge => GAUGE_STATES,
            DeviceKind::Mfc => MFC_STATES,
            DeviceKind::TurboPump => TURBO_STATES,
            DeviceKind::RfGenerator => RF_STATES,
            DeviceKind::ThrottleValve => THROTTLE_VALVE_STATES,
            DeviceKind::TemperatureController => TEMPERATURE_STATES,
            DeviceKind::Contactor => CONTACTOR_STATES,
            DeviceKind::RfMatch => RF_MATCH_STATES,
            DeviceKind::CryoPump => CRYO_STATES,
            DeviceKind::GenevaIndexer => GENEVA_STATES,
            DeviceKind::RotationDrive => DRIVE_STATES,
        }
    }

    /// `state` is settled: a condition can require it.
    pub fn is_settled(self, state: &str) -> bool {
        self.condition_state(state).is_some()
    }

    /// The name of every fault of this kind. Empty for a gauge, whose
    /// invalid reading is a state and not a latched fault.
    pub fn faults(self) -> &'static [&'static str] {
        match self {
            DeviceKind::TwoPosition => TWO_POSITION_FAULTS,
            DeviceKind::Valve => VALVE_FAULTS,
            DeviceKind::Gauge => &[],
            DeviceKind::Mfc => MFC_FAULTS,
            DeviceKind::TurboPump => TURBO_FAULTS,
            DeviceKind::RfGenerator => RF_FAULTS,
            DeviceKind::ThrottleValve => THROTTLE_VALVE_FAULTS,
            DeviceKind::TemperatureController => TEMPERATURE_FAULTS,
            DeviceKind::Contactor => CONTACTOR_FAULTS,
            DeviceKind::RfMatch => RF_MATCH_FAULTS,
            DeviceKind::CryoPump => CRYO_FAULTS,
            DeviceKind::GenevaIndexer => GENEVA_FAULTS,
            DeviceKind::RotationDrive => DRIVE_FAULTS,
        }
    }
}

/// The value called `name`, from a list and its names.
fn named<T: Copy>(names: &[&str], values: &[T], name: &str) -> Option<T> {
    let n = names.iter().position(|n| *n == name)?;
    values.get(n).copied()
}

impl DeviceStatus {
    pub fn kind(&self) -> DeviceKind {
        match self {
            DeviceStatus::TwoPosition(_) => DeviceKind::TwoPosition,
            DeviceStatus::Valve(_) => DeviceKind::Valve,
            DeviceStatus::Gauge(_) => DeviceKind::Gauge,
            DeviceStatus::Mfc(_) => DeviceKind::Mfc,
            DeviceStatus::TurboPump(_) => DeviceKind::TurboPump,
            DeviceStatus::RfGenerator(_) => DeviceKind::RfGenerator,
            DeviceStatus::ThrottleValve(_) => DeviceKind::ThrottleValve,
            DeviceStatus::TemperatureController(_) => DeviceKind::TemperatureController,
            DeviceStatus::Contactor(_) => DeviceKind::Contactor,
            DeviceStatus::RfMatch(_) => DeviceKind::RfMatch,
            DeviceStatus::CryoPump(_) => DeviceKind::CryoPump,
            DeviceStatus::GenevaIndexer(_) => DeviceKind::GenevaIndexer,
            DeviceStatus::RotationDrive(_) => DeviceKind::RotationDrive,
        }
    }

    /// The name of its state, one of [`DeviceKind::states`].
    pub fn state_name(&self) -> &'static str {
        match self {
            DeviceStatus::TwoPosition(s) => two_position_state(s.state),
            DeviceStatus::Valve(s) => valve_state(s.state),
            DeviceStatus::Gauge(s) => gauge_state(s.state),
            DeviceStatus::Mfc(s) => mfc_state(s.state),
            DeviceStatus::TurboPump(s) => turbo_state(s.state),
            DeviceStatus::RfGenerator(s) => rf_state(s.state),
            DeviceStatus::ThrottleValve(s) => throttle_valve_state(s.state),
            DeviceStatus::TemperatureController(s) => temperature_state(s.state),
            DeviceStatus::Contactor(s) => contactor_state(s.state),
            DeviceStatus::RfMatch(s) => rf_match_state(s.state),
            DeviceStatus::CryoPump(s) => cryo_state(s.state),
            DeviceStatus::GenevaIndexer(s) => geneva_state(s.state),
            DeviceStatus::RotationDrive(s) => drive_state(s.state),
        }
    }

    /// The name of its fault, one of [`DeviceKind::faults`], when it is in
    /// one.
    pub fn fault_name(&self) -> Option<&'static str> {
        match self {
            DeviceStatus::TwoPosition(s) => s.fault.map(two_position_fault),
            DeviceStatus::Valve(s) => s.fault.map(valve_fault),
            DeviceStatus::Gauge(_) => None,
            DeviceStatus::Mfc(s) => s.fault.map(mfc_fault),
            DeviceStatus::TurboPump(s) => s.fault.map(turbo_fault),
            DeviceStatus::RfGenerator(s) => s.fault.map(rf_fault),
            DeviceStatus::ThrottleValve(s) => s.fault.map(throttle_valve_fault),
            DeviceStatus::TemperatureController(s) => s.fault.map(temperature_fault),
            DeviceStatus::Contactor(s) => s.fault.map(contactor_fault),
            DeviceStatus::RfMatch(s) => s.fault.map(rf_match_fault),
            DeviceStatus::CryoPump(s) => s.fault.map(cryo_fault),
            DeviceStatus::GenevaIndexer(s) => s.fault.map(geneva_fault),
            DeviceStatus::RotationDrive(s) => s.fault.map(drive_fault),
        }
    }

    /// [`initial`](Self::initial) with its state set to the one called
    /// `state`: what to ask [`refusal`](Self::refusal) or a condition
    /// about. Only the state is set; the fault and the values are not made
    /// up to match.
    pub fn in_state(kind: DeviceKind, state: &str) -> Option<Self> {
        let mut status = DeviceStatus::initial(kind);
        match &mut status {
            DeviceStatus::TwoPosition(s) => {
                s.state = named(TWO_POSITION_STATES, TWO_POSITION_STATE_VALUES, state)?;
            }
            DeviceStatus::Valve(s) => s.state = named(VALVE_STATES, VALVE_STATE_VALUES, state)?,
            DeviceStatus::Gauge(s) => s.state = named(GAUGE_STATES, GAUGE_STATE_VALUES, state)?,
            DeviceStatus::Mfc(s) => s.state = named(MFC_STATES, MFC_STATE_VALUES, state)?,
            DeviceStatus::TurboPump(s) => s.state = named(TURBO_STATES, TURBO_STATE_VALUES, state)?,
            DeviceStatus::RfGenerator(s) => s.state = named(RF_STATES, RF_STATE_VALUES, state)?,
            DeviceStatus::ThrottleValve(s) => {
                s.state = named(THROTTLE_VALVE_STATES, THROTTLE_VALVE_STATE_VALUES, state)?;
            }
            DeviceStatus::TemperatureController(s) => {
                s.state = named(TEMPERATURE_STATES, TEMPERATURE_STATE_VALUES, state)?;
            }
            DeviceStatus::Contactor(s) => {
                s.state = named(CONTACTOR_STATES, CONTACTOR_STATE_VALUES, state)?;
            }
            DeviceStatus::RfMatch(s) => {
                s.state = named(RF_MATCH_STATES, RF_MATCH_STATE_VALUES, state)?;
            }
            DeviceStatus::CryoPump(s) => s.state = named(CRYO_STATES, CRYO_STATE_VALUES, state)?,
            DeviceStatus::RotationDrive(s) => {
                s.state = named(DRIVE_STATES, DRIVE_STATE_VALUES, state)?;
            }
            DeviceStatus::GenevaIndexer(s) => {
                s.state = named(GENEVA_STATES, GENEVA_STATE_VALUES, state)?;
            }
        }
        Some(status)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::fmt::Debug;

    use super::*;

    /// `AtSpeed` to `at_speed`.
    fn snake(value: impl Debug) -> String {
        let mut out = String::new();
        for c in format!("{value:?}").chars() {
            if c.is_uppercase() && !out.is_empty() {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        }
        out
    }

    fn unique(names: &[&str]) -> bool {
        names.iter().collect::<HashSet<_>>().len() == names.len()
    }

    #[test]
    fn kinds_and_their_words() {
        assert_eq!(DeviceKind::ALL.len(), 13);
        assert!(unique(KIND_WORDS));
        for kind in DeviceKind::ALL.iter().copied() {
            assert_eq!(DeviceKind::from_word(kind.word()), Some(kind));
            assert_eq!(kind.word(), snake(kind));
            assert_eq!(DeviceStatus::initial(kind).kind(), kind);
        }
        assert_eq!(DeviceKind::from_word("pump"), None);
    }

    #[test]
    fn every_state_can_be_asked_for_and_gives_its_name_back() {
        for kind in DeviceKind::ALL.iter().copied() {
            assert!(unique(kind.states()), "{kind:?}");
            for state in kind.states() {
                let status = DeviceStatus::in_state(kind, state).unwrap();
                assert_eq!(status.state_name(), *state, "{kind:?}");
            }
            assert_eq!(DeviceStatus::in_state(kind, "nowhere"), None);
        }
    }

    /// A settled state is exactly one a condition can require, and the
    /// condition of its name holds in it and in no other state. A word that
    /// stands for several states is no state, and holds in settled ones only.
    #[test]
    fn settled_states_are_the_condition_states() {
        for kind in DeviceKind::ALL.iter().copied() {
            for condition in kind.condition_states() {
                if condition.is_group() {
                    assert!(!kind.states().contains(&condition.name()), "{condition:?}");
                    let holds: Vec<_> = kind
                        .states()
                        .iter()
                        .filter(|s| condition.holds(&DeviceStatus::in_state(kind, s).unwrap()))
                        .collect();
                    assert!(holds.len() > 1, "{kind:?} {condition:?}");
                    assert!(holds.iter().all(|s| kind.is_settled(s)), "{holds:?}");
                    continue;
                }
                assert!(kind.states().contains(&condition.name()), "{condition:?}");
                for state in kind.states() {
                    let status = DeviceStatus::in_state(kind, state).unwrap();
                    assert_eq!(
                        condition.holds(&status),
                        condition.name() == *state,
                        "{kind:?} {condition:?} {state}"
                    );
                }
            }
            let settled = kind.states().iter().filter(|s| kind.is_settled(s)).count();
            let conditions = kind.condition_states().iter();
            let named = conditions.filter(|c| !c.is_group()).count();
            assert_eq!(settled, named, "{kind:?}");
            assert!(!kind.is_settled("fault"));
        }
    }

    /// Each fault's name, through a status in that fault.
    #[test]
    fn faults_give_their_names() {
        fn check<T: Copy + Debug>(
            kind: DeviceKind,
            values: &[T],
            with: impl Fn(T) -> DeviceStatus,
        ) {
            assert!(unique(kind.faults()), "{kind:?}");
            assert_eq!(values.len(), kind.faults().len(), "{kind:?}");
            for (value, name) in values.iter().zip(kind.faults()) {
                let status = with(*value);
                assert_eq!(status.fault_name(), Some(*name));
                assert_eq!(*name, snake(value));
                assert!(status.is_fault());
            }
        }
        macro_rules! check {
            ($kind:ident, $values:ident) => {
                check(DeviceKind::$kind, $values, |fault| {
                    let mut status = DeviceStatus::initial(DeviceKind::$kind);
                    if let DeviceStatus::$kind(s) = &mut status {
                        s.fault = Some(fault);
                    }
                    status
                });
            };
        }
        check!(TwoPosition, TWO_POSITION_FAULT_VALUES);
        check!(Valve, VALVE_FAULT_VALUES);
        check!(Mfc, MFC_FAULT_VALUES);
        check!(TurboPump, TURBO_FAULT_VALUES);
        check!(RfGenerator, RF_FAULT_VALUES);
        check!(ThrottleValve, THROTTLE_VALVE_FAULT_VALUES);
        check!(TemperatureController, TEMPERATURE_FAULT_VALUES);
        check!(Contactor, CONTACTOR_FAULT_VALUES);
        check!(RfMatch, RF_MATCH_FAULT_VALUES);
        check!(CryoPump, CRYO_FAULT_VALUES);
        check!(GenevaIndexer, GENEVA_FAULT_VALUES);
        check!(RotationDrive, DRIVE_FAULT_VALUES);
        for kind in DeviceKind::ALL.iter().copied() {
            assert_eq!(DeviceStatus::initial(kind).fault_name(), None);
            // Fault is a state of exactly the kinds that have faults.
            assert_eq!(kind.faults().is_empty(), !kind.states().contains(&"fault"));
        }
    }
}
