//! `access.toml` against the two-system fixture (the demo tool before
//! Goal 9, D102): systems `chamber` and `gasbox`, with valves, MFCs, a
//! turbo pump, and an RF generator. Two systems, so that a system's
//! levels can be seen not to reach the other's.

#![allow(clippy::unwrap_used)] // test helpers

use std::time::Duration;

use vc_api::behavior::Owner;
use vc_api::{CommandId, DeviceId, IoDescription, Level};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BUS, TWO_SYSTEM_BEHAVIORS, TWO_SYSTEM_DEVICES, resolve,
    resolve_behaviors, resolve_devices,
};
use vc_gateway::{AccessError, Place, Policy};

fn demo() -> IoDescription {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", TWO_SYSTEM_DEVICES, &bus).unwrap();
    vc_io::describe_with_devices(&bus, &devices)
}

fn load(text: &str) -> Result<Policy, AccessError> {
    Policy::from_toml("access.toml", text, &demo())
}

/// The error for `text`: its line and its message.
fn error(text: &str) -> (Option<usize>, String) {
    let e = load(text).unwrap_err();
    assert!(e.to_string().starts_with("access file access.toml"), "{e}");
    (e.line, e.problem)
}

fn device(name: &str) -> Option<DeviceId> {
    let n = demo().devices.iter().position(|d| d.name == name).unwrap();
    Some(DeviceId(u16::try_from(n).unwrap()))
}

fn id(text: &str) -> CommandId {
    vc_api::spec(text).unwrap().id
}

#[test]
fn an_empty_file_is_the_defaults() {
    let p = load("").unwrap();
    assert_eq!(
        p.required(id("valve.open"), device("chamber.v_rough")),
        Level::Service
    );
    assert_eq!(p.required(id("io.set_digital"), None), Level::Engineer);
    assert_eq!(p.idle_logout(), Duration::from_secs(15 * 60));
    assert_eq!(p.runs_warn_free_bytes(), 5_000_000_000);
    assert!(p.lowerings().is_empty());
}

#[test]
fn the_free_space_warning_is_a_station_setting() {
    let p = load("[process_data]\nwarn_free_gb = 20\n").unwrap();
    assert_eq!(p.runs_warn_free_bytes(), 20_000_000_000);
    let p = load("[process_data]\nwarn_free_gb = 0\n").unwrap();
    assert_eq!(p.runs_warn_free_bytes(), 0, "0 turns it off");
}

#[test]
fn the_documented_example_loads() {
    let text = r#"
[session]
idle_logout_min = 5

[commands]
"rf.on" = "engineer"
"*.reset" = { level = "process", lower = "process engineers clear faults on this tool" }

[system.gasbox]
"valve.open" = { level = "operator", lower = "operators open gas lines between lots" }

[device."gasbox.mfc_ar"]
"mfc.set_flow" = "engineer"
"#;
    let p = load(text).unwrap();
    assert_eq!(p.idle_logout(), Duration::from_secs(5 * 60));
    let level = |command: &str, name: &str| p.required(id(command), device(name));
    assert_eq!(level("rf.on", "chamber.rf"), Level::Engineer);
    assert_eq!(level("valve.reset", "chamber.v_rough"), Level::Process);
    assert_eq!(level("valve.open", "gasbox.v_ar"), Level::Operator);
    assert_eq!(level("valve.open", "chamber.v_rough"), Level::Service);
    assert_eq!(level("mfc.set_flow", "gasbox.mfc_ar"), Level::Engineer);
    assert_eq!(level("mfc.set_flow", "gasbox.mfc_o2"), Level::Service);
    assert_eq!(p.required(CommandId::ALL_OFF, None), Level::Viewer);

    let lowered: Vec<_> = p
        .lowerings()
        .iter()
        .map(|l| (l.line, l.key.as_str(), l.from, l.level))
        .collect();
    assert_eq!(
        lowered,
        [
            (7, "*.reset", Level::Service, Level::Process),
            (10, "valve.open", Level::Service, Level::Operator),
        ]
    );
    assert_eq!(
        p.lowerings()[1].to_string(),
        "line 10, [system.gasbox] \"valve.open\": service lowered to operator: \
         operators open gas lines between lots"
    );
}

