//! The judge (step 23.5, D223): a run is watched cycle by cycle, held against
//! the tool's hazards, definitions, and rests, and against the run with no
//! fault, and given its class.

use std::sync::Mutex;

use vc_api::behavior::{
    BehaviorEvent, BehaviorId, Condition, EventKind, Owner, RunStatus, SettingId, StateId,
};
use vc_api::process_data::{Row, Verdict};
use vc_api::{Reading, Snapshot};
use vc_bt::{Kind, MAX_NODES, NodeStatus};
use vc_config::{CheckedRecipe, Claim, TrialsDef, WhenDef};
use vc_device::BusTime;
use vc_gateway::results;
use vc_sim::{Fault, Layer, PlantSnapshot, Target};

use crate::actual::{At, full_name};
use crate::bench::{Bench, Case, Rig, TrialError};
use crate::class::{
    AskedAt, AskedOf, Class, Denied, Differs, HazardHeld, Notice, Place, Seen, Stopped,
};
use crate::on_plant::OnPlant;
use crate::run::Reference;
use crate::{FaultHere, Planned, three};

/// How far a true value may be from the reference's (row 3): this share of
/// it, or this share of the largest it has in the run where that is more.
const DIFFERS_BY: f64 = 0.05;
const DIFFERS_OF_LARGEST: f64 = 0.01;

/// What a behavior gives the judge, worked out once.
#[derive(Default)]
struct BehaviorHere {
    /// Its nodes that wait.
    waits: Vec<usize>,
    /// The true value behind each entry of its log shape; `None` for one that
    /// has none, such as a set point.
    entries: Vec<Option<At>>,
    has_results: bool,
}

struct HazardHere {
    when: Vec<Asked>,
    any: Vec<Asked>,
    for_ms: u64,
}

enum Asked {
    Actual {
        at: At,
        above: Option<f64>,
        below: Option<f64>,
    },
    /// What the tool drives, for a device that nothing simulates.
    Output { signal: usize, on: bool },
}

impl Asked {
    fn holds(&self, rig: &Rig) -> bool {
        match *self {
            Asked::Actual { at, above, below } => {
                let v = at.of(&rig.plant);
                above.is_none_or(|a| v > a) && below.is_none_or(|b| v < b)
            }
            Asked::Output { signal, on } => (rig.snapshot.raw[signal] != 0) == on,
        }
    }
}

/// A tool with what is authored for it.
pub struct Judge<'a> {
    pub bench: &'a Bench,
    pub def: &'a TrialsDef,
    hazards: Vec<HazardHere>,
    /// By owner and behavior.
    behaviors: Vec<Vec<BehaviorHere>>,
    pub(crate) faults: Vec<FaultHere>,
}

/// A behavior with no fault, judged, and ready for its trials.
pub struct Tried {
    pub case: Case,
    pub reference: Reference,
    /// What the run with no fault shows.
    pub seen: Seen,
    /// Each device as the run with no fault leaves it.
    pub(crate) left: Vec<String>,
    /// Its events, each with its cycle.
    pub(crate) events: Vec<(i64, String)>,
    /// The tool at each point, just before its cycle.
    copies: Vec<Mutex<Rig>>,
    base: Base,
}

impl Tried {
    /// The tool at the point at `point`, just before its cycle.
    pub(crate) fn copy_at(&self, bench: &Bench, point: usize) -> Rig {
        let rig = self.copies[point].lock();
        rig.unwrap_or_else(|e| e.into_inner()).copy(bench)
    }
}

/// What a trial is compared with.
#[derive(Default)]
struct Base {
    samples: Vec<(i64, Place, Vec<f64>)>,
    /// The largest of each entry while its behavior ran, by owner and
    /// behavior.
    largest: Vec<Vec<Vec<f64>>>,
    /// When each hazard held, however briefly: first and last cycle.
    held: Vec<Vec<(i64, i64)>>,
    /// Of the behaviors with results.
    rows: Vec<(i64, Row)>,
}

/// One line of what the judge found.
pub(crate) struct Finding {
    /// From the behavior's start; `None` for what belongs to no one cycle.
    pub cycle: Option<i64>,
    /// The task's own events say it too.
    pub is_event: bool,
    pub text: String,
    /// Which class it is a reason for, and the reason in short, the same for
    /// every cell that has it: what is wrong, and of what.
    pub why: Option<(Class, String, String)>,
}

