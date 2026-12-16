//! Recipe files (Goal 9 step 9.5, D99), against a recipe behavior on the
//! demo chamber: a good recipe compiles to its table, and each kind of
//! invalid recipe is listed with the step and the parameter.

#![allow(clippy::unwrap_used)] // test helpers

use vc_api::behavior::{BehaviorId, ParamId, RecipeKey};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, RecipeCell, RecipeDef,
    ResolvedBehaviors, check_recipe, parse_recipe, problems_text, resolve, resolve_behaviors,
    resolve_devices,
};

/// The design's `chamber.process`, with the regulation a run parameter
/// (D103).
const CHAMBER: &str = r#"{ "states": ["processing", "high_vacuum"], "behaviors": [
  { "name": "pump_down", "root": { "kind": "success" } },
  { "name": "process", "recipe": { "max_steps": 3,
    "run": [
      { "name": "base_pressure", "type": "float", "unit": "Torr",
        "min": 1e-6, "max": 1e-3, "default": 5e-5 },
      { "name": "rf_mode", "type": "choice",
        "options": [ { "name": "forward" }, { "name": "load" } ], "default": "forward" } ],
    "step": [
      { "name": "time", "type": "time", "min": 1, "max": 3600, "default": 10 },
      { "name": "ar_flow", "type": "float", "unit": "sccm", "min": 5, "max": 150, "default": 50 },
      { "name": "rf_power", "type": "float", "unit": "W", "min": 10, "max": 600, "default": 100 } ] },
    "root": { "kind": "sequence", "children": [
      { "kind": "wait_until", "timeout_ms": 60000,
        "conditions": [ { "device": "g_chamber", "below": { "param": "base_pressure" } } ] },
      { "kind": "selector", "children": [
        { "kind": "check", "conditions": [ { "param": "rf_mode", "is": "forward" } ] },
        { "kind": "success" } ] },
      { "kind": "steps", "children": [ { "kind": "sequence", "children": [
        { "kind": "command", "commands": [
          { "device": "mfc_ar", "command": "mfc.set_flow", "value": { "param": "ar_flow" } },
          { "device": "rf", "command": "rf.set_power", "value": { "param": "rf_power" } } ] },
        { "kind": "wait", "ms": { "param": "time" } } ] } ] } ] } } ] }"#;

const OXIDE_ETCH: &str = r#"{ "for": "chamber.process",
  "title": "Oxide etch",
  "note": "Standard etch, 300 W.",
  "run": { "base_pressure": 5e-5, "rf_mode": "load" },
  "steps": [
    { "name": "Strike", "time": 5, "ar_flow": 100, "rf_power": 50 },
    { "name": "Etch", "time": { "ask": true, "default": 60 }, "ar_flow": 100, "rf_power": 300 }
  ] }"#;

fn behaviors_with(devices: &str, chamber: &str) -> ResolvedBehaviors {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
    let sources = [
        BehaviorSource {
            owner: "chamber",
            file: "chamber.json",
            text: chamber,
        },
        BehaviorSource {
            owner: "loadlock",
            file: "loadlock.json",
            text: DEMO_BEHAVIORS[2].1,
        },
    ];
    resolve_behaviors(&sources, &devices, &bus).expect("the behaviors load")
}

fn behaviors() -> ResolvedBehaviors {
    behaviors_with(DEMO_DEVICES, CHAMBER)
}

/// OXIDE_ETCH with `from` replaced by `to`, once.
fn etch_with(from: &str, to: &str) -> String {
    assert_eq!(OXIDE_ETCH.matches(from).count(), 1, "{from}");
    OXIDE_ETCH.replacen(from, to, 1)
}

/// The problems of `text` against [`behaviors`], as one line.
fn invalid(text: &str) -> String {
    invalid_against(text, &behaviors())
}

fn invalid_against(text: &str, behaviors: &ResolvedBehaviors) -> String {
    let def = match parse_recipe(text) {
        Ok(def) => def,
        Err(problem) => return problem.to_string(),
    };
    match check_recipe(&def, behaviors) {
        Ok(_) => panic!("valid: {text}"),
        Err(problems) => problems_text(&problems),
    }
}

