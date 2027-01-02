//! The gateway in front of the behaviors (Goal 7 step 7.6): the mode
//! check, the levels of the new commands, behavior events in the command
//! log, and saving and deleting behaviors. On the two-system fixture (the
//! demo tool before Goal 9, D102), so that one owner's edits can be seen
//! not to touch another's.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::PathBuf;

use serde_json::Value;
use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, RunStatus};
use vc_api::local::{self, CoreEnd};
use vc_api::registry::{BEHAVIOR_DELETE, BEHAVIOR_SAVE};
use vc_api::{Command, CycleStats, DeviceCommand, DeviceId, InterlockAction, Level};
use vc_config::{
    BehaviorDef, BehaviorSource, Catalogue, DEMO_BUS, TWO_SYSTEM_BEHAVIORS, TWO_SYSTEM_DEVICES,
    parse_behavior_file, resolve, resolve_behaviors, resolve_devices,
};
use vc_gateway::{Denial, Edit, EditError, Gateway, Library, Policy, RecordResult, Session, Tab};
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

/// The demo tool and its behaviors, with a library in a directory of the
/// test's own.
fn rig(name: &str, access: &str) -> Rig {
    rig_on(name, access, &TWO_SYSTEM_BEHAVIORS)
}

fn rig_on(name: &str, access: &str, files: &[(&str, &str)]) -> Rig {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", TWO_SYSTEM_DEVICES, &bus).unwrap();
    let sources: Vec<BehaviorSource<'_>> = files
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: owner,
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
    let dir = std::env::temp_dir().join(format!("vc-behaviors-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut gateway = Gateway::new(client, policy, "test", 100.0);
    gateway.set_library(Library::new(&dir, &devices, &bus, &behaviors));
    let mut r = Rig {
        gateway,
        core,
        task,
        dir,
    };
    // Valves with no switches spend their travel time closing at startup.
    r.cycles(60);
    r
}

fn service() -> Session {
    Session::login(Level::Service)
}

fn admin() -> Session {
    Session::login(Level::Admin)
}

impl Rig {
    /// Cycles of the task, each taking any load first as the runner does,
    /// then a poll, as a frame would.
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

    fn system(&self, name: &str) -> u16 {
        let systems = &self.gateway.description().systems;
        u16::try_from(systems.iter().position(|s| s.name == name).unwrap()).unwrap()
    }

    fn owner(&self, name: &str) -> (usize, Owner) {
        let owners = &self.gateway.description().owners;
        let n = owners.iter().position(|o| o.name == name).unwrap();
        (n, owners[n].owner)
    }

    fn device(&self, name: &str) -> DeviceId {
        let devices = &self.gateway.description().devices;
        let n = devices.iter().position(|d| d.name == name).unwrap();
        DeviceId(u16::try_from(n).unwrap())
    }

    fn mode(&self, system: &str, mode: Mode) -> Command {
        Command::System {
            system: self.system(system),
            mode,
        }
    }

    fn start(&self, owner: &str, behavior: &str) -> Command {
        let (n, id) = self.owner(owner);
        let behaviors = &self.gateway.description().owners[n].behaviors;
        let b = behaviors.iter().position(|b| b.name == behavior).unwrap();
        Command::Behavior {
            owner: id,
            behavior: BehaviorId(u8::try_from(b).unwrap()),
            action: BehaviorAction::Start,
            recipe: None,
        }
    }

    fn stop(&self, owner: &str) -> Command {
        Command::Behavior {
            owner: self.owner(owner).1,
            behavior: BehaviorId(0),
            action: BehaviorAction::Halt,
            recipe: None,
        }
    }

    /// Submit as Service and run a cycle; panics if it is not sent.
    fn send(&mut self, command: Command) {
        self.gateway
            .submit(&service(), Some(Tab::Manual), command)
            .unwrap();
        self.cycles(1);
    }

    /// Both systems to Behavior.
    fn behavior_mode(&mut self) {
        for system in ["chamber", "gasbox"] {
            let command = self.mode(system, Mode::Behavior);
            self.send(command);
        }
    }

    fn run(&self, owner: &str) -> RunStatus {
        self.gateway.snapshot().owners[self.owner(owner).0].run
    }

    fn state(&self, owner: &str) -> Option<String> {
        let (n, _) = self.owner(owner);
        let state = self.gateway.snapshot().owners[n].state?;
        Some(self.gateway.description().owners[n].states[usize::from(state.0)].clone())
    }

    /// Cycles until `owner` is no longer running.
    fn finish(&mut self, owner: &str) -> RunStatus {
        for _ in 0..3000 {
            if self.run(owner) != RunStatus::Running {
                break;
            }
            self.cycles(1);
        }
        self.run(owner)
    }

    /// Every log entry so far, as its line of JSON.
    fn log(&self) -> Vec<Value> {
        let entries = self.gateway.entries().iter();
        entries
            .map(|e| serde_json::from_str(&e.to_json()).unwrap())
            .collect()
    }

    /// The behavior entries with `event`.
    fn events(&self, event: &str) -> Vec<Value> {
        let all = self.log().into_iter();
        all.filter(|l| l["kind"] == "behavior" && l["event"] == event)
            .collect()
    }
}

/// The one behavior in a file with only it.
fn behavior(text: &str) -> BehaviorDef {
    parse_behavior_file(text).unwrap().behaviors.remove(0)
}

/// A new gas box behavior: argon only.
const ARGON_ONLY: &str = r#"{ "behaviors": [ {
  "name": "argon_only", "title": "Argon on",
  "root": { "kind": "sequence", "children": [
    { "kind": "set_state", "state": "starting" },
    { "kind": "command", "title": "Open argon",
      "commands": [ { "device": "v_ar", "command": "valve.open", "until": "open" } ] },
    { "kind": "set_state", "state": "flowing" } ] } } ] }"#;