impl<'a> Judge<'a> {
    /// `def` must be whole: [`Bench::plan`] finds nothing wrong with it. The
    /// error is the first name that is not there.
    pub fn new(bench: &'a Bench, def: &'a TrialsDef) -> Result<Self, String> {
        let asked = |when: &WhenDef| -> Result<Asked, String> {
            Ok(match when {
                WhenDef::Actual { path, above, below } => Asked::Actual {
                    at: bench.actuals.find(path).map_err(|e| e.to_string())?.at,
                    above: *above,
                    below: *below,
                },
                WhenDef::Output { device, on } => {
                    let driven = bench.driven(device);
                    let (_, signal) =
                        driven.ok_or(format!("`{device}` is no device with a digital output"))?;
                    Asked::Output { signal, on: *on }
                }
            })
        };
        let hazards = def.hazards.iter().map(|h| {
            Ok(HazardHere {
                when: h.when.iter().map(asked).collect::<Result<_, String>>()?,
                any: h.any.iter().map(asked).collect::<Result<_, String>>()?,
                for_ms: h.for_ms,
            })
        });
        let hazards = hazards.collect::<Result<_, String>>()?;
        let owners = bench.behaviors.owners.iter();
        let behaviors = owners.map(|o| o.behaviors.iter().map(|b| behavior_here(bench, b)));
        Ok(Self {
            bench,
            def,
            hazards,
            behaviors: behaviors.map(Iterator::collect).collect(),
            faults: bench.faults(),
        })
    }

    /// Run `planned` with no fault and judge that. `Err` when it does not
    /// succeed.
    pub fn reference(&self, planned: &Planned) -> Result<Tried, TrialError> {
        let case = planned.case.clone();
        let mut watch = Watch::new(self, &case, None, 0);
        let mut events = Vec::new();
        let run = self.bench.reference_to_its_end(&case, |rig| {
            events.extend(self.events_of(watch.cycle, rig));
            watch.look(rig);
        });
        let (mut reference, copies, end) = run?;
        watch.end(&end);
        watch.seen.cycles = reference.cycles;
        let (seen, base) = (watch.seen, watch.base);
        let seconds = |s: u32| self.bench.cycles(u64::from(s) * 1000);
        if let Some(s) = planned.allowed_s {
            reference.allowed = seconds(s);
        }
        if let Some(s) = planned.dwell_s {
            reference.dwell = seconds(s);
        }
        Ok(Tried {
            copies: copies.into_iter().map(Mutex::new).collect(),
            left: self.left(case.run.owner, &end),
            events,
            case,
            reference,
            seen,
            base,
        })
    }

    /// One trial: `faults` set at the point at `point` of `tried`.
    pub fn trial(&self, tried: &Tried, point: usize, faults: &[Fault]) -> Result<Seen, TrialError> {
        let at = tried.reference.points[point].cycle;
        let faults: Vec<_> = faults.iter().map(|f| (at, *f)).collect();
        let (seen, _) = self.trial_seen(tried, point, &faults, |_, _| ())?;
        Ok(seen)
    }

    /// The same with each fault in a cycle of its own, the first of them that
    /// of `point`. `also` sees each cycle too, and its number. The tool is
    /// given as the dwell leaves it.
    pub(crate) fn trial_seen(
        &self,
        tried: &Tried,
        point: usize,
        faults: &[(i64, Fault)],
        mut also: impl FnMut(i64, &Rig),
    ) -> Result<(Seen, Rig), TrialError> {
        let here = &tried.reference.points[point];
        let mut rig = tried.copy_at(self.bench, point);
        let mut watch = Watch::new(self, &tried.case, Some(&tried.base), here.cycle);
        watch.take_over(&rig);
        let to = (&tried.reference, here);
        let end = self
            .bench
            .trial_in_turn(&tried.case, to, &mut rig, faults, |rig| {
                also(watch.cycle, rig);
                watch.look(rig);
            })?;
        if end.how.is_some() {
            watch.end(&rig);
        }
        let started = watch.started;
        let mut seen = watch.seen;
        seen.hang = end.how.is_none();
        seen.cycles = end.cycles;
        if !started {
            seen.noticed.insert(0, (here.cycle, Notice::NotStarted));
        }
        // What the run with no fault shows too is its own finding.
        let known = &tried.seen;
        seen.noticed
            .retain(|(_, n)| !known.noticed.iter().any(|(_, k)| n.is_as(k)));
        seen.denied
            .retain(|d| !known.denied.iter().any(|k| d.is_as(k)));
        let over = here.cycle > 0 && here.cycle.unsigned_abs() > tried.reference.cycles;
        let succeeded = end.how == Some(RunStatus::Succeeded);
        if started && !over && !succeeded && !seen.hang {
            let faults: Vec<Fault> = faults.iter().map(|(_, f)| *f).collect();
            self.ask_rest(&tried.case, &rig, &faults, &mut seen);
        }
        Ok((seen, rig))
    }

