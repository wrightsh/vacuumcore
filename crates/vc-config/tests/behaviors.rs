//! Behavior files (Goal 7 step 7.3): the demo tool's files load and
//! compile, and each kind of bad file is refused with a message naming the
//! owner, the behavior, the node, and the key. The checks run on the
//! two-system fixture (the demo tool before Goal 9, D102), since many are
//! about one system's file naming another's.

use vc_api::behavior::{BehaviorId, Condition, Leaf, Owner, StateId};
use vc_api::{ConditionState, DeviceCommand, DeviceId};
use vc_bt::{Kind, NodeId};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, ResolvedBehaviors,
    ResolvedBus, ResolvedDevices, TWO_SYSTEM_BEHAVIORS, TWO_SYSTEM_DEVICES, resolve,
    resolve_behaviors, resolve_devices,
};
use vc_device::BusDuration;

/// The two-system fixture's bus and devices.
fn tool() -> (ResolvedBus, ResolvedDevices) {
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let bus = resolve("bus.toml", DEMO_BUS, &catalogue).expect("demo bus");
    let devices = resolve_devices("devices.toml", TWO_SYSTEM_DEVICES, &bus).expect("demo devices");
    (bus, devices)
}

/// The fixture's files, with `owner`'s replaced by `text`.
fn with_demo(owner: &str, text: &str) -> Result<ResolvedBehaviors, String> {
    let (bus, devices) = tool();
    let files: Vec<(String, &str)> = TWO_SYSTEM_BEHAVIORS
        .iter()
        .map(|(o, demo)| (format!("{o}.json"), if *o == owner { text } else { *demo }))
        .collect();
    let sources: Vec<BehaviorSource<'_>> = TWO_SYSTEM_BEHAVIORS
        .iter()
        .zip(&files)
        .map(|((owner, _), (file, text))| BehaviorSource { owner, file, text })
        .collect();
    resolve_behaviors(&sources, &devices, &bus).map_err(|e| e.to_string())
}

/// `owner`'s file is `text`. The systems otherwise have the demo tool's
/// files; the tool has the demo's only when it is the one replaced, since
/// the demo's tool behaviors name what the demo's systems have.
fn with(owner: &str, text: &str) -> Result<ResolvedBehaviors, String> {
    if owner == "tool" {
        return with_demo(owner, text);
    }
    let (bus, devices) = tool();
    let sources: Vec<BehaviorSource<'_>> = TWO_SYSTEM_BEHAVIORS
        .iter()
        .filter(|(o, _)| *o != "tool")
        .map(|(o, demo)| BehaviorSource {
            owner: o,
            file: if *o == "chamber" {
                "chamber.json"
            } else {
                "gasbox.json"
            },
            text: if *o == owner { text } else { demo },
        })
        .collect();
    resolve_behaviors(&sources, &devices, &bus).map_err(|e| e.to_string())
}

fn device(devices: &ResolvedDevices, name: &str) -> DeviceId {
    let n = devices.devices.iter().position(|d| d.full_name() == name);
    DeviceId(n.expect("a demo device") as u16)
}

/// A file for `owner` with one behavior, `test`, whose root is `root`.
fn file(owner: &str, root: &str) -> String {
    let states = match owner {
        "tool" => r#"["idle", "ready"]"#,
        _ => r#"["vented", "high_vacuum"]"#,
    };
    format!(r#"{{ "states": {states}, "behaviors": [ {{ "name": "test", "root": {root} }} ] }}"#)
}

/// The message `owner`'s file is refused with, when its one behavior has
/// `root`.
fn refused(owner: &str, root: &str) -> String {
    match with(owner, &file(owner, root)) {
        Ok(_) => panic!("accepted: {root}"),
        Err(message) => message,
    }
}

/// `root` in the chamber's file is refused at the root node, at `key`,
/// with a message containing `text`.
#[track_caller]
fn chamber_refuses(root: &str, key: &str, text: &str) {
    let message = refused("chamber", root);
    let place = format!(
        "behavior file chamber.json: owner `chamber`, behavior `test`, node root, key `{key}`: "
    );
    assert!(message.starts_with(&place), "{message}");
    assert!(message.contains(text), "{message}");
}

#[track_caller]
fn tool_refuses(root: &str, key: &str, text: &str) {
    let message = refused("tool", root);
    let place =
        format!("behavior file tool.json: owner `tool`, behavior `test`, node root, key `{key}`: ");
    assert!(message.starts_with(&place), "{message}");
    assert!(message.contains(text), "{message}");
}

// The demo tool's files.

#[test]
fn the_demo_files_load() {
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let bus = resolve("bus.toml", DEMO_BUS, &catalogue).expect("demo bus");
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).expect("demo devices");
    let sources: Vec<BehaviorSource<'_>> = DEMO_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: owner,
            text,
        })
        .collect();
    let all = resolve_behaviors(&sources, &devices, &bus).expect("the demo behaviors");

    // The process chamber (D102) and the load lock (D104).
    let names: Vec<_> = all.owners.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["tool", "chamber", "loadlock"], "the tool first");
    assert_eq!(all.owners[0].owner, Owner::Tool);
    assert_eq!(all.owners[1].owner, Owner::System(0));
    assert_eq!(all.owners[2].owner, Owner::System(1));

    let behaviors = |owner: &str| -> Vec<String> {
        let owner = all.owner(owner).expect("an owner");
        owner.behaviors.iter().map(|b| b.name.clone()).collect()
    };
    assert_eq!(behaviors("tool"), ["prepare", "shut_down", "run_recipe"]);
    assert_eq!(
        behaviors("chamber"),
        [
            "pump_down",
            "vent",
            "argon_oxygen",
            "gas_off",
            "process",
            "leak_check",
            "flow_check_ar",
            "flow_check_o2"
        ]
    );
    assert_eq!(behaviors("loadlock"), ["pump_down", "vent"]);
    assert_eq!(
        all.owner("loadlock").expect("loadlock").states,
        ["vented", "pumping_down", "rough_vacuum", "venting"]
    );
    assert_eq!(
        all.owner("chamber").expect("chamber").states,
        [
            "vented",
            "pumping_down",
            "high_vacuum",
            "venting",
            "gas_starting",
            "gas_flowing",
            "gas_stopping",
            "gas_off",
            "processing",
            "process_aborted",
            "leak_checking",
            "flow_checking",
            "check_aborted"
        ]
    );
    // Goal 13: the chamber's settings, and the checks' results by window.
    let chamber = all.owner("chamber").expect("chamber");
    let settings: Vec<_> = chamber
        .settings
        .iter()
        .map(|s| s.def.name.as_str())
        .collect();
    assert_eq!(
        settings,
        [
            "volume",
            "base_pressure",
            "crossover_pressure",
            "leak_settle",
            "leak_time",
            "leak_max_pressure",
            "leak_rate_limit",
            "hold_time",
            "hold_rate_min",
            "hold_rate_max",
            "flow_tolerance"
        ]
    );
    for (name, windows, per_step) in [
        ("leak_check", &["leak"][..], false),
        ("flow_check_ar", &["leak", "fill", "hold"][..], true),
        ("flow_check_o2", &["leak", "fill", "hold"][..], true),
    ] {
        let b = chamber
            .behaviors
            .iter()
            .find(|b| b.name == name)
            .expect("the check");
        assert_eq!(b.windows, windows, "{name}");
        assert!(b.results.iter().all(|r| r.per_step == per_step), "{name}");
    }

    // Every behavior begins with an in-between state and ends with the
    // state it reached (D74): a `set_state`, or a selector whose every
    // branch ends in one.
    for owner in &all.owners {
        for behavior in &owner.behaviors {
            let tree = &behavior.tree;
            let state = |id: NodeId| match tree.node(id).map(|n| n.kind) {
                Some(Kind::Leaf(Leaf::SetState(state))) => Some(state),
                _ => None,
            };
            let last_of = |id: NodeId| tree.children(id).last();
            let ends_in_a_state = |id: NodeId| match tree.node(id).map(|n| n.kind) {
                Some(Kind::Selector) => tree.children(id).all(|branch| {
                    state(branch)
                        .or_else(|| last_of(branch).and_then(state))
                        .is_some()
                }),
                _ => state(id).is_some(),
            };
            let children: Vec<_> = tree.children(NodeId(0)).collect();
            let (first, last) = (children[0], children[children.len() - 1]);
            assert!(state(first).is_some(), "{}", behavior.name);
            assert!(ends_in_a_state(last), "{}", behavior.name);
            assert_ne!(state(first), state(last), "{}", behavior.name);
            assert_eq!(behavior.titles.len(), tree.len());
            assert!(!behavior.ignore_device_faults);
        }
    }
}

