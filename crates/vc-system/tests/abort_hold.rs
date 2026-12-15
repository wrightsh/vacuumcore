//! Abort, hold, retry, and halt in a system (Goal 11 step 11.7, D116 to
//! D122), on the two-valve bench: an abort, a failure, a fault, or a trip
//! runs `on_abort`; a `hold` node catches them instead and waits for Retry
//! or Abort; a halt ends any of it where it is.

mod common;

use common::{Bench, cycle, ms};
use vc_api::behavior::{
    AbortCause, BehaviorId, Condition, EventKind, FailReason, Failure, HaltCause, Leaf,
    MAX_COMMANDS, Mode, NodeCommand, OwnerStatus, RunStatus, StateId, Tree,
};
use vc_api::{ConditionState, DeviceCommand, DeviceId, RejectReason, SignalId};
use vc_bt::Spec;
use vc_device::BusDuration;
use vc_system::{Behavior, System};

type S = Spec<Leaf, Condition>;

/// A `command` node sending `command` to each of `devices`.
fn send(devices: &[u16], command: DeviceCommand, until: Option<ConditionState>) -> S {
    let mut commands = [None; MAX_COMMANDS];
    for (slot, device) in commands.iter_mut().zip(devices) {
        *slot = Some(NodeCommand {
            device: DeviceId(*device),
            command,
            param: None,
            setting: None,
            until,
        });
    }
    Spec::Leaf(Leaf::Command {
        commands,
        timeout: None,
    })
}

fn open(devices: &[u16]) -> S {
    send(devices, DeviceCommand::Open, Some(ConditionState::Open))
}

fn close(devices: &[u16]) -> S {
    send(devices, DeviceCommand::Close, Some(ConditionState::Closed))
}

fn set(state: u8) -> S {
    Spec::Leaf(Leaf::SetState(StateId(state)))
}

fn input_on() -> Condition {
    Condition::Signal {
        signal: SignalId(0),
        on: true,
    }
}

/// Waits for the input, which the bench never gives unless told.
fn wait_for_input() -> S {
    Spec::WaitUntil {
        conditions: vec![input_on()],
        timeout: None,
    }
}

fn hold(max_retries: u8, child: S, on_hold: S) -> S {
    Spec::Hold {
        max_retries,
        child: Box::new(child),
        on_hold: Box::new(on_hold),
    }
}

fn with(root: S, on_abort: Option<S>) -> Behavior {
    Behavior {
        tree: Tree::build_with(root, on_abort).expect("the tree builds"),
        ignore_device_faults: false,
        interruptible: true,
        recipe: None,
        passes: None,
        log: None,
    }
}

/// A system of the two valves with `behavior` as behavior 0, in Behavior
/// mode and started.
fn started(behavior: Behavior) -> (System, Bench) {
    let mut system = System::new(&[DeviceId(0), DeviceId(1)], 2, vec![behavior]);
    system
        .set_mode(Mode::Behavior, |_| false)
        .expect("to Behavior");
    system.start(BehaviorId(0), ms(0)).expect("started");
    (system, Bench::default())
}

fn status(system: &System) -> OwnerStatus {
    let mut status = OwnerStatus::default();
    system.fill(&mut status);
    status
}

/// The events since the last call, without the device commands.
fn events(system: &mut System) -> Vec<EventKind> {
    let mut out = Vec::new();
    system.drain_events(|e| {
        if !matches!(e, EventKind::Command { .. }) {
            out.push(e);
        }
    });
    out
}

const B: BehaviorId = BehaviorId(0);

// Abort.

