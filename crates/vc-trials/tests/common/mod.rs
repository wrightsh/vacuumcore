//! The demo tool ready for trials, for more than one test file.

#![allow(clippy::unwrap_used, dead_code)] // test helpers

use vc_config::{
    BehaviorSource, Catalogue, CheckedRecipe, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, DEMO_RECIPES,
    check_recipe, parse_recipe, resolve, resolve_behaviors, resolve_devices,
};
use vc_sim::Fault;
use vc_trials::{Bench, Case};

pub fn demo() -> Bench {
    tool(DEMO_BUS, DEMO_DEVICES)
}

/// The demo's behaviors on these files.
pub fn tool(bus: &str, devices: &str) -> Bench {
    let files = DEMO_BEHAVIORS.map(|(owner, text)| (owner, text.to_owned()));
    build(bus, devices, &files)
}

/// The demo with these behavior files.
pub fn with_behaviors(files: &[(&str, String)]) -> Bench {
    build(DEMO_BUS, DEMO_DEVICES, files)
}

fn build(bus: &str, devices: &str, files: &[(&str, String)]) -> Bench {
    let bus = resolve("bus.toml", bus, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
    let sources = files.iter().map(|(owner, text)| BehaviorSource {
        owner,
        file: "behaviors.json",
        text,
    });
    let sources: Vec<BehaviorSource<'_>> = sources.collect();
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    Bench::new(bus, devices, behaviors, Vec::new())
}

pub fn recipe(bench: &Bench, name: &str) -> CheckedRecipe {
    let (_, text) = DEMO_RECIPES.iter().find(|(n, _)| *n == name).unwrap();
    check_recipe(&parse_recipe(text).unwrap(), &bench.behaviors).unwrap()
}

/// `run` from where the behaviors of `from` leave the tool.
pub fn case(bench: &Bench, from: &[&str], run: &str, with: Option<&str>) -> Case {
    let from = from.iter().map(|b| bench.start(b, None).unwrap());
    let with = with.map(|name| recipe(bench, name));
    Case {
        from: from.collect(),
        run: bench.start(run, with).unwrap(),
    }
}

/// A fault by the signal and the word of `--sim-fault`.
pub fn fault(bench: &Bench, signal: &str, kind: &str, value: Option<f64>) -> Fault {
    let all = bench.faults();
    let mut found = all.iter();
    let here = found.find(|f| f.signal == signal && f.row.kind.name() == kind);
    here.unwrap().at(value)
}
