//! A device's readings (Goal 10, D112): the numbers it has in its
//! engineering unit, for the run screen's variable table. Each kind lists
//! its readings here as data, beside its commands and condition states,
//! so the run screen names no kind.
//!
//! Every reading of a device is in the device's unit
//! ([`DeviceDescription::unit`](crate::DeviceDescription)): an MFC's
//! setpoint and flow in its flow unit, a generator's powers in watts, a
//! gauge's pressure in its pressure unit. A reading is a number; a state,
//! such as a turbo at speed, is not one.

use crate::{DeviceId, DeviceKind, DeviceStatus, IoDescription};

/// One reading. Its name is the last part of a variable's name,
/// `system.device.reading`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reading {
    /// A gauge's pressure.
    Pressure,
    /// What a device is told: an MFC's flow, a generator's power.
    Setpoint,
    /// What an MFC measures.
    Flow,
    /// A generator's forward power.
    Forward,
    /// A generator's reflected power.
    Reflected,
    /// A throttle valve's position, in % open: not in its device's unit
    /// ([`Reading::unit`]).
    Position,
    /// What a temperature controller measures.
    Temperature,
    /// The power a temperature controller gives its heater, in %: not in
    /// its device's unit.
    Power,
}

impl Reading {
    pub const ALL: [Reading; 8] = [
        Reading::Pressure,
        Reading::Setpoint,
        Reading::Flow,
        Reading::Forward,
        Reading::Reflected,
        Reading::Position,
        Reading::Temperature,
        Reading::Power,
    ];

    /// The name in a variable's name.
    pub fn name(self) -> &'static str {
        match self {
            Reading::Pressure => "pressure",
            Reading::Setpoint => "setpoint",
            Reading::Flow => "flow",
            Reading::Forward => "forward",
            Reading::Reflected => "reflected",
            Reading::Position => "position",
            Reading::Temperature => "temperature",
            Reading::Power => "power",
        }
    }

    /// The name a person reads in a list.
    pub fn title(self) -> &'static str {
        match self {
            Reading::Pressure => "Pressure",
            Reading::Setpoint => "Setpoint",
            Reading::Flow => "Flow",
            Reading::Forward => "Forward power",
            Reading::Reflected => "Reflected power",
            Reading::Position => "Position",
            Reading::Temperature => "Temperature",
            Reading::Power => "Heating power",
        }
    }

    /// The reading's own unit, for one not in its device's: a valve's
    /// position or a heater's power in %. `None` for every other reading.
    pub fn unit(self) -> Option<&'static str> {
        match self {
            Reading::Position | Reading::Power => Some("%"),
            _ => None,
        }
    }

    /// What a device is told rather than what it measures: listed first
    /// for a table's Setpoint column, last for its Readback.
    pub fn is_setpoint(self) -> bool {
        self == Reading::Setpoint
    }

    pub fn of_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == name)
    }
}

impl DeviceKind {
    /// The readings a device of this kind has, setpoints first.
    pub fn readings(self) -> &'static [Reading] {
        match self {
            DeviceKind::Gauge => &[Reading::Pressure],
            DeviceKind::Mfc => &[Reading::Setpoint, Reading::Flow],
            DeviceKind::RfGenerator => &[Reading::Setpoint, Reading::Forward, Reading::Reflected],
            DeviceKind::ThrottleValve => &[Reading::Setpoint, Reading::Pressure, Reading::Position],
            DeviceKind::TemperatureController => {
                &[Reading::Setpoint, Reading::Temperature, Reading::Power]
            }
            DeviceKind::TwoPosition
            | DeviceKind::Valve
            | DeviceKind::TurboPump
            | DeviceKind::Contactor => &[],
        }
    }
}