#[test]
fn a_good_recipe_compiles_to_its_table() {
    let def = parse_recipe(OXIDE_ETCH).expect("parses");
    assert_eq!(def.behavior, "chamber.process");
    assert_eq!(def.title.as_deref(), Some("Oxide etch"));
    assert_eq!(def.steps[1].name, "Etch");
    let checked = check_recipe(&def, &behaviors()).expect("valid");
    assert_eq!(checked.behavior, BehaviorId(1));
    // Run values in the shape's order; a choice as its option's place.
    assert_eq!(checked.run, [5e-5, 1.0]);
    // Per step: a time in milliseconds, then the floats.
    assert_eq!(
        checked.steps,
        [vec![5000.0, 100.0, 50.0], vec![60_000.0, 100.0, 300.0]]
    );
    // The asked cell runs with its default, and is listed (D100).
    assert_eq!(checked.asked.len(), 1);
    assert_eq!(checked.asked[0].step, Some(2));
    assert_eq!(checked.asked[0].param, "time");
    assert_eq!(checked.asked[0].value, RecipeCell::Number(60.0));

    let table = checked.table(RecipeKey(3)).expect("a table");
    assert_eq!(table.key, RecipeKey(3));
    assert_eq!(table.steps(), 2);
    // ParamId: run parameters first, then step parameters.
    assert_eq!(table.value(ParamId(1), 0), Some(1.0));
    assert_eq!(table.value(ParamId(2), 1), Some(60_000.0));
    assert_eq!(table.value(ParamId(4), 1), Some(300.0));
}