fn gasbox_states() -> Vec<String> {
    ["closed", "starting", "flowing", "stopping"]
        .map(String::from)
        .to_vec()
}

fn save(def: &str) -> Edit {
    Edit::Save {
        states: gasbox_states(),
        behavior: Box::new(behavior(def)),
    }
}

// Levels and the mode check.

#[test]
fn the_new_commands_need_service_and_say_so() {
    let mut r = rig("levels", "");
    let viewer = Session::nobody();
    let commands = [
        r.mode("chamber", Mode::Behavior),
        r.mode("chamber", Mode::Manual),
        r.start("chamber", "pump_down"),
        r.stop("chamber"),
        r.start("tool", "prepare"),
    ];
    for command in commands {
        let denied = Err(Denial::Level(Level::Service));
        assert_eq!(r.gateway.check(&viewer, None, &command), denied);
        assert_eq!(r.gateway.submit(&viewer, None, command).map(|_| ()), denied);
    }
    assert_eq!(Denial::Level(Level::Service).to_string(), "Needs Service");
    // A command that does not resolve is unknown, whatever the level.
    let unknown = Command::Behavior {
        owner: Owner::System(0),
        behavior: BehaviorId(99),
        action: BehaviorAction::Start,
        recipe: None,
    };
    assert_eq!(
        r.gateway.check(&admin(), None, &unknown),
        Err(Denial::Unknown)
    );
}

#[test]
fn one_behavior_lowered_for_operators_is_theirs_to_start() {
    let access = r#"
[behavior."gasbox.gas_off"]
"behavior.start" = { level = "operator", lower = "anyone may turn the gases off" }
"#;
    let mut r = rig("lowered", access);
    r.behavior_mode();
    let operator = Session::login(Level::Operator);
    let off = r.start("gasbox", "gas_off");
    let on = r.start("gasbox", "argon_oxygen");
    assert_eq!(r.gateway.check(&operator, None, &off), Ok(()));
    assert_eq!(
        r.gateway.check(&operator, None, &on),
        Err(Denial::Level(Level::Service))
    );
}

#[test]
fn check_and_submit_agree_on_the_mode() {
    let mut r = rig("mode", "");
    let s = service();
    let open = Command::Device {
        device: r.device("chamber.v_rough"),
        command: DeviceCommand::Open,
    };
    let latch = Command::Interlock {
        device: r.device("chamber.v_gate"),
        action: InterlockAction::Override,
    };
    let start = r.start("chamber", "pump_down");
    let stop = r.stop("chamber");
    let agree = |r: &mut Rig, command: Command, want: Result<(), Denial>| {
        assert_eq!(r.gateway.check(&s, None, &command), want, "{command:?}");
        let sent = r.gateway.submit(&s, None, command).map(|_| ());
        assert_eq!(sent, want, "{command:?}");
        r.cycles(2);
        // What the gateway let through, the task applied.
        if want.is_ok() {
            let last = r.gateway.records().back().unwrap().result;
            let RecordResult::Done(outcome) = last else {
                panic!("no outcome for {command:?}");
            };
            assert_eq!(outcome.result, vc_api::CommandResult::Applied);
        }
    };

    // In Manual: no start, nothing to stop.
    let manual = Denial::Mode("Chamber is in Manual");
    agree(&mut r, start, Err(manual));
    assert_eq!(manual.to_string(), "Chamber is in Manual");
    agree(&mut r, stop, Err(Denial::Refused("no behavior is running")));

    // In Behavior: a person's device commands and overrides are refused.
    let to_behavior = r.mode("chamber", Mode::Behavior);
    agree(&mut r, to_behavior, Ok(()));
    let in_behavior = Denial::Mode("Chamber is in Behavior mode");
    agree(&mut r, open, Err(in_behavior));
    agree(&mut r, latch, Err(in_behavior));
    // The other system is still in Manual.
    let argon = Command::Device {
        device: r.device("gasbox.v_ar"),
        command: DeviceCommand::Open,
    };
    agree(&mut r, argon, Ok(()));

    // One behavior at a time; Stop only while one runs.
    agree(&mut r, start, Ok(()));
    agree(&mut r, start, Err(Denial::Refused("a behavior is running")));
    agree(&mut r, stop, Ok(()));
    agree(&mut r, stop, Err(Denial::Refused("no behavior is running")));

    // To Manual is always let through, and All off.
    let to_manual = r.mode("chamber", Mode::Manual);
    agree(&mut r, to_manual, Ok(()));
    agree(&mut r, open, Ok(()));
    agree(&mut r, Command::AllOff, Ok(()));

    // To Behavior is refused with an override on.
    agree(&mut r, latch, Ok(()));
    agree(
        &mut r,
        to_behavior,
        Err(Denial::Refused("an interlock override is on")),
    );
    let log = r.log();
    let refused: Vec<&str> = log
        .iter()
        .filter_map(|l| l["result"].as_str())
        .filter(|t| t.starts_with("refused"))
        .collect();
    assert!(refused.contains(&"refused: Chamber is in Behavior mode"));
    assert!(refused.contains(&"refused: Chamber is in Manual"));
}

// The command log.

