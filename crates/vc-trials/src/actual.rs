//! Actual values by device (D222): `chamber.tmp.speed` is a true value of
//! the part of the plant behind the device `tmp`. The simulator names signals
//! and never a device (D188), so the device is looked up here.

use thiserror::Error;
use vc_config::{DeviceSpec, ResolvedBus, ResolvedDevice, ResolvedDevices};
use vc_sim::{Part, PartKind, PlantDescription, PlantSnapshot, Seat, Target};

/// One true value behind a device.
#[derive(Clone, Debug, PartialEq)]
pub struct Actual {
    /// Its name after the device's: `speed`.
    pub name: &'static str,
    /// The simulator's unit, whatever the device's is, but for an RF
    /// generator's power. Empty for a share from 0 to 1, or a count.
    pub unit: String,
    pub(crate) at: At,
    /// What it is a true value of.
    pub(crate) part: PartKind,
}

impl Actual {
    pub fn of(&self, plant: &PlantSnapshot) -> f64 {
        self.at.of(plant)
    }
}

/// Where a true value is, and what is made of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct At {
    /// Its place in [`PlantSnapshot::values`].
    place: usize,
    offset: f64,
    factor: f64,
}

impl At {
    pub(crate) fn of(self, plant: &PlantSnapshot) -> f64 {
        self.offset + self.factor * plant.values[self.place]
    }
}

/// Why a name is no actual value: what was written, and what there is.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum UnknownActual {
    #[error("`{0}` is not <system>.<device>.<value>")]
    Form(String),
    #[error("there is no device `{0}`")]
    Device(String),
    #[error("nothing is simulated behind `{0}`")]
    Nothing(String),
    #[error("`{device}` has no actual value `{name}`; it has {known}")]
    Value {
        device: String,
        name: String,
        known: String,
    },
}

/// Every actual value of a tool, device by device.
#[derive(Clone, Debug, PartialEq)]
pub struct Actuals {
    /// In the order of [`ResolvedDevices::devices`], each with its full name.
    devices: Vec<(String, Vec<Actual>)>,
}

impl Actuals {
    /// `plant` must describe the simulator of the same `bus`.
    pub fn new(bus: &ResolvedBus, devices: &ResolvedDevices, plant: &PlantDescription) -> Self {
        let find = Find { bus, plant };
        let all = devices.devices.iter();
        Self {
            devices: all.map(|d| (full_name(d), find.behind(&d.spec))).collect(),
        }
    }

    /// Those of the device at `device` in [`ResolvedDevices::devices`].
    /// Empty when nothing is simulated behind it.
    pub fn of(&self, device: usize) -> &[Actual] {
        self.devices.get(device).map_or(&[], |(_, all)| all)
    }

    /// The one of `device` called `name`.
    pub fn named(&self, device: usize, name: &str) -> Option<&Actual> {
        self.of(device).iter().find(|a| a.name == name)
    }

    /// The one written `<system>.<device>.<value>`.
    pub fn find(&self, path: &str) -> Result<&Actual, UnknownActual> {
        let Some((device, name)) = path.rsplit_once('.').filter(|(d, _)| d.contains('.')) else {
            return Err(UnknownActual::Form(path.to_owned()));
        };
        let Some((_, all)) = self.devices.iter().find(|(d, _)| d == device) else {
            return Err(UnknownActual::Device(device.to_owned()));
        };
        if all.is_empty() {
            return Err(UnknownActual::Nothing(device.to_owned()));
        }
        all.iter().find(|a| a.name == name).ok_or_else(|| {
            let known: Vec<&str> = all.iter().map(|a| a.name).collect();
            UnknownActual::Value {
                device: device.to_owned(),
                name: name.to_owned(),
                known: known.join(", "),
            }
        })
    }
}

/// `chamber.v_rough`.
pub(crate) fn full_name(device: &ResolvedDevice) -> String {
    match &device.system {
        Some(system) => format!("{system}.{}", device.name),
        None => device.name.clone(),
    }
}

struct Find<'a> {
    bus: &'a ResolvedBus,
    plant: &'a PlantDescription,
}

