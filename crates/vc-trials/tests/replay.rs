//! A replayed cell is its trial, cycle for cycle (step 23.9).

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use common::{demo, recipe};
use vc_api::behavior::{BehaviorAction, RunStatus};
use vc_api::{Command, CycleStats, Request, Snapshot};
use vc_config::{CheckedRecipe, DEMO_RECIPES, TrialsDef, built_in_file, parse_trials};
use vc_sim::{Fault, PlantSnapshot};
use vc_trials::{Bench, Judge, Plan};

fn def() -> TrialsDef {
    parse_trials("trials.toml", built_in_file("rie/trials.toml").unwrap()).unwrap()
}

fn plan(bench: &Bench, def: &TrialsDef) -> Plan {
    let recipes = DEMO_RECIPES.iter();
    let recipes: Vec<(String, CheckedRecipe)> = recipes
        .map(|(n, _)| ((*n).to_owned(), recipe(bench, n)))
        .collect();
    let (plan, problems) = bench.plan(def, &recipes);
    assert!(problems.is_empty(), "{problems:#?}");
    plan
}

/// The first `cycles` of the trial, by the runner that judges it.
fn trial(
    bench: &Bench,
    plan: &Plan,
    (behavior, fault, at): (&str, &str, &str),
    cycles: usize,
) -> Vec<(Snapshot, PlantSnapshot)> {
    let planned = plan.behaviors.iter().find(|b| b.name == behavior).unwrap();
    let mut found = plan.faults.iter().flat_map(|(f, values)| {
        let named = values.iter().map(|v| (f.name(*v), f.at(*v)));
        named.collect::<Vec<(String, Fault)>>()
    });
    let (_, fault) = found.find(|(name, _)| name == fault).unwrap();
    let (reference, copies) = bench.reference(&planned.case, |_| ()).unwrap();
    let n = reference.points.iter().position(|p| p.name == at).unwrap();
    let mut rig = copies[n].copy(bench);
    let mut seen = Vec::new();
    let to = (&reference, &reference.points[n]);
    let run = bench.trial(&planned.case, to, &mut rig, &[fault], |rig| {
        if seen.len() < cycles {
            seen.push((rig.snapshot.clone(), rig.plant.clone()));
        }
    });
    run.unwrap();
    seen
}

/// What the trial gives to a run that is held, and a replay leaves to the
/// person: an Abort.
fn abort_held(bench: &Bench, now: &Snapshot) -> Option<Command> {
    let mut owners = bench.behaviors.owners.iter().zip(&now.owners);
    let (owner, status) = owners.find(|(_, s)| s.run == RunStatus::Held)?;
    Some(Command::Behavior {
        owner: owner.owner,
        behavior: status.behavior?,
        action: BehaviorAction::Abort,
        recipe: None,
    })
}

#[test]
fn a_replay_goes_on_as_its_trial_does() {
    let (bench, def) = (demo(), def());
    let plan = plan(&bench, &def);
    let judge = Judge::new(&bench, &def).unwrap();
    // Before the start, with a recipe and without; in a node; in a wait; in a
    // behavior of the tool; and when it is over.
    for cell in [
        (
            "chamber.process[descum]",
            "chamber.g_chamber:pump_off",
            "before",
        ),
        ("loadlock.vent", "loadlock.v_rough:stuck", "before"),
        ("chamber.vent", "chamber.g_chamber:dead", "n6+50%"),
        ("tool.shut_down", "chamber.g_chamber:dead", "n3+10%"),
        ("chamber.pump_down", "chamber.g_chamber:leak=5", "after"),
    ] {
        let (behavior, fault, at) = cell;
        let id = format!("{behavior} / {fault} @ {at}");
        let mut replay = judge.replay(&plan, &id, "rie", 1).unwrap();
        assert_eq!(replay.cell, id);
        assert_eq!(replay.text, judge.by_id(&plan, &id, "rie", 1).unwrap());
        // It stands one cycle before the fault, which is not there yet.
        let next = replay.task.next_cycle();
        assert_eq!(replay.now.cycle + 1, next);
        assert_eq!(replay.faults.len(), 1);
        let due = next * u64::from(bench.bus.cycle_ms);
        assert_eq!(replay.faults[0].after_ms, due, "{id}");
        assert_eq!(replay.commands.is_empty(), at != "before", "{id}");

        let mut snapshot = replay.now.clone();
        let mut plant = bench.plant.snapshot();
        replay.task.backend().plant(&mut plant);
        assert_eq!(plant.faults.iter().flatten().count(), 0);
        for (n, (tool, true_values)) in trial(&bench, &plan, cell, 3000).iter().enumerate() {
            let cycle = replay.task.next_cycle();
            let given = replay.commands.iter().filter(|(at, _)| *at == cycle);
            let given = given.map(|(_, c)| *c).chain(abort_held(&bench, &snapshot));
            let given: Vec<Request> = given.map(Request::from).collect();
            let timing = CycleStats::default();
            let mut outcomes = Vec::new();
            let task = &mut replay.task;
            task.step(given, timing, &mut snapshot, &mut outcomes);
            task.backend().plant(&mut plant);
            assert_eq!(plant.faults.iter().flatten().count(), 1, "{id}, cycle {n}");
            assert_eq!(&plant, true_values, "{id}, cycle {n}");
            assert_eq!(&snapshot, tool, "{id}, cycle {n}");
        }
    }
}

/// Of a case the first fault is one cycle away, and the others come as far
/// after it as in the case.
#[test]
fn a_case_brings_each_of_its_faults() {
    let (bench, def) = (demo(), def());
    let plan = plan(&bench, &def);
    let judge = Judge::new(&bench, &def).unwrap();
    let id = "chamber.pump_down / case dead_gauge_and_leak";
    let replay = judge.replay(&plan, id, "rie", 1).unwrap();
    assert_eq!((replay.cell.as_str(), replay.faults.len()), (id, 2));
    let due = replay.task.next_cycle() * u64::from(bench.bus.cycle_ms);
    assert!(replay.faults.iter().all(|f| f.after_ms == due));
}
