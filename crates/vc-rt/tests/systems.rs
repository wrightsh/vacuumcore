//! Systems in the cyclic task (Goal 7 step 7.4), on the demo tool: modes,
//! states, one running behavior per system, the `command` node through
//! the device loop and its interlocks, device faults, All off, and a lost
//! bus.

#![allow(clippy::unwrap_used)] // test helpers

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vc_api::CommandResult::{Applied, Rejected};
use vc_api::behavior::{
    BehaviorAction, BehaviorId, FailReason, Failure, Mode, Owner, OwnerStatus, RunStatus, StopCause,
};
use vc_api::{
    BusState, Command, CommandResult, CycleStats, DeviceCommand, DeviceId, DeviceStatus,
    InterlockAction, IoDescription, RejectReason, Request, Snapshot,
};
use vc_bt::NodeStatus;
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, ResolvedBus, resolve,
    resolve_behaviors, resolve_devices,
};
use vc_device::{BusTime, MfcState, TurboState, ValveState};
use vc_io::{IoBackend, SimBackend, describe_tool};
use vc_rt::{BUS_LOSS_CYCLES, CyclicTask};

/// The simulator with the working counter under the test's control.
struct Pullable {
    sim: SimBackend,
    plugged: Arc<AtomicBool>,
}

impl IoBackend for Pullable {
    fn receive(&mut self) {
        self.sim.receive();
    }
    fn read_inputs(&self, image: &mut [i32]) {
        self.sim.read_inputs(image);
    }
    fn write_outputs(&mut self, image: &[i32]) {
        self.sim.write_outputs(image);
    }
    fn send(&mut self) {
        self.sim.send();
    }
    fn bus_state(&self) -> BusState {
        BusState {
            wkc_ok: self.plugged.load(Ordering::Relaxed),
            ..self.sim.bus_state()
        }
    }
    fn bus_time(&self) -> BusTime {
        self.sim.bus_time()
    }
}

struct Rig {
    bus: ResolvedBus,
    description: IoDescription,
    task: CyclicTask<Pullable>,
    snap: Snapshot,
    plugged: Arc<AtomicBool>,
    next_seq: u32,
}

/// Behaviors for the tests, beside the demo tool's own. The demo bus runs
/// at 10 ms.
const CHAMBER: &str = r#"{
  "states": ["vented", "holding", "high_vacuum"],
  "behaviors": [
    { "name": "hold", "root": { "kind": "sequence", "children": [
        { "kind": "set_state", "state": "holding" },
        { "kind": "wait", "ms": 600000 } ] } },
    { "name": "hold_through_faults", "on_device_fault": "ignore",
      "root": { "kind": "sequence", "children": [
        { "kind": "set_state", "state": "holding" },
        { "kind": "wait", "ms": 600000 } ] } },
    { "name": "claim", "root": { "kind": "set_state", "state": "high_vacuum" } },
    { "name": "open_rough", "root": { "kind": "sequence", "children": [
        { "kind": "command", "title": "Open rough", "timeout_ms": 1000,
          "commands": [ { "device": "v_rough", "command": "valve.open", "until": "open" } ] },
        { "kind": "set_state", "state": "vented" } ] } },
    { "name": "open_rough_and_wait", "on_device_fault": "ignore",
      "root": { "kind": "command", "title": "Open rough",
        "commands": [ { "device": "v_rough", "command": "valve.open", "until": "open" } ] } },
    { "name": "reset_rough", "root": { "kind": "command", "title": "Reset rough",
        "commands": [ { "device": "v_rough", "command": "valve.reset" } ] } },
    { "name": "twice", "root": { "kind": "parallel", "children": [
        { "kind": "command", "title": "First",
          "commands": [ { "device": "v_rough", "command": "valve.open" } ] },
        { "kind": "command", "title": "Second",
          "commands": [ { "device": "v_rough", "command": "valve.close" } ] } ] } },
    { "name": "no_until", "root": { "kind": "sequence", "children": [
        { "kind": "command", "title": "Open rough",
          "commands": [ { "device": "v_rough", "command": "valve.open" } ] },
        { "kind": "set_state", "state": "vented" } ] } },
    { "name": "checks", "root": { "kind": "sequence", "children": [
        { "kind": "check", "title": "Arm home and H2 closed", "conditions": [
            { "signal": "di_rf.arm_home", "on": true },
            { "device": "gasbox.v_h2", "state": "closed" } ] },
        { "kind": "check", "title": "Below 0.1 Torr", "conditions": [
            { "device": "g_chamber", "below": 0.1 } ] } ] } }
  ]
}"#;