#[test]
fn an_abort_runs_on_abort_and_ends_aborted_with_its_state() {
    let root = Spec::Sequence(vec![open(&[0]), set(0), wait_for_input()]);
    let on_abort = Spec::Sequence(vec![close(&[0]), set(1)]);
    let (mut system, mut bench) = started(with(root, Some(on_abort)));
    cycle(&mut system, &mut bench, 0);
    assert_eq!(cycle(&mut system, &mut bench, 10).state, Some(StateId(0)));
    events(&mut system);

    system.abort(AbortCause::Person).unwrap();
    let s = status(&system);
    assert_eq!(s.run, RunStatus::Aborting);
    assert_eq!(s.state, None, "unknown when the abort happens");
    assert_eq!(s.aborted_by, Some(AbortCause::Person));
    assert_eq!(
        system.abort(AbortCause::Person),
        Err(RejectReason::AlreadyAborting)
    );
    assert_eq!(
        system.start(B, ms(15)),
        Err(RejectReason::Busy),
        "nothing starts while it aborts"
    );
    assert!(!system.can_load(B, false));

    cycle(&mut system, &mut bench, 20);
    assert!(!bench.open[0], "on_abort closed the valve");
    let s = cycle(&mut system, &mut bench, 30);
    assert_eq!(s.run, RunStatus::Aborted);
    assert_eq!(s.state, Some(StateId(1)), "a state set by on_abort stands");
    assert_eq!(s.failure, None);
    assert_eq!(
        events(&mut system),
        [
            EventKind::State(None),
            EventKind::Aborting {
                behavior: B,
                cause: AbortCause::Person,
                failure: None,
            },
            EventKind::State(Some(StateId(1))),
            EventKind::Aborted { behavior: B },
        ]
    );
    assert_eq!(
        system.abort(AbortCause::Person),
        Err(RejectReason::NotRunning)
    );
}

#[test]
fn a_halt_ends_an_on_abort_that_hangs() {
    let (mut system, mut bench) = started(with(wait_for_input(), Some(wait_for_input())));
    cycle(&mut system, &mut bench, 0);
    system.abort(AbortCause::Person).unwrap();
    assert_eq!(cycle(&mut system, &mut bench, 10).run, RunStatus::Aborting);
    system.halt(HaltCause::Person).unwrap();
    let s = status(&system);
    assert_eq!(s.run, RunStatus::Halted);
    assert_eq!(s.halted_by, Some(HaltCause::Person));
}

#[test]
fn a_behavior_with_no_on_abort_is_halted_by_an_abort() {
    let (mut system, mut bench) = started(with(wait_for_input(), None));
    cycle(&mut system, &mut bench, 0);
    events(&mut system);
    system.abort(AbortCause::Person).unwrap();
    let s = status(&system);
    assert_eq!(s.run, RunStatus::Halted);
    assert_eq!(s.halted_by, Some(HaltCause::Abort));
    assert_eq!(
        events(&mut system),
        [EventKind::Halted {
            behavior: B,
            cause: HaltCause::Abort
        }]
    );
}

#[test]
fn a_behavior_that_cannot_be_interrupted_refuses_an_abort_but_not_a_halt() {
    let mut behavior = with(wait_for_input(), Some(set(1)));
    behavior.interruptible = false;
    let (mut system, mut bench) = started(behavior);
    cycle(&mut system, &mut bench, 0);
    assert_eq!(
        system.abort(AbortCause::Person),
        Err(RejectReason::NotInterruptible)
    );
    assert_eq!(
        system.abort(AbortCause::Tool),
        Err(RejectReason::NotInterruptible)
    );
    assert_eq!(cycle(&mut system, &mut bench, 10).run, RunStatus::Running);
    system.halt(HaltCause::Person).unwrap();
    assert_eq!(status(&system).run, RunStatus::Halted);
}

#[test]
fn a_failure_runs_on_abort_and_ends_failed() {
    let root = Spec::Sequence(vec![set(0), Spec::Failure]);
    let (mut system, mut bench) = started(with(root, Some(set(1))));
    let s = cycle(&mut system, &mut bench, 0);
    assert_eq!(s.run, RunStatus::Aborting);
    assert_eq!(s.aborted_by, Some(AbortCause::Failure));
    let failure = Failure {
        node: 2,
        reason: FailReason::Node,
    };
    assert_eq!(s.failure, Some(failure));
    let s = cycle(&mut system, &mut bench, 10);
    assert_eq!(s.run, RunStatus::Failed);
    assert_eq!(s.failure, Some(failure), "why it failed, not on_abort");
    assert_eq!(s.state, Some(StateId(1)));
    let events = events(&mut system);
    assert!(events.contains(&EventKind::Aborting {
        behavior: B,
        cause: AbortCause::Failure,
        failure: Some(failure),
    }));
    assert_eq!(
        events.last(),
        Some(&EventKind::Failed {
            behavior: B,
            failure
        })
    );
}

