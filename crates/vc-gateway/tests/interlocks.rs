//! Interlocks at the gateway (Goal 6 step 6.5), with a real cyclic task on
//! the simulator running the demo tool: the oxygen and hydrogen valves
//! block each other; the gate valve's close cannot be overridden.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::PathBuf;

use serde_json::Value;
use vc_api::local::{self, CoreEnd};
use vc_api::{
    Command, CommandResult, CycleStats, DeviceCommand, DeviceId, InterlockAction, Level,
    RejectReason,
};
use vc_config::{Catalogue, DEMO_BUS, DEMO_DEVICES, resolve, resolve_devices};
use vc_device::ValveState;
use vc_gateway::log::{Body, result_text};
use vc_gateway::{CommandLog, Denial, Gateway, Policy, RecordResult, Session, Tab};
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

struct Rig {
    gateway: Gateway,
    core: CoreEnd,
    task: CyclicTask<SimBackend>,
    /// The robot arm's home switch.
    arm: usize,
    /// The chamber gauge.
    gauge: usize,
}

fn rig(access: &str) -> Rig {
    rig_with(DEMO_DEVICES, access)
}

fn rig_with(devices: &str, access: &str) -> Rig {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let policy = Policy::from_toml("access.toml", access, &description).unwrap();
    let (client, mut core) = local::link(description, 64);
    // The chamber held at 1 mTorr (3 V): these tests are not about pumping down.
    let mut sim = SimBackend::new(&bus, true);
    sim.force_input(bus.signal("ai.ch1.value").unwrap(), Some(9830));
    let mut task = CyclicTask::with_devices(sim, &bus, &devices, 100.0);
    task.set_events(core.take_events().unwrap());
    let mut r = Rig {
        gateway: Gateway::new(client, policy, "test", 100.0),
        core,
        task,
        arm: bus.signal("di_rf.arm_home").unwrap(),
        gauge: bus.signal("ai.ch1.value").unwrap(),
    };
    // Past the valves' 250 ms of travel at startup.
    r.cycles(30);
    r
}

fn service() -> Session {
    Session::login(Level::Service)
}

impl Rig {
    fn cycles(&mut self, n: u32) {
        for _ in 0..n {
            let task = &mut self.task;
            self.core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        }
        self.gateway.poll();
    }

    fn id(&self, name: &str) -> DeviceId {
        let n = self
            .gateway
            .description()
            .devices
            .iter()
            .position(|d| d.name == name);
        DeviceId(u16::try_from(n.unwrap()).unwrap())
    }

    fn device(&self, name: &str, command: DeviceCommand) -> Command {
        Command::Device {
            device: self.id(name),
            command,
        }
    }

    fn latch(&self, name: &str, action: InterlockAction) -> Command {
        Command::Interlock {
            device: self.id(name),
            action,
        }
    }

    /// Submit as `session`, run a few cycles, and give the final result.
    fn run(&mut self, session: &Session, command: Command) -> RecordResult {
        let _ = self.gateway.submit(session, Some(Tab::Manual), command);
        self.cycles(3);
        self.gateway.records().back().unwrap().result
    }

    fn valve(&self, name: &str) -> ValveState {
        match self.gateway.snapshot().devices[self.id(name).index()] {
            vc_api::DeviceStatus::Valve(v) => v.state,
            other => panic!("not a valve: {other:?}"),
        }
    }

    fn open_and_wait(&mut self, name: &str) {
        let open = self.device(name, DeviceCommand::Open);
        assert!(matches!(self.run(&service(), open), RecordResult::Done(_)));
        for _ in 0..100 {
            if self.valve(name) == ValveState::Open {
                return;
            }
            self.cycles(1);
        }
        panic!("{name} did not open");
    }

    fn overridden(&self, name: &str) -> bool {
        self.gateway.snapshot().interlocks[self.id(name).index()].overridden
    }
}

fn applied(result: RecordResult) -> bool {
    matches!(result, RecordResult::Done(o) if o.result == CommandResult::Applied)
}

