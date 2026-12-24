//! Recipe shapes and parameters in behavior files (Goal 9 step 9.3, D96 to
//! D98), on the demo tool: a behavior declares its recipe's parameters,
//! its tree reads them where it had numbers, a `steps` node runs its step
//! parameters, and each device a parameter is read on narrows its range.
//! Each kind of bad file is refused with the behavior, the node or the
//! shape's key, and what is wrong.

use vc_api::behavior::{Condition, Leaf, ParamId, Time, Value};
use vc_api::{DeviceCommand, DeviceId, ValuePlace};
use vc_bt::{Kind, NodeId};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, ParamKind, ParamScope,
    ResolvedBehavior, ResolvedBehaviors, ResolvedDevices, parse_behavior_file, resolve,
    resolve_behaviors, resolve_devices,
};

/// The shape of the design's `chamber.process`, with the regulation a run
/// parameter (D103).
const SHAPE: &str = r#"{ "max_steps": 20,
  "run": [
    { "name": "base_pressure", "title": "Base pressure", "type": "float",
      "unit": "Torr", "min": 1e-6, "max": 1e-3, "default": 5e-5 },
    { "name": "rf_mode", "title": "RF regulation", "type": "choice",
      "options": [ { "name": "forward", "title": "Forward" },
                   { "name": "load", "title": "Load" } ],
      "default": "forward" } ],
  "step": [
    { "name": "time", "title": "Step time", "type": "time",
      "min": 1, "max": 3600, "default": 10 },
    { "name": "ar_flow", "title": "Ar flow", "type": "float",
      "unit": "sccm", "min": 5, "max": 150, "default": 50 },
    { "name": "o2_flow", "title": "O2 flow", "type": "float",
      "unit": "sccm", "min": 1, "max": 40, "default": 5 },
    { "name": "rf_power", "title": "RF power", "type": "float",
      "unit": "W", "min": 10, "max": 600, "default": 100 } ] }"#;

/// Its tree, as the design writes it: node 0 the root.
const ROOT: &str = r#"{ "kind": "sequence", "children": [
  { "kind": "set_state", "state": "processing" },
  { "kind": "wait_until", "title": "Wait for base pressure",
    "conditions": [ { "device": "g_chamber", "below": { "param": "base_pressure" } } ],
    "timeout_ms": 60000 },
  { "kind": "selector", "children": [
    { "kind": "sequence", "children": [
      { "kind": "check", "title": "Load?",
        "conditions": [ { "param": "rf_mode", "is": "load" } ] },
      { "kind": "command", "commands": [ { "device": "rf", "command": "rf.regulate_load" } ] } ] },
    { "kind": "sequence", "children": [
      { "kind": "check", "title": "Forward?",
        "conditions": [ { "param": "rf_mode", "is": "forward" } ] },
      { "kind": "command",
        "commands": [ { "device": "rf", "command": "rf.regulate_forward" } ] } ] } ] },
  { "kind": "command", "title": "Open gas valves", "commands": [
    { "device": "v_ar", "command": "valve.open", "until": "open" },
    { "device": "v_o2", "command": "valve.open", "until": "open" } ] },
  { "kind": "steps", "children": [
    { "kind": "sequence", "children": [
      { "kind": "command", "title": "Set flows", "timeout_ms": 10000, "commands": [
        { "device": "mfc_ar", "command": "mfc.set_flow",
          "value": { "param": "ar_flow" }, "until": "controlling" },
        { "device": "mfc_o2", "command": "mfc.set_flow",
          "value": { "param": "o2_flow" }, "until": "controlling" } ] },
      { "kind": "command", "title": "Set power", "commands": [
        { "device": "rf", "command": "rf.set_power", "value": { "param": "rf_power" } } ] },
      { "kind": "command", "title": "RF on", "commands": [
        { "device": "rf", "command": "rf.on", "until": "on" } ] },
      { "kind": "wait", "title": "Step time", "ms": { "param": "time" } } ] } ] },
  { "kind": "command", "title": "RF off", "commands": [
    { "device": "rf", "command": "rf.off", "until": "off" } ] },
  { "kind": "set_state", "state": "high_vacuum" } ] }"#;

