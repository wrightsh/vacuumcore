//! The document, the approved file, and one cell by its id (step 23.6), on a
//! few of the demo's trials.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use common::{demo, recipe};
use vc_config::{CheckedRecipe, DEMO_RECIPES, TrialsDef, built_in_file, parse_trials};
use vc_trials::{Approved, Bench, Class, Judge, Names, Plan, Results, Standing, digest, document};

fn def(text: &str) -> TrialsDef {
    parse_trials("trials.toml", text).unwrap()
}

fn own() -> &'static str {
    built_in_file("rie/trials.toml").unwrap()
}

/// The plan of the demo with `def`.
fn whole(bench: &Bench, def: &TrialsDef) -> Plan {
    let recipes = DEMO_RECIPES.iter();
    let recipes: Vec<(String, CheckedRecipe)> = recipes
        .map(|(n, _)| ((*n).to_owned(), recipe(bench, n)))
        .collect();
    let (plan, problems) = bench.plan(def, &recipes);
    assert!(problems.is_empty(), "{problems:#?}");
    plan
}

/// The load lock's vent against its own two valves and the bus.
fn few(bench: &Bench, def: &TrialsDef) -> Plan {
    let mut plan = whole(bench, def);
    plan.behaviors.retain(|b| b.name == "loadlock.vent");
    let kept = ["loadlock.v_vent", "loadlock.v_rough", "bus"];
    plan.faults.retain(|(f, _)| kept.contains(&f.on.as_str()));
    plan
}

fn built(judge: &Judge<'_>, plan: &Plan, results: &Results) -> String {
    let names = Names {
        title: "RIE",
        tool: "rie",
        files: "tools/rie",
    };
    document(judge, plan, results, names, &Standing::Never)
}

#[test]
fn one_thread_and_many_give_the_same_bytes_and_a_cell_is_itself_by_its_id() {
    let (bench, def) = (demo(), def(own()));
    let judge = Judge::new(&bench, &def).unwrap();
    let plan = few(&bench, &def);
    let run = |threads| Results::of(&judge, &plan, threads, |_, _| ()).unwrap();
    let many = run(4);
    let text = built(&judge, &plan, &many);
    assert_eq!(built(&judge, &plan, &run(1)), text);
    for wanted in [
        "It is not\nproof of the hardware, and it is not a safety case",
        "RIE-H10  The load lock is open to the air and to its pump: never",
        "**not approved**",
        "chamber.pump_down / case dead_gauge_and_leak",
        "goes away again",
        "The gate valve closes on the robot arm",
        "| `bus:lost` |",
    ] {
        assert!(text.contains(wanted), "{wanted:?} is not in\n{text}");
    }
    // Each cell that fails has its timeline, the same as by its id.
    let results = &many.behaviors[0];
    let failing = results.cells.iter().filter(|c| !c.class().passes());
    let failing: Vec<_> = failing.collect();
    assert!(!failing.is_empty());
    for cell in failing {
        let id = format!("loadlock.vent / {}", cell.name);
        let alone = judge.by_id(&plan, &id, "rie", 4).unwrap();
        assert!(alone.contains(cell.class().name()), "{alone}");
        assert!(text.contains(&alone), "{alone}");
    }
    for (id, wanted) in [
        ("loadlock.vent", "a cell is `<behavior> / <fault>"),
        ("loadlock.went / bus:lost", "`loadlock.went` is not tried"),
        ("loadlock.vent / bus:last", "`bus:last` is not tried on"),
        ("loadlock.vent / bus:lost @ n99", "has no point `n99`"),
        ("chamber.pump_down / case none", "has no case `none`"),
    ] {
        let why = judge.by_id(&plan, id, "rie", 1).unwrap_err();
        assert!(why.contains(wanted), "{why}");
    }
}

