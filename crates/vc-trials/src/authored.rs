//! What is authored for a tool, held against the tool (step 23.4): every name
//! in `trials.toml`, and that nothing is missing there or in the behavior
//! files. All problems are given, not the first.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use vc_api::behavior::{Leaf, Owner, StateId, Tree};
use vc_bt::{Kind, NodeId};
use vc_config::{
    ALL, CaseAt, CheckedRecipe, Claim, ClaimDef, ConditionDef, DeviceSpec, HazardDef, NodeAt,
    Number, OwnerBehaviors, TrialsDef, Untried, WhenDef,
};
use vc_sim::{Fault, SimBackend};

use crate::actual::full_name;
use crate::{Bench, Case, FaultHere, TrialError};

/// One behavior to try, from where, and on what.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    /// `chamber.pump_down`, or with a recipe `chamber.process[descum]`.
    pub name: String,
    pub case: Case,
    pub allowed_s: Option<u32>,
    pub dwell_s: Option<u32>,
}

/// A case written by hand: a behavior, and each fault with its place in time.
#[derive(Clone, Debug, PartialEq)]
pub struct PlannedCase {
    pub name: String,
    pub title: String,
    pub run: Planned,
    pub faults: Vec<PlannedFault>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedFault {
    /// The name of its point, as [`crate::Reference::names`] has it.
    pub at: String,
    pub fault: Fault,
    /// By its device, and as `--sim-fault` takes it.
    pub name: String,
    pub sim_fault: String,
}

/// What the trials of a tool are, by its files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub behaviors: Vec<Planned>,
    /// Each fault that is tried, and at which values.
    pub faults: Vec<(FaultHere, Vec<Option<f64>>)>,
    /// What is not, and why.
    pub untried: Vec<(String, String)>,
    pub cases: Vec<PlannedCase>,
}

impl Plan {
    /// How many faults behavior `n` meets, a value counted as one.
    pub fn met(&self, bench: &Bench, n: usize) -> usize {
        let owner = self.behaviors[n].case.run.owner;
        let met = self.faults.iter().filter(|(f, _)| bench.meets(owner, f));
        met.map(|(_, values)| values.len()).sum()
    }
}

impl Bench {
    /// What `def` plans, with `recipes` by name, and everything that is wrong
    /// or missing. The plan is whole only with no problem.
    pub fn plan(
        &self,
        def: &TrialsDef,
        recipes: &[(String, CheckedRecipe)],
    ) -> (Plan, Vec<String>) {
        let mut problems = Vec::new();
        let mut plan = Plan::default();
        self.plan_behaviors(def, recipes, &mut plan, &mut problems);
        self.plan_faults(def, &mut plan, &mut problems);
        self.check_hazards(def, &mut problems);
        self.plan_cases(def, recipes, &mut plan, &mut problems);
        self.check_claims(&mut problems);
        (plan, problems)
    }

    /// The case of `behavior` on `recipe`, from what `from` leaves.
    fn case_of(
        &self,
        behavior: &str,
        recipe: Option<&str>,
        from: &[String],
        recipes: &[(String, CheckedRecipe)],
    ) -> Result<Case, String> {
        let said = |e: TrialError| e.to_string();
        let checked = match recipe {
            None => None,
            Some(name) => {
                let found = recipes.iter().find(|(n, _)| n == name);
                Some(&found.ok_or(format!("there is no recipe `{name}`"))?.1)
            }
        };
        let run = self.start(behavior, checked.cloned()).map_err(said)?;
        if let Some(recipe) = checked {
            let owner = self.owner(&run);
            let takes = &owner.behaviors[usize::from(run.behavior.0)];
            let own = (owner.owner, run.behavior);
            let target = match takes.passes {
                Some(t) => (Owner::System(t.system), t.behavior),
                None => own,
            };
            if target != (Owner::System(recipe.system), recipe.behavior) {
                return Err(format!(
                    "recipe `{}` is not for it",
                    recipe_name(recipes, recipe)
                ));
            }
        }
        let from: Result<Vec<_>, _> = from.iter().map(|b| self.start(b, None)).collect();
        Ok(Case {
            from: from.map_err(said)?,
            run,
        })
    }