impl Find<'_> {
    /// The true values behind a device: from the part that has its signal, by
    /// that part's kind. A new device kind has its line here.
    fn behind(&self, spec: &DeviceSpec) -> Vec<Actual> {
        use PartKind as P;
        let mut out = Vec::new();
        match spec {
            // A valve that no chamber names is a plain actuator.
            DeviceSpec::Valve { output, .. } | DeviceSpec::TwoPosition { output, .. } => {
                let part = self
                    .on(P::Valve, *output)
                    .or_else(|| self.on(P::Actuator, *output));
                self.take(&mut out, part, &[("position", "position")]);
            }
            DeviceSpec::Contactor { output, .. } => {
                let part = self
                    .on(P::Contactor, *output)
                    .or_else(|| self.on(P::Actuator, *output));
                self.take(&mut out, part, &[("position", "position")]);
            }
            // What it reads is no part's truth: the pressure is that of the
            // volume it is on.
            DeviceSpec::Gauge { input, .. } => {
                let gauge = self.on(P::Gauge, *input);
                if let Some((volume, seat)) = gauge.and_then(|g| g.belongs_to) {
                    let truth = match seat {
                        Seat::ForelineGauge => "foreline",
                        _ => "pressure",
                    };
                    let volume = self.plant.parts.get(volume);
                    self.take(&mut out, volume, &[(truth, "pressure")]);
                }
            }
            DeviceSpec::Mfc { flow, .. } => {
                self.take(&mut out, self.on(P::Mfc, *flow), &[("flow", "flow")]);
                let line = self.on(P::GasLine, *flow);
                self.take(&mut out, line, &[("entering", "entering")]);
            }
            DeviceSpec::TurboPump { output, .. } => {
                self.take(&mut out, self.on(P::Pump, *output), &[("speed", "speed")]);
            }
            DeviceSpec::RfGenerator { rf_on, forward, .. } => {
                let names = [("forward", "forward"), ("reflected", "reflected")];
                self.take(&mut out, self.on(P::Rf, *forward), &names);
                for power in &mut out {
                    self.as_power(power, *forward);
                }
                self.take(&mut out, self.on(P::Plasma, *rf_on), &[("lit", "lit")]);
            }
            DeviceSpec::ThrottleValve { position, .. } => {
                let part = self.on(P::ThrottleValve, *position);
                self.take(&mut out, part, &[("position", "position")]);
                // Its own transducer is on its chamber.
                let chamber = part.and_then(|p| p.belongs_to);
                let chamber = chamber.and_then(|(n, _)| self.plant.parts.get(n));
                self.take(&mut out, chamber, &[("pressure", "pressure")]);
            }
            DeviceSpec::TemperatureController { temperature, .. } => {
                let mut instruments = self.bus.instruments();
                let n = instruments.position(|i| i.signals.contains(temperature));
                let part = n.and_then(|n| self.part(P::Instrument, Target::Instrument(n)));
                let names = [("temperature", "temperature"), ("output", "output")];
                self.take(&mut out, part, &names);
            }
            DeviceSpec::RfMatch {
                hold, positions, ..
            } => {
                let names = [
                    [("position", "load_position"), ("matched", "load_matched")],
                    [("position", "tune_position"), ("matched", "tune_matched")],
                ];
                for (position, names) in positions.iter().zip(names) {
                    self.take(&mut out, self.on(P::MatchCapacitor, *position), &names);
                }
                let part = self.on(P::Match, *hold);
                let names = [("adds to reflected", "adds_to_reflected")];
                self.take(&mut out, part, &names);
            }
            DeviceSpec::CryoPump { compressor, .. } => {
                let names = [
                    ("temperature", "temperature"),
                    ("speed", "speed"),
                    ("pressure", "pressure"),
                ];
                self.take(&mut out, self.on(P::CryoPump, *compressor), &names);
            }
            DeviceSpec::GenevaIndexer { run, .. } => {
                let names = [("pocket", "pocket"), ("input", "input")];
                self.take(&mut out, self.on(P::Geneva, *run), &names);
            }
            DeviceSpec::RotationDrive { speed, .. } => {
                let names = [("speed", "speed"), ("angle", "angle")];
                self.take(&mut out, self.on(P::Drive, *speed), &names);
            }
        }
        out
    }

    /// The simulator has an RF generator's power as it is on its analog
    /// lines, in volts. Make it what those volts mean: the unit that the
    /// input `forward` is scaled to.
    fn as_power(&self, power: &mut Actual, forward: usize) {
        let signal = &self.bus.signals[forward];
        let Some(watts) = &signal.scale else { return };
        let slave = &self.bus.slaves[signal.slave];
        let terminal = slave.terminal.signals.get(forward - slave.signals.start);
        // The two points of the terminal's own scale, or raw values as they
        // are when it has none.
        let (raw, on_line) = match terminal.and_then(|t| t.scale.as_ref()) {
            Some(volts) => (volts.raw, volts.eng.map(f64::from)),
            None => (watts.raw, watts.raw.map(f64::from)),
        };
        let means = raw.map(|raw| f64::from(watts.to_eng(raw)));
        power.at.factor = (means[1] - means[0]) / (on_line[1] - on_line[0]);
        power.at.offset = means[0] - power.at.factor * on_line[0];
        power.unit.clone_from(&watts.unit);
    }

    fn part(&self, kind: PartKind, target: Target) -> Option<&Part> {
        let mut parts = self.plant.parts.iter();
        parts.find(|p| p.kind == kind && p.target == target)
    }

    fn on(&self, kind: PartKind, signal: usize) -> Option<&Part> {
        self.part(kind, Target::Signal(signal))
    }

    /// Add `part`'s truths `names`, each as the second name of its pair. One
    /// that the part does not have (a cryo pump with no room inside) is left
    /// out.
    fn take(&self, out: &mut Vec<Actual>, part: Option<&Part>, names: &[(&str, &'static str)]) {
        let Some(part) = part else { return };
        for (truth, name) in names {
            if let Some(n) = part.truths.iter().position(|t| t.name == *truth) {
                out.push(Actual {
                    name,
                    unit: part.truths[n].unit.clone(),
                    at: At {
                        place: part.values.start + n,
                        offset: 0.0,
                        factor: 1.0,
                    },
                    part: part.kind,
                });
            }
        }
    }
}
