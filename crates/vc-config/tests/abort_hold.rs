//! `on_abort`, `hold`, the counting `wait`, and `interruptible` in behavior
//! files (Goal 11 step 11.6, D116 to D119 and D122), on the demo tool: a
//! behavior's `on_abort`, or its file's, compiles into the same tree after
//! its root; a `hold` node compiles with its child and `on_hold`; and each
//! kind of bad file is refused with the owner, the behavior, the node, and
//! the key.

use vc_api::behavior::{Condition, Leaf};
use vc_api::{ConditionState, DeviceCommand};
use vc_bt::{Kind, MAX_NODES, NodeId, Time};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, ResolvedBehavior,
    ResolvedBehaviors, parse_behavior_file, resolve, resolve_behaviors, resolve_devices,
};
use vc_device::BusDuration;

/// The recipe of the design's `chamber.process`, cut to what the tree
/// below reads.
const SHAPE: &str = r#"{ "max_steps": 20,
  "run": [
    { "name": "base_pressure", "title": "Base pressure", "type": "float",
      "unit": "Torr", "min": 1e-6, "max": 1e-3, "default": 5e-5 } ],
  "step": [
    { "name": "time", "title": "Step time", "type": "time",
      "min": 1, "max": 3600, "default": 10 },
    { "name": "ar_flow", "title": "Ar flow", "type": "float",
      "unit": "sccm", "min": 5, "max": 150, "default": 50 } ] }"#;

/// A process whose step is held on a failure and whose step time counts
/// only while RF is on.
const PROCESS: &str = r#"{ "name": "process", "recipe": SHAPE,
  "root": { "kind": "sequence", "children": [
    { "kind": "wait_until", "title": "Wait for base pressure",
      "conditions": [ { "device": "g_chamber", "below": { "param": "base_pressure" } } ],
      "timeout_ms": 60000 },
    { "kind": "steps", "children": [
      { "kind": "hold", "title": "Hold on a fault", "max_retries": 3,
        "on_hold": { "kind": "all", "children": [
          { "kind": "command", "commands": [ { "device": "rf", "command": "rf.off", "until": "off" } ] },
          { "kind": "command", "commands": [
            { "device": "mfc_ar", "command": "mfc.set_flow", "value": 0.0 } ] },
          { "kind": "command", "commands": [ { "device": "apc", "command": "apc.open", "until": "open" } ] } ] },
        "child": { "kind": "sequence", "title": "One step", "children": [
          { "kind": "command", "title": "Set flow", "commands": [
            { "device": "mfc_ar", "command": "mfc.set_flow",
              "value": { "param": "ar_flow" }, "until": "controlling" } ] },
          { "kind": "command", "title": "RF on", "commands": [
            { "device": "rf", "command": "rf.on", "until": "on" } ] },
          { "kind": "wait", "title": "Step time", "ms": { "param": "time" },
            "while": [ { "device": "rf", "state": "on" } ], "grace_ms": 500 } ] } } ] },
    { "kind": "set_state", "state": "high_vacuum" } ] },
  "on_abort": { "kind": "all", "title": "Bring to rest", "children": [
    { "kind": "command", "title": "RF off", "commands": [ { "device": "rf", "command": "rf.off", "until": "off" } ] },
    { "kind": "command", "title": "Flow off", "commands": [
      { "device": "mfc_ar", "command": "mfc.set_flow", "value": 0.0 } ] },
    { "kind": "set_state", "state": "process_aborted" } ] } }"#;

fn process() -> String {
    PROCESS.replace("SHAPE", SHAPE)
}

/// A chamber file: the file's `on_abort` if given, then these behaviors.
fn chamber(on_abort: Option<&str>, behaviors: &[&str]) -> String {
    let on_abort = on_abort.map_or_else(String::new, |o| format!(r#""on_abort": {o},"#));
    format!(
        r#"{{ "states": ["vented", "high_vacuum", "process_aborted"], {on_abort}
             "behaviors": [ {} ] }}"#,
        behaviors.join(", ")
    )
}