#[test]
fn a_behavior_is_logged_from_its_start_to_its_end() {
    let mut r = rig("log", "");
    r.behavior_mode();
    let start = r.start("gasbox", "argon_oxygen");
    r.send(start);
    assert_eq!(r.finish("gasbox"), RunStatus::Succeeded);

    let log = r.log();
    // The mode command, then the mode itself as the task reported it.
    let set = log
        .iter()
        .find(|l| l["command"] == "system.set_behavior" && l["target"] == "gasbox")
        .unwrap();
    assert_eq!(set["result"], "applied");
    assert_eq!(set["user"], "service");
    let modes = r.events("mode");
    assert_eq!(modes.len(), 2);
    assert_eq!(modes[1]["target"], "gasbox");
    assert_eq!(modes[1]["detail"], "behavior");
    assert!(
        modes[1].get("user").is_none(),
        "a mode is nobody's behavior"
    );

    // The start is a command entry; what follows are behavior entries,
    // after it and in order, each with who started it.
    let started = log.iter().position(|l| l["command"] == "behavior.start");
    let started = started.unwrap();
    assert_eq!(log[started]["target"], "gasbox.argon_oxygen");
    assert_eq!(log[started]["kind"], "command");
    let after: Vec<&Value> = log[started + 1..]
        .iter()
        .filter(|l| l["kind"] == "behavior")
        .collect();
    let told: Vec<(&str, &str)> = after
        .iter()
        .map(|l| {
            let what = l["detail"].as_str().or(l["command"].as_str());
            (l["event"].as_str().unwrap(), what.unwrap_or(""))
        })
        .collect();
    assert_eq!(
        told,
        [
            ("started", ""),
            ("state", "starting"),
            ("command", "valve.open"),
            ("command", "valve.open"),
            ("command", "mfc.set_flow"),
            ("command", "mfc.set_flow"),
            ("state", "flowing"),
            ("succeeded", ""),
        ]
    );
    for entry in &after {
        assert_eq!(entry["user"], "service", "{entry}");
        assert_eq!(entry["source"], "test");
        assert!(entry["cycle"].as_u64().unwrap() > 0);
    }
    let open = after[2];
    assert_eq!(open["behavior"], "gasbox.argon_oxygen");
    assert_eq!(open["node"], "Open gas valves");
    assert_eq!(open["target"], "gasbox.v_ar");
    assert_eq!(open["result"], "applied");
    let flow = after[4];
    assert_eq!(flow["node"], "Set flows");
    assert_eq!(flow["target"], "gasbox.mfc_ar");
    assert_eq!(flow["value"], 100.0);
    assert_eq!(r.gateway.snapshot().events_lost, 0);
}

#[test]
fn a_failure_names_its_node_and_the_interlock() {
    let mut r = rig("failure", "");
    // Hydrogen opened by hand: the oxygen valve's interlock then blocks
    // the tree's command.
    let h2 = r.device("gasbox.v_h2");
    r.send(Command::Device {
        device: h2,
        command: DeviceCommand::Open,
    });
    r.cycles(100);
    r.behavior_mode();
    let start = r.start("gasbox", "argon_oxygen");
    r.send(start);
    assert_eq!(r.finish("gasbox"), RunStatus::Failed);

    let o2 = r.device("gasbox.v_o2");
    let reason = &r.gateway.description().devices[o2.index()].interlocks[0].reason;
    let commands = r.events("command");
    let refused = commands
        .iter()
        .find(|l| l["target"] == "gasbox.v_o2")
        .unwrap();
    assert_eq!(
        refused["result"],
        format!("rejected: interlocked: {reason}")
    );
    // The argon valve's command, sent with it, was taken.
    let taken = commands.iter().find(|l| l["target"] == "gasbox.v_ar");
    assert_eq!(taken.unwrap()["result"], "applied");

    let failed = &r.events("failed")[0];
    assert_eq!(failed["behavior"], "gasbox.argon_oxygen");
    assert_eq!(failed["node"], "Open gas valves");
    assert_eq!(
        failed["detail"],
        format!("gasbox.v_o2 rejected: interlocked: {reason}")
    );
    assert_eq!(failed["user"], "service");
    // The state went back to unknown, before the failure's own entry.
    let states = r.events("state");
    assert_eq!(states.last().unwrap()["detail"], "unknown");
}

#[test]
fn what_the_tool_starts_is_logged_as_its_starters() {
    let mut r = rig("tool", "");
    r.behavior_mode();
    let start = r.start("tool", "prepare");
    r.gateway
        .submit(&admin(), Some(Tab::Manual), start)
        .unwrap();
    r.cycles(20);
    let started = r.events("started");
    assert_eq!(started.len(), 2);
    assert_eq!(started[0]["behavior"], "tool.prepare");
    assert_eq!(started[0]["user"], "admin");
    assert!(started[0].get("detail").is_none());
    assert_eq!(started[1]["behavior"], "chamber.pump_down");
    assert_eq!(started[1]["detail"], "by the tool");
    assert_eq!(started[1]["user"], "admin");

    // Halting the tool halts the chamber's with the cause `parent`.
    let stop = r.stop("tool");
    r.send(stop);
    let stopped = r.events("halted");
    let cause = |behavior: &str| {
        let entry = stopped.iter().find(|l| l["behavior"] == behavior).unwrap();
        entry["cause"].as_str().unwrap().to_owned()
    };
    assert_eq!(cause("tool.prepare"), "halt");
    assert_eq!(cause("chamber.pump_down"), "parent");

    // All off: each system's mode change is the task's to report.
    let start = r.start("chamber", "pump_down");
    r.send(start);
    r.send(Command::AllOff);
    let stopped = r.events("halted");
    assert_eq!(stopped.last().unwrap()["cause"], "all off");
    let modes = r.events("mode");
    let manual: Vec<&Value> = modes.iter().filter(|l| l["detail"] == "manual").collect();
    assert_eq!(manual.len(), 2, "both systems");
}

