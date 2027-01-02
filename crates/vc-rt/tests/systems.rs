//! Systems and the tool in the cyclic task (Goal 7 steps 7.4 and 7.5), on
//! the demo tool, or, where a test is about two systems, on the
//! two-system fixture (the demo tool before Goal 9, D102): modes, states, one running behavior per owner, the
//! `command` node through the device loop and its interlocks, device
//! faults, All off, a lost bus, and the tool's `run` node and its
//! conditions on system states.

#![allow(clippy::unwrap_used)] // test helpers

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vc_api::CommandResult::{Applied, Rejected};
use vc_api::behavior::{
    AbortCause, Behavior, BehaviorAction, BehaviorId, EventKind, FailReason, Failure, HaltCause,
    Leaf, Load, LoadEntry, Mode, Owner, OwnerStatus, RecipeEntry, RecipeKey, RecipeTable,
    RunStatus, StateId, Tree,
};
use vc_api::{
    BusState, Command, CommandResult, CycleStats, DeviceCommand, DeviceId, DeviceStatus,
    InterlockAction, IoDescription, RejectReason, Request, Snapshot,
};
use vc_bt::NodeStatus;
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_DEVICES, ResolvedBus, TWO_SYSTEM_BEHAVIORS,
    TWO_SYSTEM_DEVICES, demo_bus_without_plasma, resolve, resolve_behaviors, resolve_devices,
};
use vc_device::{BusTime, MfcState, TurboState, ValveState};
use vc_io::{IoBackend, describe_tool};
use vc_rt::{BUS_LOSS_CYCLES, CyclicTask};
use vc_sim::SimBackend;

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

/// Behaviors for the tests, on the two-system fixture beside its gas box.
/// The demo bus runs at 10 ms.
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

/// Tool behaviors for the tests, over [`CHAMBER`] and the fixture's gas box.
const TOOL: &str = r#"{
  "states": ["idle", "busy", "done"],
  "behaviors": [
    { "name": "hold_chamber", "root": { "kind": "sequence", "children": [
        { "kind": "set_state", "state": "busy" },
        { "kind": "run", "title": "Hold", "system": "chamber", "behavior": "hold" },
        { "kind": "set_state", "state": "done" } ] } },
    { "name": "claim_chamber", "root": { "kind": "sequence", "children": [
        { "kind": "set_state", "state": "busy" },
        { "kind": "run", "title": "Claim", "system": "chamber", "behavior": "claim" },
        { "kind": "check", "title": "Chamber at high vacuum", "conditions": [
            { "system": "chamber", "state": "high_vacuum" } ] },
        { "kind": "set_state", "state": "done" } ] } },
    { "name": "check_vacuum", "root": { "kind": "sequence", "children": [
        { "kind": "check", "title": "Chamber at high vacuum", "conditions": [
            { "system": "chamber", "state": "high_vacuum" } ] },
        { "kind": "set_state", "state": "done" } ] } },
    { "name": "wait_for_vacuum", "root": {
        "kind": "wait_until", "title": "Wait for high vacuum", "timeout_ms": 200,
        "conditions": [ { "system": "chamber", "state": "high_vacuum" } ] } },
    { "name": "both", "root": { "kind": "parallel", "children": [
        { "kind": "run", "title": "Hold", "system": "chamber", "behavior": "hold" },
        { "kind": "run", "title": "Gases", "system": "gasbox", "behavior": "argon_oxygen" } ] } },
    { "name": "twice", "root": { "kind": "parallel", "children": [
        { "kind": "run", "title": "First", "system": "chamber", "behavior": "hold" },
        { "kind": "run", "title": "Second", "system": "chamber", "behavior": "claim" } ] } }
  ]
}"#;

fn rig_with(chamber: &str) -> Rig {
    rig_files(chamber, None)
}

/// The two-system fixture with `chamber` for its chamber.
fn rig_files(chamber: &str, tool: Option<&str>) -> Rig {
    rig_devices(
        TWO_SYSTEM_DEVICES,
        chamber,
        &[("gasbox", TWO_SYSTEM_BEHAVIORS[2].1)],
        tool,
    )
}

/// `devices` with these behavior files: the chamber's, each other
/// system's as `(owner, text)`, and the tool's.
fn rig_devices(
    devices: &str,
    chamber: &str,
    others: &[(&'static str, &str)],
    tool: Option<&str>,
) -> Rig {
    let bus = resolve(
        "bus.toml",
        &demo_bus_without_plasma(),
        &Catalogue::builtin().unwrap(),
    )
    .unwrap();
    let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
    // The demo tool's own file names chamber behaviors the test file does
    // not have, so the tool's file is the caller's to give.
    let mut sources = vec![BehaviorSource {
        owner: "chamber",
        file: "chamber.json",
        text: chamber,
    }];
    for (owner, text) in others {
        sources.push(BehaviorSource {
            owner,
            file: owner,
            text,
        });
    }
    if let Some(text) = tool {
        sources.push(BehaviorSource {
            owner: "tool",
            file: "tool.json",
            text,
        });
    }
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
    for short in ["v_o2", "v_h2", "v_vent", "v_fore"] {
        let name = r.full_name(short);
        r.settle(&name, ValveState::Closed);
    }
    r
}

/// The test behaviors for the chamber, the fixture's for the gas box.
fn rig() -> Rig {
    rig_with(CHAMBER)
}

/// The demo tool's own files: the chamber's, the load lock's, and the
/// tool's.
fn demo() -> Rig {
    rig_devices(
        DEMO_DEVICES,
        DEMO_BEHAVIORS[1].1,
        &[DEMO_BEHAVIORS[2]],
        Some(DEMO_BEHAVIORS[0].1),
    )
}

/// [`demo`], with the chamber pumped down (see [`Rig::pump`]).
fn demo_pumped() -> Rig {
    let mut r = demo();
    r.pump();
    r
}

/// The two-system fixture's own files: the tool's and both systems'.
fn two_systems() -> Rig {
    rig_files(TWO_SYSTEM_BEHAVIORS[1].1, Some(TWO_SYSTEM_BEHAVIORS[0].1))
}

/// The test behaviors for the tool and the chamber, the fixture's for the
/// gas box, and both systems in Behavior.
fn tooled() -> Rig {
    let mut r = rig_files(CHAMBER, Some(TOOL));
    r.behavior_mode();
    r
}

impl Rig {
    /// `system.device` for a device's own name, whichever system has it.
    fn full_name(&self, short: &str) -> String {
        let end = format!(".{short}");
        let device = self.description.devices.iter();
        device
            .map(|d| &d.name)
            .find(|n| n.ends_with(&end))
            .unwrap()
            .clone()
    }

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

    /// `tool`, or a system by name.
    fn owner_id(&self, name: &str) -> Owner {
        match name {
            "tool" => Owner::Tool,
            _ => Owner::System(self.system(name)),
        }
    }

    fn start(&mut self, owner: &str, behavior: &str) -> CommandResult {
        let command = Command::Behavior {
            owner: self.owner_id(owner),
            behavior: self.behavior_id(owner, behavior),
            action: BehaviorAction::Start,
            recipe: None,
        };
        self.command(command)
    }

    fn stop(&mut self, owner: &str) -> CommandResult {
        let command = Command::Behavior {
            owner: self.owner_id(owner),
            // The behavior running, or the last one: an Abort, a Retry, or
            // a Halt names it (Goal 11 step 11.13).
            behavior: self.owner(owner).behavior.unwrap_or(BehaviorId(0)),
            action: BehaviorAction::Halt,
            recipe: None,
        };
        self.command(command)
    }

    /// The demo chamber pumped down with the turbo at speed and the gate
    /// valve open, from the inputs of [`vc_config::DEMO_PUMPED`] and in
    /// Manual, so the trips on RF and the gases hold (Goal 11 step 11.4).
    fn pump(&mut self) {
        for (signal, raw) in vc_config::DEMO_PUMPED {
            self.force(signal, Some(raw));
        }
        self.steps(3);
        assert_eq!(self.device("chamber.tmp", DeviceCommand::Start), Applied);
        assert_eq!(self.device("chamber.v_gate", DeviceCommand::Open), Applied);
        self.settle("chamber.v_gate", ValveState::Open);
        let DeviceStatus::TurboPump(turbo) = self.snap.devices[self.id("chamber.tmp").index()]
        else {
            panic!("a turbo pump");
        };
        assert_eq!(turbo.state, TurboState::AtSpeed);
    }

    /// Every system to Behavior.
    fn behavior_mode(&mut self) {
        let systems: Vec<String> = self
            .description
            .systems
            .iter()
            .map(|s| s.name.clone())
            .collect();
        for system in systems {
            assert_eq!(self.mode(&system, Mode::Behavior), Applied);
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
        recipe: None,
    };
    assert_eq!(r.command(start(Owner::System(0), 99)), unknown);
    assert_eq!(r.command(start(Owner::System(9), 0)), unknown);
    // This rig has no tool file, so the tool has no behaviors.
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
    let mut r = demo_pumped();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "argon_oxygen"), Applied);
    // Until the valves are open and the flows are asked for.
    for _ in 0..500 {
        if r.node("chamber", "Set flows") == NodeStatus::Running {
            break;
        }
        r.step(&[]);
    }
    assert_eq!(r.state("chamber"), Some("gas_starting"));
    assert_eq!(r.stop("chamber"), Applied);
    let owner = *r.owner("chamber");
    assert_eq!(owner.run, RunStatus::Halted);
    assert_eq!(owner.halted_by, Some(HaltCause::Person));
    assert_eq!(owner.mode, Mode::Behavior, "still in Behavior");
    assert_eq!(r.state("chamber"), None);
    // The halted node is idle again; what finished keeps its status.
    assert_eq!(r.node("chamber", "Set flows"), NodeStatus::Idle);
    assert_eq!(r.node("chamber", "Open gas valves"), NodeStatus::Success);

    // Gas goes on flowing: nothing is switched off (D76).
    r.steps(300);
    assert_eq!(r.valve("chamber.v_ar"), ValveState::Open);
    assert_eq!(r.valve("chamber.v_o2"), ValveState::Open);
    let DeviceStatus::Mfc(mfc) = r.snap.devices[r.id("chamber.mfc_ar").index()] else {
        panic!("an MFC");
    };
    assert_eq!((mfc.state, mfc.setpoint), (MfcState::Controlling, 100.0));
    // And another behavior can start.
    assert_eq!(r.start("chamber", "gas_off"), Applied);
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
    assert_eq!(owner.run, RunStatus::Halted);
    assert_eq!(owner.halted_by, Some(HaltCause::Manual));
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
    let mut r = demo_pumped();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "argon_oxygen"), Applied);
    let setpoint = |r: &Rig, name: &str| match r.snap.devices[r.id(name).index()] {
        DeviceStatus::Mfc(m) => (m.state, m.setpoint),
        other => panic!("not an MFC: {other:?}"),
    };
    let mut seen = false;
    for _ in 0..500 {
        let (ar, o2) = (
            setpoint(&r, "chamber.mfc_ar"),
            setpoint(&r, "chamber.mfc_o2"),
        );
        // Never one without the other.
        assert_eq!(ar.1 > 0.0, o2.1 > 0.0, "{ar:?} {o2:?}");
        if ar.1 > 0.0 && !seen {
            seen = true;
            assert_eq!((ar.1, o2.1), (100.0, 20.0));
            assert_eq!(r.node("chamber", "Set flows"), NodeStatus::Running);
        }
        // The node is done only when both are controlling.
        if r.node("chamber", "Set flows") == NodeStatus::Success {
            assert_eq!(ar.0, MfcState::Controlling);
            assert_eq!(o2.0, MfcState::Controlling);
        }
        if r.owner("chamber").run != RunStatus::Running {
            break;
        }
        r.step(&[]);
    }
    assert!(seen);
    assert_eq!(r.owner("chamber").run, RunStatus::Succeeded);
    assert_eq!(r.state("chamber"), Some("gas_flowing"));
}

