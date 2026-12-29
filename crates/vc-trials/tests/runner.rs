//! The runner (step 23.3): the reference is the run an application makes, a
//! trial is a function of its files, its fault, and its cycle, and its points
//! are where the document says.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use std::sync::Mutex;

use common::{case, demo, fault};
use vc_api::behavior::{Mode, RunStatus};
use vc_api::local;
use vc_api::{Command, CycleStats, Level, Snapshot};
use vc_config::DEMO_RECIPES;
use vc_gateway::{Gateway, Library, Policy, RecipeLibrary, Session, Tab};
use vc_rt::CyclicTask;
use vc_sim::SimBackend;
use vc_trials::{Bench, Case, LeftOut, Point, shared};

/// Every snapshot of `case`'s run made through a gateway, as an application
/// makes it, from the start of the behavior on.
fn through_the_gateway(bench: &Bench, case: &Case, recipe: Option<&str>) -> Vec<Snapshot> {
    let policy = Policy::from_toml("access.toml", "", &bench.description).unwrap();
    let (client, mut core) = local::link(bench.description.clone(), 64);
    let sim = SimBackend::new(&bench.bus, true);
    let (bus, devices, behaviors) = (&bench.bus, &bench.devices, &bench.behaviors);
    let mut task = CyclicTask::with_behaviors(sim, bus, devices, behaviors, 100.0);
    let word = recipe.unwrap_or("none");
    let run = bench.name(&case.run);
    let dir = std::env::temp_dir().join(format!("vc-trials-{run}-{word}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    for (file, text) in DEMO_RECIPES {
        std::fs::write(dir.join("recipes").join(format!("{file}.json")), text).unwrap();
    }
    let mut gateway = Gateway::new(client, policy, "test", 100.0);
    gateway.set_library(Library::new(dir.join("behaviors"), devices, bus, behaviors));
    gateway.set_recipes(RecipeLibrary::load(dir.join("recipes"), behaviors));
    let service = Session::login(Level::Service);
    let from_tab = Some(Tab::Behaviors);
    let mut step = |gateway: &mut Gateway| {
        core.loads(|load| task.load(load));
        core.exchange(|requests, snapshot, mut outcomes| {
            task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
        });
        gateway.poll();
        gateway.snapshot().clone()
    };
    for _ in 0..50 {
        step(&mut gateway);
    }
    for system in 0..2 {
        let mode = Mode::Behavior;
        let command = Command::System { system, mode };
        gateway.submit(&service, from_tab, command).unwrap();
        step(&mut gateway);
    }
    let mut seen = Vec::new();
    let starts = case.from.iter().chain([&case.run]);
    for (n, start) in starts.enumerate() {
        let owner = &bench.behaviors.owners[start.owner];
        let last = n == case.from.len();
        // The cycle before the start. With a recipe the gateway has it
        // itself: it sends the recipe first, and the start once that is taken.
        if last && recipe.is_none() {
            step(&mut gateway);
        }
        if let (true, Some(recipe)) = (last, recipe) {
            let (owner, id) = (owner.owner, start.behavior);
            gateway
                .start_recipe(&service, from_tab, owner, id, recipe, &[])
                .unwrap();
            step(&mut gateway);
        } else {
            let command = Command::Behavior {
                owner: owner.owner,
                behavior: start.behavior,
                action: vc_api::behavior::BehaviorAction::Start,
                recipe: None,
            };
            gateway.submit(&service, from_tab, command).unwrap();
        }
        loop {
            let now = step(&mut gateway);
            let active = now.owners[start.owner].run.is_active();
            if last {
                seen.push(now);
            }
            if !active {
                break;
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    seen
}

#[test]
fn a_reference_is_the_run_an_application_makes() {
    let bench = demo();
    let all: [(&[&str], &str, Option<&str>); 4] = [
        (&[], "chamber.pump_down", None),
        (&["chamber.pump_down"], "chamber.vent", None),
        (&["chamber.pump_down"], "chamber.process", Some("descum")),
        (&[], "tool.prepare", None),
    ];
    for (from, run, with) in all {
        let case = case(&bench, from, run, with);
        let expected = through_the_gateway(&bench, &case, with);
        let mut seen = Vec::new();
        let (reference, _) = bench
            .reference(&case, |rig| seen.push(rig.snapshot.clone()))
            .unwrap();
        assert_eq!(expected.len() as u64, reference.cycles + 1, "{run}");
        for (n, (a, b)) in seen.iter().zip(&expected).enumerate() {
            assert!(format!("{a:?}") == format!("{b:?}"), "{run}, cycle {n}");
        }
    }
}

#[test]
fn the_points_are_the_nodes_the_long_waits_and_the_two_ends() {
    let bench = demo();
    let pump_down = case(&bench, &[], "chamber.pump_down", None);
    let (reference, copies) = bench.reference(&pump_down, |_| ()).unwrap();
    assert_eq!(copies.len(), reference.points.len());
    let named = |name: &str| {
        let mut all = reference.points.iter();
        all.find(|p| p.name == name).map(|p| p.cycle)
    };
    assert_eq!(named("before"), Some(-1));
    // Node 0 is the sequence and 1 its `set_state`: in the start's cycle the
    // first command is the deepest that was entered.
    assert_eq!(reference.points[1].cycle, 0);
    assert_eq!(reference.points[1].name, "n2");
    // Its wait for the crossover pressure, with a time in it.
    let (from, mid) = (named("n4").unwrap(), named("n4+50%").unwrap());
    let next = named("n5").unwrap();
    assert!((mid - (from + next) / 2).abs() <= 2, "{from} {mid} {next}");
    // A valve that closes in 0.4 s has none.
    assert_eq!(named("n5+50%"), None);
    let after = named("after").unwrap();
    assert_eq!(after.unsigned_abs(), reference.cycles + 100);
    assert!(reference.points.is_sorted_by_key(|p| p.cycle));
    // Its longest time-out is 60 s.
    assert_eq!(reference.allowed, reference.cycles + 12_000);

    // A recipe's nodes have a point in each step.
    let process = case(
        &bench,
        &["chamber.pump_down"],
        "chamber.process",
        Some("descum"),
    );
    let (reference, _) = bench.reference(&process, |_| ()).unwrap();
    let of = |step: &str| {
        let points = reference.points.iter();
        points.filter(|p| p.name.starts_with(step)).count()
    };
    assert!(of("s1.") > 5 && of("s2.") > of("s1."), "{reference:?}");

    // Of four, the first and the last.
    let check = case(
        &bench,
        &["chamber.pump_down"],
        "chamber.flow_check_ar",
        Some("ar_points"),
    );
    let (reference, _) = bench.reference(&check, |_| ()).unwrap();
    let steps = ["s1.", "s2.", "s3.", "s4."].map(|step| {
        let points = reference.points.iter();
        points.filter(|p| p.name.starts_with(step)).count()
    });
    assert!(steps[0] > 20 && steps[3] > 20, "{steps:?}");
    assert_eq!(steps[1..3], [0, 0]);
}

/// The fault is in force in the point's own cycle, and up to it a trial is
/// its reference.
#[test]
fn a_fault_is_in_force_from_its_points_cycle_on() {
    let bench = demo();
    let pump_down = case(&bench, &[], "chamber.pump_down", None);
    let mut plants = Vec::new();
    let (reference, copies) = bench
        .reference(&pump_down, |rig| plants.push(rig.plant.clone()))
        .unwrap();
    let start = plants[0].cycle;
    let leak = fault(&bench, "ai.ch1.value", "leak", Some(5.0));
    for (point, mut rig) in reference.points.iter().zip(copies) {
        let mut first = None;
        bench
            .trial(&pump_down, (&reference, point), &mut rig, &[leak], |rig| {
                first.get_or_insert_with(|| rig.plant.clone());
            })
            .unwrap();
        let first = first.unwrap();
        let since = first.faults.iter().flatten().next().unwrap().since;
        assert_eq!(first.cycle, since, "{}", point.name);
        let expected = i64::try_from(start).unwrap() + point.cycle;
        assert_eq!(since.cast_signed(), expected, "{}", point.name);
    }
}

/// Everything a trial does, as text.
fn trace(bench: &Bench, case: &Case, (n, kind): (usize, &str), threads: usize) -> Vec<String> {
    let (reference, copies) = bench.reference(case, |_| ()).unwrap();
    let copies: Vec<_> = copies.into_iter().map(Mutex::new).collect();
    let stuck = fault(bench, "do.ch1", kind, None);
    shared(n.min(reference.points.len()), threads, |n| {
        let point: &Point = &reference.points[n];
        let mut rig = copies[n].lock().unwrap().copy(bench);
        let mut seen = String::new();
        let end = bench
            .trial(case, (&reference, point), &mut rig, &[stuck], |rig| {
                if !rig.events.is_empty() {
                    seen += &format!("{:?} {:?}\n", rig.plant.values, rig.events);
                }
            })
            .unwrap();
        format!("{point:?} {end:?}\n{seen}")
    })
}

#[test]
fn two_runs_of_the_trials_are_equal_with_one_thread_and_with_many() {
    let bench = demo();
    let pump_down = case(&bench, &[], "chamber.pump_down", None);
    let one = trace(&bench, &pump_down, (8, "stuck"), 1);
    assert!(one.iter().any(|t| t.contains("Failed")), "{one:?}");
    assert!(one == trace(&bench, &pump_down, (8, "stuck"), 4));
}

/// A held run is given up as an operator does, and one that waits for good
/// is stopped at the time allowed.
#[test]
fn a_held_run_is_aborted_and_ends() {
    let bench = demo();
    let process = case(
        &bench,
        &["chamber.pump_down"],
        "chamber.process",
        Some("descum"),
    );
    let (reference, copies) = bench.reference(&process, |_| ()).unwrap();
    let dark = fault(&bench, "do.ch6", "dark", None);
    let mut held = false;
    let mut rig = copies[0].copy(&bench);
    let end = bench
        .trial(
            &process,
            (&reference, &reference.points[0]),
            &mut rig,
            &[dark],
            |rig| {
                held |= rig.status(&process.run).run == RunStatus::Held;
            },
        )
        .unwrap();
    assert!(held);
    assert_eq!(end.how, Some(RunStatus::Aborted));
}

/// The ground for leaving a status bit out: a run with it is, to the plant
/// and to every owner and device, the run without it, or the run with the bit
/// it is said to be the same as.
#[test]
fn a_status_bit_left_out_changes_nothing_that_is_not_tried() {
    let bench = demo();
    let pump_down = case(&bench, &[], "chamber.pump_down", None);
    let (reference, copies) = bench.reference(&pump_down, |_| ()).unwrap();
    let all = bench.faults();
    // Halfway through the wait for the crossover pressure, for ten seconds.
    let n = reference.points.iter().position(|p| p.name == "n4+50%");
    let copy = &copies[n.unwrap()];
    let run = |signal: Option<&str>| {
        let mut rig = copy.copy(&bench);
        if let Some(signal) = signal {
            let bit = all.iter().find(|f| f.signal == signal && f.status_bit);
            rig.fault(bit.unwrap().at(Some(1.0))).unwrap();
        }
        let mut seen = Vec::new();
        for _ in 0..1000 {
            rig.step(None);
            seen.push((rig.plant.values.clone(), rig.events.clone()));
        }
        let now = &rig.snapshot;
        (
            seen,
            format!("{:?} {:?} {:?}", now.devices, now.owners, now.valid),
        )
    };
    let none = run(None);
    let mut changed = 0;
    for bit in all.iter().filter(|f| f.status_bit) {
        let with = run(Some(&bit.signal));
        match &bit.left_out {
            Some(LeftOut::ReadByNothing) => assert!(with == none, "{}", bit.signal),
            Some(LeftOut::SameAs(other)) => {
                assert!(with == run(Some(other)), "{} and {other}", bit.signal);
            }
            None => changed += usize::from(with != none),
        }
    }
    // The ones that are tried are worth trying.
    assert_eq!(changed, 12);
}

/// One that something reads is tried like any switch.
#[test]
fn a_status_bit_that_an_interlock_reads_is_tried() {
    let bit = demo()
        .faults()
        .into_iter()
        .find(|f| f.left_out == Some(LeftOut::ReadByNothing))
        .unwrap()
        .signal;
    let wanted = "require = [{ signal = \"di_rf.arm_home\", on = true }]";
    let reads = format!("require = [{{ signal = \"{bit}\", on = false }}]");
    let devices = vc_config::DEMO_DEVICES.replacen(wanted, &reads, 1);
    assert_ne!(devices, vc_config::DEMO_DEVICES);
    let bench = common::tool(vc_config::DEMO_BUS, &devices);
    let all = bench.faults();
    let read = all
        .iter()
        .find(|f| f.signal == bit && f.status_bit)
        .unwrap();
    assert_eq!(read.left_out, None);
}

#[test]
fn a_fault_is_named_by_its_device_and_meets_its_own_system() {
    let bench = demo();
    let all = bench.faults();
    let named = |name: &str| {
        let mut found = all.iter().filter(|f| f.name(None) == name);
        let one = found.next().unwrap_or_else(|| panic!("no {name}"));
        assert!(found.next().is_none(), "{name} is there twice");
        one
    };
    let (chamber, lock) = (1, 2);
    let stuck = named("chamber.v_rough:stuck");
    assert_eq!(stuck.sim_fault(None), "do.ch1:stuck");
    assert!(bench.meets(0, stuck) && bench.meets(chamber, stuck) && !bench.meets(lock, stuck));
    for both in ["bus:lost", "plant:air_lost", "di_rf.arm_home:force"] {
        let fault = named(both);
        assert!(
            bench.meets(chamber, fault) && bench.meets(lock, fault),
            "{both}"
        );
    }
    // A switch at both levels, and a status bit at 1 alone, with the device
    // whose input it marks.
    named("chamber.match[ai_m.load]:stuck");
    let switch = named("chamber.v_rough[di.ch1]:force");
    assert_eq!(switch.own_values(&bench).unwrap().len(), 2);
    let bits: Vec<_> = all.iter().filter(|f| f.status_bit).collect();
    assert_eq!(bits.len(), 48);
    assert!(
        bits.iter()
            .all(|b| b.own_values(&bench) == Some(&[Some(1.0)]))
    );
    assert!(bits.iter().any(|b| b.on.starts_with("loadlock.g_lock[")));
    // 24 mark no input, and the others 12 inputs, two each.
    let count = |out: fn(&LeftOut) -> bool| {
        let left = bits.iter().filter_map(|b| b.left_out.as_ref());
        left.filter(|l| out(l)).count()
    };
    assert_eq!(count(|l| *l == LeftOut::ReadByNothing), 24);
    assert_eq!(count(|l| matches!(l, LeftOut::SameAs(_))), 12);
    assert!(all.iter().all(|f| f.status_bit || f.left_out.is_none()));
    // A leak has no value of its own.
    assert_eq!(named("chamber.g_chamber:leak").own_values(&bench), None);
    // No two faults have one name.
    let mut names: Vec<String> = all.iter().map(|f| f.name(None)).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all.len());
}
