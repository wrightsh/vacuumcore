//! The reference, its points, and a trial (step 23.3).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use vc_api::behavior::{BehaviorId, Leaf, Owner, RecipeTable, RunStatus, SettingId, Tree};
use vc_bt::{Kind, MAX_NODES, NodeId, NodeStatus, ParamId, Time};
use vc_device::BusTime;
use vc_sim::Fault;

use crate::bench::{Bench, Case, Rig, TrialError};

/// A leaf that takes longer than this has points inside it.
const LONG_MS: u64 = 1000;
const INSIDE_PCT: [u64; 3] = [10, 50, 90];
/// How long after a success the point `after` is.
const AFTER_MS: u64 = 1000;
/// What a run is given beyond its reference's time and its longest time-out.
const MARGIN_MS: u64 = 60_000;
/// How long a run is watched after it has ended.
const DWELL_MS: u64 = 30_000;

/// A moment in the reference at which a fault is set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    /// Cycles from the one that starts the behavior; the fault is in force in
    /// this cycle. `before` is -1.
    pub cycle: i64,
    /// `before`, `n4`, `s2.n9+50%`, `after`.
    pub name: String,
}

/// A behavior with no fault, and what it gives its trials.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    /// In the order they come.
    pub points: Vec<Point>,
    /// The cycle of every name a point can have, also of those that share
    /// their cycle with a deeper node's.
    pub names: Vec<(String, i64)>,
    /// Cycles from its start to the one it succeeded in.
    pub cycles: u64,
    /// Cycles a trial may run.
    pub allowed: u64,
    /// Cycles it is watched after its end.
    pub dwell: u64,
}

/// How a trial's run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    /// `None` when it did not end in the time allowed.
    pub how: Option<RunStatus>,
    /// Cycles from its start.
    pub cycles: u64,
}

/// When a node was running: its number, its step, and its first and last
/// cycles.
struct Stretch {
    node: usize,
    step: Option<u8>,
    from: u64,
    to: u64,
}

impl Bench {
    /// Run `case` with no fault, twice: `watch` sees each cycle of the first,
    /// to the end of its dwell; the second is copied at each point, just
    /// before the cycle its fault is in force in.
    pub fn reference(
        &self,
        case: &Case,
        watch: impl FnMut(&Rig),
    ) -> Result<(Reference, Vec<Rig>), TrialError> {
        let (reference, copies, _) = self.reference_to_its_end(case, watch)?;
        Ok((reference, copies))
    }

    /// And the first of the two as its dwell leaves it.
    pub(crate) fn reference_to_its_end(
        &self,
        case: &Case,
        mut watch: impl FnMut(&Rig),
    ) -> Result<(Reference, Vec<Rig>, Rig), TrialError> {
        let ready = self.ready(case)?;
        let mut rig = ready.copy(self);
        // The cycle of the point `before`, which every trial has.
        rig.step(None);
        rig.start(self, &case.run)?;
        let mut seen = Nodes::default();
        let mut cycle = 0;
        watch(&rig);
        seen.look(&rig, case, cycle);
        while rig.status(&case.run).run.is_active() {
            rig.step(None);
            cycle += 1;
            watch(&rig);
            seen.look(&rig, case, cycle);
        }
        let how = rig.status(&case.run).run;
        if how != RunStatus::Succeeded {
            let behavior = self.name(&case.run);
            return Err(TrialError::NoReference { behavior, how });
        }
        let (points, names) = self.points(case, &seen.done, cycle);
        let reference = Reference {
            points,
            names,
            cycles: cycle,
            allowed: cycle + self.cycles(self.longest_timeout(case) + MARGIN_MS),
            dwell: self.cycles(DWELL_MS),
        };
        for _ in 0..reference.dwell {
            rig.step(None);
            watch(&rig);
        }
        let end = rig;

        let mut rig = ready;
        let mut copies = Vec::new();
        let mut next = -1;
        for point in &reference.points {
            while next < point.cycle {
                if next == 0 {
                    rig.start(self, &case.run)?;
                } else {
                    rig.step(None);
                }
                next += 1;
            }
            copies.push(rig.copy(self));
        }
        Ok((reference, copies, end))
    }

    /// One trial: `rig`, a copy at `point`, with `faults` set there. `watch`
    /// sees every cycle to the end of the dwell, where `rig` is left.
    pub fn trial(
        &self,
        case: &Case,
        to: (&Reference, &Point),
        rig: &mut Rig,
        faults: &[Fault],
        watch: impl FnMut(&Rig),
    ) -> Result<End, TrialError> {
        let faults: Vec<_> = faults.iter().map(|f| (to.1.cycle, *f)).collect();
        self.trial_in_turn(case, to, rig, &faults, watch)
    }