/// A chamber file with one behavior, `process`, of this shape and root.
fn chamber(shape: &str, root: &str) -> String {
    let recipe = if shape.is_empty() {
        String::new()
    } else {
        format!(r#""recipe": {shape},"#)
    };
    format!(
        r#"{{ "states": ["processing", "high_vacuum"],
             "behaviors": [ {{ "name": "process", {recipe} "root": {root} }} ] }}"#
    )
}

fn devices() -> (vc_config::ResolvedBus, ResolvedDevices) {
    let bus = resolve(
        "bus.toml",
        DEMO_BUS,
        &Catalogue::builtin().expect("catalogue"),
    )
    .expect("demo bus");
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).expect("demo devices");
    (bus, devices)
}

/// The demo tool with the chamber's file replaced, and `tool` as the
/// tool's file if given (the demo's names chamber behaviors this one has
/// not got).
fn load(chamber: &str, tool: Option<&str>) -> Result<ResolvedBehaviors, String> {
    let (bus, devices) = devices();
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

fn process(shape: &str, root: &str) -> ResolvedBehavior {
    let all = load(&chamber(shape, root), None).expect("the behavior loads");
    all.owner("chamber").expect("chamber").behaviors[0].clone()
}

/// The message the chamber's file is refused with.
fn refused(shape: &str, root: &str) -> String {
    match load(&chamber(shape, root), None) {
        Ok(_) => panic!("accepted"),
        Err(message) => message,
    }
}

/// Refused, at `place` (`key `recipe.step[1].min`` or `node root…`), with
/// `text` in the message.
#[track_caller]
fn refuses(shape: &str, root: &str, place: &str, text: &str) {
    let message = refused(shape, root);
    assert!(
        message.starts_with("behavior file chamber.json: owner `chamber`, behavior `process`, "),
        "{message}"
    );
    assert!(message.contains(place), "{place}: {message}");
    assert!(message.contains(text), "{text}: {message}");
}

fn device(devices: &ResolvedDevices, name: &str) -> DeviceId {
    let n = devices.devices.iter().position(|d| d.full_name() == name);
    DeviceId(n.expect("a demo device") as u16)
}

/// `SHAPE` with `from` replaced by `to`, once.
fn shape_with(from: &str, to: &str) -> String {
    assert_eq!(SHAPE.matches(from).count(), 1, "{from}");
    SHAPE.replacen(from, to, 1)
}

/// `ROOT` with `from` replaced by `to`, once.
fn root_with(from: &str, to: &str) -> String {
    assert_eq!(ROOT.matches(from).count(), 1, "{from}");
    ROOT.replacen(from, to, 1)
}

// What loads, and what it compiles to.

#[test]
fn the_designs_process_loads_with_its_shape_and_ranges() {
    let (_, devices) = devices();
    let b = process(SHAPE, ROOT);
    let shape = b.recipe.as_ref().expect("a shape");
    assert_eq!(shape.max_steps, 20);
    let names: Vec<_> = shape.params.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "base_pressure",
            "rf_mode",
            "time",
            "ar_flow",
            "o2_flow",
            "rf_power"
        ],
        "the run parameters, then the step parameters"
    );
    assert_eq!(shape.run().count(), 2);
    assert_eq!(shape.step().count(), 4);

    let p = |name: &str| shape.param(name).expect(name);
    assert_eq!(p("time").scope, ParamScope::Step);
    assert_eq!(p("time").kind, ParamKind::Time);
    assert_eq!(p("time").limits, Some((1.0, 3600.0)));
    assert_eq!(p("time").range, None, "a time is read on no device");
    assert_eq!(p("rf_mode").default, 0.0, "forward, the first option");
    assert_eq!(p("rf_mode").label(), "RF regulation");

    // Inside every device's range: the shape's limits stand.
    for name in ["ar_flow", "rf_power", "base_pressure"] {
        assert_eq!(p(name).range, p(name).limits, "{name}");
        assert!(p(name).narrowed_by.is_empty(), "{name}");
    }
    // Each binding ties the parameter to a device and a place.
    let ar = &p("ar_flow").bindings;
    assert_eq!(ar.len(), 1);
    assert_eq!(ar[0].device, device(&devices, "chamber.mfc_ar"));
    assert_eq!(
        ar[0].place,
        ValuePlace::Command(DeviceCommand::SetFlow(0.0))
    );
    assert_eq!(b.titles[usize::from(ar[0].node)], "Set flows");
    let base = &p("base_pressure").bindings;
    assert_eq!(base[0].device, device(&devices, "chamber.g_chamber"));
    assert_eq!(base[0].place, ValuePlace::Threshold);
    assert!(p("time").bindings.is_empty() && p("rf_mode").bindings.is_empty());

    // The tree: every place reads its parameter by its place in the shape.
    let id = |name: &str| ParamId(shape.params.iter().position(|q| q.name == name).unwrap() as u8);
    let node = |title: &str| NodeId(b.titles.iter().position(|t| t == title).expect(title) as u16);
    assert_eq!(
        b.tree.conditions(node("Wait for base pressure")),
        [Condition::Threshold {
            device: device(&devices, "chamber.g_chamber"),
            above: None,
            below: Some(Value::Param(id("base_pressure"))),
        }]
    );
    assert_eq!(
        b.tree.conditions(node("Load?")),
        [Condition::Param {
            param: id("rf_mode"),
            is: 1
        }]
    );
    let Some(Kind::Leaf(leaf)) = b.tree.node(node("Set flows")).map(|n| n.kind) else {
        panic!("a leaf");
    };
    let commands: Vec<_> = leaf.commands().copied().collect();
    assert_eq!(commands[0].param, Some(id("ar_flow")));
    assert_eq!(commands[1].param, Some(id("o2_flow")));
    let Leaf::Command { timeout, .. } = leaf else {
        panic!("a command node");
    };
    assert_eq!(
        timeout,
        Some(Time::Fixed(vc_device::BusDuration::from_millis(10_000)))
    );
    assert!(matches!(
        b.tree.node(node("Step time")).map(|n| n.kind),
        Some(Kind::Wait(Time::Param(p))) if p == id("time")
    ));
    assert!(matches!(
        b.tree.node(node("Steps")).map(|n| n.kind),
        Some(Kind::Steps)
    ));
    // A command with a number keeps it, and has no parameter.
    let Some(Kind::Leaf(open)) = b.tree.node(node("Open gas valves")).map(|n| n.kind) else {
        panic!("a leaf");
    };
    assert!(open.commands().all(|c| c.param.is_none()));
}

