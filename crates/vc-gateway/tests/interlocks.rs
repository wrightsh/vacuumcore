//! Interlocks at the gateway (Goal 6 step 6.5), with a real cyclic task on
//! the simulator running the demo tool: the oxygen and hydrogen valves
//! block each other; the gate valve's close cannot be overridden.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::PathBuf;

use serde_json::Value;
use vc_api::local::{self, CoreEnd};
use vc_api::{
    Command, CommandResult, CycleStats, DeviceCommand, DeviceId, InterlockAction, Level,
    RejectReason, ReleaseEffect,
};
use vc_config::{Catalogue, DEMO_BUS, DEMO_DEVICES, resolve, resolve_devices};
use vc_device::ValveState;
use vc_gateway::log::{Body, result_text};
use vc_gateway::{CommandLog, Denial, Gateway, Policy, RecordResult, Session, SessionEvent, Tab};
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

/// The session entries of the log: what happened, and its detail.
fn sessions(r: &Rig) -> Vec<(String, Option<String>)> {
    let entries = r.gateway.entries().iter();
    entries
        .filter(|e| matches!(e.body, Body::Session { .. }))
        .map(|e| serde_json::from_str::<Value>(&e.to_json()).unwrap())
        .map(|l| {
            let detail = l["detail"].as_str().map(str::to_owned);
            (l["event"].as_str().unwrap().to_owned(), detail)
        })
        .collect()
}

/// D252: no change of login touches an override. A logout's entry names what it
/// leaves on, also one on its way to the task.
#[test]
fn a_logout_leaves_the_overrides_on_and_logs_which() {
    for event in [SessionEvent::Logout, SessionEvent::AutoLogout] {
        let mut r = rig("");
        let on = r.latch("chamber.v_o2", InterlockAction::Override);
        assert!(applied(r.run(&service(), on)));
        let gate = r.latch("chamber.v_gate", InterlockAction::Override);
        r.gateway.submit(&service(), None, gate).unwrap();
        assert!(!r.overridden("chamber.v_gate"), "on its way");

        let sent = r.gateway.records().len();
        let text = event.text();
        r.gateway
            .session_event("service", Level::Service, event, None);
        // Someone else, at a level that could not have set it.
        r.gateway
            .session_event("operator", Level::Operator, SessionEvent::Login, None);
        r.cycles(20);
        assert_eq!(r.gateway.records().len(), sent, "nothing was sent");
        assert!(r.overridden("chamber.v_o2") && r.overridden("chamber.v_gate"));
        let left = "overrides left on: chamber.v_gate, chamber.v_o2";
        assert_eq!(
            sessions(&r),
            [
                (text.to_owned(), Some(left.to_owned())),
                ("login".to_owned(), None)
            ]
        );

        // With none on, or the last one's release on its way, it names none.
        for name in ["chamber.v_o2", "chamber.v_gate"] {
            let off = r.latch(name, InterlockAction::Release);
            r.gateway.submit(&service(), None, off).unwrap();
        }
        r.gateway
            .session_event("service", Level::Service, event, None);
        r.cycles(3);
        assert!(!r.overridden("chamber.v_o2") && !r.overridden("chamber.v_gate"));
        r.gateway
            .session_event("service", Level::Service, event, None);
        assert_eq!(
            sessions(&r)[2..],
            [(text.to_owned(), None), (text.to_owned(), None)]
        );
    }
}

