//! Log shapes in behavior files (Goal 12 step 12.2, D133, D134), on the
//! demo tool: a system behavior's `log` names readings of its own
//! system's devices, with a sample period and a period while Held, each a
//! whole number of cycles. Each bad shape is refused with the owner, the
//! behavior, and the key.

use vc_api::{DeviceId, Reading};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, ResolvedBehaviors,
    ResolvedLog, parse_behavior_file, resolve, resolve_behaviors, resolve_devices,
};

const ROOT: &str = r#"{ "kind": "wait", "ms": 1000 }"#;

/// A chamber file with one behavior, `process`, with `log` as its log
/// (none when empty).
fn chamber(log: &str) -> String {
    let log = if log.is_empty() {
        String::new()
    } else {
        format!(r#""log": {log},"#)
    };
    format!(r#"{{ "behaviors": [ {{ "name": "process", {log} "root": {ROOT} }} ] }}"#)
}

/// The demo tool with the chamber's file replaced, and `tool` as the
/// tool's file if given.
fn load(chamber: &str, tool: Option<&str>) -> Result<ResolvedBehaviors, String> {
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
            text: DEMO_BEHAVIORS[2].1,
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

/// The chamber's `process` log, with `log` as written.
fn log_of(log: &str) -> Option<ResolvedLog> {
    let tool = load(&chamber(log), None).unwrap_or_else(|e| panic!("{e}"));
    let chamber = tool.owner("chamber").expect("chamber");
    chamber.behaviors[0].log.clone()
}

/// The problem with a chamber whose `process` has `log`.
fn refused(log: &str) -> String {
    match load(&chamber(log), None) {
        Ok(_) => panic!("accepted: {log}"),
        Err(e) => e,
    }
}

fn device(name: &str) -> DeviceId {
    let bus = resolve(
        "bus.toml",
        DEMO_BUS,
        &Catalogue::builtin().expect("catalogue"),
    )
    .expect("demo bus");
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).expect("demo devices");
    let n = devices
        .devices
        .iter()
        .position(|d| d.full_name() == name)
        .expect(name);
    DeviceId(n as u16)
}

#[test]
fn a_behavior_with_no_log_has_none() {
    assert_eq!(log_of(""), None);
}

#[test]
fn a_log_resolves_each_entry_to_a_device_and_a_reading() {
    let log = log_of(
        r#"{ "entries": [
            { "variable": "mfc_ar.setpoint" },
            { "variable": "mfc_ar.flow" },
            { "variable": "apc.position" },
            { "variable": "chamber.g_chamber.pressure", "title": "Chamber pressure" } ] }"#,
    )
    .expect("a log");
    // The defaults on a 10 ms bus.
    assert_eq!((log.period_ms, log.period_cycles), (100, 10));
    assert_eq!((log.held_period_ms, log.held_period_cycles), (1000, 100));
    let names: Vec<&str> = log.entries.iter().map(|e| e.name.as_str()).collect();
    // A full name is kept as the name in the system.
    assert_eq!(
        names,
        [
            "mfc_ar.setpoint",
            "mfc_ar.flow",
            "apc.position",
            "g_chamber.pressure"
        ]
    );
    let e = &log.entries[1];
    assert_eq!(
        (e.device, e.reading, e.title.as_str(), e.unit.as_deref()),
        (
            device("chamber.mfc_ar"),
            Reading::Flow,
            "mfc_ar Flow",
            Some("sccm")
        )
    );
    // A valve's position is in %, not the valve's pressure unit.
    assert_eq!(log.entries[2].unit.as_deref(), Some("%"));
    assert_eq!(log.entries[3].title, "Chamber pressure");
    assert_eq!(log.entries[3].unit.as_deref(), Some("Torr"));
}

#[test]
fn each_period_can_be_given_longer_or_shorter_than_the_other() {
    let log = log_of(
        r#"{ "period_ms": 10, "held_period_ms": 5000,
             "entries": [ { "variable": "rf.forward" } ] }"#,
    )
    .expect("a log");
    assert_eq!((log.period_cycles, log.held_period_cycles), (1, 500));
    let log = log_of(
        r#"{ "period_ms": 60000, "held_period_ms": 20,
             "entries": [ { "variable": "rf.forward" } ] }"#,
    )
    .expect("a log");
    assert_eq!((log.period_cycles, log.held_period_cycles), (6000, 2));
}