fn rig_with(chamber: &str) -> Rig {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    // The tool's own trees are step 7.5; its demo file names chamber
    // behaviors the test file does not have, so it is left out.
    let sources = [
        BehaviorSource {
            owner: "chamber",
            file: "chamber.json",
            text: chamber,
        },
        BehaviorSource {
            owner: "gasbox",
            file: "gasbox.json",
            text: DEMO_BEHAVIORS[2].1,
        },
    ];
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let plugged = Arc::new(AtomicBool::new(true));
    let backend = Pullable {
        sim: SimBackend::new(&bus, true),
        plugged: Arc::clone(&plugged),
    };
    let mut r = Rig {
        task: CyclicTask::with_behaviors(backend, &bus, &devices, &behaviors, 100.0),
        snap: Snapshot::for_description(&description),
        description,
        bus,
        plugged,
        next_seq: 1,
    };
    // Valves with no switches spend their travel time closing at startup.
    r.steps(2);
    for name in ["gasbox.v_o2", "gasbox.v_h2", "chamber.v_vent"] {
        r.settle(name, ValveState::Closed);
    }
    r
}

/// The test behaviors for the chamber, the demo's for the gas box.
fn rig() -> Rig {
    rig_with(CHAMBER)
}

/// The demo tool's own files for both systems.
fn demo() -> Rig {
    rig_with(DEMO_BEHAVIORS[1].1)
}

impl Rig {
    fn id(&self, name: &str) -> DeviceId {
        let n = self
            .description
            .devices
            .iter()
            .position(|d| d.name == name)
            .unwrap();
        DeviceId(u16::try_from(n).unwrap())
    }

    fn system(&self, name: &str) -> u16 {
        let n = self
            .description
            .systems
            .iter()
            .position(|s| s.name == name)
            .unwrap();
        u16::try_from(n).unwrap()
    }

    /// One cycle with `command`; its result.
    fn command(&mut self, command: Command) -> CommandResult {
        let seq = self.next_seq;
        self.next_seq += 1;
        let mut outcomes = Vec::new();
        self.task.step(
            [Request::new(seq, command)],
            CycleStats::default(),
            &mut self.snap,
            &mut outcomes,
        );
        let mine: Vec<_> = outcomes.iter().filter(|o| o.seq == seq).collect();
        assert_eq!(mine.len(), 1, "one outcome");
        mine[0].result
    }

    fn device(&mut self, name: &str, command: DeviceCommand) -> CommandResult {
        let device = self.id(name);
        self.command(Command::Device { device, command })
    }

    fn mode(&mut self, system: &str, mode: Mode) -> CommandResult {
        let system = self.system(system);
        self.command(Command::System { system, mode })
    }

    fn behavior_id(&self, owner: &str, behavior: &str) -> BehaviorId {
        let o = self
            .description
            .owners
            .iter()
            .find(|o| o.name == owner)
            .unwrap();
        let n = o.behaviors.iter().position(|b| b.name == behavior).unwrap();
        BehaviorId(u8::try_from(n).unwrap())
    }

    fn start(&mut self, owner: &str, behavior: &str) -> CommandResult {
        let command = Command::Behavior {
            owner: Owner::System(self.system(owner)),
            behavior: self.behavior_id(owner, behavior),
            action: BehaviorAction::Start,
        };
        self.command(command)
    }

    fn stop(&mut self, owner: &str) -> CommandResult {
        let command = Command::Behavior {
            owner: Owner::System(self.system(owner)),
            behavior: BehaviorId(0),
            action: BehaviorAction::Stop,
        };
        self.command(command)
    }

    /// Both systems to Behavior.
    fn behavior_mode(&mut self) {
        for system in ["chamber", "gasbox"] {
            assert_eq!(self.mode(system, Mode::Behavior), Applied);
        }
    }

    fn owner(&self, name: &str) -> &OwnerStatus {
        let n = self
            .description
            .owners
            .iter()
            .position(|o| o.name == name)
            .unwrap();
        &self.snap.owners[n]
    }

    /// The owner's state by name; `None` is `unknown`.
    fn state(&self, name: &str) -> Option<&str> {
        let o = self
            .description
            .owners
            .iter()
            .find(|o| o.name == name)
            .unwrap();
        self.owner(name)
            .state
            .map(|s| o.states[usize::from(s.0)].as_str())
    }

    /// The status of the node titled `title` in the owner's last behavior.
    fn node(&self, owner: &str, title: &str) -> NodeStatus {
        self.owner(owner).nodes[usize::from(self.node_index(owner, title))]
    }

    fn node_index(&self, owner: &str, title: &str) -> u16 {
        let o = self
            .description
            .owners
            .iter()
            .find(|o| o.name == owner)
            .unwrap();
        let behavior = self.owner(owner).behavior.unwrap();
        let nodes = &o.behaviors[usize::from(behavior.0)].nodes;
        u16::try_from(nodes.iter().position(|t| t == title).unwrap()).unwrap()
    }