#[test]
fn an_interlocked_command_is_refused_with_its_reason() {
    let mut r = rig("");
    r.open_and_wait("chamber.v_h2");
    let open_o2 = r.device("chamber.v_o2", DeviceCommand::Open);
    let denial = Denial::Interlocked("H2 valve must be closed");
    assert_eq!(r.gateway.check(&service(), None, &open_o2), Err(denial));
    assert_eq!(denial.to_string(), "Interlocked: H2 valve must be closed");
    assert_eq!(r.gateway.submit(&service(), None, open_o2), Err(denial));
    assert_eq!(
        result_text(&r.gateway.records().back().unwrap().result),
        "refused: interlocked: H2 valve must be closed"
    );
    // The level is checked first, as before.
    assert_eq!(
        r.gateway.check(&Session::nobody(), None, &open_o2),
        Err(Denial::Level(Level::Service))
    );
    // Closing is not interlocked; once hydrogen is closed, oxygen opens.
    let close_h2 = r.device("chamber.v_h2", DeviceCommand::Close);
    assert!(applied(r.run(&service(), close_h2)));
    r.cycles(30);
    assert_eq!(r.gateway.check(&service(), None, &open_o2), Ok(()));
}

/// The button is enabled exactly when a submit would send: for every
/// interlockable command of the gas box and gate valves, at each level,
/// with and without the override.
#[test]
fn check_and_submit_agree() {
    let mut r = rig("");
    r.open_and_wait("chamber.v_h2");
    let commands = [
        r.device("chamber.v_o2", DeviceCommand::Open),
        r.device("chamber.v_h2", DeviceCommand::Close),
        r.device("chamber.v_gate", DeviceCommand::Open),
        r.latch("chamber.v_o2", InterlockAction::Override),
        r.latch("chamber.v_ar", InterlockAction::Override),
    ];
    for overridden in [false, true] {
        if overridden {
            let on = r.latch("chamber.v_o2", InterlockAction::Override);
            assert!(applied(r.run(&service(), on)));
        }
        for level in Level::ALL {
            let session = Session::login(level);
            for command in commands {
                let checked = r.gateway.check(&session, None, &command);
                let submitted = r.gateway.submit(&session, None, command).map(|_| ());
                assert_eq!(checked, submitted, "{level:?} {command:?} {overridden}");
                r.cycles(1);
            }
        }
        r.cycles(30);
    }
}

#[test]
fn the_override_command_is_checked_like_any_other() {
    let r = rig("[device.\"chamber.v_o2\"]\n\"interlock.override\" = \"engineer\"\n");
    let o2 = r.latch("chamber.v_o2", InterlockAction::Override);
    let h2 = r.latch("chamber.v_h2", InterlockAction::Override);
    assert_eq!(
        r.gateway.check(&service(), None, &o2),
        Err(Denial::Level(Level::Engineer))
    );
    assert_eq!(r.gateway.check(&service(), None, &h2), Ok(()));
    assert_eq!(
        r.gateway.check(&Session::nobody(), None, &h2),
        Err(Denial::Level(Level::Service))
    );
    // A device with nothing to override has no such command.
    let ar = r.latch("chamber.v_ar", InterlockAction::Override);
    assert_eq!(r.gateway.check(&service(), None, &ar), Err(Denial::Unknown));
}

#[test]
fn with_the_override_on_the_command_is_allowed_but_not_one_that_cannot_be_overridden() {
    let mut r = rig("");
    r.open_and_wait("chamber.v_h2");
    let on = r.latch("chamber.v_o2", InterlockAction::Override);
    assert!(applied(r.run(&service(), on)));
    assert!(r.overridden("chamber.v_o2"));
    let open_o2 = r.device("chamber.v_o2", DeviceCommand::Open);
    assert_eq!(r.gateway.check(&service(), None, &open_o2), Ok(()));
    assert!(applied(r.run(&service(), open_o2)));

    // The gate valve: its close interlock cannot be overridden.
    r.open_and_wait("chamber.v_gate");
    let arm = r.arm;
    r.task.backend_mut().force_input(arm, Some(0));
    r.cycles(3);
    let on = r.latch("chamber.v_gate", InterlockAction::Override);
    assert!(applied(r.run(&service(), on)));
    let close = r.device("chamber.v_gate", DeviceCommand::Close);
    assert_eq!(
        r.gateway.check(&service(), None, &close),
        Err(Denial::Interlocked("robot arm must be home"))
    );
}