#[test]
fn a_command_refused_by_an_interlock_fails_the_node_with_the_interlock() {
    let mut r = demo();
    // Hydrogen is opened by hand first; the oxygen valve's interlock then
    // blocks the tree's command exactly as it blocks a person's.
    assert_eq!(r.device("chamber.v_h2", DeviceCommand::Open), Applied);
    r.settle("chamber.v_h2", ValveState::Open);
    r.behavior_mode();
    assert_eq!(r.start("chamber", "argon_oxygen"), Applied);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    // The next tick reads what the devices said.
    r.step(&[]);
    assert_eq!(r.owner("chamber").run, RunStatus::Failed);
    assert_eq!(
        r.failure("chamber"),
        Failure {
            node: r.node_index("chamber", "Open gas valves"),
            reason: FailReason::Rejected {
                device: r.id("chamber.v_o2"),
                reason: RejectReason::Interlocked,
                interlock: Some(0),
            },
        }
    );
    assert_eq!(r.node("chamber", "Open gas valves"), NodeStatus::Failure);
    assert_eq!(r.node("chamber", "Set flows"), NodeStatus::Idle);
    assert_eq!(r.state("chamber"), None);
    // The interlock's reason is in the description, for the screens.
    let o2 = &r.description.devices[r.id("chamber.v_o2").index()];
    assert_eq!(o2.interlocks[0].reason, "H2 valve must be closed");

    // The argon valve had taken its command, and that is not undone.
    r.settle("chamber.v_ar", ValveState::Open);
    assert_eq!(r.valve("chamber.v_o2"), ValveState::Closed);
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
    // The gauge held at 1 mTorr (3 V), the arm home, hydrogen closed.
    r.force("ai.ch1.value", Some(gauge_raw(3.0)));
    r.steps(2);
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

    r.force("ai.ch1.value", Some(gauge_raw(3.0)));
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
            node: r.node_index("chamber", "Wait for the crossover pressure"),
            reason: FailReason::TimedOut,
        }
    );
    assert_eq!(
        r.node("chamber", "Wait for the crossover pressure"),
        NodeStatus::Failure
    );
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
    // Roughing takes about 30 s on the simulator's chamber, and the turbo
    // 6 s to reach speed.
    assert_eq!(r.finish("chamber", 6000), RunStatus::Succeeded);
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Closed);
    assert_eq!(r.valve("chamber.v_fore"), ValveState::Open);
    assert_eq!(r.valve("chamber.v_gate"), ValveState::Open);
    assert_eq!(r.valve("chamber.v_vent"), ValveState::Closed);
    let DeviceStatus::TurboPump(turbo) = r.snap.devices[r.id("chamber.tmp").index()] else {
        panic!("a turbo pump");
    };
    assert_eq!(turbo.state, TurboState::AtSpeed);
    let nodes = &r.owner("chamber").nodes;
    assert!(nodes[..10].iter().all(|n| *n == NodeStatus::Success));
    assert!(nodes[10..].iter().all(|n| *n == NodeStatus::Idle));

    assert_eq!(r.start("chamber", "argon_oxygen"), Applied);
    assert_eq!(r.state("chamber"), Some("gas_starting"));
    assert_eq!(r.finish("chamber", 2000), RunStatus::Succeeded);
    assert_eq!(r.state("chamber"), Some("gas_flowing"));

    assert_eq!(r.start("chamber", "gas_off"), Applied);
    assert_eq!(r.state("chamber"), Some("gas_stopping"));
    assert_eq!(r.finish("chamber", 2000), RunStatus::Succeeded);
    // The gate open and the turbo at speed: back to high vacuum.
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    assert_eq!(r.valve("chamber.v_ar"), ValveState::Closed);
}

/// The gases switched off in a chamber that is not pumped do not claim a
/// vacuum: one system has one state (D102).
#[test]
fn gas_off_in_a_vented_chamber_ends_in_gas_off() {
    let mut r = demo();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "gas_off"), Applied);
    assert_eq!(r.finish("chamber", 2000), RunStatus::Succeeded);
    assert_eq!(r.state("chamber"), Some("gas_off"));
    assert_eq!(r.node("chamber", "Still pumped"), NodeStatus::Failure);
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
    let mut r = two_systems();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "pump_down"), Applied);
    assert_eq!(r.start("gasbox", "argon_oxygen"), Applied);
    r.steps(100);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Open);
    assert_eq!(r.command(Command::AllOff), Applied);
    for name in ["chamber", "gasbox"] {
        let owner = *r.owner(name);
        assert_eq!(owner.mode, Mode::Manual, "{name}");
        assert_eq!(owner.run, RunStatus::Halted, "{name}");
        assert_eq!(owner.halted_by, Some(HaltCause::AllOff), "{name}");
        assert_eq!(owner.state, None, "{name}");
    }
    // Then it does what it does today: every output off.
    r.steps(300);
    for valve in ["chamber.v_rough", "gasbox.v_ar", "gasbox.v_o2"] {
        assert_eq!(r.valve(valve), ValveState::Closed, "{valve}");
    }
    assert_eq!(
        r.owner("chamber").run,
        RunStatus::Halted,
        "nothing restarts"
    );
    // All off in Behavior mode with nothing running: Manual all the same.
    r.behavior_mode();
    assert_eq!(r.command(Command::AllOff), Applied);
    assert_eq!(r.owner("chamber").mode, Mode::Manual);
}

#[test]
fn a_lost_bus_stops_every_behavior_and_nothing_restarts() {
    let mut r = two_systems();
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
    assert_eq!(chamber.run, RunStatus::Halted);
    assert_eq!(chamber.halted_by, Some(HaltCause::BusLost));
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
    assert_eq!(chamber.run, RunStatus::Halted, "nothing restarts");
    assert_eq!(chamber.state, None);
    assert_eq!(r.snap.bus_losses, 1);
}

#[test]
fn a_task_built_without_behaviors_stays_manual() {
    let bus = resolve(
        "bus.toml",
        &demo_bus_without_plasma(),
        &Catalogue::builtin().unwrap(),
    )
    .unwrap();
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

// The tool: its run node, its conditions on system states, its state.

#[test]
fn the_tool_starts_with_its_state_unknown_and_nothing_running() {
    let r = tooled();
    let tool = r.owner("tool");
    assert_eq!(tool.mode, Mode::Behavior, "the tool has no mode");
    assert_eq!(tool.state, None);
    assert_eq!(tool.run, RunStatus::Idle);
    assert_eq!(tool.behavior, None);
}

#[test]
fn prepare_runs_each_systems_behavior_in_turn_to_ready() {
    let mut r = two_systems();
    r.behavior_mode();
    assert_eq!(r.start("tool", "prepare"), Applied);
    // The run node starts the chamber's behavior in the tool's own first
    // tick, and that behavior has its first tick in the same cycle.
    assert_eq!(r.state("tool"), Some("preparing"));
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.state("chamber"), Some("pumping_down"));
    assert_eq!(r.owner("gasbox").run, RunStatus::Idle, "not yet");
    let nodes = r.owner("tool").nodes;
    assert_eq!(nodes[1], NodeStatus::Success, "set_state");
    assert_eq!(nodes[2], NodeStatus::Running, "run chamber.pump_down");
    assert_eq!(nodes[3], NodeStatus::Idle, "run gasbox.argon_oxygen");

    assert_eq!(r.finish("chamber", 6000), RunStatus::Succeeded);
    // The tool sees it on its next tick and starts the gases.
    r.step(&[]);
    assert_eq!(r.owner("tool").nodes[2], NodeStatus::Success);
    assert_eq!(r.owner("gasbox").run, RunStatus::Running);
    assert_eq!(r.state("tool"), Some("preparing"));

    assert_eq!(r.finish("tool", 2000), RunStatus::Succeeded);
    assert_eq!(r.state("tool"), Some("ready"));
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    assert_eq!(r.state("gasbox"), Some("flowing"));
    let nodes = r.owner("tool").nodes;
    assert!(nodes[..5].iter().all(|n| *n == NodeStatus::Success));
    // Both systems are still in Behavior, with nothing running.
    for name in ["chamber", "gasbox"] {
        assert_eq!(r.owner(name).mode, Mode::Behavior);
        assert_eq!(r.owner(name).run, RunStatus::Succeeded);
    }
}

/// The demo's `prepare` on its one system: two run nodes on the chamber,
/// one after the other.
#[test]
fn prepare_runs_the_chambers_behaviors_one_after_the_other() {
    let mut r = demo();
    r.behavior_mode();
    assert_eq!(r.start("tool", "prepare"), Applied);
    assert_eq!(r.state("chamber"), Some("pumping_down"));
    let nodes = r.owner("tool").nodes;
    assert_eq!(nodes[2], NodeStatus::Running, "run chamber.pump_down");
    assert_eq!(nodes[3], NodeStatus::Idle, "run chamber.argon_oxygen");

    assert_eq!(r.finish("chamber", 6000), RunStatus::Succeeded);
    // The tool sees it on its next tick and starts the gases on the same
    // system, which is idle again.
    r.step(&[]);
    assert_eq!(r.owner("tool").nodes[2], NodeStatus::Success);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.state("chamber"), Some("gas_starting"));

    assert_eq!(r.finish("tool", 2000), RunStatus::Succeeded);
    assert_eq!(r.state("tool"), Some("ready"));
    assert_eq!(r.state("chamber"), Some("gas_flowing"));
    assert_eq!(r.owner("chamber").mode, Mode::Behavior);
}

#[test]
fn a_run_node_fails_at_once_on_a_system_in_manual() {
    let mut r = tooled();
    assert_eq!(r.mode("chamber", Mode::Manual), Applied);
    // The tool has no mode: the start is accepted, and the node fails.
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
    assert_eq!(
        r.failure("tool"),
        Failure {
            node: r.node_index("tool", "Hold"),
            reason: FailReason::NotStarted {
                system: r.system("chamber"),
                reason: RejectReason::SystemInManual,
            },
        }
    );
    assert_eq!(r.state("tool"), None, "a failure leaves the state unknown");
    assert_eq!(r.owner("chamber").run, RunStatus::Idle);
}

#[test]
fn a_run_node_fails_at_once_on_a_system_that_is_running() {
    let mut r = tooled();
    assert_eq!(r.start("chamber", "hold"), Applied);
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
    assert_eq!(
        r.failure("tool").reason,
        FailReason::NotStarted {
            system: r.system("chamber"),
            reason: RejectReason::Busy,
        }
    );
    // The behavior the person started is not the tool's to stop.
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.state("chamber"), Some("holding"));
}

#[test]
fn two_run_nodes_on_one_system_at_once() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "twice"), Applied);
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
    assert_eq!(
        r.failure("tool"),
        Failure {
            node: r.node_index("tool", "Second"),
            reason: FailReason::NotStarted {
                system: r.system("chamber"),
                reason: RejectReason::Busy,
            },
        }
    );
    // The parallel node halted the first, which aborts its behavior; with
    // no `on_abort` that halts it (Goal 11, D121).
    assert_eq!(r.owner("chamber").run, RunStatus::Halted);
    assert_eq!(r.owner("chamber").halted_by, Some(HaltCause::Abort));
}

#[test]
fn a_run_nodes_result_is_the_behaviors_result() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "claim_chamber"), Applied);
    assert_eq!(r.state("tool"), Some("busy"));
    assert_eq!(r.finish("tool", 10), RunStatus::Succeeded);
    assert_eq!(r.state("tool"), Some("done"));
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    assert_eq!(r.node("tool", "Claim"), NodeStatus::Success);
    assert_eq!(
        r.node("tool", "Chamber at high vacuum"),
        NodeStatus::Success
    );
    // Starting another does not change the state (D74) until it sets one.
    assert_eq!(r.start("tool", "check_vacuum"), Applied);
    assert_eq!(r.state("tool"), Some("done"));
}

#[test]
fn a_system_behavior_that_fails_fails_the_run_node() {
    let mut r = two_systems();
    // Hydrogen is opened by hand first, so the gas box's behavior fails
    // on the oxygen valve's interlock.
    assert_eq!(r.device("gasbox.v_h2", DeviceCommand::Open), Applied);
    r.settle("gasbox.v_h2", ValveState::Open);
    r.behavior_mode();
    assert_eq!(r.start("tool", "prepare"), Applied);
    assert_eq!(r.finish("tool", 7000), RunStatus::Failed);
    assert_eq!(
        r.failure("tool"),
        Failure {
            node: 3,
            reason: FailReason::Child {
                system: r.system("gasbox"),
            },
        }
    );
    assert_eq!(r.state("tool"), None);
    // Why is on the system: its own failure names the valve.
    assert_eq!(r.owner("gasbox").run, RunStatus::Failed);
    assert!(matches!(
        r.failure("gasbox").reason,
        FailReason::Rejected {
            reason: RejectReason::Interlocked,
            ..
        }
    ));
    // The chamber finished its part, and still says so.
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    assert_eq!(r.valve("chamber.v_gate"), ValveState::Open);
}

#[test]
fn a_device_fault_in_a_system_fails_the_tools_behavior() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    // The chamber sees the fault in the cycle it happens. The tool ticks
    // before the systems, so it sees the chamber's failure the cycle after.
    r.fault_rough();
    assert_eq!(r.owner("chamber").run, RunStatus::Failed);
    assert_eq!(r.owner("tool").run, RunStatus::Running);
    r.step(&[]);
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
    assert_eq!(
        r.failure("tool"),
        Failure {
            node: r.node_index("tool", "Hold"),
            reason: FailReason::Child {
                system: r.system("chamber"),
            },
        }
    );
    assert_eq!(r.state("tool"), None);
}

#[test]
fn a_person_stopping_the_systems_behavior_fails_the_run_node() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    r.steps(5);
    assert_eq!(r.owner("tool").run, RunStatus::Running);
    assert_eq!(r.stop("chamber"), Applied);
    assert_eq!(r.owner("chamber").run, RunStatus::Halted);
    assert_eq!(r.owner("chamber").halted_by, Some(HaltCause::Person));
    // The tool ticks after the request is applied, in the same cycle.
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
    assert_eq!(
        r.failure("tool").reason,
        FailReason::Child {
            system: r.system("chamber"),
        }
    );
    assert_eq!(r.state("tool"), None);
}

#[test]
fn switching_the_system_to_manual_fails_the_run_node() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    r.steps(5);
    assert_eq!(r.mode("chamber", Mode::Manual), Applied);
    assert_eq!(r.owner("chamber").halted_by, Some(HaltCause::Manual));
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
    assert_eq!(r.node("tool", "Hold"), NodeStatus::Failure);
}