// Saving and deleting.

#[test]
fn saving_needs_admin_and_a_saved_behavior_runs() {
    let mut r = rig("save", "");
    let denied = r
        .gateway
        .edit_behavior(&service(), None, "gasbox", save(ARGON_ONLY));
    assert_eq!(denied, Err(EditError::Denied(Denial::Level(Level::Admin))));
    let check = |r: &Rig, session: &Session| {
        r.gateway
            .check_edit(session, "gasbox", "argon_only", BEHAVIOR_SAVE)
    };
    assert_eq!(check(&r, &service()), Err(Denial::Level(Level::Admin)));
    assert_eq!(check(&r, &admin()), Ok(()));
    assert!(!r.dir.join("gasbox.json").exists(), "nothing was written");

    let saved = r
        .gateway
        .edit_behavior(&admin(), Some(Tab::Manual), "gasbox", save(ARGON_ONLY));
    assert_eq!(saved, Ok(()));
    // The owner's file holds all of its behaviors, and loads as written.
    let text = std::fs::read_to_string(r.dir.join("gasbox.json")).unwrap();
    let file = parse_behavior_file(&text).unwrap();
    let names: Vec<&str> = file.behaviors.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["argon_oxygen", "gas_off", "argon_only"]);
    assert_eq!(file.states, gasbox_states());
    assert!(!r.dir.join("chamber.json").exists(), "no other file");
    assert!(!r.dir.join("gasbox.json.tmp").exists());

    // It is in the description at once, and in the task a cycle later.
    let (gasbox, _) = r.owner("gasbox");
    let described = &r.gateway.description().owners[gasbox].behaviors[2];
    assert_eq!(described.name, "argon_only");
    assert_eq!(described.nodes[2], "Open argon");
    r.cycles(2);
    r.behavior_mode();
    let start = r.start("gasbox", "argon_only");
    r.send(start);
    assert_eq!(r.finish("gasbox"), RunStatus::Succeeded);
    assert_eq!(r.state("gasbox").as_deref(), Some("flowing"));
    let opened = r.events("command");
    assert_eq!(opened.last().unwrap()["node"], "Open argon");

    // Both are in the log as commands, with who asked.
    let log = r.log();
    let saves: Vec<&Value> = log
        .iter()
        .filter(|l| l["command"] == "behavior.save")
        .collect();
    assert_eq!(saves.len(), 2);
    assert_eq!(saves[0]["result"], "denied: needs admin");
    assert_eq!(saves[0]["user"], "service");
    assert_eq!(saves[1]["result"], "applied");
    assert_eq!(saves[1]["user"], "admin");
    assert_eq!(saves[1]["target"], "gasbox.argon_only");
    assert_eq!(saves[1]["kind"], "command");
}

#[test]
fn a_behavior_with_a_problem_is_not_saved() {
    let mut r = rig("problem", "");
    let bad = ARGON_ONLY.replace("v_ar", "v_argon");
    let result = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", save(&bad));
    let Err(EditError::Problem(problem)) = result else {
        panic!("{result:?}");
    };
    for part in ["gasbox", "argon_only", "root.children[1]", "v_argon"] {
        assert!(problem.contains(part), "{problem}");
    }
    assert!(!r.dir.join("gasbox.json").exists());
    assert_eq!(r.gateway.description().owners[2].behaviors.len(), 2);
    let log = r.log();
    let entry = log.iter().find(|l| l["command"] == "behavior.save");
    assert_eq!(
        entry.unwrap()["result"],
        "refused: the behavior has a problem"
    );

    // A state a tool behavior or the owner's own behaviors need cannot
    // be dropped.
    let fewer = Edit::Save {
        states: vec!["closed".to_owned()],
        behavior: Box::new(behavior(ARGON_ONLY)),
    };
    let result = r.gateway.edit_behavior(&admin(), None, "gasbox", fewer);
    assert!(matches!(result, Err(EditError::Problem(_))), "{result:?}");
}

#[test]
fn a_running_behavior_is_not_saved_over_or_deleted() {
    let mut r = rig("running", "");
    r.behavior_mode();
    let start = r.start("chamber", "vent");
    r.send(start);
    assert_eq!(r.run("chamber"), RunStatus::Running);
    // Vent is the chamber's second behavior. Deleting the first would
    // move it; deleting it would take it away.
    let running = Denial::Refused("the behavior is running");
    for name in ["pump_down", "vent"] {
        let delete = Edit::Delete {
            name: name.to_owned(),
        };
        let result = r.gateway.edit_behavior(&admin(), None, "chamber", delete);
        // The tool's `prepare` names pump_down, which is a problem of its
        // own; vent is named by `shut_down`.
        assert!(result.is_err(), "{name}: {result:?}");
    }
    let check = r
        .gateway
        .check_edit(&admin(), "chamber", "vent", BEHAVIOR_DELETE);
    assert_eq!(check, Err(running));
    // Another owner's behavior can be saved meanwhile.
    let saved = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", save(ARGON_ONLY));
    assert_eq!(saved, Ok(()));
    assert_eq!(r.run("chamber"), RunStatus::Running);
}

