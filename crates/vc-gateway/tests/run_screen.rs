//! The gateway in front of the run screen (Goal 10 step 10.4, D107 to
//! D111), on the demo tool with its own behaviors, recipes, and screen:
//! `run.start` on and off the screen and at each level, a recipe button's
//! recipe, a system behavior in Manual, `run.stop`, `run_screen.save` and
//! its checks, asked values, and `run.start` set per behavior.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::PathBuf;

use serde_json::Value;
use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, RunStatus};
use vc_api::local::{self, CoreEnd};
use vc_api::{Command, CycleStats, Level};
use vc_config::{
    Asked, BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, DEMO_RECIPES,
    DEMO_RUN_SCREEN, ObjectKind, RecipeCell, RunScreen, parse_behavior_file, parse_run_screen,
    resolve, resolve_behaviors, resolve_devices,
};
use vc_gateway::{
    Denial, Edit, EditError, Gateway, Library, NOT_HELD, NOT_INTERRUPTIBLE, NOT_ON_RUN_SCREEN,
    NOT_RUNNING, Policy, RecipeLibrary, RecordResult, RunScreenFile, Session, Tab,
};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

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

/// The demo tool, its recipes and its built-in run screen in a directory
/// of the test's own, with `access` as `access.toml`, and both systems
/// in Behavior.
fn rig(name: &str, access: &str) -> Rig {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let sources: Vec<BehaviorSource> = DEMO_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: "demo.json",
            text,
        })
        .collect();
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let policy = Policy::from_toml("access.toml", access, &description).unwrap();
    let (client, mut core) = local::link(description, 64);
    let mut task = CyclicTask::with_behaviors(
        SimBackend::new(&bus, true),
        &bus,
        &devices,
        &behaviors,
        100.0,
    );
    task.set_events(core.take_events().unwrap());
    let dir = std::env::temp_dir().join(format!("vc-run-screen-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    for (file, text) in DEMO_RECIPES {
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
    gateway.set_run_screen(RunScreenFile::load(
        dir.join("run.json"),
        Some(DEMO_RUN_SCREEN),
    ));
    let mut r = Rig {
        gateway,
        core,
        task,
        dir,
    };
    r.cycles(60);
    r.mode("chamber", Mode::Behavior);
    r.mode("loadlock", Mode::Behavior);
    r
}

fn as_level(level: Level) -> Session {
    Session::login(level)
}

/// The Etch step's time, given.
fn etch_time(seconds: f64) -> Asked {
    Asked {
        step: Some(2),
        param: "time".into(),
        value: RecipeCell::Number(seconds),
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

    /// `n` cycles, each with a poll: a recipe's table reaches its slot
    /// and then the start is sent, a poll apart.
    fn polls(&mut self, n: u32) {
        for _ in 0..n {
            self.cycles(1);
        }
    }

    fn mode(&mut self, system: &str, mode: Mode) {
        let systems = &self.gateway.description().systems;
        let system = u16::try_from(systems.iter().position(|s| s.name == system).unwrap()).unwrap();
        self.gateway
            .submit(
                &as_level(Level::Service),
                None,
                Command::System { system, mode },
            )
            .unwrap();
        self.cycles(1);
    }

    /// The owner and behavior `owner.behavior`.
    fn behavior(&self, name: &str) -> (Owner, BehaviorId) {
        let (owner, behavior) = name.split_once('.').unwrap();
        let owners = &self.gateway.description().owners;
        let o = owners.iter().find(|o| o.name == owner).unwrap();
        let b = o.behaviors.iter().position(|b| b.name == behavior).unwrap();
        (o.owner, BehaviorId(u8::try_from(b).unwrap()))
    }

    fn check(&self, level: Level, name: &str, recipe: Option<&str>) -> Result<(), Denial> {
        let (owner, behavior) = self.behavior(name);
        self.gateway
            .check_run_start(&as_level(level), owner, behavior, recipe)
    }

    fn start(
        &mut self,
        level: Level,
        name: &str,
        recipe: Option<&str>,
        given: &[Asked],
    ) -> Result<u32, Denial> {
        let (owner, behavior) = self.behavior(name);
        self.gateway.run_start(
            &as_level(level),
            Some(Tab::Run),
            owner,
            behavior,
            recipe,
            given,
        )
    }

    /// Start as `start` does, after checking that `check` agrees.
    fn start_checked(
        &mut self,
        level: Level,
        name: &str,
        recipe: Option<&str>,
        given: &[Asked],
    ) -> Result<u32, Denial> {
        let checked = self.check(level, name, recipe);
        let started = self.start(level, name, recipe, given);
        if given.is_empty() {
            assert_eq!(checked, started.map(|_| ()), "check and start agree");
        }
        started
    }

    /// The Run tab's Abort or Retry of `name`.
    fn act(&mut self, level: Level, name: &str, action: BehaviorAction) -> Result<u32, Denial> {
        let (owner, behavior) = self.behavior(name);
        let check = self
            .gateway
            .check_run_act(&as_level(level), owner, behavior, action);
        let sent = self
            .gateway
            .run_act(&as_level(level), Some(Tab::Run), owner, behavior, action);
        assert_eq!(check, sent.map(|_| ()), "check and send agree");
        sent
    }

    fn stop(&mut self, level: Level, name: &str) -> Result<u32, Denial> {
        self.act(level, name, BehaviorAction::Abort)
    }

    fn run(&self, owner: &str) -> RunStatus {
        let owners = &self.gateway.description().owners;
        let n = owners.iter().position(|o| o.name == owner).unwrap();
        self.gateway.snapshot().owners[n].run
    }

    fn log(&self) -> Vec<Value> {
        let entries = self.gateway.entries().iter();
        entries
            .map(|e| serde_json::from_str(&e.to_json()).unwrap())
            .collect()
    }

    fn screen(&self) -> RunScreen {
        self.gateway.run_screen().unwrap().screen().unwrap().clone()
    }

    fn save(&mut self, level: Level, screen: RunScreen) -> Result<(), EditError> {
        self.gateway
            .save_run_screen(&as_level(level), Some(Tab::Run), screen)
    }
}

#[test]
fn the_demo_screen_matches_the_demo_tool() {
    let r = rig("demo", "");
    let screen = r.screen();
    assert_eq!(r.gateway.run_screen_marks(&screen), vec![]);
    assert_eq!(r.gateway.run_screen_problems(&screen), vec![]);
}

#[test]
fn operator_starts_from_the_run_screen_and_not_from_the_behaviors_tab() {
    let mut r = rig("operator", "");
    r.start_checked(Level::Operator, "tool.prepare", None, &[])
        .unwrap();
    r.cycles(2);
    assert_eq!(r.run("tool"), RunStatus::Running);
    let log = r.log();
    let start = log
        .iter()
        .find(|l| l["command"] == "run.start" && l["result"] == "applied")
        .unwrap();
    assert_eq!(start["target"], "tool.prepare");
    assert_eq!(start["tab"], "run");
    // The same start as behavior.start needs Service, as before (D109).
    let (owner, behavior) = r.behavior("tool.shut_down");
    let start = Command::Behavior {
        owner,
        behavior,
        action: BehaviorAction::Start,
        recipe: None,
    };
    assert_eq!(
        r.gateway
            .submit(&as_level(Level::Operator), Some(Tab::Behaviors), start),
        Err(Denial::Level(Level::Service))
    );
}

#[test]
fn what_is_not_on_the_screen_cannot_be_started_or_stopped_from_it() {
    let mut r = rig("off-screen", "");
    for level in [Level::Operator, Level::Admin] {
        assert_eq!(
            r.start_checked(level, "chamber.vent", None, &[]),
            Err(Denial::Refused(NOT_ON_RUN_SCREEN)),
            "{level:?}"
        );
    }
    // A recipe behavior has no plain button on the demo screen.
    assert_eq!(
        r.start_checked(Level::Operator, "tool.run_recipe", None, &[]),
        Err(Denial::Refused(NOT_ON_RUN_SCREEN))
    );
    assert_eq!(
        r.start_checked(Level::Operator, "chamber.process", Some("descum"), &[]),
        Err(Denial::Refused(NOT_ON_RUN_SCREEN))
    );
    // As Viewer the level is said first.
    assert_eq!(
        r.start_checked(Level::Viewer, "tool.prepare", None, &[]),
        Err(Denial::Level(Level::Operator))
    );
    assert_eq!(
        r.start_checked(Level::Viewer, "chamber.vent", None, &[]),
        Err(Denial::Level(Level::Operator))
    );
    r.cycles(2);
    assert_eq!(r.run("chamber"), RunStatus::Idle, "nothing ran");
    let refused = r
        .log()
        .into_iter()
        .filter(|l| l["command"] == "run.start")
        .filter(|l| l["result"] == "refused: not on the run screen")
        .count();
    assert_eq!(refused, 4);
}

#[test]
fn a_recipe_button_opens_its_recipe_and_a_selector_every_recipe() {
    let mut r = rig("recipes", "");
    let op = Level::Operator;
    r.check(op, "tool.run_recipe", Some("descum")).unwrap();
    r.check(op, "tool.run_recipe", Some("oxide_etch")).unwrap();
    // Without the selector, only the recipe button's recipe is open.
    let mut screen = r.screen();
    screen
        .objects
        .retain(|o| !matches!(o.kind, ObjectKind::RecipeSelect { .. }));
    r.save(Level::Admin, screen).unwrap();
    r.check(op, "tool.run_recipe", Some("descum")).unwrap();
    assert_eq!(
        r.start_checked(op, "tool.run_recipe", Some("oxide_etch"), &[]),
        Err(Denial::Refused(NOT_ON_RUN_SCREEN))
    );
    r.start_checked(op, "tool.run_recipe", Some("descum"), &[])
        .unwrap();
    r.polls(4);
    assert_eq!(r.run("tool"), RunStatus::Running);
    let log = r.log();
    let start = log
        .iter()
        .find(|l| l["command"] == "run.start" && l["result"] == "applied")
        .unwrap();
    assert_eq!(start["target"], "tool.run_recipe");
    assert_eq!(start["recipe"], "descum");
    assert!(start["hash"].as_str().is_some_and(|h| !h.is_empty()));
    assert!(start["values"]["steps"].is_array());
}

#[test]
fn a_system_behavior_needs_its_system_in_behavior() {
    let mut r = rig("mode", "");
    r.mode("loadlock", Mode::Manual);
    let refused = r.start_checked(Level::Operator, "loadlock.pump_down", None, &[]);
    assert!(
        matches!(refused, Err(Denial::Mode(text)) if text.ends_with("is in Manual")),
        "{refused:?}"
    );
    r.mode("loadlock", Mode::Behavior);
    r.start_checked(Level::Operator, "loadlock.pump_down", None, &[])
        .unwrap();
    r.cycles(2);
    assert_eq!(r.run("loadlock"), RunStatus::Running);
}

#[test]
fn run_abort_aborts_the_running_behavior_on_the_screen() {
    let mut r = rig("stop", "");
    assert_eq!(
        r.stop(Level::Operator, "tool.prepare"),
        Err(Denial::Refused(NOT_RUNNING))
    );
    r.start(Level::Operator, "tool.prepare", None, &[]).unwrap();
    r.cycles(2);
    assert_eq!(r.run("tool"), RunStatus::Running);
    // Another behavior's button is no Abort for this one.
    assert_eq!(
        r.stop(Level::Operator, "tool.shut_down"),
        Err(Denial::Refused(NOT_RUNNING))
    );
    assert_eq!(
        r.stop(Level::Viewer, "tool.prepare"),
        Err(Denial::Level(Level::Operator))
    );
    // The demo's pump down cannot be interrupted (Goal 11, step 11.11),
    // so neither can the tool while it runs it.
    assert_eq!(
        r.stop(Level::Operator, "tool.prepare"),
        Err(Denial::Refused(NOT_INTERRUPTIBLE))
    );
    let (owner, behavior) = r.behavior("tool.prepare");
    let halt = Command::Behavior {
        owner,
        behavior,
        action: BehaviorAction::Halt,
        recipe: None,
    };
    r.gateway
        .submit(&as_level(Level::Service), None, halt)
        .unwrap();
    r.cycles(2);
    assert_eq!(r.run("tool"), RunStatus::Halted);
    // Shut down can be aborted: the tool waits for the chamber's
    // behavior, then ends Aborted.
    r.start(Level::Operator, "tool.shut_down", None, &[])
        .unwrap();
    r.cycles(2);
    assert_eq!(r.run("tool"), RunStatus::Running);
    r.stop(Level::Operator, "tool.shut_down").unwrap();
    for _ in 0..50 {
        if r.run("tool") == RunStatus::Aborted {
            break;
        }
        r.cycles(1);
    }
    assert_eq!(r.run("tool"), RunStatus::Aborted);
    assert_eq!(
        r.stop(Level::Operator, "tool.shut_down"),
        Err(Denial::Refused(NOT_RUNNING))
    );
    let log = r.log();
    assert!(
        log.iter()
            .any(|l| l["command"] == "run.abort" && l["result"] == "applied"),
        "{log:?}"
    );
}

#[test]
fn an_abort_of_a_behavior_off_the_screen_is_refused() {
    let mut r = rig("stop-off", "");
    let (owner, behavior) = r.behavior("chamber.vent");
    r.gateway
        .submit(
            &as_level(Level::Service),
            None,
            Command::Behavior {
                owner,
                behavior,
                action: BehaviorAction::Start,
                recipe: None,
            },
        )
        .unwrap();
    r.cycles(2);
    assert_eq!(r.run("chamber"), RunStatus::Running);
    assert_eq!(
        r.stop(Level::Operator, "chamber.vent"),
        Err(Denial::Refused(NOT_ON_RUN_SCREEN))
    );
}

#[test]
fn run_start_is_set_per_behavior_in_the_access_file() {
    let r = rig(
        "access",
        "[behavior.\"tool.shut_down\"]\n\"run.start\" = \"service\"\n",
    );
    assert_eq!(
        r.check(Level::Operator, "tool.shut_down", None),
        Err(Denial::Level(Level::Service))
    );
    r.check(Level::Service, "tool.shut_down", None).unwrap();
    r.check(Level::Operator, "tool.prepare", None).unwrap();
}

#[test]
fn run_start_can_be_raised_as_a_whole() {
    let r = rig("access-all", "[commands]\n\"run.start\" = \"process\"\n");
    assert_eq!(
        r.check(Level::Operator, "tool.prepare", None),
        Err(Denial::Level(Level::Process))
    );
    r.check(Level::Process, "tool.prepare", None).unwrap();
}

#[test]
fn the_screen_is_saved_at_admin_and_read_back() {
    let mut r = rig("save", "");
    let mut screen = r.screen();
    screen.objects[0].at = [2, 20];
    assert_eq!(
        r.save(Level::Process, screen.clone()),
        Err(EditError::Denied(Denial::Level(Level::Admin)))
    );
    assert_eq!(
        r.gateway.check_run_screen_save(&as_level(Level::Process)),
        Err(Denial::Level(Level::Admin))
    );
    r.gateway
        .check_run_screen_save(&as_level(Level::Admin))
        .unwrap();
    r.save(Level::Admin, screen.clone()).unwrap();
    assert_eq!(r.screen(), screen);
    let path = r.dir.join("run.json");
    let again = RunScreenFile::load(&path, Some(DEMO_RUN_SCREEN));
    assert_eq!(again.screen(), Some(&screen), "the file, not the built-in");
    assert_eq!(
        parse_run_screen(&std::fs::read_to_string(&path).unwrap()).unwrap(),
        screen
    );
    let log = r.log();
    let saves: Vec<_> = log
        .iter()
        .filter(|l| l["command"] == "run_screen.save")
        .map(|l| l["result"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(saves, ["denied: needs admin", "applied"]);
}

#[test]
fn a_save_is_refused_for_what_the_file_refuses() {
    let mut r = rig("save-refused", "");
    // Shut down onto Prepare.
    let mut screen = r.screen();
    screen.objects[1].at = screen.objects[0].at;
    let refused = r.save(Level::Admin, screen.clone());
    assert_eq!(
        refused,
        Err(EditError::Problem(
            "object 2 (button): overlaps object 1 (button)".into()
        ))
    );
    assert_eq!(r.gateway.run_screen_problems(&screen).len(), 1);
    // A plain button on a recipe behavior.
    let mut screen = r.screen();
    if let ObjectKind::Button(b) = &mut screen.objects[0].kind {
        b.behavior = "tool.run_recipe".into();
    }
    let Err(EditError::Problem(text)) = r.save(Level::Admin, screen) else {
        panic!("refused");
    };
    assert_eq!(
        text,
        "object 1 (button): `tool.run_recipe` runs a recipe; use a recipe button or a recipe selector"
    );
    assert_eq!(r.screen(), parse_run_screen(DEMO_RUN_SCREEN).unwrap());
    assert!(!r.dir.join("run.json").exists(), "nothing written");
}

#[test]
fn a_screen_whose_names_have_gone_is_marked_and_still_saved() {
    let mut r = rig("marked", "");
    std::fs::remove_file(r.dir.join("recipes").join("descum.json")).unwrap();
    let recipes = RecipeLibrary::load(
        r.dir.join("recipes"),
        r.gateway.library().unwrap().behaviors(),
    );
    r.gateway.set_recipes(recipes);
    let mut screen = r.screen();
    if let ObjectKind::Variables { rows } = &mut screen.objects[5].kind {
        rows[0].readback = Some("chamber.tmp.speed".into());
    }
    let marks = r.gateway.run_screen_marks(&screen);
    let marks: Vec<(usize, &str)> = marks.iter().map(|m| (m.object, m.text.as_str())).collect();
    assert_eq!(
        marks,
        [
            (3, "there is no recipe `descum`"),
            (
                5,
                "row 1 (Chamber pressure): there is no reading `chamber.tmp.speed`"
            ),
        ]
    );
    // Marks do not refuse a save: they can change under a saved screen.
    r.save(Level::Admin, screen).unwrap();
    assert_eq!(
        r.start_checked(Level::Operator, "tool.run_recipe", Some("descum"), &[]),
        Err(Denial::RecipeInvalid)
    );
    // The rest of the screen works.
    r.check(Level::Operator, "tool.prepare", None).unwrap();
}

#[test]
fn asked_values_are_checked_again_with_the_start_and_logged_with_where_they_came_from() {
    let mut r = rig("asked", "");
    let op = Level::Operator;
    // Out of range: refused, with the reason.
    assert_eq!(
        r.gateway.check_asked("oxide_etch", &[etch_time(4000.0)]),
        Err(vec![vc_config::RecipeProblem {
            step: Some((2, "Etch".into())),
            param: Some("time".into()),
            text: "4000 s is above 3600 s".into(),
        }])
    );
    assert_eq!(
        r.start(
            op,
            "tool.run_recipe",
            Some("oxide_etch"),
            &[etch_time(4000.0)]
        ),
        Err(Denial::AskedInvalid)
    );
    let refused = r.gateway.records().back().unwrap().clone();
    assert_eq!(refused.result, RecordResult::Denied(Denial::AskedInvalid));
    assert_eq!(
        refused.detail.as_deref(),
        Some("step 2 (Etch): time 4000 s is above 3600 s")
    );
    // A cell that is not asked cannot be given.
    let strike = Asked {
        step: Some(1),
        ..etch_time(10.0)
    };
    assert_eq!(
        r.start(op, "tool.run_recipe", Some("oxide_etch"), &[strike]),
        Err(Denial::AskedInvalid)
    );
    assert_eq!(
        r.gateway.records().back().unwrap().detail.as_deref(),
        Some("step 1 (Strike): time is not asked at run")
    );
    r.cycles(2);
    assert_eq!(r.run("tool"), RunStatus::Idle, "nothing ran");
    // In range: started, and the log has the operator's value.
    r.gateway
        .check_asked("oxide_etch", &[etch_time(45.0)])
        .unwrap();
    r.start(
        op,
        "tool.run_recipe",
        Some("oxide_etch"),
        &[etch_time(45.0)],
    )
    .unwrap();
    r.polls(4);
    assert_eq!(r.run("tool"), RunStatus::Running);
    let log = r.log();
    let start = log
        .iter()
        .find(|l| l["command"] == "run.start" && l["result"] == "applied")
        .unwrap();
    assert_eq!(start["values"]["steps"][1]["time"], 45.0);
    assert_eq!(
        start["asked"],
        serde_json::json!([{ "step": 2, "param": "time", "value": 45.0, "from": "operator" }])
    );
    // The file is not changed by a run's values.
    let file = r.gateway.recipes().unwrap().get("oxide_etch").unwrap();
    let etch = file.def.as_ref().unwrap().steps[1].cell("time").unwrap();
    assert_eq!(etch, &RecipeCell::Ask(Box::new(RecipeCell::Number(60.0))));
}

#[test]
fn an_asked_value_left_alone_is_logged_as_the_default() {
    let mut r = rig("asked-default", "");
    r.start(Level::Operator, "tool.run_recipe", Some("oxide_etch"), &[])
        .unwrap();
    r.polls(4);
    let log = r.log();
    let start = log
        .iter()
        .find(|l| l["command"] == "run.start" && l["result"] == "applied")
        .unwrap();
    assert_eq!(
        start["asked"],
        serde_json::json!([{ "step": 2, "param": "time", "value": 60.0, "from": "default" }])
    );
}

#[test]
fn with_no_run_screen_nothing_is_opened() {
    let mut r = rig("none", "");
    r.gateway.set_run_screen(RunScreenFile::load(
        r.dir.join("missing").join("run.json"),
        None,
    ));
    assert!(r.gateway.run_screen().unwrap().screen().is_none());
    assert_eq!(
        r.start_checked(Level::Operator, "tool.prepare", None, &[]),
        Err(Denial::Refused(NOT_ON_RUN_SCREEN))
    );
    // An Admin can save one: the first screen.
    r.save(Level::Admin, RunScreen::default()).unwrap();
    assert!(r.dir.join("missing").join("run.json").exists());
}

#[test]
fn a_refused_file_leaves_the_screen_empty_and_says_why() {
    let dir = std::env::temp_dir().join(format!("vc-run-screen-bad-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("run.json");
    std::fs::write(&path, r#"{ "grid": [4, 4], "pages": [] }"#).unwrap();
    let file = RunScreenFile::load(&path, Some(DEMO_RUN_SCREEN));
    assert_eq!(file.screen(), None, "not the built-in either");
    assert_eq!(file.problem().unwrap().to_string(), "`pages`: unknown key");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The bench tool (step 10.10): its run screen names only what it has,
/// and Operator can start what is on it.
#[test]
fn the_bench_screen_matches_the_bench_tool() {
    use vc_config::{
        BENCH_BEHAVIORS, BENCH_MFC_CONFIG, BENCH_RECIPES, BENCH_RUN_SCREEN, BENCH_TOOL_DEVICES,
    };
    let bus = resolve("bus.toml", BENCH_MFC_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", BENCH_TOOL_DEVICES, &bus).unwrap();
    let sources: Vec<BehaviorSource> = BENCH_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: "bench.json",
            text,
        })
        .collect();
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let (client, _core) = local::link(description, 64);
    let dir = std::env::temp_dir().join(format!("vc-run-screen-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    for (file, text) in BENCH_RECIPES {
        std::fs::write(dir.join("recipes").join(format!("{file}.json")), text).unwrap();
    }
    let mut gateway = Gateway::new(client, Policy::defaults(), "test", 100.0);
    gateway.set_library(Library::new(
        dir.join("behaviors"),
        &devices,
        &bus,
        &behaviors,
    ));
    gateway.set_recipes(RecipeLibrary::load(dir.join("recipes"), &behaviors));
    gateway.set_run_screen(RunScreenFile::load(
        dir.join("missing.json"),
        Some(BENCH_RUN_SCREEN),
    ));
    let screen = gateway.run_screen().unwrap().screen().unwrap().clone();
    assert_eq!(gateway.run_screen_marks(&screen), vec![]);
    assert_eq!(gateway.run_screen_problems(&screen), vec![]);
    let owners = &gateway.description().owners;
    let bench = owners.iter().find(|o| o.name == "bench").unwrap();
    let id = |name: &str| {
        BehaviorId(
            u8::try_from(bench.behaviors.iter().position(|b| b.name == name).unwrap()).unwrap(),
        )
    };
    let (owner, exercise, recipe) = (bench.owner, id("exercise"), id("recipe"));
    let operator = as_level(Level::Operator);
    // The bench starts in Manual: on the screen, the mode is what stops it.
    assert!(matches!(
        gateway.check_run_start(&operator, owner, exercise, None),
        Err(Denial::Mode(_))
    ));
    assert!(matches!(
        gateway.check_run_start(&operator, owner, recipe, Some("flow_steps")),
        Err(Denial::Mode(_))
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

// Abort and retry on the Run tab (Goal 11 step 11.9, D123).

impl Rig {
    /// Replace the tool's behavior that the file's one behavior names.
    fn save_tool(&mut self, file: &str) {
        let behavior = parse_behavior_file(file).unwrap().behaviors.remove(0);
        let states = self.gateway.description().owners[0].states.clone();
        let edit = Edit::Save {
            states,
            behavior: Box::new(behavior),
        };
        self.gateway
            .edit_behavior(&as_level(Level::Admin), None, "tool", edit)
            .unwrap();
        self.cycles(2);
    }
}

#[test]
fn run_retry_and_run_abort_answer_a_hold_on_the_screen() {
    let mut r = rig("retry", "");
    r.save_tool(
        r#"{ "behaviors": [ { "name": "prepare", "title": "Prepare",
          "root": { "kind": "hold", "max_retries": 1,
            "child": { "kind": "failure" }, "on_hold": { "kind": "success" } },
          "on_abort": { "kind": "success" } } ] }"#,
    );
    let retry = BehaviorAction::Retry;
    assert_eq!(
        r.act(Level::Operator, "tool.prepare", retry),
        Err(Denial::Refused(NOT_RUNNING))
    );
    r.start(Level::Operator, "tool.prepare", None, &[]).unwrap();
    r.cycles(3);
    assert_eq!(r.run("tool"), RunStatus::Held);
    assert_eq!(
        r.act(Level::Viewer, "tool.prepare", retry),
        Err(Denial::Level(Level::Operator))
    );
    r.act(Level::Operator, "tool.prepare", retry).unwrap();
    r.cycles(3);
    assert_eq!(r.run("tool"), RunStatus::Held);
    assert_eq!(
        r.act(Level::Operator, "tool.prepare", retry),
        Err(Denial::Refused("no retries left"))
    );
    r.act(Level::Operator, "tool.prepare", BehaviorAction::Abort)
        .unwrap();
    r.cycles(3);
    assert_eq!(r.run("tool"), RunStatus::Aborted);
    assert_eq!(
        r.act(Level::Operator, "tool.prepare", retry),
        Err(Denial::Refused(NOT_RUNNING))
    );
    let log = r.log();
    for id in ["run.retry", "run.abort"] {
        assert!(
            log.iter()
                .any(|l| l["command"] == id && l["result"] == "applied"),
            "{id}: {log:?}"
        );
    }
}

impl Rig {
    /// Add or replace `owner`'s behavior that the file's one behavior
    /// names.
    fn save_on(&mut self, owner: &str, file: &str) {
        let behavior = parse_behavior_file(file).unwrap().behaviors.remove(0);
        let o = &self.gateway.description().owners;
        let states = o.iter().find(|x| x.name == owner).unwrap().states.clone();
        let edit = Edit::Save {
            states,
            behavior: Box::new(behavior),
        };
        self.gateway
            .edit_behavior(&as_level(Level::Admin), None, owner, edit)
            .unwrap();
        self.cycles(2);
    }
}

/// A system behavior that the tool's run started is held, and nothing on
/// the screen is that behavior's own: the tool's button answers it, with
/// Retry and with an Abort of it alone, and only while it is held (Goal
/// 11 step 11.13).
#[test]
fn a_held_process_is_answered_from_its_tools_button() {
    let mut r = rig("child", "");
    r.save_on(
        "chamber",
        r#"{ "behaviors": [ { "name": "holding", "title": "Holding",
          "root": { "kind": "hold", "max_retries": 1,
            "child": { "kind": "failure" }, "on_hold": { "kind": "success" } },
          "on_abort": { "kind": "success" } } ] }"#,
    );
    r.save_tool(
        r#"{ "behaviors": [ { "name": "prepare", "title": "Prepare",
          "root": { "kind": "selector", "children": [
            { "kind": "run", "system": "chamber", "behavior": "holding" },
            { "kind": "success" } ] } } ] }"#,
    );
    let retry = BehaviorAction::Retry;
    // Not held yet: nothing to answer, and not on the screen.
    assert_eq!(
        r.act(Level::Operator, "chamber.holding", retry),
        Err(Denial::Refused(NOT_ON_RUN_SCREEN))
    );
    r.start(Level::Operator, "tool.prepare", None, &[]).unwrap();
    r.cycles(4);
    assert_eq!(r.run("chamber"), RunStatus::Held);
    assert_eq!(r.run("tool"), RunStatus::Running);
    assert_eq!(
        r.act(Level::Viewer, "chamber.holding", retry),
        Err(Denial::Level(Level::Operator))
    );
    r.act(Level::Operator, "chamber.holding", retry).unwrap();
    r.cycles(4);
    assert_eq!(r.run("chamber"), RunStatus::Held);
    assert_eq!(
        r.act(Level::Operator, "chamber.holding", retry),
        Err(Denial::Refused("no retries left"))
    );
    // Abort of the process alone: the tool's tree goes on and succeeds.
    r.act(Level::Operator, "chamber.holding", BehaviorAction::Abort)
        .unwrap();
    r.cycles(6);
    assert_eq!(r.run("chamber"), RunStatus::Aborted);
    assert_eq!(r.run("tool"), RunStatus::Succeeded);
    assert_eq!(
        r.act(Level::Operator, "chamber.holding", BehaviorAction::Abort),
        Err(Denial::Refused(NOT_ON_RUN_SCREEN))
    );
    let log = r.log();
    for id in ["run.retry", "run.abort"] {
        assert!(
            log.iter().any(|l| l["command"] == id
                && l["target"] == "chamber.holding"
                && l["result"] == "applied"),
            "{id}: {log:?}"
        );
    }
}

/// The Behaviors tab's Abort, Retry, and Halt of a behavior other than
/// the one held are refused, so their buttons are greyed (Goal 11 step
/// 11.13, found on the bench).
#[test]
fn an_abort_retry_or_halt_of_another_behavior_is_refused() {
    let mut r = rig("other", "");
    r.save_on(
        "chamber",
        r#"{ "behaviors": [ { "name": "holding", "title": "Holding",
          "root": { "kind": "hold", "max_retries": 1,
            "child": { "kind": "failure" }, "on_hold": { "kind": "success" } } } ] }"#,
    );
    let (owner, holding) = r.behavior("chamber.holding");
    let start = Command::Behavior {
        owner,
        behavior: holding,
        action: BehaviorAction::Start,
        recipe: None,
    };
    r.gateway
        .submit(&as_level(Level::Service), Some(Tab::Behaviors), start)
        .unwrap();
    r.cycles(4);
    assert_eq!(r.run("chamber"), RunStatus::Held);
    let (_, other) = r.behavior("chamber.vent");
    for action in [
        BehaviorAction::Retry,
        BehaviorAction::Abort,
        BehaviorAction::Halt,
    ] {
        let named = |behavior| Command::Behavior {
            owner,
            behavior,
            action,
            recipe: None,
        };
        assert_eq!(
            r.gateway.check(
                &as_level(Level::Service),
                Some(Tab::Behaviors),
                &named(other)
            ),
            Err(Denial::Refused(NOT_RUNNING)),
            "{action:?}"
        );
        assert_eq!(
            r.gateway.check(
                &as_level(Level::Service),
                Some(Tab::Behaviors),
                &named(holding)
            ),
            Ok(()),
            "{action:?}"
        );
    }
}

