//! The gateway in front of recipes (Goal 9 step 9.5, D99 to D101): the
//! recipe library and its levels, starting a behavior on a recipe, and
//! what the command log keeps.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::PathBuf;

use serde_json::Value;
use vc_api::behavior::{BehaviorAction, BehaviorId, FailReason, Mode, Owner, RunStatus};
use vc_api::local::{self, CoreEnd};
use vc_api::registry::{BEHAVIOR_START, RECIPE_DELETE, RECIPE_SAVE};
use vc_api::{
    Command, CommandResult, CycleStats, DeviceCommand, DeviceId, DeviceStatus, Level, RejectReason,
};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, DEMO_PUMPED, FileDef,
    RecipeDef, parse_behavior_file, parse_recipe, resolve, resolve_behaviors, resolve_devices,
};
use vc_gateway::{
    Denial, Edit, EditError, Gateway, Library, NO_OUTCOME_CYCLES, Policy, RECIPE_BY_NAME,
    RecipeEdit, RecipeLibrary, RecordResult, Session, Tab, file_hash,
};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

/// A recipe behavior on the demo chamber that runs on the simulator in a
/// second or two: per step a flow, a power, and a time. Behavior 0 is
/// `process`, 1 is `hold`, which takes no recipe.
const CHAMBER: &str = r#"{ "states": ["processing", "done"], "behaviors": [
  { "name": "process", "recipe": { "max_steps": 4,
      "run": [ { "name": "rf_mode", "type": "choice",
                 "options": [ { "name": "forward" }, { "name": "load" } ],
                 "default": "forward" } ],
      "step": [
        { "name": "time", "type": "time", "min": 0.1, "max": 60, "default": 1 },
        { "name": "ar_flow", "type": "float", "unit": "sccm", "min": 5, "max": 150,
          "default": 50 },
        { "name": "rf_power", "type": "float", "unit": "W", "min": 10, "max": 600,
          "default": 100 } ] },
    "root": { "kind": "sequence", "children": [
      { "kind": "set_state", "state": "processing" },
      { "kind": "selector", "children": [
        { "kind": "check", "conditions": [ { "param": "rf_mode", "is": "forward" } ] },
        { "kind": "success" } ] },
      { "kind": "steps", "children": [ { "kind": "sequence", "children": [
        { "kind": "command", "title": "Set", "timeout_ms": 10000, "commands": [
          { "device": "mfc_ar", "command": "mfc.set_flow",
            "value": { "param": "ar_flow" }, "until": "controlling" },
          { "device": "rf", "command": "rf.set_power", "value": { "param": "rf_power" } } ] },
        { "kind": "wait", "ms": { "param": "time" } } ] } ] },
      { "kind": "command", "timeout_ms": 10000, "commands": [
        { "device": "mfc_ar", "command": "mfc.set_flow", "value": 0, "until": "idle" } ] },
      { "kind": "set_state", "state": "done" } ] } },
  { "name": "hold", "root": { "kind": "wait", "ms": 600000 } },
  { "name": "brief", "root": { "kind": "wait", "ms": 200 } } ] }"#;

const ETCH: &str = r#"{ "for": "chamber.process", "title": "Etch",
  "run": { "rf_mode": "forward" },
  "steps": [
    { "name": "Strike", "time": 0.3, "ar_flow": 100, "rf_power": 50 },
    { "name": "Etch", "time": { "ask": true, "default": 0.5 }, "ar_flow": 40,
      "rf_power": 300 } ] }"#;