    fn step(&mut self, commands: &[Command]) {
        self.task.step(
            commands.iter().copied().map(Request::from),
            CycleStats::default(),
            &mut self.snap,
            &mut vc_api::Discard,
        );
    }

    fn steps(&mut self, n: u32) {
        for _ in 0..n {
            self.step(&[]);
        }
    }

    /// Step until the owner is no longer running, at most `max` cycles;
    /// how its behavior ended.
    fn finish(&mut self, owner: &str, max: u32) -> RunStatus {
        for _ in 0..max {
            if self.owner(owner).run != RunStatus::Running {
                break;
            }
            self.step(&[]);
        }
        self.owner(owner).run
    }

    fn valve(&self, name: &str) -> ValveState {
        match self.snap.devices[self.id(name).index()] {
            DeviceStatus::Valve(v) => v.state,
            other => panic!("not a valve: {other:?}"),
        }
    }

    fn settle(&mut self, name: &str, state: ValveState) {
        for _ in 0..500 {
            if self.valve(name) == state {
                return;
            }
            self.step(&[]);
        }
        panic!("{name} is {:?}, not {state:?}", self.valve(name));
    }

    fn is_fault(&self, name: &str) -> bool {
        self.snap.devices[self.id(name).index()].is_fault()
    }

    fn force(&mut self, signal: &str, raw: Option<i32>) {
        let signal = self.bus.signal(signal).unwrap();
        self.task.backend_mut().sim.force_input(signal, raw);
    }

    /// Fault the roughing valve: its closed switch goes off while it is
    /// closed. Returns once it is in Fault.
    fn fault_rough(&mut self) {
        self.force("di.ch2", Some(0));
        for _ in 0..500 {
            if self.is_fault("chamber.v_rough") {
                return;
            }
            self.step(&[]);
        }
        panic!("the roughing valve did not fault");
    }

    fn failure(&self, owner: &str) -> Failure {
        self.owner(owner).failure.expect("a failure")
    }
}

/// Raw value of the chamber gauge's input for `volts` (32767 is 10 V).
/// 1 V per decade with 6 V at 1 Torr.
fn gauge_raw(volts: f32) -> i32 {
    (volts / 10.0 * 32767.0) as i32
}

// Startup, and the table of Manual and Behavior.

#[test]
fn every_system_starts_in_manual_with_its_state_unknown() {
    let r = rig();
    assert_eq!(r.snap.owners.len(), 3, "the tool, then the systems");
    for name in ["chamber", "gasbox"] {
        let owner = r.owner(name);
        assert_eq!(owner.mode, Mode::Manual);
        assert_eq!(owner.state, None);
        assert_eq!(owner.run, RunStatus::Idle);
        assert_eq!(owner.behavior, None);
    }
}

#[test]
fn in_manual_people_command_devices_and_no_behavior_starts() {
    let mut r = rig();
    assert_eq!(r.device("chamber.v_rough", DeviceCommand::Open), Applied);
    assert_eq!(
        r.start("chamber", "hold"),
        Rejected(RejectReason::SystemInManual)
    );
    assert_eq!(r.owner("chamber").run, RunStatus::Idle);
}

#[test]
fn in_behavior_a_persons_device_commands_are_refused() {
    let mut r = rig();
    assert_eq!(r.mode("chamber", Mode::Behavior), Applied);
    assert_eq!(r.owner("chamber").mode, Mode::Behavior);
    for command in [
        DeviceCommand::Open,
        DeviceCommand::Close,
        DeviceCommand::Reset,
    ] {
        assert_eq!(
            r.device("chamber.v_rough", command),
            Rejected(RejectReason::SystemInBehavior)
        );
    }
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Closed);
    // The gate valve has interlocks; an override stays a decision made in
    // Manual.
    let gate = r.id("chamber.v_gate");
    for action in [InterlockAction::Override, InterlockAction::Release] {
        assert_eq!(
            r.command(Command::Interlock {
                device: gate,
                action
            }),
            Rejected(RejectReason::SystemInBehavior)
        );
    }
    // The other system is still in Manual.
    assert_eq!(r.device("gasbox.v_ar", DeviceCommand::Open), Applied);
    // Back in Manual, people command again.
    assert_eq!(r.mode("chamber", Mode::Manual), Applied);
    assert_eq!(r.device("chamber.v_rough", DeviceCommand::Open), Applied);
}