/// One behavior `test` with this root and these other keys.
fn behavior(keys: &str, root: &str) -> String {
    format!(r#"{{ "name": "test", {keys} "root": {root} }}"#)
}

/// The demo tool with the chamber's file replaced, and `tool` as the
/// tool's file if given.
fn load(chamber: &str, tool: Option<&str>) -> Result<ResolvedBehaviors, String> {
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let bus = resolve("bus.toml", DEMO_BUS, &catalogue).expect("demo bus");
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

fn chamber_behaviors(file: &str) -> Vec<ResolvedBehavior> {
    match load(file, None) {
        Ok(all) => all.owner("chamber").expect("chamber").behaviors.clone(),
        Err(message) => panic!("refused: {message}"),
    }
}

/// The chamber file `file` is refused, at `place` (after the owner), with
/// a message containing `text`.
#[track_caller]
fn refused(file: &str, place: &str, text: &str) {
    let message = match load(file, None) {
        Ok(_) => panic!("accepted: {file}"),
        Err(message) => message,
    };
    let at = format!("behavior file chamber.json: owner `chamber`, {place}: ");
    assert!(message.starts_with(&at), "{message}\nwanted: {at}");
    assert!(message.contains(text), "{message}\nwanted: {text}");
}

/// The chamber's behavior `test` with `root` is refused at `place`.
#[track_caller]
fn root_refused(root: &str, place: &str, text: &str) {
    refused(
        &chamber(None, &[&behavior("", root)]),
        &format!("behavior `test`, {place}"),
        text,
    );
}

fn kind(b: &ResolvedBehavior, n: u16) -> Kind<Leaf> {
    b.tree.node(NodeId(n)).expect("a node").kind
}

const REST: &str =
    r#"{ "kind": "command", "commands": [ { "device": "rf", "command": "rf.off" } ] }"#;

// What compiles.

#[test]
fn a_process_with_a_hold_an_on_abort_and_a_counting_wait_compiles() {
    let b = &chamber_behaviors(&chamber(None, &[&process()]))[0];
    // The child, then `on_hold`, then `on_abort` after the root.
    let titles = [
        (3, "Hold on a fault"),
        (4, "One step"),
        (7, "Step time"),
        (8, "All"),
        (12, "Set state high_vacuum"),
        (13, "Bring to rest"),
        (16, "Set state process_aborted"),
    ];
    for (n, title) in titles {
        assert_eq!(b.titles[n], title, "node {n}");
    }
    assert_eq!(b.titles.len(), b.tree.len(), "a title per node");
    assert_eq!(b.tree.len(), 17);

    assert_eq!(kind(b, 3), Kind::Hold { max_retries: 3 });
    assert_eq!(b.tree.hold_parts(NodeId(3)), Some((NodeId(4), NodeId(8))));
    assert_eq!(kind(b, 8), Kind::All);
    let Kind::WaitWhile { time, grace, .. } = kind(b, 7) else {
        panic!("node 7 is the counting wait: {:?}", kind(b, 7));
    };
    assert!(matches!(time, Time::Param(_)));
    assert_eq!(grace, BusDuration::from_millis(500));
    let rf = b.tree.conditions(NodeId(7));
    assert!(
        matches!(
            rf,
            [Condition::State {
                state: ConditionState::On,
                ..
            }]
        ),
        "{rf:?}"
    );

    assert_eq!(b.tree.on_abort(), Some(NodeId(13)));
    assert_eq!(kind(b, 13), Kind::All);
    let Kind::Leaf(leaf) = kind(b, 15) else {
        panic!("node 15 is a command");
    };
    let commands: Vec<_> = leaf.commands().map(|c| c.command).collect();
    assert_eq!(commands, [DeviceCommand::SetFlow(0.0)]);
    assert!(matches!(kind(b, 16), Kind::Leaf(Leaf::SetState(_))));

    assert!(b.interruptible, "the default");
    assert!(b.behavior().interruptible);
}

#[test]
fn a_wait_without_while_is_unchanged_and_grace_defaults_to_zero() {
    let b = &chamber_behaviors(&chamber(
        None,
        &[&behavior(
            "",
            r#"{ "kind": "sequence", "children": [
                { "kind": "wait", "ms": 100 },
                { "kind": "wait", "ms": 100, "while": [ { "device": "tmp", "state": "at_speed" } ] } ] }"#,
        )],
    ))[0];
    assert_eq!(
        kind(b, 1),
        Kind::Wait(Time::Fixed(BusDuration::from_millis(100)))
    );
    assert!(matches!(
        kind(b, 2),
        Kind::WaitWhile { grace, .. } if grace == BusDuration::ZERO
    ));
    assert_eq!(b.titles[2], "Wait 0.1 s");
}

