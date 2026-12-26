//! The demo tool with simulator faults, through the whole task (Goal 18 step
//! 18.8): its own behaviors and recipes, and the true plant beside what the
//! tool says of it. No run is judged here. Where a test's name or comment
//! says "finding", it pins what the tool does today and not what it should.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::PathBuf;

use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, OwnerStatus, RunStatus};
use vc_api::local::{self, CoreEnd};
use vc_api::{Command, CycleStats, DeviceStatus, Level};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, DEMO_RECIPES, ResolvedBus,
    SimFault, resolve, resolve_behaviors, resolve_devices,
};
use vc_gateway::{Gateway, Library, Policy, RecipeLibrary, Session, Tab};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::{PartKind, PlantDescription, PlantSnapshot, SimBackend};

/// The bus runs at 100 Hz: cycles in a second.
const HZ: u32 = 100;

struct Rig {
    gateway: Gateway,
    core: CoreEnd,
    task: CyclicTask<SimBackend>,
    bus: ResolvedBus,
    plant: PlantDescription,
    now: PlantSnapshot,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn service() -> Session {
    Session::login(Level::Service)
}

/// The demo tool as it starts, the chamber at atmosphere and in Behavior.
fn demo(name: &str) -> Rig {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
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
    let sim = SimBackend::new(&bus, true);
    let plant = sim.describe(&bus);
    let mut task = CyclicTask::with_behaviors(sim, &bus, &devices, &behaviors, f64::from(HZ));
    task.set_events(core.take_events().unwrap());
    let dir = std::env::temp_dir().join(format!("vc-demo-faults-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    for (file, text) in DEMO_RECIPES {
        std::fs::write(dir.join("recipes").join(format!("{file}.json")), text).unwrap();
    }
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
        now: plant.snapshot(),
        plant,
        dir,
    };
    r.cycles(50);
    let mode = Mode::Behavior;
    r.send(Command::System { system: 0, mode });
    r.cycles(1);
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
        self.task.backend_mut().plant(&mut self.now);
    }

    fn seconds(&mut self, s: f32) {
        self.cycles((s * HZ as f32).round() as u32);
    }

    /// Step until `done`, at most `seconds`; how long it took.
    fn until(&mut self, seconds: u32, done: impl Fn(&Rig) -> bool) -> f32 {
        for n in 0..seconds * HZ {
            if done(self) {
                return n as f32 / HZ as f32;
            }
            self.cycles(1);
        }
        panic!("not in {seconds} s: {}", self.line());
    }

    fn send(&mut self, command: Command) {
        let from = Some(Tab::Behaviors);
        self.gateway.submit(&service(), from, command).unwrap();
    }

    /// Set a fault as `--sim-fault` names it.
    fn fault(&mut self, text: &str) {
        let fault = SimFault::parse(text).unwrap();
        let sim = self.task.backend_mut();
        sim.set_named(&self.bus, &[fault]).unwrap();
    }

    fn chamber(&self) -> (usize, Owner) {
        let owners = &self.gateway.description().owners;
        let n = owners.iter().position(|o| o.name == "chamber").unwrap();
        (n, owners[n].owner)
    }

    fn status(&self) -> OwnerStatus {
        self.gateway.snapshot().owners[self.chamber().0]
    }

    fn behavior(&self, name: &str) -> BehaviorId {
        let o = &self.gateway.description().owners[self.chamber().0];
        let n = o.behaviors.iter().position(|b| b.name == name).unwrap();
        BehaviorId(u8::try_from(n).unwrap())
    }

    fn start(&mut self, behavior: &str) {
        let command = Command::Behavior {
            owner: self.chamber().1,
            behavior: self.behavior(behavior),
            action: BehaviorAction::Start,
            recipe: None,
        };
        self.send(command);
        self.cycles(2);
        assert_eq!(self.status().run, RunStatus::Running);
    }

    /// `process` on the descum recipe, with its second step's time
    /// counting, struck and down at its own pressure.
    fn in_process(&mut self) {
        self.start_process("descum");
        self.until(60, |r| r.counting(1));
    }