#[test]
fn switching_moves_no_device() {
    let mut r = rig();
    assert_eq!(r.device("chamber.v_rough", DeviceCommand::Open), Applied);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Opening);
    assert_eq!(r.mode("chamber", Mode::Behavior), Applied);
    // A device that is opening goes on opening.
    r.settle("chamber.v_rough", ValveState::Open);
    assert_eq!(r.mode("chamber", Mode::Manual), Applied);
    r.steps(100);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Open);
}

#[test]
fn to_behavior_is_refused_with_an_override_on() {
    let mut r = rig();
    let o2 = r.id("gasbox.v_o2");
    let latch = |action| Command::Interlock { device: o2, action };
    assert_eq!(r.command(latch(InterlockAction::Override)), Applied);
    assert_eq!(
        r.mode("gasbox", Mode::Behavior),
        Rejected(RejectReason::OverrideOn)
    );
    assert_eq!(r.owner("gasbox").mode, Mode::Manual);
    // The other system has no override on.
    assert_eq!(r.mode("chamber", Mode::Behavior), Applied);
    assert_eq!(r.command(latch(InterlockAction::Release)), Applied);
    assert_eq!(r.mode("gasbox", Mode::Behavior), Applied);
}

#[test]
fn unknown_systems_and_behaviors_are_refused() {
    let mut r = rig();
    r.behavior_mode();
    let unknown = Rejected(RejectReason::UnknownTarget);
    assert_eq!(
        r.command(Command::System {
            system: 9,
            mode: Mode::Behavior
        }),
        unknown
    );
    let start = |owner, behavior| Command::Behavior {
        owner,
        behavior: BehaviorId(behavior),
        action: BehaviorAction::Start,
    };
    assert_eq!(r.command(start(Owner::System(0), 99)), unknown);
    assert_eq!(r.command(start(Owner::System(9), 0)), unknown);
    // The tool's own behaviors are step 7.5.
    assert_eq!(r.command(start(Owner::Tool, 0)), unknown);
}

// Running, stopping, and one at a time.

#[test]
fn an_owner_runs_one_behavior_at_a_time() {
    let mut r = rig();
    r.behavior_mode();
    assert_eq!(r.stop("chamber"), Rejected(RejectReason::NotRunning));
    assert_eq!(r.start("chamber", "hold"), Applied);
    let owner = *r.owner("chamber");
    assert_eq!(owner.run, RunStatus::Running);
    assert_eq!(owner.behavior, Some(r.behavior_id("chamber", "hold")));
    assert_eq!(r.start("chamber", "claim"), Rejected(RejectReason::Busy));
    assert_eq!(r.start("chamber", "hold"), Rejected(RejectReason::Busy));
    // Each system has its own: the gas box can run while the chamber does.
    assert_eq!(r.start("gasbox", "gas_off"), Applied);
    assert_eq!(r.owner("gasbox").run, RunStatus::Running);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
}

#[test]
fn a_behavior_sets_the_state_and_starting_one_does_not_change_it() {
    let mut r = rig();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "claim"), Applied);
    // A behavior that finishes at once finishes in the cycle it started.
    assert_eq!(r.owner("chamber").run, RunStatus::Succeeded);
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    assert_eq!(r.owner("chamber").nodes[0], NodeStatus::Success);

    // The next behavior's own first node changes it, not its start.
    assert_eq!(r.start("chamber", "open_rough"), Applied);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    assert_eq!(r.finish("chamber", 100), RunStatus::Succeeded);
    assert_eq!(r.state("chamber"), Some("vented"));
}

#[test]
fn stop_leaves_devices_as_they_are_and_the_state_unknown() {
    let mut r = demo();
    r.behavior_mode();
    assert_eq!(r.start("gasbox", "argon_oxygen"), Applied);
    // Until the valves are open and the flows are asked for.
    for _ in 0..500 {
        if r.node("gasbox", "Set flows") == NodeStatus::Running {
            break;
        }
        r.step(&[]);
    }
    assert_eq!(r.state("gasbox"), Some("starting"));
    assert_eq!(r.stop("gasbox"), Applied);
    let owner = *r.owner("gasbox");
    assert_eq!(owner.run, RunStatus::Stopped);
    assert_eq!(owner.stopped_by, Some(StopCause::Stop));
    assert_eq!(owner.mode, Mode::Behavior, "still in Behavior");
    assert_eq!(r.state("gasbox"), None);
    // The halted node is idle again; what finished keeps its status.
    assert_eq!(r.node("gasbox", "Set flows"), NodeStatus::Idle);
    assert_eq!(r.node("gasbox", "Open gas valves"), NodeStatus::Success);

    // Gas goes on flowing: nothing is switched off (D76).
    r.steps(300);
    assert_eq!(r.valve("gasbox.v_ar"), ValveState::Open);
    assert_eq!(r.valve("gasbox.v_o2"), ValveState::Open);
    let DeviceStatus::Mfc(mfc) = r.snap.devices[r.id("gasbox.mfc_ar").index()] else {
        panic!("an MFC");
    };
    assert_eq!((mfc.state, mfc.setpoint), (MfcState::Controlling, 100.0));
    // And another behavior can start.
    assert_eq!(r.start("gasbox", "gas_off"), Applied);
}

