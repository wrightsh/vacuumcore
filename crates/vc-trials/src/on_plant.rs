//! A condition on a device, asked of the plant (D223): the one table from
//! what a definition or a rest says to the true value that answers it.

use vc_api::behavior::{Condition, Owner, Value};
use vc_api::{ConditionState as S, DeviceId, Snapshot};
use vc_config::{DeviceSpec, ResolvedDevices};
use vc_device::{Normally, PressureUnit};
use vc_sim::{PartKind, PlantSnapshot};

use crate::actual::At;
use crate::{Actuals, Bench};

/// Less forward power than a reading could show, in W: none. A lag never
/// quite reaches 0.
const NO_POWER: f64 = 1.0;
/// Less gas than a reading could show, in sccm: none.
const NO_GAS: f64 = 0.1;
/// How near its end a throttle valve is at it, in %.
const AT_END: f64 = 0.1;

/// What answers a condition: a true value, and what it has to be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlantTest {
    at: At,
    holds: Holds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Holds {
    AtLeast(f64),
    AtMost(f64),
    /// Above the one and below the other, either of which may be left out.
    Within {
        above: Option<f64>,
        below: Option<f64>,
    },
}

impl PlantTest {
    pub fn holds(&self, plant: &PlantSnapshot) -> bool {
        let v = self.at.of(plant);
        match self.holds {
            Holds::AtLeast(least) => v >= least,
            Holds::AtMost(most) => v <= most,
            Holds::Within { above, below } => {
                above.is_none_or(|a| v > a) && below.is_none_or(|b| v < b)
            }
        }
    }
}

/// How a condition of a definition or a rest is asked of the plant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OnPlant {
    Test(PlantTest),
    /// Of the tool: the system says that state, and the state's own
    /// definition holds on the plant (row 28).
    State,
    /// No true value answers it.
    ReadingOnly,
}

impl Bench {
    /// `condition` of `owner`'s file. A limit that is a setting is the
    /// setting's value.
    pub fn on_plant(&self, owner: Owner, condition: &Condition) -> OnPlant {
        let devices = &self.devices;
        let limit = |v: Option<Value>| self.limit(owner, v);
        let test = match *condition {
            Condition::State { device, state } => {
                self.actuals
                    .state_on_plant(devices, usize::from(device.0), state)
            }
            Condition::Threshold {
                device,
                above,
                below,
            } => self.actuals.threshold_on_plant(
                devices,
                usize::from(device.0),
                limit(above),
                limit(below),
            ),
            Condition::Position { device, position } => self
                .actuals
                .pocket_on_plant(usize::from(device.0), position),
            Condition::SystemState { .. } => return OnPlant::State,
            Condition::Signal { .. } | Condition::Param { .. } => None,
        };
        test.map_or(OnPlant::ReadingOnly, OnPlant::Test)
    }

    /// `condition` of `owner`'s file, by what the tool reads: as the task asks
    /// it in a tree.
    pub fn by_reading(&self, owner: Owner, condition: &Condition, now: &Snapshot) -> bool {
        // As the task has them.
        let limit = |v: Option<Value>| self.limit(owner, v).map(|v| v as f32);
        let status = |device: DeviceId| now.devices.get(usize::from(device.0));
        match *condition {
            Condition::State { device, state } => status(device).is_some_and(|s| state.holds(s)),
            Condition::Threshold {
                device,
                above,
                below,
            } => status(device).is_some_and(|s| s.within(limit(above), limit(below))),
            Condition::Position { device, position } => {
                status(device).is_some_and(|s| s.at_pocket(position))
            }
            Condition::Signal { signal, on } => {
                let n = usize::from(signal.0);
                now.valid.get(n) == Some(&true) && now.raw.get(n) == Some(&i32::from(on))
            }
            Condition::SystemState { system, state } => {
                let mut owners = self.behaviors.owners.iter().zip(&now.owners);
                owners.any(|(o, s)| o.owner == Owner::System(system) && s.state == Some(state))
            }
            // Refused in a definition and a rest.
            Condition::Param { .. } => false,
        }
    }

    fn limit(&self, owner: Owner, value: Option<Value>) -> Option<f64> {
        let place = self.behaviors.owners.iter().position(|o| o.owner == owner);
        match value? {
            Value::Fixed(v) => Some(f64::from(v)),
            Value::Setting(s) => Some(self.setting(place?, s)),
            // Refused in a definition and a rest.
            Value::Param(_) => None,
        }
    }
}

