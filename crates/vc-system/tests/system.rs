//! A system with no bus and no cyclic task: its devices are a few
//! variables.

mod common;

use common::{Bench, behavior, cycle, ms, open};
use vc_api::behavior::{
    BehaviorId, Condition, FailReason, HaltCause, Leaf, MAX_COMMANDS, Mode, NodeCommand, ParamId,
    RunStatus, StateId, Time, Value,
};
use vc_api::{DeviceCommand, DeviceId, RejectReason, SignalId};
use vc_bt::Spec;
use vc_device::BusDuration;
use vc_system::System;

/// Behavior 0 opens both valves and sets state 1; behavior 1 waits for the
/// input and ignores device faults.
fn system() -> System {
    let open_both = Spec::Sequence(vec![
        Spec::Leaf(Leaf::SetState(StateId(0))),
        open(&[0, 1], Some(50)),
        Spec::Leaf(Leaf::SetState(StateId(1))),
    ]);
    let wait = Spec::WaitUntil {
        conditions: vec![Condition::Signal {
            signal: SignalId(0),
            on: true,
        }],
        timeout: Some(BusDuration::from_millis(30).into()),
    };
    System::new(
        &[DeviceId(0), DeviceId(1)],
        2,
        vec![behavior(open_both, false), behavior(wait, true)],
    )
}

const NO_OVERRIDE: fn(DeviceId) -> bool = |_| false;

#[test]
fn a_behavior_runs_its_commands_through_the_devices_and_sets_the_state() {
    let (mut system, mut bench) = (system(), Bench::default());
    assert_eq!(
        system.start(BehaviorId(0), ms(0)),
        Err(RejectReason::SystemInManual)
    );
    system.set_mode(Mode::Behavior, NO_OVERRIDE).unwrap();
    system.start(BehaviorId(0), ms(0)).unwrap();
    assert_eq!(system.start(BehaviorId(0), ms(0)), Err(RejectReason::Busy));
    assert_eq!(
        system.start(BehaviorId(9), ms(0)),
        Err(RejectReason::UnknownTarget)
    );

    // Tick 1: both commands are handed over in the same cycle.
    system.tick(ms(0), &mut bench);
    assert_eq!(bench.pending, [Some(DeviceCommand::Open); 2]);
    assert_eq!(system.state(), Some(StateId(0)));
    bench.step();
    // Tick 2: both are open, so the node and the behavior finish.
    let status = cycle(&mut system, &mut bench, 10);
    assert_eq!(status.run, RunStatus::Succeeded);
    assert_eq!(status.state, Some(StateId(1)));
}

#[test]
fn a_refused_command_fails_the_behavior_and_the_others_are_not_undone() {
    let (mut system, mut bench) = (system(), Bench::default());
    bench.refuse = Some(RejectReason::Interlocked);
    system.set_mode(Mode::Behavior, NO_OVERRIDE).unwrap();
    system.start(BehaviorId(0), ms(0)).unwrap();
    cycle(&mut system, &mut bench, 0);
    let status = cycle(&mut system, &mut bench, 10);
    assert_eq!(status.run, RunStatus::Failed);
    let failure = status.failure.expect("a failure");
    assert_eq!(failure.node, 2);
    assert_eq!(
        failure.reason,
        FailReason::Rejected {
            device: DeviceId(1),
            reason: RejectReason::Interlocked,
            interlock: Some(0),
        }
    );
    assert_eq!(status.state, None);
    assert_eq!(bench.open, [true, false], "the first valve stays open");
}

#[test]
fn stop_and_manual_and_release_make_the_state_unknown() {
    for case in 0..3 {
        let (mut system, mut bench) = (system(), Bench::default());
        system.set_mode(Mode::Behavior, NO_OVERRIDE).unwrap();
        assert_eq!(
            system.halt(HaltCause::Person),
            Err(RejectReason::NotRunning)
        );
        system.start(BehaviorId(0), ms(0)).unwrap();
        cycle(&mut system, &mut bench, 0);
        assert_eq!(system.state(), Some(StateId(0)));
        let (cause, mode) = match case {
            0 => {
                system.halt(HaltCause::Person).unwrap();
                (HaltCause::Person, Mode::Behavior)
            }
            1 => {
                system.set_mode(Mode::Manual, NO_OVERRIDE).unwrap();
                (HaltCause::Manual, Mode::Manual)
            }
            _ => {
                system.release(HaltCause::AllOff);
                (HaltCause::AllOff, Mode::Manual)
            }
        };
        let status = cycle(&mut system, &mut bench, 10);
        assert_eq!(status.run, RunStatus::Halted, "case {case}");
        assert_eq!(status.halted_by, Some(cause));
        assert_eq!((status.mode, status.state), (mode, None));
        // A stopped behavior hands over nothing more.
        assert_eq!(bench.pending, [None, None]);
    }
}