#[test]
fn a_failure_with_no_on_abort_fails_as_before() {
    let (mut system, mut bench) = started(with(Spec::Failure, None));
    let s = cycle(&mut system, &mut bench, 0);
    assert_eq!(s.run, RunStatus::Failed);
    assert_eq!(s.aborted_by, None);
}

#[test]
fn an_on_abort_that_fails_goes_on_past_it_and_ends_failed_with_the_state_unknown() {
    // An `all` closes what it can and sets the state; the refused close
    // still fails it.
    let on_abort = Spec::All(vec![close(&[1]), set(1)]);
    let (mut system, mut bench) = started(with(Spec::Failure, Some(on_abort)));
    bench.refuse = Some(RejectReason::Interlocked);
    cycle(&mut system, &mut bench, 0);
    events(&mut system);
    assert_eq!(cycle(&mut system, &mut bench, 10).run, RunStatus::Aborting);
    let s = cycle(&mut system, &mut bench, 20);
    assert_eq!(s.run, RunStatus::Failed);
    assert_eq!(s.state, None, "the state on_abort set does not stand");
    assert_eq!(s.failure.map(|f| f.node), Some(0), "why it aborted");
    let abort_failure = s.abort_failure.expect("where the abort failed");
    assert_eq!(abort_failure.node, 2);
    assert!(matches!(
        abort_failure.reason,
        FailReason::Rejected {
            reason: RejectReason::Interlocked,
            ..
        }
    ));
    assert_eq!(
        events(&mut system),
        [
            EventKind::State(Some(StateId(1))),
            EventKind::State(None),
            EventKind::AbortFailed {
                behavior: B,
                failure: abort_failure
            },
        ]
    );
}

// Faults and trips outside a `hold` node.

#[test]
fn a_fault_runs_on_abort_which_passes_over_the_faulted_device() {
    let root = Spec::Sequence(vec![open(&[0, 1]), wait_for_input()]);
    let on_abort = Spec::Sequence(vec![close(&[0, 1]), set(1)]);
    let (mut system, mut bench) = started(with(root, Some(on_abort)));
    cycle(&mut system, &mut bench, 0);
    cycle(&mut system, &mut bench, 10);
    assert_eq!(bench.open, [true, true]);

    bench.fault[0] = true;
    system.tick(ms(20), &mut bench);
    let fault = Failure {
        node: 0,
        reason: FailReason::DeviceFault {
            device: DeviceId(0),
        },
    };
    let s = status(&system);
    assert_eq!(s.run, RunStatus::Aborting);
    assert_eq!(s.aborted_by, Some(AbortCause::DeviceFault));
    assert_eq!(s.failure, Some(fault));
    bench.step();

    // Only the valve that is not in Fault is told to close.
    system.tick(ms(30), &mut bench);
    assert_eq!(bench.pending, [None, Some(DeviceCommand::Close)]);
    bench.step();
    let s = cycle(&mut system, &mut bench, 40);
    assert_eq!(s.run, RunStatus::Failed, "on_abort did not wait for it");
    assert_eq!(s.failure, Some(fault));
    assert_eq!(s.state, Some(StateId(1)));
}

#[test]
fn a_trip_runs_on_abort() {
    let (mut system, mut bench) = started(with(wait_for_input(), Some(set(1))));
    cycle(&mut system, &mut bench, 0);
    bench.tripped[1] = 0b10;
    let s = cycle(&mut system, &mut bench, 10);
    assert_eq!(s.run, RunStatus::Aborting);
    assert_eq!(s.aborted_by, Some(AbortCause::Trip));
    assert_eq!(
        s.failure.map(|f| f.reason),
        Some(FailReason::Tripped {
            device: DeviceId(1),
            interlock: 1
        })
    );
    // A fault while it aborts changes nothing.
    bench.fault[0] = true;
    let s = cycle(&mut system, &mut bench, 20);
    assert_eq!(s.run, RunStatus::Failed);
    assert_eq!(s.state, Some(StateId(1)));
}

