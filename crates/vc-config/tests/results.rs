//! Results in behavior files (Goal 13 step 13.5, D144 to D147), on the
//! demo tool: a system behavior with a log names what the recorder
//! calculates when a run ends, a rate or a flow over one of its windows.
//! Each bad result is refused with the owner, the behavior, and the key.

#![allow(clippy::unwrap_used)] // test helpers

use serde_json::{Value, json};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, ResolvedBehaviors,
    ResultKind, Source, parse_behavior_file, rate_scale, resolve, resolve_behaviors,
    resolve_devices,
};

/// A flow check much like the demo's: settings, a recipe with a run
/// temperature and a step flow, three windows, and the three results of
/// the design.
fn base() -> Value {
    json!({
      "states": [],
      "settings": [
        { "name": "volume", "type": "float", "unit": "l", "min": 1, "max": 500, "default": 20 },
        { "name": "leak_rate_limit", "type": "float", "unit": "mTorr/min",
          "min": 0, "max": 1000, "default": 10 },
        { "name": "hold_rate_min", "type": "float", "unit": "mTorr/min",
          "min": -1000, "max": 1000, "default": -5 },
        { "name": "hold_rate_max", "type": "float", "unit": "mTorr/min",
          "min": -1000, "max": 1000, "default": 15 },
        { "name": "flow_tolerance", "type": "float", "unit": "%", "min": 0.1, "max": 50,
          "default": 2 },
        { "name": "base_pressure", "type": "float", "unit": "Torr", "min": 1e-6, "max": 1,
          "default": 5e-5 }
      ],
      "behaviors": [ {
        "name": "flow_check",
        "recipe": {
          "run": [ { "name": "temperature", "type": "float", "unit": "°C", "min": 0,
                     "max": 100, "default": 20 } ],
          "step": [ { "name": "flow", "type": "float", "unit": "sccm", "min": 0, "max": 200,
                      "default": 50 },
                    { "name": "time", "type": "time", "min": 1, "max": 600, "default": 30 } ] },
        "log": { "entries": [ { "variable": "g_chamber.pressure" },
                              { "variable": "apc.pressure" },
                              { "variable": "mfc_ar.flow" } ] },
        "results": [
          { "name": "leak_rate", "title": "Leak-up rate", "kind": "rate",
            "variable": "g_chamber.pressure", "window": "leak",
            "unit": "mTorr/min", "max": { "setting": "leak_rate_limit" } },
          { "name": "flow", "title": "Flow", "kind": "flow",
            "variable": "apc.pressure", "window": "fill",
            "subtract": "leak_rate",
            "volume": { "setting": "volume" },
            "temperature": { "param": "temperature" },
            "reference_c": 0,
            "expected": { "param": "flow" },
            "tolerance_pct": { "setting": "flow_tolerance" } },
          { "name": "hold_rate", "kind": "rate",
            "variable": "apc.pressure", "window": "hold", "unit": "mTorr/min",
            "min": { "setting": "hold_rate_min" }, "max": { "setting": "hold_rate_max" } }
        ],
        "root": { "kind": "steps", "children": [ { "kind": "sequence", "children": [
          { "kind": "wait", "ms": 1000, "window": "leak" },
          { "kind": "command", "commands": [ { "device": "mfc_ar", "command": "mfc.set_flow",
              "value": { "param": "flow" } } ] },
          { "kind": "wait", "ms": { "param": "time" }, "window": "fill" },
          { "kind": "wait", "ms": 1000, "window": "hold" } ] } ] }
      } ]
    })
}

/// A whole-run version: the leak-up before the steps.
fn whole_run_leak(file: &mut Value) {
    let root = &mut file["behaviors"][0]["root"];
    let leak = root["children"][0]["children"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    *root = json!({ "kind": "sequence", "children": [ leak, root.clone() ] });
}

fn load(chamber: &str) -> Result<ResolvedBehaviors, String> {
    let bus = resolve(
        "bus.toml",
        DEMO_BUS,
        &Catalogue::builtin().expect("catalogue"),
    )
    .expect("demo bus");
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).expect("demo devices");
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
    resolve_behaviors(&sources, &devices, &bus).map_err(|e| e.to_string())
}

/// The problem with the base file after `edit`.
fn refused(edit: impl FnOnce(&mut Value)) -> String {
    let mut file = base();
    edit(&mut file);
    match load(&file.to_string()) {
        Ok(_) => panic!("accepted: {file:#}"),
        Err(e) => e,
    }
}

fn result(file: &mut Value, n: usize) -> &mut Value {
    &mut file["behaviors"][0]["results"][n]
}

fn assert_has(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "`{part}` not in: {text}");
    }
}