    /// The same with each fault set in a cycle of its own, at `point` or
    /// after it. One whose cycle comes after the dwell is never set.
    pub fn trial_in_turn(
        &self,
        case: &Case,
        (reference, point): (&Reference, &Point),
        rig: &mut Rig,
        faults: &[(i64, Fault)],
        mut watch: impl FnMut(&Rig),
    ) -> Result<End, TrialError> {
        // `next` is the next cycle to run.
        let mut next = point.cycle;
        if next < 0 {
            set(rig, faults, next)?;
            rig.step(None);
            watch(rig);
            next = 0;
        }
        if next == 0 {
            set(rig, faults, next)?;
            next = 1;
            match rig.start(self, &case.run) {
                Ok(()) => {}
                // The fault was there first, and the task takes no start: a
                // lost bus. It ended before it began.
                Err(TrialError::NotStarted { .. }) => {
                    watch(rig);
                    self.dwell(reference, rig, (faults, next), &mut watch)?;
                    let how = Some(rig.status(&case.run).run);
                    return Ok(End { how, cycles: 0 });
                }
                Err(e) => return Err(e),
            }
            watch(rig);
        }
        // The point `after` comes when the run has ended.
        let over = !rig.status(&case.run).run.is_active() && point.cycle > 0;
        while rig.status(&case.run).run.is_active() {
            if next.unsigned_abs() > reference.allowed {
                return Ok(End {
                    how: None,
                    cycles: next.unsigned_abs() - 1,
                });
            }
            set(rig, faults, next)?;
            let abort = rig.abort_held(self);
            rig.step(abort);
            watch(rig);
            next += 1;
        }
        let end = End {
            how: Some(rig.status(&case.run).run),
            cycles: match over {
                true => reference.cycles,
                false => next.unsigned_abs() - 1,
            },
        };
        self.dwell(reference, rig, (faults, next), &mut watch)?;
        Ok(end)
    }

    /// The dwell, from the cycle `next` on.
    fn dwell(
        &self,
        reference: &Reference,
        rig: &mut Rig,
        (faults, mut next): (&[(i64, Fault)], i64),
        watch: &mut impl FnMut(&Rig),
    ) -> Result<(), TrialError> {
        for _ in 0..reference.dwell {
            set(rig, faults, next)?;
            let abort = rig.abort_held(self);
            rig.step(abort);
            watch(rig);
            next += 1;
        }
        Ok(())
    }

    /// Where faults are set, by the rules of the goal's document. Two in one
    /// cycle are one, named by the deepest node; the second list has every
    /// name.
    fn points(
        &self,
        case: &Case,
        done: &[Stretch],
        cycles: u64,
    ) -> (Vec<Point>, Vec<(String, i64)>) {
        let tree = &self.tree_of(case.run.owner, case.run.behavior);
        let mut at: BTreeMap<i64, String> = BTreeMap::new();
        let mut first = std::collections::BTreeSet::new();
        // No run is as long as an i64 of cycles.
        let cycle = |c: u64| i64::try_from(c).unwrap_or(i64::MAX);
        let mut inside = Vec::new();
        let mut names = Vec::new();
        let last = done.iter().filter_map(|s| s.step).max();
        // The steps between the first and the last are run and not tried: in
        // the flow checks they are alike (row 14).
        let tried = |s: &&Stretch| s.step.is_none_or(|step| step == 0 || Some(step) == last);
        for s in done.iter().filter(tried) {
            if !first.insert((s.node, s.step)) {
                continue;
            }
            let name = match s.step {
                Some(step) => format!("s{}.n{}", step + 1, s.node),
                None => format!("n{}", s.node),
            };
            let long = s.to - s.from;
            if is_leaf(tree, s.node) && long > self.cycles(LONG_MS) {
                for pct in INSIDE_PCT {
                    inside.push((cycle(s.from + long * pct / 100), format!("{name}+{pct}%")));
                }
            }
            names.push((name.clone(), cycle(s.from)));
            // A node comes after its parent, so the deepest is kept.
            at.insert(cycle(s.from), name);
        }
        names.extend(inside.iter().map(|(cycle, name)| (name.clone(), *cycle)));
        for (cycle, name) in inside {
            at.entry(cycle).or_insert(name);
        }
        let ends = [
            ("before", -1),
            ("after", cycle(cycles + self.cycles(AFTER_MS))),
        ];
        for (name, cycle) in ends {
            names.push((name.to_owned(), cycle));
            at.insert(cycle, name.to_owned());
        }
        let points = at.into_iter();
        let points = points.map(|(cycle, name)| Point { cycle, name });
        (points.collect(), names)
    }

    pub(crate) fn tree_of(&self, owner: usize, behavior: BehaviorId) -> &Tree {
        &self.behaviors.owners[owner].behaviors[usize::from(behavior.0)].tree
    }