#[test]
fn precedence_device_then_system_then_commands_then_default() {
    let text = r#"
[commands]
"valve.open" = "engineer"
[system.gasbox]
"valve.open" = "admin"
[device."gasbox.v_ar"]
"valve.open" = { level = "engineer", lower = "v_ar is the purge line" }
"#;
    let p = load(text).unwrap();
    let level = |command: &str, name: &str| p.required(id(command), device(name));
    assert_eq!(level("valve.open", "gasbox.v_ar"), Level::Engineer);
    assert_eq!(level("valve.open", "gasbox.v_o2"), Level::Admin);
    assert_eq!(level("valve.open", "chamber.v_rough"), Level::Engineer);
    assert_eq!(level("valve.close", "chamber.v_rough"), Level::Service);
    // The device entry lowers from the system's admin, not the default.
    assert_eq!(p.lowerings()[0].from, Level::Admin);
}

#[test]
fn within_a_scope_exact_beats_kind_beats_verb_and_kind_and_verb_take_the_higher() {
    let text = r#"
[commands]
"valve.*" = "engineer"
"*.reset" = "admin"
"valve.close" = { level = "operator", lower = "closing is safe" }
"#;
    let p = load(text).unwrap();
    let v = device("chamber.v_rough");
    assert_eq!(p.required(id("valve.open"), v), Level::Engineer);
    assert_eq!(p.required(id("valve.close"), v), Level::Operator);
    assert_eq!(
        p.required(id("valve.reset"), v),
        Level::Admin,
        "the higher of kind and verb"
    );
    assert_eq!(
        p.required(id("mfc.reset"), device("gasbox.mfc_ar")),
        Level::Admin
    );
    assert_eq!(
        p.required(id("mfc.set_flow"), device("gasbox.mfc_ar")),
        Level::Service
    );
    // Lowered from the kind entry's engineer, which applies without it.
    assert_eq!(p.lowerings()[0].from, Level::Engineer);
}

#[test]
fn a_lowering_without_a_reason_stops_loading_and_names_the_line() {
    let (line, problem) = error("[commands]\n\"turbo.start\" = \"operator\"\n");
    assert_eq!(line, Some(2));
    assert!(
        problem.contains("lowers turbo.start on chamber.tmp from service to operator"),
        "{problem}"
    );
    assert!(problem.contains("lower = \"<reason>\""), "{problem}");

    // Lower than another entry, though not lower than the default.
    let (line, problem) = error(
        "[commands]\n\"valve.*\" = \"admin\"\n\n[system.chamber]\n\"valve.open\" = \"engineer\"\n",
    );
    assert_eq!(line, Some(5));
    assert!(problem.contains("from admin to engineer"), "{problem}");

    let (_, problem) = error("[commands]\n\"rf.on\" = { level = \"operator\", lower = \"  \" }\n");
    assert!(problem.contains("reason is empty"), "{problem}");
}

#[test]
fn raising_never_needs_a_reason() {
    let p = load("[commands]\n\"*.reset\" = \"admin\"\n\"io.*\" = \"admin\"\n").unwrap();
    assert!(p.lowerings().is_empty());
    assert_eq!(p.required(id("io.toggle"), None), Level::Admin);
}

#[test]
fn groups_and_tabs_are_no_longer_tables() {
    // Linux groups and tab levels are gone (D60, D61); a file that still
    // has them is told so, not silently accepted.
    assert!(
        error("[tabs]\nrecipe = \"engineer\"\n")
            .1
            .contains("unknown table `tabs`")
    );
    assert!(
        error("[groups]\nadmin = \"wheel\"\n")
            .1
            .contains("unknown table `groups`")
    );
}

#[test]
fn all_off_cannot_be_named() {
    let (line, problem) = error("[commands]\nall_off = \"engineer\"\n");
    assert_eq!(line, Some(2));
    assert!(
        problem.contains("All off is allowed at every level"),
        "{problem}"
    );
    assert!(
        error("[device.\"chamber.tmp\"]\n\"all_off\" = \"admin\"\n")
            .1
            .contains("all_off")
    );
}