/// `None` in all of these: no true value answers it, and it is judged by the
/// tool's reading only.
impl Actuals {
    /// The device is in `state`. A new device kind does not compile until it
    /// has its line here.
    pub fn state_on_plant(
        &self,
        devices: &ResolvedDevices,
        device: usize,
        state: S,
    ) -> Option<PlantTest> {
        let is = |name: &str, holds: Holds| {
            let at = self.named(device, name)?.at;
            Some(PlantTest { at, holds })
        };
        let there = Holds::AtLeast(1.0);
        let none = Holds::AtMost(0.0);
        let below = |b: f64| Holds::Within {
            above: None,
            below: Some(b),
        };
        match &devices.devices.get(device)?.spec {
            DeviceSpec::Valve { config, .. } => {
                // Its part's position is how far its output has moved it. The
                // simulator opens a chamber's valve with its output, always.
                let part = self.named(device, "position")?.part;
                let opens = part == PartKind::Valve || config.normally == Normally::Closed;
                match state {
                    S::Open => is("position", if opens { there } else { none }),
                    S::Closed => is("position", if opens { none } else { there }),
                    _ => None,
                }
            }
            DeviceSpec::TwoPosition { .. } => match state {
                S::Actuated => is("position", there),
                S::Rest => is("position", none),
                _ => None,
            },
            DeviceSpec::Contactor { .. } => match state {
                S::On => is("position", there),
                S::Off => is("position", none),
                _ => None,
            },
            DeviceSpec::TurboPump { .. } => match state {
                S::AtSpeed => is("speed", there),
                S::Stopped => is("speed", none),
                _ => None,
            },
            DeviceSpec::RfGenerator { .. } => match state {
                S::On => is("forward", Holds::AtLeast(NO_POWER)),
                S::Off => is("forward", below(NO_POWER)),
                _ => None,
            },
            DeviceSpec::Mfc { .. } => match state {
                S::Idle => is("entering", below(NO_GAS)),
                _ => None,
            },
            DeviceSpec::ThrottleValve { .. } => match state {
                S::Open => is("position", Holds::AtLeast(100.0 - AT_END)),
                S::Closed => is("position", Holds::AtMost(AT_END)),
                _ => None,
            },
            DeviceSpec::CryoPump { config, .. } => match state {
                S::Cold => is("temperature", Holds::AtMost(config.cold_below.into())),
                _ => None,
            },
            DeviceSpec::RotationDrive { .. } => match state {
                S::Running => is(
                    "speed",
                    Holds::Within {
                        above: Some(0.0),
                        below: None,
                    },
                ),
                S::Stopped => is("speed", none),
                _ => None,
            },
            // Its thresholds are its conditions.
            DeviceSpec::Gauge { .. } => None,
            // Off is what it was told, and at temperature is by its set
            // point; which pocket is asked by the pocket; and a match's
            // states are its control's.
            DeviceSpec::TemperatureController { .. }
            | DeviceSpec::GenevaIndexer { .. }
            | DeviceSpec::RfMatch { .. } => None,
        }
    }

    /// What the device measures is above `above` and below `below`, in the
    /// device's own unit.
    pub fn threshold_on_plant(
        &self,
        devices: &ResolvedDevices,
        device: usize,
        above: Option<f64>,
        below: Option<f64>,
    ) -> Option<PlantTest> {
        let (name, unit) = match &devices.devices.get(device)?.spec {
            DeviceSpec::Gauge { unit, .. } => ("pressure", torr(*unit)),
            DeviceSpec::TemperatureController { .. } | DeviceSpec::CryoPump { .. } => {
                ("temperature", 1.0)
            }
            _ => return None,
        };
        Some(PlantTest {
            at: self.named(device, name)?.at,
            holds: Holds::Within {
                above: above.map(|a| a * unit),
                below: below.map(|b| b * unit),
            },
        })
    }

    /// The indexer is at pocket `position`.
    pub fn pocket_on_plant(&self, device: usize, position: u8) -> Option<PlantTest> {
        let near = f64::from(position);
        Some(PlantTest {
            at: self.named(device, "pocket")?.at,
            holds: Holds::Within {
                above: Some(near - 0.5),
                below: Some(near + 0.5),
            },
        })
    }
}

/// How many Torr, the simulator's unit, are in one of `unit`.
fn torr(unit: PressureUnit) -> f64 {
    const PER_PASCAL: f64 = 760.0 / 101_325.0;
    match unit {
        PressureUnit::Torr => 1.0,
        PressureUnit::MilliTorr => 1e-3,
        PressureUnit::Mbar => 100.0 * PER_PASCAL,
        PressureUnit::Pa => PER_PASCAL,
    }
}