#[test]
fn the_designs_three_results_resolve() {
    let tool = load(&base().to_string()).unwrap_or_else(|e| panic!("{e}"));
    let b = &tool.owner("chamber").expect("chamber").behaviors[0];
    let names: Vec<_> = b.results.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["leak_rate", "flow", "hold_rate"]);

    let leak = &b.results[0];
    assert_eq!(leak.label(), "Leak-up rate");
    assert_eq!(leak.kind_name(), "rate");
    assert_eq!(
        (
            leak.variable.as_str(),
            leak.column,
            leak.variable_unit.as_deref()
        ),
        ("g_chamber.pressure", 0, Some("Torr"))
    );
    assert_eq!((leak.window.as_str(), leak.window_number), ("leak", 1));
    assert!(leak.per_step);
    assert_eq!(leak.unit, "mTorr/min");
    assert_eq!(
        leak.kind,
        ResultKind::Rate {
            min: None,
            max: Some(Source::Setting("leak_rate_limit".into()))
        }
    );

    let flow = &b.results[1];
    assert_eq!(
        (flow.column, flow.window_number, flow.unit.as_str()),
        (1, 2, "sccm")
    );
    assert_eq!(
        flow.kind,
        ResultKind::Flow {
            subtract: Some("leak_rate".into()),
            volume: Source::Setting("volume".into()),
            temperature: Source::Param("temperature".into()),
            reference_c: 0.0,
            expected: Some(Source::Param("flow".into())),
            tolerance_pct: Some(Source::Setting("flow_tolerance".into())),
        }
    );

    // Written back as read.
    let file = tool.owner("chamber").expect("chamber").file();
    let again = parse_behavior_file(&file.to_json()).expect("reads back");
    assert_eq!(again, file);
    assert_eq!(again.behaviors[0].results.len(), 3);
}

#[test]
fn a_results_window_outside_steps_has_one_value_for_the_run() {
    let mut file = base();
    whole_run_leak(&mut file);
    let tool = load(&file.to_string()).unwrap_or_else(|e| panic!("{e}"));
    let b = &tool.owner("chamber").expect("chamber").behaviors[0];
    assert!(!b.results[0].per_step);
    assert!(b.results[1].per_step);
}

#[test]
fn a_rates_unit_is_its_variables_or_torr_or_mtorr_per_second_or_minute() {
    // One Torr a second is 60 000 mTorr a minute.
    assert_eq!(rate_scale("mTorr/min", Some("Torr")), Some(60_000.0));
    assert_eq!(rate_scale("Torr/s", Some("mTorr")), Some(1e-3));
    assert_eq!(rate_scale("sccm/min", Some("sccm")), Some(60.0));
    assert_eq!(rate_scale("sccm/h", Some("sccm")), None);
    assert_eq!(rate_scale("Torr/s", Some("sccm")), None);
    assert_eq!(rate_scale("Torr", Some("Torr")), None);

    let e = refused(|f| result(f, 0)["unit"] = json!("sccm/min"));
    assert_has(
        &e,
        &[
            "owner `chamber`",
            "behavior `flow_check`",
            "key `results[0].unit`",
            "`sccm/min` is not a rate of `g_chamber.pressure`, which is in Torr; use Torr or mTorr",
        ],
    );
    let e = refused(|f| {
        result(f, 0).as_object_mut().unwrap().remove("unit");
    });
    assert_has(&e, &["key `results[0].unit`", "missing"]);
}

#[test]
fn a_variable_or_window_the_behavior_does_not_have_is_refused() {
    let e = refused(|f| result(f, 0)["variable"] = json!("g_fore.pressure"));
    assert_has(
        &e,
        &[
            "key `results[0].variable`",
            "`g_fore.pressure` is not in this behavior's `log`",
        ],
    );
    // Named by its full name, it is found.
    let mut file = base();
    result(&mut file, 0)["variable"] = json!("chamber.g_chamber.pressure");
    load(&file.to_string()).unwrap_or_else(|e| panic!("{e}"));

    let e = refused(|f| result(f, 0)["window"] = json!("purge"));
    assert_has(
        &e,
        &[
            "key `results[0].window`",
            "`purge` is not a window of this behavior",
        ],
    );
}

#[test]
fn results_need_a_log() {
    let e = refused(|f| {
        f["behaviors"][0].as_object_mut().unwrap().remove("log");
    });
    assert_has(
        &e,
        &[
            "behavior `flow_check`",
            "key `results`",
            "the behavior has no `log`",
        ],
    );
}