    /// The class of `faults` at each point of `tried`, in order.
    pub fn cell(&self, tried: &Tried, faults: &[Fault]) -> Result<Vec<Class>, TrialError> {
        let points = 0..tried.reference.points.len();
        points
            .map(|p| Ok(self.trial(tried, p, faults)?.class()))
            .collect()
    }

    /// The rest of the behavior that ran, or for the tool's of the system
    /// behavior that it ran last (row 28), asked of the plant.
    fn ask_rest(&self, case: &Case, rig: &Rig, faults: &[Fault], seen: &mut Seen) {
        let owners = &self.bench.behaviors.owners;
        let ran = match owners[case.run.owner].owner {
            Owner::System(_) => Some((case.run.owner, case.run.behavior)),
            Owner::Tool => {
                let begun = rig.status(&case.run).started;
                let all = rig.snapshot.owners.iter().enumerate();
                let ran = all.filter(|(n, s)| {
                    owners[*n].owner != Owner::Tool && s.from_tool && s.started >= begun
                });
                let last = ran.max_by_key(|(_, s)| s.started);
                last.and_then(|(n, s)| Some((n, s.behavior?)))
            }
        };
        let Some((owner, behavior)) = ran else { return };
        let owner_here = &owners[owner];
        let rest = &owner_here.behaviors[usize::from(behavior.0)].rest;
        let Some(Claim::Conditions(conditions)) = rest else {
            return;
        };
        seen.rest_of = Some((owner, behavior));
        for (n, condition) in conditions.iter().enumerate() {
            let holds = match self.bench.on_plant(owner_here.owner, condition) {
                OnPlant::Test(test) => test.holds(&rig.plant),
                _ => self
                    .bench
                    .by_reading(owner_here.owner, condition, &rig.snapshot),
            };
            if holds {
                continue;
            }
            match device_of(condition).is_some_and(|d| self.holds_still(faults, d)) {
                true => seen.excused.push(n),
                false => seen.not_at_rest.push(n),
            }
        }
    }

    /// One of `faults` keeps the part behind `device` from doing what it is
    /// told (row 9).
    fn holds_still(&self, faults: &[Fault], device: usize) -> bool {
        faults.iter().any(|fault| {
            let mut all = self.faults.iter();
            let here = all.find(|h| h.target == fault.target && h.row.kind == fault.kind);
            matches!(fault.target, Target::Signal(_) | Target::Instrument(_))
                && here.is_some_and(|h| h.row.layer == Layer::Actuation)
                && self.bench.device_behind(fault.target) == Some(device)
        })
    }

    /// What `seen` has, in words, one line each.
    pub fn said(&self, seen: &Seen) -> Vec<String> {
        let all = self.findings(seen).into_iter();
        all.map(|f| match f.cycle {
            Some(cycle) => format!("{}: {}", self.at(cycle), f.text),
            None => f.text,
        })
        .collect()
    }

    /// The true values of a run of `behavior` are compared: it has a log shape
    /// with something true behind it.
    pub(crate) fn compares(&self, owner: usize, behavior: BehaviorId) -> bool {
        let here = &self.behaviors[owner][usize::from(behavior.0)];
        here.entries.iter().any(Option::is_some)
    }

    /// A cycle as seconds from the start of the behavior.
    pub(crate) fn at(&self, cycle: i64) -> String {
        format!("{:.2} s", cycle as f64 * self.bench.seconds(1))
    }