#[test]
fn a_behavior_a_person_starts_next_is_not_the_run_nodes() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    r.steps(5);
    // Stop and start again in one cycle: the chamber is running when the
    // tool ticks, but not what the run node started.
    let chamber = Owner::System(r.system("chamber"));
    let behavior = r.behavior_id("chamber", "hold");
    r.step(&[
        Command::Behavior {
            owner: chamber,
            behavior,
            action: BehaviorAction::Halt,
            recipe: None,
        },
        Command::Behavior {
            owner: chamber,
            behavior,
            action: BehaviorAction::Start,
            recipe: None,
        },
    ]);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
    r.steps(5);
    assert_eq!(r.owner("chamber").run, RunStatus::Running, "left alone");
}

#[test]
fn stopping_the_tool_stops_what_its_run_node_started() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    r.steps(5);
    assert_eq!(r.state("tool"), Some("busy"));
    assert_eq!(r.stop("tool"), Applied);
    let tool = *r.owner("tool");
    assert_eq!(tool.run, RunStatus::Halted);
    assert_eq!(tool.halted_by, Some(HaltCause::Person));
    assert_eq!(tool.state, None);
    assert_eq!(r.node("tool", "Hold"), NodeStatus::Idle, "halted");
    let chamber = *r.owner("chamber");
    assert_eq!(chamber.run, RunStatus::Halted);
    assert_eq!(chamber.halted_by, Some(HaltCause::Parent));
    assert_eq!(chamber.state, None);
    assert_eq!(chamber.mode, Mode::Behavior, "the mode is not touched");
    // Nothing is running now.
    assert_eq!(r.stop("tool"), Rejected(RejectReason::NotRunning));
}

#[test]
fn stopping_the_tool_leaves_a_behavior_it_did_not_start() {
    let mut r = tooled();
    assert_eq!(r.start("gasbox", "argon_oxygen"), Applied);
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    assert_eq!(r.stop("tool"), Applied);
    assert_eq!(r.owner("chamber").run, RunStatus::Halted);
    assert_eq!(r.owner("gasbox").run, RunStatus::Running);
}

#[test]
fn a_parallel_node_that_fails_stops_the_other_run() {
    let mut r = tooled();
    assert_eq!(r.mode("gasbox", Mode::Manual), Applied);
    assert_eq!(r.start("tool", "both"), Applied);
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
    assert_eq!(
        r.failure("tool"),
        Failure {
            node: r.node_index("tool", "Gases"),
            reason: FailReason::NotStarted {
                system: r.system("gasbox"),
                reason: RejectReason::SystemInManual,
            },
        }
    );
    // Aborted, and with no `on_abort` halted (Goal 11, D121).
    assert_eq!(r.owner("chamber").run, RunStatus::Halted);
    assert_eq!(r.owner("chamber").halted_by, Some(HaltCause::Abort));
}

#[test]
fn the_tool_runs_one_behavior_at_a_time() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    assert_eq!(
        r.start("tool", "check_vacuum"),
        Rejected(RejectReason::Busy)
    );
    let unknown = Command::Behavior {
        owner: Owner::Tool,
        behavior: BehaviorId(99),
        action: BehaviorAction::Start,
        recipe: None,
    };
    assert_eq!(r.command(unknown), Rejected(RejectReason::UnknownTarget));
    assert_eq!(r.owner("tool").run, RunStatus::Running);
}

#[test]
fn a_tool_condition_holds_only_on_the_declared_state() {
    let mut r = tooled();
    // `unknown` is no state a condition can hold on.
    assert_eq!(r.start("tool", "check_vacuum"), Applied);
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
    assert_eq!(
        r.failure("tool"),
        Failure {
            node: r.node_index("tool", "Chamber at high vacuum"),
            reason: FailReason::Node,
        }
    );
    // Another declared state is not it either.
    assert_eq!(r.start("chamber", "hold"), Applied);
    assert_eq!(r.state("chamber"), Some("holding"));
    assert_eq!(r.start("tool", "check_vacuum"), Applied);
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
    assert_eq!(r.stop("chamber"), Applied);

    assert_eq!(r.start("chamber", "claim"), Applied);
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    assert_eq!(r.start("tool", "check_vacuum"), Applied);
    assert_eq!(r.owner("tool").run, RunStatus::Succeeded);
    assert_eq!(r.state("tool"), Some("done"));
}

#[test]
fn a_tool_wait_until_waits_for_a_system_state_and_times_out() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "wait_for_vacuum"), Applied);
    r.steps(5);
    assert_eq!(r.owner("tool").run, RunStatus::Running);
    assert_eq!(r.start("chamber", "claim"), Applied);
    // The chamber ticks after the tool; the tool sees the state next cycle.
    r.step(&[]);
    assert_eq!(r.owner("tool").run, RunStatus::Succeeded);

    // The claim is gone once the chamber is in Manual: 200 ms at 10 ms.
    assert_eq!(r.mode("chamber", Mode::Manual), Applied);
    assert_eq!(r.start("tool", "wait_for_vacuum"), Applied);
    assert_eq!(r.finish("tool", 30), RunStatus::Failed);
    assert_eq!(
        r.failure("tool"),
        Failure {
            node: 0,
            reason: FailReason::TimedOut,
        }
    );
}

#[test]
fn all_off_stops_the_tool_and_each_system_says_all_off() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    r.steps(5);
    assert_eq!(r.command(Command::AllOff), Applied);
    let tool = *r.owner("tool");
    assert_eq!(tool.run, RunStatus::Halted);
    assert_eq!(tool.halted_by, Some(HaltCause::AllOff));
    assert_eq!(tool.state, None);
    let chamber = *r.owner("chamber");
    assert_eq!(chamber.run, RunStatus::Halted);
    assert_eq!(chamber.halted_by, Some(HaltCause::AllOff), "not `parent`");
    assert_eq!(chamber.mode, Mode::Manual);
    r.steps(50);
    assert_eq!(r.owner("tool").run, RunStatus::Halted, "nothing restarts");
}

#[test]
fn all_off_makes_an_idle_tools_state_unknown() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "claim_chamber"), Applied);
    assert_eq!(r.finish("tool", 10), RunStatus::Succeeded);
    assert_eq!(r.state("tool"), Some("done"));
    assert_eq!(r.command(Command::AllOff), Applied);
    assert_eq!(r.state("tool"), None);
    assert_eq!(r.owner("tool").run, RunStatus::Succeeded, "it had ended");
}

#[test]
fn a_lost_bus_stops_the_tool_and_nothing_restarts() {
    let mut r = tooled();
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    r.steps(5);
    r.plugged.store(false, Ordering::Relaxed);
    // A short loss of process data ticks no tree and stops nothing.
    r.steps(BUS_LOSS_CYCLES - 1);
    assert_eq!(r.owner("tool").run, RunStatus::Running);
    r.step(&[]);
    let tool = *r.owner("tool");
    assert_eq!(tool.run, RunStatus::Halted);
    assert_eq!(tool.halted_by, Some(HaltCause::BusLost));
    assert_eq!(tool.state, None);
    assert_eq!(r.owner("chamber").halted_by, Some(HaltCause::BusLost));

    // Without process data a start is refused; Stop never is, though
    // here nothing runs.
    assert_eq!(
        r.start("tool", "hold_chamber"),
        Rejected(RejectReason::NotExchanging)
    );
    assert_eq!(r.stop("tool"), Rejected(RejectReason::NotRunning));

    r.plugged.store(true, Ordering::Relaxed);
    r.steps(200);
    assert_eq!(r.owner("tool").run, RunStatus::Halted, "nothing restarts");
    assert_eq!(r.owner("chamber").mode, Mode::Manual);
}

// Loading a tree while the task runs, and the event ring.

/// A one-node behavior that sets state `state`.
fn sets(state: u8) -> Option<Box<Behavior>> {
    let tree = Tree::build(vc_bt::Spec::Leaf(Leaf::SetState(StateId(state)))).unwrap();
    Some(Box::new(Behavior {
        tree,
        ignore_device_faults: false,
        interruptible: true,
        recipe: None,
        passes: None,
        log: None,
    }))
}

fn load_of(owner: Owner, slot: u8, behavior: Option<Box<Behavior>>, version: u32) -> Load {
    Load {
        version,
        entries: vec![LoadEntry {
            owner,
            slot: BehaviorId(slot),
            behavior,
        }],
        states: Vec::new(),
        result: None,
        recipes: Vec::new(),
        settings: Vec::new(),
    }
}

#[test]
fn a_tree_is_swapped_while_idle_and_refused_while_running() {
    let mut r = rig();
    r.behavior_mode();
    let chamber = Owner::System(r.system("chamber"));
    let hold = r.behavior_id("chamber", "hold");
    let claim = r.behavior_id("chamber", "claim");
    assert_eq!(r.start("chamber", "hold"), Applied);
    assert_eq!(r.owner("chamber").version, 0, "there since startup");

    // Over the one that is running: refused, and nothing changes.
    let mut load = load_of(chamber, hold.0, sets(0), 7);
    r.task.load(&mut load);
    assert_eq!(load.result, Some(Err(RejectReason::BehaviorRunning)));
    assert!(
        load.entries[0].behavior.is_some(),
        "it keeps what it brought"
    );
    r.steps(3);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);

    // A load is whole or nothing: one entry over the running behavior
    // refuses the other too.
    let mut both = load_of(chamber, claim.0, sets(0), 8);
    both.entries.push(LoadEntry {
        owner: chamber,
        slot: hold,
        behavior: sets(0),
    });
    r.task.load(&mut both);
    assert_eq!(both.result, Some(Err(RejectReason::BehaviorRunning)));

    // Over another slot while one runs: taken. `claim` set high_vacuum;
    // it now sets vented.
    let mut load = load_of(chamber, claim.0, sets(0), 9);
    r.task.load(&mut load);
    assert_eq!(load.result, Some(Ok(())));
    assert!(
        load.entries[0].behavior.is_some(),
        "what was there comes back"
    );
    assert_eq!(r.stop("chamber"), Applied);
    assert_eq!(r.start("chamber", "claim"), Applied);
    assert_eq!(r.state("chamber"), Some("vented"));
    assert_eq!(r.owner("chamber").version, 9);

    // An empty slot filled, and a filled one emptied.
    let mut load = load_of(chamber, 20, sets(1), 10);
    r.task.load(&mut load);
    assert_eq!(load.result, Some(Ok(())));
    assert!(load.entries[0].behavior.is_none(), "nothing was there");
    let start = |behavior| Command::Behavior {
        owner: chamber,
        behavior: BehaviorId(behavior),
        action: BehaviorAction::Start,
        recipe: None,
    };
    assert_eq!(r.command(start(20)), Applied);
    assert_eq!(r.state("chamber"), Some("holding"));
    let mut load = load_of(chamber, 20, None, 11);
    r.task.load(&mut load);
    assert_eq!(load.result, Some(Ok(())));
    assert_eq!(r.command(start(20)), Rejected(RejectReason::UnknownTarget));

    // No such owner, or no such slot.
    let mut load = load_of(Owner::System(9), 0, sets(0), 12);
    r.task.load(&mut load);
    assert_eq!(load.result, Some(Err(RejectReason::UnknownTarget)));
    let mut load = load_of(chamber, 200, sets(0), 13);
    r.task.load(&mut load);
    assert_eq!(load.result, Some(Err(RejectReason::BehaviorRunning)));
}

#[test]
fn a_change_of_states_needs_the_owner_idle_and_forgets_the_state() {
    let mut r = rig();
    r.behavior_mode();
    let chamber = Owner::System(r.system("chamber"));
    assert_eq!(r.start("chamber", "hold"), Applied);
    let states = |count| Load {
        version: 1,
        entries: Vec::new(),
        states: vec![(chamber, count)],
        result: None,
        recipes: Vec::new(),
        settings: Vec::new(),
    };
    let mut load = states(1);
    r.task.load(&mut load);
    assert_eq!(load.result, Some(Err(RejectReason::BehaviorRunning)));

    assert_eq!(r.stop("chamber"), Applied);
    assert_eq!(r.start("chamber", "claim"), Applied);
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    let mut load = states(1);
    r.task.load(&mut load);
    assert_eq!(load.result, Some(Ok(())));
    r.step(&[]);
    assert_eq!(r.state("chamber"), None);
    // `claim` sets the third state; there is now one.
    assert_eq!(r.start("chamber", "claim"), Applied);
    assert_eq!(r.owner("chamber").run, RunStatus::Failed);
}

#[test]
fn the_task_reports_what_each_owner_did() {
    let mut r = tooled();
    let description = r.description.clone();
    let (_client, mut core) = vc_api::local::link(description, 4);
    r.task.set_events(core.take_events().unwrap());
    let mut client = _client;
    assert_eq!(r.start("tool", "claim_chamber"), Applied);
    assert_eq!(r.finish("tool", 10), RunStatus::Succeeded);
    let events: Vec<_> = client.events().collect();
    let chamber = Owner::System(r.system("chamber"));
    let kinds = |owner| -> Vec<EventKind> {
        let of = events.iter().filter(|e| e.owner == owner);
        of.map(|e| e.kind).collect()
    };
    let claim_chamber = r.behavior_id("tool", "claim_chamber");
    let claim = r.behavior_id("chamber", "claim");
    assert_eq!(
        kinds(Owner::Tool),
        [
            EventKind::Started {
                behavior: claim_chamber,
                by_tool: false,
                run: 1
            },
            EventKind::State(Some(StateId(1))),
            EventKind::State(Some(StateId(2))),
            EventKind::Succeeded {
                behavior: claim_chamber
            },
        ]
    );
    assert_eq!(
        kinds(chamber),
        [
            EventKind::Started {
                behavior: claim,
                by_tool: true,
                run: 1
            },
            EventKind::State(Some(StateId(2))),
            EventKind::Succeeded { behavior: claim },
        ]
    );
    // In one cycle the tool comes first; cycles do not go backwards.
    assert!(events.windows(2).all(|w| w[0].cycle <= w[1].cycle));
    assert_eq!(r.snap.events_lost, 0);
}