#[test]
fn the_files_on_abort_serves_each_behavior_without_its_own() {
    let file = chamber(
        Some(
            r#"{ "kind": "command", "title": "Vent closed", "commands": [
                { "device": "v_vent", "command": "valve.close", "until": "closed" } ] }"#,
        ),
        &[
            &behavior("", r#"{ "kind": "success" }"#),
            &behavior(
                r#""on_abort": { "kind": "set_state", "state": "process_aborted" },"#,
                r#"{ "kind": "success" }"#,
            )
            .replace("\"test\"", "\"own\""),
            &behavior(r#""interruptible": false,"#, r#"{ "kind": "failure" }"#)
                .replace("\"test\"", "\"fixed\""),
        ],
    );
    let all = load(&file, None).expect("loads");
    let owner = all.owner("chamber").expect("chamber");
    let [test, own, fixed] = &owner.behaviors[..] else {
        panic!("three behaviors");
    };
    assert_eq!(test.tree.on_abort(), Some(NodeId(1)));
    assert_eq!(test.titles, ["Success", "Vent closed"]);
    assert_eq!(own.titles, ["Success", "Set state process_aborted"]);
    assert_eq!(fixed.titles, ["Failure", "Vent closed"]);
    assert!(test.interruptible && own.interruptible);
    assert!(!fixed.interruptible);
    assert!(!fixed.behavior().interruptible);

    // The file as written comes back whole, the file's `on_abort` with it.
    let written = owner.file();
    assert!(written.on_abort.is_some());
    assert_eq!(
        parse_behavior_file(&written.to_json()).expect("parses"),
        written
    );
}

