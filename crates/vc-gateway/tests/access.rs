//! `access.toml` against the demo tool: systems `chamber` and `gasbox`,
//! with valves, MFCs, a turbo pump, and an RF generator.

#![allow(clippy::unwrap_used)] // test helpers

use std::time::Duration;

use vc_api::{CommandId, DeviceId, IoDescription, Level};
use vc_config::{Catalogue, DEMO_BUS, DEMO_DEVICES, resolve, resolve_devices};
use vc_gateway::{AccessError, Policy, Tab};

fn demo() -> IoDescription {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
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
        Level::Engineer
    );
    assert_eq!(p.required(id("io.set_digital"), None), Level::Maintenance);
    assert_eq!(p.tab_level(Tab::Manual), Level::Operator);
    assert_eq!(p.group(Level::Engineer), "vc-engineer");
    assert_eq!(p.idle_logout(), Duration::from_secs(15 * 60));
    assert!(p.lowerings().is_empty());
}

#[test]
fn the_documented_example_loads() {
    let text = r#"
[groups]
viewer = "vc-viewer"
engineer = "site-engineers"

[session]
idle_logout_min = 5

[tabs]
recipe = "maintenance"

[commands]
"rf.on" = "maintenance"
"*.reset" = { level = "engineer", lower = "engineers clear faults on this tool" }

[system.gasbox]
"valve.open" = { level = "operator", lower = "operators open gas lines between lots" }

[device."gasbox.mfc_ar"]
"mfc.set_flow" = "maintenance"
"#;
    let p = load(text).unwrap();
    assert_eq!(p.group(Level::Engineer), "site-engineers");
    assert_eq!(p.idle_logout(), Duration::from_secs(5 * 60));
    assert_eq!(p.tab_level(Tab::Recipe), Level::Maintenance);
    assert_eq!(
        p.required(id("rf.on"), device("chamber.rf")),
        Level::Maintenance
    );
    assert_eq!(
        p.required(id("valve.reset"), device("chamber.v_rough")),
        Level::Engineer
    );
    assert_eq!(
        p.required(id("valve.open"), device("gasbox.v_ar")),
        Level::Operator
    );
    assert_eq!(
        p.required(id("valve.open"), device("chamber.v_rough")),
        Level::Engineer
    );
    assert_eq!(
        p.required(id("mfc.set_flow"), device("gasbox.mfc_ar")),
        Level::Maintenance
    );
    assert_eq!(
        p.required(id("mfc.set_flow"), device("gasbox.mfc_o2")),
        Level::Engineer
    );
    assert_eq!(p.required(CommandId::ALL_OFF, None), Level::Viewer);

    let lowered: Vec<_> = p
        .lowerings()
        .iter()
        .map(|l| (l.line, l.key.as_str(), l.from, l.level))
        .collect();
    assert_eq!(
        lowered,
        [
            (14, "*.reset", Level::Maintenance, Level::Engineer),
            (17, "valve.open", Level::Engineer, Level::Operator),
        ]
    );
    assert_eq!(
        p.lowerings()[1].to_string(),
        "line 17, [system.gasbox] \"valve.open\": engineer lowered to operator: \
         operators open gas lines between lots"
    );
}

#[test]
fn precedence_device_then_system_then_commands_then_default() {
    let text = r#"
[commands]
"valve.open" = "maintenance"
[system.gasbox]
"valve.open" = "admin"
[device."gasbox.v_ar"]
"valve.open" = { level = "engineer", lower = "v_ar is the purge line" }
"#;
    let p = load(text).unwrap();
    assert_eq!(
        p.required(id("valve.open"), device("gasbox.v_ar")),
        Level::Engineer
    );
    assert_eq!(
        p.required(id("valve.open"), device("gasbox.v_o2")),
        Level::Admin
    );
    assert_eq!(
        p.required(id("valve.open"), device("chamber.v_rough")),
        Level::Maintenance
    );
    assert_eq!(
        p.required(id("valve.close"), device("chamber.v_rough")),
        Level::Engineer
    );
    // The device entry lowers from the system's admin, not the default.
    assert_eq!(p.lowerings()[0].from, Level::Admin);
}

#[test]
fn within_a_scope_exact_beats_kind_beats_verb_and_kind_and_verb_take_the_higher() {
    let text = r#"
[commands]
"valve.*" = "maintenance"
"*.reset" = "admin"
"valve.close" = { level = "operator", lower = "closing is safe" }
"#;
    let p = load(text).unwrap();
    let v = device("chamber.v_rough");
    assert_eq!(p.required(id("valve.open"), v), Level::Maintenance);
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
        Level::Engineer
    );
    // Lowered from the kind entry's maintenance, which applies without it.
    assert_eq!(p.lowerings()[0].from, Level::Maintenance);
}

#[test]
fn a_lowering_without_a_reason_stops_loading_and_names_the_line() {
    let (line, problem) = error("[commands]\n\"turbo.start\" = \"operator\"\n");
    assert_eq!(line, Some(2));
    assert!(
        problem.contains("lowers turbo.start on chamber.tmp from engineer to operator"),
        "{problem}"
    );
    assert!(problem.contains("lower = \"<reason>\""), "{problem}");

    // Lower than another entry, though not lower than the default.
    let (line, problem) = error(
        "[commands]\n\"valve.*\" = \"admin\"\n\n[system.chamber]\n\"valve.open\" = \"maintenance\"\n",
    );
    assert_eq!(line, Some(5));
    assert!(problem.contains("from admin to maintenance"), "{problem}");

    let (line, problem) = error("[tabs]\nmaintenance = \"engineer\"\n");
    assert_eq!(line, Some(2));
    assert!(problem.contains("lowers it from maintenance"), "{problem}");

    let (_, problem) = error("[commands]\n\"rf.on\" = { level = \"operator\", lower = \"  \" }\n");
    assert!(problem.contains("reason is empty"), "{problem}");
}

#[test]
fn a_tab_lowered_with_a_reason_is_reported() {
    let p = load("[tabs]\nmanual = { level = \"viewer\", lower = \"viewers watch the mimic\" }\n")
        .unwrap();
    assert_eq!(p.tab_level(Tab::Manual), Level::Viewer);
    assert_eq!(p.lowerings()[0].scope, "tabs");
    assert_eq!(p.lowerings()[0].from, Level::Operator);
}

#[test]
fn raising_never_needs_a_reason() {
    let p = load(
        "[commands]\n\"*.reset\" = \"admin\"\n\"io.*\" = \"admin\"\n[tabs]\nrun = \"engineer\"\n",
    )
    .unwrap();
    assert!(p.lowerings().is_empty());
    assert_eq!(p.required(id("io.toggle"), None), Level::Admin);
    assert_eq!(p.tab_level(Tab::Run), Level::Engineer);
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
        ("[tabs]\nrecipes = \"engineer\"\n", "unknown tab `recipes`"),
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
        ("[groups]\nsuper = \"wheel\"\n", "unknown level `super`"),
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
    assert!(problem.contains("any device of system gasbox"), "{problem}");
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
        ("[groups]\nadmin = \"\"\n", "group name is empty"),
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
fn levels_come_from_the_highest_group() {
    let p = load("[groups]\nengineer = \"site-eng\"\n").unwrap();
    assert_eq!(
        p.level_of(["users", "site-eng", "vc-operator"]),
        Some(Level::Engineer)
    );
    assert_eq!(
        p.level_of(["users", "vc-engineer"]),
        None,
        "the default name is replaced"
    );
    assert_eq!(p.level_of(["vc-admin", "vc-viewer"]), Some(Level::Admin));
    assert_eq!(p.level_of(["users"]), None);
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