    /// The longest time-out of its nodes, in ms, and for a tool behavior of
    /// those it runs. A time from a recipe is the longest of its steps.
    fn longest_timeout(&self, case: &Case) -> u64 {
        let recipe = case.run.recipe.as_ref();
        let table = recipe.and_then(|r| r.table(vc_api::behavior::RecipeKey(0)));
        self.longest_of(case.run.owner, case.run.behavior, table.as_deref())
    }

    fn longest_of(&self, owner: usize, behavior: BehaviorId, table: Option<&RecipeTable>) -> u64 {
        let nodes = self.tree_of(owner, behavior).nodes().iter();
        nodes
            .map(|node| match node.kind {
                Kind::WaitUntil { timeout, .. } => self.time(owner, timeout, table),
                Kind::Leaf(Leaf::Command { timeout, .. }) => self.time(owner, timeout, table),
                Kind::Leaf(Leaf::Run { system, behavior }) => {
                    let mut owners = self.behaviors.owners.iter();
                    let place = owners.position(|o| o.owner == Owner::System(system));
                    place.map_or(0, |p| self.longest_of(p, behavior, table))
                }
                _ => 0,
            })
            .max()
            .unwrap_or(0)
    }

    fn time(&self, owner: usize, time: Option<Time>, table: Option<&RecipeTable>) -> u64 {
        match time {
            None => 0,
            Some(Time::Fixed(d)) => d.0 / 1_000_000,
            Some(Time::Param(p)) => table.map_or(0, |t| longest_step(t, p)),
            Some(Time::Setting(s)) => self.setting(owner, s).max(0.0) as u64,
        }
    }

    /// A setting as the task has it: as saved, or its default.
    pub(crate) fn setting(&self, owner: usize, setting: SettingId) -> f64 {
        let owner = &self.behaviors.owners[owner];
        let saved = self
            .settings
            .iter()
            .find(|e| owner.owner == Owner::System(e.system));
        let value = saved.and_then(|e| e.table.value(setting));
        let default = || owner.default_numbers().get(usize::from(setting.0)).copied();
        value.or_else(default).unwrap_or(0.0)
    }
}

fn set(rig: &mut Rig, faults: &[(i64, Fault)], cycle: i64) -> Result<(), TrialError> {
    for (_, fault) in faults.iter().filter(|(at, _)| *at == cycle) {
        rig.fault(*fault)?;
    }
    Ok(())
}

fn longest_step(table: &RecipeTable, param: ParamId) -> u64 {
    let steps = 0..table.steps();
    let values = steps.filter_map(|s| table.value(param, s));
    values.fold(0.0, f64::max) as u64
}

fn is_leaf(tree: &Tree, node: usize) -> bool {
    // A tree has at most MAX_NODES nodes, so it fits.
    tree.children(NodeId(node as u16)).next().is_none()
}

/// Which node of a behavior ran when, as its owner's status shows it.
struct Nodes {
    started: [Option<BusTime>; MAX_NODES],
    running: [Option<usize>; MAX_NODES],
    done: Vec<Stretch>,
}

impl Default for Nodes {
    fn default() -> Self {
        Self {
            started: [None; MAX_NODES],
            running: [None; MAX_NODES],
            done: Vec::new(),
        }
    }
}

impl Nodes {
    fn look(&mut self, rig: &Rig, case: &Case, cycle: u64) {
        let status = rig.status(&case.run);
        for n in 0..MAX_NODES {
            // A node is entered in the cycle its start says, also when it is
            // done in the same one.
            let entered = status.nodes[n] != NodeStatus::Idle
                && status.node_started[n] == rig.snapshot.now
                && self.started[n] != Some(status.node_started[n]);
            if entered {
                self.started[n] = Some(status.node_started[n]);
                self.running[n] = Some(self.done.len());
                self.done.push(Stretch {
                    node: n,
                    step: status.step,
                    from: cycle,
                    to: cycle,
                });
            }
            if let Some(open) = self.running[n] {
                self.done[open].to = cycle;
                if status.nodes[n] != NodeStatus::Running {
                    self.running[n] = None;
                }
            }
        }
    }
}

/// `work` done for each of `0..jobs` by `threads` threads, and the results in
/// order: which thread did what cannot be seen in them.
pub fn shared<T: Send>(jobs: usize, threads: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::with_capacity(jobs));
    std::thread::scope(|scope| {
        for _ in 0..threads.clamp(1, jobs.max(1)) {
            scope.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= jobs {
                        return;
                    }
                    let result = work(n);
                    let mut done = done.lock().unwrap_or_else(|e| e.into_inner());
                    done.push((n, result));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_else(|e| e.into_inner());
    done.sort_by_key(|(n, _)| *n);
    done.into_iter().map(|(_, result)| result).collect()
}