#[test]
fn a_period_that_is_not_a_whole_number_of_cycles_or_out_of_its_limits_is_refused() {
    let entries = r#""entries": [ { "variable": "rf.forward" } ]"#;
    for (key, ms, says) in [
        ("period_ms", 15, "not a whole number of cycles (10 ms)"),
        ("held_period_ms", 15, "not a whole number of cycles (10 ms)"),
        ("period_ms", 0, "from one cycle (10 ms) to 60000 ms"),
        ("period_ms", 5, "from one cycle (10 ms) to 60000 ms"),
        (
            "held_period_ms",
            60010,
            "from one cycle (10 ms) to 60000 ms",
        ),
    ] {
        let e = refused(&format!(r#"{{ "{key}": {ms}, {entries} }}"#));
        assert!(e.contains("owner `chamber`"), "{e}");
        assert!(e.contains("behavior `process`"), "{e}");
        assert!(e.contains(&format!("log.{key}")), "{e}");
        assert!(e.contains(says), "{key} {ms}: {e}");
    }
}

#[test]
fn an_entry_that_is_not_a_reading_of_the_systems_own_devices_is_refused() {
    for (variable, says) in [
        (
            "g_lock.pressure",
            "there is no device `g_lock` in system `chamber`",
        ),
        ("loadlock.g_lock.pressure", "in another system"),
        ("nothing.flow", "there is no device `nothing`"),
        (
            "mfc_ar.forward",
            "has no reading `forward`; it has setpoint, flow",
        ),
        ("v_ar.position", "`v_ar` has no readings"),
        ("mfc_ar", "`<device>.<reading>`"),
    ] {
        let e = refused(&format!(
            r#"{{ "entries": [ {{ "variable": "{variable}" }} ] }}"#
        ));
        assert!(e.contains("behavior `process`"), "{e}");
        assert!(e.contains("log.entries[0].variable"), "{e}");
        assert!(e.contains(says), "{variable}: {e}");
    }
}

#[test]
fn a_variable_twice_too_many_entries_and_an_empty_log_are_refused() {
    let e = refused(
        r#"{ "entries": [ { "variable": "rf.forward" },
                         { "variable": "chamber.rf.forward" } ] }"#,
    );
    assert!(e.contains("log.entries[1].variable"), "{e}");
    assert!(e.contains("in the log twice"), "{e}");

    let e = refused(r#"{ "entries": [] }"#);
    assert!(e.contains("log.entries") && e.contains("empty"), "{e}");

    let e = refused(r#"{ "period_ms": 100 }"#);
    assert!(e.contains("log.entries") && e.contains("missing"), "{e}");

    // 65 entries: the same few readings cannot fill it, so the count is
    // checked before the names.
    let many: Vec<String> = (0..65)
        .map(|_| r#"{ "variable": "rf.forward" }"#.to_owned())
        .collect();
    let e = refused(&format!(r#"{{ "entries": [ {} ] }}"#, many.join(",")));
    assert!(e.contains("65 entries; a log can have at most 64"), "{e}");

    let e = refused(r#"{ "entries": [ { "variable": "rf.forward", "title": " " } ] }"#);
    assert!(e.contains("log.entries[0].title"), "{e}");
}

#[test]
fn an_unknown_key_in_a_log_is_refused_by_name() {
    for (log, key) in [
        (r#"{ "entries": [], "every_ms": 10 }"#, "log.every_ms"),
        (
            r#"{ "entries": [ { "variable": "rf.forward", "unit": "W" } ] }"#,
            "log.entries[0].unit",
        ),
    ] {
        let e = refused(log);
        assert!(e.contains(key) && e.contains("unknown key"), "{e}");
    }
    let e = refused(r#"{ "period_ms": "fast", "entries": [] }"#);
    assert!(
        e.contains("log.period_ms") && e.contains("whole number"),
        "{e}"
    );
}

#[test]
fn a_tool_behavior_has_no_log() {
    let tool = format!(
        r#"{{ "behaviors": [ {{ "name": "run", "log": {{ "entries": [] }}, "root": {ROOT} }} ] }}"#
    );
    let e = load(&chamber(""), Some(&tool)).expect_err("a tool log");
    assert!(e.contains("owner `tool`"), "{e}");
    assert!(e.contains("behavior `run`"), "{e}");
    assert!(e.contains("a tool behavior has no log"), "{e}");
}

#[test]
fn a_log_is_written_back_as_it_was_read() {
    let text = chamber(
        r#"{ "held_period_ms": 5000,
             "entries": [ { "variable": "rf.forward", "title": "Forward" },
                          { "variable": "apc.pressure" } ] }"#,
    );
    let file = parse_behavior_file(&text).expect("parses");
    let again = parse_behavior_file(&file.to_json()).expect("parses again");
    assert_eq!(file, again);
    let log = again.behaviors[0].log.as_ref().expect("a log");
    assert_eq!((log.period_ms, log.held_period_ms), (None, Some(5000)));
    assert_eq!(log.entries[0].title.as_deref(), Some("Forward"));
}

#[test]
fn the_behavior_the_task_runs_carries_the_log_in_cycles() {
    let tool = load(
        &chamber(
            r#"{ "period_ms": 20, "held_period_ms": 5000,
                 "entries": [ { "variable": "mfc_o2.flow" }, { "variable": "rf.reflected" } ] }"#,
        ),
        None,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let process = &tool.owner("chamber").expect("chamber").behaviors[0];
    let spec = process.behavior().log.expect("a log spec");
    let entries: Vec<(DeviceId, Reading)> = spec
        .entries()
        .iter()
        .map(|e| (e.device, e.reading))
        .collect();
    assert_eq!(
        entries,
        [
            (device("chamber.mfc_o2"), Reading::Flow),
            (device("chamber.rf"), Reading::Reflected)
        ]
    );
    assert_eq!((spec.period(), spec.held_period()), (2, 500));
    // The demo's own (step 12.12): `chamber.process` records its 11
    // readings and `chamber.pump_down` the gauge, every 100 ms, and 1 s
    // while Held; the checks (Goal 13) the gauge, and the flow checks the
    // manometer and the MFC too; nothing else records.
    let demo = load(DEMO_BEHAVIORS[1].1, None).unwrap_or_else(|e| panic!("{e}"));
    for owner in &demo.owners {
        for b in &owner.behaviors {
            let log = b.behavior().log;
            let name = format!("{}.{}", owner.name, b.name);
            let n = match name.as_str() {
                "chamber.process" => Some(11),
                "chamber.pump_down" | "chamber.leak_check" => Some(1),
                "chamber.flow_check_ar" | "chamber.flow_check_o2" => Some(4),
                _ => None,
            };
            match n {
                Some(n) => {
                    let spec = log.unwrap_or_else(|| panic!("{name} records"));
                    assert_eq!(spec.entries().len(), n, "{name}");
                    assert_eq!(spec.held_period(), 10 * spec.period(), "{name}");
                }
                None => assert_eq!(log, None, "{name}"),
            }
        }
    }
}