#[test]
fn each_unknown_name_is_an_error_on_its_line() {
    let cases = [
        (
            "[commands]\n\"valve.opne\" = \"engineer\"\n",
            "unknown command \"valve.opne\"",
        ),
        (
            "[commands]\n\"pump.*\" = \"engineer\"\n",
            "unknown kind `pump`",
        ),
        (
            "[commands]\n\"*.explode\" = \"engineer\"\n",
            "unknown verb `explode`",
        ),
        (
            "[system.loadlock]\n\"valve.open\" = \"admin\"\n",
            "unknown system `loadlock`",
        ),
        (
            "[device.\"gasbox.mfc9\"]\n\"mfc.set_flow\" = \"admin\"\n",
            "unknown device \"gasbox.mfc9\"",
        ),
        (
            "[commands]\n\"rf.on\" = \"root\"\n",
            "unknown level \"root\"",
        ),
        ("[session]\nidle = 5\n", "unknown key `idle`"),
        ("[recipes]\nx = 1\n", "unknown table `recipes`"),
        (
            "[commands]\n\"rf.on\" = { level = \"admin\", why = \"x\" }\n",
            "unknown key `why`",
        ),
    ];
    for (text, wanted) in cases {
        let (line, problem) = error(text);
        assert!(problem.contains(wanted), "{text:?}: {problem}");
        // A table's own name is on its header line.
        let header = ["unknown table", "unknown system", "unknown device"];
        let expected = if header.iter().any(|h| wanted.starts_with(h)) {
            1
        } else {
            2
        };
        assert_eq!(line, Some(expected), "{text:?}: {problem}");
    }
}

#[test]
fn a_command_that_does_not_fit_its_device_or_system_is_an_error() {
    let (line, problem) = error("\n[device.\"chamber.v_rough\"]\n\"mfc.set_flow\" = \"admin\"\n");
    assert_eq!(line, Some(3));
    assert!(
        problem.contains("not a command of device chamber.v_rough"),
        "{problem}"
    );
    let (_, problem) = error("[system.gasbox]\n\"turbo.*\" = \"admin\"\n");
    assert!(
        problem.contains("system gasbox or any device of it"),
        "{problem}"
    );
    // A general rule may name a kind this tool does not have.
    load("[commands]\n\"two_position.*\" = \"admin\"\n").unwrap();
}

#[test]
fn an_unquoted_dotted_id_is_explained() {
    let (line, problem) = error("[commands]\nrf.on = \"admin\"\n");
    assert_eq!(line, Some(2));
    assert!(problem.contains("in quotes, as \"rf.on\""), "{problem}");
}

#[test]
fn bad_values_are_errors() {
    for (text, wanted) in [
        ("[session]\nidle_logout_min = 0\n", "from 1 to 1440"),
        ("[session]\nidle_logout_min = \"15\"\n", "from 1 to 1440"),
        ("[process_data]\nwarn_free_gb = -1\n", "from 0 to 100000"),
        ("[process_data]\nwarn_free_gb = 2.5\n", "from 0 to 100000"),
        (
            "[process_data]\nfree = 5\n",
            "unknown key `free` in [process_data]",
        ),
        ("[commands]\n\"rf.on\" = 3\n", "must be a string"),
        (
            "[commands]\n\"rf.on\" = { lower = \"x\" }\n",
            "has no `level`",
        ),
        ("commands = 1\n", "must be a table"),
    ] {
        assert!(
            error(text).1.contains(wanted),
            "{text:?}: {}",
            error(text).1
        );
    }
    let (line, problem) = error("[commands]\n\"rf.on\" = \n");
    assert_eq!(line, Some(2), "{problem}");
}

#[test]
fn ownership_must_be_root_and_not_group_or_other_writable() {
    use vc_gateway::ownership_problem;
    assert_eq!(ownership_problem(0, 0o100644), None);
    assert_eq!(ownership_problem(0, 0o100600), None);
    assert!(
        ownership_problem(1000, 0o100644)
            .unwrap()
            .contains("not root")
    );
    assert!(
        ownership_problem(0, 0o100664)
            .unwrap()
            .contains("its group")
    );
    assert!(ownership_problem(0, 0o100646).unwrap().contains("others"));
    assert!(
        ownership_problem(0, 0o100666)
            .unwrap()
            .contains("group and others")
    );
}