#[test]
fn the_two_system_fixture_loads() {
    let (bus, devices) = tool();
    let sources: Vec<BehaviorSource<'_>> = TWO_SYSTEM_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: owner,
            text,
        })
        .collect();
    let all = resolve_behaviors(&sources, &devices, &bus).expect("the fixture's behaviors");
    let names: Vec<_> = all.owners.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["tool", "chamber", "gasbox"]);
    assert_eq!(all.owners[2].owner, Owner::System(1));
    let gasbox = all.owner("gasbox").expect("gasbox");
    let names: Vec<_> = gasbox.behaviors.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["argon_oxygen", "gas_off"]);
}

#[test]
fn a_command_node_compiles_to_its_devices_commands_and_states() {
    let (_, devices) = tool();
    let all = with_demo("", "").expect("the demo behaviors");
    let gasbox = all.owner("gasbox").expect("gasbox");
    let behavior = &gasbox.behaviors[0];
    assert_eq!(behavior.title.as_deref(), Some("Argon and oxygen on"));
    assert_eq!(
        behavior.titles,
        [
            "Sequence",
            "Set state starting",
            "Open gas valves",
            "Set flows",
            "Set state flowing"
        ]
    );
    let Some(Kind::Leaf(leaf)) = behavior.tree.node(NodeId(3)).map(|n| n.kind) else {
        panic!("node 3 is the `Set flows` leaf");
    };
    let Leaf::Command { timeout, .. } = leaf else {
        panic!("a command node");
    };
    assert_eq!(timeout, Some(BusDuration::from_millis(10_000).into()));
    let commands: Vec<_> = leaf.commands().copied().collect();
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0].device, device(&devices, "gasbox.mfc_ar"));
    assert_eq!(commands[0].command, DeviceCommand::SetFlow(100.0));
    assert_eq!(commands[0].until, Some(ConditionState::Controlling));
    assert_eq!(commands[1].device, device(&devices, "gasbox.mfc_o2"));
    assert_eq!(commands[1].command, DeviceCommand::SetFlow(20.0));

    // A gauge condition, with its timeout.
    let pump_down = &all.owner("chamber").expect("chamber").behaviors[0];
    let wait = NodeId(4);
    assert_eq!(pump_down.titles[4], "Wait for 0.05 Torr");
    assert_eq!(
        pump_down.tree.conditions(wait),
        [Condition::Threshold {
            device: device(&devices, "chamber.g_chamber"),
            above: None,
            below: Some(vc_api::behavior::Value::Fixed(0.05)),
        }]
    );
    assert!(matches!(
        pump_down.tree.node(wait).map(|n| n.kind),
        Some(Kind::WaitUntil { timeout: Some(t), .. }) if t == BusDuration::from_millis(60_000).into()
    ));
}

#[test]
fn a_tool_behavior_compiles_to_system_behaviors_and_states() {
    let all = with_demo("", "").expect("the demo behaviors");
    let prepare = &all.owner("tool").expect("tool").behaviors[0];
    let leaves: Vec<_> = (0..prepare.tree.len())
        .filter_map(|n| match prepare.tree.nodes()[n].kind {
            Kind::Leaf(leaf) => Some(leaf),
            _ => None,
        })
        .collect();
    assert_eq!(
        leaves,
        [
            Leaf::SetState(StateId(1)),
            Leaf::Run {
                system: 0,
                behavior: BehaviorId(0)
            },
            Leaf::Run {
                system: 1,
                behavior: BehaviorId(0)
            },
            Leaf::SetState(StateId(2)),
        ]
    );
    assert_eq!(prepare.titles[2], "Run chamber.pump_down");

    let root = r#"{ "kind": "check", "conditions": [
        { "system": "chamber", "state": "high_vacuum" },
        { "system": "gasbox", "state": "flowing" } ] }"#;
    let all = with("tool", &file("tool", root)).expect("a tool check");
    assert_eq!(
        all.owners[0].behaviors[0].tree.conditions(NodeId(0)),
        [
            Condition::SystemState {
                system: 0,
                state: StateId(2)
            },
            Condition::SystemState {
                system: 1,
                state: StateId(2)
            },
        ]
    );
}

#[test]
fn every_standard_node_and_condition_form_is_accepted() {
    let root = r#"{ "kind": "repeat", "forever": true, "title": "Round and round", "children": [
      { "kind": "sequence", "children": [
        { "kind": "selector", "children": [ { "kind": "failure" }, { "kind": "success" } ] },
        { "kind": "parallel", "children": [
          { "kind": "wait", "ms": 10 },
          { "kind": "invert", "children": [ { "kind": "failure" } ] } ] },
        { "kind": "repeat", "times": 3, "children": [ { "kind": "wait", "ms": 250 } ] },
        { "kind": "check", "conditions": [
          { "device": "v_rough", "state": "closed" },
          { "device": "gasbox.v_h2", "state": "closed" },
          { "device": "g_chamber", "above": 0.001, "below": 10 },
          { "signal": "di_rf.arm_home", "on": true } ] },
        { "kind": "wait_until", "conditions": [ { "device": "tmp", "state": "stopped" } ] },
        { "kind": "command", "commands": [
          { "device": "chamber.v_rough", "command": "valve.reset" },
          { "device": "rf", "command": "rf.set_power", "value": 150 } ] },
        { "kind": "set_state", "state": "vented" } ] } ] }"#;
    let all = with("chamber", &file("chamber", root)).expect("every form");
    let behavior = &all.owner("chamber").expect("chamber").behaviors[0];
    assert_eq!(
        behavior.titles,
        [
            "Round and round",
            "Sequence",
            "Selector",
            "Failure",
            "Success",
            "Parallel",
            "Wait 0.01 s",
            "Invert",
            "Failure",
            "Repeat 3 times",
            "Wait 0.25 s",
            "Check",
            "Wait until",
            "2 commands",
            "Set state vented",
        ]
    );
    assert_eq!(behavior.tree.len(), 15);
}

