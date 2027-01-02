//! The demo tool's abort, hold, and retry (Goal 11 step 11.11): the four
//! use cases of the goal, on the simulator, with the demo's own behavior
//! files and recipes, through the gateway and its log.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::PathBuf;

use serde_json::Value;
use vc_api::behavior::{
    AbortCause, BehaviorAction, BehaviorId, FailReason, Mode, Owner, OwnerStatus, RunStatus,
};
use vc_api::local::{self, CoreEnd};
use vc_api::{Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, Level};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_DEVICES, DEMO_PUMPED, DEMO_RECIPES,
    ResolvedBus, demo_bus_without_plasma, resolve, resolve_behaviors, resolve_devices,
};
use vc_device::{MfcState, RfState, ThrottleValveState, ValveState};
use vc_gateway::{Gateway, Library, Policy, RecipeLibrary, Session, Tab};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

/// The bus runs at 100 Hz: cycles in a second.
const HZ: u32 = 100;

/// 10 mTorr on the throttle valve's 0 to 1000 mTorr transducer, raw: the
/// descum recipe's pressure. The simulator's chamber is held pumped by
/// [`DEMO_PUMPED`], not pumped down, so the transducer is held too.
const APC_10_MTORR: i32 = 328;

/// 50 mTorr on the same transducer: out of the descum step's tolerance.
const APC_50_MTORR: i32 = 1638;

/// 250 W of forward power on the RF generator's 0 to 1250 W input, raw:
/// half the descum step's 500 W.
const RF_250_W: i32 = 6553;

/// The chamber's gauge at 1e-5 Torr (1 V), raw.
const GAUGE_1E5_TORR: i32 = 3277;