#[test]
fn to_manual_stops_the_behavior() {
    let mut r = rig();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "hold"), Applied);
    assert_eq!(r.state("chamber"), Some("holding"));
    assert_eq!(r.mode("chamber", Mode::Manual), Applied);
    let owner = *r.owner("chamber");
    assert_eq!(owner.mode, Mode::Manual);
    assert_eq!(owner.run, RunStatus::Stopped);
    assert_eq!(owner.stopped_by, Some(StopCause::Manual));
    assert_eq!(r.state("chamber"), None);
    // Idle in Behavior with a state: to Manual still makes it unknown.
    assert_eq!(r.mode("chamber", Mode::Behavior), Applied);
    assert_eq!(r.start("chamber", "claim"), Applied);
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    assert_eq!(r.mode("chamber", Mode::Manual), Applied);
    assert_eq!(r.state("chamber"), None);
    assert_eq!(
        r.owner("chamber").run,
        RunStatus::Succeeded,
        "it had finished"
    );
}

// The command node.

#[test]
fn a_command_node_hands_over_waits_and_succeeds() {
    let mut r = rig();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "open_rough"), Applied);
    // First tick: the command is handed over, and the device takes it in
    // the same cycle.
    assert_eq!(r.node("chamber", "Open rough"), NodeStatus::Running);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Opening);
    // After that it waits for `until`.
    r.step(&[]);
    assert_eq!(r.node("chamber", "Open rough"), NodeStatus::Running);
    assert_eq!(r.state("chamber"), None);
    assert_eq!(r.finish("chamber", 100), RunStatus::Succeeded);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Open);
    assert_eq!(r.node("chamber", "Open rough"), NodeStatus::Success);
    assert_eq!(r.state("chamber"), Some("vented"));
    // The simulated valve takes 400 ms; the node saw it open and went on.
    let took = r.snap.cycle;
    assert!((40..70).contains(&took), "{took} cycles");
}

#[test]
fn with_no_until_a_command_node_succeeds_on_its_second_tick() {
    let mut r = rig();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "no_until"), Applied);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Opening);
    r.step(&[]);
    assert_eq!(r.owner("chamber").run, RunStatus::Succeeded);
    assert_eq!(r.state("chamber"), Some("vented"));
    assert_eq!(
        r.valve("chamber.v_rough"),
        ValveState::Opening,
        "not waited for"
    );
}

#[test]
fn both_flows_are_set_in_one_cycle_and_both_must_be_controlling() {
    let mut r = demo();
    r.behavior_mode();
    assert_eq!(r.start("gasbox", "argon_oxygen"), Applied);
    let setpoint = |r: &Rig, name: &str| match r.snap.devices[r.id(name).index()] {
        DeviceStatus::Mfc(m) => (m.state, m.setpoint),
        other => panic!("not an MFC: {other:?}"),
    };
    let mut seen = false;
    for _ in 0..500 {
        let (ar, o2) = (setpoint(&r, "gasbox.mfc_ar"), setpoint(&r, "gasbox.mfc_o2"));
        // Never one without the other.
        assert_eq!(ar.1 > 0.0, o2.1 > 0.0, "{ar:?} {o2:?}");
        if ar.1 > 0.0 && !seen {
            seen = true;
            assert_eq!((ar.1, o2.1), (100.0, 20.0));
            assert_eq!(r.node("gasbox", "Set flows"), NodeStatus::Running);
        }
        // The node is done only when both are controlling.
        if r.node("gasbox", "Set flows") == NodeStatus::Success {
            assert_eq!(ar.0, MfcState::Controlling);
            assert_eq!(o2.0, MfcState::Controlling);
        }
        if r.owner("gasbox").run != RunStatus::Running {
            break;
        }
        r.step(&[]);
    }
    assert!(seen);
    assert_eq!(r.owner("gasbox").run, RunStatus::Succeeded);
    assert_eq!(r.state("gasbox"), Some("flowing"));
}