#[test]
fn logging_out_releases_the_overrides_and_logs_why() {
    let mut r = rig("");
    let on = r.latch("chamber.v_o2", InterlockAction::Override);
    assert!(applied(r.run(&service(), on)));
    // An override still on its way counts too.
    let gate = r.latch("chamber.v_gate", InterlockAction::Override);
    r.gateway.submit(&service(), None, gate).unwrap();
    assert!(!r.overridden("chamber.v_gate"));

    r.gateway.session_changed(&Session::nobody(), "logout");
    r.cycles(3);
    assert!(!r.overridden("chamber.v_o2"));
    assert!(!r.overridden("chamber.v_gate"));
    let releases: Vec<_> = r
        .gateway
        .records()
        .iter()
        .filter(|rec| rec.cause.is_some())
        .collect();
    assert_eq!(releases.len(), 2, "{releases:?}");
    for rec in &releases {
        assert_eq!(rec.cause, Some("logout"));
        assert_eq!(rec.command.map(|c| c.as_str()), Some("interlock.release"));
        assert_eq!(rec.level, Level::Viewer, "sent whatever the level");
        assert!(applied(rec.result));
    }
    // Nothing more to release.
    r.gateway.session_changed(&Session::nobody(), "logout");
    r.cycles(3);
    assert_eq!(
        r.gateway
            .records()
            .iter()
            .filter(|rec| rec.cause.is_some())
            .count(),
        2
    );
}

#[test]
fn a_login_that_could_still_override_keeps_the_override() {
    let mut r = rig("[device.\"chamber.v_o2\"]\n\"interlock.override\" = \"engineer\"\n");
    let engineer = Session::login(Level::Engineer);
    let o2 = r.latch("chamber.v_o2", InterlockAction::Override);
    let h2 = r.latch("chamber.v_h2", InterlockAction::Override);
    assert!(applied(r.run(&engineer, o2)));
    assert!(applied(r.run(&engineer, h2)));
    r.gateway
        .session_changed(&Session::login(Level::Admin), "login");
    r.cycles(3);
    assert!(r.overridden("chamber.v_o2") && r.overridden("chamber.v_h2"));
    // Service could override hydrogen but not oxygen.
    r.gateway.session_changed(&service(), "login");
    r.cycles(3);
    assert!(!r.overridden("chamber.v_o2"));
    assert!(r.overridden("chamber.v_h2"));
}

