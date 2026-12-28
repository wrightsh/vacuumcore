//! What the simulator models, and how it really is (Goal 18, D191): a
//! description made once, and a snapshot of every true value for one cycle.

use std::ops::Range;

use vc_config::{Direction, ResolvedBus};

use super::{Glow, SimBackend, TUNES_FROM};
use super::{TORR_L_PER_S_PER_SCCM, Through};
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

/// What a part is to the one it belongs to, for whoever draws the plant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    /// A chamber's vent valve.
    Vent,
    /// The valve from a chamber to its foreline.
    Rough,
    /// The valve between a chamber and its high-vacuum pump.
    Gate,
    /// The valve between a turbo pump and the foreline.
    Fore,
    /// A chamber's turbo or cryo pump.
    Pump,
    Throttle,
    GasLine,
    /// A gas line's valve.
    GasValve,
    /// A gas line's MFC.
    Mfc,
    /// The purge valve of a cryo pump.
    Purge,
    /// The valve from a cryo pump to the foreline.
    Regen,
    /// On a chamber, or inside a cryo pump.
    Gauge,
    /// On a chamber's foreline.
    ForelineGauge,
    /// The generator of a plasma in a chamber.
    Generator,
    /// A generator's match.
    Match,
    /// A match's capacitor.
    Capacitor,
    Plasma,
}

/// What of a part a [`Setting`] is of. A foreline and the pump behind it are
/// no parts of their own: they are their chamber's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingOf {
    Itself,
    Foreline,
    RoughingPump,
}

/// A number that the bus file gives a part, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    pub of: SettingOf,
    pub name: &'static str,
    /// With its unit.
    pub text: String,
}

/// One part of the plant.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub kind: PartKind,
    /// The part it belongs to, by its place in [`PlantDescription::parts`],
    /// and what it is to that one. `None` for a chamber, and for a part that
    /// has none.
    pub belongs_to: Option<(usize, Seat)>,
    /// What a fault is set on. An RF generator's reflected power is a second
    /// target, among `writes`, and so is a cryo pump's temperature.
    pub target: Target,
    /// That target as the bus file names it.
    pub name: String,
    /// What it is like: a volume, a time.
    pub details: String,
    /// The same, one by one. Only a chamber has them so far.
    pub settings: Vec<Setting>,
    /// What moves it or acts on it: the part each plays, and a signal.
    pub follows: Vec<(&'static str, usize)>,
    /// The inputs it writes.
    pub writes: Vec<(&'static str, usize)>,
    pub faults: Vec<&'static FaultRow>,
    pub truths: Vec<Truth>,
    /// Where they are in [`PlantSnapshot::values`].
    pub values: Range<usize>,
}

/// Where gas comes from or goes to. The numbers are places in
/// [`PlantDescription::parts`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// The air outside, at this many Torr.
    Air(f64),
    /// What an MFC is fed from.
    GasSupply,
    Chamber(usize),
    /// The foreline of this chamber.
    Foreline(usize),
    /// The roughing pump behind this chamber's foreline, and the least it
    /// pumps to, in Torr.
    RoughingPump(usize, f64),
    CryoPump(usize),
    /// The cold of a cryo pump whose inside is a volume of its own.
    CryoCold(usize),
}

/// What sets how much gas takes a [`Path`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moves {
    /// Its speed times the difference of the pressures at its ends.
    Difference,
    /// Its speed times the pressure it is pumped from.
    Pump,
    /// Nothing at its ends: a leak, an MFC.
    Set,
}

/// A way gas takes from one volume to another.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub from: End,
    pub to: End,
    /// The parts it goes through, in order: valves, a pump. Empty for a leak.
    pub through: Vec<usize>,
    pub moves: Moves,
    /// Where its flow is in [`PlantSnapshot::values`], in Torr·l/s: below 0
    /// while gas goes the other way. After it is its speed in l/s, which is 0
    /// for [`Moves::Set`].
    pub value: usize,
}

/// A path of a chamber, before the parts have their places.
#[derive(Clone, Copy)]
enum Route {
    Leak,
    /// By its gas line.
    Gas(usize),
    Vent,
    Rough,
    Turbo,
    Cryo,
    InsideLeak,
    Purge,
    Regen,
    Captured,
    Pump,
}

/// Everything the simulator models of a tool.
#[derive(Clone, Debug, PartialEq)]
pub struct PlantDescription {
    pub parts: Vec<Part>,
    /// Every way gas takes.
    pub paths: Vec<Path>,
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
    /// By [`Part::values`] and [`Path::value`].
    pub values: Box<[f64]>,
    pub faults: [Option<FaultInForce>; MAX_FAULTS],
    /// Faults sent through a handle and not set, for want of a slot, since
    /// the start.
    pub refused: u32,
}

