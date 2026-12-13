//! The tool's abort run and abort process (Goal 11 step 11.8, D121 and
//! D122), with no bus and no devices: an abort of the tool aborts the
//! system behaviors it started and waits for their `on_abort` before its
//! own; an abort of a system's behavior alone fails the tool's `run` node,
//! for the tool's tree to decide what that means.

use vc_api::RejectReason;
use vc_api::behavior::{
    AbortCause, BehaviorId, Condition, EventKind, FailReason, HaltCause, Leaf, Mode, OwnerStatus,
    RunStatus, StateId, Tree,
};
use vc_api::{DeviceCommand, DeviceId, DeviceStatus, SignalId};
use vc_bt::{NodeStatus, Spec};
use vc_device::{BusDuration, BusTime};
use vc_system::{Behavior, Devices, System, Taken, Tool};

type S = Spec<Leaf, Condition>;

/// No devices at all.
struct Nothing;

impl Devices for Nothing {
    fn status(&self, _: DeviceId) -> Option<DeviceStatus> {
        None
    }
    fn input(&self, _: SignalId) -> Option<bool> {
        None
    }
    fn command(&mut self, _: DeviceId, _: DeviceCommand) -> Result<(), RejectReason> {
        Err(RejectReason::UnknownTarget)
    }
    fn taken(&self, _: DeviceId) -> Option<Taken> {
        None
    }
    fn tripped(&self, _: DeviceId) -> u16 {
        0
    }
    fn trip_lost(&self, _: DeviceId) -> u16 {
        0
    }
}

fn wait(ms: u64) -> S {
    Spec::Wait(BusDuration::from_millis(ms).into())
}

fn set(state: u8) -> S {
    Spec::Leaf(Leaf::SetState(StateId(state)))
}

fn behavior(root: S, on_abort: Option<S>, interruptible: bool) -> Behavior {
    Behavior {
        tree: Tree::build_with(root, on_abort).expect("a tree"),
        ignore_device_faults: false,
        interruptible,
        recipe: None,
        passes: None,
        log: None,
    }
}

/// System behaviors, by number.
const PROCESS: u8 = 0;
const FIXED: u8 = 1;
const NO_ABORT: u8 = 2;
const HELD: u8 = 3;

/// A system with states 0 and 1 (`process_aborted`):
/// - `PROCESS` sets state 0 and waits a minute; its `on_abort` takes
///   three cycles and sets state 1.
/// - `FIXED` cannot be interrupted, and succeeds after 50 ms.
/// - `NO_ABORT` waits a minute and has no `on_abort`.
/// - `HELD` holds at once, on a child that fails.
fn system() -> System {
    let behaviors = vec![
        behavior(
            Spec::Sequence(vec![set(0), wait(60_000)]),
            Some(Spec::Sequence(vec![wait(30), set(1)])),
            true,
        ),
        behavior(wait(50), None, false),
        behavior(wait(60_000), None, true),
        behavior(
            Spec::Hold {
                max_retries: 1,
                child: Box::new(Spec::Failure),
                on_hold: Box::new(Spec::Success),
            },
            Some(set(1)),
            true,
        ),
    ];
    let mut system = System::new(&[], 2, behaviors);
    system
        .set_mode(Mode::Behavior, |_| false)
        .expect("to Behavior");
    system
}

fn run(behavior: u8) -> S {
    Spec::Leaf(Leaf::Run {
        system: 0,
        behavior: BehaviorId(behavior),
    })
}

/// The tool over one system, with one behavior.
struct Rig {
    tool: Tool,
    systems: [System; 1],
    ms: u64,
}

impl Rig {
    fn new(root: S, on_abort: Option<S>, interruptible: bool) -> Rig {
        let mut rig = Rig {
            tool: Tool::new(2, vec![behavior(root, on_abort, interruptible)], &[Some(0)]),
            systems: [system()],
            ms: 0,
        };
        rig.tool
            .start(BehaviorId(0), None, BusTime(0), &rig.systems)
            .expect("started");
        rig.cycle();
        rig
    }

    /// One cycle: the tool, then the system.
    fn cycle(&mut self) {
        self.ms += 10;
        let now = BusTime(self.ms * 1_000_000);
        self.tool.tick(now, &mut self.systems);
        self.systems[0].tick(now, &mut Nothing);
    }

    fn abort(&mut self) -> Result<(), RejectReason> {
        self.tool.abort(AbortCause::Person, &mut self.systems)
    }

    fn tool(&self) -> OwnerStatus {
        let mut status = OwnerStatus::default();
        self.tool.fill(&mut status);
        status
    }