#[test]
fn the_task_has_the_last_word() {
    let mut r = rig("");
    // Both sent in one frame: the gateway's snapshot sees both valves
    // closed, so it sends both, and the task refuses the second.
    let o2 = r.device("chamber.v_o2", DeviceCommand::Open);
    let h2 = r.device("chamber.v_h2", DeviceCommand::Open);
    r.gateway.submit(&service(), None, o2).unwrap();
    r.gateway.submit(&service(), None, h2).unwrap();
    r.cycles(3);
    let results: Vec<_> = r
        .gateway
        .records()
        .iter()
        .rev()
        .take(2)
        .map(|rec| result_text(&rec.result))
        .collect();
    assert_eq!(results, ["rejected: interlocked", "applied"]);
    assert!(matches!(
        r.gateway.records().back().unwrap().result,
        RecordResult::Done(o) if o.result == CommandResult::Rejected(RejectReason::Interlocked)
    ));
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-interlock-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_log_has_the_cause_and_what_cannot_be_overridden() {
    let mut r = rig("[device.\"chamber.v_o2\"]\n\"interlock.override\" = \"engineer\"\n");
    let dir = temp("policy");
    r.gateway.set_log(CommandLog::start(&dir).unwrap());
    let notes: Vec<Value> = r
        .gateway
        .entries()
        .iter()
        .filter(|e| matches!(e.body, Body::InterlockPolicy { .. }))
        .map(|e| serde_json::from_str(&e.to_json()).unwrap())
        .collect();
    let keys: Vec<(&str, &str, &str)> = notes
        .iter()
        .map(|n| {
            (
                n["scope"].as_str().unwrap(),
                n["key"].as_str().unwrap(),
                n["detail"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        keys,
        [
            (
                "device.\"chamber.v_gate\"",
                "interlock 1 on_lost",
                "chamber below 0.1 Torr: sends valve.close when lost; can be overridden"
            ),
            (
                "device.\"chamber.v_gate\"",
                "interlock 2",
                "robot arm must be home: cannot be overridden"
            ),
            (
                "device.\"chamber.v_o2\"",
                "interlock.override",
                "needs engineer"
            ),
            (
                "device.\"chamber.mfc_ar\"",
                "interlock 1 on_lost",
                "chamber below 0.9 Torr: sends mfc.set_flow when lost; can be overridden"
            ),
            (
                "device.\"chamber.mfc_o2\"",
                "interlock 1 on_lost",
                "chamber below 0.9 Torr: sends mfc.set_flow when lost; can be overridden"
            ),
            (
                "device.\"chamber.rf\"",
                "interlock 1 on_lost",
                "turbo at speed and gate valve open: sends rf.off when lost; can be overridden"
            ),
            (
                "device.\"chamber.rf\"",
                "interlock 2 on_lost",
                "match in auto or holding: sends rf.off when lost; can be overridden"
            ),
        ]
    );
    assert!(notes.iter().all(|n| n["kind"] == "policy"));

    let engineer = Session::login(Level::Engineer);
    let on = r.latch("chamber.v_o2", InterlockAction::Override);
    assert!(applied(r.run(&engineer, on)));
    r.gateway.session_changed(&Session::nobody(), "auto-logout");
    r.cycles(3);
    let last: Value = serde_json::from_str(&r.gateway.entries().back().unwrap().to_json()).unwrap();
    assert_eq!(last["command"], "interlock.release");
    assert_eq!(last["cause"], "auto-logout");
    assert_eq!(last["result"], "applied");
    assert_eq!(last["target"], "chamber.v_o2");
    // A client's own request has no cause.
    let first_override = r
        .gateway
        .entries()
        .iter()
        .map(|e| serde_json::from_str::<Value>(&e.to_json()).unwrap())
        .find(|v| v["command"] == "interlock.override")
        .unwrap();
    assert!(first_override.get("cause").is_none());
    r.gateway.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

// Trips (Goal 8 step 8.5).

/// The demo tool with `on_lost = "valve.close"`, and `more`, on the gate
/// valve's pressure interlock.
fn tripping(more: &str) -> Rig {
    let reason = "reason = \"chamber below 0.1 Torr\"\non_lost = \"valve.close\"\n";
    assert_eq!(DEMO_DEVICES.matches(reason).count(), 1);
    let with = format!("{reason}{more}");
    rig_with(&DEMO_DEVICES.replace(reason, &with), "")
}

const GATE: &str = "chamber.v_gate";
/// 10 Torr (7 V) and 1 mTorr (3 V) on the chamber gauge.
const HIGH: i32 = 22937;
const LOW: i32 = 9830;

impl Rig {
    fn chamber(&mut self, raw: i32) {
        self.task.backend_mut().force_input(self.gauge, Some(raw));
    }

    fn arm_home(&mut self, home: bool) {
        self.task
            .backend_mut()
            .force_input(self.arm, Some(i32::from(home)));
    }

    fn trips(&self) -> Vec<Value> {
        self.gateway
            .entries()
            .iter()
            .filter(|e| matches!(e.body, Body::Trip { .. }))
            .map(|e| serde_json::from_str(&e.to_json()).unwrap())
            .collect()
    }
}

#[test]
fn a_trip_is_logged_once_with_its_reason() {
    // No behaviors are loaded, so the event has no owner to look up.
    let mut r = tripping("");
    r.open_and_wait(GATE);
    r.chamber(HIGH);
    r.cycles(200);
    assert_eq!(r.valve(GATE), ValveState::Closed);
    let trips = r.trips();
    assert_eq!(trips.len(), 1, "{trips:?}");
    let t = &trips[0];
    assert_eq!(t["kind"], "trip");
    assert_eq!(t["target"], GATE);
    assert_eq!(t["command"], "valve.close");
    assert_eq!(t["result"], "applied");
    assert_eq!(t["cause"], "interlock: chamber below 0.1 Torr");
    assert_eq!(t["source"], "test");
    assert!(t["cycle"].is_u64());
    assert!(t.get("user").is_none(), "nobody asked for it");
}

#[test]
fn a_held_trip_is_logged_with_what_holds_it_and_again_when_let_through() {
    let mut r = tripping("");
    r.open_and_wait(GATE);
    r.arm_home(false);
    r.chamber(HIGH);
    r.cycles(20);
    r.arm_home(true);
    r.cycles(20);
    let results: Vec<String> = r
        .trips()
        .iter()
        .map(|t| t["result"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(results, ["held: robot arm must be home", "applied"]);
}

/// Open is denied while the condition is lost, by `check` and `submit`
/// alike, with `commands` left out so that only the trip blocks it.
#[test]
fn what_a_trip_undoes_is_denied_while_lost() {
    let pressure = "commands = [\"valve.open\"]\nrequire = [{ device = \"g_chamber\", below = 0.1 }]\nreason = \"chamber below 0.1 Torr\"\non_lost = \"valve.close\"\n";
    assert_eq!(DEMO_DEVICES.matches(pressure).count(), 1);
    let only = pressure.replace("commands = [\"valve.open\"]\n", "");
    let mut r = rig_with(&DEMO_DEVICES.replace(pressure, &only), "");
    let open = r.device(GATE, DeviceCommand::Open);
    let close = r.device(GATE, DeviceCommand::Close);
    r.chamber(HIGH);
    r.cycles(3);
    let denial = Err(Denial::Interlocked("chamber below 0.1 Torr"));
    assert_eq!(r.gateway.check(&service(), None, &open), denial);
    assert_eq!(r.gateway.submit(&service(), None, open).map(|_| ()), denial);
    assert_eq!(r.gateway.check(&service(), None, &close), Ok(()));
    r.chamber(LOW);
    r.cycles(3);
    assert_eq!(r.gateway.check(&service(), None, &open), Ok(()));
}

/// Logging out releases the override, and the valve it held open closes:
/// both are in the log, the release first.
#[test]
fn logging_out_with_the_pressure_lost_trips() {
    let mut r = tripping("");
    r.open_and_wait(GATE);
    let on = r.latch(GATE, InterlockAction::Override);
    assert!(applied(r.run(&service(), on)));
    r.chamber(HIGH);
    r.cycles(20);
    assert_eq!(r.valve(GATE), ValveState::Open);
    assert!(r.trips().is_empty());
    r.gateway.session_changed(&Session::nobody(), "logout");
    r.cycles(200);
    assert_eq!(r.valve(GATE), ValveState::Closed);
    let lines: Vec<Value> = r
        .gateway
        .entries()
        .iter()
        .map(|e| serde_json::from_str(&e.to_json()).unwrap())
        .collect();
    let release = lines
        .iter()
        .position(|l| l["command"] == "interlock.release" && l["cause"] == "logout");
    let trip = lines.iter().position(|l| l["kind"] == "trip");
    assert!(release.unwrap() < trip.unwrap());
}

#[test]
fn the_startup_log_says_what_trips() {
    for (more, detail) in [
        (
            "",
            "chamber below 0.1 Torr: sends valve.close when lost; can be overridden",
        ),
        (
            "on_lost_delay_ms = 50\noverride = false\n",
            "chamber below 0.1 Torr: sends valve.close when lost after 50 ms; cannot be overridden",
        ),
    ] {
        let mut r = tripping(more);
        let dir = temp(&format!("trip-policy-{}", more.len()));
        r.gateway.set_log(CommandLog::start(&dir).unwrap());
        let note = r
            .gateway
            .entries()
            .iter()
            .map(|e| serde_json::from_str::<Value>(&e.to_json()).unwrap())
            .find(|l| l["key"] == "interlock 1 on_lost")
            .unwrap();
        assert_eq!(note["kind"], "policy");
        assert_eq!(note["scope"], "device.\"chamber.v_gate\"");
        assert_eq!(note["detail"], detail);
        drop(r);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_behavior_failed_by_a_trip_names_the_device_and_the_reason() {
    let r = tripping("");
    let text = |interlock| {
        vc_gateway::log::failure_text(
            r.gateway.description(),
            vc_api::behavior::FailReason::Tripped {
                device: r.id(GATE),
                interlock,
            },
        )
    };
    assert_eq!(text(0), "tripped: chamber.v_gate: chamber below 0.1 Torr");
    assert_eq!(text(9), "tripped: chamber.v_gate", "no such interlock");
}