    fn plan_behaviors(
        &self,
        def: &TrialsDef,
        recipes: &[(String, CheckedRecipe)],
        plan: &mut Plan,
        problems: &mut Vec<String>,
    ) {
        let untried = |name: &str| {
            let mut all = def.untried.iter();
            all.find(|u| matches!(&u.what, Untried::Behavior(b) if b == name))
        };
        let names = self.behaviors.owners.iter().flat_map(|o| {
            let behaviors = o.behaviors.iter();
            behaviors.map(|b| format!("{}.{}", o.name, b.name))
        });
        let names: Vec<String> = names.collect();
        for name in &names {
            let rows: Vec<_> = def.trials.iter().filter(|t| t.behavior == *name).collect();
            if let Some(untried) = untried(name) {
                if !rows.is_empty() {
                    problems.push(format!("`{name}` has a trial and is untried"));
                }
                plan.untried.push((name.clone(), untried.why.clone()));
                continue;
            }
            // With no row it is tried from the tool as it starts.
            let alone = vc_config::TrialDef {
                behavior: name.clone(),
                recipe: None,
                from: Vec::new(),
                allowed_s: None,
                dwell_s: None,
            };
            let rows = if rows.is_empty() { vec![&alone] } else { rows };
            for (n, row) in rows.iter().enumerate() {
                if rows[..n].iter().any(|other| other.recipe == row.recipe) {
                    problems.push(format!("`{name}` has two trials alike"));
                }
                match self.case_of(name, row.recipe.as_deref(), &row.from, recipes) {
                    Ok(case) => plan.behaviors.push(Planned {
                        name: planned_name(name, row.recipe.as_deref()),
                        case,
                        allowed_s: row.allowed_s,
                        dwell_s: row.dwell_s,
                    }),
                    Err(e) => problems.push(format!("trial of `{name}`: {e}")),
                }
            }
        }
        let rows = def.trials.iter().map(|t| &t.behavior);
        let left = def.untried.iter().filter_map(|u| match &u.what {
            Untried::Behavior(b) => Some(b),
            Untried::Fault { .. } => None,
        });
        for name in rows.chain(left).filter(|n| !names.contains(*n)) {
            problems.push(format!("there is no behavior `{name}`"));
        }
    }

    fn plan_faults(&self, def: &TrialsDef, plan: &mut Plan, problems: &mut Vec<String>) {
        let mut sim = SimBackend::new(&self.bus, true);
        let all = self.faults();
        let mut used = BTreeSet::new();
        // The line for a fault: the one that names it, else the one for all.
        fn line<'a, T>(
            lines: &'a [T],
            of: impl Fn(&'a T) -> Option<(&'a [String], &'a str)>,
            fault: &FaultHere,
        ) -> Option<(usize, bool)> {
            let kind = fault.row.kind.name();
            let has = |on: &str| {
                lines.iter().position(|l| {
                    of(l).is_some_and(|(o, k)| k == kind && o.iter().any(|x| x == on))
                })
            };
            has(&fault.on)
                .map(|n| (n, true))
                .or_else(|| has(ALL).map(|n| (n, false)))
        }
        for fault in all {
            let name = fault.name(None);
            if let Some(why) = &fault.left_out {
                plan.untried.push((name, why.to_string()));
                continue;
            }
            let given = line(&def.faults, |f| Some((&f.on[..], &f.fault)), &fault);
            let untried = line(
                &def.untried,
                |u| match &u.what {
                    Untried::Fault { on, fault } => Some((&on[..], fault)),
                    Untried::Behavior(_) => None,
                },
                &fault,
            );
            // Of two lines the one that names it counts; both do not.
            let untried = match (untried, given) {
                (Some((n, true)), Some((_, true))) => {
                    problems.push(format!("`{name}` has values and is untried"));
                    Some(n)
                }
                (Some((_, false)), Some((_, true))) | (None, _) => None,
                (Some((n, _)), _) => Some(n),
            };
            if let Some(n) = untried {
                used.insert(("untried", n));
                plan.untried.push((name, def.untried[n].why.clone()));
                continue;
            }
            let values = match (given, fault.own_values(self)) {
                (Some((n, _)), own) => {
                    used.insert(("fault", n));
                    if own == Some(&[None]) {
                        problems.push(format!("`{name}` takes no value"));
                        continue;
                    }
                    def.faults[n].values.iter().map(|v| Some(*v)).collect()
                }
                (None, Some(own)) => own.to_vec(),
                (None, None) if fault.row.model == vc_sim::Model::Input => {
                    // An analog input is not forced unless a line asks.
                    let why = "an analog input is forced only where a line asks";
                    plan.untried.push((name, why.to_owned()));
                    continue;
                }
                (None, None) => {
                    problems.push(format!(
                        "`{name}` takes a value: give it `values`, or say why it is untried"
                    ));
                    continue;
                }
            };
            for value in &values {
                if let Err(e) = sim.set_fault(fault.at(*value)) {
                    problems.push(format!("`{}`: {e}", fault.name(*value)));
                }
                sim.clear_faults();
            }
            plan.faults.push((fault, values));
        }
        let lines = (0..def.faults.len()).map(|n| ("fault", n));
        let left = def.untried.iter().enumerate();
        let left = left.filter(|(_, u)| matches!(u.what, Untried::Fault { .. }));
        for (list, n) in lines.chain(left.map(|(n, _)| ("untried", n))) {
            if !used.contains(&(list, n)) {
                let (on, fault) = match (list, def.untried.get(n).map(|u| &u.what)) {
                    ("untried", Some(Untried::Fault { on, fault })) => (on, fault),
                    _ => (&def.faults[n].on, &def.faults[n].fault),
                };
                problems.push(format!(
                    "the line for `{fault}` on `{}` is for nothing the simulator has, or \
                     another line is there first",
                    on.join("`, `")
                ));
            }
        }
        // And each name of a line that is used for another of its names.
        let known: BTreeSet<(String, &str)> = self
            .faults()
            .into_iter()
            .map(|f| (f.on.clone(), f.row.kind.name()))
            .collect();
        let lines = def.faults.iter().map(|f| (&f.on, &f.fault));
        let left = def.untried.iter().filter_map(|u| match &u.what {
            Untried::Fault { on, fault } => Some((on, fault)),
            Untried::Behavior(_) => None,
        });
        for (on, fault) in lines.chain(left).filter(|(on, _)| on.len() > 1) {
            for one in on {
                if !known.contains(&(one.clone(), fault.as_str())) {
                    problems.push(format!("`{one}` has no fault `{fault}`"));
                }
            }
        }
    }