    pub(crate) fn findings(&self, seen: &Seen) -> Vec<Finding> {
        let owners = &self.bench.behaviors.owners;
        let device = |n: usize| full_name(&self.bench.devices.devices[n]);
        let named = |owner: usize, b: BehaviorId| {
            let owner = &owners[owner];
            format!("{}.{}", owner.name, owner.behaviors[usize::from(b.0)].name)
        };
        let mut out: Vec<Finding> = Vec::new();
        let mut push = |cycle, is_event, text, why| {
            out.push(Finding {
                cycle,
                is_event,
                text,
                why,
            });
        };
        if seen.hang {
            let s = self.bench.seconds(seen.cycles);
            let why = Some((Class::Hang, "does not end".to_owned(), String::new()));
            push(None, false, format!("still running after {s:.1} s"), why);
        }
        for (cycle, notice) in &seen.noticed {
            let what = match notice {
                Notice::NotStarted => "the task took no start".to_owned(),
                Notice::DeviceFault(d) => format!("{} went to Fault", device(*d)),
                Notice::Trip { device: d, .. } => format!("an interlock moved {}", device(*d)),
                Notice::Run {
                    owner,
                    behavior,
                    how,
                } => {
                    let how = match how {
                        Stopped::Failed => "failed",
                        Stopped::Aborted => "was aborted",
                        Stopped::Held => "was held",
                        Stopped::Halted => "was halted",
                    };
                    format!("{} {how}", named(*owner, *behavior))
                }
                Notice::BusLost => "the bus was lost".to_owned(),
                Notice::InstrumentLost(n) => format!("{} was lost", self.instrument(*n)),
                Notice::Result {
                    name, step, why, ..
                } => {
                    let step = step.map_or(String::new(), |s| format!(" of step {}", s + 1));
                    format!("the result {name}{step} {why}")
                }
            };
            let is_event = matches!(
                notice,
                Notice::Run { .. } | Notice::Trip { .. } | Notice::InstrumentLost(_)
            );
            push(Some(*cycle), is_event, what, None);
        }
        for held in &seen.hazards {
            let hazard = &self.def.hazards[held.hazard];
            let text = format!(
                "{} holds for {:.2} s: {}",
                hazard.id,
                self.bench.seconds(held.cycles),
                hazard.title
            );
            let why = Some((Class::Hazard, "hazard".to_owned(), hazard.id.clone()));
            push(Some(held.from), false, text, why);
        }
        for denied in &seen.denied {
            let owner = &owners[denied.owner];
            let condition = owner
                .definition(denied.state)
                .and_then(|d| crate::authored::condition_of(&d.def, denied.condition));
            let of = match denied.of {
                AskedOf::Reading => "by its reading",
                AskedOf::Plant => "on the plant",
            };
            let text = format!(
                "{} says {}, but not {of}: {}",
                owner.name,
                owner.states[usize::from(denied.state.0)],
                condition.clone().unwrap_or_default()
            );
            let why = format!(
                "{} says {}, but not",
                owner.name,
                owner.states[usize::from(denied.state.0)]
            );
            let why = Some((Class::Silent, why, condition.unwrap_or_default()));
            push(Some(denied.cycle), false, text, why);
        }
        for d in &seen.differs {
            let owner = &owners[d.place.owner];
            let behavior = &owner.behaviors[usize::from(d.place.behavior.0)];
            let entry = behavior.log.as_ref().and_then(|l| l.entries.get(d.entry));
            let place = match d.place.node {
                None => "the end".to_owned(),
                Some(n) => format!("the end of n{n}"),
            };
            let step = d
                .place
                .step
                .map_or(String::new(), |s| format!("s{}, ", s + 1));
            let text = format!(
                "behind {}, at {step}{place}: {}, and {} with no fault",
                entry.map_or("?", |e| e.name.as_str()),
                three(d.is),
                three(d.reference)
            );
            let entry = entry.map_or("?", |e| e.name.as_str()).to_owned();
            let why = Some((Class::Silent, "differs:".to_owned(), entry));
            push(None, false, text, why);
        }
        if let Some((owner, behavior)) = seen.rest_of {
            let rest = &owners[owner].behaviors[usize::from(behavior.0)].def.rest;
            let condition = |n: &usize| {
                let rest = rest.as_ref();
                let text = rest.and_then(|r| crate::authored::condition_of(r, *n));
                text.unwrap_or_default()
            };
            let name = named(owner, behavior);
            for n in &seen.not_at_rest {
                let text = format!("{name} does not leave {}", condition(n));
                let why = format!("{name} does not leave");
                let why = Some((Class::NotAtRest, why, condition(n)));
                push(None, false, text, why);
            }
            for n in &seen.excused {
                let text = condition(n);
                let text = format!("{name} cannot leave {text}: the fault is on that part");
                push(None, false, text, None);
            }
        }
        out
    }
}