    fn start_process(&mut self, recipe: &str) {
        let (owner, id) = (self.chamber().1, self.behavior("process"));
        let from = Some(Tab::Behaviors);
        let started = self
            .gateway
            .start_recipe(&service(), from, owner, id, recipe, &[]);
        started.unwrap();
        self.cycles(2);
    }

    /// Whether the node of `process` titled `title` is running.
    fn at(&self, title: &str) -> bool {
        let id = self.behavior("process");
        let b = &self.gateway.description().owners[self.chamber().0].behaviors[usize::from(id.0)];
        let node = b.nodes.iter().position(|t| t == title).unwrap();
        self.status().nodes[node] == vc_bt::NodeStatus::Running
    }

    /// Whether the time of step `step` of `process` is counting.
    fn counting(&self, step: u8) -> bool {
        self.status().step == Some(step) && self.at("Step time")
    }

    /// Where the load and the tune capacitor truly are, in %.
    fn capacitors(&self) -> (f64, f64) {
        let at = |name| self.truth(PartKind::MatchCapacitor, name, "position");
        (at("ai_m.load"), at("ai_m.tune"))
    }

    /// Whether the plasma is truly lit.
    fn lit(&self) -> bool {
        self.truth(PartKind::Plasma, "do.ch6", "lit") > 0.5
    }

    fn retry(&mut self) {
        let command = Command::Behavior {
            owner: self.chamber().1,
            behavior: self.behavior("process"),
            action: BehaviorAction::Retry,
            recipe: None,
        };
        self.send(command);
    }

    fn pumped(&mut self) {
        self.start("pump_down");
        self.until(120, |r| !r.status().run.is_active());
        assert_eq!(self.status().run, RunStatus::Succeeded);
        self.seconds(10.0);
    }

    /// The system's state, `None` for unknown.
    fn state(&self) -> Option<&str> {
        let o = &self.gateway.description().owners[self.chamber().0];
        let s = self.status().state?;
        o.states.get(usize::from(s.0)).map(String::as_str)
    }

    fn truth(&self, kind: PartKind, name: &str, truth: &str) -> f64 {
        self.now.values[self.plant.value(kind, name, truth).unwrap()]
    }

    /// The chamber's true pressure in Torr.
    fn pressure(&self) -> f64 {
        self.truth(PartKind::Chamber, "ai.ch1.value", "pressure")
    }

    /// Whether the valve on `output` is truly off its seat.
    fn open(&self, output: &str) -> bool {
        self.truth(PartKind::Valve, output, "position") > 0.0
    }

    /// The state of a device of the chamber, in words.
    fn device(&self, name: &str) -> String {
        let name = format!("chamber.{name}");
        let devices = &self.gateway.description().devices;
        let n = devices.iter().position(|d| d.name == name).unwrap();
        let text = |state: &dyn std::fmt::Debug, fault: Option<&dyn std::fmt::Debug>| match fault {
            Some(fault) => format!("{state:?} {fault:?}"),
            None => format!("{state:?}"),
        };
        macro_rules! of {
            ($d:expr) => {
                text(
                    &$d.state,
                    $d.fault.as_ref().map(|f| f as &dyn std::fmt::Debug),
                )
            };
        }
        match self.gateway.snapshot().devices[n] {
            DeviceStatus::Valve(d) => of!(d),
            DeviceStatus::TurboPump(d) => of!(d),
            DeviceStatus::Mfc(d) => of!(d),
            DeviceStatus::RfGenerator(d) => of!(d),
            DeviceStatus::ThrottleValve(d) => of!(d),
            DeviceStatus::RfMatch(d) => of!(d),
            other => format!("{other:?}"),
        }
    }

    /// Everything of the chamber that a person would look at.
    fn line(&self) -> String {
        let s = self.status();
        let mut out = format!(
            "{:?} step {:?} held {} state {:?} failure {:?}",
            s.run,
            s.step,
            s.held.is_some(),
            self.state(),
            s.failure.map(|f| f.reason)
        );
        for d in [
            "v_rough", "v_gate", "v_fore", "v_vent", "v_ar", "v_o2", "tmp", "mfc_ar", "mfc_o2",
            "match", "rf", "apc",
        ] {
            out += &format!(" | {d} {}", self.device(d));
        }
        out
    }
}

