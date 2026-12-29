//! The faults of a tool, each with the device it is behind (step 23.3).

use vc_config::{Condition, Direction, SignalKind};
use vc_sim::{Fault, FaultRow, FaultValue, Model, SimBackend, Target};

use crate::Bench;
use crate::actual::full_name;

/// One fault that a tool's plant takes, before it has a value.
#[derive(Clone, Debug, PartialEq)]
pub struct FaultHere {
    pub target: Target,
    pub row: &'static FaultRow,
    /// As a person says it: by the device that has the target, or by the
    /// target itself.
    pub on: String,
    /// The target as `--sim-fault` names it.
    pub signal: String,
    /// The system whose device it is behind, by its place in the device file.
    /// `None` for what no device has: a loose input, the bus, the air.
    pub system: Option<usize>,
    /// A bit that an analog terminal sends beside its values.
    pub status_bit: bool,
    /// Why it is not tried, whatever a file says: the task cannot tell it from
    /// no fault, or from another one.
    pub left_out: Option<LeftOut>,
}

/// How [`LeftOut::SameAs`] begins.
pub(crate) const SAME_INPUTS: &str = "it marks the same inputs as";

/// Why a status bit is not tried (row 15). Both are shown from the tool's
/// files, not taken for granted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeftOut {
    /// It marks no input, and no device, interlock, or behavior reads it.
    ReadByNothing,
    /// It marks the inputs that this one marks, and nothing else reads it.
    SameAs(String),
}

impl std::fmt::Display for LeftOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LeftOut::ReadByNothing => write!(f, "it marks no input, and nothing reads it"),
            LeftOut::SameAs(other) => write!(f, "{SAME_INPUTS} `{other}`"),
        }
    }
}

impl FaultHere {
    /// The values it is tried at that need no line in a file: none, or for a
    /// digital input both levels, and for a status bit, which always reads 0,
    /// 1 alone. `None` when the tool's file has to give them.
    pub fn own_values(&self, bench: &Bench) -> Option<&'static [Option<f64>]> {
        let digital = |s: usize| bench.bus.signals[s].kind() == SignalKind::Digital;
        match (self.row.value, self.target) {
            (FaultValue::None, _) => Some(&[None]),
            (FaultValue::Raw, Target::Signal(s)) if digital(s) => {
                let both: &[Option<f64>] = &[Some(0.0), Some(1.0)];
                Some(if self.status_bit { &both[1..] } else { both })
            }
            _ => None,
        }
    }

    pub fn at(&self, value: Option<f64>) -> Fault {
        Fault {
            target: self.target,
            kind: self.row.kind,
            value,
        }
    }

    /// `chamber.v_rough:stuck`, or with its value `chamber.g_chamber:leak=5`.
    pub fn name(&self, value: Option<f64>) -> String {
        named(&self.on, self.row, value)
    }

    /// The same as `--sim-fault` takes it.
    pub fn sim_fault(&self, value: Option<f64>) -> String {
        named(&self.signal, self.row, value)
    }
}

fn named(on: &str, row: &FaultRow, value: Option<f64>) -> String {
    let kind = row.kind.name();
    match value {
        Some(value) => format!("{on}:{kind}={value}"),
        None => format!("{on}:{kind}"),
    }
}

impl Bench {
    /// Every fault of `--sim-list`, in the order of the bus file's signals.
    pub fn faults(&self) -> Vec<FaultHere> {
        let sim = SimBackend::new(&self.bus, true);
        let signals = (0..self.bus.signals.len()).map(Target::Signal);
        let instruments = (0..self.bus.instruments().count()).map(Target::Instrument);
        let targets = signals
            .chain(instruments)
            .chain([Target::Bus, Target::Plant]);
        let mut all: Vec<FaultHere> = targets
            .flat_map(|target| sim.faults_of(target).map(move |row| (target, row)))
            .map(|(target, row)| self.fault_here(target, row))
            .collect();
        // A device can have one fault on several of its signals: the two
        // capacitors of a match, the inputs that can be forced. Only the
        // signal tells those apart.
        let names: Vec<_> = all.iter().map(|f| (f.on.clone(), f.row.kind)).collect();
        for (n, fault) in all.iter_mut().enumerate() {
            let force = fault.row.model == Model::Input && fault.on != fault.signal;
            if force || names.iter().filter(|other| **other == names[n]).count() > 1 {
                fault.on = format!("{}[{}]", fault.on, fault.signal);
            }
        }
        let mut marks: Vec<(Vec<usize>, String)> = Vec::new();
        for fault in all.iter_mut().filter(|f| f.status_bit) {
            let Target::Signal(bit) = fault.target else {
                continue;
            };
            if self.is_read(bit) {
                continue;
            }
            let signals = self.bus.signals.iter().enumerate();
            let marked = signals.filter(|(_, s)| s.fault.contains(&bit));
            let marked: Vec<usize> = marked.map(|(n, _)| n).collect();
            if marked.is_empty() {
                fault.left_out = Some(LeftOut::ReadByNothing);
            } else if let Some((_, other)) = marks.iter().find(|(m, _)| *m == marked) {
                fault.left_out = Some(LeftOut::SameAs(other.clone()));
            } else {
                marks.push((marked, fault.signal.clone()));
            }
        }
        all
    }