#[test]
fn a_behavior_with_no_shape_is_as_in_goal_7() {
    // The demo's behaviors other than `process` (step 9.8), and the tool's
    // other than `run_recipe`, which passes it a recipe.
    let all = load(DEMO_BEHAVIORS[1].1, Some(DEMO_BEHAVIORS[0].1)).expect("the demo loads");
    // The flow checks have shapes too (Goal 13).
    let shaped = ["process", "flow_check_ar", "flow_check_o2"];
    for owner in &all.owners {
        for b in owner
            .behaviors
            .iter()
            .filter(|b| !shaped.contains(&b.name.as_str()))
        {
            assert!(b.recipe.is_none(), "{}", b.name);
            assert!(b.def.recipe.is_none(), "{}", b.name);
            assert_eq!(b.passes.is_some(), b.name == "run_recipe", "{}", b.name);
        }
    }
    // A client is told the parameters' names; none here.
    for owner in all.describe() {
        assert!(
            owner
                .behaviors
                .iter()
                .filter(|b| !shaped.contains(&b.name.as_str()))
                .all(|b| b.params.is_empty())
        );
    }
}

#[test]
fn a_client_is_told_the_parameters_names_in_order() {
    let all = load(&chamber(SHAPE, ROOT), None).expect("loads");
    let described = all.describe();
    let chamber = described.iter().find(|o| o.name == "chamber").unwrap();
    let params = &chamber.behaviors[0].params;
    let names: Vec<_> = params.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "base_pressure",
            "rf_mode",
            "time",
            "ar_flow",
            "o2_flow",
            "rf_power"
        ]
    );
    assert_eq!(params[1].options, ["forward", "load"]);
    assert!(params[0].options.is_empty());
}

