//! Every trial of a tool, run and judged (step 23.6): a class for each point
//! of each cell, and a timeline for each cell that fails.

use std::sync::atomic::{AtomicUsize, Ordering};

use vc_sim::Fault;

use crate::authored::{Plan, Planned, PlannedCase};
use crate::document::{case_text, cell_text};
use crate::judge::{Judge, Tried};
use crate::{Class, shared};

/// What the trials of a tool gave.
pub struct Results {
    /// In the order of [`Plan::behaviors`].
    pub behaviors: Vec<BehaviorResult>,
    /// In the order of [`Plan::cases`].
    pub cases: Vec<CaseResult>,
}

pub struct BehaviorResult {
    pub name: String,
    pub tried: Tried,
    pub cells: Vec<Cell>,
}

/// One behavior against one fault with one value.
pub struct Cell {
    /// The fault's place in [`Plan::faults`].
    pub fault: usize,
    /// `chamber.g_chamber:leak=5`.
    pub name: String,
    pub sim_fault: String,
    pub set: Fault,
    /// At each point of the reference.
    pub points: Vec<Class>,
    /// Cycles of the longest of its runs that is Masked.
    pub longest_masked: u64,
    /// Of the first point with the cell's class, when that fails.
    pub timeline: Option<Timeline>,
}

impl Cell {
    pub fn class(&self) -> Class {
        // A reference has points: `before` and `after` are always there.
        Class::worst(self.points.iter().copied()).unwrap_or(Class::Masked)
    }

    /// The first point with the cell's class.
    pub fn worst_point(&self) -> usize {
        let class = self.class();
        let mut points = self.points.iter();
        points.position(|c| *c == class).unwrap_or(0)
    }
}

pub struct CaseResult {
    pub name: String,
    pub title: String,
    /// The behavior it runs.
    pub run: String,
    pub class: Class,
    pub timeline: Timeline,
}

/// What happened in one trial, from its first fault on.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    pub class: Class,
    /// Why it is in that class when it fails, in short: the same words for
    /// every cell with the same reasons.
    pub why: Vec<String>,
    /// The cycle from the behavior's start, and what happened.
    pub lines: Vec<(i64, String)>,
    /// What the judge found that belongs to no one cycle.
    pub found: Vec<String>,
    /// As the dwell left it, where that is not as with no fault: a device,
    /// what is true, and what it reads.
    pub left: Vec<String>,
}

impl Results {
    /// Run every trial of `plan` on `threads` threads. `progress` is told how
    /// many are done, and of how many, now and then. The results are the same
    /// whatever `threads` is.
    pub fn of(
        judge: &Judge<'_>,
        plan: &Plan,
        threads: usize,
        progress: impl Fn(usize, usize) + Sync,
    ) -> Result<Self, String> {
        let planned = &plan.behaviors;
        let tried = shared(planned.len(), threads, |n| {
            let tried = judge.reference(&planned[n]);
            tried.map_err(|e| e.to_string())
        });
        let tried: Vec<Tried> = tried.into_iter().collect::<Result<_, _>>()?;

        let mut behaviors = Vec::new();
        for (planned, tried) in planned.iter().zip(tried) {
            behaviors.push(BehaviorResult {
                name: planned.name.clone(),
                cells: judge.cells_of(plan, planned),
                tried,
            });
        }

        let mut jobs = Vec::new();
        for (b, behavior) in behaviors.iter().enumerate() {
            for c in 0..behavior.cells.len() {
                let points = 0..behavior.tried.reference.points.len();
                jobs.extend(points.map(|p| (b, c, p)));
            }
        }
        let done = AtomicUsize::new(0);
        let seen = shared(jobs.len(), threads, |n| {
            let (b, c, p) = jobs[n];
            let behavior = &behaviors[b];
            let seen = judge.trial(&behavior.tried, p, &[behavior.cells[c].set]);
            let done = done.fetch_add(1, Ordering::Relaxed) + 1;
            if done % PROGRESS == 0 || done == jobs.len() {
                progress(done, jobs.len());
            }
            seen.map(|s| (s.class(), s.cycles))
                .map_err(|e| e.to_string())
        });
        // In the order of `jobs`, so each cell gets its points in order.
        for ((b, c, _), seen) in jobs.iter().zip(seen) {
            let (class, cycles) = seen?;
            let cell = &mut behaviors[*b].cells[*c];
            cell.points.push(class);
            if class == Class::Masked {
                cell.longest_masked = cell.longest_masked.max(cycles);
            }
        }

        let mut failing = Vec::new();
        for (b, behavior) in behaviors.iter().enumerate() {
            let cells = behavior.cells.iter().enumerate();
            let cells = cells.filter(|(_, cell)| !cell.class().passes());
            failing.extend(cells.map(|(c, _)| (b, c)));
        }
        let timelines = shared(failing.len(), threads, |n| {
            let (b, c) = failing[n];
            let (tried, cell) = (&behaviors[b].tried, &behaviors[b].cells[c]);
            judge.timeline_at(tried, cell.worst_point(), cell.set, &cell.name)
        });
        for ((b, c), timeline) in failing.into_iter().zip(timelines) {
            behaviors[b].cells[c].timeline = Some(timeline?);
        }

        let cases = shared(plan.cases.len(), threads, |n| {
            judge.case(&plan.cases[n], &behaviors)
        });
        Ok(Self {
            behaviors,
            cases: cases.into_iter().collect::<Result<_, _>>()?,
        })
    }