#[test]
fn an_approval_is_read_back_and_what_moved_is_named() {
    let (bench, def) = (demo(), def(own()));
    let judge = Judge::new(&bench, &def).unwrap();
    let mut plan = few(&bench, &def);
    plan.faults.retain(|(f, _)| f.on != "bus");
    let mut results = Results::of(&judge, &plan, 4, |_, _| ()).unwrap();
    let digest = digest(&bench, &def);
    let approved = Approved::of(&digest, &results, "2026-01-02");
    let text = approved.text("rie", "rie");
    let read = Approved::parse("rie.approved", &text).unwrap();
    assert_eq!(read, approved);
    let on = "2026-01-02".to_owned();
    assert_eq!(read.changes(&results), Vec::<String>::new());
    assert_eq!(
        read.standing(&digest, &results),
        Standing::Approved(on.clone())
    );
    assert_eq!(read.standing("other", &results), Standing::Changed(on));

    // A point moves, and the cell's class does not.
    let cells = &mut results.behaviors[0].cells;
    let place = cells.iter().position(|c| {
        let worst = c.points.iter().filter(|p| **p == c.class());
        !c.class().passes() && worst.count() < c.points.len()
    });
    let cell = &mut cells[place.unwrap()];
    let point = cell.points.iter().position(|c| c.passes()).unwrap();
    let was = cell.points[point];
    let (name, class) = (cell.name.clone(), cell.class());
    cell.points[point] = class;
    let changes = read.changes(&results);
    let says = format!(
        "loadlock.vent / {name}: still {}; {}, now {} at ",
        class.name(),
        was.name(),
        class.name()
    );
    assert!(
        changes.len() == 1 && changes[0].starts_with(&says),
        "{changes:?}"
    );
    results.behaviors[0].cells[place.unwrap()].points[point] = was;

    // The points are others: said apart, and only a class that moved is named.
    results.behaviors[0].tried.reference.points[1].name = "n77".to_owned();
    let changes = read.changes(&results);
    assert!(
        changes.len() == 1 && changes[0].contains("its points changed"),
        "{changes:?}"
    );
    let cell = &mut results.behaviors[0].cells[0];
    cell.points.fill(Class::Hang);
    let changes = read.changes(&results);
    assert!(changes[1].ends_with("now Hang"), "{changes:?}");

    // One cell is gone, one is new.
    results.behaviors[0].cells[0].name = "loadlock.v_vent:other".to_owned();
    let changes = read.changes(&results);
    assert!(changes[1].ends_with("a new cell, Hang"), "{changes:?}");
    assert!(changes[2].ends_with("no longer tried"), "{changes:?}");
    let bad = text.replacen("reference = \"", "reference = \"Q", 1);
    assert!(Approved::parse("rie.approved", &bad).is_err());
}

/// Of what is authored, and not of where it is in the file.
#[test]
fn the_digest_is_of_what_is_said() {
    let bench = demo();
    let of = |text: &str| digest(&bench, &def(text));
    let base = of(own());
    let first = own().find("[[hazard]]").unwrap();
    let second = first + 1 + own()[first + 1..].find("[[hazard]]").unwrap();
    let (head, rest) = own().split_at(first);
    let (hazard, rest) = rest.split_at(second - first);
    assert_eq!(of(&format!("{head}{rest}\n{hazard}")), base);
    assert_eq!(of(&format!("# A comment.\n{}", own())), base);
    for (from, to) in [
        ("for_ms = 2000", "for_ms = 2001"),
        ("above = 0.1 }", "above = 0.2 }"),
        ("values = [2.0, 10.0]", "values = [2.0, 9.0]"),
        ("source = [\"D89\"]", "source = [\"D90\"]"),
        ("recipe = \"descum\"", "recipe = \"oxide_etch\""),
        ("value = 5.0, at", "value = 4.0, at"),
        (
            "why = \"nothing is simulated",
            "why = \"Nothing is simulated",
        ),
    ] {
        assert!(own().contains(from), "{from}");
        assert_ne!(of(&own().replacen(from, to, 1)), base, "{from}");
    }
}