    fn system(&self) -> OwnerStatus {
        let mut status = OwnerStatus::default();
        self.systems[0].fill(&mut status);
        status
    }
}

// Abort run.

#[test]
fn an_abort_of_the_tool_aborts_the_process_first_then_runs_its_own() {
    // Tool nodes: 0 sequence, 1 set, 2 run, 3 set; 4 its on_abort.
    let mut r = Rig::new(
        Spec::Sequence(vec![set(0), run(PROCESS), set(1)]),
        Some(set(1)),
        true,
    );
    assert_eq!(r.system().run, RunStatus::Running);
    r.abort().expect("aborted");
    assert_eq!(r.tool().run, RunStatus::Aborting);
    assert_eq!(r.tool().aborted_by, Some(AbortCause::Person));
    assert_eq!(r.tool().state, None);
    assert_eq!(r.system().run, RunStatus::Aborting);
    assert_eq!(r.system().aborted_by, Some(AbortCause::Tool));
    assert_eq!(r.abort(), Err(RejectReason::AlreadyAborting));

    // The tool waits while the process brings itself to rest.
    for _ in 0..3 {
        r.cycle();
        assert_eq!(r.system().run, RunStatus::Aborting);
        assert_eq!(r.tool().run, RunStatus::Aborting);
        assert_eq!(r.tool().nodes[4], NodeStatus::Idle, "not yet its own");
    }
    r.cycle();
    assert_eq!(r.system().run, RunStatus::Aborted);
    assert_eq!(r.system().state, Some(StateId(1)));
    r.cycle();
    assert_eq!(r.tool().run, RunStatus::Aborted);
    assert_eq!(r.tool().state, Some(StateId(1)));
}

#[test]
fn a_tool_with_no_on_abort_waits_for_its_systems_then_ends_aborted() {
    let mut r = Rig::new(run(PROCESS), None, true);
    r.abort().expect("aborted");
    r.cycle();
    assert_eq!(r.system().run, RunStatus::Aborting);
    assert_eq!(r.tool().run, RunStatus::Aborting, "waiting for the system");
    let mut cycles = 0;
    while r.tool().run == RunStatus::Aborting {
        r.cycle();
        cycles += 1;
        assert!(cycles < 20);
    }
    assert_eq!(r.system().run, RunStatus::Aborted);
    assert_eq!(r.tool().run, RunStatus::Aborted);
    let mut events = Vec::new();
    r.tool.drain_events(|e| events.push(e));
    assert_eq!(
        events.last(),
        Some(&EventKind::Aborted {
            behavior: BehaviorId(0)
        })
    );
}

#[test]
fn a_halt_of_the_tool_while_it_aborts_halts_the_process_too() {
    let mut r = Rig::new(run(PROCESS), Some(set(1)), true);
    r.abort().expect("aborted");
    r.cycle();
    r.tool
        .halt(HaltCause::Person, &mut r.systems)
        .expect("halted");
    assert_eq!(r.tool().run, RunStatus::Halted);
    assert_eq!(r.system().run, RunStatus::Halted);
    assert_eq!(r.system().halted_by, Some(HaltCause::Parent));
}

// Not interruptible.

#[test]
fn the_tool_cannot_be_aborted_while_it_runs_a_process_that_cannot_be_interrupted() {
    let mut r = Rig::new(Spec::Sequence(vec![run(FIXED), wait(60_000)]), None, true);
    assert_eq!(r.abort(), Err(RejectReason::NotInterruptible));
    assert_eq!(r.system().run, RunStatus::Running);
    // Accepted again once it has ended.
    for _ in 0..6 {
        r.cycle();
    }
    assert_eq!(r.system().run, RunStatus::Succeeded);
    r.abort().expect("aborted");
}

#[test]
fn a_tool_behavior_that_cannot_be_interrupted_refuses_an_abort() {
    let mut r = Rig::new(run(PROCESS), None, false);
    assert_eq!(r.abort(), Err(RejectReason::NotInterruptible));
    r.tool
        .halt(HaltCause::Person, &mut r.systems)
        .expect("halted");
}