/// 5 Torr·l/s is more than the turbo's 2: past 0.1 Torr the gate's trip
/// closes it, and the state is unknown.
#[test]
fn a_large_leak_at_high_vacuum_closes_the_gate() {
    let mut r = demo("leak-5");
    r.pumped();
    r.fault("ai.ch1.value:leak=5");
    let tripped = r.until(5, |r| r.device("v_gate") != "Open");
    assert!((0.5..1.0).contains(&tripped), "{tripped} s");
    assert!((0.1..0.12).contains(&r.pressure()), "{}", r.pressure());
    r.until(2, |r| r.device("v_gate") == "Closed");
    assert!(!r.open("do.ch2"));
    assert_eq!((r.state(), r.device("tmp").as_str()), (None, "AtSpeed"));
}

/// Finding: 1 Torr·l/s settles near 4 mTorr, 400 times the base pressure,
/// and the chamber still says `high_vacuum`. For the state definitions goal.
#[test]
fn finding_a_small_leak_leaves_the_state_at_high_vacuum() {
    let mut r = demo("leak-1");
    r.pumped();
    r.fault("ai.ch1.value:leak=1");
    r.seconds(60.0);
    assert!((r.pressure() / 4e-3 - 1.0).abs() < 0.05, "{}", r.pressure());
    assert_eq!(r.device("v_gate"), "Open");
    assert_eq!(r.state(), Some("high_vacuum"));
}

#[test]
fn a_roughing_valve_stuck_either_way_fails_the_pump_down() {
    let mut r = demo("stuck-shut");
    r.fault("do.ch1:stuck");
    r.start("pump_down");
    let failed = r.until(10, |r| r.status().run == RunStatus::Failed);
    assert!((1.9..2.2).contains(&failed), "{failed} s");
    assert_eq!(r.device("v_rough"), "Fault OpenTimeout");
    assert!(r.pressure() > 759.0 && r.state().is_none());

    // Open: it is found when it should close, and the foreline valve and
    // the turbo are never started.
    let mut r = demo("stuck-open");
    r.start("pump_down");
    r.seconds(5.0);
    r.fault("do.ch1:stuck");
    r.until(60, |r| r.status().run == RunStatus::Failed);
    assert_eq!(r.device("v_rough"), "Fault CloseTimeout");
    assert!(r.open("do.ch1") && !r.open("do_h2.ch3") && r.state().is_none());
    assert_eq!(r.truth(PartKind::Pump, "do.ch5", "speed"), 0.0);
}

#[test]
fn a_stalled_turbo_fails_the_pump_down_with_the_gate_shut() {
    let mut r = demo("stalled");
    r.fault("do.ch5:stalled");
    r.start("pump_down");
    r.until(120, |r| r.device("tmp") == "Accelerating");
    let failed = r.until(30, |r| r.status().run == RunStatus::Failed);
    assert!((14.9..15.2).contains(&failed), "{failed} s");
    assert_eq!(r.device("tmp"), "Fault AccelTimeout");
    assert!(!r.open("do.ch2") && r.state().is_none());
}

/// Finding: a gauge at 0 V reads as its lowest pressure, so with it dead the
/// gate's trip never comes. The turbo is left open to 9 Torr at full speed,
/// and the chamber says `high_vacuum`. The capacitance manometer sees it; the
/// gate's interlock does not ask that one. (Goal 16 found the gauge.)
#[test]
fn finding_a_dead_gauge_hides_a_leak_from_the_gate() {
    let mut r = demo("dead");
    r.pumped();
    r.fault("ai.ch1.value:dead");
    r.seconds(5.0);
    assert_eq!(r.state(), Some("high_vacuum"));
    r.fault("ai.ch1.value:leak=5");
    r.seconds(60.0);
    assert!((8.0..10.0).contains(&r.pressure()), "{}", r.pressure());
    assert!(r.open("do.ch2"));
    assert_eq!(r.device("tmp"), "AtSpeed");
    assert_eq!(r.truth(PartKind::Pump, "do.ch5", "speed"), 1.0);
    assert_eq!(r.state(), Some("high_vacuum"));
}