#[test]
fn a_behavior_with_no_on_abort_has_none() {
    let b = &chamber_behaviors(&chamber(None, &[&behavior("", r#"{ "kind": "success" }"#)]))[0];
    assert_eq!(b.tree.on_abort(), None);
    assert_eq!(b.tree.len(), 1);
}

#[test]
fn everything_new_is_written_back_as_it_was_read() {
    let text = chamber(Some(REST), &[&process()]);
    let file = parse_behavior_file(&text).expect("parses");
    let hold = &file.behaviors[0].root.children.as_ref().expect("children")[1]
        .children
        .as_ref()
        .expect("steps")[0];
    assert_eq!(hold.kind, "hold");
    assert_eq!(hold.max_retries, Some(3));
    assert!(hold.child.is_some() && hold.on_hold.is_some());
    assert_eq!(parse_behavior_file(&file.to_json()).expect("parses"), file);
    let json = file.to_json();
    assert!(json.contains("\"while\""), "{json}");
    assert!(json.contains("\"on_hold\""), "{json}");
}

#[test]
fn a_tool_behavior_can_hold_and_have_an_on_abort() {
    let tool = r#"{ "states": ["idle"], "behaviors": [ { "name": "go", "interruptible": false,
        "root": { "kind": "hold", "max_retries": 0,
          "child": { "kind": "run", "system": "chamber", "behavior": "vent" },
          "on_hold": { "kind": "success" } },
        "on_abort": { "kind": "run", "system": "chamber", "behavior": "vent" } } ] }"#;
    let all = load(DEMO_BEHAVIORS[1].1, Some(tool)).expect("loads");
    let go = &all.owner("tool").expect("tool").behaviors[0];
    assert_eq!(kind(go, 0), Kind::Hold { max_retries: 0 });
    assert_eq!(go.tree.on_abort(), Some(NodeId(3)));
    assert!(!go.interruptible);
}

// What is refused.

#[test]
fn a_hold_in_a_parallel_in_a_hold_or_in_on_abort() {
    let hold = |child: &str| {
        format!(r#"{{ "kind": "hold", "max_retries": 1, "child": {child}, "on_hold": {REST} }}"#)
    };
    let success = r#"{ "kind": "success" }"#;
    root_refused(
        &format!(
            r#"{{ "kind": "parallel", "children": [ {success}, {{ "kind": "sequence", "children": [ {} ] }} ] }}"#,
            hold(success)
        ),
        "node root.children[1].children[0], key `kind`",
        "a `hold` cannot be inside a `parallel`",
    );
    root_refused(
        &hold(&hold(success)),
        "node root.child, key `kind`",
        "a `hold` cannot be inside another `hold`",
    );
    root_refused(
        &format!(
            r#"{{ "kind": "hold", "max_retries": 1, "child": {success}, "on_hold": {} }}"#,
            hold(success)
        ),
        "node root.on_hold, key `kind`",
        "a `hold` cannot be inside another `hold`",
    );
    refused(
        &chamber(
            None,
            &[&behavior(
                &format!(
                    r#""on_abort": {{ "kind": "all", "children": [ {} ] }},"#,
                    hold(success)
                ),
                success,
            )],
        ),
        "behavior `test`, node on_abort.children[0], key `kind`",
        "a `hold` cannot be in `on_abort`",
    );
    // Two in turn are fine, and a parallel inside one.
    chamber_behaviors(&chamber(
        None,
        &[&behavior(
            "",
            &format!(
                r#"{{ "kind": "sequence", "children": [ {}, {} ] }}"#,
                hold(success),
                hold(
                    r#"{ "kind": "parallel", "children": [ { "kind": "success" }, { "kind": "success" } ] }"#
                )
            ),
        )],
    ));
}

#[test]
fn a_hold_needs_max_retries_a_child_and_an_on_hold() {
    let success = r#"{ "kind": "success" }"#;
    root_refused(
        &format!(r#"{{ "kind": "hold", "child": {success}, "on_hold": {REST} }}"#),
        "node root, key `max_retries`",
        "missing; give 0 to 100",
    );
    root_refused(
        &format!(
            r#"{{ "kind": "hold", "max_retries": 101, "child": {success}, "on_hold": {REST} }}"#
        ),
        "node root, key `max_retries`",
        "101; at most 100",
    );
    root_refused(
        &format!(
            r#"{{ "kind": "hold", "max_retries": -1, "child": {success}, "on_hold": {REST} }}"#
        ),
        "node root, key `max_retries`",
        "",
    );
    root_refused(
        &format!(r#"{{ "kind": "hold", "max_retries": 1, "on_hold": {REST} }}"#),
        "node root, key `child`",
        "missing",
    );
    root_refused(
        &format!(r#"{{ "kind": "hold", "max_retries": 1, "child": {success} }}"#),
        "node root, key `on_hold`",
        "missing",
    );
    root_refused(
        &format!(
            r#"{{ "kind": "hold", "max_retries": 1, "child": [ {success} ], "on_hold": {REST} }}"#
        ),
        "node root, key `child`",
        "must be one node",
    );
    root_refused(
        &format!(
            r#"{{ "kind": "hold", "max_retries": 1, "children": [ {success} ], "child": {success}, "on_hold": {REST} }}"#
        ),
        "node root, key `children`",
        "does not apply to a `hold` node",
    );
    root_refused(
        r#"{ "kind": "sequence", "max_retries": 1, "children": [ { "kind": "success" } ] }"#,
        "node root, key `max_retries`",
        "does not apply to a `sequence` node",
    );
    // Problems inside are named by the way down.
    root_refused(
        &format!(
            r#"{{ "kind": "hold", "max_retries": 1, "child": {success},
                 "on_hold": {{ "kind": "all", "children": [ {{ "kind": "wait", "ms": 0 }} ] }} }}"#
        ),
        "node root.on_hold.children[0], key `ms`",
        "must be above zero",
    );
    root_refused(
        &format!(
            r#"{{ "kind": "hold", "max_retries": 1, "on_hold": {REST},
                 "child": {{ "kind": "wait", "ms": 100, "bogus": 1 }} }}"#
        ),
        "node root.child, key `bogus`",
        "",
    );
    root_refused(
        r#"{ "kind": "all", "children": [] }"#,
        "node root, key `children`",
        "needs at least one child",
    );
}

#[test]
fn no_steps_node_in_on_abort_or_on_hold() {
    let shaped = |root: &str, on_abort: &str| {
        chamber(
            None,
            &[&format!(
                r#"{{ "name": "test", "recipe": {SHAPE}, "root": {root} {on_abort} }}"#
            )],
        )
    };
    let steps =
        r#"{ "kind": "steps", "children": [ { "kind": "wait", "ms": { "param": "time" } } ] }"#;
    let base = r#"{ "kind": "wait_until", "conditions": [
        { "device": "g_chamber", "below": { "param": "base_pressure" } } ] }"#;
    let step = r#"{ "kind": "sequence", "children": [
        { "kind": "command", "commands": [
          { "device": "mfc_ar", "command": "mfc.set_flow", "value": { "param": "ar_flow" } } ] },
        { "kind": "wait", "ms": { "param": "time" } } ] }"#;
    refused(
        &shaped(
            &format!(
                r#"{{ "kind": "sequence", "children": [ {base},
                     {{ "kind": "steps", "children": [ {step} ] }} ] }}"#
            ),
            &format!(r#", "on_abort": {steps}"#),
        ),
        "behavior `test`, node on_abort, key `kind`",
        "`on_abort` runs once to bring things to rest; it has no `steps` node",
    );
    refused(
        &shaped(
            &format!(
                r#"{{ "kind": "sequence", "children": [ {base},
                     {{ "kind": "steps", "children": [
                       {{ "kind": "hold", "max_retries": 1, "child": {step}, "on_hold": {steps} }} ] }} ] }}"#
            ),
            "",
        ),
        "behavior `test`, node root.children[1].children[0].on_hold, key `kind`",
        "`on_hold` runs once to bring things to rest; it has no `steps` node",
    );
    // A step parameter is read in `on_hold` inside the steps, and not in
    // `on_abort`, which runs outside them.
    let held = r#"{ "kind": "sequence", "children": [
        { "kind": "wait_until", "conditions": [ { "device": "g_chamber", "below": { "param": "base_pressure" } } ] },
        { "kind": "steps", "children": [
          { "kind": "hold", "max_retries": 1,
            "child": { "kind": "wait", "ms": { "param": "time" } },
            "on_hold": { "kind": "command", "commands": [
              { "device": "mfc_ar", "command": "mfc.set_flow", "value": { "param": "ar_flow" } } ] } } ] } ] }"#;
    chamber_behaviors(&shaped(held, ""));
    let on_abort = r#", "on_abort": { "kind": "command", "commands": [
        { "device": "mfc_ar", "command": "mfc.set_flow", "value": { "param": "ar_flow" } } ] }"#;
    refused(
        &shaped(held, on_abort),
        "behavior `test`, node on_abort, key `commands[0].value`",
        "`ar_flow`",
    );
    // A run parameter can be read in a behavior's own `on_abort`.
    let base = r#", "on_abort": { "kind": "wait_until", "conditions": [
        { "device": "g_chamber", "below": { "param": "base_pressure" } } ] }"#;
    chamber_behaviors(&shaped(held, base));
}

