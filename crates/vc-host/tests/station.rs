//! Station data per tool on the simulator (Goal 15 step 15.7, D158): what
//! the gateway saves for a tool lands in that tool's own folders, and a
//! second tool with a system of the same name reads none of it.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::{Path, PathBuf};

use vc_api::Level;
use vc_api::local;
use vc_config::parse_recipe;
use vc_gateway::{Edit, Gateway, Policy, RecipeEdit, Session};
use vc_host::{CommonArgs, Homes, Locations, Start, choose_tool};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-station-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Start `list` as the operator would, on a station whose per-user
/// folders are under `base`: its locations and a gateway with every
/// library, as `vc-operator`'s `main` sets them.
fn start(base: &Path, list: &[&str]) -> (Locations, Gateway) {
    let args = CommonArgs::parse(list.iter().map(|s| s.to_string()), &[], "usage").unwrap();
    let chosen = choose_tool(&args, true).unwrap();
    let start = Start {
        tool: chosen.as_ref(),
        ..Start::default()
    };
    let homes = Homes {
        config: Some(base.join("config")),
        data: Some(base.join("data")),
        target_access: false,
    };
    let locations = Locations::resolve(&args, &start, &homes).unwrap();
    let tool = vc_host::load_tool(&locations).unwrap();
    let behaviors = vc_host::load_behaviors(&locations, &tool).unwrap();
    let description = vc_io::describe_tool(&tool.bus, &tool.devices, &behaviors);
    let (client, _core) = local::link(description, 64);
    let mut gateway = Gateway::new(client, Policy::defaults(), "test", 100.0);
    gateway.set_library(vc_host::library(&locations, &tool, &behaviors).unwrap());
    gateway.set_settings(vc_host::settings(&locations, &behaviors).unwrap());
    vc_host::seed_tool_recipes(&locations).unwrap();
    gateway.set_recipes(vc_host::recipes(&locations, &behaviors).unwrap());
    gateway.set_run_screen(vc_host::run_screen(&locations).unwrap());
    gateway.set_layout(vc_host::layout(&locations, &tool.devices).unwrap());
    (locations, gateway)
}

/// Save the first behavior of `owner` again, as it is.
fn save_behavior(gateway: &mut Gateway, owner: &str) {
    let library = gateway.library().unwrap();
    let resolved = library.behaviors().owner(owner).unwrap();
    let file = resolved.file().clone();
    let behavior = file.behaviors[0].clone();
    let edit = Edit::Save {
        states: file.states.clone(),
        behavior: Box::new(behavior),
    };
    gateway
        .edit_behavior(&Session::login(Level::Admin), None, owner, edit)
        .unwrap();
}

#[test]
fn what_one_tool_saves_is_its_own() {
    let base = temp("two-tools");
    let config = base.join("config");
    let rie_dir = config.join("tools/rie");

    // The demo tool: a behavior, a recipe, the run screen, and settings.
    let (rie, mut gateway) = start(&base, &[]);
    assert_eq!(rie.station.as_deref(), Some(rie_dir.as_path()));
    save_behavior(&mut gateway, "chamber");
    assert!(rie_dir.join("behaviors/chamber.json").is_file());

    let text = std::fs::read_to_string(rie.recipes_dir().join("descum.json")).unwrap();
    let edit = RecipeEdit::Save {
        name: "descum_copy".to_owned(),
        recipe: Box::new(parse_recipe(&text).unwrap()),
    };
    gateway
        .edit_recipe(&Session::login(Level::Process), None, edit)
        .unwrap();
    assert!(rie_dir.join("recipes/descum_copy.json").is_file());

    let screen = gateway.run_screen().unwrap().screen().unwrap().clone();
    gateway
        .save_run_screen(&Session::login(Level::Admin), None, screen)
        .unwrap();
    assert!(rie_dir.join("run.json").is_file());

    let count = gateway
        .library()
        .unwrap()
        .behaviors()
        .owner("chamber")
        .unwrap()
        .file()
        .settings
        .len();
    gateway
        .save_settings(
            &Session::login(Level::Admin),
            None,
            "chamber",
            &vec![None; count],
        )
        .unwrap();
    assert!(rie_dir.join("settings.json").is_file());
    // Nothing was written where 0.13 kept station data.
    for old in ["behaviors", "recipes", "run.json", "settings.json"] {
        assert!(!config.join(old).exists(), "{old}");
    }
    drop(gateway);

    // The other tool, with a `chamber` of its own, reads none of it.
    let (two, gateway) = start(&base, &["--tool", "test-two-systems"]);
    let two_dir = config.join("tools/test-two-systems");
    assert_eq!(two.behaviors_dir(), two_dir.join("behaviors"));
    let chamber = gateway
        .library()
        .unwrap()
        .behaviors()
        .owner("chamber")
        .unwrap()
        .file()
        .behaviors
        .len();
    let built_in = vc_config::parse_behavior_file(vc_config::TWO_SYSTEM_BEHAVIORS[1].1)
        .unwrap()
        .behaviors
        .len();
    assert_eq!(chamber, built_in, "its own chamber, not the demo's");
    assert!(gateway.recipes().unwrap().get("descum_copy").is_none());
    drop(gateway);

    // And the demo tool still has what it saved.
    let (_, gateway) = start(&base, &[]);
    assert!(gateway.recipes().unwrap().get("descum_copy").is_some());
    assert!(rie_dir.join("behaviors/chamber.json").is_file());
    let _ = std::fs::remove_dir_all(&base);
}
