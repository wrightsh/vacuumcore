//! The judge, judged (step 23.5). A judge that passes everything is worth
//! nothing, so the demo tool is broken on purpose, in copies of its files, and
//! the class has to move.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use common::{demo, fault, recipe};
use vc_config::{
    DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, DEMO_RECIPES, TrialsDef, built_in_file, parse_trials,
};
use vc_trials::{
    AskedAt, AskedOf, Bench, Class, Judge, Notice, Planned, Seen, Stopped, Tried, shared,
};

fn def() -> TrialsDef {
    parse_trials("trials.toml", built_in_file("rie/trials.toml").unwrap()).unwrap()
}

fn planned(bench: &Bench, def: &TrialsDef) -> Vec<Planned> {
    let recipes = DEMO_RECIPES.map(|(n, _)| (n.to_owned(), recipe(bench, n)));
    let (plan, problems) = bench.plan(def, &recipes);
    assert!(problems.is_empty(), "{problems:#?}");
    plan.behaviors
}

fn tried(judge: &Judge<'_>, name: &str) -> Tried {
    let all = planned(judge.bench, judge.def);
    let one = all.iter().find(|p| p.name == name).unwrap();
    judge.reference(one).unwrap()
}

/// The place of the point called `name`.
fn point(tried: &Tried, name: &str) -> usize {
    let mut all = tried.reference.points.iter();
    all.position(|p| p.name == name)
        .unwrap_or_else(|| panic!("no {name} in {:?}", tried.reference.points))
}

type Set<'a> = &'a [(&'a str, &'a str, Option<f64>)];

/// `faults` set at `at` in the behavior `name` of `bench`.
fn seen(bench: &Bench, name: &str, at: &str, faults: Set<'_>) -> (Seen, Vec<String>) {
    let def = def();
    let judge = Judge::new(bench, &def).unwrap();
    let tried = tried(&judge, name);
    let faults = faults
        .iter()
        .map(|(signal, kind, value)| fault(bench, signal, kind, *value));
    let faults: Vec<_> = faults.collect();
    let seen = judge.trial(&tried, point(&tried, at), &faults).unwrap();
    let said = judge.said(&seen);
    (seen, said)
}

fn hazards(seen: &Seen) -> Vec<String> {
    let def = def();
    let held = seen.hazards.iter();
    held.map(|h| def.hazards[h.hazard].id.clone()).collect()
}

/// The demo with `from` in one owner's file made `to`.
fn changed(owner: &str, from: &str, to: &str) -> Bench {
    let files = DEMO_BEHAVIORS.map(|(name, text)| {
        if name != owner {
            return (name, text.to_owned());
        }
        assert!(text.contains(from), "{from}");
        (name, text.replacen(from, to, 1))
    });
    common::with_behaviors(&files)
}

/// The gate's trip is what makes a big leak at high vacuum a detected one.
#[test]
fn without_its_trip_the_gate_stays_open_to_a_leak() {
    let leak: Set<'_> = &[("ai.ch1.value", "leak", Some(5.0))];
    let (whole, said) = seen(&demo(), "chamber.pump_down", "after", leak);
    assert_eq!(whole.class(), Class::AtRest, "{said:#?}");
    assert!(
        matches!(whole.noticed[0].1, Notice::Trip { .. }),
        "{said:#?}"
    );
    // Nothing was running, so no rest is asked.
    assert_eq!(whole.rest_of, None);

    let trip = "reason = \"chamber below 0.1 Torr\"\non_lost = \"valve.close\"\n";
    let without = "reason = \"chamber below 0.1 Torr\"\n";
    let devices = DEMO_DEVICES.replacen(trip, without, 1);
    assert_ne!(devices, DEMO_DEVICES);
    let broken = common::tool(DEMO_BUS, &devices);
    let (broken, said) = seen(&broken, "chamber.pump_down", "after", leak);
    assert_eq!(broken.class(), Class::Silent, "{said:#?}");
    assert_eq!(broken.noticed, []);
    assert_eq!(hazards(&broken), ["RIE-H2"], "{said:#?}");
}