#[test]
fn a_command_refused_by_an_interlock_fails_the_node_with_the_interlock() {
    let mut r = demo();
    // Hydrogen is opened by hand first; the oxygen valve's interlock then
    // blocks the tree's command exactly as it blocks a person's.
    assert_eq!(r.device("gasbox.v_h2", DeviceCommand::Open), Applied);
    r.settle("gasbox.v_h2", ValveState::Open);
    r.behavior_mode();
    assert_eq!(r.start("gasbox", "argon_oxygen"), Applied);
    assert_eq!(r.owner("gasbox").run, RunStatus::Running);
    // The next tick reads what the devices said.
    r.step(&[]);
    assert_eq!(r.owner("gasbox").run, RunStatus::Failed);
    assert_eq!(
        r.failure("gasbox"),
        Failure {
            node: r.node_index("gasbox", "Open gas valves"),
            reason: FailReason::Rejected {
                device: r.id("gasbox.v_o2"),
                reason: RejectReason::Interlocked,
                interlock: Some(0),
            },
        }
    );
    assert_eq!(r.node("gasbox", "Open gas valves"), NodeStatus::Failure);
    assert_eq!(r.node("gasbox", "Set flows"), NodeStatus::Idle);
    assert_eq!(r.state("gasbox"), None);
    // The interlock's reason is in the description, for the screens.
    let o2 = &r.description.devices[r.id("gasbox.v_o2").index()];
    assert_eq!(o2.interlocks[0].reason, "H2 valve must be closed");

    // The argon valve had taken its command, and that is not undone.
    r.settle("gasbox.v_ar", ValveState::Open);
    assert_eq!(r.valve("gasbox.v_o2"), ValveState::Closed);
}

#[test]
fn a_command_refused_by_the_device_fails_the_node() {
    let mut r = rig();
    r.behavior_mode();
    // A valve that is not in Fault refuses Reset.
    let status = r.snap.devices[r.id("chamber.v_rough").index()];
    assert!(status.refusal(DeviceCommand::Reset).is_some());
    assert_eq!(r.start("chamber", "reset_rough"), Applied);
    r.step(&[]);
    assert_eq!(r.owner("chamber").run, RunStatus::Failed);
    assert_eq!(
        r.failure("chamber").reason,
        FailReason::Rejected {
            device: r.id("chamber.v_rough"),
            reason: RejectReason::RefusedByDevice,
            interlock: None,
        }
    );
}

#[test]
fn a_tree_can_reset_a_faulted_device() {
    let mut r = rig();
    r.fault_rough();
    r.force("di.ch2", None);
    r.behavior_mode();
    assert_eq!(r.start("chamber", "reset_rough"), Applied);
    assert_eq!(r.finish("chamber", 10), RunStatus::Succeeded);
    assert!(!r.is_fault("chamber.v_rough"));
}

#[test]
fn two_branches_commanding_one_device_in_one_cycle() {
    let mut r = rig();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "twice"), Applied);
    // The second cannot even be handed over: the device takes one command
    // a cycle.
    assert_eq!(r.owner("chamber").run, RunStatus::Failed);
    assert_eq!(
        r.failure("chamber"),
        Failure {
            node: r.node_index("chamber", "Second"),
            reason: FailReason::Rejected {
                device: r.id("chamber.v_rough"),
                reason: RejectReason::AlreadyPending,
                interlock: None,
            },
        }
    );
    assert_eq!(r.node("chamber", "First"), NodeStatus::Idle, "halted");
    // The first was taken and is not undone.
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Opening);
}

#[test]
fn a_command_nodes_timeout() {
    let mut r = rig();
    // The open switch never comes on. The node's 1 s passes before the
    // valve's own 2 s.
    r.force("di.ch1", Some(0));
    r.behavior_mode();
    assert_eq!(r.start("chamber", "open_rough"), Applied);
    let started = r.snap.cycle;
    assert_eq!(r.finish("chamber", 200), RunStatus::Failed);
    assert_eq!(
        r.failure("chamber"),
        Failure {
            node: r.node_index("chamber", "Open rough"),
            reason: FailReason::TimedOut,
        }
    );
    assert_eq!(r.snap.cycle - started, 100, "1 s at 10 ms a cycle");
    assert!(!r.is_fault("chamber.v_rough"));
    assert_eq!(r.state("chamber"), None);
}

#[test]
fn a_command_node_fails_when_its_device_faults_even_if_faults_are_ignored() {
    let mut r = rig();
    r.force("di.ch1", Some(0));
    r.behavior_mode();
    // No node timeout here: the valve's own open timeout faults it.
    assert_eq!(r.start("chamber", "open_rough_and_wait"), Applied);
    assert_eq!(r.finish("chamber", 400), RunStatus::Failed);
    assert!(r.is_fault("chamber.v_rough"));
    assert_eq!(
        r.failure("chamber"),
        Failure {
            node: r.node_index("chamber", "Open rough"),
            reason: FailReason::DeviceFault {
                device: r.id("chamber.v_rough")
            },
        }
    );
}

// Conditions.