#[test]
fn a_full_event_ring_drops_and_counts() {
    let mut r = rig();
    let (mut client, mut core) = vc_api::local::link(r.description.clone(), 4);
    r.task.set_events(core.take_events().unwrap());
    // Nobody reads: every mode change is one event.
    let changes = u64::try_from(vc_api::local::EVENT_CAPACITY).unwrap() + 10;
    for n in 0..changes {
        let mode = if n % 2 == 0 {
            Mode::Behavior
        } else {
            Mode::Manual
        };
        assert_eq!(r.mode("chamber", mode), Applied);
    }
    assert_eq!(r.snap.events_lost, 10);
    assert_eq!(
        client.events().count(),
        vc_api::local::EVENT_CAPACITY,
        "the oldest are kept"
    );
    // With room again, events flow and the count stays.
    assert_eq!(r.mode("chamber", Mode::Behavior), Applied);
    assert_eq!(client.events().count(), 1);
    assert_eq!(r.snap.events_lost, 10);
}

// The demo tool end to end on the simulator's chamber (steps 7.7, 7.13).

impl Rig {
    /// The chamber gauge's reading in Torr.
    fn pressure(&self) -> f32 {
        self.gauge("chamber.g_chamber")
    }

    /// A gauge's reading in Torr.
    fn gauge(&self, name: &str) -> f32 {
        match self.snap.devices[self.id(name).index()] {
            DeviceStatus::Gauge(g) => g.pressure.expect("a valid reading"),
            other => panic!("not a gauge: {other:?}"),
        }
    }
}

/// The load lock (D104), a second system: it pumps down and vents on its
/// own pump while the chamber does nothing.
#[test]
fn the_load_lock_pumps_down_and_vents() {
    let mut r = demo();
    r.behavior_mode();
    assert!(r.gauge("loadlock.g_lock") > 700.0);
    assert_eq!(r.start("loadlock", "pump_down"), Applied);
    assert_eq!(r.state("loadlock"), Some("pumping_down"));
    // About 15 s to 0.1 Torr.
    assert_eq!(r.finish("loadlock", 3000), RunStatus::Succeeded);
    assert_eq!(r.state("loadlock"), Some("rough_vacuum"));
    assert!(r.gauge("loadlock.g_lock") < 0.1);
    assert_eq!(r.valve("loadlock.v_rough"), ValveState::Open);
    // The chamber was not touched.
    assert_eq!(r.owner("chamber").run, RunStatus::Idle);
    assert!(r.pressure() > 700.0);

    // Its pump holds it a little above the pump's own 0.02 Torr.
    r.steps(3000);
    let held = r.gauge("loadlock.g_lock");
    assert!((0.02..0.05).contains(&held), "{held} Torr");

    assert_eq!(r.start("loadlock", "vent"), Applied);
    assert_eq!(r.finish("loadlock", 3000), RunStatus::Succeeded);
    assert_eq!(r.state("loadlock"), Some("vented"));
    assert!(r.gauge("loadlock.g_lock") > 700.0);
    assert_eq!(r.valve("loadlock.v_rough"), ValveState::Closed);
    assert_eq!(r.valve("loadlock.v_vent"), ValveState::Open);
}

/// The load lock's two valves block each other: it is never vented into
/// its pump.
#[test]
fn the_load_lock_is_not_vented_while_roughed() {
    let mut r = demo();
    assert_eq!(r.device("loadlock.v_rough", DeviceCommand::Open), Applied);
    r.settle("loadlock.v_rough", ValveState::Open);
    assert_eq!(
        r.device("loadlock.v_vent", DeviceCommand::Open),
        Rejected(RejectReason::Interlocked)
    );
    assert_eq!(r.device("loadlock.v_rough", DeviceCommand::Close), Applied);
    r.settle("loadlock.v_rough", ValveState::Closed);
    assert_eq!(r.device("loadlock.v_vent", DeviceCommand::Open), Applied);
    r.settle("loadlock.v_vent", ValveState::Open);
    assert_eq!(
        r.device("loadlock.v_rough", DeviceCommand::Open),
        Rejected(RejectReason::Interlocked)
    );
}

#[test]
fn prepare_and_shut_down_run_to_their_states() {
    let mut r = demo();
    // The chamber starts at atmosphere with everything closed.
    assert!(r.pressure() > 700.0, "{} Torr", r.pressure());
    r.behavior_mode();

    assert_eq!(r.start("tool", "prepare"), Applied);
    assert_eq!(r.state("tool"), Some("preparing"));
    // Roughing takes about 30 s from atmosphere to 0.1 Torr.
    r.steps(100);
    assert_eq!(r.state("chamber"), Some("pumping_down"));
    assert!(r.pressure() < 760.0 && r.pressure() > 0.1);
    assert_eq!(
        r.node("chamber", "Wait for the crossover pressure"),
        NodeStatus::Running
    );
    assert_eq!(r.finish("tool", 7000), RunStatus::Succeeded);
    assert_eq!(r.state("tool"), Some("ready"));
    // Pumped down, then the gases: the chamber's state is the last.
    assert_eq!(r.state("chamber"), Some("gas_flowing"));
    // The turbo against both gases: a few mTorr.
    assert!(r.pressure() < 0.01, "{} Torr", r.pressure());
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Closed);
    assert_eq!(r.valve("chamber.v_gate"), ValveState::Open);
    assert_eq!(r.valve("chamber.v_ar"), ValveState::Open);

    assert_eq!(r.start("tool", "shut_down"), Applied);
    assert_eq!(r.state("tool"), Some("shutting_down"));
    assert_eq!(r.finish("tool", 4000), RunStatus::Succeeded);
    assert_eq!(r.state("tool"), Some("idle"));
    assert_eq!(r.state("chamber"), Some("vented"));
    assert!(r.pressure() > 700.0, "{} Torr", r.pressure());
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Closed);
    assert_eq!(r.valve("chamber.v_gate"), ValveState::Closed);
    assert_eq!(r.valve("chamber.v_fore"), ValveState::Closed);
    assert_eq!(r.valve("chamber.v_vent"), ValveState::Open);
    assert_eq!(r.valve("chamber.v_ar"), ValveState::Closed);
    let DeviceStatus::TurboPump(turbo) = r.snap.devices[r.id("chamber.tmp").index()] else {
        panic!("a turbo pump");
    };
    assert_eq!(turbo.state, TurboState::Stopped);

    // And round again: pump_down closes the vent valve first.
    assert_eq!(r.start("tool", "prepare"), Applied);
    assert_eq!(r.finish("tool", 7000), RunStatus::Succeeded);
    assert_eq!(r.valve("chamber.v_vent"), ValveState::Closed);
    assert!(r.pressure() < 0.1);
}

#[test]
fn a_vent_that_cannot_reach_atmosphere_times_out_and_the_tool_fails_with_it() {
    let mut r = demo();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "pump_down"), Applied);
    assert_eq!(r.finish("chamber", 6000), RunStatus::Succeeded);
    // The gauge stuck at 1 mTorr: the vent waits its 120 s and fails.
    r.force("ai.ch1.value", Some(gauge_raw(3.0)));
    assert_eq!(r.start("tool", "shut_down"), Applied);
    assert_eq!(r.finish("tool", 14_000), RunStatus::Failed);
    assert_eq!(
        r.failure("chamber"),
        Failure {
            node: r.node_index("chamber", "Wait for 705 Torr"),
            reason: FailReason::TimedOut,
        }
    );
    assert_eq!(r.state("chamber"), None);
    assert_eq!(r.state("tool"), None);
    // A failure runs the vent's on_abort (Goal 11), which closes the
    // vent valve again.
    assert_eq!(r.valve("chamber.v_vent"), ValveState::Closed);
}

// Trips (Goal 8 step 8.4, D94): the gate valve closes by itself above
// 0.1 Torr, and that fails the chamber's behavior.

const GATE: &str = "chamber.v_gate";
const GAUGE: &str = "ai.ch1.value";

/// [`CHAMBER`] and [`TOOL`] on the two-system fixture with `on_lost` on the gate
/// valve's pressure interlock, the chamber held at 1 mTorr, the gate
/// opened by hand, and both systems in Behavior.
fn tripping() -> Rig {
    let reason = "reason = \"chamber below 0.1 Torr\"\non_lost = \"valve.close\"\n";
    assert_eq!(TWO_SYSTEM_DEVICES.matches(reason).count(), 1);
    let behaviors = "\"behaviors\": [\n";
    assert_eq!(CHAMBER.matches(behaviors).count(), 1);
    let reset_gate = r#"{ "name": "reset_gate", "root": { "kind": "command", "title": "Reset gate",
        "commands": [ { "device": "v_gate", "command": "valve.reset" } ] } },
    { "name": "close_gate", "root": { "kind": "command", "title": "Close gate",
        "commands": [ { "device": "v_gate", "command": "valve.close", "until": "closed" } ] } },"#;
    let chamber = CHAMBER.replace(behaviors, &format!("{behaviors}{reset_gate}\n"));
    let mut r = rig_devices(
        TWO_SYSTEM_DEVICES,
        &chamber,
        &[("gasbox", TWO_SYSTEM_BEHAVIORS[2].1)],
        Some(TOOL),
    );
    r.force(GAUGE, Some(gauge_raw(3.0)));
    r.steps(2);
    assert_eq!(r.device(GATE, DeviceCommand::Open), Applied);
    r.settle(GATE, ValveState::Open);
    r.behavior_mode();
    r
}

impl Rig {
    fn tripped(&self, name: &str) -> u16 {
        self.snap.interlocks[self.id(name).index()].tripped
    }
}

#[test]
fn a_trip_fails_the_systems_behavior_and_the_tools_run() {
    let mut r = tripping();
    assert_eq!(r.start("tool", "hold_chamber"), Applied);
    r.steps(5);
    assert_eq!(r.state("chamber"), Some("holding"));
    assert_eq!(r.owner("chamber").run, RunStatus::Running);

    // 10 Torr. In Behavior nobody could have closed it by hand.
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(4);
    assert_eq!(r.tripped(GATE), 0b1);
    assert_eq!(r.owner("chamber").run, RunStatus::Failed);
    assert_eq!(
        r.failure("chamber"),
        Failure {
            node: 0,
            reason: FailReason::Tripped {
                device: r.id(GATE),
                interlock: 0,
            },
        }
    );
    assert_eq!(r.state("chamber"), None);
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
    assert_eq!(
        r.failure("tool"),
        Failure {
            node: r.node_index("tool", "Hold"),
            reason: FailReason::Child {
                system: r.system("chamber"),
            },
        }
    );
    // The gas box was not touched.
    assert_eq!(r.owner("gasbox").run, RunStatus::Idle);
    r.settle(GATE, ValveState::Closed);
}

#[test]
fn a_trip_makes_an_idle_chambers_state_unknown() {
    let mut r = tripping();
    assert_eq!(r.start("chamber", "claim"), Applied);
    assert_eq!(r.finish("chamber", 10), RunStatus::Succeeded);
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(4);
    assert_eq!(r.tripped(GATE), 0b1);
    assert_eq!(r.state("chamber"), None);
    assert_eq!(r.owner("chamber").run, RunStatus::Succeeded);
}

/// The arm is not home, so the trip is held (D93): nothing has moved,
/// and the behavior runs on.
#[test]
fn a_held_trip_does_not_fail_the_behavior() {
    let mut r = tripping();
    assert_eq!(r.start("chamber", "hold"), Applied);
    r.force("di_rf.arm_home", Some(0));
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(10);
    assert_eq!(r.snap.interlocks[r.id(GATE).index()].held, 0b1);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.state("chamber"), Some("holding"));
    // Let through, it fails it.
    r.force("di_rf.arm_home", Some(1));
    r.steps(4);
    assert_eq!(r.owner("chamber").run, RunStatus::Failed);
    assert!(matches!(
        r.failure("chamber").reason,
        FailReason::Tripped { .. }
    ));
}

/// A tree's own command to the device in the cycle of the trip is
/// displaced, and the behavior fails as tripped.
#[test]
fn a_trees_command_displaced_by_a_trip() {
    let mut r = tripping();
    r.force(GAUGE, Some(gauge_raw(7.0)));
    // The valve sees the pressure, and trips, in this cycle.
    assert_eq!(r.tripped(GATE), 0);
    assert_eq!(r.start("chamber", "reset_gate"), Applied);
    assert_eq!(r.tripped(GATE), 0b1, "the trip went first");
    assert_eq!(r.snap.rejected_commands, 1, "the tree's Reset");
    r.steps(2);
    assert_eq!(r.owner("chamber").run, RunStatus::Failed);
    assert_eq!(
        r.failure("chamber"),
        Failure {
            node: 0,
            reason: FailReason::Tripped {
                device: r.id(GATE),
                interlock: 0,
            },
        }
    );
    r.settle(GATE, ValveState::Closed);
}