    /// How many trials there were, but for the cases.
    pub fn trials(&self) -> usize {
        let cells = self.behaviors.iter().flat_map(|b| &b.cells);
        cells.map(|c| c.points.len()).sum()
    }
}

/// `progress` is called once in this many trials.
const PROGRESS: usize = 1000;

impl Judge<'_> {
    /// The cells of a behavior, not yet run.
    fn cells_of(&self, plan: &Plan, planned: &Planned) -> Vec<Cell> {
        let met = plan.faults.iter().enumerate();
        let met = met.filter(|(_, (f, _))| self.bench.meets(planned.case.run.owner, f));
        let cells = met.flat_map(|(n, (fault, values))| {
            values.iter().map(move |value| Cell {
                fault: n,
                name: fault.name(*value),
                sim_fault: fault.sim_fault(*value),
                set: fault.at(*value),
                points: Vec::new(),
                longest_masked: 0,
                timeline: None,
            })
        });
        cells.collect()
    }

    /// One cell of `plan` by its id, run now, as the document of `tool` has
    /// it: `chamber.pump_down / chamber.v_rough:stuck @ n4+50%`, or with no
    /// point the whole cell, or `chamber.pump_down / case <name>`.
    pub fn by_id(
        &self,
        plan: &Plan,
        id: &str,
        tool: &str,
        threads: usize,
    ) -> Result<String, String> {
        let found = self.find(plan, id, threads)?;
        self.found_text(&found, tool)
    }

    /// The trial that `id` names, up to its first fault. Of a whole cell that
    /// is the first point with the cell's class.
    pub(crate) fn find(&self, plan: &Plan, id: &str, threads: usize) -> Result<Found, String> {
        let (behavior, what) = id
            .split_once(" / ")
            .ok_or("a cell is `<behavior> / <fault> @ <point>`, or `<behavior> / case <name>`")?;
        if let Some(name) = what.strip_prefix("case ") {
            let mut all = plan.cases.iter();
            let case = all.find(|c| c.name == name && c.run.name == behavior);
            let case = case.ok_or(format!("`{behavior}` has no case `{name}`"))?;
            let wrong = |e: String| format!("case `{}`: {e}", case.name);
            let tried = self.reference(&case.run);
            let tried = tried.map_err(|e| wrong(e.to_string()))?;
            let (point, faults) = case_faults(case, &tried).map_err(wrong)?;
            return Ok(Found {
                id: id.to_owned(),
                behavior: behavior.to_owned(),
                tried,
                point,
                faults,
                what: Named::Case(case.clone()),
            });
        }
        let (fault, at) = match what.split_once(" @ ") {
            Some((fault, at)) => (fault, Some(at)),
            None => (what, None),
        };
        let mut all = plan.behaviors.iter();
        let planned = all.find(|b| b.name == behavior);
        let planned = planned.ok_or(format!("`{behavior}` is not tried"))?;
        let cells = self.cells_of(plan, planned).into_iter();
        let mut cell = { cells }
            .find(|c| c.name == fault)
            .ok_or(format!("`{fault}` is not tried on `{behavior}`"))?;
        let tried = self.reference(planned).map_err(|e| e.to_string())?;
        let points = &tried.reference.points;
        let point = match at {
            Some(at) => {
                let mut names = tried.reference.names.iter();
                let cycle = names.find(|(name, _)| name == at).map(|(_, c)| *c);
                let point = points.iter().position(|p| Some(p.cycle) == cycle);
                point.ok_or(format!("`{behavior}` has no point `{at}`"))?
            }
            None => {
                let classes = shared(points.len(), threads, |p| {
                    self.trial(&tried, p, &[cell.set]).map(|s| s.class())
                });
                let classes: Result<Vec<_>, _> = classes.into_iter().collect();
                cell.points = classes.map_err(|e| e.to_string())?;
                cell.worst_point()
            }
        };
        let at = &points[point];
        Ok(Found {
            id: format!("{behavior} / {} @ {}", cell.name, at.name),
            behavior: planned.name.clone(),
            faults: vec![(at.cycle, cell.set, cell.name.clone())],
            tried,
            point,
            what: Named::Cell(cell),
        })
    }

    /// What `find` found, with its timeline, as the document of `tool` has it.
    pub(crate) fn found_text(&self, found: &Found, tool: &str) -> Result<String, String> {
        let timeline = self.timeline(&found.tried, found.point, &found.faults)?;
        Ok(match &found.what {
            Named::Case(case) => case_text(self, &case_result(case, timeline), tool),
            Named::Cell(cell) => {
                let at = &found.tried.reference.points[found.point].name;
                cell_text(self, &found.behavior, cell, (at, &timeline), tool)
            }
        })
    }

    /// `set` at the point at `point`, with its timeline.
    pub fn timeline_at(
        &self,
        tried: &Tried,
        point: usize,
        set: Fault,
        name: &str,
    ) -> Result<Timeline, String> {
        let at = tried.reference.points[point].cycle;
        self.timeline(tried, point, &[(at, set, name.to_owned())])
    }

    /// A case written by hand, on the reference that `ran` has for it, or on
    /// one of its own.
    pub fn case(&self, case: &PlannedCase, ran: &[BehaviorResult]) -> Result<CaseResult, String> {
        let wrong = |e: String| format!("case `{}`: {e}", case.name);
        let own;
        let mut ran = ran.iter().map(|b| &b.tried);
        let tried = match ran.find(|t| t.case == case.run.case) {
            Some(tried) => tried,
            None => {
                let run = self.reference(&case.run);
                own = run.map_err(|e| wrong(e.to_string()))?;
                &own
            }
        };
        let (point, faults) = case_faults(case, tried).map_err(wrong)?;
        let timeline = self.timeline(tried, point, &faults).map_err(wrong)?;
        Ok(case_result(case, timeline))
    }
}