#[test]
fn saving_over_a_behavior_replaces_it_and_dates_its_statuses() {
    let mut r = rig("replace", "");
    r.behavior_mode();
    let start = r.start("gasbox", "gas_off");
    r.send(start);
    assert_eq!(r.finish("gasbox"), RunStatus::Succeeded);
    let (gasbox, _) = r.owner("gasbox");
    assert!(r.gateway.statuses_current(gasbox));

    // Gases off, saved again as something shorter.
    let shorter = r#"{ "behaviors": [ { "name": "gas_off", "title": "Gases off",
      "root": { "kind": "set_state", "state": "closed" } } ] }"#;
    let saved = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", save(shorter));
    assert_eq!(saved, Ok(()));
    // The statuses in the snapshot are of the tree it ran, not this one.
    assert!(!r.gateway.statuses_current(gasbox));
    assert_eq!(r.gateway.description().owners[gasbox].behaviors.len(), 2);
    r.cycles(2);
    let start = r.start("gasbox", "gas_off");
    r.send(start);
    assert_eq!(r.finish("gasbox"), RunStatus::Succeeded);
    assert!(r.gateway.statuses_current(gasbox));
    assert_eq!(r.state("gasbox").as_deref(), Some("closed"));
    // It ran the one-node tree: no device command this time.
    let after_save = r.log();
    let save_at = after_save
        .iter()
        .position(|l| l["command"] == "behavior.save")
        .unwrap();
    let commands = after_save[save_at..]
        .iter()
        .filter(|l| l["event"] == "command");
    assert_eq!(commands.count(), 0);
}

#[test]
fn deleting_moves_the_behaviors_after_it() {
    let mut r = rig("delete", "");
    // Nothing of the tool's names a behavior made here.
    let saved = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", save(ARGON_ONLY));
    assert_eq!(saved, Ok(()));
    // The tool's `shut_down` runs gas_off: it cannot go.
    let named = Edit::Delete {
        name: "gas_off".to_owned(),
    };
    let result = r.gateway.edit_behavior(&admin(), None, "gasbox", named);
    let Err(EditError::Problem(problem)) = result else {
        panic!("{result:?}");
    };
    assert!(problem.contains("gas_off"), "{problem}");
    // Service cannot delete; an unknown name is unknown.
    let delete = |name: &str| Edit::Delete {
        name: name.to_owned(),
    };
    let result = r
        .gateway
        .edit_behavior(&service(), None, "gasbox", delete("argon_only"));
    assert_eq!(result, Err(EditError::Denied(Denial::Level(Level::Admin))));
    let result = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", delete("nothing"));
    assert_eq!(result, Err(EditError::Denied(Denial::Unknown)));

    // A second new one, then the first new one deleted: the second moves
    // into its slot and still runs as itself.
    let second = ARGON_ONLY
        .replace("argon_only", "argon_again")
        .replace("Open argon", "Open argon again");
    let saved = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", save(&second));
    assert_eq!(saved, Ok(()));
    let result = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", delete("argon_only"));
    assert_eq!(result, Ok(()));
    let (gasbox, _) = r.owner("gasbox");
    let names: Vec<&str> = r.gateway.description().owners[gasbox]
        .behaviors
        .iter()
        .map(|b| b.name.as_str())
        .collect();
    assert_eq!(names, ["argon_oxygen", "gas_off", "argon_again"]);
    let text = std::fs::read_to_string(r.dir.join("gasbox.json")).unwrap();
    assert!(!text.contains("argon_only"));

    r.cycles(4);
    r.behavior_mode();
    let start = r.start("gasbox", "argon_again");
    r.send(start);
    assert_eq!(r.finish("gasbox"), RunStatus::Succeeded);
    let opened = r.events("command");
    assert_eq!(opened.last().unwrap()["node"], "Open argon again");
    let log = r.log();
    let deleted = log
        .iter()
        .filter(|l| l["command"] == "behavior.delete" && l["result"] == "applied");
    assert_eq!(deleted.count(), 1);
}

#[test]
fn a_change_to_the_states_makes_the_state_unknown() {
    let mut r = rig("states", "");
    r.behavior_mode();
    let start = r.start("gasbox", "gas_off");
    r.send(start);
    assert_eq!(r.finish("gasbox"), RunStatus::Succeeded);
    assert_eq!(r.state("gasbox").as_deref(), Some("closed"));
    let mut states = gasbox_states();
    states.push("purging".to_owned());
    let edit = Edit::Save {
        states,
        behavior: Box::new(behavior(ARGON_ONLY)),
    };
    assert_eq!(
        r.gateway.edit_behavior(&admin(), None, "gasbox", edit),
        Ok(())
    );
    r.cycles(2);
    assert_eq!(r.state("gasbox"), None);
    let (gasbox, _) = r.owner("gasbox");
    assert_eq!(r.gateway.description().owners[gasbox].states.len(), 5);
}

#[test]
fn a_load_the_task_refuses_is_sent_again() {
    let mut r = rig("again", "");
    r.behavior_mode();
    // Saved over gas_off, and gas_off started before the task sees the
    // load: the gateway's check passed on a snapshot that was idle.
    let shorter = r#"{ "behaviors": [ { "name": "gas_off",
      "root": { "kind": "sequence", "children": [
        { "kind": "set_state", "state": "stopping" },
        { "kind": "wait", "ms": 100 },
        { "kind": "set_state", "state": "closed" } ] } } ] }"#;
    let start = r.start("gasbox", "gas_off");
    r.gateway.submit(&service(), None, start).unwrap();
    // The request is on the queue; the snapshot still says idle.
    let saved = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", save(shorter));
    assert_eq!(saved, Ok(()));
    // The runner takes loads before requests; here the request is taken
    // first, as when the save lands between the two.
    let task = &mut r.task;
    r.core.exchange(|requests, snapshot, mut outcomes| {
        task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
    });
    r.cycles(1);
    assert_eq!(r.run("gasbox"), RunStatus::Running);
    // It runs the old tree to its end; then the load is taken.
    assert_eq!(r.finish("gasbox"), RunStatus::Succeeded);
    assert!(!r.events("command").is_empty(), "the old tree's commands");
    r.cycles(3);
    let before = r.events("command").len();
    let start = r.start("gasbox", "gas_off");
    r.send(start);
    assert_eq!(r.finish("gasbox"), RunStatus::Succeeded);
    assert_eq!(r.events("command").len(), before, "the new tree has none");
    let (gasbox, _) = r.owner("gasbox");
    assert!(r.gateway.statuses_current(gasbox));
}