/// A command a tree sends to a tripped device, and the device takes,
/// ends the mark, as a person's does.
#[test]
fn a_trees_command_ends_the_tripped_mark() {
    let mut r = tripping();
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(3);
    assert_eq!(r.tripped(GATE), 0b1);
    r.settle(GATE, ValveState::Closed);
    assert_eq!(r.start("chamber", "close_gate"), Applied);
    assert_eq!(r.finish("chamber", 10), RunStatus::Succeeded);
    assert_eq!(r.tripped(GATE), 0);
}

/// The demo tool's own trip (step 8.6): opening the gate at crossover does
/// not push the chamber over 0.1 Torr, `vent` closes the gate first, and
/// the argon and oxygen of `argon_oxygen` stay under it with the turbo
/// pumping.
#[test]
fn the_demo_behaviors_never_trip_the_gate() {
    let mut r = demo();
    r.behavior_mode();
    let gauge = r.id("chamber.g_chamber").index();
    let mut highest = 0.0f32;
    let mut run = |r: &mut Rig, owner: &str, behavior: &str, max: u32| {
        assert_eq!(r.start(owner, behavior), Applied);
        for _ in 0..max {
            r.step(&[]);
            let status = r.snap.interlocks[r.id(GATE).index()];
            assert_eq!((status.tripped, status.held), (0, 0), "{behavior}");
            if r.valve(GATE) == ValveState::Open
                && let DeviceStatus::Gauge(g) = r.snap.devices[gauge]
            {
                highest = highest.max(g.pressure.unwrap());
            }
            if r.owner(owner).run != RunStatus::Running {
                break;
            }
        }
        assert_eq!(r.owner(owner).run, RunStatus::Succeeded, "{behavior}");
    };
    run(&mut r, "chamber", "pump_down", 6000);
    run(&mut r, "chamber", "argon_oxygen", 2000);
    // With the gases flowing, until the pressure has settled.
    for _ in 0..6000 {
        r.step(&[]);
        assert_eq!(r.tripped(GATE), 0, "the gases");
    }
    let flowing = match r.snap.devices[gauge] {
        DeviceStatus::Gauge(g) => g.pressure.unwrap(),
        _ => unreachable!(),
    };
    assert_eq!(r.valve(GATE), ValveState::Open);
    run(&mut r, "chamber", "gas_off", 2000);
    run(&mut r, "chamber", "vent", 20000);
    // Well under the limit, so the trip needs no delay.
    assert!(highest < 0.02 && flowing < 0.02, "{highest} {flowing}");
}

/// A trip during `pump_down` itself: the pressure rises while its last
/// command waits for the gate valve.
#[test]
fn a_trip_fails_pump_down_while_the_gate_opens() {
    let mut r = demo();
    r.behavior_mode();
    assert_eq!(r.start("chamber", "pump_down"), Applied);
    for _ in 0..6000 {
        if r.valve(GATE) == ValveState::Opening {
            break;
        }
        r.step(&[]);
    }
    assert_eq!(r.node("chamber", "Open gate valve"), NodeStatus::Running);
    r.force(GAUGE, Some(gauge_raw(7.0)));
    assert_eq!(r.finish("chamber", 10), RunStatus::Failed);
    assert!(matches!(
        r.failure("chamber").reason,
        FailReason::Tripped { interlock: 0, .. }
    ));
    assert_eq!(r.state("chamber"), None);
    r.settle(GATE, ValveState::Closed);
}

// Recipes in the cyclic task (Goal 9 step 9.4, D98, D99): a table in the
// system's slot, a start that names it, its values read step by step.

/// A recipe behavior on the demo chamber: the regulation a run parameter
/// (D103), and per step a time, an argon flow, and an RF power. Behavior
/// 0 is `process`, 1 is `other`, of the same shape, and 2 `hold`, which
/// takes no recipe.
const RECIPE_CHAMBER: &str = r#"{
  "states": ["processing", "done"],
  "behaviors": [
    { "name": "process",
      "recipe": {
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
          { "kind": "sequence", "children": [
            { "kind": "check", "title": "Load?",
              "conditions": [ { "param": "rf_mode", "is": "load" } ] },
            { "kind": "command", "title": "Regulate load",
              "commands": [ { "device": "rf", "command": "rf.regulate_load" } ] } ] },
          { "kind": "check", "title": "Forward?",
            "conditions": [ { "param": "rf_mode", "is": "forward" } ] } ] },
        { "kind": "command", "title": "Open argon", "commands": [
          { "device": "v_ar", "command": "valve.open", "until": "open" } ] },
        { "kind": "steps", "children": [
          { "kind": "sequence", "children": [
            { "kind": "command", "title": "Set flow and power", "timeout_ms": 10000,
              "commands": [
                { "device": "mfc_ar", "command": "mfc.set_flow",
                  "value": { "param": "ar_flow" }, "until": "controlling" },
                { "device": "rf", "command": "rf.set_power",
                  "value": { "param": "rf_power" } } ] },
            { "kind": "command", "title": "RF on", "timeout_ms": 5000,
              "commands": [ { "device": "rf", "command": "rf.on", "until": "on" } ] },
            { "kind": "wait", "title": "Step time", "ms": { "param": "time" } } ] } ] },
        { "kind": "command", "title": "Off", "timeout_ms": 10000, "commands": [
          { "device": "rf", "command": "rf.off", "until": "off" },
          { "device": "mfc_ar", "command": "mfc.set_flow", "value": 0, "until": "idle" } ] },
        { "kind": "command", "title": "Close argon", "commands": [
          { "device": "v_ar", "command": "valve.close", "until": "closed" } ] },
        { "kind": "set_state", "state": "done" } ] } },
    { "name": "other",
      "recipe": {
        "run": [ { "name": "rf_mode", "type": "choice",
                   "options": [ { "name": "forward" }, { "name": "load" } ],
                   "default": "forward" } ],
        "step": [
          { "name": "time", "type": "time", "min": 0.1, "max": 60, "default": 1 },
          { "name": "ar_flow", "type": "float", "min": 5, "max": 150, "default": 50 },
          { "name": "rf_power", "type": "float", "min": 10, "max": 600, "default": 100 } ] },
      "root": { "kind": "sequence", "children": [
        { "kind": "check", "conditions": [ { "param": "rf_mode", "is": "load" } ] },
        { "kind": "steps", "children": [ { "kind": "sequence", "children": [
          { "kind": "wait", "ms": { "param": "time" } },
          { "kind": "command", "commands": [
            { "device": "mfc_ar", "command": "mfc.set_flow", "value": { "param": "ar_flow" } },
            { "device": "rf", "command": "rf.set_power", "value": { "param": "rf_power" } } ] }
          ] } ] } ] } },
    { "name": "hold", "root": { "kind": "wait", "ms": 600000 } }
  ]
}"#;

/// The demo tool with [`RECIPE_CHAMBER`], the chamber pumped down (see
/// [`Rig::pump`]) and in Behavior.
fn recipes() -> Rig {
    let mut r = rig_devices(DEMO_DEVICES, RECIPE_CHAMBER, &[DEMO_BEHAVIORS[2]], None);
    r.pump();
    assert_eq!(r.mode("chamber", Mode::Behavior), Applied);
    r
}

/// Two steps: 0.3 s of 50 sccm and 100 W, then 0.5 s of 100 sccm and
/// 200 W. `mode` is 0 for forward, 1 for load.
fn table(key: u32, behavior: u8, mode: f64) -> Box<RecipeTable> {
    RecipeTable::new(
        RecipeKey(key),
        BehaviorId(behavior),
        &[mode],
        &[vec![300.0, 50.0, 100.0], vec![500.0, 100.0, 200.0]],
    )
    .expect("a table")
}

impl Rig {
    /// Load `table` into the chamber's recipe slot; the load, with what
    /// the slot held.
    fn load_recipe(&mut self, table: Option<Box<RecipeTable>>) -> Load {
        let mut load = Load {
            version: 1,
            entries: Vec::new(),
            states: Vec::new(),
            recipes: vec![RecipeEntry {
                system: self.system("chamber"),
                table,
            }],
            settings: Vec::new(),
            result: None,
        };
        self.task.load(&mut load);
        load
    }

    fn start_recipe(&mut self, behavior: &str, recipe: Option<u32>) -> CommandResult {
        let behavior = self.behavior_id("chamber", behavior);
        self.command(Command::Behavior {
            owner: Owner::System(self.system("chamber")),
            behavior,
            action: BehaviorAction::Start,
            recipe: recipe.map(RecipeKey),
        })
    }

    fn mfc_setpoint(&self) -> f32 {
        match self.snap.devices[self.id("chamber.mfc_ar").index()] {
            DeviceStatus::Mfc(m) => m.setpoint,
            other => panic!("not an MFC: {other:?}"),
        }
    }

    fn rf(&self) -> vc_device::RfStatus {
        match self.snap.devices[self.id("chamber.rf").index()] {
            DeviceStatus::RfGenerator(rf) => rf,
            other => panic!("not an RF generator: {other:?}"),
        }
    }
}

#[test]
fn a_recipes_values_reach_the_devices_step_by_step() {
    let mut r = recipes();
    let description = r.description.clone();
    let (mut client, mut core) = vc_api::local::link(description, 4);
    r.task.set_events(core.take_events().unwrap());
    assert_eq!(r.load_recipe(Some(table(7, 0, 0.0))).result, Some(Ok(())));
    assert_eq!(r.start_recipe("process", Some(7)), Applied);

    // Per step: the setpoints seen while it ran, and how many cycles of
    // 10 ms its wait took.
    let mut seen: [Vec<(f32, f32)>; 2] = [Vec::new(), Vec::new()];
    let mut waited = [0u32; 2];
    for _ in 0..3000 {
        r.step(&[]);
        let owner = *r.owner("chamber");
        if let Some(step) = owner.step {
            let step = usize::from(step);
            seen[step].push((r.mfc_setpoint(), r.rf().setpoint));
            if r.node("chamber", "Step time") == vc_bt::NodeStatus::Running {
                waited[step] += 1;
            }
        }
        if owner.run != RunStatus::Running {
            break;
        }
    }
    let owner = *r.owner("chamber");
    assert_eq!(owner.run, RunStatus::Succeeded, "{:?}", owner.failure);
    assert_eq!(owner.recipe, Some(RecipeKey(7)));
    assert_eq!((owner.step, owner.steps), (Some(1), 2));
    assert_eq!(r.state("chamber"), Some("done"));
    // Each step's values, once its node had sent them.
    assert!(seen[0].contains(&(50.0, 100.0)), "{:?}", seen[0]);
    assert!(seen[1].contains(&(100.0, 200.0)), "{:?}", seen[1]);
    assert!(
        !seen[1].contains(&(50.0, 100.0)),
        "step 1 never reads step 0's"
    );
    // A time parameter waits as long as its value: 0.3 s and 0.5 s.
    assert!((29..=31).contains(&waited[0]), "{waited:?}");
    assert!((49..=51).contains(&waited[1]), "{waited:?}");
    // Then the tree switched everything off.
    assert_eq!(r.mfc_setpoint(), 0.0);
    assert!(!r.rf().rf_on);
    assert_eq!(r.valve("chamber.v_ar"), ValveState::Closed);

    // The event ring has each step as it began, once.
    let steps: Vec<_> = client
        .events()
        .filter_map(|e| match e.kind {
            EventKind::Step { step, of, .. } => Some((step, of)),
            _ => None,
        })
        .collect();
    assert_eq!(steps, [(0, 2), (1, 2)]);
}

#[test]
fn a_choice_takes_its_branch() {
    for (mode, load) in [(0.0, false), (1.0, true)] {
        let mut r = recipes();
        r.load_recipe(Some(table(1, 0, mode)));
        assert_eq!(r.start_recipe("process", Some(1)), Applied);
        assert_eq!(r.finish("chamber", 3000), RunStatus::Succeeded);
        let regulated = r.node("chamber", "Regulate load") == vc_bt::NodeStatus::Success;
        assert_eq!(regulated, load, "mode {mode}");
        assert_eq!(r.rf().mode == vc_device::RfMode::Load, load, "mode {mode}");
    }
}

#[test]
fn a_recipe_behavior_starts_only_on_the_table_it_names() {
    let mut r = recipes();
    // Nothing in the slot.
    assert_eq!(
        r.start_recipe("process", None),
        Rejected(RejectReason::NeedsRecipe)
    );
    assert_eq!(
        r.start_recipe("process", Some(1)),
        Rejected(RejectReason::RecipeNotLoaded)
    );
    // Another table in it.
    r.load_recipe(Some(table(2, 0, 0.0)));
    assert_eq!(
        r.start_recipe("process", Some(1)),
        Rejected(RejectReason::RecipeNotLoaded)
    );
    // A table compiled for another behavior, or of another size.
    r.load_recipe(Some(table(3, 1, 0.0)));
    assert_eq!(
        r.start_recipe("process", Some(3)),
        Rejected(RejectReason::RecipeNotLoaded)
    );
    let short = RecipeTable::new(RecipeKey(4), BehaviorId(0), &[0.0], &[vec![300.0, 50.0]]);
    r.load_recipe(short);
    assert_eq!(
        r.start_recipe("process", Some(4)),
        Rejected(RejectReason::RecipeNotLoaded)
    );
    assert_eq!(r.owner("chamber").run, RunStatus::Idle, "nothing ran");

    // A behavior that takes no recipe ignores the slot and the key.
    assert_eq!(r.start_recipe("hold", Some(99)), Applied);
    assert_eq!(r.owner("chamber").recipe, None);
}

