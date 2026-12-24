//! A behavior on the bench (Goal 7 step 7.10): the bench as a small tool
//! (`tools/bench/small-tool/devices.toml` on `tools/bench/mfc/bus.toml`) runs the
//! behaviors of `tools/bench/small-tool/behaviors/bench.json`, and from Goal 9 step
//! 9.10 its recipe behavior on `tools/bench/small-tool/recipes/flow_steps.json`,
//! and from Goal 11 step 11.13 `hold_cycle`, held and retried.
//!
//! On the simulator it runs with every `cargo test`. On the real bus it is
//! ignored by default; run it on the target with the bench wiring of Goal 4
//! step 4.11 (the `ao.ch1` to `ai.ch1` loopback plays the MFC,
//! `do.ch3` to `di.ch3` plays v1's closed switch, and `relay.ch2` to
//! `di.ch6` plays the turbo's at speed):
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_behavior \
//!     -- --ignored --test-threads 1 --nocapture
//! ```
//!
//! With `VC_BENCH_BUS=<bus file>`, it uses that bus file in place of
//! `tools/bench/mfc/bus.toml`, for a rail that differs from it.
//!
//! v2 has no switches and takes its travel time, so nothing has to be
//! played while a behavior runs; v1's closed switch is held on so v1 does
//! not fault, which would fail every behavior of the system (D76).

#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::behavior::{
    BehaviorAction, BehaviorId, Load, Mode, Owner, OwnerStatus, RecipeEntry, RecipeKey, RunStatus,
};
use vc_api::{Command, CycleStats, DeviceStatus, OutputMode, SignalId, Snapshot};
use vc_config::{
    BENCH_BEHAVIORS, BENCH_MFC_CONFIG, BENCH_RECIPES, BENCH_TOOL_DEVICES, BehaviorSource,
    Catalogue, ResolvedBehaviors, ResolvedBus, ResolvedDevices, resolve, resolve_behaviors,
    resolve_devices,
};
use vc_device::{MfcState, TurboState, ValveState};
use vc_io::{IoBackend, describe_tool};
use vc_rt::CyclicTask;

const CYCLE: Duration = Duration::from_millis(10);
const BENCH: Owner = Owner::System(0);
/// The bench system's place in the snapshot: the tool comes first.
const BENCH_STATUS: usize = 1;

struct Tool {
    bus: ResolvedBus,
    devices: ResolvedDevices,
    behaviors: ResolvedBehaviors,
}

fn tool() -> Tool {
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    // `VC_BENCH_BUS` names another bus file for a rail that differs from
    // tools/bench/mfc/bus.toml, such as one with a terminal taken out.
    let bus = match std::env::var("VC_BENCH_BUS") {
        Ok(path) => {
            let text = std::fs::read_to_string(&path).expect("VC_BENCH_BUS");
            resolve(&path, &text, &catalogue).expect("bus file")
        }
        Err(_) => resolve("bench-mfc.toml", BENCH_MFC_CONFIG, &catalogue).expect("bus file"),
    };
    let devices =
        resolve_devices("bench-tool-devices.toml", BENCH_TOOL_DEVICES, &bus).expect("devices");
    let sources: Vec<BehaviorSource<'_>> = BENCH_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: owner,
            text,
        })
        .collect();
    let behaviors = resolve_behaviors(&sources, &devices, &bus).expect("behaviors");
    Tool {
        bus,
        devices,
        behaviors,
    }
}

struct Rig<B: IoBackend> {
    tool: Tool,
    task: CyclicTask<B>,
    snap: Snapshot,
    /// On the real bus each cycle waits for its place on a 10 ms grid;
    /// the simulator's bus time counts cycles and needs no waiting.
    real: bool,
    next: Instant,
}

impl<B: IoBackend> Rig<B> {
    fn new(tool: Tool, backend: B, real: bool) -> Self {
        let description = describe_tool(&tool.bus, &tool.devices, &tool.behaviors);
        let task =
            CyclicTask::with_behaviors(backend, &tool.bus, &tool.devices, &tool.behaviors, 100.0);
        let mut rig = Rig {
            snap: Snapshot::for_description(&description),
            tool,
            task,
            real,
            next: Instant::now(),
        };
        // Operational and quiet, with v1's closed switch played on. As on
        // the valve test, the first cycles after opening the master can
        // cost a bus loss, which faults v1; wait that out and reset it.
        let give_up = Instant::now() + Duration::from_secs(15);
        let closed = rig.id("do.ch3");
        let mut quiet = 0;
        let mut losses = 0;
        while quiet < 100 {
            assert!(Instant::now() < give_up, "the bus never settled");
            rig.step(&[Command::SetDigital {
                signal: closed,
                mode: OutputMode::Manual { on: true },
            }]);
            if rig.snap.bus.is_operational() && rig.snap.bus_losses == losses {
                quiet += 1;
            } else {
                quiet = 0;
                losses = rig.snap.bus_losses;
            }
        }
        if rig.valve(0) == ValveState::Fault {
            rig.step(&[Command::Device {
                device: vc_api::DeviceId(0),
                command: vc_api::DeviceCommand::Reset,
            }]);
        }
        rig.wait_for(Duration::from_secs(3), "v1 closed", |r| {
            r.valve(0) == ValveState::Closed
        });
        rig
    }