// Hold and retry.

/// A hold around: open valve 0, then a check of the input that fails. Its
/// `on_hold` closes valve 0 and sets state 1. Nodes: 0 hold, 1 sequence,
/// 2 open, 3 check, 4 sequence, 5 close, 6 set state.
fn held_open(max_retries: u8, on_abort: Option<S>) -> Behavior {
    let child = Spec::Sequence(vec![open(&[0]), Spec::Check(vec![input_on()])]);
    let on_hold = Spec::Sequence(vec![close(&[0]), set(1)]);
    with(hold(max_retries, child, on_hold), on_abort)
}

#[test]
fn a_hold_catches_a_failure_runs_on_hold_and_waits_for_a_retry() {
    let (mut system, mut bench) = started(held_open(2, None));
    cycle(&mut system, &mut bench, 0);
    events(&mut system);
    // The check fails; on_hold starts in the same tick.
    let s = cycle(&mut system, &mut bench, 10);
    assert_eq!(s.run, RunStatus::Held);
    assert_eq!(s.state, None);
    let held = s.held.expect("held");
    assert_eq!(held.node, 0);
    assert_eq!(
        held.failure,
        Failure {
            node: 3,
            reason: FailReason::Node
        }
    );
    assert!(!held.waiting, "on_hold runs");
    assert_eq!((held.retries_left, held.max_retries), (2, 2));
    assert_eq!(
        system.retry(&mut bench),
        Err(RejectReason::StillHolding),
        "on_hold is still closing the valve"
    );
    assert_eq!(
        system.start(B, ms(15)),
        Err(RejectReason::Busy),
        "nothing starts while held"
    );
    assert!(!system.can_load(B, false));

    let s = cycle(&mut system, &mut bench, 20);
    assert!(!bench.open[0]);
    assert_eq!(s.run, RunStatus::Held);
    assert_eq!(s.state, Some(StateId(1)), "a state set by on_hold stands");
    assert!(s.held.is_some_and(|h| h.waiting));
    // No timeout: nothing changes however long nobody answers.
    for t in 3..100 {
        assert_eq!(cycle(&mut system, &mut bench, t * 10).run, RunStatus::Held);
    }
    assert_eq!(bench.pending, [None, None]);
    assert_eq!(
        events(&mut system),
        // The state was `unknown` already, so no state event comes first.
        [
            EventKind::Held {
                behavior: B,
                held,
                step: None
            },
            EventKind::State(Some(StateId(1))),
        ]
    );

    // Retry: the child runs again from its start, from the next tick.
    system.retry(&mut bench).unwrap();
    assert_eq!(status(&system).run, RunStatus::Running);
    assert_eq!(status(&system).held, None);
    assert_eq!(
        events(&mut system),
        [EventKind::Retried {
            behavior: B,
            node: 0,
            retry: 1,
            max_retries: 2
        }]
    );
    cycle(&mut system, &mut bench, 1000);
    assert!(!bench.open[0], "the retry's own cycle sends nothing");
    cycle(&mut system, &mut bench, 1010);
    assert!(bench.open[0], "the child opened the valve again");
    let s = cycle(&mut system, &mut bench, 1020);
    assert_eq!(s.run, RunStatus::Held);
    assert_eq!(s.held.map(|h| h.retries_left), Some(1));

    // The second and last retry, then a hold that only Abort answers.
    cycle(&mut system, &mut bench, 1030);
    system.retry(&mut bench).unwrap();
    assert!(events(&mut system).contains(&EventKind::Retried {
        behavior: B,
        node: 0,
        retry: 2,
        max_retries: 2
    }));
    for t in 104..108 {
        cycle(&mut system, &mut bench, t * 10);
    }
    let s = status(&system);
    assert_eq!(s.run, RunStatus::Held);
    assert!(s.held.is_some_and(|h| h.waiting && h.retries_left == 0));
    assert_eq!(system.retry(&mut bench), Err(RejectReason::NoRetriesLeft));
    assert_eq!(
        status(&system).run,
        RunStatus::Held,
        "a refusal changes nothing"
    );
    system.abort(AbortCause::Person).unwrap();
    assert_eq!(status(&system).run, RunStatus::Halted, "no on_abort");
}