#[test]
fn the_slot_is_kept_through_a_run_and_taken_after_it() {
    let mut r = recipes();
    r.load_recipe(Some(table(1, 0, 0.0)));
    assert_eq!(r.start_recipe("process", Some(1)), Applied);
    r.steps(5);
    // A save during the run: refused, and what was sent comes back.
    let mut changed = table(2, 0, 0.0);
    changed.key = RecipeKey(2);
    let load = r.load_recipe(Some(changed));
    assert_eq!(load.result, Some(Err(RejectReason::BehaviorRunning)));
    assert_eq!(
        load.recipes[0].table.as_ref().map(|t| t.key),
        Some(RecipeKey(2))
    );
    assert_eq!(r.finish("chamber", 3000), RunStatus::Succeeded);
    assert_eq!(r.owner("chamber").recipe, Some(RecipeKey(1)));

    // After it, the new table goes in, and the old one comes back to be
    // freed outside the cycle.
    let load = r.load_recipe(Some(table(2, 0, 0.0)));
    assert_eq!(load.result, Some(Ok(())));
    assert_eq!(
        load.recipes[0].table.as_ref().map(|t| t.key),
        Some(RecipeKey(1))
    );
    assert_eq!(
        r.start_recipe("process", Some(1)),
        Rejected(RejectReason::RecipeNotLoaded)
    );
    assert_eq!(r.start_recipe("process", Some(2)), Applied);

    // A behavior that takes no recipe does not hold the slot.
    let mut r = recipes();
    assert_eq!(r.start_recipe("hold", None), Applied);
    assert_eq!(r.load_recipe(Some(table(5, 0, 0.0))).result, Some(Ok(())));
}

#[test]
fn all_off_during_a_step_stops_the_run_and_switches_everything_off() {
    let mut r = recipes();
    r.load_recipe(Some(table(1, 0, 0.0)));
    assert_eq!(r.start_recipe("process", Some(1)), Applied);
    for _ in 0..3000 {
        r.step(&[]);
        if r.rf().rf_on && r.owner("chamber").step == Some(0) {
            break;
        }
    }
    assert!(r.rf().rf_on, "RF came on in step 0");
    assert_eq!(r.command(Command::AllOff), Applied);
    let owner = *r.owner("chamber");
    assert_eq!(owner.run, RunStatus::Halted);
    assert_eq!(owner.halted_by, Some(HaltCause::AllOff));
    assert_eq!(owner.mode, Mode::Manual);
    r.steps(100);
    assert!(!r.rf().rf_on);
    assert_eq!(r.mfc_setpoint(), 0.0);
    assert_eq!(r.valve("chamber.v_ar"), ValveState::Closed);
    // The table stays in the slot, and nothing restarts.
    r.steps(100);
    assert_eq!(r.owner("chamber").run, RunStatus::Halted);
    assert_eq!(r.mode("chamber", Mode::Behavior), Applied);
    assert_eq!(r.start_recipe("process", Some(1)), Applied);
}

#[test]
fn a_lost_bus_during_a_step_stops_the_run() {
    let mut r = recipes();
    r.load_recipe(Some(table(1, 0, 0.0)));
    assert_eq!(r.start_recipe("process", Some(1)), Applied);
    for _ in 0..3000 {
        r.step(&[]);
        if r.owner("chamber").step == Some(1) {
            break;
        }
    }
    assert_eq!(r.owner("chamber").step, Some(1));
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(BUS_LOSS_CYCLES);
    let owner = *r.owner("chamber");
    assert_eq!(owner.run, RunStatus::Halted);
    assert_eq!(owner.halted_by, Some(HaltCause::BusLost));
    assert_eq!(owner.mode, Mode::Manual);
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(200);
    assert_eq!(
        r.owner("chamber").run,
        RunStatus::Halted,
        "nothing restarts"
    );
}

// A tool behavior that passes its recipe on (Goal 9.6).

/// `run_recipe` runs `chamber.process` with the tool's recipe; `later`
/// waits first, so the slot must keep its table meanwhile; `plain` runs
/// a behavior that takes none.
const RECIPE_TOOL: &str = r#"{
  "states": ["done"],
  "behaviors": [
    { "name": "run_recipe", "root": { "kind": "sequence", "children": [
      { "kind": "run", "system": "chamber", "behavior": "process" },
      { "kind": "set_state", "state": "done" } ] } },
    { "name": "later", "root": { "kind": "sequence", "children": [
      { "kind": "wait", "ms": 200 },
      { "kind": "run", "system": "chamber", "behavior": "process" } ] } },
    { "name": "plain", "root": { "kind": "run", "system": "chamber", "behavior": "hold" } }
  ]
}"#;

/// [`recipes`], with [`RECIPE_TOOL`].
fn tool_recipes() -> Rig {
    let mut r = rig_devices(
        DEMO_DEVICES,
        RECIPE_CHAMBER,
        &[DEMO_BEHAVIORS[2]],
        Some(RECIPE_TOOL),
    );
    r.pump();
    assert_eq!(r.mode("chamber", Mode::Behavior), Applied);
    r
}

impl Rig {
    fn start_tool(&mut self, behavior: &str, recipe: Option<u32>) -> CommandResult {
        let behavior = self.behavior_id("tool", behavior);
        self.command(Command::Behavior {
            owner: Owner::Tool,
            behavior,
            action: BehaviorAction::Start,
            recipe: recipe.map(RecipeKey),
        })
    }
}

#[test]
fn a_tools_recipe_reaches_the_system_behavior_it_runs() {
    let mut r = tool_recipes();
    assert_eq!(r.load_recipe(Some(table(7, 0, 1.0))).result, Some(Ok(())));
    assert_eq!(r.start_tool("run_recipe", Some(7)), Applied);
    assert_eq!(r.finish("tool", 3000), RunStatus::Succeeded);
    assert_eq!(r.state("tool"), Some("done"));
    let chamber = *r.owner("chamber");
    assert_eq!(chamber.run, RunStatus::Succeeded, "{:?}", chamber.failure);
    assert_eq!(chamber.recipe, Some(RecipeKey(7)));
    assert_eq!((chamber.step, chamber.steps), (Some(1), 2));
    // The load branch ran: the tool's recipe, not a default.
    assert_eq!(
        r.node("chamber", "Regulate load"),
        vc_bt::NodeStatus::Success
    );
    assert_eq!(r.owner("tool").recipe, Some(RecipeKey(7)));
}

#[test]
fn a_tool_behavior_that_passes_a_recipe_starts_only_on_its_table() {
    let mut r = tool_recipes();
    assert_eq!(
        r.start_tool("run_recipe", None),
        Rejected(RejectReason::NeedsRecipe)
    );
    assert_eq!(
        r.start_tool("run_recipe", Some(1)),
        Rejected(RejectReason::RecipeNotLoaded)
    );
    // A table compiled for another of the chamber's behaviors.
    r.load_recipe(Some(table(3, 1, 0.0)));
    assert_eq!(
        r.start_tool("run_recipe", Some(3)),
        Rejected(RejectReason::RecipeNotLoaded)
    );
    assert_eq!(r.owner("tool").run, RunStatus::Idle, "nothing ran");
    // One that passes none ignores the key.
    assert_eq!(r.start_tool("plain", Some(99)), Applied);
    r.steps(2);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.owner("tool").recipe, None);
}

#[test]
fn the_slot_is_held_from_the_tools_start_to_its_end() {
    let mut r = tool_recipes();
    r.load_recipe(Some(table(1, 0, 0.0)));
    assert_eq!(r.start_tool("later", Some(1)), Applied);
    r.steps(5);
    assert_eq!(r.owner("chamber").run, RunStatus::Idle, "still waiting");
    // Before the `run` node: the chamber runs nothing, and still its slot
    // keeps the tool's table.
    let load = r.load_recipe(Some(table(2, 0, 0.0)));
    assert_eq!(load.result, Some(Err(RejectReason::BehaviorRunning)));
    assert_eq!(r.finish("tool", 3000), RunStatus::Succeeded);
    assert_eq!(r.owner("chamber").recipe, Some(RecipeKey(1)));
    // After it, the slot takes another.
    assert_eq!(r.load_recipe(Some(table(2, 0, 0.0))).result, Some(Ok(())));
}

#[test]
fn stopping_the_tool_during_a_step_stops_the_recipe_run() {
    let mut r = tool_recipes();
    r.load_recipe(Some(table(1, 0, 0.0)));
    assert_eq!(r.start_tool("run_recipe", Some(1)), Applied);
    for _ in 0..3000 {
        r.step(&[]);
        if r.owner("chamber").step == Some(0) {
            break;
        }
    }
    assert_eq!(r.owner("chamber").step, Some(0));
    assert_eq!(r.stop("tool"), Applied);
    r.step(&[]);
    assert_eq!(r.owner("chamber").run, RunStatus::Halted);
    assert_eq!(r.owner("tool").run, RunStatus::Halted);
    assert_eq!(r.load_recipe(Some(table(2, 0, 0.0))).result, Some(Ok(())));
}

/// Goal 10 step 10.3 (D112): every reading of every device of the demo
/// tool is listed, by the name the run screen uses, and has a value in
/// the snapshot; the demo has every kind that has readings.
#[test]
fn every_reading_of_the_demo_is_listed_and_read() {
    let mut r = demo_pumped();
    r.device(&r.full_name("mfc_ar"), DeviceCommand::SetFlow(50.0));
    // A throttle valve has a set point only once it is given one.
    r.device(&r.full_name("apc"), DeviceCommand::SetPressure(500.0));
    r.steps(50);
    let variables = r.description.variables();
    for kind in r.description.devices.iter().map(|d| d.kind) {
        for reading in kind.readings() {
            assert!(
                variables.iter().any(|v| v.reading == *reading
                    && r.description.devices[v.device.index()].kind == kind),
                "{kind:?} {reading:?} is listed"
            );
        }
    }
    for kind in [
        vc_api::DeviceKind::Gauge,
        vc_api::DeviceKind::Mfc,
        vc_api::DeviceKind::RfGenerator,
        vc_api::DeviceKind::ThrottleValve,
        vc_api::DeviceKind::RfMatch,
    ] {
        assert!(
            r.description.devices.iter().any(|d| d.kind == kind),
            "the demo has a {kind:?}"
        );
    }
    for v in &variables {
        assert_eq!(
            r.description.variable(&v.name),
            Some((v.device, v.reading)),
            "{} is found by its name",
            v.name
        );
        let value = r.snap.devices[v.device.index()].reading(v.reading);
        // The demo's match has no bias and no errors wired (Goal 19).
        let unwired = ["dc_bias", "mag_error", "phase_error"]
            .iter()
            .any(|name| v.name == format!("chamber.match.{name}"));
        assert_eq!(value.is_none(), unwired, "{} reads {value:?}", v.name);
    }
    let names: Vec<&str> = variables.iter().map(|v| v.name.as_str()).collect();
    for name in [
        "chamber.g_chamber.pressure",
        "chamber.g_fore.pressure",
        "chamber.mfc_ar.setpoint",
        "chamber.mfc_ar.flow",
        "chamber.rf.forward",
        "chamber.apc.setpoint",
        "chamber.apc.pressure",
        "chamber.apc.position",
        "chamber.match.load_position",
        "chamber.match.tune_setpoint",
        "loadlock.g_lock.pressure",
    ] {
        assert!(names.contains(&name), "{name} in {names:?}");
    }
    let ar = r.description.variable("chamber.mfc_ar.setpoint").unwrap();
    assert_eq!(r.snap.devices[ar.0.index()].reading(ar.1), Some(50.0));
    assert_eq!(r.description.variable("chamber.tmp.speed"), None);
    assert_eq!(r.description.variable("chamber.g_chamber.flow"), None);
}

// Abort, hold, and retry (Goal 11 step 11.7, D116 to D122).

/// Chamber behaviors with an `on_abort`, the file's `on_abort`, a `hold`
/// node, and one that cannot be interrupted, on the two-system fixture.
const ABORTING: &str = r#"{
  "states": ["vented", "holding", "aborted"],
  "on_abort": { "kind": "command", "title": "Close rough (file)",
    "commands": [ { "device": "v_rough", "command": "valve.close", "until": "closed" } ] },
  "behaviors": [
    { "name": "open_and_wait",
      "root": { "kind": "sequence", "children": [
        { "kind": "command", "title": "Open rough",
          "commands": [ { "device": "v_rough", "command": "valve.open", "until": "open" } ] },
        { "kind": "set_state", "state": "holding" },
        { "kind": "wait", "ms": 600000 } ] },
      "on_abort": { "kind": "sequence", "children": [
        { "kind": "command", "title": "Close rough",
          "commands": [ { "device": "v_rough", "command": "valve.close", "until": "closed" } ] },
        { "kind": "set_state", "state": "aborted" } ] } },
    { "name": "held_wait",
      "root": { "kind": "hold", "title": "Hold", "max_retries": 1,
        "child": { "kind": "wait", "title": "Wait", "ms": 600000 },
        "on_hold": { "kind": "sequence", "children": [
          { "kind": "command", "title": "Close rough on hold",
            "commands": [ { "device": "v_rough", "command": "valve.close", "until": "closed" } ] },
          { "kind": "set_state", "state": "holding" } ] } } },
    { "name": "held_gate",
      "root": { "kind": "hold", "title": "Hold", "max_retries": 3,
        "child": { "kind": "sequence", "children": [
          { "kind": "command", "title": "Open gate",
            "commands": [ { "device": "v_gate", "command": "valve.open", "until": "open" } ] },
          { "kind": "wait", "ms": 600000 } ] },
        "on_hold": { "kind": "set_state", "state": "holding" } } },
    { "name": "fixed", "interruptible": false, "root": { "kind": "wait", "ms": 600000 } }
  ]
}"#;

