//! System settings in behavior files and `settings.json` (Goal 13 step
//! 13.2, D141), on the demo tool: a system declares named values with a
//! unit and a range, a tree reads one as `{ "setting": … }` wherever it
//! reads a parameter of that type, and `settings.json` gives their
//! values. Each bad declaration, read, or value is refused with the owner
//! or system, the name, and the key.

use vc_api::behavior::{Condition, Leaf, SettingId, Time, Value};
use vc_bt::Kind;
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, ResolvedBehaviors,
    SettingKind, parse_behavior_file, parse_settings, resolve, resolve_behaviors, resolve_devices,
};

/// The chamber's settings in the tests.
const SETTINGS: &str = r#"[
    { "name": "volume", "title": "Chamber volume", "type": "float", "unit": "l",
      "min": 1, "max": 500, "default": 20 },
    { "name": "base_pressure", "title": "Base pressure", "type": "float", "unit": "Torr",
      "min": 1e-6, "max": 1e-3, "default": 5e-5 },
    { "name": "leak_time", "type": "time", "min": 10, "max": 3600, "default": 60 },
    { "name": "ar_flow", "type": "float", "unit": "sccm", "min": 0, "max": 100, "default": 10 }
]"#;

/// A chamber file with `settings` and one behavior, `check`, whose root
/// is `root`; `extra` goes after the root (an `on_abort`).
fn chamber(settings: &str, root: &str, extra: &str) -> String {
    format!(
        r#"{{ "states": [], "settings": {settings},
             "behaviors": [ {{ "name": "check", "root": {root} {extra} }} ] }}"#
    )
}

/// The demo tool with the chamber's file replaced, and the given files
/// for the load lock and the tool, if any.
fn load(
    chamber: &str,
    loadlock: Option<&str>,
    tool: Option<&str>,
) -> Result<ResolvedBehaviors, String> {
    let bus = resolve(
        "bus.toml",
        DEMO_BUS,
        &Catalogue::builtin().expect("catalogue"),
    )
    .expect("demo bus");
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).expect("demo devices");
    let mut sources = vec![
        BehaviorSource {
            owner: "chamber",
            file: "chamber.json",
            text: chamber,
        },
        BehaviorSource {
            owner: "loadlock",
            file: "loadlock.json",
            text: loadlock.unwrap_or(DEMO_BEHAVIORS[2].1),
        },
    ];
    if let Some(text) = tool {
        sources.push(BehaviorSource {
            owner: "tool",
            file: "tool.json",
            text,
        });
    }
    resolve_behaviors(&sources, &devices, &bus).map_err(|e| e.to_string())
}

/// The chamber with the test settings and `root`.
fn with_root(root: &str) -> ResolvedBehaviors {
    load(&chamber(SETTINGS, root, ""), None, None).unwrap_or_else(|e| panic!("{e}"))
}

/// The problem with a chamber file.
fn refused(chamber: &str) -> String {
    match load(chamber, None, None) {
        Ok(_) => panic!("accepted: {chamber}"),
        Err(e) => e,
    }
}

/// The problem with the test settings replaced by `settings`.
fn refused_settings(settings: &str) -> String {
    refused(&chamber(settings, r#"{ "kind": "wait", "ms": 1000 }"#, ""))
}

fn assert_has(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "`{part}` not in: {text}");
    }
}