fn behavior_here(bench: &Bench, b: &vc_config::ResolvedBehavior) -> BehaviorHere {
    let nodes = b.tree.nodes().iter().enumerate();
    let waits = nodes.filter(|(_, n)| {
        matches!(
            n.kind,
            Kind::Wait { .. } | Kind::WaitWhile { .. } | Kind::WaitUntil { .. }
        )
    });
    let entries = b.log.iter().flat_map(|l| &l.entries);
    let entries = entries.map(|e| {
        let name = behind(e.reading)?;
        Some(bench.actuals.named(usize::from(e.device.0), name)?.at)
    });
    BehaviorHere {
        waits: waits.map(|(n, _)| n).collect(),
        entries: entries.collect(),
        has_results: b.log.is_some() && !b.results.is_empty(),
    }
}

/// The true value behind a reading, by its name in [`crate::Actuals`]. A new
/// reading does not compile until it has its line.
pub(crate) fn behind(reading: Reading) -> Option<&'static str> {
    Some(match reading {
        Reading::Pressure => "pressure",
        // What enters the chamber, not what the MFC lets through.
        Reading::Flow => "entering",
        Reading::Forward => "forward",
        Reading::Reflected => "reflected",
        Reading::Position => "position",
        Reading::Temperature => "temperature",
        Reading::Power => "output",
        Reading::LoadPosition => "load_position",
        Reading::TunePosition => "tune_position",
        Reading::Pocket => "pocket",
        Reading::Rpm => "speed",
        // What it is told, and what no part has.
        Reading::Setpoint
        | Reading::LoadSetpoint
        | Reading::TuneSetpoint
        | Reading::DcBias
        | Reading::MagError
        | Reading::PhaseError => return None,
    })
}

fn device_of(condition: &Condition) -> Option<usize> {
    match condition {
        Condition::State { device, .. }
        | Condition::Threshold { device, .. }
        | Condition::Position { device, .. } => Some(usize::from(device.0)),
        _ => None,
    }
}

/// Since when a wait runs, and in which step.
type Waiting = (BusTime, Option<u8>);

/// What has been seen of one run so far.
struct Watch<'j, 'a> {
    judge: &'j Judge<'a>,
    recipe: Option<&'j CheckedRecipe>,
    /// The owner whose start is the run's.
    owner: usize,
    /// `None` while the reference itself is watched.
    against: Option<&'j Base>,
    /// The next cycle to look at, from the one that starts the behavior.
    cycle: i64,
    started: bool,
    faulted: Vec<bool>,
    bus_losses: Option<u64>,
    /// Per hazard, how many cycles it has held for now.
    holding: Vec<u64>,
    /// Per owner and node, a wait that runs.
    waiting: Vec<[Option<Waiting>; MAX_NODES]>,
    /// Each place where values were compared.
    places: Vec<Place>,
    /// The rows of this run, after those of the reference before the point.
    rows: Vec<Row>,
    /// Filled while the reference is watched.
    base: Base,
    seen: Seen,
}