    fn check_hazards(&self, def: &TrialsDef, problems: &mut Vec<String>) {
        if def.hazards.is_empty() {
            problems.push("no hazard is written".to_owned());
        }
        for hazard in &def.hazards {
            for when in hazard.when.iter().chain(&hazard.any) {
                let wrong = match when {
                    WhenDef::Actual { path, .. } => {
                        self.actuals.find(path).err().map(|e| e.to_string())
                    }
                    WhenDef::Output { device, .. } => match self.driven(device) {
                        None => Some(format!("`{device}` is no device with a digital output")),
                        Some((n, _)) if !self.actuals.of(n).is_empty() => Some(format!(
                            "`{device}` is simulated: name its actual value, not its output"
                        )),
                        Some(_) => None,
                    },
                };
                problems.extend(wrong.map(|w| format!("hazard `{}`: {w}", hazard.id)));
            }
        }
    }

    /// The place of the device called `name`, and the output that switches it,
    /// if it is one that is on or off.
    pub(crate) fn driven(&self, name: &str) -> Option<(usize, usize)> {
        let mut all = self.devices.devices.iter();
        let n = all.position(|d| full_name(d) == name)?;
        match &self.devices.devices[n].spec {
            DeviceSpec::Valve { output, .. }
            | DeviceSpec::TwoPosition { output, .. }
            | DeviceSpec::Contactor { output, .. }
            | DeviceSpec::TurboPump { output, .. }
            | DeviceSpec::RfGenerator { rf_on: output, .. }
            | DeviceSpec::CryoPump {
                compressor: output, ..
            } => Some((n, *output)),
            _ => None,
        }
    }

