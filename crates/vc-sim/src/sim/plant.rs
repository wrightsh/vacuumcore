//! What the simulator models, and how it really is (Goal 18, D191): a
//! description made once, and a snapshot of every true value for one cycle.

use std::ops::Range;

use vc_config::{Direction, ResolvedBus};

use super::{Glow, SimBackend, TUNES_FROM};
use crate::fault::{Fault, FaultRow, Target};
use crate::sim_port::Model as InstrumentModel;

/// How many faults can be in force at once, forced inputs among them.
pub const MAX_FAULTS: usize = 32;

/// What the simulator leaves out on every tool, for a person who asks how it
/// differs from a real one.
pub const NOT_MODELLED: &[&str] = &[
    "plasma, but for one that is lit or dark: gas, pressure, and power do not move the point a match tunes to, there is no DC bias, and a generator with no plasma of its own has one at any pressure",
    "a cryo pump that fills up or gives gas back: cold, it pumps at one speed at any pressure",
    "cooling water, wafers, and anything a person does at the tool",
    "noise on a reading",
    "a terminal set to hold its last value: a lost bus switches its outputs off too",
    "the 10 to 20 s a real bus takes to come back",
];

/// What a part of the plant is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartKind {
    Chamber,
    /// A valve a chamber names.
    Valve,
    Pump,
    /// A cryo pump, by its compressor's output.
    CryoPump,
    /// A Geneva indexer, by its motor's output.
    Geneva,
    /// A rotation drive, by its speed output.
    Drive,
    ThrottleValve,
    Mfc,
    GasLine,
    Rf,
    /// An RF match, by its hold output.
    Match,
    /// One of its two capacitors, by its position.
    MatchCapacitor,
    /// A plasma, by its generator's RF output.
    Plasma,
    Gauge,
    Contactor,
    Instrument,
    /// A `[[sim.actuator]]` that is neither a valve nor a contactor.
    Actuator,
    /// An input that follows an output, with nothing in between.
    Link,
}

impl PartKind {
    /// Its heading in a list.
    pub fn title(self) -> &'static str {
        match self {
            Self::Chamber => "Chambers",
            Self::Valve => "Valves",
            Self::Pump => "Turbo pumps",
            Self::CryoPump => "Cryo pumps",
            Self::Geneva => "Geneva indexers",
            Self::Drive => "Rotation drives",
            Self::ThrottleValve => "Throttle valves",
            Self::Mfc => "MFCs",
            Self::GasLine => "Gas lines",
            Self::Rf => "RF generators",
            Self::Match => "RF matches",
            Self::MatchCapacitor => "Capacitors of an RF match",
            Self::Plasma => "Plasmas",
            Self::Gauge => "Gauges",
            Self::Contactor => "Contactors",
            Self::Instrument => "Serial instruments",
            Self::Actuator => "Other actuators",
            Self::Link => "Inputs that follow an output",
        }
    }
}

/// A true value of a part, by its place in [`PlantSnapshot::values`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Truth {
    pub name: &'static str,
    /// Empty for a share from 0 to 1, or a raw value.
    pub unit: String,
}