#[test]
fn conditions_read_devices_gauges_and_signals_as_interlocks_do() {
    let mut r = rig();
    r.behavior_mode();
    // The demo gauge reads 1 mTorr, the arm is home, hydrogen is closed.
    assert_eq!(r.start("chamber", "checks"), Applied);
    assert_eq!(r.owner("chamber").run, RunStatus::Succeeded);

    r.force("ai.ch1.value", Some(gauge_raw(7.0)));
    r.steps(2);
    assert_eq!(r.start("chamber", "checks"), Applied);
    assert_eq!(r.owner("chamber").run, RunStatus::Failed);
    assert_eq!(
        r.failure("chamber"),
        Failure {
            node: r.node_index("chamber", "Below 0.1 Torr"),
            reason: FailReason::Node,
        }
    );

    r.force("ai.ch1.value", None);
    r.force("di_rf.arm_home", Some(0));
    r.steps(2);
    assert_eq!(r.start("chamber", "checks"), Applied);
    assert_eq!(
        r.failure("chamber").node,
        r.node_index("chamber", "Arm home and H2 closed")
    );
}

#[test]
fn pump_down_times_out_at_its_wait_with_the_gauge_held_high() {
    let mut r = demo();
    r.force("ai.ch1.value", Some(gauge_raw(7.0)));
    r.behavior_mode();
    assert_eq!(r.start("chamber", "pump_down"), Applied);
    // The valves, then 60 s at the wait.
    assert_eq!(r.finish("chamber", 7000), RunStatus::Failed);
    assert_eq!(
        r.failure("chamber"),
        Failure {
            node: r.node_index("chamber", "Wait for 0.1 Torr"),
            reason: FailReason::TimedOut,
        }
    );
    assert_eq!(r.node("chamber", "Wait for 0.1 Torr"), NodeStatus::Failure);
    assert_eq!(r.node("chamber", "Start turbo pump"), NodeStatus::Idle);
    assert_eq!(r.state("chamber"), None);
    // Devices stay as they are: the roughing valve is still open.
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Open);
}

#[test]
fn the_demo_behaviors_run_to_their_states() {
    let mut r = demo();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "pump_down"), Applied);
    assert_eq!(r.state("chamber"), Some("pumping_down"));
    // The turbo takes 6 s to reach speed on the simulator.
    assert_eq!(r.finish("chamber", 2000), RunStatus::Succeeded);
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Open);
    assert_eq!(r.valve("chamber.v_vent"), ValveState::Closed);
    let DeviceStatus::TurboPump(turbo) = r.snap.devices[r.id("chamber.tmp").index()] else {
        panic!("a turbo pump");
    };
    assert_eq!(turbo.state, TurboState::AtSpeed);
    let nodes = &r.owner("chamber").nodes;
    assert!(nodes[..7].iter().all(|n| *n == NodeStatus::Success));
    assert!(nodes[7..].iter().all(|n| *n == NodeStatus::Idle));

    assert_eq!(r.start("gasbox", "argon_oxygen"), Applied);
    assert_eq!(r.state("gasbox"), Some("starting"));
    assert_eq!(r.finish("gasbox", 2000), RunStatus::Succeeded);
    assert_eq!(r.state("gasbox"), Some("flowing"));

    assert_eq!(r.start("gasbox", "gas_off"), Applied);
    assert_eq!(r.state("gasbox"), Some("stopping"));
    assert_eq!(r.finish("gasbox", 2000), RunStatus::Succeeded);
    assert_eq!(r.state("gasbox"), Some("closed"));
    assert_eq!(r.valve("gasbox.v_ar"), ValveState::Closed);
}

// Device faults.

#[test]
fn a_device_fault_fails_the_systems_behavior() {
    let mut r = rig();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "hold"), Applied);
    assert_eq!(r.start("gasbox", "argon_oxygen"), Applied);
    r.steps(5);
    assert_eq!(r.state("chamber"), Some("holding"));
    r.fault_rough();
    r.step(&[]);
    let owner = *r.owner("chamber");
    assert_eq!(owner.run, RunStatus::Failed);
    assert_eq!(
        owner.failure,
        Some(Failure {
            node: 0,
            reason: FailReason::DeviceFault {
                device: r.id("chamber.v_rough")
            },
        })
    );
    assert_eq!(r.state("chamber"), None);
    // The node that was running was halted.
    assert_eq!(owner.nodes[2], NodeStatus::Idle);
    // Another system's behavior is not touched.
    assert_ne!(r.owner("gasbox").run, RunStatus::Failed);
}

#[test]
fn a_behavior_marked_ignore_runs_on_but_the_state_is_unknown() {
    let mut r = rig();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "hold_through_faults"), Applied);
    r.steps(5);
    assert_eq!(r.state("chamber"), Some("holding"));
    r.fault_rough();
    r.steps(5);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.state("chamber"), None);
}