/// Who set each override, and when, until it ends, however it ends.
#[test]
fn the_gateway_knows_who_set_an_override() {
    let mut r = rig("");
    let who = |r: &Rig| -> Vec<(String, Option<String>)> {
        let devices = &r.gateway.description().devices;
        let on = r.gateway.overrides().into_iter();
        on.map(|o| {
            (
                devices[o.device.index()].name.clone(),
                o.by.map(|by| by.user),
            )
        })
        .collect()
    };
    let engineer = Session::login(Level::Engineer);
    assert_eq!(who(&r), []);
    let before = chrono::Local::now();
    let o2 = r.latch("chamber.v_o2", InterlockAction::Override);
    assert!(applied(r.run(&service(), o2)));
    // Set again by another: it has been on since the first.
    assert!(applied(r.run(&engineer, o2)));
    let gate = r.latch("chamber.v_gate", InterlockAction::Override);
    assert!(applied(r.run(&engineer, gate)));
    let named = |device: &str, user: &str| (device.to_owned(), Some(user.to_owned()));
    let both = [
        named("chamber.v_gate", "engineer"),
        named("chamber.v_o2", "service"),
    ];
    assert_eq!(who(&r), both);
    let o2s = r.gateway.overrides().remove(1);
    let since = o2s.by.as_ref().unwrap().since;
    assert!(since >= before && since <= chrono::Local::now());
    let text = o2s.by_text().unwrap();
    assert!(text.starts_with("by service since "), "{text}");

    let release = r.latch("chamber.v_gate", InterlockAction::Release);
    assert!(applied(r.run(&service(), release)));
    assert_eq!(who(&r), both[1..]);
    // Set again after a release it is the new one's.
    assert!(applied(r.run(&service(), gate)));
    assert_eq!(who(&r)[0], named("chamber.v_gate", "service"));
    r.gateway
        .submit(&Session::nobody(), None, Command::AllOff)
        .unwrap();
    r.cycles(3);
    assert_eq!(who(&r), []);
    assert!(applied(r.run(&engineer, o2)));
    assert_eq!(who(&r), [named("chamber.v_o2", "engineer")]);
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
fn the_startup_log_has_what_cannot_be_overridden() {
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

/// D252: with a trip held off, a logout moves nothing. What Release says is what
/// then moves, and the log has it after the release.
#[test]
fn a_logout_with_a_trip_held_off_moves_nothing_and_a_release_does_what_it_says() {
    let mut r = tripping("");
    r.open_and_wait(GATE);
    let on = r.latch(GATE, InterlockAction::Override);
    assert!(applied(r.run(&service(), on)));
    let says = |r: &Rig| {
        let n = r.gateway.description().devices.iter();
        let n = n.clone().position(|d| d.name == GATE).unwrap();
        let snapshot = r.gateway.snapshot();
        let info = &r.gateway.description().devices[n];
        info.release_effects(snapshot.interlocks[n], &snapshot.devices[n])
    };
    assert!(says(&r).is_empty(), "the pressure is good");
    r.chamber(HIGH);
    r.cycles(20);
    for event in [SessionEvent::Logout, SessionEvent::AutoLogout] {
        r.gateway
            .session_event("service", Level::Service, event, None);
        r.cycles(200);
        assert_eq!(r.valve(GATE), ValveState::Open);
        assert!(r.overridden(GATE));
        assert!(r.trips().is_empty());
    }
    // With the arm away, Close would wait for it.
    let sends = |text: &str| {
        vec![ReleaseEffect {
            text: text.to_owned(),
            not_met: vec!["chamber below 0.1 Torr".to_owned()],
        }]
    };
    r.arm_home(false);
    r.cycles(3);
    assert_eq!(
        says(&r),
        sends("Close will wait for: robot arm must be home")
    );
    r.arm_home(true);
    r.cycles(3);
    assert_eq!(says(&r), sends("Release will send Close at once"));
    let off = r.latch(GATE, InterlockAction::Release);
    assert!(applied(r.run(&service(), off)));
    r.cycles(200);
    assert_eq!(r.valve(GATE), ValveState::Closed);
    assert!(says(&r).is_empty(), "it is closed");
    let lines: Vec<Value> = r
        .gateway
        .entries()
        .iter()
        .map(|e| serde_json::from_str(&e.to_json()).unwrap())
        .collect();
    let release = lines
        .iter()
        .position(|l| l["command"] == "interlock.release" && l["user"] == "service");
    let trip = lines.iter().position(|l| l["kind"] == "trip");
    assert!(release.unwrap() < trip.unwrap());
}

/// Release says that a trip with a delay comes after it.
#[test]
fn release_says_the_delay_of_a_trip() {
    let mut r = tripping("on_lost_delay_ms = 50\n");
    r.open_and_wait(GATE);
    let on = r.latch(GATE, InterlockAction::Override);
    assert!(applied(r.run(&service(), on)));
    r.chamber(HIGH);
    r.cycles(20);
    let devices = &r.gateway.description().devices;
    let n = devices.iter().position(|d| d.name == GATE).unwrap();
    let snapshot = r.gateway.snapshot();
    let effects = devices[n].release_effects(snapshot.interlocks[n], &snapshot.devices[n]);
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].text, "Release will send Close after 50 ms");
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

/// Two interlocks that send the same command are one line, with both under it,
/// and one that is met is not there.
#[test]
fn release_lists_each_condition_that_is_not_met_once() {
    let r = rig("");
    let devices = &r.gateway.description().devices;
    let n = devices.iter().position(|d| d.name == "chamber.rf").unwrap();
    let vc_api::DeviceStatus::RfGenerator(mut on) = r.gateway.snapshot().devices[n] else {
        panic!("an RF generator");
    };
    (on.state, on.rf_on) = (vc_device::RfState::On, true);
    let effects = |unmet| {
        let latch = vc_api::InterlockStatus {
            unmet,
            overridden: true,
            ..Default::default()
        };
        devices[n].release_effects(latch, &vc_api::DeviceStatus::RfGenerator(on))
    };
    let both = effects(0b11);
    assert_eq!(both.len(), 1);
    assert_eq!(both[0].text, "Release will send RF off at once");
    let reasons = [
        "turbo at speed and gate valve open",
        "match in auto or holding",
    ];
    assert_eq!(both[0].not_met, reasons);
    assert_eq!(effects(0b10)[0].not_met, reasons[1..]);
    assert!(effects(0).is_empty());
}