/// A trial found by its id.
pub(crate) struct Found {
    /// With its point, whether that was given or not.
    pub id: String,
    pub behavior: String,
    pub tried: Tried,
    pub point: usize,
    /// Each with its cycle and its name, the first of them at `point`.
    pub faults: Vec<(i64, Fault, String)>,
    pub what: Named,
}

pub(crate) enum Named {
    Cell(Cell),
    Case(PlannedCase),
}

fn case_result(case: &PlannedCase, timeline: Timeline) -> CaseResult {
    CaseResult {
        name: case.name.clone(),
        title: case.title.clone(),
        run: case.run.name.clone(),
        class: timeline.class,
        timeline,
    }
}

/// The point of the first fault of `case`, and each with its cycle.
#[allow(clippy::type_complexity)] // as `Judge::timeline` takes them
fn case_faults(
    case: &PlannedCase,
    tried: &Tried,
) -> Result<(usize, Vec<(i64, Fault, String)>), String> {
    let names = &tried.reference.names;
    let mut faults = Vec::new();
    for f in &case.faults {
        let at = names.iter().find(|(name, _)| *name == f.at);
        let (_, at) = at.ok_or_else(|| {
            format!(
                "`{}` has no point `{}`: a node that runs, in a recipe's first or last step, \
                 and a `pct` only of what lasts longer than 1 s",
                case.run.name, f.at
            )
        })?;
        faults.push((*at, f.fault, f.name.clone()));
    }
    faults.sort_by_key(|(at, ..)| *at);
    // A case has a fault, and a point is in the cycle of every name.
    let first = faults.first().map_or(-1, |(at, ..)| *at);
    let mut points = tried.reference.points.iter();
    let point = points.position(|p| p.cycle == first).unwrap_or(0);
    Ok((point, faults))
}
