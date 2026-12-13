//! The tool with no bus and no cyclic task, over systems that have no
//! devices.

use vc_api::RejectReason;
use vc_api::behavior::{
    BehaviorId, Condition, FailReason, HaltCause, Leaf, Mode, OwnerStatus, RunStatus, StateId, Tree,
};
use vc_api::{DeviceCommand, DeviceId, DeviceStatus, SignalId};
use vc_bt::Spec;
use vc_device::{BusDuration, BusTime};
use vc_system::{Behavior, Devices, System, Taken, Tool};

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

fn tree(spec: Spec<Leaf, Condition>) -> Tree {
    Tree::build(spec).expect("a tree")
}

/// A system with two states and two behaviors: 0 sets state 1 at once,
/// 1 sets state 0 and then waits a long time.
fn system() -> System {
    let quick = tree(Spec::Leaf(Leaf::SetState(StateId(1))));
    let long = tree(Spec::Sequence(vec![
        Spec::Leaf(Leaf::SetState(StateId(0))),
        Spec::Wait(BusDuration::from_millis(60_000).into()),
    ]));
    let behaviors = [quick, long]
        .into_iter()
        .map(|tree| Behavior {
            tree,
            ignore_device_faults: false,
            interruptible: true,
            recipe: None,
            passes: None,
            log: None,
        })
        .collect();
    let mut system = System::new(&[], 2, behaviors);
    system
        .set_mode(Mode::Behavior, |_| false)
        .expect("to Behavior");
    system
}

fn run(system: u16, behavior: u8) -> Spec<Leaf, Condition> {
    Spec::Leaf(Leaf::Run {
        system,
        behavior: BehaviorId(behavior),
    })
}

/// The tool over two systems. The device file's system 0 cannot run
/// behaviors; its systems 1 and 2 are the slice's 0 and 1.
struct Rig {
    tool: Tool,
    systems: [System; 2],
    ms: u64,
}

impl Rig {
    fn new(behaviors: Vec<Spec<Leaf, Condition>>) -> Rig {
        let trees = behaviors
            .into_iter()
            .map(|spec| Behavior {
                tree: tree(spec),
                ignore_device_faults: false,
                interruptible: true,
                recipe: None,
                passes: None,
                log: None,
            })
            .collect();
        Rig {
            tool: Tool::new(2, trees, &[None, Some(0), Some(1)]),
            systems: [system(), system()],
            ms: 0,
        }
    }

    fn now(&self) -> BusTime {
        BusTime(self.ms * 1_000_000)
    }

    fn start(&mut self, behavior: u8) {
        let now = self.now();
        self.tool
            .start(BehaviorId(behavior), None, now, &self.systems)
            .expect("started");
    }

    /// One cycle: the tool, then the systems.
    fn cycle(&mut self) {
        self.ms += 10;
        let now = self.now();
        self.tool.tick(now, &mut self.systems);
        for system in self.systems.iter_mut() {
            system.tick(now, &mut Nothing);
        }
    }

    fn status(&self) -> OwnerStatus {
        let mut status = OwnerStatus::default();
        self.tool.fill(&mut status);
        status
    }
}

#[test]
fn a_run_node_follows_the_device_files_numbering() {
    let mut r = Rig::new(vec![Spec::Sequence(vec![
        Spec::Leaf(Leaf::SetState(StateId(0))),
        run(2, 0),
        Spec::Check(vec![Condition::SystemState {
            system: 2,
            state: StateId(1),
        }]),
        Spec::Leaf(Leaf::SetState(StateId(1))),
    ])]);
    r.start(0);
    r.cycle();
    assert_eq!(r.tool.state(), Some(StateId(0)));
    assert_eq!(r.systems[1].run_status(), RunStatus::Succeeded);
    assert_eq!(r.systems[0].run_status(), RunStatus::Idle);
    r.cycle();
    assert_eq!(r.tool.run_status(), RunStatus::Succeeded);
    assert_eq!(r.tool.state(), Some(StateId(1)));
    assert_eq!(r.status().mode, Mode::Behavior);
}

#[test]
fn a_system_that_cannot_run_behaviors_fails_the_node() {
    for system in [0, 9] {
        let mut r = Rig::new(vec![run(system, 0)]);
        r.start(0);
        r.cycle();
        assert_eq!(r.tool.run_status(), RunStatus::Failed);
        let failure = r.status().failure.expect("a failure");
        assert_eq!(
            failure.reason,
            FailReason::NotStarted {
                system,
                reason: RejectReason::UnknownTarget,
            }
        );
    }
}

#[test]
fn a_persons_next_behavior_does_not_change_what_the_tool_started() {
    let mut r = Rig::new(vec![run(1, 0)]);
    r.start(0);
    // The tool's tick starts it and the system's tick ends it.
    r.cycle();
    assert_eq!(r.systems[0].tool_run(), RunStatus::Succeeded);
    // Before the tool ticks again, a person starts another.
    r.systems[0]
        .start(BehaviorId(1), BusTime(0))
        .expect("started");
    assert_eq!(r.systems[0].run_status(), RunStatus::Running);
    assert_eq!(r.systems[0].tool_run(), RunStatus::Succeeded);
    r.cycle();
    assert_eq!(r.tool.run_status(), RunStatus::Succeeded);
    // And stopping the tool's side does not stop the person's.
    r.systems[0].halt_from_tool();
    assert_eq!(r.systems[0].run_status(), RunStatus::Running);
}

#[test]
fn a_stop_halts_every_run_node_and_release_forgets_the_state() {
    let mut r = Rig::new(vec![
        Spec::Parallel(vec![run(1, 1), run(2, 1)]),
        Spec::Leaf(Leaf::SetState(StateId(1))),
    ]);
    r.start(0);
    r.cycle();
    assert!(r.systems.iter().all(System::is_running));
    assert_eq!(
        r.tool.start(BehaviorId(1), None, BusTime(0), &r.systems),
        Err(RejectReason::Busy)
    );
    r.tool
        .halt(HaltCause::Person, &mut r.systems)
        .expect("stopped");
    assert_eq!(r.status().halted_by, Some(HaltCause::Person));
    for system in &r.systems {
        assert_eq!(system.run_status(), RunStatus::Halted);
        assert_eq!(system.state(), None);
        assert_eq!(system.mode(), Mode::Behavior);
    }
    assert_eq!(
        r.tool.halt(HaltCause::Person, &mut r.systems),
        Err(RejectReason::NotRunning)
    );

    // A state the tool reached is forgotten on All off, running or not.
    r.start(1);
    r.cycle();
    assert_eq!(r.tool.state(), Some(StateId(1)));
    r.tool.release(HaltCause::AllOff, &mut r.systems);
    assert_eq!(r.tool.state(), None);
    assert_eq!(r.tool.run_status(), RunStatus::Succeeded);
}

#[test]
fn a_tool_tree_cannot_command_or_read_a_device() {
    let command = Spec::Leaf(Leaf::Command {
        commands: [None; vc_api::behavior::MAX_COMMANDS],
        timeout: None,
    });
    let signal = Spec::Check(vec![Condition::Signal {
        signal: SignalId(0),
        on: true,
    }]);
    let mut r = Rig::new(vec![command, signal]);
    for behavior in [0, 1] {
        r.start(behavior);
        r.cycle();
        assert_eq!(r.tool.run_status(), RunStatus::Failed);
        assert_eq!(r.tool.state(), None);
    }
}