#[test]
fn the_files_on_abort_reads_no_parameter_and_names_no_behavior() {
    let on_abort = r#"{ "kind": "command", "commands": [
        { "device": "mfc_ar", "command": "mfc.set_flow", "value": { "param": "ar_flow" } } ] }"#;
    refused(
        &chamber(Some(on_abort), &[&process()]),
        "node on_abort, key `commands[0].value`",
        "the file's `on_abort` serves behaviors with different recipes and reads no parameter",
    );
    // It is checked once, even with no behavior to use it.
    refused(
        &chamber(
            Some(
                r#"{ "kind": "command", "commands": [ { "device": "nothing", "command": "valve.close" } ] }"#,
            ),
            &[],
        ),
        "node on_abort, key `commands[0].device`",
        "there is no device `nothing`",
    );
    refused(
        &chamber(Some(r#"{ "kind": "wait", "ms": 100, "bogus": true }"#), &[]),
        "node on_abort, key `bogus`",
        "",
    );
}

#[test]
fn an_on_abort_commands_only_its_own_systems_devices() {
    refused(
        &chamber(
            None,
            &[&behavior(
                r#""on_abort": { "kind": "command", "commands": [ { "device": "loadlock.v_vent", "command": "valve.close" } ] },"#,
                r#"{ "kind": "success" }"#,
            )],
        ),
        "behavior `test`, node on_abort, key `commands[0].device`",
        "loadlock.v_vent",
    );
}

#[test]
fn a_tool_on_abort_or_on_hold_runs_no_recipe_behavior() {
    let tool = |root: &str, on_abort: &str| {
        format!(
            r#"{{ "states": ["idle"], "behaviors": [ {{ "name": "go", "root": {root} {on_abort} }} ] }}"#
        )
    };
    let vent = r#"{ "kind": "run", "system": "chamber", "behavior": "vent" }"#;
    let process = r#"{ "kind": "run", "system": "chamber", "behavior": "process" }"#;
    let message = load(
        DEMO_BEHAVIORS[1].1,
        Some(&tool(vent, &format!(r#", "on_abort": {process}"#))),
    )
    .expect_err("refused");
    assert!(
        message.contains(
            "owner `tool`, behavior `go`, node on_abort, key `behavior`: `chamber.process` \
             takes a recipe; `on_abort` runs no behavior that takes one"
        ),
        "{message}"
    );
    let message = load(
        DEMO_BEHAVIORS[1].1,
        Some(&tool(
            &format!(
                r#"{{ "kind": "hold", "max_retries": 1, "child": {vent}, "on_hold": {process} }}"#
            ),
            "",
        )),
    )
    .expect_err("refused");
    assert!(
        message.contains(
            "node root.on_hold, key `behavior`: `chamber.process` takes a recipe; `on_hold`"
        ),
        "{message}"
    );
}

#[test]
fn while_and_grace_ms() {
    let wait = |keys: &str| format!(r#"{{ "kind": "wait", "ms": 1000 {keys} }}"#);
    root_refused(
        &wait(r#", "grace_ms": 500"#),
        "node root, key `grace_ms`",
        "applies only to a wait with `while`",
    );
    root_refused(
        &wait(r#", "while": []"#),
        "node root, key `while`",
        "empty; give at least one condition",
    );
    root_refused(
        &wait(r#", "while": [ { "device": "rf", "state": "spinning" } ]"#),
        "node root, key `while[0].state`",
        "",
    );
    root_refused(
        &wait(r#", "while": [ { "device": "rf", "state": "on", "bogus": 1 } ]"#),
        "node root, key `while[0].bogus`",
        "",
    );
    root_refused(
        &wait(r#", "while": [ { "device": "rf", "state": "on" } ], "grace_ms": 1"#),
        "node root, key `grace_ms`",
        "below one cycle",
    );
    root_refused(
        &wait(r#", "while": { "device": "rf", "state": "on" }"#),
        "node root, key `while`",
        "must be a list",
    );
    root_refused(
        r#"{ "kind": "wait_until", "conditions": [ { "device": "rf", "state": "on" } ], "while": [] }"#,
        "node root, key `while`",
        "does not apply to a `wait_until` node",
    );
}

#[test]
fn interruptible_is_true_or_false() {
    refused(
        &chamber(
            None,
            &[&behavior(
                r#""interruptible": "no","#,
                r#"{ "kind": "success" }"#,
            )],
        ),
        "behavior `test`, key `behaviors[0].interruptible`",
        "must be true or false",
    );
}

#[test]
fn the_node_limit_counts_on_abort_and_names_the_node_past_it() {
    let successes = |n: usize| vec![r#"{ "kind": "success" }"#; n].join(", ");
    let half = MAX_NODES / 2;
    let root = format!(
        r#"{{ "kind": "sequence", "children": [ {} ] }}"#,
        successes(half)
    );
    let on_abort = format!(
        r#""on_abort": {{ "kind": "all", "children": [ {} ] }},"#,
        successes(half)
    );
    refused(
        &chamber(None, &[&behavior(&on_abort, &root)]),
        &format!("behavior `test`, node on_abort.children[{}]", half - 2),
        &format!("more than {MAX_NODES} nodes"),
    );
    // And the way down through a `hold` is named as written.
    let hold = format!(
        r#"{{ "kind": "hold", "max_retries": 1, "child": {root},
             "on_hold": {{ "kind": "all", "children": [ {} ] }} }}"#,
        successes(half)
    );
    refused(
        &chamber(None, &[&behavior("", &hold)]),
        &format!("behavior `test`, node root.on_hold.children[{}]", half - 3),
        &format!("more than {MAX_NODES} nodes"),
    );
}