    fn plan_cases(
        &self,
        def: &TrialsDef,
        recipes: &[(String, CheckedRecipe)],
        plan: &mut Plan,
        problems: &mut Vec<String>,
    ) {
        let mut sim = SimBackend::new(&self.bus, true);
        let all = self.faults();
        for case in &def.cases {
            let name = &case.name;
            let recipe = case.recipe.as_deref();
            let checked = match self.case_of(&case.behavior, recipe, &case.from, recipes) {
                Ok(checked) => checked,
                Err(e) => {
                    problems.push(format!("case `{name}`: {e}"));
                    continue;
                }
            };
            let owner = self.owner(&checked.run);
            let titles = &owner.behaviors[usize::from(checked.run.behavior.0)].titles;
            let mut faults = Vec::new();
            for f in &case.faults {
                let at = match &f.at {
                    CaseAt::End(end) => Ok(end.clone()),
                    CaseAt::Node(at) => point_of(titles, at),
                };
                let mut found = all.iter();
                let here = found.find(|h| h.on == f.on && h.row.kind.name() == f.fault);
                let wrong = match here {
                    None => Some(format!("`{}` has no fault `{}`", f.on, f.fault)),
                    Some(here) => {
                        let fault: Fault = here.at(f.value);
                        let refused = sim.set_fault(fault).err();
                        if let (None, Ok(at)) = (&refused, &at) {
                            faults.push(PlannedFault {
                                at: at.clone(),
                                fault,
                                name: here.name(f.value),
                                sim_fault: here.sim_fault(f.value),
                            });
                        }
                        refused.map(|e| format!("`{}`: {e}", here.name(f.value)))
                    }
                };
                for wrong in wrong.into_iter().chain(at.err()) {
                    problems.push(format!("case `{name}`: {wrong}"));
                }
            }
            sim.clear_faults();
            plan.cases.push(PlannedCase {
                name: name.clone(),
                title: case.title.clone(),
                run: Planned {
                    name: planned_name(&case.behavior, recipe),
                    case: checked,
                    allowed_s: None,
                    dwell_s: None,
                },
                faults,
            });
        }
    }

    /// Every state that a success ends on is defined, and every system
    /// behavior has its rest: conditions, or a `none` with its reason.
    fn check_claims(&self, problems: &mut Vec<String>) {
        for owner in &self.behaviors.owners {
            // The behaviors that end on each state.
            let mut ends: BTreeMap<_, Vec<String>> = BTreeMap::new();
            for b in &owner.behaviors {
                let (states, _) = ends_on(&b.tree, NodeId(0));
                for state in states {
                    let all = ends.entry(state).or_default();
                    all.push(format!("`{}.{}`", owner.name, b.name));
                }
                if owner.owner != Owner::Tool && b.rest.is_none() {
                    problems.push(format!(
                        "`{}.{}` has no `rest`: what it leaves when it fails or is aborted",
                        owner.name, b.name
                    ));
                }
            }
            for (state, by) in ends {
                if owner.definition(StateId(state)).is_none() {
                    problems.push(format!(
                        "state `{}` of `{}` has no definition, and a success of {} ends on it",
                        owner.states[usize::from(state)],
                        owner.name,
                        by.join(", ")
                    ));
                }
            }
        }
    }
}

fn planned_name(behavior: &str, recipe: Option<&str>) -> String {
    match recipe {
        Some(recipe) => format!("{behavior}[{recipe}]"),
        None => behavior.to_owned(),
    }
}

/// The name of the point that a case means, by the titles of the nodes.
fn point_of(titles: &[String], at: &NodeAt) -> Result<String, String> {
    let mut all = titles.iter().enumerate();
    let mut found = all.by_ref().filter(|(_, t)| **t == at.node);
    let node = found
        .next()
        .map(|(n, _)| n)
        .ok_or(format!("no node is titled `{}`", at.node))?;
    if found.next().is_some() {
        let n = 2 + found.count();
        return Err(format!("{n} nodes are titled `{}`", at.node));
    }
    let step = at.step.map_or(String::new(), |s| format!("s{s}."));
    let pct = at.pct.map_or(String::new(), |p| format!("+{p}%"));
    Ok(format!("{step}n{node}{pct}"))
}

fn recipe_name<'a>(recipes: &'a [(String, CheckedRecipe)], recipe: &CheckedRecipe) -> &'a str {
    let found = recipes.iter().find(|(_, r)| r == recipe);
    found.map_or("?", |(name, _)| name)
}