#[test]
fn to_behavior_is_refused_while_an_override_is_on() {
    let mut system = system();
    assert_eq!(
        system.set_mode(Mode::Behavior, |d| d == DeviceId(1)),
        Err(RejectReason::OverrideOn)
    );
    assert_eq!(system.mode(), Mode::Manual);
    // A device of another system does not count.
    system
        .set_mode(Mode::Behavior, |d| d == DeviceId(7))
        .unwrap();
}

#[test]
fn a_device_going_to_fault_fails_the_behavior_unless_it_ignores_faults() {
    let (mut system, mut bench) = (system(), Bench::default());
    system.set_mode(Mode::Behavior, NO_OVERRIDE).unwrap();
    // Running, not ignoring: it fails at the root.
    system.start(BehaviorId(0), ms(0)).unwrap();
    bench.fault[0] = true;
    let status = cycle(&mut system, &mut bench, 0);
    assert_eq!(status.run, RunStatus::Failed);
    assert_eq!(
        status.failure.map(|f| (f.node, f.reason)),
        Some((
            0,
            FailReason::DeviceFault {
                device: DeviceId(0)
            }
        ))
    );
    assert_eq!(bench.pending, [None, None], "nothing was handed over");

    // Already in Fault when the next one starts: that fails nothing.
    system.start(BehaviorId(1), ms(10)).unwrap();
    assert_eq!(cycle(&mut system, &mut bench, 10).run, RunStatus::Running);
    // The other valve faults; this behavior ignores it and times out on
    // its own.
    bench.fault[1] = true;
    assert_eq!(cycle(&mut system, &mut bench, 20).run, RunStatus::Running);
    let status = cycle(&mut system, &mut bench, 40);
    assert_eq!(status.run, RunStatus::Failed);
    assert_eq!(status.failure.map(|f| f.reason), Some(FailReason::TimedOut));
}

#[test]
fn a_fault_makes_an_idle_systems_state_unknown() {
    let (mut system, mut bench) = (system(), Bench::default());
    system.set_mode(Mode::Behavior, NO_OVERRIDE).unwrap();
    system.start(BehaviorId(0), ms(0)).unwrap();
    cycle(&mut system, &mut bench, 0);
    assert_eq!(cycle(&mut system, &mut bench, 10).state, Some(StateId(1)));
    bench.fault[1] = true;
    let status = cycle(&mut system, &mut bench, 20);
    assert_eq!(status.state, None);
    assert_eq!(status.run, RunStatus::Succeeded, "the last run stands");
}

// Trips (Goal 8 step 8.4, D94).

#[test]
fn a_trip_fails_the_behavior_and_names_the_interlock() {
    let (mut system, mut bench) = (system(), Bench::default());
    system.set_mode(Mode::Behavior, NO_OVERRIDE).unwrap();
    system.start(BehaviorId(0), ms(0)).unwrap();
    cycle(&mut system, &mut bench, 0);
    // Interlock 2 of valve 1 moved it.
    bench.tripped[1] = 0b100;
    let status = cycle(&mut system, &mut bench, 10);
    assert_eq!(status.run, RunStatus::Failed);
    assert_eq!(
        status.failure.map(|f| (f.node, f.reason)),
        Some((
            0,
            FailReason::Tripped {
                device: DeviceId(1),
                interlock: 2
            }
        ))
    );
    assert_eq!(status.state, None);
    assert_eq!(bench.pending, [None, None], "nothing more was handed over");

    // Still marked when the next one starts: that fails nothing.
    system.start(BehaviorId(1), ms(20)).unwrap();
    assert_eq!(cycle(&mut system, &mut bench, 20).run, RunStatus::Running);
    // Cleared and set again is a new trip.
    bench.tripped[1] = 0;
    assert_eq!(cycle(&mut system, &mut bench, 25).run, RunStatus::Running);
    bench.tripped[1] = 0b100;
    let status = cycle(&mut system, &mut bench, 30);
    assert_eq!(status.run, RunStatus::Failed, "there is no ignoring a trip");
    assert!(matches!(
        status.failure.map(|f| f.reason),
        Some(FailReason::Tripped { .. })
    ));
}

#[test]
fn a_trip_makes_an_idle_systems_state_unknown() {
    let (mut system, mut bench) = (system(), Bench::default());
    system.set_mode(Mode::Behavior, NO_OVERRIDE).unwrap();
    system.start(BehaviorId(0), ms(0)).unwrap();
    cycle(&mut system, &mut bench, 0);
    assert_eq!(cycle(&mut system, &mut bench, 10).state, Some(StateId(1)));
    bench.tripped[0] = 0b1;
    let status = cycle(&mut system, &mut bench, 20);
    assert_eq!(status.state, None);
    assert_eq!(status.run, RunStatus::Succeeded, "the last run stands");
}