struct Rig {
    gateway: Gateway,
    core: CoreEnd,
    task: CyclicTask<SimBackend>,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The demo tool with [`CHAMBER`], its behaviors and recipes in
/// directories of the test's own; `before` are recipe files written there
/// before startup.
fn rig(name: &str, before: &[(&str, &str)]) -> Rig {
    rig_with(name, before, None)
}

/// [`rig`], with `tool` as the tool's behavior file.
fn rig_with(name: &str, before: &[(&str, &str)], tool: Option<&str>) -> Rig {
    rig_access(name, before, tool, "")
}

/// [`rig_with`], with `access` as `access.toml`.
fn rig_access(name: &str, before: &[(&str, &str)], tool: Option<&str>, access: &str) -> Rig {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let mut sources = vec![
        BehaviorSource {
            owner: "chamber",
            file: "chamber.json",
            text: CHAMBER,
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
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let policy = Policy::from_toml("access.toml", access, &description).unwrap();
    let (client, mut core) = local::link(description, 64);
    let mut sim = SimBackend::new(&bus, true);
    for (name, raw) in DEMO_PUMPED {
        sim.force_input(bus.signal(name).unwrap(), Some(raw));
    }
    let mut task = CyclicTask::with_behaviors(sim, &bus, &devices, &behaviors, 100.0);
    task.set_events(core.take_events().unwrap());
    let dir = std::env::temp_dir().join(format!("vc-recipes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    for (file, text) in before {
        std::fs::write(dir.join("recipes").join(format!("{file}.json")), text).unwrap();
    }
    let mut gateway = Gateway::new(client, policy, "test", 100.0);
    gateway.set_library(Library::new(
        dir.join("behaviors"),
        &devices,
        &bus,
        &behaviors,
    ));
    gateway.set_recipes(RecipeLibrary::load(dir.join("recipes"), &behaviors));
    let mut r = Rig {
        gateway,
        core,
        task,
        dir,
    };
    r.cycles(60);
    // The turbo at speed and the gate valve open, so the trips on the
    // gases and RF hold (Goal 11 step 11.4).
    for (name, command) in [
        ("chamber.tmp", DeviceCommand::Start),
        ("chamber.v_gate", DeviceCommand::Open),
    ] {
        let devices = &r.gateway.description().devices;
        let n = devices.iter().position(|d| d.name == name).unwrap();
        let device = DeviceId(u16::try_from(n).unwrap());
        r.gateway
            .submit(
                &as_level(Level::Service),
                None,
                Command::Device { device, command },
            )
            .unwrap();
    }
    r.cycles(200);
    let to_behavior = Command::System {
        system: r.system(),
        mode: Mode::Behavior,
    };
    r.gateway
        .submit(&as_level(Level::Service), None, to_behavior)
        .unwrap();
    r.cycles(1);
    r
}

fn as_level(level: Level) -> Session {
    Session::login(level)
}

fn etch() -> RecipeDef {
    parse_recipe(ETCH).unwrap()
}

fn save(name: &str, recipe: RecipeDef) -> RecipeEdit {
    RecipeEdit::Save {
        name: name.to_owned(),
        recipe: Box::new(recipe),
    }
}

impl Rig {
    fn cycles(&mut self, n: u32) {
        for _ in 0..n {
            let task = &mut self.task;
            self.core.loads(|load| task.load(load));
            self.core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        }
        self.gateway.poll();
    }

    fn system(&self) -> u16 {
        let systems = &self.gateway.description().systems;
        u16::try_from(systems.iter().position(|s| s.name == "chamber").unwrap()).unwrap()
    }

    fn chamber(&self) -> (usize, Owner) {
        let owners = &self.gateway.description().owners;
        let n = owners.iter().position(|o| o.name == "chamber").unwrap();
        (n, owners[n].owner)
    }

    fn start_recipe(&mut self, level: Level, recipe: &str) -> Result<u32, Denial> {
        let owner = self.chamber().1;
        self.gateway.start_recipe(
            &as_level(level),
            Some(Tab::Manual),
            owner,
            BehaviorId(0),
            recipe,
            &[],
        )
    }

    /// Start on `recipe` as Service and let it begin: one cycle and a
    /// poll for the table to reach the slot, which sends the start, then
    /// another for the start.
    fn go(&mut self, recipe: &str) {
        self.start_recipe(Level::Service, recipe).unwrap();
        self.cycles(1);
        self.cycles(1);
        assert_eq!(self.run(), RunStatus::Running);
    }

    fn check_start(&self, level: Level, recipe: &str) -> Result<(), Denial> {
        let owner = self.chamber().1;
        self.gateway
            .check_start_recipe(&as_level(level), owner, BehaviorId(0), recipe)
    }

    fn run(&self) -> RunStatus {
        self.gateway.snapshot().owners[self.chamber().0].run
    }

    fn finish(&mut self) -> RunStatus {
        for _ in 0..3000 {
            if self.run() != RunStatus::Running {
                break;
            }
            self.cycles(1);
        }
        self.run()
    }

    fn mfc_setpoint(&self) -> f32 {
        let description = self.gateway.description();
        let n = description
            .devices
            .iter()
            .position(|d| d.name == "chamber.mfc_ar")
            .unwrap();
        match self.gateway.snapshot().devices[n] {
            DeviceStatus::Mfc(m) => m.setpoint,
            _ => panic!("an MFC"),
        }
    }

    fn log(&self) -> Vec<Value> {
        let entries = self.gateway.entries().iter();
        entries
            .map(|e| serde_json::from_str(&e.to_json()).unwrap())
            .collect()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join("recipes").join(format!("{name}.json"))
    }
}

// The library and its levels (D101).

#[test]
fn saving_needs_process_and_writes_the_file_and_the_hash() {
    let mut r = rig("save", &[]);
    let operator = as_level(Level::Operator);
    assert_eq!(
        r.gateway.check_recipe_edit(&operator, RECIPE_SAVE),
        Err(Denial::Level(Level::Process))
    );
    let result = r.gateway.edit_recipe(&operator, None, save("etch", etch()));
    assert_eq!(
        result,
        Err(EditError::Denied(Denial::Level(Level::Process)))
    );
    assert!(!r.file("etch").exists(), "nothing was written");

    let process = as_level(Level::Process);
    assert_eq!(r.gateway.check_recipe_edit(&process, RECIPE_SAVE), Ok(()));
    r.gateway
        .edit_recipe(&process, Some(Tab::Recipe), save("etch", etch()))
        .unwrap();
    let bytes = std::fs::read(r.file("etch")).unwrap();
    assert_eq!(
        parse_recipe(&String::from_utf8_lossy(&bytes)).unwrap(),
        etch()
    );
    let listed = r.gateway.recipes().unwrap().get("etch").unwrap();
    assert!(listed.is_valid());
    assert_eq!(listed.hash, file_hash(&bytes));
    assert!(!r.dir.join("recipes/etch.json.tmp").exists());

    let log = r.log();
    let saves: Vec<_> = log
        .iter()
        .filter(|l| l["command"] == "recipe.save")
        .collect();
    assert_eq!(saves.len(), 2);
    assert_eq!(saves[0]["result"], "denied: needs process");
    assert_eq!(saves[1]["result"], "applied");
    assert_eq!(saves[1]["target"], "etch");
    assert_eq!(saves[1]["user"], "process");
    assert_eq!(saves[1]["hash"], listed.hash.as_str());
    assert_eq!(listed.hash.len(), 12);
}

#[test]
fn an_invalid_recipe_is_not_saved_and_says_why() {
    let mut r = rig("invalid-save", &[]);
    let too_much = parse_recipe(&ETCH.replace(r#""rf_power": 300"#, r#""rf_power": 800"#)).unwrap();
    let result = r
        .gateway
        .edit_recipe(&as_level(Level::Process), None, save("etch", too_much));
    let Err(EditError::Problem(text)) = result else {
        panic!("{result:?}");
    };
    assert_eq!(text, "step 2 (Etch): rf_power 800 W is above 600 W");
    assert!(!r.file("etch").exists());
    let log = r.log();
    let entry = log.iter().find(|l| l["command"] == "recipe.save").unwrap();
    assert_eq!(
        entry["result"],
        "refused: recipe invalid: step 2 (Etch): rf_power 800 W is above 600 W"
    );
    // A name that is not a file's.
    let result = r
        .gateway
        .edit_recipe(&as_level(Level::Process), None, save("Oxide Etch", etch()));
    assert!(matches!(result, Err(EditError::Problem(t)) if t.contains("lower-case")));
}

#[test]
fn rename_and_delete_and_their_levels() {
    let mut r = rig("rename", &[]);
    let process = as_level(Level::Process);
    r.gateway
        .edit_recipe(&process, None, save("etch", etch()))
        .unwrap();
    r.gateway
        .edit_recipe(&process, None, save("strike", etch()))
        .unwrap();

    let rename = |from: &str, to: &str| RecipeEdit::Rename {
        from: from.into(),
        to: to.into(),
    };
    let operator = as_level(Level::Operator);
    assert_eq!(
        r.gateway
            .edit_recipe(&operator, None, rename("etch", "etch2")),
        Err(EditError::Denied(Denial::Level(Level::Process)))
    );
    assert!(matches!(
        r.gateway.edit_recipe(&process, None, rename("etch", "strike")),
        Err(EditError::Problem(t)) if t.contains("already a recipe `strike`")
    ));
    r.gateway
        .edit_recipe(&process, None, rename("etch", "etch2"))
        .unwrap();
    assert!(!r.file("etch").exists() && r.file("etch2").exists());
    let names: Vec<_> = r
        .gateway
        .recipes()
        .unwrap()
        .recipes()
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(names, ["etch2", "strike"]);
    // The log names what it became.
    let renames: Vec<_> = r
        .log()
        .into_iter()
        .filter(|l| l["command"] == "recipe.save" && l["target"] == "etch")
        .map(|l| l["result"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        renames.last().unwrap(),
        "applied: renamed to `etch2`",
        "{renames:?}"
    );

    let delete = |name: &str| RecipeEdit::Delete { name: name.into() };
    assert_eq!(
        r.gateway.check_recipe_edit(&operator, RECIPE_DELETE),
        Err(Denial::Level(Level::Process))
    );
    assert_eq!(
        r.gateway.edit_recipe(&operator, None, delete("strike")),
        Err(EditError::Denied(Denial::Level(Level::Process)))
    );
    r.gateway
        .edit_recipe(&process, None, delete("strike"))
        .unwrap();
    assert!(!r.file("strike").exists());
    assert!(r.gateway.recipes().unwrap().get("strike").is_none());
    assert_eq!(
        r.gateway.edit_recipe(&process, None, delete("strike")),
        Err(EditError::Denied(Denial::Unknown))
    );
    let deletes: Vec<_> = r
        .log()
        .into_iter()
        .filter(|l| l["command"] == "recipe.delete")
        .map(|l| l["result"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        deletes,
        ["denied: needs process", "applied", "denied: unknown"]
    );
}

// Starting on a recipe (D99, D100).

#[test]
fn a_valid_recipe_runs_its_values_and_the_log_has_them() {
    let mut r = rig("start", &[("etch", ETCH)]);
    let hash = r
        .gateway
        .recipes()
        .unwrap()
        .get("etch")
        .unwrap()
        .hash
        .clone();
    assert_eq!(r.check_start(Level::Service, "etch"), Ok(()));
    r.go("etch");
    // Strike's flow, then Etch's.
    let mut seen = Vec::new();
    for _ in 0..3000 {
        r.cycles(1);
        let setpoint = r.mfc_setpoint();
        if seen.last() != Some(&setpoint) {
            seen.push(setpoint);
        }
        if r.run() != RunStatus::Running {
            break;
        }
    }
    assert_eq!(r.run(), RunStatus::Succeeded);
    assert_eq!(seen, [100.0, 40.0, 0.0]);
    let (n, _) = r.chamber();
    let running = r.gateway.running_recipe(n).unwrap();
    assert_eq!(
        (running.name.as_str(), running.hash.as_str()),
        ("etch", hash.as_str())
    );

    let log = r.log();
    let start = log
        .iter()
        .find(|l| l["command"] == "behavior.start" && l["result"] == "applied")
        .unwrap();
    assert_eq!(start["target"], "chamber.process");
    assert_eq!(start["recipe"], "etch");
    assert_eq!(start["hash"], hash.as_str());
    assert_eq!(start["values"]["run"]["rf_mode"], "forward");
    assert_eq!(start["values"]["steps"][0]["name"], "Strike");
    assert_eq!(start["values"]["steps"][0]["ar_flow"], 100.0);
    // The asked cell ran with its default, and the entry says so (D100).
    assert_eq!(start["values"]["steps"][1]["time"], 0.5);
    assert_eq!(
        start["asked"],
        serde_json::json!([{ "step": 2, "param": "time", "value": 0.5, "from": "default" }])
    );
    // One entry per step, with its name.
    let steps: Vec<_> = log.iter().filter(|l| l["kind"] == "step").collect();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0]["target"], "chamber.process");
    assert_eq!(
        (steps[0]["step"].clone(), steps[0]["of"].clone()),
        (1.into(), 2.into())
    );
    assert_eq!(steps[0]["name"], "Strike");
    assert_eq!(steps[1]["name"], "Etch");
    assert_eq!(steps[1]["recipe"], "etch");
}

#[test]
fn start_with_no_recipe_is_refused_with_needs_a_recipe() {
    let mut r = rig("none", &[("etch", ETCH)]);
    let command = Command::Behavior {
        owner: r.chamber().1,
        behavior: BehaviorId(0),
        action: BehaviorAction::Start,
        recipe: None,
    };
    let service = as_level(Level::Service);
    assert_eq!(
        r.gateway.check(&service, None, &command),
        Err(Denial::NeedsRecipe)
    );
    assert_eq!(
        r.gateway.submit(&service, None, command),
        Err(Denial::NeedsRecipe)
    );
    assert_eq!(Denial::NeedsRecipe.to_string(), "needs a recipe");
    let log = r.log();
    let entry = log
        .iter()
        .find(|l| l["command"] == "behavior.start")
        .unwrap();
    assert_eq!(entry["result"], "refused: needs a recipe");
    // A behavior that takes no recipe starts as ever.
    let hold = Command::Behavior {
        owner: r.chamber().1,
        behavior: BehaviorId(1),
        action: BehaviorAction::Start,
        recipe: None,
    };
    r.gateway.submit(&service, None, hold).unwrap();
    r.cycles(2);
    assert_eq!(r.run(), RunStatus::Running);
}

#[test]
fn an_invalid_or_missing_recipe_is_refused_with_why() {
    let bad = ETCH.replace(r#""rf_power": 300"#, r#""rf_power": 800"#);
    let other = ETCH.replace("chamber.process", "loadlock.pump_down");
    let mut r = rig("bad-start", &[("bad", &bad), ("other", &other)]);
    // Listed, and marked, at startup; startup went on.
    let recipes = r.gateway.recipes().unwrap();
    let listed = recipes.get("bad").unwrap();
    assert!(!listed.is_valid());
    assert_eq!(
        listed.problem(),
        "step 2 (Etch): rf_power 800 W is above 600 W"
    );
    assert!(!recipes.get("other").unwrap().is_valid());

    for name in ["bad", "other", "nothing"] {
        assert_eq!(
            r.check_start(Level::Service, name),
            Err(Denial::RecipeInvalid)
        );
        assert_eq!(
            r.start_recipe(Level::Service, name),
            Err(Denial::RecipeInvalid)
        );
    }
    r.cycles(2);
    assert_eq!(r.run(), RunStatus::Idle, "nothing ran");
    let results: Vec<String> = r
        .log()
        .into_iter()
        .filter(|l| l["command"] == "behavior.start")
        .map(|l| l["result"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        results,
        [
            "refused: recipe invalid: step 2 (Etch): rf_power 800 W is above 600 W",
            "refused: recipe invalid: `for`: there is no behavior `loadlock.pump_down` that \
             takes a recipe",
            "refused: recipe invalid: there is no recipe `nothing`",
        ]
    );
}

#[test]
fn a_recipe_changed_on_disk_is_read_again_at_the_start() {
    let mut r = rig("reread", &[("etch", ETCH)]);
    assert_eq!(r.check_start(Level::Service, "etch"), Ok(()));
    // Edited by hand after startup: the start reads the file, not the list.
    let bad = ETCH.replace(r#""rf_power": 300"#, r#""rf_power": 800"#);
    std::fs::write(r.file("etch"), bad).unwrap();
    assert_eq!(
        r.start_recipe(Level::Service, "etch"),
        Err(Denial::RecipeInvalid)
    );
    assert!(!r.gateway.recipes().unwrap().get("etch").unwrap().is_valid());
}

/// D99: a save during the run does not reach it; the next start uses the
/// new values and a different hash.
#[test]
fn a_save_during_a_run_does_not_change_it() {
    let mut r = rig("during", &[("etch", ETCH)]);
    let first = r
        .gateway
        .recipes()
        .unwrap()
        .get("etch")
        .unwrap()
        .hash
        .clone();
    r.go("etch");
    let changed = parse_recipe(&ETCH.replace(r#""ar_flow": 40"#, r#""ar_flow": 60"#)).unwrap();
    r.gateway
        .edit_recipe(&as_level(Level::Process), None, save("etch", changed))
        .unwrap();
    let second = r
        .gateway
        .recipes()
        .unwrap()
        .get("etch")
        .unwrap()
        .hash
        .clone();
    assert_ne!(first, second);
    let mut seen = Vec::new();
    for _ in 0..3000 {
        r.cycles(1);
        seen.push(r.mfc_setpoint());
        if r.run() != RunStatus::Running {
            break;
        }
    }
    assert!(seen.contains(&40.0) && !seen.contains(&60.0), "{seen:?}");
    let (n, _) = r.chamber();
    assert_eq!(r.gateway.running_recipe(n).unwrap().hash, first);

    r.go("etch");
    assert_eq!(r.finish(), RunStatus::Succeeded);
    assert_eq!(r.gateway.running_recipe(n).unwrap().hash, second);
    let hashes: Vec<_> = r
        .log()
        .into_iter()
        .filter(|l| l["command"] == "behavior.start" && l["result"] == "applied")
        .map(|l| l["hash"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(hashes, [first, second]);
}

#[test]
fn check_and_start_agree() {
    let mut r = rig("agree", &[("etch", ETCH)]);
    // Level: starting is behavior.start, at Service (D77, D101).
    for level in [Level::Viewer, Level::Operator, Level::Process] {
        assert_eq!(
            r.check_start(level, "etch"),
            Err(Denial::Level(Level::Service))
        );
        assert_eq!(
            r.start_recipe(level, "etch"),
            Err(Denial::Level(Level::Service))
        );
    }
    // Mode: the chamber in Manual.
    let manual = Command::System {
        system: r.system(),
        mode: Mode::Manual,
    };
    r.gateway
        .submit(&as_level(Level::Service), None, manual)
        .unwrap();
    r.cycles(1);
    let in_manual = r.check_start(Level::Service, "etch");
    assert!(matches!(in_manual, Err(Denial::Mode(_))), "{in_manual:?}");
    assert_eq!(
        r.start_recipe(Level::Service, "etch"),
        in_manual.map(|()| 0)
    );
    // Busy.
    let to_behavior = Command::System {
        system: r.system(),
        mode: Mode::Behavior,
    };
    r.gateway
        .submit(&as_level(Level::Service), None, to_behavior)
        .unwrap();
    r.cycles(1);
    assert_eq!(r.check_start(Level::Service, "etch"), Ok(()));
    r.go("etch");
    let busy = r.check_start(Level::Service, "etch");
    assert!(matches!(busy, Err(Denial::Refused(_))), "{busy:?}");
    assert_eq!(r.start_recipe(Level::Service, "etch").map(|_| ()), busy);
}

/// D99: a behavior saved with a narrower shape makes its recipes invalid
/// at once; they are checked again with every behavior save.
#[test]
fn a_behavior_save_checks_the_recipes_again() {
    let mut r = rig("recheck", &[("etch", ETCH)]);
    assert!(r.gateway.recipes().unwrap().get("etch").unwrap().is_valid());
    let narrower = CHAMBER.replacen(r#""min": 10, "max": 600"#, r#""min": 10, "max": 200"#, 1);
    let file: FileDef = parse_behavior_file(&narrower).unwrap();
    let process = file.behaviors[0].clone();
    r.gateway
        .edit_behavior(
            &as_level(Level::Admin),
            None,
            "chamber",
            Edit::Save {
                states: file.states,
                behavior: Box::new(process),
            },
        )
        .unwrap();
    let etch = r.gateway.recipes().unwrap().get("etch").unwrap();
    assert_eq!(
        etch.problem(),
        "step 2 (Etch): rf_power 300 W is above 200 W"
    );
    assert_eq!(
        r.start_recipe(Level::Service, "etch"),
        Err(Denial::RecipeInvalid)
    );
}

/// Two starts sent before either reached the task, as a double click does:
/// one runs, on its own table, and the other ends rejected; neither waits
/// for ever.
#[test]
fn two_starts_at_once_run_one() {
    let mut r = rig("twice", &[("etch", ETCH)]);
    let first = r.start_recipe(Level::Service, "etch").unwrap();
    let second = r.start_recipe(Level::Service, "etch").unwrap();
    for _ in 0..6 {
        r.cycles(1);
    }
    assert_eq!(r.run(), RunStatus::Running);
    let results: Vec<(u32, String)> = r
        .log()
        .into_iter()
        .filter(|l| l["command"] == "behavior.start")
        .map(|l| {
            (
                l["seq"].as_u64().unwrap() as u32,
                l["result"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(results.len(), 2, "{results:?}");
    let applied = results.iter().filter(|(_, r)| r == "applied").count();
    assert_eq!(applied, 1, "{results:?}");
    assert!(results.iter().all(|(seq, _)| [first, second].contains(seq)));
    assert!(
        results.iter().any(|(_, r)| r.starts_with("rejected:")),
        "{results:?}"
    );
    assert_eq!(r.finish(), RunStatus::Succeeded);
}

// A tool behavior that passes its recipe on (Goal 9.6).

/// Behavior 0, `run_recipe`, runs `chamber.process` and passes it the
/// recipe; behavior 1, `plain`, runs `chamber.hold`, which takes none.
const TOOL: &str = r#"{ "states": ["done"], "behaviors": [
  { "name": "run_recipe", "root": { "kind": "sequence", "children": [
    { "kind": "run", "system": "chamber", "behavior": "process" },
    { "kind": "set_state", "state": "done" } ] } },
  { "name": "plain", "root": { "kind": "run", "system": "chamber", "behavior": "hold" } },
  { "name": "brief_then_recipe", "root": { "kind": "sequence", "children": [
    { "kind": "run", "system": "chamber", "behavior": "brief" },
    { "kind": "run", "system": "chamber", "behavior": "process" } ] } } ] }"#;

impl Rig {
    fn tool(&self) -> usize {
        let owners = &self.gateway.description().owners;
        owners.iter().position(|o| o.owner == Owner::Tool).unwrap()
    }

    fn tool_run(&self) -> RunStatus {
        self.gateway.snapshot().owners[self.tool()].run
    }

    fn start_tool(&mut self, behavior: u8, recipe: &str) -> Result<u32, Denial> {
        self.gateway.start_recipe(
            &as_level(Level::Service),
            Some(Tab::Behaviors),
            Owner::Tool,
            BehaviorId(behavior),
            recipe,
            &[],
        )
    }
}

#[test]
fn a_tool_behaviors_recipe_reaches_the_system_and_the_log() {
    let mut r = rig_with("tool", &[("etch", ETCH)], Some(TOOL));
    let service = as_level(Level::Service);
    // With no recipe: refused, as a recipe behavior is.
    let bare = Command::Behavior {
        owner: Owner::Tool,
        behavior: BehaviorId(0),
        action: BehaviorAction::Start,
        recipe: None,
    };
    assert_eq!(
        r.gateway.submit(&service, None, bare),
        Err(Denial::NeedsRecipe)
    );
    assert_eq!(
        r.gateway
            .check_start_recipe(&service, Owner::Tool, BehaviorId(0), "etch"),
        Ok(())
    );

    r.start_tool(0, "etch").unwrap();
    r.cycles(1);
    r.cycles(1);
    assert_eq!(r.tool_run(), RunStatus::Running);
    let mut seen = Vec::new();
    for _ in 0..3000 {
        r.cycles(1);
        let setpoint = r.mfc_setpoint();
        if seen.last() != Some(&setpoint) {
            seen.push(setpoint);
        }
        if r.tool_run() != RunStatus::Running {
            break;
        }
    }
    assert_eq!(r.tool_run(), RunStatus::Succeeded);
    assert_eq!(r.run(), RunStatus::Succeeded);
    assert_eq!(seen, [100.0, 40.0, 0.0], "the recipe's flows, step by step");
    // The run is the tool's, and the chamber's it went to.
    for owner in [r.tool(), r.chamber().0] {
        let running = r.gateway.running_recipe(owner).unwrap();
        assert_eq!(running.name, "etch");
    }

    let log = r.log();
    let start = log
        .iter()
        .find(|l| l["command"] == "behavior.start" && l["result"] == "applied")
        .unwrap();
    assert_eq!(start["target"], "tool.run_recipe");
    assert_eq!(start["recipe"], "etch");
    assert_eq!(start["values"]["steps"][0]["ar_flow"], 100.0);
    let steps: Vec<_> = log.iter().filter(|l| l["kind"] == "step").collect();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0]["target"], "chamber.process");
    assert_eq!(steps[0]["name"], "Strike");
    assert_eq!(steps[1]["recipe"], "etch");
}

#[test]
fn a_recipe_for_a_tool_behavior_that_passes_none_is_refused() {
    let mut r = rig_with("tool-plain", &[("etch", ETCH)], Some(TOOL));
    let service = as_level(Level::Service);
    assert_eq!(
        r.gateway
            .check_start_recipe(&service, Owner::Tool, BehaviorId(1), "etch"),
        Err(Denial::RecipeInvalid)
    );
    assert_eq!(r.start_tool(1, "etch"), Err(Denial::RecipeInvalid));
    r.cycles(2);
    assert_eq!(r.tool_run(), RunStatus::Idle);
    let log = r.log();
    let entry = log
        .iter()
        .find(|l| l["command"] == "behavior.start")
        .unwrap();
    assert_eq!(entry["target"], "tool.plain");
    assert_eq!(
        entry["result"],
        "refused: recipe invalid: `etch` is for chamber.process"
    );
    // Started without one, it runs as ever.
    let plain = Command::Behavior {
        owner: Owner::Tool,
        behavior: BehaviorId(1),
        action: BehaviorAction::Start,
        recipe: None,
    };
    r.gateway.submit(&service, None, plain).unwrap();
    r.cycles(2);
    assert_eq!(r.tool_run(), RunStatus::Running);
}

#[test]
fn a_behavior_saved_during_a_tools_run_is_not_run_on_the_table_made_before() {
    let mut r = rig_with("tool-saved", &[("etch", ETCH)], Some(TOOL));
    r.start_tool(2, "etch").unwrap();
    r.cycles(1);
    r.cycles(1);
    assert_eq!(r.tool_run(), RunStatus::Running);
    // The chamber runs `brief`, so `process` is not running and its save
    // is let through: Ar flow is narrowed to 60 sccm, the shape's size
    // unchanged. The table already in the slot gives it 100.
    let mut file = r
        .gateway
        .library()
        .unwrap()
        .behaviors()
        .owner("chamber")
        .unwrap()
        .file();
    let process = file
        .behaviors
        .iter_mut()
        .find(|b| b.name == "process")
        .unwrap();
    let shape = process.recipe.as_mut().unwrap();
    shape
        .step
        .iter_mut()
        .find(|p| p.name == "ar_flow")
        .unwrap()
        .max = Some(60.0);
    let edit = Edit::Save {
        states: file.states.clone(),
        behavior: Box::new(process.clone()),
    };
    r.gateway
        .edit_behavior(&as_level(Level::Admin), None, "chamber", edit)
        .unwrap();

    let mut seen = Vec::new();
    for _ in 0..3000 {
        r.cycles(1);
        seen.push(r.mfc_setpoint());
        if r.tool_run() != RunStatus::Running {
            break;
        }
    }
    // The `run` node is refused: the table is of the behavior as it was.
    assert_eq!(r.tool_run(), RunStatus::Failed);
    assert!(!seen.contains(&100.0), "the old table's flow was never set");
    let failure = r.gateway.snapshot().owners[r.tool()].failure.unwrap();
    assert!(matches!(
        failure.reason,
        FailReason::NotStarted {
            reason: RejectReason::RecipeNotLoaded,
            ..
        }
    ));
    // And the recipe, now above the new limit, cannot be started again.
    assert_eq!(r.start_tool(2, "etch"), Err(Denial::RecipeInvalid));
}

#[test]
fn a_start_waiting_for_its_table_is_answered_however_late_the_poll() {
    let mut r = rig("late-poll", &[("etch", ETCH)]);
    r.start_recipe(Level::Service, "etch").unwrap();
    // The task runs on with no poll for longer than a request waits for
    // its outcome: the table reaches the slot, but the start is not on
    // the queue until the next poll.
    r.cycles(u32::try_from(NO_OUTCOME_CYCLES).unwrap() + 50);
    r.cycles(1);
    assert_eq!(r.run(), RunStatus::Running);
    let start = r
        .gateway
        .records()
        .iter()
        .rev()
        .find(|x| x.command == Some(BEHAVIOR_START))
        .unwrap();
    assert!(
        matches!(start.result, RecordResult::Done(o) if o.result == CommandResult::Applied),
        "{:?}",
        start.result
    );
    // What the run uses is known, for its steps' entries.
    let running = r.gateway.running_recipe(r.chamber().0).unwrap();
    assert_eq!(running.name, "etch");
    assert_eq!(r.finish(), RunStatus::Succeeded);
    let log = r.log();
    let starts: Vec<_> = log
        .iter()
        .filter(|l| l["command"] == "behavior.start")
        .collect();
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0]["result"], "applied");
    let steps: Vec<_> = log.iter().filter(|l| l["kind"] == "step").collect();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0]["recipe"], "etch");
    assert_eq!(steps[0]["name"], "Strike");
}

/// F033: a start on a recipe whose behavior is saved again while the start waits
/// here for its table: what runs is not the new one.
#[test]
fn a_start_waiting_for_its_table_is_refused_when_its_behavior_is_saved_again() {
    let mut r = rig("save-waiting", &[("etch", ETCH)]);
    let seq = r.start_recipe(Level::Service, "etch").unwrap();
    let mut file = parse_behavior_file(CHAMBER).unwrap();
    let mut process = file.behaviors.remove(0);
    process.recipe.as_mut().unwrap().max_steps = Some(3);
    let edit = Edit::Save {
        states: file.states,
        behavior: Box::new(process),
    };
    let saved = r
        .gateway
        .edit_behavior(&as_level(Level::Admin), None, "chamber", edit);
    assert_eq!(saved, Ok(()));
    for _ in 0..20 {
        r.cycles(1);
        assert_eq!(r.run(), RunStatus::Idle);
    }
    let record = r.gateway.records().iter().find(|r| r.seq == seq).unwrap();
    let RecordResult::Done(outcome) = record.result else {
        panic!("{:?}", record.result);
    };
    assert_eq!(
        outcome.result,
        CommandResult::Rejected(RejectReason::BehaviorChanged)
    );
    r.go("etch");
}

/// D241: All off while a start waits in the gateway for its recipe's table. The
/// start is not on the queue, so the gateway refuses it, and nothing starts when
/// the table is in.
#[test]
fn all_off_drops_a_start_that_waits_for_its_table() {
    let mut r = rig("all-off-waiting", &[("etch", ETCH)]);
    let seq = r.start_recipe(Level::Service, "etch").unwrap();
    r.gateway
        .submit(&Session::nobody(), None, Command::AllOff)
        .unwrap();
    for _ in 0..20 {
        r.cycles(1);
        assert_eq!(r.run(), RunStatus::Idle);
    }
    let record = r.gateway.records().iter().find(|r| r.seq == seq).unwrap();
    let RecordResult::Done(outcome) = record.result else {
        panic!("{:?}", record.result);
    };
    assert_eq!(
        outcome.result,
        CommandResult::Rejected(RejectReason::OverriddenByAllOff)
    );
    // The system is in Manual after it; back in Behavior, a new start runs.
    let command = Command::System {
        system: r.system(),
        mode: Mode::Behavior,
    };
    r.gateway
        .submit(&as_level(Level::Service), None, command)
        .unwrap();
    r.cycles(1);
    r.go("etch");
}

#[test]
fn a_rename_refused_for_the_delete_level_is_recorded_as_a_delete() {
    let access = "[commands]\n\"recipe.delete\" = \"admin\"\n";
    let mut r = rig_access("rename-level", &[("etch", ETCH)], None, access);
    let process = as_level(Level::Process);
    let rename = RecipeEdit::Rename {
        from: "etch".into(),
        to: "etch2".into(),
    };
    assert_eq!(
        r.gateway.edit_recipe(&process, None, rename),
        Err(EditError::Denied(Denial::Level(Level::Admin)))
    );
    assert!(r.file("etch").exists());
    let log = r.log();
    let entry = log.iter().rfind(|l| l["target"] == "etch").unwrap();
    assert_eq!(entry["command"], "recipe.delete");
    assert_eq!(entry["result"], "denied: needs admin");
}

#[test]
fn a_start_sent_with_a_tables_key_is_refused() {
    let mut r = rig("keyed", &[("etch", ETCH)]);
    // A run puts the table in the slot, and it stays there after.
    r.go("etch");
    assert_eq!(r.finish(), RunStatus::Succeeded);
    let service = as_level(Level::Service);
    let owner = r.chamber().1;
    let key = r.gateway.snapshot().owners[r.chamber().0].recipe.unwrap();
    let keyed = Command::Behavior {
        owner,
        behavior: BehaviorId(0),
        action: BehaviorAction::Start,
        recipe: Some(key),
    };
    let refused = Denial::Refused(RECIPE_BY_NAME);
    assert_eq!(r.gateway.check(&service, None, &keyed), Err(refused));
    assert_eq!(r.gateway.submit(&service, None, keyed), Err(refused));
    r.cycles(2);
    assert_eq!(r.run(), RunStatus::Succeeded, "not run again");
    let log = r.log();
    let entry = log
        .iter()
        .rfind(|l| l["command"] == "behavior.start")
        .unwrap();
    assert_eq!(entry["result"], "refused: start a recipe by its name");
    // By its name, it runs.
    r.go("etch");
}
