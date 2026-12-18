//! Where the behavior files are, and loading them at startup (Goal 7,
//! D78).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use vc_api::behavior::TOOL;
use vc_config::{BehaviorSource, ResolvedBehaviors, ResolvedBus, ResolvedDevices};

use crate::{Backend, CommonArgs, Tool, config_dir};

/// Where the behavior files live on the target. Written by the station
/// account, like the password file, with the same limit on what that
/// protects (D60).
pub const TARGET_BEHAVIORS_DIR: &str = "/var/lib/vacuumcore/behaviors";

/// Where the recipe files live on the target (Goal 9, D99), written by the
/// station account as the behavior files are.
pub const TARGET_RECIPES_DIR: &str = "/var/lib/vacuumcore/recipes";

/// The recipes directory: `--recipes`, or on the real bus
/// [`TARGET_RECIPES_DIR`], or `recipes` in the per-user configuration
/// directory. It need not exist.
pub fn recipes_dir(args: &CommonArgs) -> Result<PathBuf> {
    Ok(match (&args.recipes, args.backend) {
        (Some(dir), _) => dir.clone(),
        (None, Backend::Igh) => TARGET_RECIPES_DIR.into(),
        (None, Backend::Sim) => config_dir()
            .context("no home directory for the recipe files; name one with --recipes")?
            .join("recipes"),
    })
}

/// Write `recipes` (`(name, text)`) into `dir` when it has no recipe
/// file yet, so a tool's own recipes are there to edit and run on its
/// first start. A folder with any recipe is left as it is. What was
/// written, as a note; nothing if nothing was.
pub fn seed_recipes(dir: &Path, recipes: &[(&str, &str)]) -> Result<Option<String>> {
    let any = std::fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|e| e.path().extension().is_some_and(|x| x == "json"))
    });
    if any || recipes.is_empty() {
        return Ok(None);
    }
    std::fs::create_dir_all(dir).with_context(|| format!("making {}", dir.display()))?;
    for (name, text) in recipes {
        let path = dir.join(format!("{name}.json"));
        std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    }
    let names: Vec<&str> = recipes.iter().map(|(n, _)| *n).collect();
    Ok(Some(format!(
        "wrote the demo's recipes to {}: {}",
        dir.display(),
        names.join(", ")
    )))
}

/// The recipe library: every recipe file, checked against `behaviors`.
/// An invalid recipe does not stop startup; each is named on the
/// terminal, and listed and marked on the Recipe tab.
pub fn recipes(
    args: &CommonArgs,
    behaviors: &ResolvedBehaviors,
) -> Result<vc_gateway::RecipeLibrary> {
    let library = vc_gateway::RecipeLibrary::load(recipes_dir(args)?, behaviors);
    for file in library.recipes().iter().filter(|f| !f.is_valid()) {
        eprintln!(
            "note: recipe `{}` is invalid: {}",
            file.name,
            file.problem()
        );
    }
    Ok(library)
}

/// The run screen file (Goal 10, D107): `--run-screen`, or `run.json`
/// beside the behaviors directory, so `/var/lib/vacuumcore/run.json` on
/// the real bus. It need not exist.
pub fn run_screen_path(args: &CommonArgs) -> Result<PathBuf> {
    if let Some(file) = &args.run_screen {
        return Ok(file.clone());
    }
    let dir = behaviors_dir(args)?;
    Ok(dir
        .parent()
        .map_or_else(|| PathBuf::from("run.json"), |p| p.join("run.json")))
}

/// The run screen as saved, or `built_in` until a file exists. A file
/// that is refused does not stop startup: it is named on the terminal,
/// and the Run tab says why it is empty.
pub fn run_screen(args: &CommonArgs, built_in: Option<&str>) -> Result<vc_gateway::RunScreenFile> {
    let file = vc_gateway::RunScreenFile::load(run_screen_path(args)?, built_in);
    if let Some(problem) = file.problem() {
        eprintln!(
            "note: the run screen {} is refused: {problem}",
            file.path().display()
        );
    }
    Ok(file)
}

/// The layout file (Goal 14, D155): `given` (`--layout`), or
/// `layout.json` beside the behaviors directory, so
/// `/var/lib/vacuumcore/layout.json` on the real bus. It need not exist.
pub fn layout_path(args: &CommonArgs, given: Option<&Path>) -> Result<PathBuf> {
    if let Some(file) = given {
        return Ok(file.to_path_buf());
    }
    let dir = behaviors_dir(args)?;
    Ok(dir
        .parent()
        .map_or_else(|| PathBuf::from("layout.json"), |p| p.join("layout.json")))
}