/// The demo's descum left in auto: the chamber's readings are held where the
/// descum is, so nothing here goes to a strike pressure, and there is no
/// plasma to strike (Goal 20).
fn descum() -> String {
    let (_, text) = DEMO_RECIPES.iter().find(|(f, _)| *f == "descum").unwrap();
    assert!(text.contains(r#""match_start": "strike""#));
    text.replace(r#""match_start": "strike""#, r#""match_start": "auto""#)
}

struct Rig {
    gateway: Gateway,
    core: CoreEnd,
    task: CyclicTask<SimBackend>,
    bus: ResolvedBus,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The demo tool with its own files, held pumped down with the turbo at
/// speed and the gate valve open, and the chamber in Behavior.
fn demo(name: &str) -> Rig {
    let bus = resolve(
        "bus.toml",
        &demo_bus_without_plasma(),
        &Catalogue::builtin().unwrap(),
    )
    .unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let sources: Vec<BehaviorSource<'_>> = DEMO_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: "behaviors.json",
            text,
        })
        .collect();
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let policy = Policy::from_toml("access.toml", "", &description).unwrap();
    let (client, mut core) = local::link(description, 64);
    let mut sim = SimBackend::new(&bus, true);
    for (signal, raw) in DEMO_PUMPED {
        sim.force_input(bus.signal(signal).unwrap(), Some(raw));
    }
    // The chamber below the recipes' base pressure, at 1e-5 Torr (1 V).
    sim.force_input(bus.signal("ai.ch1.value").unwrap(), Some(GAUGE_1E5_TORR));
    sim.force_input(bus.signal("ai_apc.pressure").unwrap(), Some(APC_10_MTORR));
    let mut task = CyclicTask::with_behaviors(sim, &bus, &devices, &behaviors, f64::from(HZ));
    task.set_events(core.take_events().unwrap());
    let dir = std::env::temp_dir().join(format!("vc-demo-abort-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    for (file, text) in DEMO_RECIPES {
        std::fs::write(dir.join("recipes").join(format!("{file}.json")), text).unwrap();
    }
    std::fs::write(dir.join("recipes").join("descum.json"), descum()).unwrap();
    let mut gateway = Gateway::new(client, policy, "test", f64::from(HZ));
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
        bus,
        dir,
    };
    r.cycles(60);
    for (name, command) in [
        ("chamber.tmp", DeviceCommand::Start),
        ("chamber.v_gate", DeviceCommand::Open),
    ] {
        let device = r.device(name);
        r.send(Command::Device { device, command });
    }
    r.cycles(200);
    let system = Command::System {
        system: 0,
        mode: Mode::Behavior,
    };
    r.send(system);
    r.cycles(1);
    assert_eq!(r.status("chamber").mode, Mode::Behavior);
    r
}

fn service() -> Session {
    Session::login(Level::Service)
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

    /// Step until `done`, at most `max` cycles; whether it came.
    fn until(&mut self, max: u32, done: impl Fn(&Rig) -> bool) -> bool {
        for _ in 0..max {
            if done(self) {
                return true;
            }
            self.cycles(1);
        }
        done(self)
    }

    fn force(&mut self, signal: &str, raw: Option<i32>) {
        let n = self.bus.signal(signal).unwrap();
        self.task.backend_mut().force_input(n, raw);
    }

    /// As Service, from the Behaviors tab.
    fn send(&mut self, command: Command) {
        self.gateway
            .submit(&service(), Some(Tab::Behaviors), command)
            .unwrap();
    }

    fn device(&self, name: &str) -> DeviceId {
        let devices = &self.gateway.description().devices;
        let n = devices.iter().position(|d| d.name == name).unwrap();
        DeviceId(u16::try_from(n).unwrap())
    }

    fn device_status(&self, name: &str) -> DeviceStatus {
        self.gateway.snapshot().devices[self.device(name).index()]
    }

    fn owner(&self, name: &str) -> (usize, Owner) {
        let owners = &self.gateway.description().owners;
        let n = owners.iter().position(|o| o.name == name).unwrap();
        (n, owners[n].owner)
    }

    fn status(&self, owner: &str) -> OwnerStatus {
        self.gateway.snapshot().owners[self.owner(owner).0]
    }

    fn run(&self, owner: &str) -> RunStatus {
        self.status(owner).run
    }

    fn behavior(&self, owner: &str, name: &str) -> BehaviorId {
        let o = &self.gateway.description().owners[self.owner(owner).0];
        let n = o.behaviors.iter().position(|b| b.name == name).unwrap();
        BehaviorId(u8::try_from(n).unwrap())
    }

    /// The node of `owner`'s running behavior titled `title`.
    fn node(&self, owner: &str, behavior: &str, title: &str) -> usize {
        let o = &self.gateway.description().owners[self.owner(owner).0];
        let b = &o.behaviors[usize::from(self.behavior(owner, behavior).0)];
        b.nodes.iter().position(|t| t == title).unwrap()
    }

    fn act(&mut self, owner: &str, behavior: &str, action: BehaviorAction) {
        let command = Command::Behavior {
            owner: self.owner(owner).1,
            behavior: self.behavior(owner, behavior),
            action,
            recipe: None,
        };
        self.send(command);
    }

    /// Start `behavior` of `owner` on the demo recipe `recipe`, and let
    /// it begin.
    fn start_recipe(&mut self, owner: &str, behavior: &str, recipe: &str) {
        let (o, id) = (self.owner(owner).1, self.behavior(owner, behavior));
        self.gateway
            .start_recipe(&service(), Some(Tab::Behaviors), o, id, recipe, &[])
            .unwrap();
        self.cycles(1);
        self.cycles(1);
        assert_eq!(self.run(owner), RunStatus::Running);
    }

    fn valve(&self, name: &str) -> ValveState {
        match self.device_status(name) {
            DeviceStatus::Valve(v) => v.state,
            other => panic!("not a valve: {other:?}"),
        }
    }

    fn mfc(&self, name: &str) -> (MfcState, f32) {
        match self.device_status(name) {
            DeviceStatus::Mfc(m) => (m.state, m.setpoint),
            other => panic!("not an MFC: {other:?}"),
        }
    }

    fn rf(&self) -> RfState {
        match self.device_status("chamber.rf") {
            DeviceStatus::RfGenerator(rf) => rf.state,
            other => panic!("not an RF generator: {other:?}"),
        }
    }

    fn apc(&self) -> ThrottleValveState {
        match self.device_status("chamber.apc") {
            DeviceStatus::ThrottleValve(t) => t.state,
            other => panic!("not a throttle valve: {other:?}"),
        }
    }

    fn state(&self, owner: &str) -> Option<String> {
        let o = &self.gateway.description().owners[self.owner(owner).0];
        let s = self.status(owner).state?;
        o.states.get(usize::from(s.0)).cloned()
    }

    fn events(&self, event: &str) -> Vec<Value> {
        self.gateway
            .entries()
            .iter()
            .map(|e| serde_json::from_str::<Value>(&e.to_json()).unwrap())
            .filter(|l| l["kind"] == "behavior" && l["event"] == event)
            .collect()
    }

    /// The descum recipe's second step, Descum, with RF on and its time
    /// counting.
    fn in_descum(&mut self) {
        let wait = self.node("chamber", "process", "Step time");
        let counting = move |r: &Rig| {
            let s = r.status("chamber");
            s.step == Some(1) && s.nodes[wait] == vc_bt::NodeStatus::Running
        };
        assert!(
            self.until(30 * HZ, counting),
            "{:?}",
            self.status("chamber")
        );
        assert_eq!(self.rf(), RfState::On);
    }
}

/// Use case 1: Abort during `chamber.vent` closes the vent valve, the
/// run ends Aborted, and the log has who asked.
#[test]
fn an_abort_of_the_vent_closes_the_vent_valve() {
    let mut r = demo("vent");
    r.act("chamber", "vent", BehaviorAction::Start);
    // The turbo pump runs down: its at-speed input goes.
    let down = |r: &Rig| {
        matches!(r.device_status("chamber.tmp"), DeviceStatus::TurboPump(t)
            if t.state == vc_device::TurboState::Decelerating)
    };
    assert!(r.until(10 * HZ, down));
    r.force("di.ch7", Some(0));
    let opened = r.until(20 * HZ, |r| r.valve("chamber.v_vent") == ValveState::Open);
    assert!(
        opened,
        "{:?} {:?}",
        r.status("chamber"),
        r.device_status("chamber.tmp")
    );
    // The gauge is held at 1 mTorr: it waits for 705 Torr.
    assert_eq!(r.run("chamber"), RunStatus::Running);
    r.act("chamber", "vent", BehaviorAction::Abort);
    assert!(r.until(5 * HZ, |r| r.run("chamber") == RunStatus::Aborted));
    assert_eq!(r.valve("chamber.v_vent"), ValveState::Closed);
    assert_eq!(r.status("chamber").mode, Mode::Behavior);
    let aborting = r.events("aborting");
    assert_eq!(aborting.len(), 1);
    assert_eq!(aborting[0]["cause"], "abort");
    assert_eq!(aborting[0]["user"], "service");
    assert_eq!(r.events("aborted").len(), 1);
}

/// Use case 1 and 2: Abort of the process with RF on brings it to rest
/// through its `on_abort`; a turbo fault outside the step's hold does the
/// same, and the run ends Failed with the turbo named.
#[test]
fn an_abort_or_a_fault_brings_the_process_to_rest() {
    let mut r = demo("process-abort");
    r.start_recipe("chamber", "process", "descum");
    r.in_descum();
    r.act("chamber", "process", BehaviorAction::Abort);
    assert!(r.until(10 * HZ, |r| r.run("chamber") == RunStatus::Aborted));
    let rest = |r: &Rig| {
        assert_eq!(r.rf(), RfState::Off);
        assert_eq!(r.mfc("chamber.mfc_ar").1, 0.0);
        assert_eq!(r.mfc("chamber.mfc_o2").1, 0.0);
        assert_eq!(r.valve("chamber.v_ar"), ValveState::Closed);
        assert_eq!(r.valve("chamber.v_o2"), ValveState::Closed);
        assert_eq!(r.apc(), ThrottleValveState::Open);
    };
    rest(&r);
    assert_eq!(r.state("chamber").as_deref(), Some("process_aborted"));
    assert_eq!(r.status("chamber").mode, Mode::Behavior);
    assert_eq!(r.valve("chamber.v_gate"), ValveState::Open, "pumps run on");

    // A turbo fault while it settles, outside the step's hold: both its
    // inputs on at once.
    r.start_recipe("chamber", "process", "descum");
    let settle = r.node("chamber", "process", "Settle");
    assert!(r.until(10 * HZ, |r| r.status("chamber").nodes[settle]
        == vc_bt::NodeStatus::Running));
    r.force("di.ch8", Some(1));
    assert!(r.until(10 * HZ, |r| r.run("chamber") == RunStatus::Failed));
    let status = r.status("chamber");
    assert_eq!(status.aborted_by, Some(AbortCause::DeviceFault));
    assert!(
        matches!(
            status.failure.unwrap().reason,
            FailReason::DeviceFault { device } if device == r.device("chamber.tmp")
        ),
        "{status:?}"
    );
    rest(&r);
    assert_eq!(r.state("chamber").as_deref(), Some("process_aborted"));
}

/// Use case 3: the O2 flow out of tolerance during the descum step holds
/// it: RF off, the flows to zero, the throttle valve open, and the time
/// counted kept. Retry runs the step for the time that was left.
#[test]
fn a_flow_deviation_holds_the_step_and_retry_runs_what_was_left() {
    let mut r = demo("hold");
    r.start_recipe("chamber", "process", "descum");
    r.in_descum();
    r.cycles(23 * HZ);
    // Half the O2 set point comes back.
    r.force("ai_mfc.o2_flow", Some(32767 / 4));
    assert!(r.until(5 * HZ, |r| r.run("chamber") == RunStatus::Held));
    assert!(r.until(5 * HZ, |r| r.status("chamber").held.unwrap().waiting));
    let held = r.status("chamber").held.unwrap();
    assert_eq!((held.retries_left, held.max_retries), (3, 3));
    let counted = held.counted.as_secs_f32();
    assert!((23.0..26.0).contains(&counted), "{counted} s counted");
    assert!(
        matches!(held.failure.reason, FailReason::DeviceFault { device }
            if device == r.device("chamber.mfc_o2")),
        "{held:?}"
    );
    assert_eq!(r.rf(), RfState::Off);
    assert_eq!(r.mfc("chamber.mfc_ar").1, 0.0);
    assert_eq!(r.apc(), ThrottleValveState::Open);
    let logged = r.events("held");
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0]["retries_left"], 3);
    assert_eq!(logged[0]["step"], 2);

    // Nobody answering for 10 minutes changes nothing.
    r.cycles(600 * HZ);
    assert_eq!(r.run("chamber"), RunStatus::Held);
    assert_eq!(r.rf(), RfState::Off);

    // Retry: the flows and the pressure settle, RF comes on, and the step
    // ends after the time that was left.
    r.force("ai_mfc.o2_flow", None);
    r.act("chamber", "process", BehaviorAction::Retry);
    let wait = r.node("chamber", "process", "Step time");
    assert!(r.until(10 * HZ, |r| r.status("chamber").nodes[wait]
        == vc_bt::NodeStatus::Running));
    assert_eq!(r.rf(), RfState::On);
    let mut cycles = 0;
    while r.status("chamber").step == Some(1)
        && r.status("chamber").nodes[wait] == vc_bt::NodeStatus::Running
    {
        r.cycles(1);
        cycles += 1;
        assert!(cycles < 60 * HZ, "the step never ended");
    }
    let left = cycles as f32 / HZ as f32;
    assert!(
        (60.0 - counted - 1.0..60.0 - counted + 1.0).contains(&left),
        "{left} s more after {counted} s"
    );
    let retried = r.events("retried");
    assert_eq!(retried.len(), 1);
    assert_eq!(
        (&retried[0]["retry"], &retried[0]["max_retries"]),
        (&1.into(), &3.into())
    );
    assert!(r.until(30 * HZ, |r| r.run("chamber") == RunStatus::Succeeded));
}