/// The states that `node` can have set last when it succeeds, and whether it
/// can succeed without setting one.
fn ends_on(tree: &Tree, node: NodeId) -> (BTreeSet<u8>, bool) {
    let Some(n) = tree.node(node) else {
        return (BTreeSet::new(), true);
    };
    let mut out = BTreeSet::new();
    let children: Vec<NodeId> = tree.children(node).collect();
    match n.kind {
        Kind::Leaf(Leaf::SetState(state)) => (BTreeSet::from([state.0]), false),
        // The last one to set a state, and those before it as long as it may
        // set none.
        Kind::Sequence | Kind::All => {
            for child in children.iter().rev() {
                let (states, may_not) = ends_on(tree, *child);
                out.extend(states);
                if !may_not {
                    return (out, false);
                }
            }
            (out, true)
        }
        // Any one of them.
        Kind::Selector | Kind::Parallel => {
            let mut any = false;
            for child in children {
                let (states, may_not) = ends_on(tree, child);
                out.extend(states);
                any |= may_not;
            }
            (out, any)
        }
        // A `hold`'s first child is what it runs; its `on_hold` ends nothing.
        Kind::Hold { .. } | Kind::Repeat { .. } | Kind::Invert | Kind::Steps => {
            let child = children.first();
            child.map_or((out, true), |c| ends_on(tree, *c))
        }
        _ => (out, true),
    }
}

/// What is authored, in words, for the person who approves it.
pub fn authored_text(bench: &Bench, def: &TrialsDef, plan: &Plan) -> String {
    let mut out = "Hazards: what must not hold, whatever runs and whatever is broken\n".to_owned();
    for h in &def.hazards {
        out += "\n";
        for line in hazard_lines(bench, h) {
            let _ = writeln!(out, "  {line}");
        }
    }
    for owner in &bench.behaviors.owners {
        for (title, lines) in owner_claims(bench, owner) {
            let _ = writeln!(out, "\n{title}");
            for line in lines {
                let _ = writeln!(out, "  {line}");
            }
        }
    }
    let _ = writeln!(out, "\nTried");
    for (n, b) in plan.behaviors.iter().enumerate() {
        let faults = plan.met(bench, n);
        let from = from_text(bench, &b.case);
        let _ = writeln!(out, "  {:<32} {faults:>3} faults, from {from}", b.name);
    }
    let _ = writeln!(out, "\nFaults that take a value, and the values");
    for (name, values) in valued(bench, plan) {
        let _ = writeln!(out, "  {name:<44} {values}");
    }
    let _ = writeln!(out, "\nNot tried");
    for (why, all) in reasons(plan) {
        let what = match all.len() {
            0..=3 => all.join(", "),
            n => format!("{n} faults, such as {}", all[0]),
        };
        let _ = writeln!(out, "  {what}: {why}");
    }
    if !def.unseen.is_empty() {
        let _ = writeln!(out, "\nHazards that the simulator cannot show");
    }
    for unseen in &def.unseen {
        let _ = writeln!(out, "  {}: {}", unseen.title, unseen.why);
    }
    if !def.cases.is_empty() {
        let _ = writeln!(out, "\nCases written by hand");
    }
    for case in &def.cases {
        let _ = writeln!(out, "  {}: {}", case.name, case.title);
    }
    out
}

/// A hazard in words, its conditions indented.
pub(crate) fn hazard_lines(bench: &Bench, h: &HazardDef) -> Vec<String> {
    let time = match h.for_ms {
        0 => "never".to_owned(),
        ms => format!("not for longer than {} s", ms as f64 / 1000.0),
    };
    let mut out = vec![format!("{}  {}: {time}", h.id, h.title)];
    out.extend(h.when.iter().map(|w| format!("  {}", when_text(bench, w))));
    if !h.any.is_empty() {
        out.push("  and at least one of:".to_owned());
    }
    out.extend(h.any.iter().map(|w| format!("    {}", when_text(bench, w))));
    out.push(format!("  source: {}", h.source.join(", ")));
    out
}

/// What an owner's states mean and what its behaviors leave, each under its
/// title. Nothing for an owner with neither.
pub(crate) fn owner_claims(bench: &Bench, owner: &OwnerBehaviors) -> Vec<(String, Vec<String>)> {
    let mut states = Vec::new();
    for d in &owner.definitions {
        let state = &owner.states[usize::from(d.state.0)];
        claim_lines(&mut states, bench, owner.owner, state, (&d.def, &d.claim));
    }
    let mut rests = Vec::new();
    for b in &owner.behaviors {
        if let (Some(def), Some(claim)) = (&b.def.rest, &b.rest) {
            claim_lines(&mut rests, bench, owner.owner, &b.name, (def, claim));
        }
    }
    let name = &owner.name;
    let both = [
        (format!("What the states of `{name}` mean"), states),
        (
            format!("What each behavior of `{name}` leaves when it fails or is aborted"),
            rests,
        ),
    ];
    let some = both.into_iter().filter(|(_, lines)| !lines.is_empty());
    some.collect()
}