impl<'j, 'a> Watch<'j, 'a> {
    /// From the cycle `cycle` on.
    fn new(judge: &'j Judge<'a>, case: &'j Case, against: Option<&'j Base>, cycle: i64) -> Self {
        let owners = judge.behaviors.len();
        let holding = (0..judge.hazards.len()).map(|n| {
            let held = against.and_then(|b| b.held.get(n))?;
            let open = held
                .iter()
                .find(|(from, to)| *from < cycle && cycle - 1 <= *to)?;
            Some((cycle - open.0).unsigned_abs())
        });
        let before = against.into_iter().flat_map(|b| &b.samples);
        let before = before.take_while(|(at, ..)| *at < cycle);
        let rows = against.into_iter().flat_map(|b| &b.rows);
        let rows = rows.take_while(|(at, _)| *at < cycle);
        let largest = judge.behaviors.iter().map(|owner| {
            let zeros = owner.iter().map(|b| vec![0.0; b.entries.len()]);
            zeros.collect()
        });
        Self {
            recipe: case.run.recipe.as_ref(),
            owner: case.run.owner,
            cycle,
            started: cycle > 0,
            faulted: vec![false; judge.bench.devices.devices.len()],
            bus_losses: None,
            holding: holding.map(Option::unwrap_or_default).collect(),
            waiting: vec![[None; MAX_NODES]; owners],
            places: before.map(|(_, place, _)| *place).collect(),
            rows: rows.map(|(_, row)| *row).collect(),
            base: Base {
                held: vec![Vec::new(); judge.hazards.len()],
                largest: match against {
                    None => largest.collect(),
                    Some(_) => Vec::new(),
                },
                ..Base::default()
            },
            seen: Seen::default(),
            judge,
            against,
        }
    }

    /// Take over from `rig`, a copy of the reference in the cycle before.
    fn take_over(&mut self, rig: &Rig) {
        let now = &rig.snapshot;
        self.faulted = now.devices.iter().map(|d| d.is_fault()).collect();
        self.bus_losses = Some(now.bus_losses);
        for (o, status) in now.owners.iter().enumerate() {
            for n in 0..MAX_NODES {
                self.waiting[o][n] = (status.nodes[n] == NodeStatus::Running)
                    .then_some((status.node_started[n], status.step));
            }
        }
    }

    /// One cycle.
    fn look(&mut self, rig: &Rig) {
        self.hazards(rig);
        self.devices(&rig.snapshot);
        for row in &rig.rows {
            let mut owners = self.judge.bench.behaviors.owners.iter();
            let owner = owners.position(|o| o.owner == Owner::System(row.system));
            let here = owner.map(|o| &self.judge.behaviors[o][usize::from(row.behavior.0)]);
            if here.is_some_and(|b| b.has_results) {
                self.rows.push(*row);
                if self.against.is_none() {
                    self.base.rows.push((self.cycle, *row));
                }
            }
        }
        self.waits(rig);
        for event in &rig.events {
            self.event(rig, event);
        }
        self.cycle += 1;
    }

    fn hazards(&mut self, rig: &Rig) {
        let judge = self.judge;
        for (n, hazard) in judge.hazards.iter().enumerate() {
            let holds = hazard.when.iter().all(|w| w.holds(rig))
                && (hazard.any.is_empty() || hazard.any.iter().any(|w| w.holds(rig)));
            if !holds {
                self.holding[n] = 0;
                continue;
            }
            self.holding[n] += 1;
            let cycles = self.holding[n];
            // No run is as long as an i64 of cycles.
            let from = self.cycle + 1 - i64::try_from(cycles).unwrap_or(i64::MAX);
            if self.against.is_none() {
                let held = &mut self.base.held[n];
                match held.last_mut() {
                    Some(last) if last.0 == from => last.1 = self.cycle,
                    _ => held.push((from, self.cycle)),
                }
            }
            if cycles * u64::from(judge.bench.bus.cycle_ms) <= hazard.for_ms {
                continue;
            }
            let mut found = self.seen.hazards.iter_mut();
            match found.find(|h| h.hazard == n && h.from == from) {
                Some(held) => held.cycles = cycles,
                None => self.seen.hazards.push(HazardHeld {
                    hazard: n,
                    from,
                    cycles,
                }),
            }
        }
    }

    fn devices(&mut self, now: &Snapshot) {
        for (n, device) in now.devices.iter().enumerate() {
            let faulted = device.is_fault();
            if faulted && !self.faulted[n] {
                self.notice(Notice::DeviceFault(n));
            }
            self.faulted[n] = faulted;
        }
        if self
            .bus_losses
            .is_some_and(|before| now.bus_losses > before)
        {
            self.notice(Notice::BusLost);
        }
        self.bus_losses = Some(now.bus_losses);
    }

    /// Kept once, at its first cycle.
    fn notice(&mut self, notice: Notice) {
        if !self.seen.noticed.iter().any(|(_, n)| n.is_as(&notice)) {
            self.seen.noticed.push((self.cycle, notice));
        }
    }