/// Air lost in the process: RF goes off in the cycle the gate leaves its
/// open switch, and the step is held.
///
/// Finding: the foreline and oxygen valves have no switches. They are shut,
/// the tool shows them open, and the turbo runs on with its foreline shut.
/// Their outputs stay on, so when the air is back they open by themselves.
#[test]
fn finding_air_lost_in_the_process_is_not_seen_on_valves_without_switches() {
    let mut r = demo("air");
    r.pumped();
    r.in_process();
    r.seconds(5.0);
    r.fault("plant:air_lost");
    let off = r.until(5, |r| r.device("rf") == "Off");
    assert!(off < 0.15, "{off} s");
    r.until(5, |r| r.status().held.is_some_and(|h| h.waiting));
    assert_eq!(r.status().run, RunStatus::Held);
    assert_eq!(r.device("v_gate"), "Fault PositionLost");
    assert_eq!(r.device("v_ar"), "Fault PositionLost");
    assert_eq!(
        (r.device("mfc_ar"), r.device("mfc_o2")),
        ("Idle".into(), "Idle".into())
    );
    assert_eq!(r.state(), None);
    r.seconds(5.0);
    for (output, name) in [("do_h2.ch3", "v_fore"), ("do.ch4", "v_o2")] {
        assert!(!r.open(output));
        assert_eq!(r.device(name), "Open");
    }
    assert_eq!(r.device("tmp"), "AtSpeed");

    r.task.backend_mut().clear_faults();
    r.seconds(1.0);
    assert!(r.open("do_h2.ch3") && r.open("do.ch4"));
    // The gate and the argon valve, which faulted, stay shut.
    assert!(!r.open("do.ch2") && !r.open("do.ch3"));
}

/// The oxide etch (Goal 19): its first step holds the match at 45 % and
/// 58 %, RF comes on there, and after the strike time the match tunes with
/// RF on. The next step finds RF on and leaves the match in auto.
#[test]
fn a_strike_brings_rf_on_with_the_match_held_and_lets_it_go() {
    let mut r = demo("strike");
    r.pumped();
    r.start_process("oxide_etch");
    r.until(60, |r| r.at("Strike time"));
    assert_eq!(
        (r.device("match"), r.device("rf")),
        ("Holding".into(), "On".into())
    );
    let (load, tune) = r.capacitors();
    assert!(
        (load - 45.0).abs() < 2.1 && (tune - 58.0).abs() < 2.1,
        "{load} {tune}"
    );
    let held = r.until(5, |r| r.device("match") == "Auto");
    assert!((1.9..2.1).contains(&held), "{held} s");
    // On from here to the end of the etch, in both steps.
    r.until(5, |r| r.counting(0));
    while r.status().step == Some(0) || !r.counting(1) {
        assert_eq!(
            (r.device("match"), r.device("rf")),
            ("Auto".into(), "On".into())
        );
        r.cycles(1);
        if r.device("rf") == "Ramping" {
            r.until(2, |r| r.device("rf") == "On");
        }
    }
    r.seconds(2.0);
    let (load, tune) = r.capacitors();
    assert!(
        (load - 42.0).abs() < 0.1 && (tune - 61.0).abs() < 0.1,
        "{load} {tune}"
    );
    r.until(90, |r| r.status().run == RunStatus::Succeeded);
    assert_eq!(
        (r.device("match"), r.device("rf")),
        ("Auto".into(), "Off".into())
    );
}

/// Aborted in the strike, the match is let go once RF is off.
#[test]
fn an_abort_in_the_strike_lets_the_match_go() {
    let mut r = demo("strike-abort");
    r.pumped();
    r.start_process("oxide_etch");
    r.until(60, |r| r.at("Strike time"));
    let command = Command::Behavior {
        owner: r.chamber().1,
        behavior: r.behavior("process"),
        action: BehaviorAction::Abort,
        recipe: None,
    };
    r.send(command);
    r.until(2, |r| r.device("match") == "Auto");
    assert_eq!(r.device("rf"), "Off");
    r.until(20, |r| r.status().run == RunStatus::Aborted);
    assert_eq!(r.state(), Some("process_aborted"));
}