#[test]
fn declared_settings_resolve_in_order_with_their_limits_and_defaults() {
    let tool = with_root(r#"{ "kind": "wait", "ms": 1000 }"#);
    let chamber = tool.owner("chamber").expect("chamber");
    let names: Vec<_> = chamber.settings.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["volume", "base_pressure", "leak_time", "ar_flow"]);
    let volume = &chamber.settings[0];
    assert_eq!(volume.label(), "Chamber volume");
    assert_eq!(
        volume.kind,
        SettingKind::Float {
            unit: Some("l".into())
        }
    );
    assert_eq!(volume.limits, (1.0, 500.0));
    assert_eq!(volume.default, 20.0);
    let time = &chamber.settings[2];
    assert_eq!(time.kind, SettingKind::Time);
    assert_eq!(time.unit(), Some("s"));
    assert_eq!(time.label(), "leak_time");
    assert_eq!(chamber.setting("leak_time"), Some(SettingId(2)));
    assert!(tool.owner("tool").expect("tool").settings.is_empty());

    // A client is told the names, in order.
    let described = tool.describe();
    let d = described
        .iter()
        .find(|o| o.name == "chamber")
        .expect("chamber");
    assert_eq!(d.settings, names);
}

#[test]
fn settings_are_written_back_as_they_were_read() {
    let tool = with_root(r#"{ "kind": "wait", "ms": { "setting": "leak_time" } }"#);
    let file = tool.owner("chamber").expect("chamber").file();
    let again = parse_behavior_file(&file.to_json()).expect("reads back");
    assert_eq!(again, file);
    assert_eq!(again.settings.len(), 4);
    let ms = again.behaviors[0].root.ms.as_ref().expect("ms");
    assert_eq!(ms.setting(), Some("leak_time"));
    assert_eq!(ms.seconds_text(), "leak_time");
}

#[test]
fn only_the_demo_chamber_declares_settings_and_every_shipped_file_loads() {
    for (owner, text) in DEMO_BEHAVIORS {
        let file = parse_behavior_file(text).unwrap_or_else(|p| panic!("{owner}: {p}"));
        // Goal 13 step 13.9: the chamber's eleven.
        let n = if owner == "chamber" { 11 } else { 0 };
        assert_eq!(file.settings.len(), n, "{owner}");
    }
}

#[test]
fn a_wait_and_a_timeout_read_a_time_setting() {
    let tool = with_root(
        r#"{ "kind": "sequence", "children": [
            { "kind": "wait", "ms": { "setting": "leak_time" } },
            { "kind": "wait_until", "timeout_ms": { "setting": "leak_time" },
              "conditions": [ { "device": "g_chamber", "below": 0.1 } ] } ] }"#,
    );
    let tree = &tool.owner("chamber").expect("chamber").behaviors[0].tree;
    let kinds: Vec<_> = tree.nodes().iter().map(|n| n.kind).collect();
    assert!(
        kinds
            .iter()
            .any(|k| matches!(k, Kind::Wait(Time::Setting(SettingId(2))))),
        "{kinds:?}"
    );
    assert!(
        kinds.iter().any(|k| matches!(
            k,
            Kind::WaitUntil {
                timeout: Some(Time::Setting(SettingId(2))),
                ..
            }
        )),
        "{kinds:?}"
    );
}