impl DeviceStatus {
    /// Reading `reading` now, in the device's unit. `None` when the device
    /// has no such reading, or has no valid value for it now (a gauge out
    /// of range, a flow with no input).
    pub fn reading(&self, reading: Reading) -> Option<f32> {
        match (self, reading) {
            (DeviceStatus::Gauge(s), Reading::Pressure) => s.pressure,
            (DeviceStatus::Mfc(s), Reading::Setpoint) => Some(s.setpoint),
            (DeviceStatus::Mfc(s), Reading::Flow) => s.flow,
            (DeviceStatus::RfGenerator(s), Reading::Setpoint) => Some(s.setpoint),
            (DeviceStatus::RfGenerator(s), Reading::Forward) => s.forward,
            (DeviceStatus::RfGenerator(s), Reading::Reflected) => s.reflected,
            (DeviceStatus::ThrottleValve(s), Reading::Setpoint) => s.setpoint,
            (DeviceStatus::ThrottleValve(s), Reading::Pressure) => s.pressure,
            (DeviceStatus::ThrottleValve(s), Reading::Position) => s.position,
            (DeviceStatus::TemperatureController(s), Reading::Setpoint) => s.setpoint,
            (DeviceStatus::TemperatureController(s), Reading::Temperature) => s.temperature,
            (DeviceStatus::TemperatureController(s), Reading::Power) => s.power,
            _ => None,
        }
    }
}

/// One reading of one device, as a client lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    /// `system.device.reading`, as the run screen file names it.
    pub name: String,
    pub device: DeviceId,
    pub reading: Reading,
}

impl IoDescription {
    /// Every reading of every device, in device-file order and each
    /// kind's order.
    pub fn variables(&self) -> Vec<Variable> {
        self.devices
            .iter()
            .enumerate()
            .filter_map(|(n, d)| Some((DeviceId(u16::try_from(n).ok()?), d)))
            .flat_map(|(id, d)| {
                d.kind.readings().iter().map(move |r| Variable {
                    name: format!("{}.{}", d.name, r.name()),
                    device: id,
                    reading: *r,
                })
            })
            .collect()
    }

    /// The device and reading a variable's name names, if the tool has
    /// it.
    pub fn variable(&self, name: &str) -> Option<(DeviceId, Reading)> {
        let (device, reading) = name.rsplit_once('.')?;
        let reading = Reading::of_name(reading)?;
        let n = self.devices.iter().position(|d| d.name == device)?;
        let d = &self.devices[n];
        d.kind
            .readings()
            .contains(&reading)
            .then_some((DeviceId(u16::try_from(n).ok()?), reading))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reading_belongs_to_a_kind_and_names_are_unique() {
        for r in Reading::ALL {
            assert!(
                DeviceKind::ALL.iter().any(|k| k.readings().contains(&r)),
                "{} is no kind's",
                r.name()
            );
            assert_eq!(Reading::of_name(r.name()), Some(r));
            assert!(!r.name().contains('.'), "a name has no dot");
        }
        for k in DeviceKind::ALL.iter().copied() {
            let readings = k.readings();
            for (n, r) in readings.iter().enumerate() {
                assert!(!readings[..n].contains(r), "{k:?} lists {r:?} twice");
            }
            // Setpoints first.
            let first_measured = readings.iter().position(|r| !r.is_setpoint());
            if let Some(m) = first_measured {
                assert!(readings[m..].iter().all(|r| !r.is_setpoint()), "{k:?}");
            }
        }
    }

    /// The kinds the user named at step 10.1 (D112).
    #[test]
    fn the_readings_of_each_kind_match_the_goal_10_design() {
        let names = |k: DeviceKind| k.readings().iter().map(|r| r.name()).collect::<Vec<_>>();
        assert_eq!(names(DeviceKind::Gauge), ["pressure"]);
        assert_eq!(names(DeviceKind::Mfc), ["setpoint", "flow"]);
        assert_eq!(
            names(DeviceKind::RfGenerator),
            ["setpoint", "forward", "reflected"]
        );
        // Goal 11 (D124).
        assert_eq!(
            names(DeviceKind::ThrottleValve),
            ["setpoint", "pressure", "position"]
        );
        // Goal 17 (D181).
        assert_eq!(
            names(DeviceKind::TemperatureController),
            ["setpoint", "temperature", "power"]
        );
        for k in [
            DeviceKind::TwoPosition,
            DeviceKind::Valve,
            DeviceKind::TurboPump,
            DeviceKind::Contactor,
        ] {
            assert!(names(k).is_empty(), "{k:?} has no number");
        }
    }
}