#[test]
fn an_abort_of_a_behavior_that_cannot_be_interrupted_is_refused() {
    let mut r = rig("fixed", "");
    r.save_tool(
        r#"{ "behaviors": [ { "name": "prepare", "title": "Prepare",
          "interruptible": false, "root": { "kind": "wait", "ms": 600000 } } ] }"#,
    );
    r.start(Level::Operator, "tool.prepare", None, &[]).unwrap();
    r.cycles(2);
    assert_eq!(
        r.act(Level::Operator, "tool.prepare", BehaviorAction::Abort),
        Err(Denial::Refused(NOT_INTERRUPTIBLE))
    );
    // Nothing is held, so nothing is retried.
    let (owner, behavior) = r.behavior("tool.prepare");
    let retry = Command::Behavior {
        owner,
        behavior,
        action: BehaviorAction::Retry,
        recipe: None,
    };
    assert_eq!(
        r.gateway.check(&as_level(Level::Admin), None, &retry),
        Err(Denial::Refused(NOT_HELD))
    );
    // Halt is not refused, and is no Run tab command.
    let halt = Command::Behavior {
        owner,
        behavior,
        action: BehaviorAction::Halt,
        recipe: None,
    };
    assert_eq!(
        r.gateway.check(&as_level(Level::Operator), None, &halt),
        Err(Denial::Level(Level::Service))
    );
    r.gateway
        .submit(&as_level(Level::Service), None, halt)
        .unwrap();
    r.cycles(2);
    assert_eq!(r.run("tool"), RunStatus::Halted);
}