/// A case whose faults come at different points: each is set in its own cycle.
/// One that comes after the run is over is said not to have been set.
#[test]
fn a_case_sets_each_fault_at_its_own_point() {
    let bench = demo();
    let of = |first: &str| {
        let (head, _) = own().split_once("[[case]]").unwrap();
        let text = format!(
            "{head}[[case]]\nname = \"two\"\ntitle = \"One and then the other\"\n\
             behavior = \"chamber.pump_down\"\nfaults = [\n\
             {{ on = \"chamber.g_chamber\", fault = \"leak\", value = 5.0, at = \"after\" }},\n\
             {first}\n]\n"
        );
        let def = def(&text);
        let judge = Judge::new(&bench, &def).unwrap();
        let plan = whole(&bench, &def);
        judge.case(&plan.cases[0], &[]).map(|case| {
            assert_eq!(case.run, "chamber.pump_down");
            case.timeline
        })
    };
    let slow = "{ on = \"chamber.v_gate\", fault = \"slow\", value = 2.0, \
                at = { node = \"Start turbo pump\", pct = 50 } }";
    let two = of(slow).unwrap();
    let at = |what: &str| {
        let mut lines = two.lines.iter();
        let line = lines.find(|(_, text)| text.contains(what));
        line.unwrap_or_else(|| panic!("{what}: {two:#?}")).0
    };
    let (slow_at, leak_at) = (at("v_gate:slow=2"), at("g_chamber:leak=5"));
    assert_eq!(two.lines[0].0, slow_at);
    assert!(slow_at < at("chamber.v_gate valve.open"));
    assert!(at("chamber.pump_down succeeds") < leak_at);
    assert!(leak_at < at("chamber.v_gate tripped"));

    let stuck = "{ on = \"chamber.v_rough\", fault = \"stuck\", at = \"before\" }";
    let over = of(stuck).unwrap();
    let said = "chamber.g_chamber:leak=5 was not set: the run was over before it";
    assert!(over.found.iter().any(|f| f == said), "{over:#?}");

    let inside = slow.replacen("Start turbo pump", "Close roughing valve", 1);
    let why = of(&inside).unwrap_err();
    assert!(
        why.contains("case `two`: `chamber.pump_down` has no point"),
        "{why}"
    );
}

/// A behavior alone brings the tool's behaviors that run it, and names those
/// that only start from it.
#[test]
fn a_part_is_a_behavior_and_what_runs_it() {
    let (bench, def) = (demo(), def(own()));
    let plan = whole(&bench, &def);
    let names = |name: &str| {
        let part = plan.part(&bench, name).unwrap();
        let run = part.plan.behaviors.iter().map(|b| b.name.clone());
        (run.collect::<Vec<_>>(), part)
    };
    let (run, part) = names("chamber.pump_down");
    assert_eq!(
        run,
        [
            "tool.prepare",
            "tool.run_recipe[descum]",
            "chamber.pump_down"
        ]
    );
    assert!(part.from_it.contains(&"chamber.vent".to_owned()));
    assert!(
        part.plan
            .cases
            .iter()
            .any(|c| c.name == "dead_gauge_and_leak")
    );
    assert_eq!(part.plan.faults, plan.faults);
    for name in ["chamber.process", "chamber.process[descum]"] {
        let (run, part) = names(name);
        assert_eq!(run, ["tool.run_recipe[descum]", "chamber.process[descum]"]);
        assert!(part.plan.cases.is_empty());
    }
    assert_eq!(names("tool.shut_down").0, ["tool.shut_down"]);
    for (name, wanted) in [
        ("chamber.went", "there is no behavior `chamber.went`"),
        ("chamber.process[other]", "is not tried"),
    ] {
        let why = plan.part(&bench, name).unwrap_err();
        assert!(why.contains(wanted), "{why}");
    }
}