#[test]
fn each_bad_result_is_refused_by_key() {
    type Edit = fn(&mut Value);
    let cases: &[(Edit, &[&str])] = &[
        (
            |f| result(f, 0)["kind"] = json!("mean"),
            &["key `results[0].kind`", "no result kind `mean`"],
        ),
        (
            |f| result(f, 0)["name"] = json!("Leak"),
            &["key `results[0].name`", "lower-case"],
        ),
        (
            |f| result(f, 2)["name"] = json!("flow"),
            &["key `results[2].name`", "`flow` is used twice"],
        ),
        (
            |f| result(f, 0)["volume"] = json!(20),
            &[
                "key `results[0].volume`",
                "does not apply to a `rate` result",
            ],
        ),
        (
            |f| result(f, 1)["unit"] = json!("sccm"),
            &["key `results[1].unit`", "does not apply to a `flow` result"],
        ),
        (
            |f| result(f, 1)["max"] = json!(5),
            &["key `results[1].max`", "does not apply to a `flow` result"],
        ),
        (
            |f| result(f, 0)["max"] = json!({ "param": "flow" }),
            &["key `results[0].max`", "a limit is a number or a setting"],
        ),
        (
            |f| result(f, 0)["max"] = json!({ "setting": "volume" }),
            &[
                "key `results[0].max`",
                "setting `volume` is in l; this needs mTorr/min",
            ],
        ),
        (
            |f| result(f, 0)["max"] = json!({ "setting": "nothing" }),
            &["key `results[0].max`", "no setting `nothing`"],
        ),
        (
            |f| {
                result(f, 2)["min"] = json!(5);
                result(f, 2)["max"] = json!(1);
            },
            &["key `results[2].min`", "5 is above `max` (1)"],
        ),
        (
            |f| result(f, 1)["variable"] = json!("mfc_ar.flow"),
            &[
                "key `results[1].variable`",
                "`mfc_ar.flow` is in sccm; a flow by rate of rise needs a pressure",
            ],
        ),
        (
            |f| {
                result(f, 1).as_object_mut().unwrap().remove("volume");
            },
            &[
                "key `results[1].volume`",
                "missing; the chamber's volume in litres",
            ],
        ),
        (
            |f| result(f, 1)["volume"] = json!(0),
            &["key `results[1].volume`", "must be above zero"],
        ),
        (
            |f| result(f, 1)["volume"] = json!({ "setting": "base_pressure" }),
            &[
                "key `results[1].volume`",
                "setting `base_pressure` is in Torr; this needs l",
            ],
        ),
        (
            |f| {
                result(f, 1).as_object_mut().unwrap().remove("temperature");
            },
            &["key `results[1].temperature`", "missing"],
        ),
        (
            |f| result(f, 1)["temperature"] = json!(-300),
            &["key `results[1].temperature`", "above -273.15"],
        ),
        (
            |f| result(f, 1)["reference_c"] = json!(-300),
            &["key `results[1].reference_c`", "above -273.15"],
        ),
        (
            |f| result(f, 1)["expected"] = json!({ "param": "temperature" }),
            &[
                "key `results[1].expected`",
                "parameter `temperature` is in °C; this needs sccm",
            ],
        ),
        (
            |f| {
                result(f, 1).as_object_mut().unwrap().remove("expected");
            },
            &[
                "key `results[1].tolerance_pct`",
                "applies only with `expected`",
            ],
        ),
        (
            |f| result(f, 1)["tolerance_pct"] = json!({ "param": "flow" }),
            &[
                "key `results[1].tolerance_pct`",
                "a limit is a number or a setting",
            ],
        ),
        (
            |f| result(f, 1)["subtract"] = json!("flow"),
            &["key `results[1].subtract`", "`flow` is not a `rate` result"],
        ),
        (
            |f| result(f, 1)["subtract"] = json!("nothing"),
            &[
                "key `results[1].subtract`",
                "`nothing` is not a `rate` result",
            ],
        ),
        (
            |f| result(f, 0)["window_size"] = json!(3),
            &["key `results[0].window_size`", "unknown key"],
        ),
    ];
    for (edit, parts) in cases {
        let e = refused(edit);
        assert_has(&e, &["owner `chamber`", "behavior `flow_check`"]);
        assert_has(&e, parts);
    }
}

#[test]
fn a_step_parameter_is_read_only_by_a_result_under_steps() {
    // The leak-up moved before the steps reads `flow` per step: refused.
    let e = refused(|f| {
        whole_run_leak(f);
        let leak = result(f, 0);
        leak["kind"] = json!("flow");
        leak.as_object_mut().unwrap().remove("unit");
        leak.as_object_mut().unwrap().remove("max");
        leak["volume"] = json!(20);
        leak["temperature"] = json!(20);
        leak["expected"] = json!({ "param": "flow" });
        result(f, 1).as_object_mut().unwrap().remove("subtract");
    });
    assert_has(
        &e,
        &["key `results[0].expected`", "`flow` is a step parameter"],
    );
}

#[test]
fn a_whole_run_flow_cannot_take_away_a_rate_per_step() {
    let e = refused(|f| {
        // Leak-up per step, fill before the steps.
        let root = &mut f["behaviors"][0]["root"];
        let steps = root["children"][0]["children"].as_array_mut().unwrap();
        let fill = steps.remove(2);
        let mut fill = fill;
        fill["ms"] = json!(1000);
        *root = json!({ "kind": "sequence", "children": [ fill, root.clone() ] });
        result(f, 1)["expected"] = json!(50);
    });
    assert_has(
        &e,
        &[
            "key `results[1].subtract`",
            "`leak_rate` has a value per step",
        ],
    );
}

#[test]
fn at_most_sixteen_results() {
    let e = refused(|f| {
        let many: Vec<Value> = (0..17)
            .map(|n| {
                json!({ "name": format!("r{n}"), "kind": "rate", "variable": "g_chamber.pressure",
                        "window": "leak", "unit": "Torr/s" })
            })
            .collect();
        f["behaviors"][0]["results"] = json!(many);
    });
    assert_has(
        &e,
        &[
            "key `results`",
            "17 results; a behavior can have at most 16",
        ],
    );
}