// Renaming, and checking a draft (step 7.9).

#[test]
fn a_behavior_is_renamed_unless_the_tool_names_it() {
    let mut r = rig("rename", "");
    let saved = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", save(ARGON_ONLY));
    assert_eq!(saved, Ok(()));
    let rename = |from: &str, to: &str| Edit::Rename {
        from: from.to_owned(),
        to: to.to_owned(),
    };
    // Needs the level of a save.
    let result = r
        .gateway
        .edit_behavior(&service(), None, "gasbox", rename("argon_only", "argon"));
    assert_eq!(result, Err(EditError::Denied(Denial::Level(Level::Admin))));
    // Not over another behavior.
    let result = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", rename("argon_only", "gas_off"));
    assert!(matches!(result, Err(EditError::Problem(p)) if p.contains("already has")));
    // Not one the tool names: shut_down runs gas_off.
    let result = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", rename("gas_off", "gases_off"));
    let Err(EditError::Problem(problem)) = result else {
        panic!("{result:?}");
    };
    assert!(problem.contains("gas_off"), "{problem}");

    let result = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", rename("argon_only", "argon"));
    assert_eq!(result, Ok(()));
    let (gasbox, _) = r.owner("gasbox");
    let names: Vec<&str> = r.gateway.description().owners[gasbox]
        .behaviors
        .iter()
        .map(|b| b.name.as_str())
        .collect();
    assert_eq!(names, ["argon_oxygen", "gas_off", "argon"]);
    let text = std::fs::read_to_string(r.dir.join("gasbox.json")).unwrap();
    assert!(text.contains("\"argon\"") && !text.contains("argon_only"));
    // It runs under its new name.
    r.cycles(2);
    r.behavior_mode();
    let start = r.start("gasbox", "argon");
    r.send(start);
    assert_eq!(r.finish("gasbox"), RunStatus::Succeeded);
    let log = r.log();
    let renamed = log
        .iter()
        .filter(|l| l["command"] == "behavior.save" && l["target"] == "gasbox.argon_only");

    let results: Vec<&str> = renamed.map(|l| l["result"].as_str().unwrap()).collect();
    // The save that made it, then the three renames from it.
    assert_eq!(
        results,
        [
            "applied",
            "denied: needs admin",
            "refused: the behavior has a problem",
            "applied"
        ]
    );
}

#[test]
fn a_draft_is_checked_against_every_owner_with_the_node_named() {
    let r = rig("check", "");
    let library = r.gateway.library().unwrap();
    let gasbox = library.behaviors().owner("gasbox").unwrap();
    let mut file = gasbox.file();
    assert_eq!(library.check("gasbox", &file), Ok(()));

    // A device that does not exist: the draft's own node.
    file.behaviors
        .push(behavior(&ARGON_ONLY.replace("v_ar", "v_argon")));
    let problem = library.check("gasbox", &file).unwrap_err();
    assert_eq!(problem.owner.as_deref(), Some("gasbox"));
    let at = problem.at.unwrap();
    assert_eq!(at.behavior.as_deref(), Some("argon_only"));
    assert_eq!(at.node, Some(vc_config::NodePath::in_root(&[1])));
    assert_eq!(at.key.as_deref(), Some("commands[0].device"));
    assert!(problem.text.contains("v_argon"), "{}", problem.text);

    // Taking away what the tool names: the tool's node.
    let mut file = gasbox.file();
    file.behaviors.retain(|b| b.name != "gas_off");
    let problem = library.check("gasbox", &file).unwrap_err();
    assert_eq!(problem.owner.as_deref(), Some("tool"));
    assert_eq!(problem.at.unwrap().behavior.as_deref(), Some("shut_down"));
    // Nothing was written.
    assert!(!r.dir.join("gasbox.json").exists());
    assert!(library.check("nobody", &file).unwrap_err().owner.is_none());
}

// Abort, hold, and retry in the log (Goal 11 step 11.9).

/// A gas box behavior that holds at once and closes the argon valve when
/// it is aborted.
const HOLDING: &str = r#"{ "behaviors": [ {
  "name": "holding", "title": "Holding",
  "root": { "kind": "hold", "title": "Hold", "max_retries": 2,
    "child": { "kind": "failure", "title": "Fails" },
    "on_hold": { "kind": "command", "title": "Close O2",
      "commands": [ { "device": "v_o2", "command": "valve.close", "until": "closed" } ] } },
  "on_abort": { "kind": "command", "title": "Close Ar",
    "commands": [ { "device": "v_ar", "command": "valve.close", "until": "closed" } ] } } ] }"#;