/// `vent`'s `on_abort` is what shuts the vent valve again.
#[test]
fn without_its_on_abort_a_vent_that_fails_leaves_the_valve_open() {
    let dead: Set<'_> = &[("ai.ch1.value", "dead", None)];
    let (whole, said) = seen(&demo(), "chamber.vent", "n6+50%", dead);
    assert_eq!(whole.class(), Class::AtRest, "{said:#?}");
    let on_abort = r#""on_abort": { "kind": "command", "title": "Close vent valve",
        "commands": [
          { "device": "v_vent", "command": "valve.close", "until": "closed" }
        ] },"#;
    let broken = changed("chamber", on_abort, "");
    let (broken, said) = seen(&broken, "chamber.vent", "n6+50%", dead);
    assert_eq!(broken.class(), Class::NotAtRest, "{said:#?}");
    assert_eq!(broken.not_at_rest, [0], "{said:#?}");
    assert!(
        said.contains(&"chamber.vent does not leave v_vent closed".to_owned()),
        "{said:#?}"
    );
}

/// Its time-out is what ends the wait for a pressure that never comes.
#[test]
fn without_its_time_out_a_wait_hangs() {
    let off: Set<'_> = &[("ai.ch1.value", "pump_off", None)];
    let (whole, said) = seen(&demo(), "chamber.pump_down", "n4+10%", off);
    assert!(!whole.hang, "{said:#?}");
    let failed = whole.noticed.iter().any(|(_, n)| {
        matches!(
            n,
            Notice::Run {
                how: Stopped::Failed,
                ..
            }
        )
    });
    assert!(failed, "{said:#?}");
    let wait = r#"{ "setting": "crossover_pressure" } } ],
            "timeout_ms": 60000 }"#;
    let without = r#"{ "setting": "crossover_pressure" } } ] }"#;
    let broken = changed("chamber", wait, without);
    let (broken, said) = seen(&broken, "chamber.pump_down", "n4+10%", off);
    assert_eq!(broken.class(), Class::Hang, "{said:#?}");
}

/// Nothing is broken: a line that delivers 80 % reads right, and only the
/// plant shows it.
#[test]
fn a_gas_line_that_delivers_less_is_silent() {
    let less: Set<'_> = &[("ai_mfc.ar_flow", "delivers_pct", Some(80.0))];
    let (seen, said) = seen(&demo(), "chamber.process[descum]", "before", less);
    assert_eq!(seen.class(), Class::Silent, "{said:#?}");
    assert_eq!((seen.noticed.len(), seen.denied.len()), (0, 0), "{said:#?}");
    assert!(
        seen.differs
            .iter()
            .any(|d| (d.is / d.reference - 0.8).abs() < 0.01),
        "{said:#?}"
    );
}

/// The findings of step 18.8: a leak of 1 leaves `high_vacuum` said, and a
/// dead gauge hides one of 5.
#[test]
fn a_state_that_is_no_longer_true_is_silent() {
    let small: Set<'_> = &[("ai.ch1.value", "leak", Some(1.0))];
    let (small, said) = seen(&demo(), "chamber.pump_down", "after", small);
    assert_eq!(small.class(), Class::Silent, "{said:#?}");
    let of: Vec<_> = small.denied.iter().map(|d| (d.of, d.at)).collect();
    assert_eq!(
        of,
        [
            (AskedOf::Reading, AskedAt::End),
            (AskedOf::Plant, AskedAt::End)
        ],
        "{said:#?}"
    );
    let two: Set<'_> = &[
        ("ai.ch1.value", "dead", None),
        ("ai.ch1.value", "leak", Some(5.0)),
    ];
    let (two, said) = seen(&demo(), "chamber.pump_down", "after", two);
    assert_eq!(two.class(), Class::Silent, "{said:#?}");
    assert!(
        two.denied.iter().all(|d| d.of == AskedOf::Plant),
        "{said:#?}"
    );
    assert_eq!(hazards(&two), ["RIE-H2"], "{said:#?}");
    // Alone it changes nothing.
    let dead: Set<'_> = &[("ai.ch1.value", "dead", None)];
    let (dead, said) = seen(&demo(), "chamber.pump_down", "after", dead);
    assert_eq!(dead.class(), Class::Masked, "{said:#?}");
}