/// Use case 3 for the pressure and the RF power: each out of tolerance
/// during the descum step holds it as the O2 flow does, the device named,
/// and Retry resets the faulted device and runs the time that was left.
#[test]
fn a_pressure_or_power_deviation_holds_the_step_and_retry_runs_what_was_left() {
    for (name, signal, away, back, device) in [
        (
            "pressure",
            "ai_apc.pressure",
            APC_50_MTORR,
            Some(APC_10_MTORR),
            "chamber.apc",
        ),
        ("power", "ai_rf.forward", RF_250_W, None, "chamber.rf"),
    ] {
        let mut r = demo(name);
        r.start_recipe("chamber", "process", "descum");
        r.in_descum();
        r.cycles(23 * HZ);
        r.force(signal, Some(away));
        assert!(
            r.until(10 * HZ, |r| {
                r.status("chamber").held.is_some_and(|h| h.waiting)
            }),
            "{name}: {:?}",
            r.status("chamber")
        );
        let held = r.status("chamber").held.unwrap();
        assert_eq!(held.retries_left, 3, "{name}");
        assert!(
            matches!(held.failure.reason, FailReason::DeviceFault { device: d }
                if d == r.device(device)),
            "{name}: {held:?}"
        );
        let counted = held.counted.as_secs_f32();
        assert!((23.0..26.0).contains(&counted), "{name}: {counted} s");
        // RF off: by `on_hold`, or by its own fault when it is the one
        // that faulted, which `on_hold` passes over.
        assert!(
            matches!(r.rf(), RfState::Off | RfState::Fault),
            "{name}: {:?}",
            r.rf()
        );
        assert_eq!(r.mfc("chamber.mfc_ar").1, 0.0, "{name}");
        assert_eq!(r.mfc("chamber.mfc_o2").1, 0.0, "{name}");

        r.force(signal, back);
        r.act("chamber", "process", BehaviorAction::Retry);
        let wait = r.node("chamber", "process", "Step time");
        assert!(
            r.until(20 * HZ, |r| r.status("chamber").nodes[wait]
                == vc_bt::NodeStatus::Running),
            "{name}: {:?}",
            r.status("chamber")
        );
        assert_eq!(r.rf(), RfState::On, "{name}");
        let mut cycles = 0;
        while r.status("chamber").step == Some(1)
            && r.status("chamber").nodes[wait] == vc_bt::NodeStatus::Running
        {
            r.cycles(1);
            cycles += 1;
            assert!(cycles < 60 * HZ, "{name}: the step never ended");
        }
        let left = cycles as f32 / HZ as f32;
        assert!(
            (60.0 - counted - 1.0..60.0 - counted + 1.0).contains(&left),
            "{name}: {left} s more after {counted} s"
        );
        assert_eq!(r.events("retried").len(), 1, "{name}");
        assert!(r.until(30 * HZ, |r| r.run("chamber") == RunStatus::Succeeded));
    }
}