#[test]
fn a_recipe_is_written_back_as_it_was_read() {
    let def = parse_recipe(OXIDE_ETCH).expect("parses");
    let text = def.to_json();
    let again = parse_recipe(&text).expect("parses again");
    assert_eq!(again, def);
    // Keys keep their order: what a person typed is where they left it.
    let order = [
        "\"for\"",
        "\"title\"",
        "\"note\"",
        "\"run\"",
        "\"steps\"",
        "\"Strike\"",
        "\"Etch\"",
    ];
    let at: Vec<usize> = order.iter().map(|k| text.find(k).expect(k)).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{text}");
    assert!(
        text.contains(r#""time": {"ask":true,"default":60.0}"#),
        "{text}"
    );
    let empty = RecipeDef {
        behavior: "chamber.process".into(),
        ..RecipeDef::default()
    };
    assert_eq!(parse_recipe(&empty.to_json()).unwrap(), empty);
}

#[test]
fn a_for_that_names_no_recipe_behavior() {
    let text = etch_with("chamber.process", "chamber.pump_down");
    assert_eq!(
        invalid(&text),
        "`for`: there is no behavior `chamber.pump_down` that takes a recipe"
    );
    assert!(invalid(&etch_with("chamber.process", "etcher.process")).contains("etcher.process"));
}

#[test]
fn a_parameter_the_recipe_lacks_or_the_shape_lacks() {
    assert_eq!(
        invalid(&etch_with(
            r#""ar_flow": 100, "rf_power": 50"#,
            r#""rf_power": 50"#
        )),
        "step 1 (Strike): ar_flow is missing"
    );
    assert_eq!(
        invalid(&etch_with(
            r#""rf_mode": "load""#,
            r#""rf_mode": "load", "bias": 3"#
        )),
        "bias is not a parameter of this behavior"
    );
    assert_eq!(
        invalid(&etch_with(
            r#""rf_mode": "load""#,
            r#""rf_mode": "load", "time": 3"#
        )),
        "time is a step parameter; give it in each step"
    );
    assert_eq!(
        invalid(&etch_with(
            r#""rf_power": 50 }"#,
            r#""rf_power": 50, "rf_mode": "load" }"#
        )),
        "step 1 (Strike): rf_mode is a run parameter; give it once, in `run`"
    );
}

#[test]
fn a_value_of_the_wrong_type_or_outside_its_range() {
    assert_eq!(
        invalid(&etch_with(r#""rf_power": 300"#, r#""rf_power": 800"#)),
        "step 2 (Etch): rf_power 800 W is above 600 W"
    );
    assert_eq!(
        invalid(&etch_with(r#""rf_power": 50"#, r#""rf_power": 5"#)),
        "step 1 (Strike): rf_power 5 W is below 10 W"
    );
    assert_eq!(
        invalid(&etch_with(r#""time": 5"#, r#""time": 7200"#)),
        "step 1 (Strike): time 7200 s is above 3600 s"
    );
    assert_eq!(
        invalid(&etch_with(r#""time": 5"#, r#""time": "5""#)),
        "step 1 (Strike): time must be a number"
    );
    assert_eq!(
        invalid(&etch_with(
            r#""rf_mode": "load""#,
            r#""rf_mode": "reflected""#
        )),
        "rf_mode `reflected` is not an option; use \"forward\" or \"load\""
    );
    assert_eq!(
        invalid(&etch_with(r#""rf_mode": "load""#, r#""rf_mode": 1"#)),
        "rf_mode must be an option's name in quotes"
    );
    // An asked value's default meets the limits like any other (D100).
    assert_eq!(
        invalid(&etch_with(r#""default": 60"#, r#""default": 6000"#)),
        "step 2 (Etch): time 6000 s is above 3600 s"
    );
    // Every problem is listed.
    let both = etch_with(r#""rf_power": 300"#, r#""rf_power": 800"#).replacen(
        r#""rf_mode": "load""#,
        r#""rf_mode": "reflected""#,
        1,
    );
    let text = invalid(&both);
    assert!(
        text.contains("rf_mode `reflected`") && text.contains("800 W"),
        "{text}"
    );
}

#[test]
fn no_steps_or_too_many() {
    assert_eq!(
        invalid(
            r#"{ "for": "chamber.process", "run": { "base_pressure": 5e-5, "rf_mode": "load" },
                     "steps": [] }"#
        ),
        "has no steps; a recipe has at least one"
    );
    let step = r#"{ "name": "S", "time": 5, "ar_flow": 100, "rf_power": 50 }"#;
    let text = format!(
        r#"{{ "for": "chamber.process", "run": {{ "base_pressure": 5e-5, "rf_mode": "load" }},
             "steps": [ {step}, {step}, {step}, {step} ] }}"#
    );
    assert_eq!(
        invalid(&text),
        "4 steps; a recipe for `chamber.process` has at most 3"
    );
}

#[test]
fn a_file_that_does_not_parse() {
    assert!(invalid("{ \"for\": ").starts_with("not valid JSON"));
    assert_eq!(invalid("[1]"), "must be an object, `{ … }`");
    assert_eq!(
        invalid(&etch_with(r#""note""#, r#""notes""#)),
        "`notes`: unknown key"
    );
    assert_eq!(
        invalid(&etch_with(r#"{ "name": "Strike", "#, r#"{ "#)),
        "step 1: `name` is missing; a step has a name"
    );
    assert_eq!(
        invalid(&etch_with(
            r#""ask": true"#,
            r#""ask": true, "prompt": "?""#
        )),
        "step 2 (Etch): time `prompt`: unknown key"
    );
    assert_eq!(
        invalid(&etch_with(r#""ask": true"#, r#""ask": false"#)),
        "step 2 (Etch): time `ask` must be true, or the value given plainly"
    );
}

/// D96: a device file changed later makes a recipe that no longer fits
/// invalid, naming the device; nothing is clamped.
#[test]
fn a_narrowed_device_makes_a_valid_recipe_invalid() {
    let full_scale = "full_scale = 200.0";
    assert_eq!(DEMO_DEVICES.matches(full_scale).count(), 1);
    let narrowed = DEMO_DEVICES.replacen(full_scale, "full_scale = 80.0", 1);
    let behaviors = behaviors_with(&narrowed, CHAMBER);
    assert_eq!(
        invalid_against(OXIDE_ETCH, &behaviors),
        "step 1 (Strike): ar_flow 100 sccm is above 80 sccm, what `chamber.mfc_ar` takes; \
         step 2 (Etch): ar_flow 100 sccm is above 80 sccm, what `chamber.mfc_ar` takes"
    );
}

/// D99: a parameter added to the shape makes the recipes for it invalid
/// until they are saved again; no default goes in unseen.
#[test]
fn a_new_parameter_in_the_shape_makes_a_recipe_invalid() {
    let added = CHAMBER.replacen(
        r#"{ "name": "time", "type": "time","#,
        r#"{ "name": "o2_flow", "type": "float", "unit": "sccm", "min": 1, "max": 40,
          "default": 5 },
      { "name": "time", "type": "time","#,
        1,
    );
    let added = added.replacen(
        r#"{ "device": "rf", "command": "rf.set_power","#,
        r#"{ "device": "mfc_o2", "command": "mfc.set_flow", "value": { "param": "o2_flow" } },
          { "device": "rf", "command": "rf.set_power","#,
        1,
    );
    let behaviors = behaviors_with(DEMO_DEVICES, &added);
    assert_eq!(
        invalid_against(OXIDE_ETCH, &behaviors),
        "step 1 (Strike): o2_flow is missing; step 2 (Etch): o2_flow is missing"
    );
}

#[test]
fn a_step_parameter_cannot_be_called_name() {
    let bad = CHAMBER.replacen(
        r#"{ "name": "time", "type""#,
        r#"{ "name": "name", "type""#,
        1,
    );
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let sources = [BehaviorSource {
        owner: "chamber",
        file: "chamber.json",
        text: &bad,
    }];
    let message = resolve_behaviors(&sources, &devices, &bus)
        .expect_err("refused")
        .to_string();
    assert!(message.contains("`name` is a step's own name"), "{message}");
}

// The demo tool's own recipes (step 9.8).

#[test]
fn the_demo_recipes_are_valid_for_the_demo_process() {
    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bus.toml", DEMO_BUS, &catalogue).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let sources: Vec<BehaviorSource<'_>> = DEMO_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: owner,
            text,
        })
        .collect();
    let all = resolve_behaviors(&sources, &devices, &bus).unwrap();
    // Each type in both lists.
    let (_, _, shape) = vc_config::recipe_behavior(&all, "chamber.process").unwrap();
    for scope in [vc_config::ParamScope::Run, vc_config::ParamScope::Step] {
        let kinds: Vec<&str> = shape
            .params
            .iter()
            .filter(|p| p.scope == scope)
            .map(|p| match p.kind {
                vc_config::ParamKind::Float { .. } => "float",
                vc_config::ParamKind::Time => "time",
                vc_config::ParamKind::Choice { .. } => "choice",
            })
            .collect();
        for kind in ["float", "time", "choice"] {
            assert!(kinds.contains(&kind), "{scope:?} has no {kind}");
        }
    }
    // The tool passes its recipe to it.
    let tool = all.owner("tool").unwrap();
    let run_recipe = &tool.behaviors[usize::from(tool.behavior("run_recipe").unwrap().0)];
    assert!(run_recipe.passes.is_some());

    // Every demo recipe checks; the two of `chamber.process` are first.
    let checked: Vec<_> = vc_config::DEMO_RECIPES
        .iter()
        .map(|(name, text)| {
            let def = parse_recipe(text).unwrap();
            let checked = check_recipe(&def, &all)
                .unwrap_or_else(|p| panic!("{name}: {}", problems_text(&p)));
            assert!(checked.table(RecipeKey(1)).is_some());
            checked
        })
        .collect();
    let modes: Vec<f64> = checked[..2].iter().map(|c| c.run[2]).collect();
    // The flow checks' (Goal 13): four points each, a settle of 2 s.
    for (name, text) in &vc_config::DEMO_RECIPES[2..] {
        let def = parse_recipe(text).unwrap();
        assert!(def.behavior.starts_with("chamber.flow_check_"), "{name}");
        assert_eq!(def.steps.len(), 4, "{name}");
    }
    // Both branches of the regulation, and of the plasma.
    assert_eq!(modes, [1.0, 0.0], "oxide_etch in load, descum forward");
    let descum = parse_recipe(vc_config::DEMO_RECIPES[1].1).unwrap();
    assert_eq!(
        descum.steps[0].cell("plasma"),
        Some(&RecipeCell::Name("off".into()))
    );
}