/// The layout as saved, or `built_in` (its name and text) until a file
/// exists, or a plain grid. A file with a problem stops startup, naming
/// the file and every problem; a device it leaves out is a warning.
pub fn layout(
    args: &CommonArgs,
    given: Option<&Path>,
    devices: &vc_config::ResolvedDevices,
    built_in: Option<(&str, &str)>,
) -> Result<vc_gateway::LayoutFile> {
    let file = vc_gateway::LayoutFile::load(layout_path(args, given)?, built_in, devices)?;
    for warning in &file.layout().warnings {
        eprintln!("warning: {warning}");
    }
    Ok(file)
}

/// The settings file (Goal 13, D141): `settings.json` beside the
/// behaviors directory, so `/var/lib/vacuumcore/settings.json` on the
/// real bus. It need not exist.
pub fn settings_path(args: &CommonArgs) -> Result<PathBuf> {
    let dir = behaviors_dir(args)?;
    Ok(dir.parent().map_or_else(
        || PathBuf::from("settings.json"),
        |p| p.join("settings.json"),
    ))
}

/// The systems' settings as saved, checked against `behaviors`. A value
/// out of its range, or a system or setting that is not declared, stops
/// startup with the system and the name: nothing is clamped.
pub fn settings(
    args: &CommonArgs,
    behaviors: &ResolvedBehaviors,
) -> Result<vc_gateway::SettingsFile> {
    Ok(vc_gateway::SettingsFile::load(
        settings_path(args)?,
        behaviors,
    )?)
}

/// The behaviors directory: `--behaviors`, or on the real bus
/// [`TARGET_BEHAVIORS_DIR`], or `behaviors` in the per-user configuration
/// directory. It need not exist.
pub fn behaviors_dir(args: &CommonArgs) -> Result<PathBuf> {
    Ok(match (&args.behaviors, args.backend) {
        (Some(dir), _) => dir.clone(),
        (None, Backend::Igh) => TARGET_BEHAVIORS_DIR.into(),
        (None, Backend::Sim) => config_dir()
            .context("no home directory for the behavior files; name one with --behaviors")?
            .join("behaviors"),
    })
}

/// Load and check the behaviors of `tool`. `built_in` is `(owner, text)`
/// for a tool compiled into the binary; a file in the directory replaces
/// the built-in one for its owner. A bad file is an error, which stops
/// startup like a bad device file.
pub fn load_behaviors(
    args: &CommonArgs,
    tool: &Tool,
    built_in: &[(&str, &str)],
) -> Result<ResolvedBehaviors> {
    let dir = behaviors_dir(args)?;
    let (behaviors, notes) = load_behaviors_from(&dir, &tool.devices, &tool.bus, built_in)?;
    for note in notes {
        eprintln!("note: {note}");
    }
    Ok(behaviors)
}

/// The library the gateway saves behaviors to: `behaviors` as
/// [`load_behaviors`] gave them, in the same directory.
pub fn library(
    args: &CommonArgs,
    tool: &Tool,
    behaviors: &ResolvedBehaviors,
) -> Result<vc_gateway::Library> {
    let dir = behaviors_dir(args)?;
    Ok(vc_gateway::Library::new(
        dir,
        &tool.devices,
        &tool.bus,
        behaviors,
    ))
}

/// [`load_behaviors`] from `dir`, which need not exist. Also returns a
/// note for each `*.json` file left out because this tool has no owner of
/// that name: the per-user directory is shared by every tool run on the
/// simulator, so another tool's file is not this tool's error.
pub fn load_behaviors_from(
    dir: &Path,
    devices: &ResolvedDevices,
    bus: &ResolvedBus,
    built_in: &[(&str, &str)],
) -> Result<(ResolvedBehaviors, Vec<String>)> {
    let is_owner = |name: &str| {
        name == TOOL
            || devices
                .systems
                .iter()
                .any(|s| !s.name.is_empty() && s.name == name)
    };
    // (owner, what to call the file, text)
    let mut files: Vec<(String, String, String)> = Vec::new();
    let mut notes = Vec::new();
    if dir.is_dir() {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
            .with_context(|| format!("reading {}", dir.display()))?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.extension().is_some_and(|e| e == "json") && path.is_file())
            .collect();
        paths.sort();
        for path in paths {
            let Some(owner) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_owner(owner) {
                notes.push(format!(
                    "behavior file {} left out: this tool has no system `{owner}`",
                    path.display()
                ));
                continue;
            }
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("reading {}", path.display()))?;
            files.push((owner.to_owned(), path.display().to_string(), text));
        }
    }
    for (owner, text) in built_in {
        if !files.iter().any(|(o, _, _)| o == owner) {
            let name = format!("{owner}.json (built in)");
            files.push(((*owner).to_owned(), name, (*text).to_owned()));
        }
    }
    let sources: Vec<BehaviorSource<'_>> = files
        .iter()
        .map(|(owner, file, text)| BehaviorSource { owner, file, text })
        .collect();
    Ok((vc_config::resolve_behaviors(&sources, devices, bus)?, notes))
}