/// The leak check's `on_abort` opens the gate valve again. When the
/// pressure trips it shut on the way, it will never be open: the abort gives
/// up and ends, with the state unknown and the valve shut.
#[test]
fn an_abort_of_the_leak_check_ends_when_a_trip_shuts_the_gate() {
    let mut r = demo("leak-trip");
    r.act("chamber", "leak_check", BehaviorAction::Start);
    let leak = r.node("chamber", "leak_check", "Leak-up");
    assert!(r.until(20 * HZ, |r| {
        r.status("chamber").nodes[leak] == vc_bt::NodeStatus::Running
    }));
    assert_eq!(r.valve("chamber.v_gate"), ValveState::Closed);

    r.act("chamber", "leak_check", BehaviorAction::Abort);
    assert!(r.until(HZ, |r| r.valve("chamber.v_gate") == ValveState::Opening));
    // 7 V is 10 Torr: the gate's trip closes it.
    r.force("ai.ch1.value", Some(22_937));
    assert!(
        r.until(10 * HZ, |r| !r.run("chamber").is_active()),
        "{:?}",
        r.status("chamber")
    );
    assert_eq!(r.run("chamber"), RunStatus::Failed);
    assert_eq!(r.state("chamber"), None);
    assert_eq!(r.valve("chamber.v_gate"), ValveState::Closed);
}