#[test]
fn a_hold_catches_a_fault_and_a_retry_resets_the_faulted_devices() {
    let child = Spec::Sequence(vec![open(&[0]), wait_for_input()]);
    let on_hold = close(&[0, 1]);
    let (mut system, mut bench) = started(with(hold(3, child, on_hold), None));
    cycle(&mut system, &mut bench, 0);
    cycle(&mut system, &mut bench, 10);
    assert!(bench.open[0]);

    bench.fault[0] = true;
    system.tick(ms(20), &mut bench);
    let s = status(&system);
    assert_eq!(s.run, RunStatus::Held);
    assert_eq!(
        s.held.map(|h| h.failure),
        Some(Failure {
            node: 0,
            reason: FailReason::DeviceFault {
                device: DeviceId(0)
            }
        })
    );
    // on_hold passes over the faulted valve.
    assert_eq!(bench.pending, [None, Some(DeviceCommand::Close)]);
    bench.step();
    assert!(
        cycle(&mut system, &mut bench, 30)
            .held
            .is_some_and(|h| h.waiting)
    );

    // A fault while held changes nothing.
    bench.fault[1] = true;
    assert_eq!(cycle(&mut system, &mut bench, 40).run, RunStatus::Held);

    // An interlock that has not tripped refuses nothing, lost or not.
    bench.lost[1] = 0b1;
    system.retry(&mut bench).unwrap();
    assert_eq!(bench.pending, [Some(DeviceCommand::Reset); 2]);
    // The devices take their Reset; the child starts on the next tick.
    let s = cycle(&mut system, &mut bench, 50);
    assert_eq!(bench.resets, [1, 1]);
    assert_eq!(bench.fault, [false, false]);
    assert_eq!(s.run, RunStatus::Running);
    system.tick(ms(60), &mut bench);
    assert_eq!(bench.pending, [Some(DeviceCommand::Open), None]);
    bench.step();
    bench.fault[0] = true;
    let s = cycle(&mut system, &mut bench, 70);
    assert_eq!(s.held.map(|h| h.retries_left), Some(2));
}

#[test]
fn a_trip_is_held_like_a_fault_and_retry_waits_for_its_conditions() {
    let child = wait_for_input();
    // on_hold commands the tripped valve, which clears its tripped bit in
    // the device loop; the retry still waits for the conditions.
    let (mut system, mut bench) = started(with(hold(1, child, close(&[0])), None));
    cycle(&mut system, &mut bench, 0);
    bench.tripped[0] = 0b1;
    bench.lost[0] = 0b1;
    let s = cycle(&mut system, &mut bench, 10);
    assert_eq!(s.run, RunStatus::Held);
    assert_eq!(
        s.held.map(|h| h.failure.reason),
        Some(FailReason::Tripped {
            device: DeviceId(0),
            interlock: 0
        })
    );
    bench.tripped[0] = 0;
    assert!(
        cycle(&mut system, &mut bench, 20)
            .held
            .is_some_and(|h| h.waiting)
    );
    assert_eq!(system.retry(&mut bench), Err(RejectReason::TripLost));
    assert_eq!(system.retry(&mut bench), Err(RejectReason::TripLost));
    // The conditions are back: the retry is taken, and it is the first.
    bench.lost[0] = 0;
    system.retry(&mut bench).unwrap();
    assert!(events(&mut system).contains(&EventKind::Retried {
        behavior: B,
        node: 0,
        retry: 1,
        max_retries: 1
    }));
}

#[test]
fn an_on_hold_that_fails_runs_on_abort() {
    let root = hold(3, Spec::Failure, Spec::Failure);
    let (mut system, mut bench) = started(with(root, Some(set(1))));
    let s = cycle(&mut system, &mut bench, 0);
    assert_eq!(s.run, RunStatus::Aborting);
    assert_eq!(s.aborted_by, Some(AbortCause::Failure));
    assert_eq!(s.failure.map(|f| f.node), Some(2), "on_hold's failure");
    let s = cycle(&mut system, &mut bench, 10);
    assert_eq!(s.run, RunStatus::Failed);
    assert_eq!(s.state, Some(StateId(1)));
}