    fn id(&self, name: &str) -> SignalId {
        SignalId(u16::try_from(self.tool.bus.signal(name).expect("signal")).unwrap())
    }

    fn step(&mut self, commands: &[Command]) {
        self.task.step(
            commands.iter().copied().map(vc_api::Request::from),
            CycleStats::default(),
            &mut self.snap,
            &mut vc_api::Discard,
        );
        if self.real {
            self.next += CYCLE;
            sleep(self.next.saturating_duration_since(Instant::now()));
        }
    }

    fn run(&mut self, cycles: u32) {
        for _ in 0..cycles {
            self.step(&[]);
        }
    }

    fn bench(&self) -> OwnerStatus {
        self.snap.owners[BENCH_STATUS]
    }

    fn state(&self) -> &str {
        let owner = &self.tool.behaviors.owners[BENCH_STATUS];
        self.bench()
            .state
            .map_or("unknown", |s| owner.states[usize::from(s.0)].as_str())
    }

    /// Device `n`, which must be a valve.
    fn valve(&self, n: usize) -> ValveState {
        match self.snap.devices[n] {
            DeviceStatus::Valve(v) => v.state,
            other => panic!("not a valve: {other:?}"),
        }
    }

    fn turbo(&self) -> vc_device::TurboState {
        match self.snap.devices[4] {
            DeviceStatus::TurboPump(t) => t.state,
            other => panic!("not a turbo pump: {other:?}"),
        }
    }

    /// Play an output no device owns, such as a relay wired to an input.
    fn play(&mut self, name: &str, on: bool) {
        let signal = self.id(name);
        self.step(&[Command::SetDigital {
            signal,
            mode: OutputMode::Manual { on },
        }]);
    }

    fn mfc(&self) -> vc_device::MfcStatus {
        match self.snap.devices[3] {
            DeviceStatus::Mfc(m) => m,
            other => panic!("not an MFC: {other:?}"),
        }
    }

    /// Step until `done`, failing after `limit` of bus time.
    fn wait_for(&mut self, limit: Duration, what: &str, mut done: impl FnMut(&Self) -> bool) {
        let cycles = limit.as_millis() / CYCLE.as_millis();
        for _ in 0..cycles {
            if done(self) {
                return;
            }
            self.step(&[]);
        }
        panic!("{what}: gave up; {:?}", self.bench());
    }

    fn behavior(&mut self, name: &str, action: BehaviorAction) {
        self.behavior_on(name, action, None);
    }

    fn behavior_on(&mut self, name: &str, action: BehaviorAction, recipe: Option<RecipeKey>) {
        let n = self.tool.behaviors.owners[BENCH_STATUS]
            .behaviors
            .iter()
            .position(|b| b.name == name)
            .expect("a bench behavior");
        self.step(&[Command::Behavior {
            owner: BENCH,
            behavior: BehaviorId(u8::try_from(n).unwrap()),
            action,
            recipe,
        }]);
    }

    /// Check recipe `name` of the bench's and load it into the bench's
    /// slot under `key`, as the gateway does before a start.
    fn load_recipe(&mut self, name: &str, key: RecipeKey) {
        let text = BENCH_RECIPES
            .iter()
            .find(|(n, _)| *n == name)
            .expect("a bench recipe")
            .1;
        let def = vc_config::parse_recipe(text).expect("parses");
        let checked = vc_config::check_recipe(&def, &self.tool.behaviors).expect("valid");
        let mut load = Load {
            version: 1,
            entries: Vec::new(),
            states: Vec::new(),
            recipes: vec![RecipeEntry {
                system: 0,
                table: checked.table(key),
            }],
            settings: Vec::new(),
            result: None,
        };
        self.task.load(&mut load);
        assert_eq!(load.result, Some(Ok(())));
    }
}

impl<B: IoBackend> Drop for Rig<B> {
    fn drop(&mut self) {
        for _ in 0..3 {
            self.task
                .shutdown_step(CycleStats::default(), &mut self.snap);
            if self.real {
                sleep(CYCLE);
            }
        }
    }
}