/// Halt during the descum step leaves every device as it was, and the
/// state `unknown`.
#[test]
fn a_halt_of_the_process_leaves_every_device_as_it_was() {
    let mut r = demo("halt");
    r.start_recipe("chamber", "process", "descum");
    r.in_descum();
    r.act("chamber", "process", BehaviorAction::Halt);
    r.cycles(2);
    assert_eq!(r.run("chamber"), RunStatus::Halted);
    r.cycles(5 * HZ);
    assert_eq!(r.rf(), RfState::On);
    assert_eq!(r.mfc("chamber.mfc_o2"), (MfcState::Controlling, 50.0));
    assert_eq!(r.valve("chamber.v_o2"), ValveState::Open);
    assert_eq!(r.apc(), ThrottleValveState::Controlling);
    assert_eq!(r.state("chamber"), None, "unknown");
    assert!(r.events("aborting").is_empty());
}

/// Use case 3, the last retry: after three, a fourth hold offers only
/// Abort.
#[test]
fn after_three_retries_only_abort_is_left() {
    let mut r = demo("retries");
    r.start_recipe("chamber", "process", "descum");
    r.in_descum();
    for left in (0..=3).rev() {
        r.force("ai_mfc.o2_flow", Some(32767 / 4));
        assert!(r.until(10 * HZ, |r| {
            r.status("chamber").held.is_some_and(|h| h.waiting)
        }));
        assert_eq!(r.status("chamber").held.unwrap().retries_left, left);
        r.force("ai_mfc.o2_flow", None);
        if left == 0 {
            break;
        }
        r.act("chamber", "process", BehaviorAction::Retry);
        let wait = r.node("chamber", "process", "Step time");
        assert!(r.until(10 * HZ, |r| r.status("chamber").nodes[wait]
            == vc_bt::NodeStatus::Running));
    }
    let retry = Command::Behavior {
        owner: r.owner("chamber").1,
        behavior: r.behavior("chamber", "process"),
        action: BehaviorAction::Retry,
        recipe: None,
    };
    let refused = r.gateway.check(&service(), Some(Tab::Behaviors), &retry);
    assert!(refused.unwrap_err().to_string().contains("no retries left"));
    r.act("chamber", "process", BehaviorAction::Abort);
    assert!(r.until(10 * HZ, |r| r.run("chamber") == RunStatus::Aborted));
}