#[test]
fn a_process_that_cannot_be_interrupted_runs_on_when_the_tree_halts_its_node() {
    // The parallel fails at once and halts the run node; the process runs
    // to its end, and the tool's on_abort waits for it.
    let mut r = Rig::new(
        Spec::Parallel(vec![run(FIXED), Spec::Failure]),
        Some(set(1)),
        true,
    );
    assert_eq!(r.tool().run, RunStatus::Aborting);
    assert_eq!(r.tool().aborted_by, Some(AbortCause::Failure));
    assert_eq!(r.system().run, RunStatus::Running);
    let mut cycles = 0;
    while r.system().run == RunStatus::Running {
        assert_eq!(r.tool().run, RunStatus::Aborting);
        r.cycle();
        cycles += 1;
        assert!(cycles < 20);
    }
    assert_eq!(r.system().run, RunStatus::Succeeded);
    r.cycle();
    assert_eq!(r.tool().run, RunStatus::Failed);
    assert_eq!(r.tool().state, Some(StateId(1)));
}

// Abort process.

#[test]
fn an_abort_of_the_process_alone_fails_the_run_node_for_the_tree_to_decide() {
    // selector(run process, check the system is process_aborted), then
    // the unload: here, a state.
    let tree = || {
        Spec::Sequence(vec![
            Spec::Selector(vec![
                run(PROCESS),
                Spec::Check(vec![Condition::SystemState {
                    system: 0,
                    state: StateId(1),
                }]),
            ]),
            set(1),
        ])
    };
    let mut r = Rig::new(tree(), None, true);
    r.systems[0].abort(AbortCause::Person).expect("aborted");
    // Running while the process aborts.
    for _ in 0..3 {
        r.cycle();
        assert_eq!(r.tool().run, RunStatus::Running);
    }
    r.cycle();
    assert_eq!(r.system().run, RunStatus::Aborted);
    r.cycle();
    assert_eq!(r.tool().run, RunStatus::Succeeded, "the tool goes on");
    assert_eq!(r.tool().state, Some(StateId(1)));

    // With no selector the tool's root fails, and its own on_abort runs.
    let mut r = Rig::new(
        Spec::Sequence(vec![run(PROCESS), set(0)]),
        Some(set(1)),
        true,
    );
    r.systems[0].abort(AbortCause::Person).expect("aborted");
    let mut cycles = 0;
    while r.tool().run.is_active() {
        r.cycle();
        cycles += 1;
        assert!(cycles < 20);
    }
    let tool = r.tool();
    assert_eq!(tool.run, RunStatus::Failed);
    assert_eq!(tool.aborted_by, Some(AbortCause::Failure));
    assert_eq!(
        tool.failure.map(|f| f.reason),
        Some(FailReason::Child { system: 0 })
    );
    assert_eq!(tool.state, Some(StateId(1)));
}

// Holds.

#[test]
fn a_held_system_leaves_the_run_node_running_and_can_be_aborted_with_the_tool() {
    let mut r = Rig::new(run(HELD), None, true);
    assert_eq!(r.system().run, RunStatus::Held);
    r.cycle();
    assert_eq!(r.tool().run, RunStatus::Running);
    assert_eq!(r.tool().nodes[0], NodeStatus::Running);
    r.abort().expect("a held system is aborted with the tool");
    assert_eq!(r.system().run, RunStatus::Aborting);
    for _ in 0..3 {
        r.cycle();
    }
    assert_eq!(r.system().run, RunStatus::Aborted);
    assert_eq!(r.tool().run, RunStatus::Aborted);
}

#[test]
fn a_tool_hold_catches_a_run_node_that_fails_and_retries_it() {
    let root = Spec::Hold {
        max_retries: 1,
        child: Box::new(run(NO_ABORT)),
        on_hold: Box::new(set(0)),
    };
    let mut r = Rig::new(root, None, true);
    assert_eq!(r.tool.retry(), Err(RejectReason::NotHeld));
    // A person aborts the process; with no on_abort it is halted.
    r.systems[0].abort(AbortCause::Person).expect("aborted");
    r.cycle();
    let tool = r.tool();
    assert_eq!(tool.run, RunStatus::Held);
    let held = tool.held.expect("held");
    assert!(held.waiting);
    assert_eq!(held.failure.reason, FailReason::Child { system: 0 });
    assert_eq!(tool.state, Some(StateId(0)), "on_hold set it");

    // Retry starts the process again.
    r.tool.retry().expect("retried");
    r.cycle();
    assert_eq!(r.tool().run, RunStatus::Running);
    assert_eq!(r.system().run, RunStatus::Running);

    // Held again, with no retry left: only Abort.
    r.systems[0].abort(AbortCause::Person).expect("aborted");
    r.cycle();
    assert_eq!(r.tool().run, RunStatus::Held);
    assert_eq!(r.tool.retry(), Err(RejectReason::NoRetriesLeft));
    r.abort().expect("aborted");
    r.cycle();
    assert_eq!(r.tool().run, RunStatus::Aborted);
}
