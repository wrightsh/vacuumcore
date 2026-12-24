//! The gateway in front of the Manual tab's layout (Goal 14 step 14.8,
//! D154, D155): `layout.save` at its level, refused below it and for a
//! problem, logged with the user, read back, and a save while a behavior
//! runs.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::PathBuf;

use serde_json::Value;
use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, RunStatus};
use vc_api::local::{self, CoreEnd};
use vc_api::{Command, CycleStats, Level};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, DEMO_LAYOUT, LayoutDef,
    parse_layout, resolve, resolve_behaviors, resolve_devices,
};
use vc_gateway::{Denial, EditError, Gateway, LayoutFile, Policy, Session, Tab};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

struct Rig {
    gateway: Gateway,
    core: CoreEnd,
    task: CyclicTask<SimBackend>,
    dir: PathBuf,
    devices: vc_config::ResolvedDevices,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The demo tool with its built-in layout and a directory of its own for
/// `layout.json`.
fn rig(name: &str) -> Rig {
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
    let (client, mut core) = local::link(description, 64);
    let mut task = CyclicTask::with_behaviors(
        SimBackend::new(&bus, true),
        &bus,
        &devices,
        &behaviors,
        100.0,
    );
    task.set_events(core.take_events().unwrap());
    let dir = std::env::temp_dir().join(format!("vc-layout-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut gateway = Gateway::new(client, Policy::defaults(), "test", 100.0);
    gateway.set_layout(
        LayoutFile::load(
            dir.join("layout.json"),
            Some(("demo layout", DEMO_LAYOUT)),
            &devices,
        )
        .unwrap(),
    );
    let mut r = Rig {
        gateway,
        core,
        task,
        dir,
        devices,
    };
    r.cycles(60);
    r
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

    fn def(&self) -> LayoutDef {
        self.gateway.layout().unwrap().def().unwrap().clone()
    }

    fn save(&mut self, level: Level, def: LayoutDef) -> Result<(), EditError> {
        self.gateway
            .save_layout(&Session::login(level), Some(Tab::Manual), def)
    }

    fn saves(&self) -> Vec<Value> {
        self.gateway
            .entries()
            .iter()
            .map(|e| serde_json::from_str::<Value>(&e.to_json()).unwrap())
            .filter(|l| l["command"] == "layout.save")
            .collect()
    }
}

#[test]
fn the_layout_is_saved_at_admin_logged_and_read_back() {
    let mut r = rig("save");
    assert!(!r.dir.join("layout.json").exists(), "built in until saved");
    let mut def = r.def();
    def.systems[0].1.devices[1].at = [12, 2];
    def.systems[0].1.devices[1].note = Some("Moved down".into());
    for level in [Level::Operator, Level::Process, Level::Engineer] {
        assert_eq!(
            r.save(level, def.clone()),
            Err(EditError::Denied(Denial::Level(Level::Admin)))
        );
        assert_eq!(
            r.gateway.check_layout_save(&Session::login(level)),
            Err(Denial::Level(Level::Admin))
        );
    }
    r.gateway
        .check_layout_save(&Session::login(Level::Admin))
        .unwrap();
    r.save(Level::Admin, def.clone()).unwrap();
    // Drawn at once, and the file is what was saved.
    assert_eq!(r.def(), def);
    let moved = &r.gateway.layout().unwrap().layout().systems[0].devices[1];
    assert_eq!(moved.at, [12, 2]);
    let path = r.dir.join("layout.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(parse_layout(&text).unwrap(), def);
    let again = LayoutFile::load(&path, Some(("demo layout", DEMO_LAYOUT)), &r.devices).unwrap();
    assert_eq!(again.def(), Some(&def), "the file, not the built-in");
    // Logged, each with who asked.
    let saves = r.saves();
    let results: Vec<&str> = saves
        .iter()
        .map(|l| l["result"].as_str().unwrap())
        .collect();
    assert_eq!(
        results,
        [
            "denied: needs admin",
            "denied: needs admin",
            "denied: needs admin",
            "applied"
        ]
    );
    let admin = Session::login(Level::Admin);
    assert_eq!(saves[3]["user"], admin.user());
    assert_eq!(saves[3]["target"], "tool");
}

#[test]
fn a_layout_with_a_problem_is_refused_and_nothing_is_written() {
    let mut r = rig("refused");
    let before = r.def();
    let mut def = before.clone();
    def.systems[0].1.devices[1].at = def.systems[0].1.devices[0].at;
    def.systems[0].1.devices[2].rotate = 45;
    let problems = r.gateway.layout().unwrap().problems(&def);
    assert_eq!(problems.len(), 2, "every problem, for the editor");
    assert_eq!(
        r.save(Level::Admin, def),
        Err(EditError::Problem(
            "system `chamber`, device `v_ar`: `at` is the same cell as device `mfc_ar`".into()
        ))
    );
    assert_eq!(r.def(), before);
    assert!(!r.dir.join("layout.json").exists(), "nothing written");
    assert_eq!(
        r.saves()[0]["result"],
        "refused: the layout has a problem: system `chamber`, device `v_ar`: \
         `at` is the same cell as device `mfc_ar`"
    );
}

#[test]
fn a_save_while_a_behavior_runs_is_accepted_and_the_run_goes_on() {
    let mut r = rig("running");
    let owners = &r.gateway.description().owners;
    let (o, chamber) = owners
        .iter()
        .enumerate()
        .find(|(_, o)| o.name == "chamber")
        .unwrap();
    let owner = chamber.owner;
    let b = chamber
        .behaviors
        .iter()
        .position(|b| b.name == "pump_down")
        .unwrap();
    let vc_api::behavior::Owner::System(system) = owner else {
        panic!("a system");
    };
    let service = Session::login(Level::Service);
    r.gateway
        .submit(
            &service,
            None,
            Command::System {
                system,
                mode: Mode::Behavior,
            },
        )
        .unwrap();
    r.cycles(2);
    r.gateway
        .submit(
            &service,
            None,
            Command::Behavior {
                owner,
                behavior: BehaviorId(u8::try_from(b).unwrap()),
                action: BehaviorAction::Start,
                recipe: None,
            },
        )
        .unwrap();
    r.cycles(5);
    assert_eq!(r.gateway.snapshot().owners[o].run, RunStatus::Running);
    let mut def = r.def();
    def.systems[0].1.shapes[0].label = Some("Process chamber".into());
    r.save(Level::Admin, def).unwrap();
    r.cycles(20);
    assert_eq!(r.gateway.snapshot().owners[o].run, RunStatus::Running);
}