impl PlantDescription {
    /// A snapshot of the right size, with every value 0.
    pub fn snapshot(&self) -> PlantSnapshot {
        let parts = self.parts.last().map_or(0, |p| p.values.end);
        PlantSnapshot {
            cycle: 0,
            values: vec![0.0; parts + 2 * self.paths.len()].into(),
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
#[derive(Clone, Copy, PartialEq)]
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

    /// Every way gas takes, by its chamber, always in the same order.
    fn routes(&self, see: &mut impl FnMut(usize, Route, Through)) {
        for (n, c) in self.chambers.iter().enumerate() {
            let set = |flow| Through { flow, speed: 0.0 };
            let f = &c.flows;
            see(n, Route::Leak, set(f.leak));
            for (m, line) in c.gas.iter().enumerate() {
                let flow = line.entering * TORR_L_PER_S_PER_SCCM * c.warmth;
                see(n, Route::Gas(m), set(flow));
            }
            see(n, Route::Vent, f.vent);
            see(n, Route::Rough, f.rough);
            if c.turbo.is_some() {
                see(n, Route::Turbo, f.turbo);
            }
            if c.cryo.is_some() {
                see(n, Route::Cryo, f.cryo);
            }
            if c.inside().is_some() {
                see(n, Route::InsideLeak, set(f.inside_leak));
                see(n, Route::Purge, f.purge);
                see(n, Route::Regen, f.regen);
                see(n, Route::Captured, f.captured);
            }
            see(n, Route::Pump, f.pump);
        }
    }

    /// Route `route` of chamber `n`, with its flow at `value`.
    fn path(&self, n: usize, route: Route, places: &[Place], value: usize) -> Path {
        let c = &self.chambers[n];
        let part = |place: Place| places.iter().position(|p| *p == place);
        // A chamber and its cryo pump are always among the parts.
        let own = part(Place::Chamber(n)).unwrap_or_default();
        let cryo = part(Place::Cryo(n)).unwrap_or_default();
        let air = End::Air(c.atmosphere);
        let (chamber, foreline) = (End::Chamber(own), End::Foreline(own));
        let valve = |n: usize| vec![Place::Actuator(n)];
        let inside = c.inside();
        let (from, to, through, moves) = match route {
            Route::Leak => (air, chamber, vec![], Moves::Set),
            Route::Gas(m) => {
                let line = &c.gas[m];
                let mfc = line.mfc.map(Place::Link).into_iter();
                let rest = [Place::Actuator(line.valve), Place::GasLine(n, m)];
                let through = mfc.chain(rest).collect();
                (End::GasSupply, chamber, through, Moves::Set)
            }
            Route::Vent => (air, chamber, valve(c.vent.0), Moves::Difference),
            Route::Rough => (chamber, foreline, valve(c.rough.0), Moves::Difference),
            Route::Turbo => {
                let mut through: Vec<Place> = Vec::new();
                through.extend(c.throttle.iter().map(|_| Place::Throttle(n)));
                if let Some(t) = &c.turbo {
                    through.push(Place::Actuator(t.gate));
                    through.push(Place::Pump(t.pump));
                    through.push(Place::Actuator(t.fore));
                }
                (chamber, foreline, through, Moves::Pump)
            }
            Route::Cryo => {
                let through = c.cryo.iter().map(|p| Place::Actuator(p.valve));
                let moves = match inside {
                    Some(_) => Moves::Difference,
                    None => Moves::Pump,
                };
                (chamber, End::CryoPump(cryo), through.collect(), moves)
            }
            Route::InsideLeak => (air, End::CryoPump(cryo), vec![], Moves::Set),
            Route::Purge => {
                let through = inside.map_or_else(Vec::new, |i| valve(i.purge.0));
                (air, End::CryoPump(cryo), through, Moves::Difference)
            }
            Route::Regen => {
                let through = inside.map_or_else(Vec::new, |i| valve(i.regen.0));
                (End::CryoPump(cryo), foreline, through, Moves::Difference)
            }
            Route::Captured => {
                let (from, to) = (End::CryoPump(cryo), End::CryoCold(cryo));
                (from, to, vec![], Moves::Pump)
            }
            Route::Pump => {
                let to = End::RoughingPump(own, c.pump_base);
                (foreline, to, vec![], Moves::Difference)
            }
        };
        Path {
            from,
            to,
            through: through.into_iter().filter_map(part).collect(),
            moves,
            value,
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
        self.routes(&mut |_, _, through| {
            for (value, slot) in [through.flow, through.speed].iter().zip(slots.by_ref()) {
                *slot = *value;
            }
        });
    }

    /// What is modelled of `bus`, the one this was made from. Not for the
    /// cyclic task: it allocates.
    pub fn describe(&self, bus: &ResolvedBus) -> PlantDescription {
        let mut parts: Vec<Part> = Vec::new();
        let mut places = Vec::new();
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
            places.push(place);
        });
        for (part, place) in parts.iter_mut().zip(&places) {
            part.belongs_to = self.owner(*place).and_then(|(owner, seat)| {
                let n = places.iter().position(|p| *p == owner)?;
                Some((n, seat))
            });
        }
        let mut paths = Vec::new();
        let after = parts.last().map_or(0, |p| p.values.end);
        self.routes(&mut |n, route, _| {
            let value = after + 2 * paths.len();
            paths.push(self.path(n, route, &places, value));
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
            paths,
        }
    }

    /// What `place` belongs to, and what it is to that. A valve or a pump
    /// that two chambers name belongs to the first.
    fn owner(&self, place: Place) -> Option<(Place, Seat)> {
        let mut chambers = self.chambers.iter().enumerate();
        match place {
            Place::Actuator(a) => chambers.find_map(|(n, c)| {
                let chamber = Place::Chamber(n);
                if c.vent.0 == a {
                    return Some((chamber, Seat::Vent));
                }
                if c.rough.0 == a {
                    return Some((chamber, Seat::Rough));
                }
                if let Some(t) = &c.turbo {
                    if t.gate == a {
                        return Some((chamber, Seat::Gate));
                    }
                    if t.fore == a {
                        return Some((chamber, Seat::Fore));
                    }
                }
                if let Some(p) = &c.cryo {
                    if p.valve == a {
                        return Some((chamber, Seat::Gate));
                    }
                    if let Some(i) = &p.inside {
                        if i.purge.0 == a {
                            return Some((Place::Cryo(n), Seat::Purge));
                        }
                        if i.regen.0 == a {
                            return Some((Place::Cryo(n), Seat::Regen));
                        }
                    }
                }
                let line = c.gas.iter().position(|g| g.valve == a)?;
                Some((Place::GasLine(n, line), Seat::GasValve))
            }),
            Place::Pump(p) => {
                let n = chambers.position(|(_, c)| c.turbo.as_ref().is_some_and(|t| t.pump == p));
                n.map(|n| (Place::Chamber(n), Seat::Pump))
            }
            Place::Cryo(n) => Some((Place::Chamber(n), Seat::Pump)),
            Place::Throttle(n) => Some((Place::Chamber(n), Seat::Throttle)),
            Place::GasLine(n, _) => Some((Place::Chamber(n), Seat::GasLine)),
            Place::Link(l) => chambers.find_map(|(n, c)| {
                let line = c.gas.iter().position(|g| g.mfc == Some(l))?;
                Some((Place::GasLine(n, line), Seat::Mfc))
            }),
            Place::Rf(g) => {
                let plasma = self.plasmas.iter().find(|p| p.generator == g)?;
                Some((Place::Chamber(plasma.chamber), Seat::Generator))
            }
            Place::Match(m) => Some((Place::Rf(self.matches[m].generator), Seat::Match)),
            Place::MatchCapacitor(m, _) => Some((Place::Match(m), Seat::Capacitor)),
            Place::Plasma(p) => Some((Place::Chamber(self.plasmas[p].chamber), Seat::Plasma)),
            Place::Gauge(n, m) => {
                let c = &self.chambers[n];
                let input = c.gauges().nth(m)?;
                if c.inside().is_some_and(|i| i.gauge.input == input) {
                    return Some((Place::Cryo(n), Seat::Gauge));
                }
                let foreline = c.fore_gauge.as_ref().is_some_and(|g| g.input == input);
                let seat = if foreline {
                    Seat::ForelineGauge
                } else {
                    Seat::Gauge
                };
                Some((Place::Chamber(n), seat))
            }
            Place::Chamber(_) | Place::Geneva(_) | Place::Drive(_) | Place::Instrument(_) => None,
        }
    }

    fn settings(place: Place, bus: &ResolvedBus) -> Vec<Setting> {
        let Place::Chamber(n) = place else {
            return Vec::new();
        };
        let c = &bus.sim_chambers[n];
        let mut settings = Vec::new();
        let mut add = |of, name, text| settings.push(Setting { of, name, text });
        let own = SettingOf::Itself;
        add(own, "Volume", format!("{} l", c.volume_l));
        add(own, "Leak", format!("{} Torr·l/s", c.leak));
        add(own, "Gas temperature", format!("{} °C", c.temperature_c));
        add(own, "Air outside", format!("{} Torr", c.atmosphere));
        add(own, "Vent, open", format!("{} l/s", c.vent.conductance));
        add(
            own,
            "Roughing line, open",
            format!("{} l/s", c.rough.conductance),
        );
        let line = SettingOf::Foreline;
        add(line, "Volume", format!("{} l", c.foreline.volume_l));
        add(line, "Leak", "none, it is not simulated".to_owned());
        if let Some(t) = &c.turbo {
            let text = format!("{} Torr", t.max_foreline);
            add(line, "The turbo stops pumping at", text);
        }
        let pump = SettingOf::RoughingPump;
        add(pump, "Speed", format!("{} l/s", c.foreline.pump_speed));
        add(
            pump,
            "Lowest pressure",
            format!("{} Torr", c.foreline.pump_base),
        );
        settings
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
            belongs_to: None,
            kind,
            target,
            name,
            details,
            settings: Self::settings(place, bus),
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

#[cfg(test)]
mod tests {
    use vc_config::{Catalogue, resolve};

    use super::*;

    fn describe(bus: &str) -> PlantDescription {
        let bus = resolve("bus.toml", bus, &Catalogue::builtin().unwrap()).unwrap();
        SimBackend::new(&bus, true).describe(&bus)
    }

    /// `name`, the part it belongs to, and as what.
    fn seat(plant: &PlantDescription, kind: PartKind, name: &str) -> Option<(PartKind, Seat)> {
        let mut parts = plant.parts.iter();
        let part = parts.find(|p| p.kind == kind && p.name == name).unwrap();
        part.belongs_to.map(|(n, s)| (plant.parts[n].kind, s))
    }

    #[test]
    fn a_part_belongs_to_a_chamber_in_the_end_or_is_an_other_part() {
        let rie = include_str!("../../../../tools/rie/bus.toml");
        let evaporator = include_str!("../../../../tools/evaporator/bus.toml");
        let heater = include_str!("../../../../tools/bench/heater/bus.toml");
        for text in [rie, evaporator, heater] {
            let plant = describe(text);
            for part in &plant.parts {
                let other = matches!(
                    part.kind,
                    PartKind::Chamber
                        | PartKind::Geneva
                        | PartKind::Drive
                        | PartKind::Contactor
                        | PartKind::Instrument
                        | PartKind::Actuator
                        | PartKind::Link
                );
                assert_eq!(part.belongs_to.is_none(), other, "{part:?}");
                let (mut top, mut steps) = (part, 0);
                while let Some((n, _)) = top.belongs_to {
                    top = &plant.parts[n];
                    steps += 1;
                    assert!(steps < 5, "{part:?} belongs to itself");
                }
                assert!(other || top.kind == PartKind::Chamber, "{part:?}");
            }
        }
    }

    #[test]
    fn each_part_of_the_demo_and_the_evaporator_has_its_seat() {
        use PartKind as K;
        let rie = describe(include_str!("../../../../tools/rie/bus.toml"));
        for (kind, name, owner, seat_there) in [
            (K::Valve, "do_h2.ch2", K::Chamber, Seat::Vent),
            (K::Valve, "do.ch1", K::Chamber, Seat::Rough),
            (K::Valve, "do.ch2", K::Chamber, Seat::Gate),
            (K::Valve, "do_h2.ch3", K::Chamber, Seat::Fore),
            (K::Valve, "do.ch3", K::GasLine, Seat::GasValve),
            (K::Pump, "do.ch5", K::Chamber, Seat::Pump),
            (
                K::ThrottleValve,
                "ai_apc.position",
                K::Chamber,
                Seat::Throttle,
            ),
            (K::Mfc, "ai_mfc.ar_flow", K::GasLine, Seat::Mfc),
            (K::GasLine, "ai_mfc.ar_flow", K::Chamber, Seat::GasLine),
            (K::Rf, "ai_rf.forward", K::Chamber, Seat::Generator),
            (K::Match, "relay_m.ch1", K::Rf, Seat::Match),
            (K::MatchCapacitor, "ai_m.tune", K::Match, Seat::Capacitor),
            (K::Plasma, "do.ch6", K::Chamber, Seat::Plasma),
            (K::Gauge, "ai.ch1.value", K::Chamber, Seat::Gauge),
            (K::Gauge, "ai.ch2.value", K::Chamber, Seat::ForelineGauge),
        ] {
            assert_eq!(seat(&rie, kind, name), Some((owner, seat_there)), "{name}");
        }
        let evaporator = describe(include_str!("../../../../tools/evaporator/bus.toml"));
        for (kind, name, owner, seat_there) in [
            (K::Valve, "do_108.hi_vac", K::Chamber, Seat::Gate),
            (K::Valve, "do_110.cryo_purge", K::CryoPump, Seat::Purge),
            (K::Valve, "do_108.regen", K::CryoPump, Seat::Regen),
            (
                K::CryoPump,
                "do_108.cryo_compressor",
                K::Chamber,
                Seat::Pump,
            ),
            (K::Gauge, "ai_101.cryo_gauge", K::CryoPump, Seat::Gauge),
        ] {
            assert_eq!(
                seat(&evaporator, kind, name),
                Some((owner, seat_there)),
                "{name}"
            );
        }
    }
}