#[test]
fn on_device_fault_is_a_systems_key() {
    let text = |owner: &str, value: &str| {
        file(owner, r#"{ "kind": "success" }"#).replace(
            r#""name": "test""#,
            &format!(r#""name": "test", "on_device_fault": "{value}""#),
        )
    };
    let all = with("chamber", &text("chamber", "ignore")).expect("ignore");
    assert!(all.owners[1].behaviors[0].ignore_device_faults);
    let all = with("chamber", &text("chamber", "fail")).expect("fail");
    assert!(!all.owners[1].behaviors[0].ignore_device_faults);

    let message = with("chamber", &text("chamber", "retry")).expect_err("refused");
    assert!(
        message.contains("behavior `test`, key `on_device_fault`: `retry`"),
        "{message}"
    );
    let message = with("tool", &text("tool", "ignore")).expect_err("refused");
    assert!(
        message.contains("key `on_device_fault`: applies only to a system's behavior"),
        "{message}"
    );
}

#[test]
fn an_owner_with_no_file_has_no_behaviors() {
    let (bus, devices) = tool();
    let all = resolve_behaviors(&[], &devices, &bus).expect("no files");
    assert_eq!(all.owners.len(), 3);
    assert!(
        all.owners
            .iter()
            .all(|o| o.states.is_empty() && o.behaviors.is_empty())
    );
}

// Bad files, in the order of the goal document's list.

#[test]
fn not_json_and_wrong_types() {
    let message = with("chamber", "{ \"states\": [").expect_err("refused");
    assert!(
        message.starts_with("behavior file chamber.json: owner `chamber`, not valid JSON: "),
        "{message}"
    );
    let message = with("chamber", r#"{ "states": "vented" }"#).expect_err("refused");
    assert!(
        message.contains("key `states`: must be a list"),
        "{message}"
    );
    let message = with("chamber", r#"{ "states": [1] }"#).expect_err("refused");
    assert!(
        message.contains("key `states[0]`: must be text"),
        "{message}"
    );
    chamber_refuses(r#"{ "kind": "wait", "ms": "long" }"#, "ms", "whole number");
    chamber_refuses(r#"{ "kind": "wait", "ms": -5 }"#, "ms", "whole number");
    chamber_refuses(r#"{ "kind": 7 }"#, "kind", "text in quotes");
    chamber_refuses(r#"{ "title": "No kind" }"#, "kind", "missing");
    let message = refused("chamber", r#"["sequence"]"#);
    assert!(
        message.contains("behavior `test`, node root: must be an object"),
        "{message}"
    );
}

#[test]
fn an_unknown_kind() {
    chamber_refuses(
        r#"{ "kind": "loop" }"#,
        "kind",
        "there is no kind `loop`; use sequence, selector",
    );
}

#[test]
fn an_unknown_key_at_every_level() {
    let message = with("chamber", r#"{ "state": [] }"#).expect_err("refused");
    assert!(message.ends_with("key `state`: unknown key"), "{message}");

    let text = r#"{ "behaviors": [ { "name": "a", "root": { "kind": "success" } },
                                   { "name": "b", "root": { "kind": "success" }, "level": 3 } ] }"#;
    let message = with("chamber", text).expect_err("refused");
    assert!(
        message.ends_with("key `behaviors[1].level`: unknown key"),
        "{message}"
    );

    chamber_refuses(
        r#"{ "kind": "wait", "ms": 100, "sec": 1 }"#,
        "sec",
        "unknown key",
    );
    chamber_refuses(
        r#"{ "kind": "command", "commands": [
             { "device": "v_rough", "command": "valve.open" },
             { "device": "tmp", "command": "turbo.start", "wait": true } ] }"#,
        "commands[1].wait",
        "unknown key",
    );
    chamber_refuses(
        r#"{ "kind": "check", "conditions": [ { "device": "tmp", "equals": "stopped" } ] }"#,
        "conditions[0].equals",
        "unknown key",
    );
    // `is` is a key, but only of a `param` condition (Goal 9).
    chamber_refuses(
        r#"{ "kind": "check", "conditions": [ { "device": "tmp", "is": "stopped" } ] }"#,
        "conditions[0].is",
        "applies only to a `param` condition",
    );
}

#[test]
fn a_key_that_does_not_apply_to_the_kind() {
    chamber_refuses(
        r#"{ "kind": "sequence", "ms": 100, "children": [ { "kind": "success" } ] }"#,
        "ms",
        "does not apply to a `sequence` node",
    );
    chamber_refuses(
        r#"{ "kind": "wait", "ms": 100, "timeout_ms": 500 }"#,
        "timeout_ms",
        "does not apply to a `wait` node",
    );
    chamber_refuses(
        r#"{ "kind": "success", "children": [] }"#,
        "children",
        "does not apply to a `success` node",
    );
}

#[test]
fn the_node_is_named_by_its_path() {
    let root = r#"{ "kind": "sequence", "children": [
        { "kind": "success" },
        { "kind": "selector", "children": [
            { "kind": "wait", "ms": 100 },
            { "kind": "parallel", "children": [
                { "kind": "success" },
                { "kind": "set_state", "state": "warm" } ] } ] } ] }"#;
    let message = refused("chamber", root);
    assert!(
        message.contains(
            "behavior `test`, node root.children[1].children[1].children[1], key `state`: \
             `warm` is not a state of this owner"
        ),
        "{message}"
    );
    // Stage 1 names it the same way.
    let message = refused(
        "chamber",
        &root.replace(r#""state": "warm""#, r#""state": 4"#),
    );
    assert!(
        message.contains("node root.children[1].children[1].children[1], key `state`: must be"),
        "{message}"
    );
}

#[test]
fn an_unknown_device_signal_command_or_state() {
    let command = |device: &str, command: &str| {
        format!(
            r#"{{ "kind": "command", "commands": [ {{ "device": "{device}", "command": "{command}" }} ] }}"#
        )
    };
    chamber_refuses(
        &command("v_x", "valve.open"),
        "commands[0].device",
        "there is no device `v_x`",
    );
    chamber_refuses(
        &command("v_ar", "valve.open"),
        "commands[0].device",
        "there is no device `v_ar` in this system; name one in another system by its full name",
    );
    chamber_refuses(
        &command("v_rough", "valve.fly"),
        "commands[0].command",
        "there is no command `valve.fly`",
    );
    chamber_refuses(
        r#"{ "kind": "command", "commands": [ { "command": "valve.open" } ] }"#,
        "commands[0].device",
        "missing",
    );
    chamber_refuses(
        r#"{ "kind": "command", "commands": [ { "device": "v_rough" } ] }"#,
        "commands[0].command",
        "missing",
    );
    chamber_refuses(
        r#"{ "kind": "check", "conditions": [ { "signal": "di.nope", "on": true } ] }"#,
        "conditions[0].signal",
        "there is no signal `di.nope` on the bus",
    );
    chamber_refuses(
        r#"{ "kind": "check", "conditions": [ { "signal": "do.ch1", "on": true } ] }"#,
        "conditions[0].signal",
        "is not a digital input",
    );
    chamber_refuses(
        r#"{ "kind": "check", "conditions": [ { "device": "nothing", "state": "open" } ] }"#,
        "conditions[0].device",
        "there is no device `nothing`",
    );
    chamber_refuses(
        r#"{ "kind": "set_state", "state": "warm" }"#,
        "state",
        "`warm` is not a state of this owner; declare it in `states`",
    );
    chamber_refuses(r#"{ "kind": "set_state" }"#, "state", "missing");
}

#[test]
fn an_unknown_system_or_behavior() {
    tool_refuses(
        r#"{ "kind": "run", "system": "loadlock", "behavior": "vent" }"#,
        "system",
        "there is no system `loadlock`",
    );
    tool_refuses(
        r#"{ "kind": "run", "system": "chamber", "behavior": "bake" }"#,
        "behavior",
        "system `chamber` has no behavior `bake`",
    );
    tool_refuses(
        r#"{ "kind": "run", "system": "chamber" }"#,
        "behavior",
        "missing",
    );
    tool_refuses(
        r#"{ "kind": "check", "conditions": [ { "system": "loadlock", "state": "vented" } ] }"#,
        "conditions[0].system",
        "there is no system `loadlock`",
    );
    tool_refuses(
        r#"{ "kind": "check", "conditions": [ { "system": "gasbox", "state": "vented" } ] }"#,
        "conditions[0].state",
        "`vented` is not a state of system `gasbox`",
    );
}

#[test]
fn a_kind_or_a_condition_not_allowed_in_that_owner() {
    tool_refuses(
        r#"{ "kind": "command", "commands": [ { "device": "chamber.v_rough", "command": "valve.open" } ] }"#,
        "kind",
        "a tool behavior cannot have a `command` node",
    );
    chamber_refuses(
        r#"{ "kind": "run", "system": "gasbox", "behavior": "gas_off" }"#,
        "kind",
        "a system behavior cannot have a `run` node",
    );
    tool_refuses(
        r#"{ "kind": "check", "conditions": [ { "device": "chamber.tmp", "state": "stopped" } ] }"#,
        "conditions[0].device",
        "a tool behavior reads system states only",
    );
    tool_refuses(
        r#"{ "kind": "wait_until", "conditions": [ { "signal": "di_rf.arm_home", "on": true } ] }"#,
        "conditions[0].signal",
        "a tool behavior reads system states only",
    );
    chamber_refuses(
        r#"{ "kind": "check", "conditions": [ { "system": "gasbox", "state": "flowing" } ] }"#,
        "conditions[0].system",
        "applies only to the tool's behaviors",
    );
}

#[test]
fn unknown_cannot_be_named_as_a_state() {
    let message = with("chamber", r#"{ "states": ["vented", "unknown"] }"#).expect_err("refused");
    assert!(
        message.ends_with("key `states[1]`: `unknown` is built in and cannot be declared"),
        "{message}"
    );
    chamber_refuses(
        r#"{ "kind": "set_state", "state": "unknown" }"#,
        "state",
        "`unknown` cannot be named",
    );
    tool_refuses(
        r#"{ "kind": "check", "conditions": [ { "system": "chamber", "state": "unknown" } ] }"#,
        "conditions[0].state",
        "`unknown` cannot be named",
    );
}

#[test]
fn a_command_or_a_state_of_another_device_kind() {
    chamber_refuses(
        r#"{ "kind": "command", "commands": [ { "device": "v_rough", "command": "turbo.start" } ] }"#,
        "commands[0].command",
        "`turbo.start` is not a command of `v_rough`",
    );
    chamber_refuses(
        r#"{ "kind": "command", "commands": [ { "device": "g_chamber", "command": "valve.open" } ] }"#,
        "commands[0].command",
        "`valve.open` is not a command of `g_chamber`",
    );
    chamber_refuses(
        r#"{ "kind": "command", "commands": [
             { "device": "v_rough", "command": "valve.open", "until": "at_speed" } ] }"#,
        "commands[0].until",
        "`at_speed` is not a state of `v_rough`; use \"open\" or \"closed\"",
    );
    chamber_refuses(
        r#"{ "kind": "check", "conditions": [ { "device": "tmp", "state": "open" } ] }"#,
        "conditions[0].state",
        "`open` is not a state of `tmp`; use \"stopped\" or \"at_speed\"",
    );
    // A transient state is not a settled one.
    chamber_refuses(
        r#"{ "kind": "check", "conditions": [ { "device": "v_rough", "state": "opening" } ] }"#,
        "conditions[0].state",
        "`opening` is not a state of `v_rough`",
    );
}

#[test]
fn condition_forms_that_do_not_go_together() {
    let check =
        |condition: &str| format!(r#"{{ "kind": "check", "conditions": [ {condition} ] }}"#);
    chamber_refuses(
        &check(r#"{ "device": "g_chamber", "state": "open" }"#),
        "conditions[0].state",
        "`g_chamber` is a gauge; use `below` or `above`",
    );
    chamber_refuses(
        &check(r#"{ "device": "g_chamber" }"#),
        "conditions[0].below",
        "missing; give `below`, `above`, or both",
    );
    chamber_refuses(
        &check(r#"{ "device": "g_chamber", "above": 5, "below": 1 }"#),
        "conditions[0].above",
        "5 must be below `below` (1)",
    );
    chamber_refuses(
        &check(r#"{ "device": "g_chamber", "below": 1e39 }"#),
        "conditions[0].below",
        "must be a finite number",
    );
    chamber_refuses(
        &check(r#"{ "device": "tmp", "below": 1 }"#),
        "conditions[0].below",
        "`tmp` is not a gauge; name a `state`",
    );
    chamber_refuses(
        &check(r#"{ "device": "tmp", "temperature_below": 1 }"#),
        "conditions[0].temperature_below",
        "`tmp` has no temperature; name a `state`",
    );
    chamber_refuses(
        &check(r#"{ "device": "g_chamber", "temperature_above": 1 }"#),
        "conditions[0].temperature_above",
        "`g_chamber` is a gauge; use `below` or `above`",
    );
    chamber_refuses(
        &check(r#"{ "device": "tmp" }"#),
        "conditions[0].state",
        "missing; use \"stopped\" or \"at_speed\"",
    );
    chamber_refuses(
        &check(r#"{ "device": "tmp", "state": "stopped", "on": true }"#),
        "conditions[0].on",
        "applies only to a `signal`",
    );
    chamber_refuses(
        &check(r#"{ "signal": "di_rf.arm_home", "state": "open" }"#),
        "conditions[0].state",
        "does not apply to a signal; use `on`",
    );
    chamber_refuses(
        &check(r#"{ "signal": "di_rf.arm_home" }"#),
        "conditions[0].on",
        "missing",
    );
    chamber_refuses(
        &check(r#"{ "device": "tmp", "signal": "di_rf.arm_home", "on": true }"#),
        "conditions[0].signal",
        "a condition names one of",
    );
    chamber_refuses(
        &check("{ }"),
        "conditions[0].device",
        "missing; a condition names a `device` or a `signal`",
    );
    tool_refuses(
        &check("{ }"),
        "conditions[0].system",
        "missing; a tool condition names a `system`",
    );
    tool_refuses(
        &check(r#"{ "system": "chamber", "state": "vented", "below": 1 }"#),
        "conditions[0].below",
        "does not apply to a system",
    );
    tool_refuses(
        &check(r#"{ "system": "chamber" }"#),
        "conditions[0].state",
        "missing",
    );
}

#[test]
fn a_device_of_another_system_can_be_read_but_not_commanded() {
    chamber_refuses(
        r#"{ "kind": "command", "commands": [ { "device": "gasbox.v_ar", "command": "valve.open" } ] }"#,
        "commands[0].device",
        "`gasbox.v_ar` belongs to another system; a behavior commands only its own",
    );
    let root =
        r#"{ "kind": "check", "conditions": [ { "device": "gasbox.v_ar", "state": "closed" } ] }"#;
    with("chamber", &file("chamber", root)).expect("reading another system's device");
}

#[test]
fn a_device_named_twice_in_one_node() {
    chamber_refuses(
        r#"{ "kind": "command", "commands": [
             { "device": "v_rough", "command": "valve.close" },
             { "device": "tmp", "command": "turbo.stop" },
             { "device": "chamber.v_rough", "command": "valve.open" } ] }"#,
        "commands[2].device",
        "`chamber.v_rough` is named twice; a device takes one command a cycle",
    );
}

#[test]
fn a_commands_value() {
    let gasbox = |command: &str| {
        let root = format!(r#"{{ "kind": "command", "commands": [ {command} ] }}"#);
        refused("gasbox", &root)
    };
    let message = gasbox(r#"{ "device": "v_ar", "command": "valve.open", "value": 1 }"#);
    assert!(
        message.contains("key `commands[0].value`: `valve.open` takes no value"),
        "{message}"
    );
    let message = gasbox(r#"{ "device": "mfc_ar", "command": "mfc.set_flow" }"#);
    assert!(
        message.contains("key `commands[0].value`: missing; `mfc.set_flow` takes a value"),
        "{message}"
    );
    let message = gasbox(r#"{ "device": "mfc_ar", "command": "mfc.set_flow", "value": 1e39 }"#);
    assert!(
        message.contains("key `commands[0].value`: must be a finite number"),
        "{message}"
    );
    let message = gasbox(r#"{ "device": "mfc_ar", "command": "mfc.set_flow", "value": "high" }"#);
    assert!(
        message.contains("key `commands[0].value`: must be a number"),
        "{message}"
    );
}

#[test]
fn wrong_child_counts() {
    for kind in ["sequence", "selector"] {
        chamber_refuses(
            &format!(r#"{{ "kind": "{kind}", "children": [] }}"#),
            "children",
            "needs at least one child",
        );
        chamber_refuses(
            &format!(r#"{{ "kind": "{kind}" }}"#),
            "children",
            "needs at least one child",
        );
    }
    chamber_refuses(
        r#"{ "kind": "parallel", "children": [ { "kind": "success" } ] }"#,
        "children",
        "needs at least two children",
    );
    chamber_refuses(
        r#"{ "kind": "invert", "children": [] }"#,
        "children",
        "needs exactly one child",
    );
    chamber_refuses(
        r#"{ "kind": "repeat", "times": 2, "children": [ { "kind": "success" }, { "kind": "success" } ] }"#,
        "children",
        "needs exactly one child",
    );
}

#[test]
fn repeat_needs_times_or_forever_and_not_both() {
    let repeat = |keys: &str| {
        format!(r#"{{ "kind": "repeat", {keys} "children": [ {{ "kind": "success" }} ] }}"#)
    };
    chamber_refuses(&repeat(""), "times", "missing; give `times`");
    chamber_refuses(
        &repeat(r#""forever": false,"#),
        "times",
        "missing; give `times`",
    );
    chamber_refuses(
        &repeat(r#""times": 3, "forever": true,"#),
        "forever",
        "`times` and `forever` are both given",
    );
    chamber_refuses(&repeat(r#""times": 0,"#), "times", "must be at least 1");
    chamber_refuses(&repeat(r#""times": 5000000000,"#), "times", "too large");
}

#[test]
fn a_duration_of_zero_or_below_one_cycle() {
    // The demo bus runs at 10 ms.
    chamber_refuses(r#"{ "kind": "wait", "ms": 0 }"#, "ms", "must be above zero");
    chamber_refuses(
        r#"{ "kind": "wait", "ms": 9 }"#,
        "ms",
        "9 ms is below one cycle (10 ms)",
    );
    chamber_refuses(r#"{ "kind": "wait" }"#, "ms", "missing");
    let wait_until = |ms: u32| {
        format!(
            r#"{{ "kind": "wait_until", "timeout_ms": {ms},
                  "conditions": [ {{ "device": "tmp", "state": "stopped" }} ] }}"#
        )
    };
    chamber_refuses(&wait_until(0), "timeout_ms", "must be above zero");
    chamber_refuses(&wait_until(5), "timeout_ms", "below one cycle");
    chamber_refuses(
        r#"{ "kind": "command", "timeout_ms": 1,
             "commands": [ { "device": "v_rough", "command": "valve.open" } ] }"#,
        "timeout_ms",
        "below one cycle",
    );
    with(
        "chamber",
        &file("chamber", r#"{ "kind": "wait", "ms": 10 }"#),
    )
    .expect("one cycle");
}

#[test]
fn the_limits() {
    let successes = |n: usize| vec![r#"{ "kind": "success" }"#; n].join(", ");
    // 128 nodes: a sequence and 127 children.
    let wide = |n: usize| {
        format!(
            r#"{{ "kind": "sequence", "children": [ {} ] }}"#,
            successes(n)
        )
    };
    with("chamber", &file("chamber", &wide(127))).expect("128 nodes");
    let message = refused("chamber", &wide(128));
    assert!(
        message.contains("behavior `test`, node root.children[127]: more than 128 nodes"),
        "{message}"
    );

    // Depth 16: fifteen inverts over a success.
    let deep = |inverts: usize| {
        (0..inverts).fold(r#"{ "kind": "success" }"#.to_owned(), |child, _| {
            format!(r#"{{ "kind": "invert", "children": [ {child} ] }}"#)
        })
    };
    with("chamber", &file("chamber", &deep(15))).expect("depth 16");
    let message = refused("chamber", &deep(16));
    assert!(message.contains("deeper than 16 levels"), "{message}");

    let conditions = |n: usize| {
        let all = vec![r#"{ "device": "tmp", "state": "stopped" }"#; n].join(", ");
        format!(r#"{{ "kind": "check", "conditions": [ {all} ] }}"#)
    };
    with("chamber", &file("chamber", &conditions(8))).expect("8 conditions");
    chamber_refuses(
        &conditions(9),
        "conditions",
        "9 conditions; a node can have at most 8",
    );
    chamber_refuses(&conditions(0), "conditions", "empty");
    chamber_refuses(r#"{ "kind": "check" }"#, "conditions", "missing");

    // Nine commands need nine devices; the demo tool has eleven.
    let commands = |n: usize| {
        let all = vec![r#"{ "device": "v_rough", "command": "valve.reset" }"#; n].join(", ");
        format!(r#"{{ "kind": "command", "commands": [ {all} ] }}"#)
    };
    chamber_refuses(
        &commands(9),
        "commands",
        "9 commands; a node can have at most 8",
    );
    chamber_refuses(&commands(0), "commands", "empty");
    chamber_refuses(r#"{ "kind": "command" }"#, "commands", "missing");

    let behaviors = |n: usize| {
        let all: Vec<String> = (0..n)
            .map(|k| format!(r#"{{ "name": "b{k}", "root": {{ "kind": "success" }} }}"#))
            .collect();
        format!(r#"{{ "behaviors": [ {} ] }}"#, all.join(", "))
    };
    let all = with("gasbox", &behaviors(32)).expect("32 behaviors");
    assert_eq!(all.owners[2].behaviors.len(), 32);
    let message = with("gasbox", &behaviors(33)).expect_err("refused");
    assert!(
        message.contains(
            "owner `gasbox`, key `behaviors`: 33 behaviors; an owner can have at most 32"
        ),
        "{message}"
    );

    let states = |n: usize| {
        let all: Vec<String> = (0..n).map(|k| format!(r#""s{k}""#)).collect();
        format!(r#"{{ "states": [ {} ] }}"#, all.join(", "))
    };
    let message = with("gasbox", &states(17)).expect_err("refused");
    assert!(
        message.contains("key `states`: 17 states; an owner can have at most 16"),
        "{message}"
    );
}

#[test]
fn names() {
    let two = |a: &str, b: &str| {
        format!(
            r#"{{ "behaviors": [ {{ "name": "{a}", "root": {{ "kind": "success" }} }},
                                 {{ "name": "{b}", "root": {{ "kind": "success" }} }} ] }}"#
        )
    };
    let message = with("chamber", &two("vent", "vent")).expect_err("refused");
    assert!(
        message.contains("behavior `vent`, key `name`: the name is used twice"),
        "{message}"
    );
    for bad in ["Pump-Down", "pump down", "", "pump.down"] {
        let message = with("chamber", &two("vent", bad)).expect_err("refused");
        assert!(
            message.contains("key `behaviors[1].name`") && message.contains("lower-case letters"),
            "{bad}: {message}"
        );
    }
    let message = with("chamber", r#"{ "states": ["vented", "vented"] }"#).expect_err("refused");
    assert!(
        message.ends_with("key `states[1]`: `vented` is declared twice"),
        "{message}"
    );
    let message = with("chamber", r#"{ "states": ["High Vacuum"] }"#).expect_err("refused");
    assert!(message.contains("key `states[0]`"), "{message}");
    let message = with(
        "chamber",
        r#"{ "behaviors": [ { "root": { "kind": "success" } } ] }"#,
    )
    .expect_err("refused");
    assert!(
        message.ends_with("key `behaviors[0].name`: missing"),
        "{message}"
    );
    let message =
        with("chamber", r#"{ "behaviors": [ { "name": "vent" } ] }"#).expect_err("refused");
    assert!(
        message.contains("behavior `vent`, key `root`: missing"),
        "{message}"
    );
}

// Files are checked together.

#[test]
fn a_system_file_cannot_drop_what_a_tool_behavior_names() {
    // The demo tool's `prepare` runs chamber.pump_down.
    let text = r#"{ "states": ["vented", "high_vacuum"],
                    "behaviors": [ { "name": "vent", "root": { "kind": "success" } } ] }"#;
    let message = with_demo("chamber", text).expect_err("refused");
    assert_eq!(
        message,
        "behavior file tool.json: owner `tool`, behavior `prepare`, node root.children[1], \
         key `behavior`: system `chamber` has no behavior `pump_down`"
    );

    // A state the tool reads.
    let check =
        r#"{ "kind": "check", "conditions": [ { "system": "gasbox", "state": "flowing" } ] }"#;
    let (bus, devices) = tool();
    let tool_file = file("tool", check);
    let gasbox = r#"{ "states": ["closed"] }"#;
    let sources = [
        BehaviorSource {
            owner: "tool",
            file: "tool.json",
            text: &tool_file,
        },
        BehaviorSource {
            owner: "gasbox",
            file: "gasbox.json",
            text: gasbox,
        },
    ];
    let message = resolve_behaviors(&sources, &devices, &bus)
        .expect_err("refused")
        .to_string();
    assert!(
        message.contains("tool.json")
            && message.contains("`flowing` is not a state of system `gasbox`"),
        "{message}"
    );
}

#[test]
fn a_file_for_no_owner_and_a_second_file() {
    let (bus, devices) = tool();
    let source = |owner: &'static str, file: &'static str| BehaviorSource {
        owner,
        file,
        text: "{}",
    };
    let message = resolve_behaviors(&[source("loadlock", "loadlock.json")], &devices, &bus)
        .expect_err("refused")
        .to_string();
    assert_eq!(
        message,
        "behavior file loadlock.json: there is no system `loadlock` in the device file"
    );
    let message = resolve_behaviors(
        &[
            source("chamber", "a/chamber.json"),
            source("chamber", "b/chamber.json"),
        ],
        &devices,
        &bus,
    )
    .expect_err("refused")
    .to_string();
    assert_eq!(
        message,
        "behavior file b/chamber.json: owner `chamber` has a second file"
    );
}

#[test]
fn a_device_file_with_no_systems_has_only_the_tool() {
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let bus = resolve("bench.toml", vc_config::BENCH_CONFIG, &catalogue).expect("bench bus");
    let devices =
        resolve_devices("bench-devices.toml", vc_config::BENCH_DEVICES, &bus).expect("devices");
    let all = resolve_behaviors(&[], &devices, &bus).expect("no files");
    let names: Vec<_> = all.owners.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["tool"], "the implicit group stays manual");
}

#[test]
fn a_system_cannot_be_named_tool() {
    let (bus, _) = tool();
    let text = TWO_SYSTEM_DEVICES.replace("\"gasbox\"", "\"tool\"");
    let message = resolve_devices("devices.toml", &text, &bus)
        .expect_err("refused")
        .to_string();
    assert!(
        message.contains("system `tool`: the name belongs to the tool itself"),
        "{message}"
    );
}

/// The demo tool has no temperature controller and no contactor (Goal 17),
/// and no cryo pump, indexer, or rotation drive (Goal 21): the demo bus with what they
/// need, and the devices.
fn with_a_heater(devices: &str) -> (vc_config::ResolvedBus, String) {
    let port = r#"
[[slave]]
position = 15
type = "EL6021"
name = "com"
port = { protocol = "modbus-rtu", baud = 9600, frame = "8E1" }
[[instrument]]
name = "e5cc"
port = "com"
address = 1
type = "E5CC"
param = { decimals = 1 }
[[slave]]
position = 16
type = "EL2008"
name = "do_k"
[[slave]]
position = 17
type = "EL3064"
name = "ai_c"
[[slave]]
position = 18
type = "EL1008"
name = "di_k"
[[slave]]
position = 19
type = "EL4002"
name = "ao_k"
"#;
    let device = r#"
[[device]]
name = "tc"
system = "chamber"
type = "temperature_controller"
setpoint = "e5cc.sp"
temperature = "e5cc.pv"
run_output = "e5cc.run"
min = 20.0
max = 150.0
tolerance = 2.0
settle_ms = 1000
settle_timeout_ms = 60000
deviation_ms = 5000

[[device]]
name = "k"
system = "chamber"
type = "contactor"
output = "do_k.ch1"
switch_ms = 100

[[device]]
name = "cryo"
system = "chamber"
type = "cryo_pump"
compressor = "do_k.ch2"
temperature = "ai_c.ch1.value"
curve = "DT-500DRC-E1"
cold_below_k = 20.0
warm_above_k = 25.0
cooldown_timeout_ms = 10800000
warm_ms = 60000

[[device]]
name = "crucible"
system = "chamber"
type = "geneva_indexer"
run = "do_k.ch3"
index_input = "di_k.ch1"
position_inputs = ["di_k.ch2", "di_k.ch3", "di_k.ch4"]
codes = [1, 2, 3, 4, 5, 6]
step_timeout_ms = 8000

[[device]]
name = "dome"
system = "chamber"
type = "rotation_drive"
speed = "ao_k.ch1.value"
turn_input = "di_k.ch5"
min_speed = 1.0
start_timeout_ms = 20000
turn_timeout_ms = 15000
stop_ms = 3000
park_speed = 1.0
"#;
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let bus = resolve("bus.toml", &format!("{DEMO_BUS}{port}"), &catalogue).expect("demo bus");
    (bus, format!("{devices}{device}"))
}

/// Where a kind sits in [`every_command_and_settled_state_of_every_kind_reaches_a_command_node`]'s
/// list. A new kind does not compile here until it is added, and the test
/// then fails until the demo tool (or the device added below) has one.
fn kind_index(kind: vc_api::DeviceKind) -> usize {
    use vc_api::DeviceKind as K;
    match kind {
        K::TwoPosition => 0,
        K::Valve => 1,
        K::Gauge => 2,
        K::Mfc => 3,
        K::TurboPump => 4,
        K::RfGenerator => 5,
        K::ThrottleValve => 6,
        K::TemperatureController => 7,
        K::Contactor => 8,
        K::RfMatch => 9,
        K::CryoPump => 10,
        K::GenevaIndexer => 11,
        K::RotationDrive => 12,
    }
}

/// A kind reaches the `command` node from the tables it already fills
/// (Goal 7 step 7.11, the add-device skill): every command in
/// `DeviceKind::commands` by its registry id, and every state in
/// `DeviceKind::condition_states` as a command's `until` and in a `check`.
/// One behavior per system of the demo tool does all of them, and each
/// compiles to the command and state it names.
#[test]
fn every_command_and_settled_state_of_every_kind_reaches_a_command_node() {
    // The two-system tool has no two-position device: one on a spare
    // output, with travel times so it needs no inputs. Nor a throttle
    // valve or an RF match: one each on the demo bus's signals for it.
    let text = format!(
        "{TWO_SYSTEM_DEVICES}\n[[device]]\nname = \"lift\"\nsystem = \"chamber\"\n\
         type = \"two_position\"\noutput = \"do.ch8\"\nactuated_travel_ms = 100\n\
         rest_travel_ms = 100\non_fault = \"off\"\n\
         [[device]]\nname = \"apc\"\nsystem = \"chamber\"\ntype = \"throttle_valve\"\n\
         setpoint = \"ao_rf.apc_setpoint\"\npressure = \"ai_apc.pressure\"\n\
         position = \"ai_apc.position\"\nopen_output = \"do_h2.apc_open\"\n\
         close_output = \"do_h2.apc_close\"\nopen_input = \"di_rf.apc_open\"\n\
         closed_input = \"di_rf.apc_closed\"\nfull_scale = 1000.0\ntolerance_pct = 5.0\n\
         min_tolerance = 1.0\nsettle_ms = 500\nsettle_timeout_ms = 10000\n\
         deviation_ms = 2000\ntravel_timeout_ms = 3000\n\
         [[device]]\nname = \"match\"\nsystem = \"chamber\"\ntype = \"rf_match\"\n\
         hold = \"relay_m.ch1\"\nload_setpoint = \"ao_m.load\"\ntune_setpoint = \"ao_m.tune\"\n\
         load_position = \"ai_m.load\"\ntune_position = \"ai_m.tune\"\nload_preset = 40.0\n\
         tune_preset = 60.0\nmove_timeout_ms = 5000\ndeviation_ms = 1000\n"
    );
    let (bus, text) = with_a_heater(&text);
    let devices = resolve_devices("devices.toml", &text, &bus).expect("devices");
    let mut seen = [false; 13];
    // Per system: the nodes, and what each command node must compile to.
    let mut nodes: Vec<(String, Vec<String>, Vec<vc_api::behavior::NodeCommand>)> = Vec::new();
    for (n, d) in devices.devices.iter().enumerate() {
        let system = d.system.clone().expect("every demo device has a system");
        let at = match nodes.iter().position(|(s, ..)| *s == system) {
            Some(at) => at,
            None => {
                nodes.push((system, Vec::new(), Vec::new()));
                nodes.len() - 1
            }
        };
        let (_, json, expected) = &mut nodes[at];
        let kind = d.kind();
        seen[kind_index(kind)] = true;
        let id = DeviceId(n as u16);
        let command_json = |command: DeviceCommand, until: Option<&str>| {
            let name = vc_api::registry::device_command_id(kind, command)
                .expect("every command of a kind has a registry id")
                .as_str();
            let value = command
                .value()
                .map_or(String::new(), |_| ", \"value\": 1.0".into());
            let until = until.map_or(String::new(), |s| format!(", \"until\": \"{s}\""));
            format!(
                r#"{{ "kind": "command", "commands": [ {{ "device": "{}", "command": "{name}"{value}{until} }} ] }}"#,
                d.name
            )
        };
        let with_value = |c: DeviceCommand| match c.value() {
            Some(_) => c.with_value(1.0),
            None => c,
        };
        for command in kind.commands() {
            json.push(command_json(*command, None));
            expected.push(vc_api::behavior::NodeCommand {
                device: id,
                command: with_value(*command),
                param: None,
                setting: None,
                until: None,
            });
        }
        for state in kind.condition_states() {
            let first = *kind
                .commands()
                .first()
                .expect("a kind with states has commands");
            json.push(command_json(first, Some(state.name())));
            expected.push(vc_api::behavior::NodeCommand {
                device: id,
                command: with_value(first),
                param: None,
                setting: None,
                until: Some(*state),
            });
            json.push(format!(
                r#"{{ "kind": "check", "conditions": [ {{ "device": "{}", "state": "{}" }} ] }}"#,
                d.name,
                state.name()
            ));
        }
    }
    assert!(seen.iter().all(|s| *s), "a kind with no device: {seen:?}");

    let files: Vec<(String, String)> = nodes
        .iter()
        .map(|(system, json, _)| {
            (
                system.clone(),
                format!(
                    r#"{{ "states": ["s"], "behaviors": [ {{ "name": "all", "root": {{ "kind": "sequence", "children": [ {} ] }} }} ] }}"#,
                    json.join(", ")
                ),
            )
        })
        .collect();
    let sources: Vec<BehaviorSource<'_>> = files
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: owner,
            text,
        })
        .collect();
    let all =
        resolve_behaviors(&sources, &devices, &bus).expect("every kind's commands and states");
    for (system, _, expected) in &nodes {
        let tree = &all.owner(system).expect("the system").behaviors[0].tree;
        let compiled: Vec<_> = (0..tree.len())
            .filter_map(|n| match tree.node(NodeId(n as u16)).map(|n| n.kind) {
                Some(Kind::Leaf(leaf @ Leaf::Command { .. })) => {
                    Some(leaf.commands().copied().collect::<Vec<_>>())
                }
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(&compiled, expected, "{system}");
        let checks: usize = (0..tree.len())
            .map(|n| {
                tree.conditions(NodeId(n as u16))
                    .iter()
                    .filter(|c| matches!(c, Condition::State { .. }))
                    .count()
            })
            .sum();
        assert_eq!(
            checks,
            expected.iter().filter(|c| c.until.is_some()).count(),
            "{system}"
        );
    }
}

/// A kind's values reach recipes from the tables it already fills (Goal 9
/// step 9.9, the add-device skill): every command that takes a value is
/// in `DeviceKind::value_places`, and a recipe parameter bound there
/// takes the device's `value_range` as its range, so a recipe value
/// outside it is refused and names the device. Run over every demo-tool
/// device that takes a value, with no recipe code naming a kind.
#[test]
fn every_value_of_every_kind_reaches_a_recipe_with_its_devices_range() {
    use vc_api::ValuePlace;
    let (bus, text) = with_a_heater(DEMO_DEVICES);
    let devices = resolve_devices("devices.toml", &text, &bus).expect("devices");
    let mut seen = [false; 13];
    for d in &devices.devices {
        let kind = d.kind();
        let places = kind.value_places();
        // Every value command has its place.
        for command in kind.commands().iter().filter(|c| c.value().is_some()) {
            assert!(
                places.iter().any(|p| p.same(ValuePlace::Command(*command))),
                "{kind:?}: {command:?} is not in value_places"
            );
        }
        for place in places {
            seen[kind_index(kind)] = true;
            let (lo, hi) = d
                .value_range(*place)
                .unwrap_or_else(|| panic!("{}: no value_range for {place:?}", d.name));
            let system = d.system.clone().expect("every demo device has a system");
            let short = d.name.as_str();
            let node = match place {
                ValuePlace::Command(command) => {
                    let id = vc_api::registry::device_command_id(kind, *command)
                        .expect("a registry id")
                        .as_str();
                    format!(
                        r#"{{ "kind": "command", "commands": [ {{ "device": "{short}",
                            "command": "{id}", "value": {{ "param": "v" }} }} ] }}"#
                    )
                }
                ValuePlace::Threshold => {
                    let (below, _) = kind.threshold_keys().expect("threshold words");
                    format!(
                        r#"{{ "kind": "wait_until", "timeout_ms": 1000, "conditions": [
                        {{ "device": "{short}", "{below}": {{ "param": "v" }} }} ] }}"#
                    )
                }
            };
            let unit = d
                .unit()
                .map_or(String::new(), |u| format!(r#""unit": "{u}","#));
            let file = format!(
                r#"{{ "states": [], "behaviors": [ {{ "name": "t", "recipe": {{ "step": [
                    {{ "name": "v", "type": "float", {unit} "min": -1e12, "max": 1e12,
                       "default": {lo} }} ] }},
                    "root": {{ "kind": "steps", "children": [ {node} ] }} }} ] }}"#
            );
            let sources = [BehaviorSource {
                owner: &system,
                file: "t.json",
                text: &file,
            }];
            let all = resolve_behaviors(&sources, &devices, &bus)
                .unwrap_or_else(|e| panic!("{} {place:?}: {e}", d.name));
            let (_, _, shape) =
                vc_config::recipe_behavior(&all, &format!("{system}.t")).expect("a shape");
            let range = shape.param("v").and_then(|p| p.range);
            assert_eq!(
                range,
                Some((f64::from(lo), f64::from(hi))),
                "{} {place:?}: the device's range",
                d.name
            );
            let recipe = |v: f64| {
                vc_config::parse_recipe(&format!(
                    r#"{{ "for": "{system}.t", "steps": [ {{ "name": "S", "v": {v} }} ] }}"#
                ))
                .expect("parses")
            };
            assert!(
                vc_config::check_recipe(&recipe(f64::from(hi)), &all).is_ok(),
                "{} {place:?}: the top of the range is taken",
                d.name
            );
            let refused = vc_config::check_recipe(&recipe(f64::from(hi) * 2.0 + 1.0), &all)
                .expect_err("above the device's range");
            let text = vc_config::problems_text(&refused);
            assert!(
                text.contains(&format!("what `{}` takes", d.full_name())),
                "{} {place:?}: {text}",
                d.name
            );
        }
    }
    // Each kind that takes a value is in the demo tool, or added above.
    for (kind, n) in [
        (vc_api::DeviceKind::Gauge, 2),
        (vc_api::DeviceKind::Mfc, 3),
        (vc_api::DeviceKind::RfGenerator, 5),
        (vc_api::DeviceKind::ThrottleValve, 6),
        (vc_api::DeviceKind::TemperatureController, 7),
        (vc_api::DeviceKind::RfMatch, 9),
    ] {
        assert!(seen[n], "{kind:?} has a value place but no demo device");
        assert_eq!(kind_index(kind), n);
    }
}

/// The heater set-up's crucible in a behavior of its system `chamber`.
fn with_the_crucible(behaviors: &str) -> Result<vc_config::ResolvedBehaviors, String> {
    let (bus, text) = with_a_heater(DEMO_DEVICES);
    let devices = resolve_devices("devices.toml", &text, &bus).expect("devices");
    let source = BehaviorSource {
        owner: "chamber",
        file: "chamber.json",
        text: behaviors,
    };
    resolve_behaviors(&[source], &devices, &bus).map_err(|e| e.to_string())
}

/// Goal 21 (D205): a condition can name a pocket, and only one the indexer
/// has.
#[test]
fn a_condition_names_a_pocket() {
    let check = |condition: &str| {
        with_the_crucible(&format!(
            r#"{{ "states": ["s"], "behaviors": [ {{ "name": "b", "root":
                {{ "kind": "check", "conditions": [ {condition} ] }} }} ] }}"#
        ))
    };
    let all = check(r#"{ "device": "crucible", "position": 3 }"#).expect("a pocket");
    let tree = &all.owner("chamber").expect("the system").behaviors[0].tree;
    assert!(matches!(
        tree.conditions(NodeId(0)),
        [Condition::Position { position: 3, .. }]
    ));
    for (condition, want) in [
        (
            r#"{ "device": "crucible", "position": 7 }"#,
            "7 is not a pocket of `crucible`; it has 1 to 6",
        ),
        (
            r#"{ "device": "crucible", "position": 0 }"#,
            "0 is not a pocket",
        ),
        (
            r#"{ "device": "crucible", "position": 2.5 }"#,
            "whole number",
        ),
        (
            r#"{ "device": "crucible", "position": 3, "state": "at_position" }"#,
            "has a `state` or a `position`",
        ),
        (r#"{ "device": "cryo", "position": 3 }"#, "has no pockets"),
        (
            r#"{ "signal": "di_k.ch1", "on": true, "position": 3 }"#,
            "applies only to a `device`",
        ),
    ] {
        let p = check(condition).expect_err(condition);
        assert!(p.contains(want), "{condition}: {p}");
    }
}

/// A pocket is a whole number wherever it is written: in a behavior, as a
/// default, and in a recipe.
#[test]
fn a_pocket_is_a_whole_number_everywhere() {
    let go = |value: &str, recipe: &str| {
        with_the_crucible(&format!(
            r#"{{ "states": ["s"], "behaviors": [ {{ "name": "b", {recipe} "root":
                {{ "kind": "command", "commands": [
                    {{ "device": "crucible", "command": "geneva.go", "value": {value},
                       "until": "at_position" }} ] }} }} ] }}"#
        ))
    };
    go("6", "").expect("pocket 6");
    for value in ["2.5", "0", "7"] {
        let p = go(value, "").expect_err(value);
        assert!(
            p.contains("is not a pocket of `crucible`; it has 1 to 6"),
            "{p}"
        );
    }
    let recipe = |default: &str| {
        format!(
            r#""recipe": {{ "run": [ {{ "name": "pocket", "type": "float", "min": 0,
                "max": 20, "default": {default} }} ] }},"#
        )
    };
    let param = r#"{ "param": "pocket" }"#;
    let p = go(param, &recipe("1.5")).expect_err("a default of 1.5");
    assert!(p.contains("whole number"), "{p}");
    let all = go(param, &recipe("2")).expect("a recipe with a pocket");
    let shape = all.owner("chamber").expect("the system").behaviors[0]
        .recipe
        .as_ref()
        .expect("a recipe");
    let pocket = shape.param("pocket").expect("the parameter");
    assert!(pocket.is_whole());
    assert_eq!(pocket.range, Some((1.0, 6.0)));

    // A system's setting: its default here, and a saved value.
    let with_setting = |default: &str| {
        with_the_crucible(&format!(
            r#"{{ "states": ["s"],
                "settings": [ {{ "name": "load_pocket", "type": "float", "min": 1,
                    "max": 6, "default": {default} }} ],
                "behaviors": [ {{ "name": "b", "root":
                {{ "kind": "command", "commands": [ {{ "device": "crucible",
                    "command": "geneva.go", "value": {{ "setting": "load_pocket" }} }} ] }} }} ] }}"#
        ))
    };
    let p = with_setting("1.5").expect_err("a default of 1.5");
    assert!(p.contains("takes a whole number"), "{p}");
    let all = with_setting("2").expect("a setting with a pocket");
    assert!(all.owner("chamber").expect("the system").settings[0].is_whole());
}

/// A speed that the drive does not turn at is refused as the file is read:
/// the device would refuse it in the run (Goal 21, D210).
#[test]
fn a_speed_the_drive_does_not_turn_at_is_refused() {
    let start = |value: &str| {
        with_the_crucible(&format!(
            r#"{{ "states": ["s"], "behaviors": [ {{ "name": "b", "root":
                {{ "kind": "command", "commands": [ {{ "device": "dome",
                    "command": "drive.start", "value": {value}, "until": "running" }} ] }} }} ] }}"#
        ))
    };
    start("1.5").expect("a speed, and no whole number");
    for value in ["0", "0.9", "10.5"] {
        let p = start(value).expect_err(value);
        assert!(p.contains("is not a speed `dome` turns at"), "{p}");
    }
}