impl Rig {
    fn act(&mut self, owner: &str, action: BehaviorAction) -> CommandResult {
        let command = Command::Behavior {
            owner: self.owner_id(owner),
            // The behavior running, or the last one: an Abort, a Retry, or
            // a Halt names it (Goal 11 step 11.13).
            behavior: self.owner(owner).behavior.unwrap_or(BehaviorId(0)),
            action,
            recipe: None,
        };
        self.command(command)
    }

    /// Step until the owner's run is `run`, at most `max` cycles.
    fn until_run(&mut self, owner: &str, run: RunStatus, max: u32) {
        for _ in 0..max {
            if self.owner(owner).run == run {
                return;
            }
            self.step(&[]);
        }
        panic!("{owner} is {:?}, not {run:?}", self.owner(owner).run);
    }
}

/// [`ABORTING`], in Behavior.
fn aborting() -> Rig {
    let mut r = rig_with(ABORTING);
    r.behavior_mode();
    r
}

#[test]
fn an_abort_closes_the_valve_through_on_abort() {
    let mut r = aborting();
    assert_eq!(r.start("chamber", "open_and_wait"), Applied);
    r.settle("chamber.v_rough", ValveState::Open);
    r.steps(2);
    assert_eq!(r.state("chamber"), Some("holding"));

    assert_eq!(r.act("chamber", BehaviorAction::Abort), Applied);
    assert_eq!(r.owner("chamber").run, RunStatus::Aborting);
    assert_eq!(r.state("chamber"), None);
    assert_eq!(
        r.act("chamber", BehaviorAction::Abort),
        Rejected(RejectReason::AlreadyAborting)
    );
    r.until_run("chamber", RunStatus::Aborted, 500);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Closed);
    assert_eq!(r.state("chamber"), Some("aborted"));
    assert_eq!(r.owner("chamber").mode, Mode::Behavior, "D120");
}

#[test]
fn a_fault_is_held_and_a_retry_resets_the_device() {
    let mut r = aborting();
    assert_eq!(r.start("chamber", "held_wait"), Applied);
    r.steps(3);
    assert_eq!(
        r.act("chamber", BehaviorAction::Retry),
        Rejected(RejectReason::NotHeld)
    );
    r.fault_rough();
    r.until_run("chamber", RunStatus::Held, 5);
    let held = r.owner("chamber").held.expect("held");
    assert_eq!(
        held.failure.reason,
        FailReason::DeviceFault {
            device: r.id("chamber.v_rough")
        }
    );
    // on_hold passes over the faulted valve and sets its state.
    r.steps(3);
    assert!(r.owner("chamber").held.is_some_and(|h| h.waiting));
    assert_eq!(r.state("chamber"), Some("holding"));

    // The switch is back; Retry resets the valve and runs the wait again.
    r.force("di.ch2", None);
    assert_eq!(r.act("chamber", BehaviorAction::Retry), Applied);
    r.steps(3);
    assert!(!r.is_fault("chamber.v_rough"));
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.node("chamber", "Wait"), NodeStatus::Running);

    // It faults again: held, with no retry left.
    r.fault_rough();
    r.until_run("chamber", RunStatus::Held, 5);
    r.steps(3);
    assert_eq!(r.owner("chamber").held.map(|h| h.retries_left), Some(0));
    assert_eq!(
        r.act("chamber", BehaviorAction::Retry),
        Rejected(RejectReason::NoRetriesLeft)
    );
    // Abort runs the file's on_abort, which passes over the valve too.
    assert_eq!(r.act("chamber", BehaviorAction::Abort), Applied);
    r.until_run("chamber", RunStatus::Aborted, 10);
    assert_eq!(r.state("chamber"), None);
}

/// An Abort, a Retry, or a Halt names the behavior it acts on: one that
/// names another behavior of the owner is refused, and nothing is done
/// (Goal 11 step 11.13, found on the bench).
#[test]
fn an_abort_retry_or_halt_of_another_behavior_is_refused() {
    let mut r = aborting();
    assert_eq!(r.start("chamber", "held_wait"), Applied);
    r.steps(3);
    r.fault_rough();
    r.until_run("chamber", RunStatus::Held, 5);
    r.steps(3);
    let other = Command::Behavior {
        owner: r.owner_id("chamber"),
        behavior: r.behavior_id("chamber", "open_and_wait"),
        action: BehaviorAction::Retry,
        recipe: None,
    };
    for action in [
        BehaviorAction::Retry,
        BehaviorAction::Abort,
        BehaviorAction::Halt,
    ] {
        let command = match other {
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
        assert_eq!(
            r.command(command),
            Rejected(RejectReason::NotRunning),
            "{action:?}"
        );
        r.steps(2);
        assert_eq!(r.owner("chamber").run, RunStatus::Held, "{action:?}");
    }
    assert_eq!(r.owner("chamber").held.map(|h| h.retries_left), Some(1));
    // Named, the Retry is taken.
    r.force("di.ch2", None);
    assert_eq!(r.act("chamber", BehaviorAction::Retry), Applied);
}

#[test]
fn a_trip_is_held_and_retry_waits_for_its_conditions() {
    let mut r = rig_with(ABORTING);
    r.force(GAUGE, Some(gauge_raw(3.0)));
    r.steps(2);
    r.behavior_mode();
    assert_eq!(r.start("chamber", "held_gate"), Applied);
    r.settle(GATE, ValveState::Open);

    // 10 Torr: the gate valve's trip closes it, and the hold catches it.
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.until_run("chamber", RunStatus::Held, 10);
    assert_eq!(
        r.owner("chamber").held.map(|h| h.failure.reason),
        Some(FailReason::Tripped {
            device: r.id(GATE),
            interlock: 0
        })
    );
    r.settle(GATE, ValveState::Closed);
    // The snapshot names the trip, for the gateway and the screens.
    assert_eq!(r.owner("chamber").retry_blocked, Some((r.id(GATE), 0)));
    assert_eq!(
        r.act("chamber", BehaviorAction::Retry),
        Rejected(RejectReason::TripLost)
    );

    // The pressure is back: the retry is taken, the first of three.
    r.force(GAUGE, Some(gauge_raw(3.0)));
    // The snapshot's is from the tick, a cycle behind the device loop.
    r.steps(3);
    assert_eq!(r.owner("chamber").retry_blocked, None);
    assert_eq!(r.act("chamber", BehaviorAction::Retry), Applied);
    r.settle(GATE, ValveState::Open);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.until_run("chamber", RunStatus::Held, 10);
    assert_eq!(r.owner("chamber").held.map(|h| h.retries_left), Some(2));
}

#[test]
fn a_behavior_that_cannot_be_interrupted_is_halted_and_not_aborted() {
    let mut r = aborting();
    assert_eq!(r.start("chamber", "fixed"), Applied);
    r.steps(2);
    assert_eq!(
        r.act("chamber", BehaviorAction::Abort),
        Rejected(RejectReason::NotInterruptible)
    );
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    assert_eq!(r.act("chamber", BehaviorAction::Halt), Applied);
    assert_eq!(r.owner("chamber").run, RunStatus::Halted);
    assert_eq!(r.owner("chamber").halted_by, Some(HaltCause::Person));
}

#[test]
fn all_off_halts_a_held_behavior_and_runs_no_on_abort() {
    let mut r = aborting();
    assert_eq!(r.start("chamber", "held_wait"), Applied);
    r.steps(3);
    r.fault_rough();
    r.until_run("chamber", RunStatus::Held, 5);
    r.step(&[Command::AllOff]);
    assert_eq!(r.owner("chamber").run, RunStatus::Halted);
    assert_eq!(r.owner("chamber").halted_by, Some(HaltCause::AllOff));
    assert_eq!(r.owner("chamber").mode, Mode::Manual);
}

// The tool's abort run and abort process (Goal 11 step 11.8, D121).

/// Tool behaviors over [`ABORTING`]'s chamber.
const ABORTING_TOOL: &str = r#"{
  "states": ["idle", "done", "aborted"],
  "behaviors": [
    { "name": "process",
      "root": { "kind": "sequence", "children": [
        { "kind": "run", "title": "Process", "system": "chamber", "behavior": "open_and_wait" },
        { "kind": "set_state", "state": "done" } ] },
      "on_abort": { "kind": "set_state", "title": "Tool aborted", "state": "aborted" } },
    { "name": "process_or_go_on",
      "root": { "kind": "sequence", "children": [
        { "kind": "selector", "children": [
          { "kind": "run", "title": "Process", "system": "chamber", "behavior": "open_and_wait" },
          { "kind": "check", "title": "Process aborted",
            "conditions": [ { "system": "chamber", "state": "aborted" } ] } ] },
        { "kind": "set_state", "state": "done" } ] } },
    { "name": "held_process",
      "root": { "kind": "hold", "max_retries": 1,
        "child": { "kind": "run", "title": "Process", "system": "chamber", "behavior": "open_and_wait" },
        "on_hold": { "kind": "set_state", "state": "idle" } } }
  ]
}"#;

/// [`ABORTING`] and [`ABORTING_TOOL`] on the two-system fixture, in
/// Behavior.
fn aborting_tool() -> Rig {
    let mut r = rig_devices(
        TWO_SYSTEM_DEVICES,
        ABORTING,
        &[("gasbox", TWO_SYSTEM_BEHAVIORS[2].1)],
        Some(ABORTING_TOOL),
    );
    r.behavior_mode();
    r
}

#[test]
fn an_abort_of_the_tool_closes_the_valve_through_the_chambers_on_abort_first() {
    let mut r = aborting_tool();
    assert_eq!(r.start("tool", "process"), Applied);
    r.settle("chamber.v_rough", ValveState::Open);
    assert_eq!(r.act("tool", BehaviorAction::Abort), Applied);
    assert_eq!(r.owner("tool").run, RunStatus::Aborting);
    assert_eq!(r.owner("chamber").run, RunStatus::Aborting);
    assert_eq!(r.owner("chamber").aborted_by, Some(AbortCause::Tool));
    // The tool's on_abort waits for the chamber's.
    r.until_run("chamber", RunStatus::Aborted, 500);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Closed);
    assert_eq!(r.node("tool", "Tool aborted"), NodeStatus::Idle);
    r.until_run("tool", RunStatus::Aborted, 5);
    assert_eq!(r.state("tool"), Some("aborted"));
    assert_eq!(r.state("chamber"), Some("aborted"));
}

#[test]
fn an_abort_of_the_process_alone_lets_the_tool_go_on() {
    let mut r = aborting_tool();
    assert_eq!(r.start("tool", "process_or_go_on"), Applied);
    r.settle("chamber.v_rough", ValveState::Open);
    assert_eq!(r.act("chamber", BehaviorAction::Abort), Applied);
    assert_eq!(r.owner("chamber").aborted_by, Some(AbortCause::Person));
    assert_eq!(r.owner("tool").run, RunStatus::Running);
    r.until_run("tool", RunStatus::Succeeded, 500);
    assert_eq!(r.owner("chamber").run, RunStatus::Aborted);
    assert_eq!(r.state("tool"), Some("done"));
}

#[test]
fn the_tools_hold_is_answered_with_retry_through_the_task() {
    let mut r = aborting_tool();
    assert_eq!(r.start("tool", "held_process"), Applied);
    r.settle("chamber.v_rough", ValveState::Open);
    assert_eq!(r.act("chamber", BehaviorAction::Abort), Applied);
    r.until_run("tool", RunStatus::Held, 500);
    assert_eq!(r.owner("chamber").run, RunStatus::Aborted);
    assert_eq!(r.act("tool", BehaviorAction::Retry), Applied);
    r.steps(1);
    assert_eq!(r.owner("tool").run, RunStatus::Running);
    assert_eq!(r.owner("chamber").run, RunStatus::Running);
    r.settle("chamber.v_rough", ValveState::Open);
}

// Process data rows (Goal 12 step 12.4, D134, D135).

/// The demo chamber with one behavior, `logged`: Ar to 20 sccm, then a
/// wait of 200 ms, recording the gauge and the Ar MFC every cycle.
const LOGGED_CHAMBER: &str = r#"{ "behaviors": [ { "name": "logged",
  "log": { "period_ms": 10, "entries": [
    { "variable": "g_chamber.pressure" },
    { "variable": "mfc_ar.setpoint" },
    { "variable": "mfc_ar.flow" },
    { "variable": "rf.forward" } ] },
  "root": { "kind": "sequence", "children": [
    { "kind": "command", "commands": [
      { "device": "mfc_ar", "command": "mfc.set_flow", "value": 20 } ] },
    { "kind": "wait", "ms": 200 },
    { "kind": "command", "commands": [
      { "device": "mfc_ar", "command": "mfc.set_flow", "value": 0 } ] } ] } } ] }"#;