/// A fault and a trip seen in one tick: the fault is the reason given.
#[test]
fn a_fault_comes_before_a_trip() {
    let (mut system, mut bench) = (system(), Bench::default());
    system.set_mode(Mode::Behavior, NO_OVERRIDE).unwrap();
    system.start(BehaviorId(0), ms(0)).unwrap();
    bench.fault[0] = true;
    bench.tripped[1] = 0b1;
    let status = cycle(&mut system, &mut bench, 0);
    assert!(matches!(
        status.failure.map(|f| f.reason),
        Some(FailReason::DeviceFault { .. })
    ));
    // The trip was seen all the same, and is not a new one later.
    system.start(BehaviorId(1), ms(10)).unwrap();
    assert_eq!(cycle(&mut system, &mut bench, 10).run, RunStatus::Running);
}

/// A behavior that ignores faults does not ignore a trip seen with one.
#[test]
fn a_trip_beside_an_ignored_fault_still_fails_the_behavior() {
    let (mut system, mut bench) = (system(), Bench::default());
    system.set_mode(Mode::Behavior, NO_OVERRIDE).unwrap();
    system.start(BehaviorId(1), ms(0)).unwrap();
    bench.fault[0] = true;
    bench.tripped[1] = 0b1;
    let status = cycle(&mut system, &mut bench, 0);
    assert_eq!(status.run, RunStatus::Failed);
    assert_eq!(
        status.failure.map(|f| f.reason),
        Some(FailReason::Tripped {
            device: DeviceId(1),
            interlock: 0
        })
    );
}

#[test]
fn a_command_nodes_timeout_and_a_wait_for_an_input() {
    let (mut system, mut bench) = (system(), Bench::default());
    system.set_mode(Mode::Behavior, NO_OVERRIDE).unwrap();
    system.start(BehaviorId(0), ms(0)).unwrap();
    system.tick(ms(0), &mut bench);
    // The devices never step: nothing opens, and no result comes back.
    bench.pending = [None, None];
    for t in [10, 20, 30, 40] {
        system.tick(ms(t), &mut bench);
        assert!(system.is_running(), "{t} ms");
    }
    let status = cycle(&mut system, &mut bench, 50);
    assert_eq!(status.failure.map(|f| f.reason), Some(FailReason::TimedOut));

    system.start(BehaviorId(1), ms(100)).unwrap();
    assert_eq!(cycle(&mut system, &mut bench, 100).run, RunStatus::Running);
    // An input that cannot be trusted does not hold either way.
    bench.input = Some(false);
    assert_eq!(cycle(&mut system, &mut bench, 110).run, RunStatus::Running);
    bench.input = Some(true);
    assert_eq!(
        cycle(&mut system, &mut bench, 120).run,
        RunStatus::Succeeded
    );
}

/// Until a recipe can be loaded (Goal 9 step 9.4), a parameter has no
/// value, and each place that reads one fails safe: a command node sends
/// nothing, a condition does not hold, a wait and a timeout fail.
#[test]
fn a_parameter_with_no_recipe_sends_nothing_and_holds_nothing() {
    let mut commands = [None; MAX_COMMANDS];
    commands[0] = Some(NodeCommand {
        device: DeviceId(0),
        command: DeviceCommand::Open,
        param: None,
        setting: None,
        until: None,
    });
    commands[1] = Some(NodeCommand {
        device: DeviceId(1),
        command: DeviceCommand::SetFlow(0.0),
        param: Some(ParamId(0)),
        setting: None,
        until: None,
    });
    let with_param = Spec::Leaf(Leaf::Command {
        commands,
        timeout: None,
    });
    let mut fixed = [None; MAX_COMMANDS];
    fixed[0] = commands[0];
    let timeout = Spec::Leaf(Leaf::Command {
        commands: fixed,
        timeout: Some(Time::Param(ParamId(1))),
    });
    let check = |condition| Spec::Check(vec![condition]);
    let behaviors = vec![
        behavior(with_param, false),
        behavior(timeout, false),
        behavior(
            check(Condition::Param {
                param: ParamId(2),
                is: 0,
            }),
            false,
        ),
        behavior(
            check(Condition::Threshold {
                device: DeviceId(0),
                above: None,
                below: Some(Value::Param(ParamId(0))),
            }),
            false,
        ),
        behavior(Spec::Wait(Time::Param(ParamId(1))), false),
    ];
    let mut system = System::new(&[DeviceId(0), DeviceId(1)], 2, behaviors);
    system.set_mode(Mode::Behavior, NO_OVERRIDE).unwrap();
    for n in 0..5 {
        let mut bench = Bench::default();
        system.start(BehaviorId(n), ms(0)).unwrap();
        let status = cycle(&mut system, &mut bench, 0);
        assert_eq!(status.run, RunStatus::Failed, "behavior {n}");
        assert_eq!(bench.open, [false, false], "behavior {n} moved nothing");
        assert_eq!(bench.taken, [None, None], "behavior {n} sent nothing");
    }
}