    /// A device, an interlock, or a behavior reads `signal` itself.
    fn is_read(&self, signal: usize) -> bool {
        let interlocks = self.devices.devices.iter().flat_map(|d| &d.interlocks);
        let mut required = interlocks.flat_map(|i| &i.require);
        let behaviors = self.behaviors.owners.iter().flat_map(|o| &o.behaviors);
        let mut asked = behaviors.flat_map(|b| {
            let nodes = 0..b.tree.len();
            // A tree has at most MAX_NODES nodes, so each fits.
            nodes.flat_map(|n| b.tree.conditions(vc_bt::NodeId(n as u16)))
        });
        self.devices.owner(signal).is_some()
            || required.any(|c| matches!(c, Condition::Signal { signal: s, .. } if *s == signal))
            || asked.any(|c| {
                matches!(c, vc_api::behavior::Condition::Signal { signal: s, .. }
                    if usize::from(s.0) == signal)
            })
    }

    fn fault_here(&self, target: Target, row: &'static FaultRow) -> FaultHere {
        let signal = match target {
            Target::Signal(s) => self.bus.signals[s].name.clone(),
            Target::Instrument(n) => {
                let mut all = self.bus.instruments();
                all.nth(n).map_or_else(String::new, |i| i.name.clone())
            }
            Target::Bus => "bus".to_owned(),
            Target::Plant => "plant".to_owned(),
        };
        let device = self.device_behind(target);
        let status_bit = matches!(target, Target::Signal(s) if self.is_status(s));
        let system = device.and_then(|d| {
            let mut systems = self.devices.systems.iter();
            systems.position(|s| s.devices.contains(&d))
        });
        FaultHere {
            target,
            row,
            on: device.map_or_else(|| signal.clone(), |d| full_name(&self.devices.devices[d])),
            signal,
            system,
            status_bit,
            left_out: None,
        }
    }

    pub(crate) fn device_behind(&self, target: Target) -> Option<usize> {
        match target {
            Target::Signal(s) => self.devices.owner(s).or_else(|| {
                // A status bit is behind the device whose input it marks.
                let mut marked = self.bus.signals.iter().enumerate();
                let (input, _) = marked.find(|(_, m)| m.fault.contains(&s))?;
                self.devices.owner(input)
            }),
            Target::Instrument(n) => {
                let signals = self.bus.instruments().nth(n)?.signals.clone();
                signals.clone().find_map(|s| self.devices.owner(s))
            }
            Target::Bus | Target::Plant => None,
        }
    }

    fn is_status(&self, signal: usize) -> bool {
        let analog_input = |n: usize| {
            let s = &self.bus.signals[n];
            s.kind() == SignalKind::Analog && s.direction == Direction::Input
        };
        let slave = &self.bus.slaves[self.bus.signals[signal].slave];
        self.bus.signals[signal].kind() == SignalKind::Digital
            && slave.signals.clone().any(analog_input)
    }

    /// Whether `fault` is tried on the behaviors of the owner at `owner`: a
    /// system meets what is behind its own devices, and what no device has;
    /// the tool meets everything.
    pub fn meets(&self, owner: usize, fault: &FaultHere) -> bool {
        match (self.behaviors.owners[owner].owner, fault.system) {
            (vc_api::behavior::Owner::System(n), Some(system)) => usize::from(n) == system,
            _ => true,
        }
    }
}
