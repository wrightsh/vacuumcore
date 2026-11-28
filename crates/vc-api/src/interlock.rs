//! Which device commands an interlock can block, and which device states
//! an interlock's condition can name (Goal 6, D66).
//!
//! The device file, the gateway, and the cyclic task all read these two
//! lists, so they cannot disagree. A new [`DeviceKind`] fills in both
//! (the add-device skill says how).

use vc_device::{
    GaugeState, GaugeStatus, MfcState, RfState, TurboState, TwoPositionState, ValveState,
};

use crate::{DeviceCommand, DeviceKind, DeviceStatus};

/// Most interlocks one device can have. The cyclic task keeps them in
/// fixed arrays.
pub const MAX_INTERLOCKS: usize = 16;

/// Most conditions one interlock can have.
pub const MAX_CONDITIONS: usize = 8;

/// A settled device state that an interlock's condition can require.
/// Moving states (opening, accelerating, …) and faults cannot be named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConditionState {
    /// Valve.
    Open,
    /// Valve.
    Closed,
    /// Two-position device.
    Actuated,
    /// Two-position device.
    Rest,
    /// MFC with its flow off.
    Idle,
    /// MFC at its setpoint.
    Controlling,
    /// Turbo pump.
    Stopped,
    /// Turbo pump.
    AtSpeed,
    /// RF generator.
    Off,
    /// RF generator.
    On,
}

/// One device's interlocks in a snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InterlockStatus {
    /// Bit `n` is set while interlock `n` (in device-file order) does not
    /// hold.
    pub unmet: u16,
    /// The device's override is on (Goal 6 step 6.4).
    pub overridden: bool,
}

impl InterlockStatus {
    /// Interlock `n` does not hold.
    pub fn is_unmet(self, n: usize) -> bool {
        n < 16 && self.unmet & (1 << n) != 0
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
        }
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

impl DeviceKind {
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
            DeviceKind::TurboPump => matches!(command, C::Start),
            // Set power only stores a setpoint, and the regulation mode
            // changes only while RF is off: RF on is the gate.
            DeviceKind::RfGenerator => matches!(command, C::RfOn),
            DeviceKind::Gauge => false,
        }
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

    const KINDS: [DeviceKind; 6] = [
        DeviceKind::TwoPosition,
        DeviceKind::Valve,
        DeviceKind::Gauge,
        DeviceKind::Mfc,
        DeviceKind::TurboPump,
        DeviceKind::RfGenerator,
    ];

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
        assert!(interlockable_ids(DeviceKind::Gauge).is_empty());
    }

    #[test]
    fn no_reset_stop_or_off_can_be_interlocked() {
        use DeviceCommand as C;
        for kind in KINDS {
            for command in [
                C::Reset,
                C::Stop,
                C::RfOff,
                C::SetPower(1.0),
                C::SetMode(RfMode::Forward),
                C::SetMode(RfMode::Load),
            ] {
                assert!(!kind.interlockable(command), "{kind:?} {command:?}");
            }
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
        assert!(names(DeviceKind::Gauge).is_empty());
        assert_eq!(
            DeviceKind::Valve.condition_state("closed"),
            Some(ConditionState::Closed)
        );
        assert_eq!(DeviceKind::Valve.condition_state("opening"), None);
        assert_eq!(DeviceKind::Valve.condition_state("at_speed"), None);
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
        for kind in KINDS {
            let initial = DeviceStatus::initial(kind);
            let resting = kind.condition_states().first();
            // Each kind starts at rest: closed, rest, idle, stopped, off.
            let at_rest = [
                ConditionState::Closed,
                ConditionState::Rest,
                ConditionState::Idle,
                ConditionState::Stopped,
                ConditionState::Off,
            ];
            let held: Vec<_> = kind
                .condition_states()
                .iter()
                .filter(|s| s.holds(&initial))
                .collect();
            if resting.is_some() {
                assert_eq!(held.len(), 1, "{kind:?}");
                assert!(at_rest.contains(held[0]), "{kind:?}");
            }
        }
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
        };
        assert!(s.is_unmet(0) && !s.is_unmet(1) && s.is_unmet(2));
        assert!(!s.is_unmet(16));
    }

    #[test]
    fn every_command_is_found_by_its_id() {
        for kind in KINDS {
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