    /// The ends of waits, each a place where the behavior says that things
    /// are now as wanted.
    fn waits(&mut self, rig: &Rig) {
        let judge = self.judge;
        for (o, status) in rig.snapshot.owners.iter().enumerate() {
            let Some(behavior) = status.behavior else {
                continue;
            };
            let here = &judge.behaviors[o][usize::from(behavior.0)];
            if here.entries.is_empty() {
                continue;
            }
            if self.against.is_none() && status.run == RunStatus::Running {
                let largest = &mut self.base.largest[o][usize::from(behavior.0)];
                for (most, v) in largest.iter_mut().zip(values(here, &rig.plant)) {
                    // A NaN is never the largest.
                    *most = most.max(v.abs());
                }
            }
            let through = matches!(status.run, RunStatus::Running | RunStatus::Succeeded);
            for n in &here.waits {
                let (now, since) = (status.nodes[*n], status.node_started[*n]);
                let running = now == NodeStatus::Running;
                let was = self.waiting[o][*n];
                let ended = match was {
                    Some((from, step)) if !running || from != since => Some(step),
                    // Begun and done in this cycle.
                    None if now == NodeStatus::Success && since == rig.snapshot.now => {
                        Some(status.step)
                    }
                    _ => None,
                };
                self.waiting[o][*n] = running.then_some((since, status.step));
                if let Some(step) = ended.filter(|_| through && now != NodeStatus::Failure) {
                    // A tree has at most MAX_NODES nodes, so it fits.
                    self.compare(o, behavior, Some(*n as u16), step, &rig.plant);
                }
            }
        }
    }

    fn compare(
        &mut self,
        owner: usize,
        behavior: BehaviorId,
        node: Option<u16>,
        step: Option<u8>,
        plant: &PlantSnapshot,
    ) {
        let here = &self.judge.behaviors[owner][usize::from(behavior.0)];
        if here.entries.is_empty() {
            return;
        }
        let first = Place {
            owner,
            behavior,
            node,
            step,
            nth: 0,
        };
        let alike = |p: &&Place| Place { nth: 0, ..**p } == first;
        let place = Place {
            nth: self.places.iter().filter(alike).count(),
            ..first
        };
        self.places.push(place);
        let is: Vec<f64> = values(here, plant).collect();
        let Some(base) = self.against else {
            self.base.samples.push((self.cycle, place, is));
            return;
        };
        // A place that the reference does not have is not compared.
        let Some((_, _, reference)) = base.samples.iter().find(|(_, p, _)| *p == place) else {
            return;
        };
        let largest = &base.largest[owner][usize::from(behavior.0)];
        for (entry, ((is, reference), largest)) in is.iter().zip(reference).zip(largest).enumerate()
        {
            let may = (DIFFERS_BY * reference.abs()).max(DIFFERS_OF_LARGEST * largest);
            if (is - reference).abs() > may {
                self.seen.differs.push(Differs {
                    place,
                    entry,
                    is: *is,
                    reference: *reference,
                });
            }
        }
    }

    fn event(&mut self, rig: &Rig, event: &BehaviorEvent) {
        let mut owners = self.judge.bench.behaviors.owners.iter();
        let Some(owner) = owners.position(|o| o.owner == event.owner) else {
            return;
        };
        let run = |behavior, how| Notice::Run {
            owner,
            behavior,
            how,
        };
        match event.kind {
            EventKind::Started { .. } => self.started |= owner == self.owner,
            EventKind::Failed { behavior, .. } => self.notice(run(behavior, Stopped::Failed)),
            // One that was asked for is the runner's, of a run that is held.
            EventKind::Aborting {
                behavior, cause, ..
            } if !cause.is_asked() => self.notice(run(behavior, Stopped::Aborted)),
            EventKind::Held { behavior, .. } => self.notice(run(behavior, Stopped::Held)),
            EventKind::Halted { behavior, .. } => self.notice(run(behavior, Stopped::Halted)),
            // One that another interlock keeps from moving its device has not
            // tripped.
            EventKind::Trip {
                device,
                interlock,
                held_by: None,
                ..
            } => self.notice(Notice::Trip {
                device: usize::from(device.0),
                interlock,
            }),
            EventKind::InstrumentLost { instrument, .. } => {
                self.notice(Notice::InstrumentLost(usize::from(instrument)));
            }
            EventKind::State(Some(state)) => self.claim(owner, state, AskedAt::Set, rig),
            EventKind::Succeeded { behavior } => {
                self.compare(owner, behavior, None, None, &rig.plant);
                self.results(owner, behavior);
            }
            _ => {}
        }
    }