#[test]
fn a_hold_a_retry_and_an_abort_are_logged_with_who_asked() {
    let mut r = rig("hold-log", "");
    r.gateway
        .edit_behavior(&admin(), None, "gasbox", save(HOLDING))
        .unwrap();
    r.cycles(2);
    r.behavior_mode();
    let start = r.start("gasbox", "holding");
    r.send(start);
    r.cycles(5);
    assert_eq!(r.run("gasbox"), RunStatus::Held);

    let act = |r: &Rig, action| match r.start("gasbox", "holding") {
        Command::Behavior {
            owner, behavior, ..
        } => Command::Behavior {
            owner,
            behavior,
            action,
            recipe: None,
        },
        _ => unreachable!(),
    };
    let retry = act(&r, BehaviorAction::Retry);
    r.gateway
        .submit(&service(), Some(Tab::Behaviors), retry)
        .unwrap();
    r.cycles(5);
    assert_eq!(r.run("gasbox"), RunStatus::Held);
    let abort = act(&r, BehaviorAction::Abort);
    r.gateway
        .submit(&service(), Some(Tab::Behaviors), abort)
        .unwrap();
    for _ in 0..50 {
        if r.run("gasbox") == RunStatus::Aborted {
            break;
        }
        r.cycles(1);
    }
    assert_eq!(r.run("gasbox"), RunStatus::Aborted);

    let held = r.events("held");
    assert_eq!(held.len(), 2);
    assert_eq!(held[0]["behavior"], "gasbox.holding");
    assert_eq!(held[0]["node"], "Fails");
    assert_eq!(held[0]["retries_left"], 2);
    assert_eq!(held[1]["retries_left"], 1);
    assert_eq!(held[0]["counted_ms"], 0);
    assert!(held[0].get("step").is_none(), "no recipe");
    let retried = r.events("retried");
    assert_eq!(retried.len(), 1);
    assert_eq!(
        (&retried[0]["retry"], &retried[0]["max_retries"]),
        (&1.into(), &2.into())
    );
    assert_eq!(retried[0]["node"], "Hold");
    let aborting = r.events("aborting");
    assert_eq!(aborting.len(), 1);
    assert_eq!(aborting[0]["cause"], "abort");
    assert_eq!(aborting[0]["user"], "service");
    assert_eq!(r.events("aborted").len(), 1);

    // The requests, under their own ids, with who sent them.
    let log = r.log();
    for id in ["behavior.retry", "behavior.abort"] {
        let request = log
            .iter()
            .find(|l| l["command"] == id)
            .unwrap_or_else(|| panic!("no {id} in {log:?}"));
        assert_eq!(request["user"], "service");
        assert_eq!(request["result"], "applied");
    }
}

#[test]
fn a_failed_on_abort_is_logged_with_where() {
    // The root fails with no hold, so on_abort runs; its node times out
    // long before the valve could open.
    let text = r#"{ "behaviors": [ {
      "name": "failing", "root": { "kind": "failure", "title": "Fails" },
      "on_abort": { "kind": "command", "title": "Bad",
        "commands": [ { "device": "v_ar", "command": "valve.open", "until": "open" } ],
        "timeout_ms": 20 } } ] }"#;
    let mut r = rig("abort-failed-log", "");
    r.gateway
        .edit_behavior(&admin(), None, "gasbox", save(text))
        .unwrap();
    r.cycles(2);
    r.behavior_mode();
    let start = r.start("gasbox", "failing");
    r.send(start);
    r.cycles(20);
    assert_eq!(r.run("gasbox"), RunStatus::Failed);
    let aborting = r.events("aborting");
    assert_eq!(aborting[0]["cause"], "failure");
    assert_eq!(aborting[0]["node"], "Fails");
    let failed = r.events("abort_failed");
    assert_eq!(failed.len(), 1, "{:?}", r.log());
    assert_eq!(failed[0]["node"], "Bad");
}

/// What is written for the trials (Goal 23): a save from the Behaviors tab
/// keeps it, of the behavior that is saved and of the others, and the task is
/// loaded with nothing for it.
#[test]
fn a_save_keeps_the_definitions_and_the_rests() {
    let gasbox = TWO_SYSTEM_BEHAVIORS
        .iter()
        .find(|(owner, _)| *owner == "gasbox")
        .unwrap()
        .1;
    let claimed = gasbox
        .replacen(
            "\"behaviors\": [",
            "\"definitions\": { \"flowing\": { \"conditions\": [ { \"device\": \"v_ar\", \
             \"state\": \"open\" } ] }, \"closed\": { \"none\": \"for this test\" } },\n\
             \"behaviors\": [",
            1,
        )
        .replacen(
            "\"name\": \"gas_off\",",
            "\"name\": \"gas_off\", \"rest\": { \"conditions\": [ { \"device\": \"v_ar\", \
             \"state\": \"closed\" } ] },",
            1,
        );
    let files = TWO_SYSTEM_BEHAVIORS.map(|(owner, text)| match owner {
        "gasbox" => (owner, claimed.as_str()),
        _ => (owner, text),
    });
    let mut r = rig_on("claims", "", &files);
    let before = parse_behavior_file(&claimed).unwrap();
    // The task is given the same behaviors as without them.
    let plain = parse_behavior_file(gasbox).unwrap();
    assert_eq!(plain.behaviors.len(), before.behaviors.len());

    let result = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", save(ARGON_ONLY));
    assert_eq!(result, Ok(()));
    let text = std::fs::read_to_string(r.dir.join("gasbox.json")).unwrap();
    let after = parse_behavior_file(&text).unwrap();
    assert_eq!(after.definitions, before.definitions);
    // In the order of the states, whatever the file's.
    assert_eq!(after.definitions[0].0, "closed");
    let rest = |file: &vc_config::FileDef| {
        let mut all = file.behaviors.iter();
        all.find(|b| b.name == "gas_off").unwrap().rest.clone()
    };
    assert!(rest(&after).is_some() && rest(&after) == rest(&before));

    // The behavior itself, saved again with a new title.
    let mut def = before
        .behaviors
        .iter()
        .find(|b| b.name == "gas_off")
        .unwrap()
        .clone();
    def.title = Some("Everything off".to_owned());
    let edit = Edit::Save {
        states: gasbox_states(),
        behavior: Box::new(def),
    };
    r.cycles(2);
    assert_eq!(
        r.gateway.edit_behavior(&admin(), None, "gasbox", edit),
        Ok(())
    );
    let text = std::fs::read_to_string(r.dir.join("gasbox.json")).unwrap();
    assert_eq!(rest(&parse_behavior_file(&text).unwrap()), rest(&before));

    // A state with a definition cannot be taken away under it.
    let fewer = Edit::Save {
        states: vec!["closed".into(), "starting".into(), "stopping".into()],
        behavior: Box::new(
            parse_behavior_file(
                r#"{ "behaviors": [ { "name": "n", "root": { "kind": "success" } } ] }"#,
            )
            .unwrap()
            .behaviors
            .remove(0),
        ),
    };
    let refused = r.gateway.edit_behavior(&admin(), None, "gasbox", fewer);
    assert!(matches!(refused, Err(EditError::Problem(_))), "{refused:?}");
}