pub(crate) fn from_text(bench: &Bench, case: &Case) -> String {
    let from: Vec<String> = case.from.iter().map(|s| bench.name(s)).collect();
    match from.is_empty() {
        true => "the tool as it starts".to_owned(),
        false => from.join(", then "),
    }
}

/// The faults whose values the tool's file gives.
fn valued(bench: &Bench, plan: &Plan) -> Vec<(String, String)> {
    let all = plan.faults.iter();
    let all = all.filter(|(f, _)| f.own_values(bench).is_none());
    all.map(|(fault, values)| {
        let values: Vec<String> = values.iter().flatten().map(f64::to_string).collect();
        (fault.name(None), values.join(", "))
    })
    .collect()
}

/// What is not tried, by the reason.
pub(crate) fn reasons(plan: &Plan) -> Vec<(&str, Vec<&str>)> {
    let mut out: Vec<(&str, Vec<&str>)> = Vec::new();
    for (what, why) in &plan.untried {
        // Each names another bit: one line for them all.
        let why = match why.starts_with(crate::faults::SAME_INPUTS) {
            true => "each marks the same inputs as one that is tried",
            false => why,
        };
        match out.iter_mut().find(|(w, _)| *w == why) {
            Some((_, all)) => all.push(what),
            None => out.push((why, vec![what])),
        }
    }
    out
}

/// Everything that the user approves, one line each: what the lines say, in
/// an order of their own, so that a file whose entries only moved gives the
/// same.
pub(crate) fn authored_lines(bench: &Bench, def: &TrialsDef) -> Vec<String> {
    let sorted = |mut all: Vec<String>| {
        all.sort();
        all.join("; ")
    };
    let whens = |all: &[WhenDef]| sorted(all.iter().map(|w| when_text(bench, w)).collect());
    let mut out = Vec::new();
    for h in &def.hazards {
        let (when, any) = (whens(&h.when), whens(&h.any));
        let source = sorted(h.source.clone());
        let (id, title, ms) = (&h.id, &h.title, h.for_ms);
        out.push(format!(
            "hazard {id}: {title}: {ms} ms: {when}: any {any}: {source}"
        ));
    }
    let claim = |claim: &ClaimDef| match claim {
        ClaimDef::None(why) => format!("none, {why}"),
        ClaimDef::Conditions(all) => sorted(all.iter().map(condition_text).collect()),
    };
    for owner in &bench.behaviors.owners {
        for d in &owner.definitions {
            let state = &owner.states[usize::from(d.state.0)];
            out.push(format!("state {}.{state}: {}", owner.name, claim(&d.def)));
        }
        for b in &owner.behaviors {
            if let Some(rest) = &b.def.rest {
                out.push(format!("rest {}.{}: {}", owner.name, b.name, claim(rest)));
            }
        }
    }
    for t in &def.trials {
        let name = planned_name(&t.behavior, t.recipe.as_deref());
        let (from, allowed, dwell) = (t.from.join(", "), t.allowed_s, t.dwell_s);
        out.push(format!(
            "trial {name} from {from}: {allowed:?} s, {dwell:?} s"
        ));
    }
    for f in &def.faults {
        let values = sorted(f.values.iter().map(f64::to_string).collect());
        let on = sorted(f.on.clone());
        out.push(format!("fault {} on {on}: {values}", f.fault));
    }
    for u in &def.untried {
        let what = match &u.what {
            Untried::Behavior(name) => name.clone(),
            Untried::Fault { on, fault } => format!("{fault} on {}", sorted(on.clone())),
        };
        out.push(format!("untried {what}: {}", u.why));
    }
    for c in &def.cases {
        let name = planned_name(&c.behavior, c.recipe.as_deref());
        let faults = c.faults.iter().map(|f| {
            let at = match &f.at {
                CaseAt::End(end) => end.clone(),
                CaseAt::Node(at) => format!("{} {:?} {:?}", at.node, at.step, at.pct),
            };
            format!("{} {} {:?} at {at}", f.on, f.fault, f.value)
        });
        let faults = sorted(faults.collect());
        out.push(format!(
            "case {}: {}: {name} from {}: {faults}",
            c.name,
            c.title,
            c.from.join(", ")
        ));
    }
    for u in &def.unseen {
        out.push(format!("unseen {}: {}", u.title, u.why));
    }
    out.sort();
    out
}