#[cfg(unix)]
#[test]
fn a_file_the_user_owns_fails_the_ownership_check() {
    let dir = std::env::temp_dir().join(format!("vc-access-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("access.toml");
    std::fs::write(&path, "").unwrap();
    let e = Policy::check_ownership(&path).unwrap_err();
    assert!(e.problem.contains("not root"), "{e}");
    assert!(Policy::load(&path, &demo()).is_ok());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_example_file_loads_on_the_demo_tool() {
    // configs/access/access.example.toml is what the target gets by default.
    let text = include_str!("../../../configs/access/access.example.toml");
    let p = load(text).unwrap();
    assert!(p.lowerings().is_empty());
    assert_eq!(p.idle_logout(), Duration::from_secs(15 * 60));
}

// The interlock override commands (Goal 6 step 6.4, D67).

#[test]
fn the_override_commands_default_to_service_on_each_device_that_can_be_overridden() {
    let p = load("").unwrap();
    for name in ["gasbox.v_o2", "gasbox.v_h2", "chamber.v_gate"] {
        for cmd in ["interlock.override", "interlock.release"] {
            assert_eq!(
                p.required(id(cmd), device(name)),
                Level::Service,
                "{cmd} {name}"
            );
        }
    }
}

#[test]
fn the_override_level_is_set_per_device_by_exact_id_or_interlock_star() {
    let p = load(
        r#"
[device."gasbox.v_o2"]
"interlock.override" = "engineer"
"#,
    )
    .unwrap();
    assert_eq!(
        p.required(id("interlock.override"), device("gasbox.v_o2")),
        Level::Engineer
    );
    assert_eq!(
        p.required(id("interlock.release"), device("gasbox.v_o2")),
        Level::Service
    );
    assert_eq!(
        p.required(id("interlock.override"), device("gasbox.v_h2")),
        Level::Service
    );

    let p = load("[system.gasbox]\n\"interlock.*\" = \"admin\"\n").unwrap();
    for cmd in ["interlock.override", "interlock.release"] {
        assert_eq!(p.required(id(cmd), device("gasbox.v_h2")), Level::Admin);
        assert_eq!(
            p.required(id(cmd), device("chamber.v_gate")),
            Level::Service
        );
    }
}

#[test]
fn a_kind_star_does_not_reach_the_override_commands() {
    let p = load("[commands]\n\"valve.*\" = \"engineer\"\n").unwrap();
    assert_eq!(
        p.required(id("valve.open"), device("gasbox.v_o2")),
        Level::Engineer
    );
    assert_eq!(
        p.required(id("interlock.override"), device("gasbox.v_o2")),
        Level::Service
    );
}

#[test]
fn lowering_the_override_needs_a_reason() {
    let (line, problem) = error("\n[commands]\n\"interlock.override\" = \"operator\"\n");
    assert_eq!(line, Some(3));
    assert!(problem.contains("lowers interlock.override"), "{problem}");
    let p = load(
        "[commands]\n\"interlock.override\" = { level = \"operator\", lower = \"operators run the gas box\" }\n",
    )
    .unwrap();
    assert_eq!(
        p.required(id("interlock.override"), device("gasbox.v_o2")),
        Level::Operator
    );
    assert_eq!(p.lowerings().len(), 1);
}

#[test]
fn a_device_with_nothing_to_override_has_no_override_command() {
    let (line, problem) =
        error("[device.\"gasbox.v_ar\"]\n\"interlock.override\" = \"engineer\"\n");
    assert_eq!(line, Some(2));
    assert!(
        problem.contains("is not a command of device gasbox.v_ar"),
        "{problem}"
    );
}

// Systems and behaviors (Goal 7).

/// The demo tool with its behaviors: the tool's, the chamber's, the gas
/// box's.
fn demo_with_behaviors() -> IoDescription {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", TWO_SYSTEM_DEVICES, &bus).unwrap();
    let sources: Vec<BehaviorSource<'_>> = TWO_SYSTEM_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: owner,
            text,
        })
        .collect();
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    vc_io::describe_tool(&bus, &devices, &behaviors)
}

fn load_behaviors(text: &str) -> Result<Policy, AccessError> {
    Policy::from_toml("access.toml", text, &demo_with_behaviors())
}

const CHAMBER: Owner = Owner::System(0);
const GASBOX: Owner = Owner::System(1);

#[test]
fn mode_and_behavior_commands_default_to_service_and_saving_to_admin() {
    let p = load_behaviors("").unwrap();
    for command in [
        "system.set_manual",
        "system.set_behavior",
        "behavior.abort",
        "behavior.retry",
        "behavior.halt",
    ] {
        assert_eq!(
            p.required_at(id(command), Place::Owner(CHAMBER)),
            Level::Service
        );
    }
    let at = Place::Behavior(CHAMBER, "pump_down");
    assert_eq!(p.required_at(id("behavior.start"), at), Level::Service);
    assert_eq!(p.required_at(id("behavior.save"), at), Level::Admin);
    assert_eq!(p.required_at(id("behavior.delete"), at), Level::Admin);
    let at = Place::Behavior(Owner::Tool, "prepare");
    assert_eq!(p.required_at(id("behavior.start"), at), Level::Service);
}

#[test]
fn one_behavior_can_be_lowered_for_operators() {
    let text = r#"
[behavior."chamber.vent"]
"behavior.start" = { level = "operator", lower = "operators vent to load" }
"#;
    let p = load_behaviors(text).unwrap();
    let start = id("behavior.start");
    assert_eq!(
        p.required_at(start, Place::Behavior(CHAMBER, "vent")),
        Level::Operator
    );
    // No other behavior, and nothing else about this one.
    assert_eq!(
        p.required_at(start, Place::Behavior(CHAMBER, "pump_down")),
        Level::Service
    );
    assert_eq!(
        p.required_at(id("behavior.save"), Place::Behavior(CHAMBER, "vent")),
        Level::Admin
    );
    assert_eq!(p.lowerings().len(), 1);
    assert_eq!(p.lowerings()[0].scope, "behavior.\"chamber.vent\"");
    assert_eq!(p.lowerings()[0].from, Level::Service);
}

#[test]
fn behavior_then_system_then_commands_then_default() {
    let text = r#"
[commands]
"behavior.*" = "admin"
"system.*" = "engineer"

[system.gasbox]
"behavior.start" = { level = "engineer", lower = "gas sequences are engineering's" }
"system.set_manual" = { level = "service", lower = "service takes the gas box by hand" }

[behavior."gasbox.gas_off"]
"behavior.start" = { level = "operator", lower = "anyone may turn the gases off" }

[behavior."tool.shut_down"]
"behavior.start" = { level = "operator", lower = "anyone may shut down" }
"#;
    let p = load_behaviors(text).unwrap();
    let start = |owner, name| p.required_at(id("behavior.start"), Place::Behavior(owner, name));
    assert_eq!(start(GASBOX, "gas_off"), Level::Operator);
    assert_eq!(start(GASBOX, "argon_oxygen"), Level::Engineer);
    assert_eq!(start(CHAMBER, "pump_down"), Level::Admin);
    assert_eq!(start(Owner::Tool, "shut_down"), Level::Operator);
    assert_eq!(start(Owner::Tool, "prepare"), Level::Admin);
    // A behavior made later takes its owner's level.
    assert_eq!(start(GASBOX, "made_later"), Level::Engineer);
    assert_eq!(start(CHAMBER, "made_later"), Level::Admin);
    // Aborting, retrying, and halting are the owner's.
    for command in ["behavior.abort", "behavior.retry", "behavior.halt"] {
        assert_eq!(
            p.required_at(id(command), Place::Owner(GASBOX)),
            Level::Admin
        );
    }
    let mode = |command, owner| p.required_at(id(command), Place::Owner(owner));
    assert_eq!(mode("system.set_manual", GASBOX), Level::Service);
    assert_eq!(mode("system.set_behavior", GASBOX), Level::Engineer);
    assert_eq!(mode("system.set_manual", CHAMBER), Level::Engineer);
}

#[test]
fn lowering_a_behavior_command_needs_a_reason() {
    let (line, problem) = {
        let e =
            load_behaviors("[system.chamber]\n\"behavior.start\" = \"operator\"\n").unwrap_err();
        (e.line, e.problem)
    };
    assert_eq!(line, Some(2));
    assert!(problem.contains("lowers behavior.start"), "{problem}");
    assert!(problem.contains("from service to operator"), "{problem}");
    // Raising needs none, and saving can be raised no further.
    load_behaviors("[commands]\n\"behavior.save\" = \"admin\"\n").unwrap();
    let e = load_behaviors("[commands]\n\"behavior.save\" = \"engineer\"\n").unwrap_err();
    assert!(
        e.problem.contains("from admin to engineer"),
        "{}",
        e.problem
    );
}

#[test]
fn an_unknown_behavior_or_a_command_that_is_not_a_behaviors_is_an_error() {
    let problem = |text: &str| load_behaviors(text).unwrap_err().problem;
    let p = problem("[behavior.\"chamber.bake\"]\n\"behavior.start\" = \"admin\"\n");
    assert!(p.contains("unknown behavior \"chamber.bake\""), "{p}");
    // Written without quotes, the name arrives as `chamber`.
    let p = problem("[behavior.chamber.vent]\n\"behavior.start\" = \"admin\"\n");
    assert!(p.contains("in quotes"), "{p}");
    let p = problem("[behavior.\"chamber.vent\"]\n\"valve.open\" = \"admin\"\n");
    assert!(
        p.contains("is not a command of behavior chamber.vent"),
        "{p}"
    );
    // Aborting is its owner's, not one behavior's.
    let p = problem("[behavior.\"chamber.vent\"]\n\"behavior.abort\" = \"admin\"\n");
    assert!(
        p.contains("is not a command of behavior chamber.vent"),
        "{p}"
    );
    // A tool with no behaviors has no system commands to set.
    let e = load("[system.chamber]\n\"system.set_behavior\" = \"admin\"\n").unwrap_err();
    assert!(
        e.problem.contains("is not a command of system chamber"),
        "{}",
        e.problem
    );
}

#[test]
fn the_recipe_commands_are_set_in_commands_for_the_whole_tool() {
    let save = id("recipe.save");
    let delete = id("recipe.delete");
    let p = load("[commands]\n\"recipe.delete\" = \"admin\"\n").unwrap();
    assert_eq!(p.required_at(delete, Place::None), Level::Admin);
    assert_eq!(p.required_at(save, Place::None), Level::Process);
    let p = load("[commands]\n\"recipe.*\" = \"engineer\"\n").unwrap();
    assert_eq!(p.required_at(save, Place::None), Level::Engineer);

    // Lowered, it needs a reason as any command does.
    let (line, problem) = error("[commands]\n\"recipe.save\" = \"operator\"\n");
    assert_eq!(line, Some(2));
    assert!(
        problem.contains("lowers recipe.save from process to operator"),
        "{problem}"
    );
    let p = load(
        "[commands]\n\"recipe.save\" = { level = \"operator\", lower = \"operators keep recipes here\" }\n",
    )
    .unwrap();
    assert_eq!(p.required_at(save, Place::None), Level::Operator);
    assert_eq!(p.lowerings().len(), 1);
}

/// Goal 11 (D123): an `access.toml` that still names the old stop ids
/// stops startup and says what replaced them, wherever it names them.
#[test]
fn the_old_stop_ids_stop_loading_and_name_the_new_ones() {
    for (text, line) in [
        ("[commands]\n\"behavior.stop\" = \"admin\"\n", 2),
        ("[system.chamber]\n\"behavior.stop\" = \"engineer\"\n", 2),
        ("[commands]\n\n\"run.stop\" = \"service\"\n", 3),
    ] {
        let e = load_behaviors(text).unwrap_err();
        assert_eq!(e.line, Some(line), "{text}");
        assert!(e.to_string().starts_with("access file access.toml"), "{e}");
        let wanted = if text.contains("run.stop") {
            "\"run.stop\" is no longer a command (Goal 11): set \"run.abort\" and \"run.retry\" in \
             its place"
        } else {
            "\"behavior.stop\" is no longer a command (Goal 11): set \"behavior.abort\", \
             \"behavior.retry\", and \"behavior.halt\" in its place"
        };
        assert_eq!(e.problem, wanted);
    }
    // `*.stop` is a device's stop now: it reaches no behavior.
    let p = load_behaviors("[commands]\n\"*.stop\" = \"admin\"\n").unwrap();
    assert_eq!(
        p.required_at(id("behavior.halt"), Place::Owner(CHAMBER)),
        Level::Service
    );
    // The new ids set where stop was.
    let p = load_behaviors(
        "[system.chamber]\n\"run.abort\" = { level = \"service\" }\n\"run.retry\" = \"engineer\"\n",
    )
    .unwrap();
    assert_eq!(
        p.required_at(id("run.abort"), Place::Owner(CHAMBER)),
        Level::Service
    );
    assert_eq!(
        p.required_at(id("run.retry"), Place::Owner(CHAMBER)),
        Level::Engineer
    );
    assert_eq!(
        p.required_at(id("run.abort"), Place::Owner(GASBOX)),
        Level::Operator
    );
}