/// One part of the plant.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub kind: PartKind,
    /// What a fault is set on. An RF generator's reflected power is a second
    /// target, among `writes`, and so is a cryo pump's temperature.
    pub target: Target,
    /// That target as the bus file names it.
    pub name: String,
    /// What it is like: a volume, a time.
    pub details: String,
    /// What moves it or acts on it: the part each plays, and a signal.
    pub follows: Vec<(&'static str, usize)>,
    /// The inputs it writes.
    pub writes: Vec<(&'static str, usize)>,
    pub faults: Vec<&'static FaultRow>,
    pub truths: Vec<Truth>,
    /// Where they are in [`PlantSnapshot::values`].
    pub values: Range<usize>,
}

/// Everything the simulator models of a tool.
#[derive(Clone, Debug, PartialEq)]
pub struct PlantDescription {
    pub parts: Vec<Part>,
    /// Outputs that nothing follows.
    pub unused_outputs: Vec<usize>,
    /// Inputs that nothing writes, and the raw value each keeps.
    pub fixed_inputs: Vec<(usize, i32)>,
    /// The faults of the whole tool: the bus's, and the plant's if it has
    /// anything they act on.
    pub whole: Vec<(Target, &'static FaultRow)>,
}

/// A fault, and since when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaultInForce {
    pub fault: Fault,
    /// The first cycle it was in force, counted as
    /// [`PlantSnapshot::cycle`] is.
    pub since: u64,
}

/// The plant as it is after one cycle's `receive`, whatever its inputs say.
/// Its size is fixed when it is made. Nothing in control is given one.
#[derive(Clone, Debug, PartialEq)]
pub struct PlantSnapshot {
    /// The first `receive` is cycle 0, as in the cyclic task.
    pub cycle: u64,
    /// By [`Part::values`].
    pub values: Box<[f64]>,
    pub faults: [Option<FaultInForce>; MAX_FAULTS],
    /// Faults sent through a handle and not set, for want of a slot, since
    /// the start.
    pub refused: u32,
}

impl PlantDescription {
    /// A snapshot of the right size, with every value 0.
    pub fn snapshot(&self) -> PlantSnapshot {
        PlantSnapshot {
            cycle: 0,
            values: vec![0.0; self.parts.last().map_or(0, |p| p.values.end)].into(),
            faults: [None; MAX_FAULTS],
            refused: 0,
        }
    }

    /// The place in [`PlantSnapshot::values`] of `truth` of the part of
    /// `kind` named `name`.
    pub fn value(&self, kind: PartKind, name: &str, truth: &str) -> Option<usize> {
        let mut parts = self.parts.iter();
        let part = parts.find(|p| p.kind == kind && p.name == name)?;
        let n = part.truths.iter().position(|t| t.name == truth)?;
        Some(part.values.start + n)
    }
}

/// Which part of a [`SimBackend`] is meant, by its index there.
#[derive(Clone, Copy)]
enum Place {
    Chamber(usize),
    Actuator(usize),
    Pump(usize),
    /// By its chamber.
    Cryo(usize),
    Geneva(usize),
    Drive(usize),
    Throttle(usize),
    Link(usize),
    GasLine(usize, usize),
    Rf(usize),
    Match(usize),
    /// A match, and which of its capacitors.
    MatchCapacitor(usize, usize),
    Plasma(usize),
    /// A chamber, and which of its gauges.
    Gauge(usize, usize),
    Instrument(usize),
}

impl SimBackend {
    /// Every part with its true values, always in the same order: the one
    /// place that says what they are, for the description and the snapshot.
    fn walk(&self, see: &mut impl FnMut(Place, &[(&'static str, &str, f64)])) {
        for (n, c) in self.chambers.iter().enumerate() {
            see(
                Place::Chamber(n),
                &[
                    ("pressure", "Torr", c.pressure),
                    ("foreline", "Torr", c.fore_pressure),
                    (
                        "gas",
                        "sccm",
                        c.gas.iter().fold(0.0, |sum, g| sum + g.entering),
                    ),
                ],
            );
        }
        for (n, a) in self.actuators.iter().enumerate() {
            let position = a.position_us as f64 / a.travel_us.max(1) as f64;
            see(Place::Actuator(n), &[("position", "", position)]);
        }
        for (n, p) in self.pumps.iter().enumerate() {
            let speed = p.speed_us as f64 / p.full_us.max(1) as f64;
            see(Place::Pump(n), &[("speed", "", speed)]);
        }
        for (n, c) in self.chambers.iter().enumerate() {
            if let Some(p) = &c.cryo {
                let inside = p.inside.as_ref().map(|i| i.pressure);
                let truths = [
                    ("temperature", "K", p.at),
                    ("speed", "l/s", p.pumping()),
                    ("pressure", "Torr", inside.unwrap_or(0.0)),
                ];
                let shown = if inside.is_some() { 3 } else { 2 };
                see(Place::Cryo(n), &truths[..shown]);
            }
        }
        for (n, g) in self.genevas.iter().enumerate() {
            let (pocket, _) = g.pocket();
            let turns = g.at - g.at.floor();
            let truths = [
                ("pocket", "", f64::from(pocket)),
                ("input", "°", turns * 360.0),
            ];
            see(Place::Geneva(n), &truths);
        }
        for (n, d) in self.drives.iter().enumerate() {
            see(
                Place::Drive(n),
                &[("speed", "rpm", d.rpm), ("angle", "°", d.at * 360.0)],
            );
        }
        for (n, c) in self.chambers.iter().enumerate() {
            if let Some(t) = &c.throttle {
                see(Place::Throttle(n), &[("position", "%", t.at)]);
            }
        }
        for (n, l) in self.links.iter().enumerate() {
            let mut lines = self.chambers.iter().flat_map(|c| c.gas.iter());
            match lines.find(|g| g.mfc == Some(n)) {
                Some(line) => {
                    let unit = line.scale.as_ref().map_or("", |s| &s.unit);
                    see(Place::Link(n), &[("flow", unit, line.flow_of(l.raw))]);
                }
                None => see(Place::Link(n), &[("value", "", f64::from(l.raw))]),
            }
        }
        for (n, c) in self.chambers.iter().enumerate() {
            for (m, line) in c.gas.iter().enumerate() {
                see(Place::GasLine(n, m), &[("entering", "sccm", line.entering)]);
            }
        }
        for (n, g) in self.rf.iter().enumerate() {
            let unit = g.scales.as_ref().map_or("", |(set, ..)| &set.unit);
            let forward = f64::from(g.value);
            see(
                Place::Rf(n),
                &[
                    ("forward", unit, forward),
                    ("reflected", unit, forward * f64::from(g.share())),
                ],
            );
        }
        for (n, m) in self.matches.iter().enumerate() {
            let adds = f64::from(m.mismatch().min(1.0)) * 100.0;
            see(Place::Match(n), &[("adds to reflected", "%", adds)]);
        }
        for (n, m) in self.matches.iter().enumerate() {
            for (k, c) in m.capacitors.iter().enumerate() {
                let truths = [("position", "%", c.at), ("matched", "%", c.matched.get())];
                see(Place::MatchCapacitor(n, k), &truths);
            }
        }
        for (n, p) in self.plasmas.iter().enumerate() {
            let (lit, striking) = match p.glow {
                Glow::Lit => (1.0, 0.0),
                Glow::Dark { striking_ms } => (0.0, f64::from(striking_ms)),
            };
            see(
                Place::Plasma(n),
                &[("lit", "", lit), ("striking", "ms", striking)],
            );
        }
        for (n, c) in self.chambers.iter().enumerate() {
            for m in 0..c.gauges().count() {
                see(Place::Gauge(n, m), &[]);
            }
        }
        let instruments = self.ports.iter().flat_map(|p| p.instruments.iter());
        for (n, i) in instruments.enumerate() {
            match &i.model {
                InstrumentModel::Controller(c) => see(
                    Place::Instrument(n),
                    &[
                        ("temperature", "°C", c.celsius),
                        ("output", "%", c.output * 100.0),
                    ],
                ),
                InstrumentModel::Registers(_) => see(Place::Instrument(n), &[]),
            }
        }
    }

    /// Write the plant as it is into `out`, which was made for this bus by
    /// [`PlantDescription::snapshot`]. Allocates nothing.
    pub fn plant(&self, out: &mut PlantSnapshot) {
        out.cycle = self.exchanges.saturating_sub(1);
        out.faults = self.in_force;
        out.refused = self.refused;
        let mut slots = out.values.iter_mut();
        self.walk(&mut |_, truths| {
            // The truths first: a `zip` takes a slot before it finds that
            // there is no truth for it.
            for ((_, _, value), slot) in truths.iter().zip(slots.by_ref()) {
                *slot = *value;
            }
        });
    }

    /// What is modelled of `bus`, the one this was made from. Not for the
    /// cyclic task: it allocates.
    pub fn describe(&self, bus: &ResolvedBus) -> PlantDescription {
        let mut parts: Vec<Part> = Vec::new();
        self.walk(&mut |place, truths| {
            let start = parts.last().map_or(0, |p| p.values.end);
            let mut part = self.part(place, bus);
            part.truths = truths
                .iter()
                .map(|(name, unit, _)| Truth {
                    name,
                    unit: (*unit).to_owned(),
                })
                .collect();
            part.values = start..start + truths.len();
            parts.push(part);
        });
        let used = |s: usize| {
            self.serial[s]
                || parts.iter().any(|p| {
                    let signals = p.follows.iter().chain(&p.writes);
                    p.target == Target::Signal(s) || signals.into_iter().any(|(_, n)| *n == s)
                })
        };
        let unused = |direction| {
            let signals = bus.signals.iter().enumerate();
            signals
                .filter(move |(_, s)| s.direction == direction)
                .map(|(n, _)| n)
                .filter(|n| !used(*n))
        };
        PlantDescription {
            unused_outputs: unused(Direction::Output).collect(),
            fixed_inputs: unused(Direction::Input)
                .map(|n| (n, self.presets[n]))
                .collect(),
            whole: [Target::Bus, Target::Plant]
                .into_iter()
                .flat_map(|t| self.faults_of(t).map(move |row| (t, row)))
                .collect(),
            parts,
        }
    }

    fn part(&self, place: Place, bus: &ResolvedBus) -> Part {
        let output = |actuator: usize| self.actuators[actuator].output;
        let seconds = |us: u64| format!("{} s", us as f64 / 1e6);
        let (kind, target, details, follows, writes) = match place {
            Place::Chamber(n) => {
                let (c, file) = (&self.chambers[n], &bus.sim_chambers[n]);
                let mut follows = vec![
                    ("vented by", output(c.vent.0)),
                    ("roughed by", output(c.rough.0)),
                ];
                if let Some(t) = &c.turbo {
                    follows.push(("pumped by", self.pumps[t.pump].output));
                    follows.push(("through", output(t.gate)));
                    follows.push(("into its foreline by", output(t.fore)));
                }
                if let Some(p) = &c.cryo {
                    follows.push(("pumped by", p.compressor));
                    follows.push(("through", output(p.valve)));
                }
                follows.extend(c.throttle.iter().map(|t| ("held back by", t.position.0)));
                follows.extend(c.gas.iter().map(|g| ("fed by", output(g.valve))));
                let details = format!(
                    "{} l at {} °C, leaking {} Torr·l/s, with a foreline of {} l and a \
                     roughing pump of {} l/s",
                    file.volume_l,
                    file.temperature_c,
                    file.leak,
                    file.foreline.volume_l,
                    file.foreline.pump_speed,
                );
                let target = Target::Signal(c.gauge.input);
                (PartKind::Chamber, target, details, follows, vec![])
            }
            Place::Actuator(n) => {
                let a = &self.actuators[n];
                let kind = if a.valve {
                    PartKind::Valve
                } else if a.contactor {
                    PartKind::Contactor
                } else {
                    PartKind::Actuator
                };
                let (details, writes) = match a.switches {
                    Some((on, rest)) => (
                        format!("{} from end to end", seconds(a.travel_us)),
                        vec![("actuated", on), ("at rest", rest)],
                    ),
                    None => ("moves at once, no switches".to_owned(), vec![]),
                };
                (kind, Target::Signal(a.output), details, vec![], writes)
            }
            Place::Pump(n) => {
                let (p, file) = (&self.pumps[n], &bus.sim_pumps[n]);
                let mut writes = vec![("at speed", p.at_speed_input)];
                writes.extend(p.accelerating_input.map(|i| ("accelerating", i)));
                let details = format!(
                    "up to speed in {} s, stopped in {} s",
                    f64::from(file.accel_ms) / 1000.0,
                    f64::from(file.rundown_ms) / 1000.0
                );
                (
                    PartKind::Pump,
                    Target::Signal(p.output),
                    details,
                    vec![],
                    writes,
                )
            }
            Place::Cryo(n) => {
                let (mut details, mut writes, mut follows) = (String::new(), vec![], vec![]);
                let mut compressor = self.chambers[n].gauge.input;
                if let (Some(p), Some(file)) = (&self.chambers[n].cryo, &bus.sim_chambers[n].cryo) {
                    compressor = p.compressor;
                    writes.push(("temperature", p.temperature));
                    writes.extend(p.running_input.map(|s| ("compressor runs", s)));
                    details = format!(
                        "{} l/s at or below {} K; cools from {} to {} K in {} s, and warms in \
                         {} s with its compressor off",
                        file.speed,
                        file.pumps_below_k,
                        file.warm_k,
                        file.cold_k,
                        file.cooldown_s,
                        file.warmup_s,
                    );
                    if let (Some(i), Some(room)) = (&p.inside, &file.inside) {
                        writes.push(("inside", i.gauge.input));
                        follows.push(("purged by", output(i.purge.0)));
                        follows.push(("to the foreline by", output(i.regen.0)));
                        details += &format!(
                            ", with {} l inside it, leaking {} Torr·l/s",
                            room.volume_l, room.leak
                        );
                    }
                }
                let target = Target::Signal(compressor);
                (PartKind::CryoPump, target, details, follows, writes)
            }
            Place::Throttle(n) => {
                let (chamber, file) = (&self.chambers[n], &bus.sim_chambers[n]);
                let travel = file.throttle.map_or(0, |t| t.travel_ms);
                let details = format!(
                    "{} s from end to end, holding its own set point",
                    f64::from(travel) / 1000.0
                );
                let (mut follows, mut writes) = (vec![], vec![]);
                let mut position = chamber.gauge.input;
                if let Some(t) = &chamber.throttle {
                    position = t.position.0;
                    follows = vec![
                        ("set by", t.setpoint.0),
                        ("opened by", t.open),
                        ("shut by", t.close),
                    ];
                    writes = vec![
                        ("position", t.position.0),
                        ("pressure", t.pressure.0),
                        ("open", t.open_input),
                        ("shut", t.closed_input),
                    ];
                }
                let target = Target::Signal(position);
                (PartKind::ThrottleValve, target, details, follows, writes)
            }
            Place::Link(n) => {
                let (l, file) = (&self.links[n], &bus.sim_links[n]);
                let mut lines = self.chambers.iter().flat_map(|c| c.gas.iter());
                let mfc = lines.any(|g| g.mfc == Some(n));
                let kind = if mfc { PartKind::Mfc } else { PartKind::Link };
                let details = match file.lag_ms {
                    0 => "at once".to_owned(),
                    ms => format!("with a lag of {} s", f64::from(ms) / 1000.0),
                };
                let (follows, writes) = (vec![("set by", l.from)], vec![("reads", l.to)]);
                (kind, Target::Signal(l.to), details, follows, writes)
            }
            Place::GasLine(n, m) => {
                let line = &self.chambers[n].gas[m];
                let follows = vec![("shut off by", output(line.valve))];
                let details = "from its MFC into the chamber".to_owned();
                (
                    PartKind::GasLine,
                    Target::Signal(line.flow),
                    details,
                    follows,
                    vec![],
                )
            }
            Place::Rf(n) => {
                let g = &self.rf[n];
                let mut writes = vec![("forward", g.forward)];
                writes.extend(g.reflected.map(|s| ("reflected", s)));
                writes.extend(g.rf_status.map(|s| ("RF is on", s)));
                let more = if self.matches.iter().any(|m| m.generator == n) {
                    ", and more while its match is off"
                } else {
                    ""
                };
                let mut plasmas = bus.sim_plasmas.iter();
                let dark = plasmas
                    .find(|p| p.generator == n)
                    .map_or_else(String::new, |p| {
                        format!("; {} % while its plasma is dark", p.dark_reflected_pct)
                    });
                let details = format!("reflects {} %{more}{dark}", bus.sim_rf[n].reflected_pct);
                let follows = vec![("set by", g.setpoint), ("switched by", g.rf_on)];
                (
                    PartKind::Rf,
                    Target::Signal(g.forward),
                    details,
                    follows,
                    writes,
                )
            }
            Place::Match(n) => {
                let (m, file) = (&self.matches[n], &bus.sim_matches[n]);
                let waits = match file.rf_off {
                    Some([load, tune]) => format!("goes to {load} % and {tune} %"),
                    None => "stays where it is".to_owned(),
                };
                let details = format!(
                    "tunes by itself from {} % of full power, matched at a load of {} % and a \
                     tune of {} %; with RF off it {waits}; {} % reflected for each % away, squared",
                    TUNES_FROM * 100.0,
                    file.matched[0],
                    file.matched[1],
                    file.reflected_per_pct2,
                );
                let follows = vec![
                    ("held by", m.hold),
                    ("on the generator of", self.rf[m.generator].rf_on),
                ];
                let errors = m.capacitors.iter().zip(["magnitude error", "phase error"]);
                let mut writes: Vec<_> = errors
                    .filter_map(|(c, what)| c.error.as_ref().map(|(s, _)| (what, *s)))
                    .collect();
                writes.extend(m.tuning.map(|s| ("motors run", s)));
                (
                    PartKind::Match,
                    Target::Signal(m.hold),
                    details,
                    follows,
                    writes,
                )
            }
            Place::MatchCapacitor(n, k) => {
                let c = &self.matches[n].capacitors[k];
                let travel = f64::from(bus.sim_matches[n].travel_ms) / 1000.0;
                let details = format!("{}, {travel} s from end to end", ["load", "tune"][k]);
                let follows = c.setpoint.iter().map(|(s, _)| ("set by", *s)).collect();
                let position = c.position.0;
                (
                    PartKind::MatchCapacitor,
                    Target::Signal(position),
                    details,
                    follows,
                    vec![("position", position)],
                )
            }
            Place::Plasma(n) => {
                let (p, file) = (&self.plasmas[n], &bus.sim_plasmas[n]);
                let mut details = format!(
                    "lights from {} Torr and {} % of full power after {} s, and goes out below \
                     {} Torr, above {} Torr, or with less than {} % delivered",
                    file.strike_pressure,
                    file.strike_power_pct,
                    f64::from(file.strike_delay_ms) / 1000.0,
                    file.sustain_pressure,
                    file.highest_pressure,
                    file.sustain_power_pct,
                );
                let mut follows = vec![
                    ("fed by", p.rf_on),
                    ("in the chamber of", self.chambers[p.chamber].gauge.input),
                ];
                if let (Some((m, ..)), Some(s)) = (p.strike, file.strike) {
                    details += &format!(
                        "; its match must be within {} % of a load of {} % and a tune of {} %",
                        s.within, s.at[0], s.at[1]
                    );
                    follows.push(("lit through the match of", self.matches[m].hold));
                }
                (
                    PartKind::Plasma,
                    Target::Signal(p.rf_on),
                    details,
                    follows,
                    vec![],
                )
            }
            Place::Drive(n) => {
                let (d, file) = (&self.drives[n], &bus.sim_drives[n]);
                let unit = d.scale.as_ref().map_or("", |s| &s.unit);
                let details = format!(
                    "{} turns a minute at {} {unit}, and none below {} {unit}; {} s to full \
                     speed and {} s to stop",
                    file.full_speed_rpm,
                    d.full.1,
                    file.runs_above,
                    f64::from(file.start_ms) / 1000.0,
                    f64::from(file.stop_ms) / 1000.0
                );
                (
                    PartKind::Drive,
                    Target::Signal(d.speed),
                    details,
                    vec![("speed from", d.speed)],
                    vec![("once a turn", d.sensor.input)],
                )
            }
            Place::Geneva(n) => {
                let (g, file) = (&self.genevas[n], &bus.sim_genevas[n]);
                let way = if g.down { "down" } else { "up" };
                let details = format!(
                    "{} pockets, {} s each; forward counts {way}",
                    g.codes.count(),
                    f64::from(file.turn_ms) / 1000.0
                );
                let mut follows = vec![("run by", g.run)];
                follows.extend(g.reverse.map(|r| ("turned back by", r)));
                let roles = std::iter::once("index").chain(std::iter::repeat("pocket sensor"));
                (
                    PartKind::Geneva,
                    Target::Signal(g.run),
                    details,
                    follows,
                    roles.zip(g.sensors.iter().map(|s| s.input)).collect(),
                )
            }
            Place::Gauge(n, m) => {
                let c = &self.chambers[n];
                let input = c.gauges().nth(m).unwrap_or(c.gauge.input);
                let foreline = c.fore_gauge.as_ref().is_some_and(|g| g.input == input);
                let linear = c.linear_gauge.as_ref().filter(|g| g.input == input);
                let inside = c.inside().is_some_and(|i| i.gauge.input == input);
                let details = match (foreline, linear) {
                    _ if inside => "the pressure inside the cryo pump".to_owned(),
                    (true, _) => "the foreline's pressure".to_owned(),
                    (_, Some(g)) => format!("the chamber's pressure up to {} Torr", g.full_scale),
                    _ => "the chamber's pressure".to_owned(),
                };
                (
                    PartKind::Gauge,
                    Target::Signal(input),
                    details,
                    vec![],
                    vec![("reads", input)],
                )
            }
            Place::Instrument(n) => {
                let mut instruments = bus.instruments();
                let mut details = instruments.nth(n).map_or_else(String::new, |i| {
                    format!("{} at address {}", i.ty.name, i.address)
                });
                let mut all = self.ports.iter().flat_map(|p| p.instruments.iter());
                let mut follows = vec![];
                match all.nth(n).map(|i| &i.model) {
                    Some(InstrumentModel::Controller(c)) => match &c.heater {
                        Some((h, contactor)) => {
                            details += &format!(
                                ", heating to {} °C at most with a time constant of {} s",
                                h.max_c, h.time_constant_s
                            );
                            follows.push(("powered by", output(*contactor)));
                        }
                        None => details += ", with nothing to heat",
                    },
                    _ => details += ", only its registers: each keeps what is written",
                }
                (
                    PartKind::Instrument,
                    Target::Instrument(n),
                    details,
                    follows,
                    vec![],
                )
            }
        };
        let name = match target {
            Target::Signal(s) => bus.signals[s].name.clone(),
            Target::Instrument(n) => {
                let mut all = bus.instruments();
                all.nth(n).map_or_else(String::new, |i| i.name.clone())
            }
            Target::Bus | Target::Plant => String::new(),
        };
        // One target can be two parts: a chamber and its gauge, an MFC and
        // its gas line. `force` is any input's and said once.
        let faults = self.faults_of(target).chain(
            writes
                .iter()
                // One line for its sensors, whose faults are the same.
                .filter(|(what, _)| match kind {
                    PartKind::Geneva => *what == "index",
                    PartKind::Drive => true,
                    PartKind::Rf => *what == "reflected",
                    PartKind::CryoPump => matches!(*what, "temperature" | "inside"),
                    _ => false,
                })
                .flat_map(|(_, s)| self.faults_of(Target::Signal(*s))),
        );
        Part {
            faults: faults.filter(|row| row.model.is_of(kind)).collect(),
            kind,
            target,
            name,
            details,
            follows,
            writes,
            truths: vec![],
            values: 0..0,
        }
    }
}

impl crate::fault::Model {
    /// Whether a part of `kind` is what this fault acts on.
    fn is_of(self, kind: PartKind) -> bool {
        match self {
            Self::Actuator | Self::TimedActuator => matches!(
                kind,
                PartKind::Valve | PartKind::Contactor | PartKind::Actuator
            ),
            Self::Valve => kind == PartKind::Valve,
            Self::Pump => kind == PartKind::Pump,
            Self::Cryo | Self::CryoSensor | Self::CryoInside => kind == PartKind::CryoPump,
            Self::Geneva | Self::GenevaSensor => kind == PartKind::Geneva,
            Self::Drive | Self::DriveSensor => kind == PartKind::Drive,
            Self::Throttle => kind == PartKind::ThrottleValve,
            Self::Mfc => kind == PartKind::Mfc,
            Self::GasLine => kind == PartKind::GasLine,
            Self::Rf | Self::RfReflected => kind == PartKind::Rf,
            Self::Match => kind == PartKind::Match,
            Self::MatchCapacitor => kind == PartKind::MatchCapacitor,
            Self::Plasma => kind == PartKind::Plasma,
            Self::Chamber => kind == PartKind::Chamber,
            Self::Gauge => kind == PartKind::Gauge,
            Self::Link => kind == PartKind::Link,
            Self::Instrument => kind == PartKind::Instrument,
            Self::Input | Self::Bus | Self::Plant => false,
        }
    }
}