/// A capacitor that sticks on its way to the strike: the match faults, RF
/// never comes on, and the step is held. Freed, Retry strikes again.
#[test]
fn a_match_that_does_not_arrive_holds_the_step_before_rf() {
    let mut r = demo("strike-stuck");
    r.pumped();
    r.fault("ai_m.load:stuck");
    r.start_process("oxide_etch");
    while r.status().held.is_none_or(|h| !h.waiting) {
        r.cycles(1);
        assert_eq!(r.device("rf"), "Off", "{}", r.line());
        assert_ne!(r.status().run, RunStatus::Failed, "{}", r.line());
    }
    assert_eq!(r.device("match"), "Fault MoveTimeout");
    assert_eq!(r.status().run, RunStatus::Held);
    r.task.backend_mut().clear_faults();
    let command = Command::Behavior {
        owner: r.chamber().1,
        behavior: r.behavior("process"),
        action: BehaviorAction::Retry,
        recipe: None,
    };
    r.send(command);
    r.until(30, |r| r.at("Strike time"));
    assert_eq!(
        (r.device("match"), r.device("rf")),
        ("Holding".into(), "On".into())
    );
}

/// A match that does not tune with a plasma far from it, set before the
/// strike or in the descum: the plasma goes out, the generator faults on
/// reflected power, and the step is held (Goal 11).
#[test]
fn a_match_that_does_not_tune_holds_the_step() {
    for early in [true, false] {
        let mut r = demo(if early { "no-auto" } else { "no-auto-late" });
        r.pumped();
        if early {
            r.fault("relay_m.ch1:no_auto");
            r.fault("ai_m.load:matched_pct=80");
            r.start_process("descum");
        } else {
            r.in_process();
            r.seconds(5.0);
            assert_eq!(r.device("rf"), "On");
            r.fault("relay_m.ch1:no_auto");
            r.seconds(5.0);
            assert_eq!(r.device("rf"), "On", "it is tuned, and stays there");
            assert!(r.lit());
            r.fault("ai_m.load:matched_pct=80");
        }
        r.until(60, |r| r.status().held.is_some_and(|h| h.waiting));
        assert_eq!(r.device("rf"), "Fault ReflectedHigh", "early {early}");
        assert_eq!(r.device("match"), "Auto");
        assert_eq!(r.status().run, RunStatus::Held);
        assert_eq!(r.status().step, Some(1));
        assert!(!r.lit());
    }
}

/// Both recipes as shipped light where they strike, stay lit to their end,
/// and succeed (Goal 20).
#[test]
fn both_recipes_strike_and_stay_lit() {
    for (recipe, strike) in [("descum", 1), ("oxide_etch", 0)] {
        let mut r = demo(&format!("lit-{recipe}"));
        r.pumped();
        r.start_process(recipe);
        r.until(60, |r| r.counting(strike));
        assert!(r.lit(), "{recipe}");
        while r.device("rf") != "Off" {
            assert!(r.lit(), "{recipe}: {}", r.line());
            r.cycles(1);
        }
        r.until(10, |r| r.status().run == RunStatus::Succeeded);
        assert!(!r.lit());
    }
}

/// A strike that does not light, for whatever reason, is held in the step it
/// strikes in, with RF off and the match let go.
#[test]
fn a_strike_that_does_not_light_is_held_in_its_step() {
    for (recipe, strike) in [("descum", 1), ("oxide_etch", 0)] {
        for fault in ["do.ch6:dark", "do.ch6:strikes_at=0.03"] {
            let mut r = demo(&format!("dark-{recipe}-{}", fault.len()));
            r.pumped();
            r.fault(fault);
            r.start_process(recipe);
            r.until(60, |r| r.status().held.is_some_and(|h| h.waiting));
            assert_eq!(r.status().step, Some(strike), "{recipe} {fault}");
            assert_eq!(r.device("rf"), "Fault ReflectedHigh");
            assert_eq!(r.device("match"), "Auto");
            // With the fault gone, Retry strikes again.
            r.task.backend_mut().clear_faults();
            r.retry();
            r.until(30, |r| r.counting(strike));
            assert!(r.lit(), "{recipe} {fault}");
        }
    }
}