/// Exercise once, then cycle and stop it, then rest, then a recipe, then
/// spin the turbo, then hold, retry, and abort: what each does to the
/// outputs, the system's state, and how each ends.
fn run_the_bench_behaviors<B: IoBackend>(rig: &mut Rig<B>) {
    let v2_out = rig.id("do.ch5");
    let start = rig.snap.rejected_commands;
    // In Manual a behavior is refused.
    rig.behavior("exercise", BehaviorAction::Start);
    rig.step(&[]);
    assert_eq!(rig.bench().run, RunStatus::Idle);
    assert_eq!(rig.snap.rejected_commands, start + 1);

    rig.step(&[Command::System {
        system: 0,
        mode: Mode::Behavior,
    }]);
    assert_eq!(rig.bench().mode, Mode::Behavior);

    rig.behavior("exercise", BehaviorAction::Start);
    assert_eq!(rig.bench().run, RunStatus::Running);
    assert_eq!(rig.state(), "exercising");
    let (mut v2_on, mut flowed) = (false, false);
    rig.wait_for(Duration::from_secs(10), "exercise", |r| {
        v2_on |= r.snap.is_on(v2_out);
        flowed |= r.mfc().state == MfcState::Controlling
            && r.mfc().flow.is_some_and(|f| (f - 100.0).abs() < 2.0);
        r.bench().run != RunStatus::Running
    });
    assert_eq!(rig.bench().run, RunStatus::Succeeded, "{:?}", rig.bench());
    assert!(v2_on, "v2 was opened");
    assert!(flowed, "the MFC controlled at 100 sccm");
    assert_eq!(rig.state(), "stopped");
    assert_eq!(rig.valve(1), ValveState::Closed);
    assert_eq!(rig.mfc().state, MfcState::Idle);

    // Cycle: two whole rounds, each opening and closing v2 and stepping
    // the MFC from 100 to 200 sccm, then Stop.
    rig.behavior("cycle", BehaviorAction::Start);
    let mut opened = 0;
    let mut was_on = false;
    rig.wait_for(Duration::from_secs(15), "two rounds", |r| {
        let on = r.snap.is_on(v2_out);
        opened += usize::from(on && !was_on);
        was_on = on;
        opened >= 3
    });
    assert_eq!(rig.bench().run, RunStatus::Running);
    assert_eq!(rig.state(), "cycling");
    rig.behavior("cycle", BehaviorAction::Halt);
    assert_eq!(rig.bench().run, RunStatus::Halted);

    // Rest: the flow off and v2 closed, from wherever cycle stopped.
    rig.behavior("rest", BehaviorAction::Start);
    rig.wait_for(Duration::from_secs(10), "rest", |r| {
        r.bench().run != RunStatus::Running
    });
    assert_eq!(rig.bench().run, RunStatus::Succeeded, "{:?}", rig.bench());
    assert_eq!(rig.state(), "stopped");
    assert!(!rig.snap.is_on(v2_out));
    assert_eq!(rig.mfc().state, MfcState::Idle);

    // A recipe (Goal 9): flow_steps' three steps, 100, 200, and 50 sccm,
    // v2 open, closed, open, round to the first again; then Stop, and
    // rest.
    rig.load_recipe("flow_steps", RecipeKey(1));
    rig.behavior_on("recipe", BehaviorAction::Start, Some(RecipeKey(1)));
    assert_eq!(rig.bench().run, RunStatus::Running, "{:?}", rig.bench());
    // Each step as its wait runs: its flow controlling, v2 moved.
    let wait = rig.tool.behaviors.owners[BENCH_STATUS]
        .behaviors
        .iter()
        .find(|b| b.name == "recipe")
        .and_then(|b| b.titles.iter().position(|t| t == "Step time"))
        .expect("the step's wait");
    let mut seen: Vec<(u8, f32, bool)> = Vec::new();
    rig.wait_for(Duration::from_secs(20), "a round and the next", |r| {
        let s = r.bench();
        if let Some(step) = s.step
            && s.nodes[wait] == vc_bt::NodeStatus::Running
            && seen.last().map(|x| x.0) != Some(step)
        {
            seen.push((step, r.mfc().setpoint, r.snap.is_on(v2_out)));
        }
        seen.len() >= 4
    });
    assert_eq!(rig.state(), "running_recipe");
    assert_eq!(rig.bench().recipe, Some(RecipeKey(1)));
    assert_eq!(rig.bench().steps, 3);
    assert_eq!(
        seen,
        [
            (0, 100.0, true),
            (1, 200.0, false),
            (2, 50.0, true),
            (0, 100.0, true)
        ],
        "each step's flow and v2, and round again"
    );
    rig.behavior("recipe", BehaviorAction::Halt);
    assert_eq!(rig.bench().run, RunStatus::Halted);
    rig.behavior("rest", BehaviorAction::Start);
    rig.wait_for(Duration::from_secs(10), "rest after the recipe", |r| {
        r.bench().run != RunStatus::Running
    });
    assert_eq!(rig.bench().run, RunStatus::Succeeded, "{:?}", rig.bench());

    // Spin: the turbo's at-speed input is played from relay.ch2 once the
    // behavior has started it, and released once it is stopping.
    rig.behavior("spin", BehaviorAction::Start);
    rig.wait_for(Duration::from_secs(2), "accelerating", |r| {
        r.turbo() == TurboState::Accelerating
    });
    assert_eq!(rig.state(), "spinning");
    rig.run(20);
    rig.play("relay.ch2", true);
    rig.wait_for(Duration::from_secs(3), "decelerating", |r| {
        r.turbo() == TurboState::Decelerating
    });
    rig.play("relay.ch2", false);
    rig.wait_for(Duration::from_secs(5), "spin", |r| {
        r.bench().run != RunStatus::Running
    });
    assert_eq!(rig.bench().run, RunStatus::Succeeded, "{:?}", rig.bench());
    assert_eq!(rig.turbo(), TurboState::Stopped);
    assert_eq!(rig.state(), "stopped");

    // Hold every 10 s (Goal 11 step 11.13): a pass flows 100 sccm through
    // v2 for 10 s counted, then fails, so it holds with the flow off and
    // v2 closed. Retry runs a whole pass again, and Abort ends it at rest.
    rig.behavior("hold_cycle", BehaviorAction::Start);
    assert_eq!(rig.state(), "hold_cycling");
    let mut flowed = false;
    rig.wait_for(Duration::from_secs(20), "the first hold", |r| {
        flowed |= r.mfc().state == MfcState::Controlling && r.snap.is_on(v2_out);
        r.bench().held.is_some_and(|h| h.waiting)
    });
    assert!(flowed, "the pass flowed with v2 open");
    assert_eq!(rig.bench().run, RunStatus::Held);
    assert_eq!(rig.bench().held.map(|h| h.retries_left), Some(100));
    assert_eq!(rig.mfc().state, MfcState::Idle);
    assert!(!rig.snap.is_on(v2_out));
    rig.behavior("hold_cycle", BehaviorAction::Retry);
    rig.run(2);
    assert_eq!(rig.bench().run, RunStatus::Running, "{:?}", rig.bench());
    // A whole pass again: its counted wait began from nothing.
    rig.wait_for(Duration::from_secs(5), "flowing again", |r| {
        r.mfc().state == MfcState::Controlling
    });
    rig.run(500);
    assert_eq!(rig.bench().run, RunStatus::Running, "{:?}", rig.bench());
    rig.wait_for(Duration::from_secs(20), "the second hold", |r| {
        r.bench().held.is_some_and(|h| h.waiting)
    });
    assert_eq!(rig.bench().held.map(|h| h.retries_left), Some(99));
    rig.behavior("hold_cycle", BehaviorAction::Abort);
    rig.wait_for(Duration::from_secs(10), "aborted", |r| {
        !r.bench().run.is_active()
    });
    assert_eq!(rig.bench().run, RunStatus::Aborted, "{:?}", rig.bench());
    assert_eq!(rig.state(), "stopped");
    assert_eq!(rig.mfc().state, MfcState::Idle);
    assert_eq!(rig.valve(1), ValveState::Closed);

    rig.step(&[Command::System {
        system: 0,
        mode: Mode::Manual,
    }]);
    assert_eq!(rig.bench().mode, Mode::Manual);
    assert_eq!(rig.snap.events_lost, 0);
}

#[test]
fn the_bench_behaviors_run_on_the_simulator() {
    let tool = tool();
    let mut sim = vc_sim::SimBackend::new(&tool.bus, true);
    // The simulator has no wire from do.ch3: hold v1's closed switch.
    sim.force_input(tool.bus.signal("di.ch3").unwrap(), Some(1));
    let mut rig = Rig::new(tool, sim, false);
    run_the_bench_behaviors(&mut rig);
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware"]
fn the_bench_behaviors_run_on_the_real_bus() {
    let tool = tool();
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let igh = vc_ethercat::IghBackend::open(0, &tool.bus, &catalogue).expect("open the bus");
    let mut rig = Rig::new(tool, igh, true);
    let begun = Instant::now();
    run_the_bench_behaviors(&mut rig);
    println!(
        "ran in {:.1} s, {} cycles",
        begun.elapsed().as_secs_f32(),
        rig.snap.cycle
    );
}