#[test]
fn a_device_fault_makes_an_idle_systems_state_unknown() {
    let mut r = rig();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "claim"), Applied);
    assert_eq!(r.owner("chamber").run, RunStatus::Succeeded);
    r.steps(50);
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    // Idle in Behavior mode at `high_vacuum`, and a device faults (D74).
    r.fault_rough();
    r.step(&[]);
    assert_eq!(r.state("chamber"), None);
    assert_eq!(
        r.owner("chamber").run,
        RunStatus::Succeeded,
        "the last run is unchanged"
    );
    assert_eq!(r.owner("chamber").mode, Mode::Behavior);
    // A fault in another system does not touch this one's state.
    assert_eq!(r.start("gasbox", "gas_off"), Applied);
    assert_eq!(r.finish("gasbox", 2000), RunStatus::Succeeded);
    assert_eq!(r.state("gasbox"), Some("closed"));
}

#[test]
fn a_device_already_in_fault_does_not_fail_a_behavior_that_starts() {
    let mut r = rig();
    r.fault_rough();
    r.steps(5);
    r.behavior_mode();
    assert_eq!(r.start("chamber", "hold"), Applied);
    r.steps(50);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.state("chamber"), Some("holding"));
}

// All off and a lost bus.

#[test]
fn all_off_stops_every_behavior_and_leaves_every_system_in_manual() {
    let mut r = demo();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "pump_down"), Applied);
    assert_eq!(r.start("gasbox", "argon_oxygen"), Applied);
    r.steps(100);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Open);
    assert_eq!(r.command(Command::AllOff), Applied);
    for name in ["chamber", "gasbox"] {
        let owner = *r.owner(name);
        assert_eq!(owner.mode, Mode::Manual, "{name}");
        assert_eq!(owner.run, RunStatus::Stopped, "{name}");
        assert_eq!(owner.stopped_by, Some(StopCause::AllOff), "{name}");
        assert_eq!(owner.state, None, "{name}");
    }
    // Then it does what it does today: every output off.
    r.steps(300);
    for valve in ["chamber.v_rough", "gasbox.v_ar", "gasbox.v_o2"] {
        assert_eq!(r.valve(valve), ValveState::Closed, "{valve}");
    }
    assert_eq!(
        r.owner("chamber").run,
        RunStatus::Stopped,
        "nothing restarts"
    );
    // All off in Behavior mode with nothing running: Manual all the same.
    r.behavior_mode();
    assert_eq!(r.command(Command::AllOff), Applied);
    assert_eq!(r.owner("chamber").mode, Mode::Manual);
}

#[test]
fn a_lost_bus_stops_every_behavior_and_nothing_restarts() {
    let mut r = demo();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "pump_down"), Applied);
    r.steps(100);
    assert_eq!(r.state("chamber"), Some("pumping_down"));

    r.plugged.store(false, Ordering::Relaxed);
    r.steps(BUS_LOSS_CYCLES);
    for name in ["chamber", "gasbox"] {
        let owner = *r.owner(name);
        assert_eq!(owner.mode, Mode::Manual, "{name}");
        assert_eq!(owner.state, None, "{name}");
    }
    let chamber = *r.owner("chamber");
    assert_eq!(chamber.run, RunStatus::Stopped);
    assert_eq!(chamber.stopped_by, Some(StopCause::BusLost));
    assert_eq!(r.owner("gasbox").run, RunStatus::Idle, "it ran nothing");

    // Without process data a start is refused, but to Manual and Stop
    // never are.
    assert_eq!(
        r.mode("chamber", Mode::Behavior),
        Rejected(RejectReason::NotExchanging)
    );
    assert_eq!(r.mode("chamber", Mode::Manual), Applied);

    r.plugged.store(true, Ordering::Relaxed);
    r.steps(200);
    let chamber = *r.owner("chamber");
    assert_eq!(chamber.mode, Mode::Manual);
    assert_eq!(chamber.run, RunStatus::Stopped, "nothing restarts");
    assert_eq!(chamber.state, None);
    assert_eq!(r.snap.bus_losses, 1);
}

#[test]
fn a_task_built_without_behaviors_stays_manual() {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let description = vc_io::describe_with_devices(&bus, &devices);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let mut snap = Snapshot::for_description(&description);
    let mut outcomes = Vec::new();
    let command = Command::System {
        system: 0,
        mode: Mode::Behavior,
    };
    task.step(
        [Request::new(1, command)],
        CycleStats::default(),
        &mut snap,
        &mut outcomes,
    );
    assert_eq!(outcomes[0].result, Rejected(RejectReason::UnknownTarget));
    assert!(snap.owners.is_empty());
}