/// The load lock's gauge, every cycle, while it waits for 500 ms.
const LOGGED_LOADLOCK: &str = r#"{ "behaviors": [ { "name": "logged",
  "log": { "period_ms": 10, "entries": [ { "variable": "g_lock.pressure" } ] },
  "root": { "kind": "wait", "ms": 500 } } ] }"#;

fn logged() -> Rig {
    let mut r = rig_devices(
        DEMO_DEVICES,
        LOGGED_CHAMBER,
        &[("loadlock", LOGGED_LOADLOCK)],
        None,
    );
    r.pump();
    r.behavior_mode();
    r
}

#[test]
fn a_logged_run_sends_a_row_a_cycle_with_the_devices_values() {
    let mut r = logged();
    let (mut client, mut core) = vc_api::local::link(r.description.clone(), 4);
    r.task.set_rows(core.take_rows().unwrap());
    let mut feed = client.take_feed().unwrap();
    assert_eq!(r.start("chamber", "logged"), Applied);
    assert_eq!(r.finish("chamber", 100), RunStatus::Succeeded);
    let rows: Vec<_> = feed.rows().collect();
    let chamber = r.system("chamber");
    assert!(rows.iter().all(|row| row.system == chamber && row.run == 1));
    // From the cycle it started to the one it ended, a row in each: 10 ms
    // apart.
    assert_eq!(rows.first().map(|row| row.t_ms), Some(0));
    assert!(rows.windows(2).all(|w| w[1].t_ms == w[0].t_ms + 10));
    assert!(rows.len() >= 21, "{} rows", rows.len());
    let last = rows.last().unwrap();
    // The setpoint is what the MFC was told: 20, then 0 at the end.
    assert!(rows.iter().any(|row| row.values()[1] == 20.0));
    assert_eq!(last.values()[1], 0.0);
    // The pumped chamber's gauge reads a pressure; the simulated flow
    // rises toward the setpoint.
    assert!(rows.iter().all(|row| row.values()[0].is_finite()));
    let flows: Vec<f32> = rows.iter().map(|row| row.values()[2]).collect();
    assert!(
        flows[0] < 1.0 && flows.iter().any(|f| *f > 8.0),
        "{flows:?}"
    );
    assert_eq!(r.snap.rows_lost, 0);
    assert_eq!(feed.rows_lost(), 0, "not published through the link here");
}

#[test]
fn two_systems_number_their_own_runs() {
    let mut r = logged();
    let (mut client, mut core) = vc_api::local::link(r.description.clone(), 4);
    r.task.set_rows(core.take_rows().unwrap());
    let mut feed = client.take_feed().unwrap();
    assert_eq!(r.start("loadlock", "logged"), Applied);
    assert_eq!(r.start("chamber", "logged"), Applied);
    r.steps(5);
    let rows: Vec<_> = feed.rows().collect();
    let (chamber, loadlock) = (r.system("chamber"), r.system("loadlock"));
    let run_of = |system| {
        let mut runs: Vec<u32> = rows
            .iter()
            .filter(|row| row.system == system)
            .map(|row| row.run)
            .collect();
        runs.dedup();
        runs
    };
    // Each system counts its own starts.
    assert_eq!(run_of(loadlock), [1]);
    assert_eq!(run_of(chamber), [1]);
    assert_eq!(r.start("loadlock", "logged"), Rejected(RejectReason::Busy));
    r.steps(60);
    assert_eq!(r.start("loadlock", "logged"), Applied);
    r.step(&[]);
    assert_eq!(
        feed.rows()
            .filter(|row| row.system == loadlock)
            .last()
            .map(|row| row.run),
        Some(2)
    );
    // The load lock's start cycle, the chamber's (both systems' rows), then
    // two a cycle.
    assert_eq!(rows.len(), 1 + 2 + 2 * 5);
    // One entry each in the load lock's rows, four in the chamber's.
    assert!(
        rows.iter()
            .all(|row| row.values().len() == if row.system == chamber { 4 } else { 1 })
    );
}

#[test]
fn a_full_row_ring_drops_and_counts_and_the_run_goes_on() {
    let mut r = logged();
    let (_client, mut core) = vc_api::local::link(r.description.clone(), 4);
    r.task.set_rows(core.take_rows().unwrap());
    // Nobody reads. The load lock waits 500 ms: 51 rows.
    let capacity = vc_api::process_data::ROW_CAPACITY;
    let runs = capacity / 51 + 1;
    for _ in 0..runs {
        assert_eq!(r.start("loadlock", "logged"), Applied);
        assert_eq!(r.finish("loadlock", 100), RunStatus::Succeeded);
    }
    let sent = u64::try_from(runs * 51).unwrap();
    assert_eq!(r.snap.rows_lost, sent - u64::try_from(capacity).unwrap());
}

#[test]
fn without_a_row_ring_a_logged_run_runs_and_nothing_is_counted() {
    let mut r = logged();
    assert_eq!(r.start("loadlock", "logged"), Applied);
    assert_eq!(r.finish("loadlock", 100), RunStatus::Succeeded);
    assert_eq!(r.snap.rows_lost, 0);
}

#[test]
fn a_lost_bus_ends_the_run_with_a_last_row() {
    let mut r = logged();
    let (mut client, mut core) = vc_api::local::link(r.description.clone(), 4);
    r.task.set_rows(core.take_rows().unwrap());
    let mut feed = client.take_feed().unwrap();
    assert_eq!(r.start("loadlock", "logged"), Applied);
    r.steps(3);
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(BUS_LOSS_CYCLES + 5);
    assert_eq!(r.owner("loadlock").run, RunStatus::Halted);
    let rows: Vec<_> = feed.rows().collect();
    let last = rows.last().unwrap();
    // A row each cycle while process data was missing, then the last one
    // in the cycle the bus was declared lost; the gauge reads nothing.
    assert_eq!(
        last.t_ms,
        10 * (3 + BUS_LOSS_CYCLES),
        "{:?}",
        rows.iter().map(|row| row.t_ms).collect::<Vec<_>>()
    );
    assert!(last.values()[0].is_nan());
    r.plugged.store(true, Ordering::Relaxed);
}

/// A load of `system`'s settings (Goal 13).
fn settings_load(system: u16) -> Load {
    Load {
        version: 1,
        entries: Vec::new(),
        states: Vec::new(),
        recipes: Vec::new(),
        settings: vec![vc_api::behavior::SettingsEntry {
            system,
            table: vc_api::behavior::SettingsTable::new(&[1.0, 2.0]).unwrap(),
        }],
        result: None,
    }
}

#[test]
fn settings_never_change_under_a_run() {
    let mut r = recipes();
    let chamber = r.system("chamber");
    let mut load = settings_load(chamber);
    r.task.load(&mut load);
    assert_eq!(load.result, Some(Ok(())));

    assert_eq!(r.load_recipe(Some(table(7, 0, 0.0))).result, Some(Ok(())));
    assert_eq!(r.start_recipe("process", Some(7)), Applied);
    let mut load = settings_load(chamber);
    r.task.load(&mut load);
    assert_eq!(load.result, Some(Err(RejectReason::BehaviorRunning)));

    let mut load = settings_load(99);
    r.task.load(&mut load);
    assert_eq!(load.result, Some(Err(RejectReason::UnknownTarget)));
}

// Goal 25: what one cycle decides. Written in step 25.1 to show what the
// findings of the production review did, and turned by the step that changed it.

/// F029: the tool's check does not pass on a state whose system has a device
/// that went to Fault by this cycle's inputs, nor in the next cycle: the state
/// is withdrawn before the tool ticks (D238).
#[test]
fn a_tools_check_fails_on_the_state_of_a_system_with_a_new_fault() {
    let claimed = || {
        let mut r = tooled();
        assert_eq!(r.start("chamber", "claim"), Applied);
        r.steps(50);
        assert_eq!(r.state("chamber"), Some("high_vacuum"));
        r.force("di.ch2", Some(0));
        r
    };
    let rough = "chamber.v_rough";
    let mut r = claimed();
    let mut cycles = 0;
    while !r.is_fault(rough) {
        r.step(&[]);
        cycles += 1;
        assert!(cycles < 500, "no fault");
    }
    for (before, known) in [(cycles - 1, false), (cycles, true)] {
        let mut r = claimed();
        r.steps(before);
        assert_eq!(r.is_fault(rough), known);
        assert_eq!(r.start("tool", "check_vacuum"), Applied);
        assert!(r.is_fault(rough));
        assert_eq!(r.owner("tool").run, RunStatus::Failed, "known: {known}");
        assert_eq!(r.state("tool"), None);
        assert_eq!(r.state("chamber"), None);
    }
    // With no fault it passes.
    let mut r = claimed();
    r.force("di.ch2", None);
    assert_eq!(r.start("tool", "check_vacuum"), Applied);
    assert_eq!(r.owner("tool").run, RunStatus::Succeeded);
}

/// The same for a trip (D94), which is found after the trees have ticked: the
/// tool sees its effect in the cycle after, and no later.
#[test]
fn a_tools_check_fails_in_the_cycle_after_a_trip() {
    let mut r = tripping();
    assert_eq!(r.start("chamber", "claim"), Applied);
    assert_eq!(r.state("chamber"), Some("high_vacuum"));
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.step(&[]);
    assert_eq!(r.tripped(GATE), 0b1);
    assert_eq!(r.start("tool", "check_vacuum"), Applied);
    assert_eq!(r.owner("tool").run, RunStatus::Failed);
}

/// F024 from a tree: the demo's gate, opened by a behavior in the cycle the
/// pressure rises or the gauge goes invalid, is refused as a person's Open is. The gauge is after the
/// gate in the file.
#[test]
fn a_trees_open_in_the_cycle_the_pressure_rises_is_refused() {
    let chamber = r#"{ "states": ["any"], "behaviors": [
      { "name": "open_gate", "root": { "kind": "command", "title": "Open gate",
        "commands": [ { "device": "v_gate", "command": "valve.open" } ] } } ] }"#;
    // 10 Torr, and over the input's range.
    for lost in [gauge_raw(7.0), i32::from(i16::MAX)] {
        let mut r = rig_devices(DEMO_DEVICES, chamber, &[], None);
        r.force(GAUGE, Some(gauge_raw(3.0)));
        r.steps(3);
        assert_eq!(r.mode("chamber", Mode::Behavior), Applied);
        r.force(GAUGE, Some(lost));
        assert_eq!(r.start("chamber", "open_gate"), Applied);
        assert_eq!(r.valve(GATE), ValveState::Closed);
        assert_eq!(r.finish("chamber", 5), RunStatus::Failed);
        assert_eq!(
            r.failure("chamber").reason,
            FailReason::Rejected {
                device: r.id(GATE),
                reason: RejectReason::Interlocked,
                interlock: Some(0),
            }
        );
    }
}

/// F014, D241: a system's switch to Behavior and a start, taken with All off and
/// behind it, are refused.
#[test]
fn a_start_behind_all_off_in_one_cycle_is_refused() {
    let mut r = rig();
    let system = r.system("chamber");
    r.step(&[
        Command::AllOff,
        Command::System {
            system,
            mode: Mode::Behavior,
        },
        Command::Behavior {
            owner: Owner::System(system),
            behavior: r.behavior_id("chamber", "hold"),
            action: BehaviorAction::Start,
            recipe: None,
        },
    ]);
    assert_eq!(r.owner("chamber").mode, Mode::Manual);
    assert_eq!(r.owner("chamber").run, RunStatus::Idle);
    assert_eq!(r.snap.rejected_commands, 2);
}

/// F033: a start that says which version of the behavior it is for runs that
/// one or none, of a system and of the tool.
#[test]
fn a_start_runs_only_the_version_it_names() {
    let mut r = tooled();
    for (owner, name) in [("chamber", "claim"), ("tool", "check_vacuum")] {
        let (id, slot) = (r.owner_id(owner), r.behavior_id(owner, name));
        let start = |r: &mut Rig, version| {
            let command = Command::Behavior {
                owner: id,
                behavior: slot,
                action: BehaviorAction::Start,
                recipe: None,
            };
            let request = Request {
                behavior_version: version,
                ..Request::new(77, command)
            };
            let mut outcomes = Vec::new();
            let timing = CycleStats::default();
            r.task.step([request], timing, &mut r.snap, &mut outcomes);
            outcomes[0].result
        };
        let mut load = load_of(id, slot.0, sets(0), 7);
        r.task.load(&mut load);
        assert_eq!(load.result, Some(Ok(())));
        let changed = Rejected(RejectReason::BehaviorChanged);
        for version in [0, 6, 8] {
            assert_eq!(start(&mut r, Some(version)), changed, "{owner}: {version}");
        }
        assert_eq!(r.owner(owner).run, RunStatus::Idle, "{owner}");
        assert_eq!(start(&mut r, Some(7)), Applied, "{owner}");
        assert_eq!(r.owner(owner).version, 7);
        // Emptied.
        let mut load = load_of(id, slot.0, None, 8);
        r.task.load(&mut load);
        assert_eq!(start(&mut r, Some(7)), changed, "{owner}");
    }
}