/// A step held with RF off strikes again on Retry, at its strike pressure,
/// also one that was reached with RF on; then it goes on at its own (D200).
#[test]
fn retry_strikes_again_before_the_steps_own_pressure() {
    for (recipe, step, own) in [("descum", 1, 10.0), ("oxide_etch", 1, 20.0)] {
        let mut r = demo(&format!("retry-{recipe}"));
        r.pumped();
        r.start_process(recipe);
        r.until(60, |r| r.counting(step));
        r.seconds(3.0);
        r.fault("ai_rf.forward:no_forward");
        r.until(20, |r| r.status().held.is_some_and(|h| h.waiting));
        assert!(!r.lit());
        r.task.backend_mut().clear_faults();
        r.retry();
        r.until(30, |r| r.at("Strike time"));
        let mtorr = r.pressure() * 1000.0;
        assert!((mtorr - 20.0).abs() < 1.5, "{recipe}: {mtorr} mTorr");
        r.until(20, |r| r.counting(step));
        let mtorr = r.pressure() * 1000.0;
        assert!((mtorr - own).abs() < 1.5, "{recipe}: {mtorr} mTorr");
        assert!(r.lit(), "{recipe}");
        r.until(90, |r| r.status().run == RunStatus::Succeeded);
    }
}

/// A chamber that does not get to the strike pressure: the step is held with
/// the match, and RF never comes on.
#[test]
fn a_strike_pressure_that_is_not_reached_keeps_rf_off() {
    let mut r = demo("strike-pressure");
    r.pumped();
    r.start_process("descum");
    r.until(60, |r| r.counting(0));
    r.fault("ai_apc.position:stuck");
    while r.status().held.is_none_or(|h| !h.waiting) {
        assert_eq!(r.device("rf"), "Off", "{}", r.line());
        r.cycles(1);
    }
    assert_eq!(r.status().step, Some(1));
    assert_eq!(r.device("match"), "Auto");
}

/// The bus lost in the process: the run is halted, every device is in
/// fault, every valve shuts and the power goes, and nothing comes back.
#[test]
fn the_bus_lost_in_the_process_leaves_everything_off() {
    let mut r = demo("bus");
    r.pumped();
    r.in_process();
    r.seconds(5.0);
    assert!(r.truth(PartKind::Rf, "ai_rf.forward", "forward") > 1.0);
    r.fault("bus:lost");
    let halted = r.until(1, |r| r.status().run == RunStatus::Halted);
    assert!((0.02..0.05).contains(&halted), "{halted} s");
    let rest = |r: &Rig| {
        for part in r.plant.parts.iter().filter(|p| p.kind == PartKind::Valve) {
            assert!(!r.open(&part.name), "{}", part.name);
        }
        assert!(r.truth(PartKind::Rf, "ai_rf.forward", "forward") < 0.01);
        assert_eq!(r.truth(PartKind::Pump, "do.ch5", "speed"), 0.0);
        assert_eq!(r.device("v_gate"), "Fault IoInvalid");
        assert_eq!((r.state(), r.status().mode), (None, Mode::Manual));
    };
    r.seconds(5.0);
    rest(&r);
    assert_eq!(r.gateway.snapshot().bus_losses, 1);
    r.task.backend_mut().clear_faults();
    r.seconds(20.0);
    assert!(r.gateway.snapshot().bus.is_operational());
    rest(&r);
}

/// The same faults at the same times give the same run, cycle for cycle,
/// through the whole task.
#[test]
fn a_run_with_timed_faults_is_the_same_every_time() {
    let trace = |name: &str| {
        let mut r = demo(name);
        let faults = ["ai.ch1.value:offset_v=0.2@3", "do.ch1:slow=3@10"];
        let faults = faults.map(|t| SimFault::parse(t).unwrap());
        r.task.backend_mut().set_named(&r.bus, &faults).unwrap();
        r.start("pump_down");
        let mut seen = Vec::new();
        for _ in 0..50 * HZ {
            r.cycles(1);
            seen.push((r.now.clone(), r.line()));
        }
        assert_eq!(r.now.faults.iter().flatten().count(), 2);
        seen
    };
    assert!(trace("same-1") == trace("same-2"));
}