#[test]
fn a_threshold_and_a_commands_value_read_a_float_setting() {
    let tool = with_root(
        r#"{ "kind": "sequence", "children": [
            { "kind": "wait_until",
              "conditions": [ { "device": "g_chamber", "below": { "setting": "base_pressure" } } ] },
            { "kind": "command", "commands": [
              { "device": "mfc_ar", "command": "mfc.set_flow",
                "value": { "setting": "ar_flow" } } ] } ] }"#,
    );
    let chamber = tool.owner("chamber").expect("chamber");
    let tree = &chamber.behaviors[0].tree;
    let threshold = (0..tree.nodes().len())
        .flat_map(|n| tree.conditions(vc_bt::NodeId(n as u16)))
        .find_map(|c| match c {
            Condition::Threshold { below, .. } => *below,
            _ => None,
        });
    let command = tree.nodes().iter().find_map(|n| match &n.kind {
        Kind::Leaf(leaf @ Leaf::Command { .. }) => leaf.commands().next().copied(),
        _ => None,
    });
    assert_eq!(threshold, Some(Value::Setting(SettingId(1))));
    let command = command.expect("a command");
    assert_eq!(command.setting, Some(SettingId(3)));
    assert_eq!(command.param, None);

    // Each read on a device is kept, with the behavior's name.
    let bound = |n: usize| {
        chamber.settings[n]
            .bindings
            .iter()
            .map(|(b, _)| b.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(bound(1), ["check"]);
    assert_eq!(bound(3), ["check"]);
    assert!(bound(0).is_empty());
}

#[test]
fn on_abort_reads_a_setting_where_it_reads_no_parameter() {
    let own = chamber(
        SETTINGS,
        r#"{ "kind": "wait", "ms": 1000 }"#,
        r#", "on_abort": { "kind": "wait", "ms": { "setting": "leak_time" } }"#,
    );
    load(&own, None, None).unwrap_or_else(|e| panic!("{e}"));
    let file = format!(
        r#"{{ "settings": {SETTINGS},
             "on_abort": {{ "kind": "wait", "ms": {{ "setting": "leak_time" }} }},
             "behaviors": [ {{ "name": "check", "root": {{ "kind": "wait", "ms": 1000 }} }} ] }}"#
    );
    load(&file, None, None).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_setting_that_is_not_declared_or_of_another_type_is_refused() {
    let e = refused(&chamber(
        SETTINGS,
        r#"{ "kind": "wait", "ms": { "setting": "fill_time" } }"#,
        "",
    ));
    assert_has(
        &e,
        &[
            "owner `chamber`",
            "behavior `check`",
            "key `ms`",
            "no setting `fill_time` in this system",
        ],
    );

    let e = refused(&chamber(
        SETTINGS,
        r#"{ "kind": "wait", "ms": { "setting": "volume" } }"#,
        "",
    ));
    assert_has(
        &e,
        &["key `ms`", "`volume` is a float setting; this needs a time"],
    );

    let e = refused(&chamber(
        SETTINGS,
        r#"{ "kind": "wait_until",
             "conditions": [ { "device": "g_chamber", "below": { "setting": "leak_time" } } ] }"#,
        "",
    ));
    assert_has(&e, &["key `conditions[0].below`", "is a time setting"]);
}

#[test]
fn another_systems_setting_is_refused_with_whose_it_is() {
    let loadlock = r#"{ "states": [],
        "settings": [ { "name": "vent_time", "type": "time", "min": 1, "max": 60, "default": 10 } ],
        "behaviors": [] }"#;
    let own = chamber(
        SETTINGS,
        r#"{ "kind": "wait", "ms": { "setting": "vent_time" } }"#,
        "",
    );
    let e = load(&own, Some(loadlock), None).expect_err("refused");
    assert_has(
        &e,
        &[
            "owner `chamber`",
            "`vent_time` is a setting of system `loadlock`",
        ],
    );
}

#[test]
fn the_tool_declares_and_reads_no_setting() {
    let e = load(
        &chamber(SETTINGS, r#"{ "kind": "wait", "ms": 1000 }"#, ""),
        None,
        Some(
            r#"{ "settings": [ { "name": "x", "type": "time", "min": 1, "max": 2, "default": 1 } ],
                 "behaviors": [] }"#,
        ),
    )
    .expect_err("refused");
    assert_has(
        &e,
        &["owner `tool`", "key `settings`", "the tool has no settings"],
    );

    let e = load(
        &chamber(SETTINGS, r#"{ "kind": "wait", "ms": 1000 }"#, ""),
        None,
        Some(
            r#"{ "behaviors": [ { "name": "t",
                 "root": { "kind": "wait", "ms": { "setting": "leak_time" } } } ] }"#,
        ),
    )
    .expect_err("refused");
    assert_has(
        &e,
        &["owner `tool`", "behavior `t`", "the tool has no settings"],
    );
}