#[test]
fn a_file_with_a_shape_is_written_back_as_it_was_read() {
    let text = chamber(SHAPE, ROOT);
    let file = parse_behavior_file(&text).expect("parses");
    let again = parse_behavior_file(&file.to_json()).expect("parses again");
    assert_eq!(again, file);
    let json = file.to_json();
    assert!(json.contains(r#""param": "ar_flow""#), "{json}");
    assert!(json.contains(r#""type": "choice""#), "{json}");
}

// The effective range (D96).

#[test]
fn a_device_narrows_the_range_and_is_named() {
    // Argon's MFC has a full scale of 200 sccm: a shape up to 300 can give
    // it at most 200.
    let shape = shape_with(r#""min": 5, "max": 150"#, r#""min": 5, "max": 300"#);
    let b = process(&shape, ROOT);
    let ar = b.recipe.as_ref().unwrap().param("ar_flow").unwrap();
    assert_eq!(ar.limits, Some((5.0, 300.0)));
    assert_eq!(ar.range, Some((5.0, 200.0)));
    assert_eq!(ar.narrowed_by, ["chamber.mfc_ar"]);
}

#[test]
fn two_devices_narrow_it_to_what_both_take() {
    // One parameter for both flows: oxygen's 50 sccm full scale is the
    // narrower, and only it is named.
    let root = root_with(
        r#""value": { "param": "o2_flow" }"#,
        r#""value": { "param": "ar_flow" }"#,
    );
    let shape = shape_with(
        r#"{ "name": "o2_flow", "title": "O2 flow", "type": "float",
      "unit": "sccm", "min": 1, "max": 40, "default": 5 },
    "#,
        "",
    );
    let b = process(&shape, &root);
    let ar = b.recipe.as_ref().unwrap().param("ar_flow").unwrap();
    assert_eq!(ar.bindings.len(), 2);
    assert_eq!(ar.range, Some((5.0, 50.0)));
    assert_eq!(ar.narrowed_by, ["chamber.mfc_o2"]);
}

#[test]
fn an_empty_range_refuses_the_file_and_names_the_device() {
    let shape = shape_with(
        r#""min": 5, "max": 150, "default": 50"#,
        r#""min": 250, "max": 300, "default": 260"#,
    );
    refuses(
        &shape,
        ROOT,
        "key `recipe.step[1]`",
        "no value of `ar_flow` is within both its limits, 250 to 300 sccm, and what \
         `chamber.mfc_ar` takes, 0 to 200 sccm",
    );
}

#[test]
fn a_threshold_is_in_the_gauges_unit() {
    let shape = shape_with(r#""unit": "Torr", "#, "");
    refuses(
        &shape,
        ROOT,
        "key `conditions[0].below`",
        "`base_pressure` has no `unit`; a threshold of `chamber.g_chamber` is in Torr",
    );
    let shape = shape_with(r#""unit": "Torr", "#, r#""unit": "mbar", "#);
    refuses(
        &shape,
        ROOT,
        "key `conditions[0].below`",
        "`base_pressure` is in mbar, but `chamber.g_chamber` is in Torr",
    );
}

#[test]
fn a_command_value_in_another_unit_is_refused() {
    let shape = shape_with(r#""unit": "W", "#, r#""unit": "kW", "#);
    refuses(
        &shape,
        ROOT,
        "key `commands[0].value`",
        "`rf_power` is in kW, but `chamber.rf` is in W",
    );
}

// Bad trees.

#[test]
fn a_parameter_the_shape_does_not_have() {
    let root = root_with(r#"{ "param": "time" }"#, r#"{ "param": "duration" }"#);
    refuses(
        SHAPE,
        &root,
        "key `ms`",
        "there is no parameter `duration` in this behavior's recipe",
    );
}

#[test]
fn a_parameter_of_the_wrong_type_for_its_place() {
    let root = root_with(r#"{ "param": "time" }"#, r#"{ "param": "ar_flow" }"#);
    refuses(
        SHAPE,
        &root,
        "key `ms`",
        "`ar_flow` is a float parameter; this needs a time",
    );
    let root = root_with(
        r#""value": { "param": "rf_power" }"#,
        r#""value": { "param": "time" }"#,
    );
    refuses(
        SHAPE,
        &root,
        "key `commands[0].value`",
        "`time` is a time parameter; this needs a float",
    );
    let root = root_with(
        r#"{ "param": "rf_mode", "is": "load" }"#,
        r#"{ "param": "base_pressure", "is": "load" }"#,
    );
    refuses(
        SHAPE,
        &root,
        "key `conditions[0].param`",
        "`base_pressure` is a float parameter; this needs a choice",
    );
}

#[test]
fn a_step_parameter_read_outside_the_steps_node() {
    let root = root_with(
        r#""timeout_ms": 60000 },"#,
        r#""timeout_ms": { "param": "time" } },"#,
    );
    refuses(
        SHAPE,
        &root,
        "key `timeout_ms`",
        "`time` is a step parameter; read it inside the `steps` node",
    );
}

#[test]
fn a_run_parameter_can_be_read_inside_steps() {
    let root = root_with(
        r#"{ "kind": "wait", "title": "Step time", "ms": { "param": "time" } }"#,
        r#"{ "kind": "wait", "title": "Step time", "ms": { "param": "time" } },
      { "kind": "check", "conditions": [ { "param": "rf_mode", "is": "load" } ] }"#,
    );
    process(SHAPE, &root);
}

#[test]
fn a_parameter_no_node_reads() {
    let shape = shape_with(
        r#""step": ["#,
        r#""step": [
    { "name": "spare", "type": "float", "min": 0, "max": 1, "default": 0 },"#,
    );
    refuses(
        &shape,
        ROOT,
        "key `recipe.step[0]`",
        "`spare` is not read by any node",
    );
}

#[test]
fn a_param_condition_naming_an_option_the_choice_does_not_have() {
    let root = root_with(
        r#"{ "param": "rf_mode", "is": "load" }"#,
        r#"{ "param": "rf_mode", "is": "reflected" }"#,
    );
    refuses(
        SHAPE,
        &root,
        "key `conditions[0].is`",
        "`reflected` is not an option of `rf_mode`; use \"forward\" or \"load\"",
    );
    let root = root_with(
        r#"{ "param": "rf_mode", "is": "load" }"#,
        r#"{ "param": "rf_mode" }"#,
    );
    refuses(
        SHAPE,
        &root,
        "key `conditions[0].is`",
        "missing; name an option",
    );
    let root = root_with(
        r#"{ "param": "rf_mode", "is": "load" }"#,
        r#"{ "param": "rf_mode", "is": "load", "on": true }"#,
    );
    refuses(
        SHAPE,
        &root,
        "key `conditions[0].on`",
        "does not apply to a `param` condition",
    );
}

#[test]
fn the_steps_node() {
    // Exactly one child.
    let root = root_with(
        r#"{ "kind": "steps", "children": ["#,
        r#"{ "kind": "steps", "children": [ { "kind": "success" },"#,
    );
    refuses(SHAPE, &root, "key `children`", "needs exactly one child");
    // At most one, nested or not.
    let root = root_with(
        r#"{ "kind": "wait", "title": "Step time", "ms": { "param": "time" } }"#,
        r#"{ "kind": "steps", "children": [
            { "kind": "wait", "ms": { "param": "time" } } ] }"#,
    );
    refuses(
        SHAPE,
        &root,
        "key `kind`",
        "a behavior has at most one `steps` node",
    );
    // A shape with step parameters needs one.
    let shape = r#"{ "step": [ { "name": "time", "type": "time",
        "min": 1, "max": 10, "default": 1 } ] }"#;
    let root = r#"{ "kind": "wait", "ms": 1000 }"#;
    refuses(
        shape,
        root,
        "key `recipe.step`",
        "the tree has no `steps` node to run its steps",
    );
    // One with none, or no shape at all, cannot have one.
    let shape = r#"{ "run": [ { "name": "time", "type": "time",
        "min": 1, "max": 10, "default": 1 } ] }"#;
    let root =
        r#"{ "kind": "steps", "children": [ { "kind": "wait", "ms": { "param": "time" } } ] }"#;
    refuses(
        shape,
        root,
        "key `kind`",
        "the recipe has no step parameters",
    );
    refuses(
        "",
        r#"{ "kind": "steps", "children": [ { "kind": "success" } ] }"#,
        "key `kind`",
        "this behavior has no `recipe`",
    );
}

#[test]
fn a_parameter_in_a_behavior_with_no_shape() {
    refuses(
        "",
        r#"{ "kind": "wait", "ms": { "param": "time" } }"#,
        "key `ms`",
        "`time`: this behavior has no `recipe`",
    );
}

#[test]
fn the_tool_has_no_shape_and_reads_no_parameter() {
    let tool = |behavior: &str| format!(r#"{{ "states": ["idle"], "behaviors": [ {behavior} ] }}"#);
    let shaped = tool(&format!(
        r#"{{ "name": "go", "recipe": {SHAPE}, "root": {{ "kind": "success" }} }}"#
    ));
    let message = load(DEMO_BEHAVIORS[1].1, Some(&shaped)).expect_err("refused");
    assert!(
        message
            .contains("owner `tool`, behavior `go`, key `recipe`: a tool behavior has no recipe"),
        "{message}"
    );
    let reads = tool(r#"{ "name": "go", "root": { "kind": "wait", "ms": { "param": "t" } } }"#);
    let message = load(DEMO_BEHAVIORS[1].1, Some(&reads)).expect_err("refused");
    assert!(
        message.contains("key `ms`: a tool behavior has no recipe and reads no parameter"),
        "{message}"
    );
    let steps = tool(
        r#"{ "name": "go", "root": { "kind": "steps", "children": [ { "kind": "success" } ] } }"#,
    );
    let message = load(DEMO_BEHAVIORS[1].1, Some(&steps)).expect_err("refused");
    assert!(
        message.contains("a tool behavior cannot have a `steps` node"),
        "{message}"
    );
}

#[test]
fn a_param_written_wrong_in_a_node() {
    let root = root_with(r#"{ "param": "time" }"#, r#"{ "parameter": "time" }"#);
    refuses(SHAPE, &root, "key `ms.parameter`", "unknown key");
    let root = root_with(r#"{ "param": "time" }"#, r#""time""#);
    refuses(
        SHAPE,
        &root,
        "key `ms`",
        "must be a whole number, zero or above, `{ \"param\": … }`, or `{ \"setting\": … }`",
    );
}

// Bad shapes.

#[test]
fn defaults_and_limits() {
    let shape = shape_with(r#""default": 50 },"#, r#""default": 200 },"#);
    refuses(
        &shape,
        ROOT,
        "key `recipe.step[1].default`",
        "200 is outside the limits, 5 to 150 sccm",
    );
    let shape = shape_with(r#""min": 5, "max": 150"#, r#""min": 150, "max": 5"#);
    refuses(
        &shape,
        ROOT,
        "key `recipe.step[1].min`",
        "150 is above `max` (5)",
    );
    let shape = shape_with(r#""min": 5, "max": 150, "#, r#""max": 150, "#);
    refuses(&shape, ROOT, "key `recipe.step[1].min`", "missing");
    let shape = shape_with(r#""default": "forward""#, r#""default": "reverse""#);
    refuses(
        &shape,
        ROOT,
        "key `recipe.run[1].default`",
        "`reverse` is not one of the options; use \"forward\" or \"load\"",
    );
    let shape = shape_with(r#""max": 3600, "default": 10 },"#, r#""max": 3600 },"#);
    refuses(&shape, ROOT, "key `recipe.step[0].default`", "missing");
    // A time shorter than a cycle (10 ms) cannot be waited for.
    let shape = shape_with(r#""min": 1, "max": 3600"#, r#""min": 0.001, "max": 3600"#);
    refuses(
        &shape,
        ROOT,
        "key `recipe.step[0].min`",
        "0.001 s is below one cycle (10 ms)",
    );
}

#[test]
fn keys_that_do_not_go_with_the_type() {
    let shape = shape_with(r#""type": "time","#, r#""type": "time", "unit": "s","#);
    refuses(
        &shape,
        ROOT,
        "key `recipe.step[0].unit`",
        "a time is in seconds and has no `unit`",
    );
    let shape = shape_with(r#""type": "choice","#, r#""type": "choice", "min": 0,"#);
    refuses(
        &shape,
        ROOT,
        "key `recipe.run[1].min`",
        "applies only to a `float` or a `time`",
    );
    let shape = shape_with(r#""type": "time","#, r#""type": "integer","#);
    refuses(
        &shape,
        ROOT,
        "key `recipe.step[0].type`",
        "there is no type `integer`",
    );
}

#[test]
fn names_in_a_shape() {
    let shape = shape_with(r#""name": "time","#, r#""name": "ar_flow","#);
    refuses(
        &shape,
        ROOT,
        "key `recipe.step[1].name`",
        "`ar_flow` is used twice in this recipe",
    );
    let shape = shape_with(r#""name": "time","#, r#""name": "Step Time","#);
    refuses(
        &shape,
        ROOT,
        "key `recipe.step[0].name`",
        "lower-case letters",
    );
    let shape = shape_with(
        r#"{ "name": "load", "title": "Load" }"#,
        r#"{ "name": "forward" }"#,
    );
    refuses(
        &shape,
        ROOT,
        "key `recipe.run[1].options[1].name`",
        "`forward` is listed twice",
    );
}

#[test]
fn the_fixed_numbers() {
    // 8 options at most, and 2 at least.
    let options: Vec<String> = (0..9).map(|n| format!(r#"{{ "name": "o{n}" }}"#)).collect();
    let shape = shape_with(
        r#"[ { "name": "forward", "title": "Forward" },
                   { "name": "load", "title": "Load" } ]"#,
        &format!("[ {} ]", options.join(", ")),
    );
    refuses(
        &shape,
        ROOT,
        "key `recipe.run[1].options`",
        "9 options; a choice has 2 to 8",
    );
    let shape = shape_with(
        r#"{ "name": "load", "title": "Load" }"#,
        r#"{ "name": "forward", "title": "Forward" }"#,
    )
    .replacen(
        r#"{ "name": "forward", "title": "Forward" },
                   { "name": "forward", "title": "Forward" }"#,
        r#"{ "name": "forward", "title": "Forward" }"#,
        1,
    );
    refuses(&shape, ROOT, "key `recipe.run[1].options`", "1 options");
    // 32 steps at most.
    let shape = shape_with(r#""max_steps": 20"#, r#""max_steps": 33"#);
    refuses(
        &shape,
        ROOT,
        "key `recipe.max_steps`",
        "33; a recipe can have at most 32 steps",
    );
    // 16 run parameters and 32 step parameters at most.
    let floats = |n: usize| -> String {
        (0..n)
            .map(|k| {
                format!(
                    r#"{{ "name": "p{k}", "type": "float", "min": 0, "max": 1, "default": 0 }}"#
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let shape = format!(r#"{{ "run": [ {} ] }}"#, floats(17));
    refuses(
        &shape,
        ROOT,
        "key `recipe.run`",
        "17 parameters; a recipe can have at most 16 run parameters",
    );
    let shape = format!(r#"{{ "step": [ {} ] }}"#, floats(33));
    refuses(
        &shape,
        ROOT,
        "key `recipe.step`",
        "33 parameters; a recipe can have at most 32 step parameters",
    );
    refuses("{}", ROOT, "key `recipe`", "no parameters");
}

#[test]
fn an_unknown_key_in_a_shape() {
    let shape = shape_with(r#""max_steps": 20"#, r#""max_steps": 20, "steps": 3"#);
    refuses(&shape, ROOT, "key `recipe.steps`", "unknown key");
    let shape = shape_with(r#""type": "time","#, r#""type": "time", "step": 1,"#);
    refuses(&shape, ROOT, "key `recipe.step[0].step`", "unknown key");
    let shape = shape_with(
        r#"{ "name": "load", "title": "Load" }"#,
        r#"{ "name": "load", "value": 1 }"#,
    );
    refuses(
        &shape,
        ROOT,
        "key `recipe.run[1].options[1].value`",
        "unknown key",
    );
}

/// A chamber file with two recipe behaviors, `process` and `again`, and
/// `hold`, which takes none; and a tool file with one behavior, `go`.
fn passing(root: &str) -> Result<ResolvedBehaviors, String> {
    let chamber = format!(
        r#"{{ "states": ["processing", "high_vacuum"], "behaviors": [
             {{ "name": "process", "recipe": {SHAPE}, "root": {ROOT} }},
             {{ "name": "again", "recipe": {SHAPE}, "root": {ROOT} }},
             {{ "name": "hold", "root": {{ "kind": "wait", "ms": 1000 }} }} ] }}"#
    );
    let tool =
        format!(r#"{{ "states": ["idle"], "behaviors": [ {{ "name": "go", "root": {root} }} ] }}"#);
    load(&chamber, Some(&tool))
}

fn run(behavior: &str) -> String {
    format!(r#"{{ "kind": "run", "system": "chamber", "behavior": "{behavior}" }}"#)
}

#[test]
fn a_tool_behavior_passes_its_recipe_to_the_one_recipe_behavior_it_runs() {
    use vc_api::behavior::{BehaviorId, RecipeTarget};
    let passes = |root: &str| {
        let all = passing(root).expect("loads");
        let tool = all.owner("tool").expect("tool").behaviors[0].clone();
        assert_eq!(tool.recipe, None, "the tool has no shape of its own");
        assert_eq!(tool.behavior().passes, tool.passes);
        tool.passes
    };
    // Through a sequence, and named twice: one behavior.
    let root = format!(
        r#"{{ "kind": "sequence", "children": [ {}, {}, {} ] }}"#,
        run("hold"),
        run("process"),
        run("process")
    );
    assert_eq!(
        passes(&root),
        Some(RecipeTarget {
            system: 0,
            behavior: BehaviorId(0)
        })
    );
    // A behavior that takes none passes nothing.
    assert_eq!(passes(&run("hold")), None);
    // The description says so too.
    let all = passing(&run("again")).expect("loads");
    let described = all.describe();
    let tool = described.iter().find(|o| o.name == "tool").expect("tool");
    assert_eq!(
        tool.behaviors[0].passes.map(|t| t.behavior),
        Some(BehaviorId(1))
    );
}

#[test]
fn a_tool_behavior_that_runs_two_recipe_behaviors_is_refused() {
    let root = format!(
        r#"{{ "kind": "sequence", "children": [ {}, {} ] }}"#,
        run("process"),
        run("again")
    );
    let message = passing(&root).expect_err("refused");
    assert!(
        message.contains(
            "owner `tool`, behavior `go`, node root.children[1], key `behavior`: \
             `chamber.again` takes a recipe, and so does `chamber.process`, run earlier; \
             a tool behavior passes its recipe to one behavior"
        ),
        "{message}"
    );
}
