//! Windows in behavior files (Goal 13 step 13.4, D143): a `wait` can
//! name the window it times; the check numbers them from 1 and refuses a
//! name twice, too many, and a window where nothing is recorded.

use vc_bt::{Kind, NodeId};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, ResolvedBehaviors,
    parse_behavior_file, resolve, resolve_behaviors, resolve_devices,
};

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

/// A chamber file with one behavior, `check`, its root `root`, and
/// `extra` after the root.
fn chamber(root: &str, extra: &str) -> String {
    format!(r#"{{ "behaviors": [ {{ "name": "check", "root": {root} {extra} }} ] }}"#)
}

fn refused(chamber: &str) -> String {
    match load(chamber, None) {
        Ok(_) => panic!("accepted: {chamber}"),
        Err(e) => e,
    }
}

fn assert_has(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "`{part}` not in: {text}");
    }
}

fn wait(window: &str) -> String {
    format!(r#"{{ "kind": "wait", "ms": 1000, "window": "{window}" }}"#)
}

#[test]
fn windows_are_numbered_in_order_on_their_waits() {
    let root = format!(
        r#"{{ "kind": "sequence", "children": [ {}, {{ "kind": "wait", "ms": 500 }},
            {{ "kind": "wait", "ms": 1000, "window": "fill",
               "while": [ {{ "device": "mfc_ar", "state": "controlling" }} ] }} ] }}"#,
        wait("leak")
    );
    let tool = load(&chamber(&root, ""), None).unwrap_or_else(|e| panic!("{e}"));
    let b = &tool.owner("chamber").expect("chamber").behaviors[0];
    assert_eq!(b.windows, ["leak", "fill"]);
    let tree = &b.tree;
    // No node is added: the sequence and its three waits.
    assert_eq!(tree.len(), 4);
    assert_eq!(
        (0..4).map(|n| tree.window(NodeId(n))).collect::<Vec<_>>(),
        [0, 1, 0, 2]
    );
    assert!(matches!(
        tree.node(NodeId(3)).map(|n| n.kind),
        Some(Kind::WaitWhile { .. })
    ));
    // Written back as read.
    let file = tool.owner("chamber").expect("chamber").file();
    let again = parse_behavior_file(&file.to_json()).expect("reads back");
    assert_eq!(again, file);
    assert_eq!(
        again.behaviors[0].root.children.as_ref().expect("children")[0]
            .window
            .as_deref(),
        Some("leak")
    );
}

#[test]
fn a_wait_under_steps_names_one_window_for_every_step() {
    let file = r#"{ "behaviors": [ { "name": "check",
        "recipe": { "step": [ { "name": "time", "type": "time", "min": 1, "max": 60,
                                 "default": 5 } ] },
        "root": { "kind": "steps", "children": [
          { "kind": "wait", "ms": { "param": "time" }, "window": "fill" } ] } } ] }"#;
    let tool = load(file, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        tool.owner("chamber").expect("chamber").behaviors[0].windows,
        ["fill"]
    );
}

#[test]
fn a_name_twice_too_many_or_a_bad_name_is_refused() {
    let twice = format!(
        r#"{{ "kind": "sequence", "children": [ {}, {} ] }}"#,
        wait("leak"),
        wait("leak")
    );
    assert_has(
        &refused(&chamber(&twice, "")),
        &[
            "owner `chamber`",
            "behavior `check`",
            "node root.children[1]",
            "key `window`",
            "`leak` is named by another `wait`",
        ],
    );
    let many: Vec<String> = (0..16).map(|n| wait(&format!("w{n}"))).collect();
    let many = format!(
        r#"{{ "kind": "sequence", "children": [ {} ] }}"#,
        many.join(", ")
    );
    assert_has(
        &refused(&chamber(&many, "")),
        &["node root.children[15]", "at most 15 windows"],
    );
    assert_has(
        &refused(&chamber(&wait("Leak"), "")),
        &["key `window`", "lower-case"],
    );
}

#[test]
fn only_a_systems_wait_outside_on_abort_and_on_hold_names_a_window() {
    let e = refused(&chamber(
        r#"{ "kind": "wait", "ms": 1000 }"#,
        &format!(r#", "on_abort": {}"#, wait("rest")),
    ));
    assert_has(
        &e,
        &[
            "node on_abort",
            "key `window`",
            "`on_abort` brings things to rest",
        ],
    );

    let held = format!(
        r#"{{ "kind": "hold", "max_retries": 1, "child": {{ "kind": "wait", "ms": 1000 }},
             "on_hold": {} }}"#,
        wait("rest")
    );
    assert_has(
        &refused(&chamber(&held, "")),
        &["key `window`", "`on_hold` brings things to rest"],
    );

    let e = refused(&chamber(
        r#"{ "kind": "check", "window": "x", "conditions": [ { "device": "g_chamber", "below": 1 } ] }"#,
        "",
    ));
    assert_has(&e, &["key `window`", "does not apply to a `check` node"]);

    let tool = format!(
        r#"{{ "behaviors": [ {{ "name": "t", "root": {} }} ] }}"#,
        wait("x")
    );
    let e = load(
        &chamber(r#"{ "kind": "wait", "ms": 1000 }"#, ""),
        Some(&tool),
    )
    .expect_err("refused");
    assert_has(
        &e,
        &[
            "owner `tool`",
            "key `window`",
            "a tool behavior records no rows",
        ],
    );
}