#[test]
fn a_setting_read_on_a_device_must_fit_what_the_device_takes() {
    // `mfc_ar` takes 0 to 200 sccm.
    let wide = SETTINGS.replace(
        r#""unit": "sccm", "min": 0, "max": 100"#,
        r#""unit": "sccm", "min": 0, "max": 300"#,
    );
    let e = refused(&chamber(
        &wide,
        r#"{ "kind": "command", "commands": [ { "device": "mfc_ar",
             "command": "mfc.set_flow", "value": { "setting": "ar_flow" } } ] }"#,
        "",
    ));
    assert_has(
        &e,
        &[
            "key `commands[0].value`",
            "setting `ar_flow` may be 0 to 300 sccm, but `chamber.mfc_ar` takes 0 to 200",
        ],
    );

    let e = refused(&chamber(
        SETTINGS,
        r#"{ "kind": "command", "commands": [ { "device": "mfc_ar",
             "command": "mfc.set_flow", "value": { "setting": "volume" } } ] }"#,
        "",
    ));
    assert_has(
        &e,
        &["setting `volume` is in l, but `chamber.mfc_ar` is in sccm"],
    );

    let unitless = SETTINGS.replace(r#""unit": "Torr","#, "");
    let e = refused(&chamber(
        &unitless,
        r#"{ "kind": "check",
             "conditions": [ { "device": "g_chamber", "below": { "setting": "base_pressure" } } ] }"#,
        "",
    ));
    assert_has(&e, &["setting `base_pressure` has no `unit`"]);
}

#[test]
fn each_bad_declaration_is_refused_by_key() {
    let one = |s: &str| format!("[ {s} ]");
    let cases: &[(&str, &[&str])] = &[
        (
            r#"{ "name": "Volume", "type": "float", "min": 1, "max": 2, "default": 1 }"#,
            &["key `settings[0].name`", "lower-case"],
        ),
        (
            r#"{ "name": "v", "type": "choice", "min": 1, "max": 2, "default": 1 }"#,
            &["key `settings[0].type`", "no setting type `choice`"],
        ),
        (
            r#"{ "name": "v", "type": "float", "min": 1, "max": 2 }"#,
            &["key `settings[0].default`", "missing"],
        ),
        (
            r#"{ "name": "v", "type": "float", "unit": "l", "min": 1, "max": 2, "default": 3 }"#,
            &[
                "key `settings[0].default`",
                "3 is outside the limits, 1 to 2 l",
            ],
        ),
        (
            r#"{ "name": "v", "type": "float", "min": 2, "max": 1, "default": 1 }"#,
            &["key `settings[0].min`", "is above `max`"],
        ),
        (
            r#"{ "name": "v", "type": "float", "max": 1, "default": 1 }"#,
            &["key `settings[0].min`", "missing"],
        ),
        (
            r#"{ "name": "v", "type": "time", "unit": "s", "min": 1, "max": 2, "default": 1 }"#,
            &["key `settings[0].unit`", "has no `unit`"],
        ),
        (
            r#"{ "name": "v", "type": "time", "min": 0, "max": 2, "default": 1 }"#,
            &["key `settings[0].min`", "below one cycle"],
        ),
        (
            r#"{ "name": "v", "type": "float", "min": 1, "max": 2, "default": 1, "step": 1 }"#,
            &["key `settings[0].step`", "unknown key"],
        ),
        (
            r#"{ "name": "v", "title": " ", "type": "float", "min": 1, "max": 2, "default": 1 }"#,
            &["key `settings[0].title`", "empty"],
        ),
    ];
    for (setting, parts) in cases {
        let e = refused_settings(&one(setting));
        assert_has(&e, &["owner `chamber`"]);
        assert_has(&e, parts);
    }

    let twice = r#"[ { "name": "v", "type": "float", "min": 1, "max": 2, "default": 1 },
                     { "name": "v", "type": "float", "min": 1, "max": 2, "default": 1 } ]"#;
    assert_has(
        &refused_settings(twice),
        &["key `settings[1].name`", "`v` is declared twice"],
    );

    let many: Vec<String> = (0..33)
        .map(|n| {
            format!(r#"{{ "name": "s{n}", "type": "float", "min": 0, "max": 1, "default": 0 }}"#)
        })
        .collect();
    assert_has(
        &refused_settings(&format!("[ {} ]", many.join(", "))),
        &[
            "key `settings`",
            "33 settings; a system can have at most 32",
        ],
    );
}