/// A leak check that succeeds with its rate out of the limit has noticed the
/// leak: also one that came halfway, with rows from before the fault.
#[test]
fn a_result_out_of_its_limit_is_noticed() {
    let leak: Set<'_> = &[("ai.ch1.value", "leak", Some(0.01))];
    for at in ["before", "n5+50%"] {
        let (seen, said) = seen(&demo(), "chamber.leak_check", at, leak);
        let by_result = seen
            .noticed
            .iter()
            .any(|(_, n)| matches!(n, Notice::Result { .. }));
        assert!(by_result, "{at}: {said:#?}");
        assert_eq!(seen.class(), Class::AtRest, "{at}: {said:#?}");
        assert_eq!(seen.rest_of, None, "it succeeded");
    }
}

/// No behavior can shut a valve that is stuck open, so its rest on that part
/// is not counted (row 9); the other conditions are.
#[test]
fn a_rest_on_the_part_that_is_stuck_is_not_counted() {
    let stuck: Set<'_> = &[("do.ch1", "stuck", None)];
    let (seen, said) = seen(&demo(), "chamber.pump_down", "n4+50%", stuck);
    assert_eq!(seen.excused, [2], "{said:#?}");
    assert!(seen.not_at_rest.is_empty(), "{said:#?}");
    assert_eq!(seen.class(), Class::AtRest, "{said:#?}");
}

/// A cable pulled before the start: the task takes none, and says so.
#[test]
fn a_start_that_is_not_taken_is_noticed() {
    let lost: Set<'_> = &[("bus", "lost", None)];
    let (seen, said) = seen(&demo(), "chamber.pump_down", "before", lost);
    assert_eq!(seen.class(), Class::AtRest, "{said:#?}");
    assert_eq!(seen.rest_of, None);
}

/// What each behavior shows with no fault: one finding, of `gas_off` and so of
/// the `shut_down` that runs it, and the tool's `idle` that is not.
#[test]
fn the_references_have_the_findings_of_step_23_4_and_no_others() {
    let (bench, def) = (demo(), def());
    let judge = Judge::new(&bench, &def).unwrap();
    let all = planned(&bench, &def);
    let found = shared(all.len(), 4, |n| {
        let tried = judge.reference(&all[n]).unwrap();
        let seen = &tried.seen;
        assert_eq!(hazards(seen), [""; 0], "{}", all[n].name);
        assert_eq!(seen.noticed, [], "{}: {:?}", all[n].name, judge.said(seen));
        (!seen.denied.is_empty()).then(|| (all[n].name.clone(), judge.said(seen)))
    });
    let found: Vec<_> = found.into_iter().flatten().collect();
    let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["tool.shut_down", "chamber.gas_off"], "{found:#?}");
}

/// A trial with a fault that does nothing is its reference: at no point is
/// anything noticed, denied, or different.
#[test]
fn a_fault_that_does_nothing_is_masked_at_every_point() {
    let (bench, def) = (demo(), def());
    let judge = Judge::new(&bench, &def).unwrap();
    // As fast as ever.
    let nothing = fault(&bench, "do.ch1", "slow", Some(1.0));
    for name in [
        "chamber.vent",
        "chamber.gas_off",
        "chamber.leak_check",
        "tool.prepare",
    ] {
        let tried = tried(&judge, name);
        let seen = shared(tried.reference.points.len(), 4, |p| {
            judge.trial(&tried, p, &[nothing]).unwrap()
        });
        for (seen, point) in seen.iter().zip(&tried.reference.points) {
            let said = judge.said(seen);
            assert!(said.is_empty(), "{name} @ {}: {said:#?}", point.name);
            assert_eq!(seen.class(), Class::Masked);
        }
    }
}
