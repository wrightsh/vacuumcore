//! What is authored, held against the tool (step 23.4): the demo's own is
//! whole, and each thing that is missing or names nothing is said.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use common::{demo, recipe};
use vc_config::{CheckedRecipe, DEMO_BEHAVIORS, DEMO_RECIPES, built_in_file, parse_trials};
use vc_trials::{Bench, Plan};

fn recipes(bench: &Bench) -> Vec<(String, CheckedRecipe)> {
    let all = DEMO_RECIPES.iter();
    all.map(|(n, _)| ((*n).to_owned(), recipe(bench, n)))
        .collect()
}

fn plan(bench: &Bench, text: &str) -> (Plan, Vec<String>) {
    let def = parse_trials("trials.toml", text).unwrap();
    bench.plan(&def, &recipes(bench))
}

fn own() -> &'static str {
    built_in_file("rie/trials.toml").unwrap()
}

#[test]
fn the_demos_own_is_whole() {
    let bench = demo();
    let (plan, problems) = plan(&bench, own());
    assert!(problems.is_empty(), "{problems:#?}");
    assert_eq!(plan.behaviors.len(), 13);
    // Each fault of the table is tried, or has its reason.
    let all = bench.faults();
    assert_eq!(plan.faults.len() + plan.untried.len(), all.len());
    let name = |n: usize| plan.behaviors[n].name.as_str();
    let run = (0..13)
        .find(|n| name(*n) == "chamber.process[descum]")
        .unwrap();
    let lock = (0..13).find(|n| name(*n) == "loadlock.vent").unwrap();
    assert!(plan.met(&bench, run) > 5 * plan.met(&bench, lock));
    // A line that names a part comes before the one for all.
    let values = |fault: &str| {
        let mut found = plan.faults.iter();
        found
            .find(|(f, _)| f.name(None) == fault)
            .unwrap()
            .1
            .clone()
    };
    assert_eq!(values("chamber.v_vent:leaks_by"), [Some(0.03), Some(1.0)]);
    assert_eq!(values("chamber.v_gate:leaks_by"), [Some(1.0)]);
}

#[test]
fn a_line_that_is_wrong_or_missing_is_said() {
    let bench = demo();
    let of = |from: &str, to: &str| {
        assert!(own().contains(from), "{from}");
        plan(&bench, &own().replacen(from, to, 1)).1
    };
    let and = |more: &str| plan(&bench, &format!("{}\n{more}", own())).1;
    let leak = "[[fault]]\non = \"*\"\nfault = \"leak\"\nvalues = [1.0, 5.0]\n";
    for (problems, wanted) in [
        (
            of("chamber.tmp.speed", "chamber.tmp.sped"),
            "hazard `RIE-H1`: `chamber.tmp` has no actual value `sped`; it has speed",
        ),
        (
            of(
                "actual = \"chamber.v_o2.position\", above = 0.0",
                "output = \"chamber.v_o2\", on = true",
            ),
            "`chamber.v_o2` is simulated: name its actual value",
        ),
        (
            // In an `any` list.
            of(
                "any = [\n  { actual = \"chamber.mfc_ar.entering\"",
                "any = [\n  { actual = \"chamber.mfc_ar.leaving\"",
            ),
            "hazard `RIE-H11`: `chamber.mfc_ar` has no actual value `leaving`",
        ),
        (
            of("output = \"chamber.v_h2\"", "output = \"chamber.g_fore\""),
            "`chamber.g_fore` is no device with a digital output",
        ),
        (
            of(leak, ""),
            "`chamber.g_chamber:leak` takes a value: give it `values`, or say why",
        ),
        (
            of("values = [1.0, 5.0]", "values = [1.0, 5000.0]"),
            "`leak` must be 0 to 1000",
        ),
        (
            of("recipe = \"descum\"\n", ""),
            "trial of `chamber.process`: `chamber.process` needs a recipe",
        ),
        (
            of("recipe = \"ar_points\"", "recipe = \"o2_points\""),
            "recipe `o2_points` is not for it",
        ),
        (
            of("recipe = \"ar_points\"", "recipe = \"points\""),
            "there is no recipe `points`",
        ),
        (
            of(
                "behavior = \"loadlock.vent\"",
                "behavior = \"loadlock.went\"",
            ),
            "there is no behavior `loadlock.went`",
        ),
        (
            of("from = [\"tool.prepare\"]", "from = [\"tool.repair\"]"),
            "there is no behavior `tool.repair`",
        ),
        (
            and("[[fault]]\non = \"chamber.v_o2\"\nfault = \"slow\"\nvalues = [2.0]\n"),
            "the line for `slow` on `chamber.v_o2` is for nothing",
        ),
        (
            and("[[fault]]\non = [\"chamber.tmp\"]\nfault = \"stalled\"\nvalues = [1.0]\n"),
            "`chamber.tmp:stalled` takes no value",
        ),
        (
            and(
                "[[untried]]\non = \"chamber.v_vent\"\nfault = \"leaks_by\"\nwhy = \"it does not matter\"\n",
            ),
            "`chamber.v_vent:leaks_by` has values and is untried",
        ),
        (
            of(
                "fault = \"dead\", at = \"after\"",
                "fault = \"stuck\", at = \"after\"",
            ),
            "case `dead_gauge_and_leak`: `chamber.g_chamber` has no fault `stuck`",
        ),
        (
            of(
                "fault = \"dead\", at = \"after\"",
                "fault = \"dead\", at = { node = \"Nowhere\" }",
            ),
            "case `dead_gauge_and_leak`: no node is titled `Nowhere`",
        ),
    ] {
        let found = problems.iter().any(|p| p.contains(wanted));
        assert!(found, "{wanted:?} is not in {problems:#?}");
    }
}

/// A part left out, a behavior left out: each is listed with its reason, and
/// nothing else is lost.
#[test]
fn what_is_not_tried_has_its_reason() {
    let bench = demo();
    let more = "[[untried]]\non = \"chamber.v_gate\"\nfault = \"leaks_by\"\n\
                why = \"a gate has no gas behind it\"\n";
    let (plan, problems) = plan(&bench, &format!("{}\n{more}", own()));
    assert!(problems.is_empty(), "{problems:#?}");
    let why = |name: &str| {
        let mut all = plan.untried.iter();
        all.find(|(n, _)| n == name).map(|(_, w)| w.as_str())
    };
    assert_eq!(
        why("chamber.v_gate:leaks_by"),
        Some("a gate has no gas behind it")
    );
    assert_eq!(why("chamber.v_rough:leaks_by"), None);
}

/// A state that a success ends on, and a behavior's rest, are asked for. An
/// in-between state is not.
#[test]
fn a_state_or_a_behavior_with_nothing_said_is_named() {
    let files = DEMO_BEHAVIORS.map(|(owner, text)| {
        let mut file = vc_config::parse_behavior_file(text).unwrap();
        file.definitions.clear();
        file.behaviors.iter_mut().for_each(|b| b.rest = None);
        (owner, file.to_json())
    });
    let bench = common::with_behaviors(&files);
    let (_, problems) = plan(&bench, own());
    let said = |what: &str| problems.iter().filter(|p| p.contains(what)).count();
    // vented, high_vacuum, gas_flowing, and gas_off; two of the load lock;
    // three of the tool. Not `process_aborted`, which no success ends on.
    assert_eq!(said("has no definition"), 9, "{problems:#?}");
    assert_eq!(said("state `gas_off` of `chamber`"), 1);
    assert_eq!(said("pumping_down") + said("process_aborted"), 0);
    assert_eq!(said("has no `rest`"), 10);
}