#[cfg(test)]
mod tests {
    use vc_config::{Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES};

    use super::*;

    fn demo() -> (ResolvedBus, ResolvedDevices) {
        let catalogue = Catalogue::builtin().unwrap();
        let bus = vc_config::resolve("bus.toml", DEMO_BUS, &catalogue).unwrap();
        let devices = vc_config::resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
        (bus, devices)
    }

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vc-behaviors-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_built_in_files_are_used_when_the_directory_is_missing() {
        let (bus, devices) = demo();
        let missing = std::env::temp_dir().join("vc-behaviors-no-such-directory");
        let (all, notes) = load_behaviors_from(&missing, &devices, &bus, &DEMO_BEHAVIORS).unwrap();
        assert!(notes.is_empty());
        assert_eq!(all.owner("chamber").unwrap().behaviors.len(), 8);
        assert_eq!(all.owner("tool").unwrap().behaviors.len(), 3);

        assert_eq!(all.owner("loadlock").unwrap().behaviors.len(), 2);

        // With nothing built in, every owner is there with no behaviors.
        let (all, _) = load_behaviors_from(&missing, &devices, &bus, &[]).unwrap();
        assert_eq!(all.owners.len(), 3);
        assert!(all.owners.iter().all(|o| o.behaviors.is_empty()));
    }

    #[test]
    fn a_file_in_the_directory_replaces_the_built_in_one_for_its_owner() {
        let (bus, devices) = demo();
        let dir = dir("replace");
        // The demo's chamber, with a behavior more.
        let text = DEMO_BEHAVIORS[1].1.replacen(
            "\"behaviors\": [",
            "\"behaviors\": [ { \"name\": \"purge\", \"root\": { \"kind\": \"success\" } },",
            1,
        );
        std::fs::write(dir.join("chamber.json"), text).unwrap();
        std::fs::write(dir.join("notes.txt"), "not a behavior file").unwrap();
        let (all, notes) = load_behaviors_from(&dir, &devices, &bus, &DEMO_BEHAVIORS).unwrap();
        assert!(notes.is_empty());
        let names = |owner: &str| -> Vec<String> {
            let owner = all.owner(owner).unwrap();
            owner.behaviors.iter().map(|b| b.name.clone()).collect()
        };
        assert_eq!(
            names("chamber"),
            [
                "purge",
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
        assert_eq!(
            names("tool"),
            ["prepare", "shut_down", "run_recipe"],
            "still built in"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_file_is_an_error_that_names_the_file() {
        let (bus, devices) = demo();
        let dir = dir("bad");
        std::fs::write(
            dir.join("tool.json"),
            r#"{ "behaviors": [ { "name": "go", "root": { "kind": "command", "commands": [] } } ] }"#,
        )
        .unwrap();
        let error = load_behaviors_from(&dir, &devices, &bus, &DEMO_BEHAVIORS).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("tool.json"), "{message}");
        assert!(
            message.contains(
                "owner `tool`, behavior `go`, node root, key `kind`: a tool behavior cannot \
                 have a `command` node"
            ),
            "{message}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_for_another_tools_system_is_left_out_with_a_note() {
        let (bus, devices) = demo();
        let dir = dir("other");
        std::fs::write(dir.join("transfer.json"), "not even JSON").unwrap();
        let (all, notes) = load_behaviors_from(&dir, &devices, &bus, &[]).unwrap();
        assert_eq!(all.owners.len(), 3);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("transfer.json") && notes[0].contains("no system `transfer`"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_demo_recipes_go_only_into_a_folder_with_none() {
        let dir = dir("seed");
        let recipes = dir.join("recipes");
        let note = seed_recipes(&recipes, &vc_config::DEMO_RECIPES).unwrap();
        assert!(note.unwrap().contains("oxide_etch, descum"));
        assert!(recipes.join("oxide_etch.json").is_file());
        assert!(recipes.join("descum.json").is_file());
        // Changed, then started again: left as it is.
        std::fs::write(recipes.join("descum.json"), "edited").unwrap();
        std::fs::remove_file(recipes.join("oxide_etch.json")).unwrap();
        assert_eq!(
            seed_recipes(&recipes, &vc_config::DEMO_RECIPES).unwrap(),
            None
        );
        assert!(!recipes.join("oxide_etch.json").exists());
        assert_eq!(
            std::fs::read_to_string(recipes.join("descum.json")).unwrap(),
            "edited"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