#[test]
fn a_reference_names_a_param_or_a_setting_not_both() {
    let e = refused(&chamber(
        SETTINGS,
        r#"{ "kind": "wait", "ms": { "setting": "leak_time", "param": "time" } }"#,
        "",
    ));
    assert_has(&e, &["key `ms.setting`", "not both"]);
    let e = refused(&chamber(
        SETTINGS,
        r#"{ "kind": "wait", "ms": { "settings": "leak_time" } }"#,
        "",
    ));
    assert_has(&e, &["key `ms.settings`", "unknown key"]);
}

// settings.json

fn tool() -> ResolvedBehaviors {
    with_root(r#"{ "kind": "wait", "ms": 1000 }"#)
}

fn values_refused(text: &str) -> String {
    match parse_settings(text, "settings.json", &tool()) {
        Ok(_) => panic!("accepted: {text}"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn a_setting_the_file_does_not_give_has_its_default() {
    let tool = tool();
    let values = parse_settings(
        r#"{ "chamber": { "volume": 48.5 } }"#,
        "settings.json",
        &tool,
    )
    .expect("values");
    let chamber = values.system("chamber").expect("chamber");
    assert_eq!(chamber.values, [48.5, 5e-5, 60.0, 10.0]);
    assert_eq!(chamber.saved, [true, false, false, false]);

    let empty = parse_settings("{}", "settings.json", &tool).expect("empty");
    assert_eq!(empty, vc_config::SettingValues::defaults(&tool));
    // The demo's load lock declares none, so it has no entry.
    assert!(empty.system("loadlock").is_none());
}

#[test]
fn only_saved_values_are_written_and_they_read_back() {
    let tool = tool();
    let text = r#"{ "chamber": { "leak_time": 120, "base_pressure": 2e-5 } }"#;
    let values = parse_settings(text, "settings.json", &tool).expect("values");
    let written = values.to_json(&tool);
    assert!(!written.contains("volume"), "{written}");
    let again = parse_settings(&written, "settings.json", &tool).expect("reads back");
    assert_eq!(again, values);
    assert_eq!(
        vc_config::SettingValues::defaults(&tool).to_json(&tool),
        "{}\n"
    );
}

#[test]
fn a_bad_value_name_or_system_stops_with_the_system_and_the_name() {
    assert_has(
        &values_refused(r#"{ "chamber": { "volume": 600 } }"#),
        &[
            "settings file settings.json",
            "system `chamber`, setting `volume`: 600 is outside the limits, 1 to 500 l",
        ],
    );
    assert_has(
        &values_refused(r#"{ "chamber": { "leak_time": 5 } }"#),
        &["setting `leak_time`: 5 is outside the limits, 10 to 3600 s"],
    );
    assert_has(
        &values_refused(r#"{ "chamber": { "volum": 20 } }"#),
        &["system `chamber`: there is no setting `volum`"],
    );
    assert_has(
        &values_refused(r#"{ "chamber": { "volume": "20" } }"#),
        &["system `chamber`, setting `volume`: must be a number"],
    );
    assert_has(
        &values_refused(r#"{ "loadlock": { "volume": 5 } }"#),
        &["no system `loadlock` with settings", "chamber"],
    );
    assert_has(
        &values_refused(r#"{ "chamber": 5 }"#),
        &["system `chamber`: must be an object"],
    );
    assert_has(&values_refused("[]"), &["must be an object of systems"]);
    assert_has(&values_refused("{"), &["not valid JSON"]);
}
