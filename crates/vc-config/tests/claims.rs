//! `definitions` and `rest` in behavior files (Goal 23, D222), on the demo
//! tool: read, written back, refused by name, and compiled into nothing.

#![allow(clippy::unwrap_used)] // test helpers

use vc_config::{
    BehaviorSource, Catalogue, Claim, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, ResolvedBehaviors,
    parse_behavior_file, resolve, resolve_behaviors, resolve_devices,
};

/// The demo tool with one owner's file changed.
fn load(owner: &str, change: impl Fn(&str) -> String) -> Result<ResolvedBehaviors, String> {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let texts = DEMO_BEHAVIORS.map(|(o, text)| {
        let text = if o == owner {
            change(text)
        } else {
            text.to_owned()
        };
        (o, text)
    });
    let sources = texts.iter().map(|(owner, text)| BehaviorSource {
        owner,
        file: "behaviors.json",
        text,
    });
    let sources: Vec<_> = sources.collect();
    resolve_behaviors(&sources, &devices, &bus).map_err(|e| e.to_string())
}

/// The file with nothing for the trials, as one of 0.22 is.
fn without(text: &str) -> String {
    let mut file = parse_behavior_file(text).unwrap();
    file.definitions.clear();
    for b in &mut file.behaviors {
        b.rest = None;
    }
    file.to_json()
}

#[test]
fn the_demos_are_read_and_written_back() {
    for (owner, text) in DEMO_BEHAVIORS {
        let file = parse_behavior_file(text).unwrap();
        assert!(!file.definitions.is_empty(), "{owner}");
        assert_eq!(parse_behavior_file(&file.to_json()).unwrap(), file);
    }
    let demo = load("chamber", str::to_owned).unwrap();
    let chamber = demo.owner("chamber").unwrap();
    let high = chamber.definition(chamber.state("high_vacuum").unwrap());
    // More than a node of a tree can have, since it is on none.
    assert!(matches!(&high.unwrap().claim, Claim::Conditions(all) if all.len() == 10));
    const { assert!(vc_bt::MAX_CONDITIONS < 10) };
    assert!(chamber.behaviors.iter().all(|b| b.rest.is_some()));
    // What the library writes is the file.
    let (_, text) = DEMO_BEHAVIORS
        .iter()
        .find(|(o, _)| *o == "chamber")
        .unwrap();
    assert_eq!(chamber.file(), parse_behavior_file(text).unwrap());
}

/// A file of 0.22 loads as it did, and the task is given the same with them
/// and without.
#[test]
fn the_task_is_given_nothing_of_them() {
    let with = load("chamber", str::to_owned).unwrap();
    let plain = load("chamber", without).unwrap();
    let (with, plain) = (
        with.owner("chamber").unwrap(),
        plain.owner("chamber").unwrap(),
    );
    assert!(plain.definitions.is_empty() && plain.behaviors[0].rest.is_none());
    for (a, b) in with.behaviors.iter().zip(&plain.behaviors) {
        assert_eq!(a.behavior(), b.behavior(), "{}", a.name);
    }
    for (a, b) in with.settings.iter().zip(&plain.settings) {
        assert_eq!(a.bindings, b.bindings, "{}", a.name);
    }
}

#[test]
fn each_thing_that_is_wrong_is_named() {
    let rest = r#""rest": { "conditions": ["#;
    let high = r#""high_vacuum": { "conditions": ["#;
    let first = r#"{ "device": "v_gate", "state": "open" }"#;
    let high = |with: &str| {
        let with = with.to_owned();
        let at = format!("{high}\n      {first}");
        load("chamber", move |t| {
            assert!(t.contains(&at));
            t.replacen(&at, &at.replace(first, &with), 1)
        })
        .unwrap_err()
    };
    let changed = |owner: &str, from: &str, to: &str| {
        load(owner, |t| {
            assert!(t.contains(from), "{from}");
            t.replacen(from, to, 1)
        })
        .unwrap_err()
    };
    for (text, wanted) in [
        (
            high(r#"{ "device": "v_lost", "state": "open" }"#),
            "key `definitions.high_vacuum.conditions[0].device`",
        ),
        (high(r#"{ "device": "v_gate", "state": "ajar" }"#), "ajar"),
        (
            high(r#"{ "device": "loadlock.v_vent", "state": "closed" }"#),
            "`loadlock.v_vent` is not a device of `chamber`",
        ),
        (
            high(r#"{ "device": "g_chamber", "below": { "param": "base_pressure" } }"#),
            "reads no recipe parameter",
        ),
        (
            high(r#"{ "param": "rf_mode", "is": "load" }"#),
            "conditions[0].param`: a definition or a `rest` reads no recipe parameter",
        ),
        (
            changed("chamber", "\"gas_off\": {", "\"gas_on\": {"),
            "key `definitions.gas_on`: `gas_on` is not among `states`",
        ),
        (
            changed(
                "chamber",
                r#""process_aborted": { "none": "#,
                r#""process_aborted": { "why": "#,
            ),
            "definitions.process_aborted.why",
        ),
        (
            changed(
                "chamber",
                "it says what was done, which no reading shows",
                " ",
            ),
            "definitions.process_aborted.none`: empty",
        ),
        (
            changed("chamber", rest, r#""rest": { "none": "x", "conditions": ["#),
            "behavior `pump_down`, key `rest.none`: give `conditions` or `none`",
        ),
        (
            changed(
                "chamber",
                rest,
                r#""rest": { "conditions": [ { "signal": "di.none", "on": true },"#,
            ),
            "behavior `pump_down`, key `rest.conditions[0].signal`",
        ),
        (
            changed(
                "tool",
                r#""title": "Prepare","#,
                r#""title": "Prepare", "rest": { "none": "not here" },"#,
            ),
            "key `rest`: applies only to a system's behavior",
        ),
        (
            changed(
                "tool",
                r#"{ "system": "chamber", "state": "high_vacuum" }"#,
                r#"{ "device": "v_gate", "state": "closed" }"#,
            ),
            "a tool behavior reads system states only",
        ),
    ] {
        assert!(text.contains(wanted), "{wanted:?} is not in: {text}");
        assert!(!text.contains("node "), "it is on no node: {text}");
    }
}