/// Use case 4: the tool's recipe run goes on when its process is
/// aborted: the process's `on_abort` sets `process_aborted`, the tool's
/// selector reads it, and the tool unloads and succeeds.
#[test]
fn the_tool_goes_on_to_unload_when_its_process_is_aborted() {
    let mut r = demo("tool");
    r.start_recipe("tool", "run_recipe", "descum");
    assert!(r.until(30 * HZ, |r| r.run("chamber") == RunStatus::Running
        && r.status("chamber").behavior
            == Some(r.behavior("chamber", "process"))));
    r.in_descum();
    r.act("chamber", "process", BehaviorAction::Abort);
    assert!(r.until(30 * HZ, |r| !r.run("tool").is_active()));
    assert_eq!(r.run("tool"), RunStatus::Succeeded);
    assert_eq!(r.run("chamber"), RunStatus::Succeeded, "the unload ran");
    assert_eq!(r.state("tool").as_deref(), Some("recipe_done"));
    assert_eq!(r.rf(), RfState::Off);
    assert_eq!(r.valve("chamber.v_o2"), ValveState::Closed);
}

/// A device that RF is interlocked on faults with RF on, in a step: RF is off
/// in that same cycle. Since step 25.2 the behavior sees the fault in that cycle
/// and its `on_hold` may send RF off first; the generator's trip then has
/// nothing left to do.
#[test]
fn rf_goes_off_in_the_cycle_the_turbo_faults() {
    let mut r = demo("turbo-fault");
    r.start_recipe("chamber", "process", "descum");
    r.in_descum();
    // No longer at speed.
    r.force("di.ch7", Some(0));
    let mut cycles = 0;
    while !r.device_status("chamber.tmp").is_fault() {
        assert_eq!(r.rf(), RfState::On);
        r.cycles(1);
        cycles += 1;
        assert!(cycles < HZ, "no fault");
    }
    let DeviceStatus::RfGenerator(rf) = r.device_status("chamber.rf") else {
        panic!("an RF generator");
    };
    assert_eq!((rf.state, rf.rf_on), (RfState::Off, false));
}