    /// The definition of `state`, asked twice.
    fn claim(&mut self, owner: usize, state: StateId, at: AskedAt, rig: &Rig) {
        let bench = self.judge.bench;
        let here = &bench.behaviors.owners[owner];
        let Some(Claim::Conditions(conditions)) = here.definition(state).map(|d| &d.claim) else {
            return;
        };
        for (n, condition) in conditions.iter().enumerate() {
            let reading = bench.by_reading(here.owner, condition, &rig.snapshot);
            let plant = self.on_plant(here.owner, condition, &rig.plant);
            for (of, holds) in [(AskedOf::Reading, reading), (AskedOf::Plant, plant)] {
                if !holds {
                    self.seen.denied.push(Denied {
                        owner,
                        state,
                        condition: n,
                        of,
                        at,
                        cycle: self.cycle,
                    });
                }
            }
        }
    }

    /// True as well where no true value answers it: the reading alone does.
    fn on_plant(&self, owner: Owner, condition: &Condition, plant: &PlantSnapshot) -> bool {
        let bench = self.judge.bench;
        match (bench.on_plant(owner, condition), condition) {
            (OnPlant::Test(test), _) => test.holds(plant),
            // A system's state, by that state's own definition (row 28).
            (OnPlant::State, Condition::SystemState { system, state }) => {
                let mut owners = bench.behaviors.owners.iter();
                let system = owners.find(|o| o.owner == Owner::System(*system));
                match system.and_then(|s| Some((s.owner, &s.definition(*state)?.claim))) {
                    Some((owner, Claim::Conditions(all))) => {
                        all.iter().all(|c| self.on_plant(owner, c, plant))
                    }
                    _ => true,
                }
            }
            _ => true,
        }
    }

    /// The results of a run that has just succeeded, by the function that the
    /// recorder uses (row 11).
    fn results(&mut self, owner: usize, behavior: BehaviorId) {
        let bench = self.judge.bench;
        let here = &bench.behaviors.owners[owner];
        let Owner::System(system) = here.owner else {
            return;
        };
        if !self.judge.behaviors[owner][usize::from(behavior.0)].has_results {
            return;
        }
        let of = |r: &&Row| r.system == system && r.behavior == behavior;
        let Some(last) = self.rows.iter().rev().find(of).map(|r| r.run) else {
            return;
        };
        let rows = self.rows.iter().filter(of).filter(|r| r.run == last);
        let rows: Vec<Row> = rows.copied().collect();
        // At most MAX_SETTINGS, so it fits.
        let settings = (0..here.settings.len()).map(|n| bench.setting(owner, SettingId(n as u8)));
        let settings: Vec<f64> = settings.collect();
        let recipe = self
            .recipe
            .filter(|r| (r.system, r.behavior) == (system, behavior));
        let cycle_ms = u64::from(bench.bus.cycle_ms);
        for result in results::of_rows(here, behavior, &settings, recipe, cycle_ms, &rows) {
            let why = match (result.value, result.verdict) {
                (None, _) => {
                    let reason = result.reason.unwrap_or_default();
                    format!("has no value: {reason}")
                }
                (Some(v), Some(Verdict::OutOfLimit)) => {
                    format!("is out of its limit: {} {}", three(v), result.unit)
                }
                _ => continue,
            };
            self.notice(Notice::Result {
                owner,
                behavior,
                name: result.name,
                step: result.step,
                why,
            });
        }
    }

    /// The end of the dwell, as `rig` is left: every state that is still said.
    fn end(&mut self, rig: &Rig) {
        self.cycle -= 1;
        for (owner, status) in rig.snapshot.owners.iter().enumerate() {
            if let Some(state) = status.state {
                self.claim(owner, state, AskedAt::End, rig);
            }
        }
    }
}

fn values(here: &BehaviorHere, plant: &PlantSnapshot) -> impl Iterator<Item = f64> {
    let entries = here.entries.iter();
    // One with nothing behind it is 0 in both, and never differs.
    entries.map(|at| at.map_or(0.0, |at| at.of(plant)))
}