/// What is judged by the tool's reading alone, since no true value answers
/// it: each condition with where it stands.
pub(crate) fn by_reading_only(bench: &Bench, def: &TrialsDef) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut add = |what: String, place: String| match out.iter_mut().find(|(w, _)| *w == what) {
        Some((_, places)) => *places += &format!(", {place}"),
        None => out.push((what, place)),
    };
    for h in &def.hazards {
        for when in h.when.iter().chain(&h.any) {
            if matches!(when, WhenDef::Output { .. }) {
                add(when_text(bench, when), h.id.clone());
            }
        }
    }
    for owner in &bench.behaviors.owners {
        let states = owner.definitions.iter().map(|d| {
            let state = &owner.states[usize::from(d.state.0)];
            (format!("the state `{state}`"), &d.def, &d.claim)
        });
        let rests = owner.behaviors.iter().filter_map(|b| {
            let place = format!("the rest of `{}`", b.name);
            Some((place, b.def.rest.as_ref()?, b.rest.as_ref()?))
        });
        for (place, def, claim) in states.chain(rests) {
            if let (ClaimDef::Conditions(all), Claim::Conditions(checked)) = (def, claim) {
                for (c, checked) in all.iter().zip(checked) {
                    if bench.on_plant(owner.owner, checked) == crate::OnPlant::ReadingOnly {
                        add(
                            format!("{}: {}", owner.name, condition_text(c)),
                            place.clone(),
                        );
                    }
                }
            }
        }
    }
    out
}

fn when_text(bench: &Bench, when: &WhenDef) -> String {
    match when {
        WhenDef::Actual { path, above, below } => {
            let unit = bench.actuals.find(path).map_or("", |a| &a.unit);
            format!("{path}{}", limits(*above, *below, unit))
        }
        WhenDef::Output { device, on } => {
            let on = if *on { "on" } else { "off" };
            format!("the output of {device} is {on} (nothing is simulated there)")
        }
    }
}

fn limits(above: Option<f64>, below: Option<f64>, unit: &str) -> String {
    let unit = if unit.is_empty() {
        String::new()
    } else {
        format!(" {unit}")
    };
    let side =
        |word: &str, v: Option<f64>| v.map_or(String::new(), |v| format!(" {word} {v}{unit}"));
    format!("{}{}", side("above", above), side("below", below))
}

fn claim_lines(
    out: &mut Vec<String>,
    bench: &Bench,
    owner: Owner,
    name: &str,
    (def, claim): (&ClaimDef, &Claim),
) {
    match (def, claim) {
        (ClaimDef::None(why), _) => out.push(format!("{name}: not said, since {why}")),
        (ClaimDef::Conditions(all), Claim::Conditions(checked)) => {
            out.push(format!("{name}:"));
            for (c, checked) in all.iter().zip(checked) {
                let how = match bench.on_plant(owner, checked) {
                    crate::OnPlant::Test(_) | crate::OnPlant::State => "",
                    crate::OnPlant::ReadingOnly => "  (by reading only)",
                };
                out.push(format!("  {}{how}", condition_text(c)));
            }
        }
        _ => {}
    }
}

/// The condition at `n` of a claim, as a person reads it.
pub(crate) fn condition_of(def: &ClaimDef, n: usize) -> Option<String> {
    match def {
        ClaimDef::Conditions(all) => all.get(n).map(condition_text),
        ClaimDef::None(_) => None,
    }
}

/// A condition as a person reads it: `g_chamber below 0.0001`.
fn condition_text(c: &ConditionDef) -> String {
    let limit = |word: &str, n: Option<&Number<f64>>| match n {
        None => String::new(),
        Some(Number::Setting { setting }) => format!(" {word} the setting `{setting}`"),
        Some(Number::Param { param }) => format!(" {word} `{param}`"),
        Some(Number::Value(v)) => format!(" {word} {v}"),
    };
    let (above, below) = c.limits();
    let subject = [&c.device, &c.signal, &c.system];
    let subject = subject.into_iter().flatten().next();
    let subject = subject.map_or("", String::as_str);
    let state = c.state.as_ref().map_or(String::new(), |s| format!(" {s}"));
    let on = c.on.map_or("", |on| if on { " on" } else { " off" });
    let pocket = c.position.map_or(String::new(), |p| format!(" at {p}"));
    let limits = limit("above", above) + &limit("below", below);
    format!("{subject}{state}{on}{pocket}{limits}")
}
