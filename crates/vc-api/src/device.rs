use vc_device::{
    GaugeState, GaugeStatus, TwoPositionCommand, TwoPositionStatus, ValveCommand, ValveStatus,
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
}

/// What a client may ask of a device. Each kind accepts some of these; see
/// [`DeviceKind::accepts`]. Goal 4 adds commands for the other device types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceCommand {
    Actuate,
    Return,
    Open,
    Close,
    Reset,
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
        }
    }

    pub fn accepts(self, command: DeviceCommand) -> bool {
        self.commands().contains(&command)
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
}

/// A named group of devices. It has no behaviour until Goal 5.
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
}

impl DeviceStatus {
    /// The device is in `Fault`.
    pub fn is_fault(&self) -> bool {
        match self {
            DeviceStatus::TwoPosition(s) => s.fault.is_some(),
            DeviceStatus::Valve(s) => s.fault.is_some(),
            // Invalid or out of range is a reading, not a latched fault.
            DeviceStatus::Gauge(_) => false,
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
                    DeviceCommand::Open | DeviceCommand::Close => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command)
            }
            DeviceStatus::Valve(s) => {
                let command = match command {
                    DeviceCommand::Open => ValveCommand::Open,
                    DeviceCommand::Close => ValveCommand::Close,
                    DeviceCommand::Reset => ValveCommand::Reset,
                    DeviceCommand::Actuate | DeviceCommand::Return => return Some(NOT_THIS_KIND),
                };
                s.state.refusal(command)
            }
            DeviceStatus::Gauge(_) => Some(NOT_THIS_KIND),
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
}