// Goal 25: a start runs the behavior, and the version of it, that the gateway
// checked, or nothing (F033).

/// A gas box behavior that commands nothing.
const OBSERVE: &str = r#"{ "behaviors": [ {
  "name": "observe", "title": "Observe",
  "root": { "kind": "set_state", "state": "closed" } } ] }"#;

/// `observe`, and after it `argon_only`, in the gas box, and everything in
/// Behavior.
fn observing(name: &str) -> Rig {
    let mut r = rig(name, "");
    for def in [OBSERVE, ARGON_ONLY] {
        let saved = r.gateway.edit_behavior(&admin(), None, "gasbox", save(def));
        assert_eq!(saved, Ok(()));
        r.cycles(2);
    }
    r.behavior_mode();
    r
}

impl Rig {
    /// The start of `gasbox.observe` sent, and `edit` made before the cycle that
    /// takes both: the load goes first.
    fn start_then(&mut self, edit: Edit) {
        let start = self.start("gasbox", "observe");
        let sent = self.gateway.submit(&service(), Some(Tab::Manual), start);
        assert!(sent.is_ok(), "{sent:?}");
        let edited = self.gateway.edit_behavior(&admin(), None, "gasbox", edit);
        assert_eq!(edited, Ok(()));
        self.cycles(1);
    }

    /// Nothing ran, and the log says that the start of `observe` was refused and
    /// why.
    fn refused_as_changed(&mut self) {
        self.cycles(20);
        assert_eq!(self.run("gasbox"), RunStatus::Idle);
        assert!(self.events("started").is_empty());
        assert!(self.events("command").is_empty());
        let log = self.log();
        let asked = log.iter().find(|l| l["command"] == "behavior.start");
        let asked = asked.unwrap();
        assert_eq!(asked["target"], "gasbox.observe");
        assert_eq!(asked["result"], "rejected: the behavior has been changed");
    }
}

fn delete(name: &str) -> Edit {
    Edit::Delete {
        name: name.to_owned(),
    }
}

/// `observe` is deleted while its start waits, which moves `argon_only` into its
/// slot. It does not run in its place.
#[test]
fn a_start_is_refused_when_a_delete_moved_another_behavior_into_its_slot() {
    let mut r = observing("start-delete");
    r.start_then(delete("observe"));
    r.refused_as_changed();
    // Started by its own name it runs.
    let start = r.start("gasbox", "argon_only");
    r.send(start);
    assert_eq!(r.finish("gasbox"), RunStatus::Succeeded);
    assert_eq!(r.events("started")[0]["behavior"], "gasbox.argon_only");
}

/// The last behavior of the file leaves its slot empty: the same reason.
#[test]
fn a_start_is_refused_when_its_behavior_is_gone() {
    let mut r = observing("start-gone");
    let gone = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", delete("argon_only"));
    assert_eq!(gone, Ok(()));
    r.cycles(2);
    r.start_then(delete("observe"));
    r.refused_as_changed();
}

/// `observe` is saved again while its start waits, now opening the argon valve:
/// that is not what was started. A start after the save is of the new one, also
/// before the task has it.
#[test]
fn a_start_is_refused_when_its_behavior_was_saved_again() {
    let mut r = observing("start-save");
    let other = ARGON_ONLY.replace("argon_only", "observe");
    r.start_then(save(&other));
    r.refused_as_changed();

    let saved = r
        .gateway
        .edit_behavior(&admin(), None, "gasbox", save(OBSERVE));
    assert_eq!(saved, Ok(()));
    let start = r.start("gasbox", "observe");
    r.send(start);
    assert_eq!(r.events("started").len(), 1);
    assert_eq!(r.finish("gasbox"), RunStatus::Succeeded);
    assert!(r.events("command").is_empty(), "it commands nothing");
}

/// A change to another behavior, in the same file or another, refuses nothing.
#[test]
fn a_start_runs_after_a_change_to_another_behavior() {
    // Saved again.
    let mut r = observing("start-other");
    let other = ARGON_ONLY.replace("\"flowing\"", "\"closed\"");
    r.start_then(save(&other));
    assert_eq!(r.events("started")[0]["behavior"], "gasbox.observe");
    // Deleted, from behind it.
    let mut r = observing("start-behind");
    r.start_then(delete("argon_only"));
    assert_eq!(r.events("started")[0]["behavior"], "gasbox.observe");
}