#[test]
fn a_held_behavior_that_cannot_be_interrupted_can_be_aborted() {
    let mut behavior = held_open(1, Some(set(0)));
    behavior.interruptible = false;
    let (mut system, mut bench) = started(behavior);
    cycle(&mut system, &mut bench, 0);
    assert_eq!(
        system.abort(AbortCause::Person),
        Err(RejectReason::NotInterruptible)
    );
    assert_eq!(cycle(&mut system, &mut bench, 10).run, RunStatus::Held);
    // Aborted while on_hold still runs.
    system.abort(AbortCause::Person).unwrap();
    let s = status(&system);
    assert_eq!((s.run, s.held), (RunStatus::Aborting, None));
    let s = cycle(&mut system, &mut bench, 20);
    assert_eq!(s.run, RunStatus::Aborted);
    assert_eq!(s.state, Some(StateId(0)));
}

#[test]
fn a_halt_while_held_ends_it_where_it_is() {
    let (mut system, mut bench) = started(held_open(1, Some(set(0))));
    cycle(&mut system, &mut bench, 0);
    cycle(&mut system, &mut bench, 10);
    system.halt(HaltCause::Person).unwrap();
    let s = status(&system);
    assert_eq!((s.run, s.held, s.state), (RunStatus::Halted, None, None));
    assert_eq!(system.retry(&mut bench), Err(RejectReason::NotHeld));
    // Manual and All off halt too, and run no on_abort.
    system.start(B, ms(20)).unwrap();
    cycle(&mut system, &mut bench, 20);
    system.set_mode(Mode::Manual, |_| false).unwrap();
    assert_eq!(status(&system).halted_by, Some(HaltCause::Manual));
}

#[test]
fn a_behavior_that_ignores_faults_is_not_held_by_one() {
    let mut behavior = with(hold(1, wait_for_input(), set(1)), Some(set(0)));
    behavior.ignore_device_faults = true;
    let (mut system, mut bench) = started(behavior);
    cycle(&mut system, &mut bench, 0);
    bench.fault[0] = true;
    assert_eq!(cycle(&mut system, &mut bench, 10).run, RunStatus::Running);
    // A trip still is.
    bench.tripped[1] = 0b1;
    assert_eq!(cycle(&mut system, &mut bench, 20).run, RunStatus::Held);
}

#[test]
fn a_hold_reports_the_time_its_counting_wait_had_counted() {
    let count = Spec::WaitWhile {
        time: BusDuration::from_millis(1000).into(),
        conditions: vec![input_on()],
        grace: BusDuration::ZERO,
    };
    let (mut system, mut bench) = started(with(hold(1, count, set(1)), None));
    bench.input = Some(true);
    for t in 0..4 {
        cycle(&mut system, &mut bench, t * 10);
    }
    bench.fault[0] = true;
    let s = cycle(&mut system, &mut bench, 40);
    assert_eq!(s.run, RunStatus::Held);
    assert_eq!(
        s.held.map(|h| h.counted),
        Some(BusDuration::from_millis(30))
    );
}

#[test]
fn a_state_on_hold_sets_in_the_tick_the_child_fails_stands() {
    // The child fails at once and on_hold starts in the same tick.
    let root = hold(1, Spec::Sequence(vec![set(0), Spec::Failure]), set(1));
    let (mut system, mut bench) = started(with(root, None));
    let s = cycle(&mut system, &mut bench, 0);
    assert_eq!(s.run, RunStatus::Held);
    assert_eq!(s.state, Some(StateId(1)));
    // The child's own state, set before it failed, does not stand.
    let root = hold(
        1,
        Spec::Sequence(vec![set(0), Spec::Failure]),
        Spec::Success,
    );
    let (mut system, mut bench) = started(with(root, None));
    assert_eq!(cycle(&mut system, &mut bench, 0).state, None);
}
