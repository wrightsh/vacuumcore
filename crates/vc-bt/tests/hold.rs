//! The engine's part in abort, hold, and retry (Goal 11 step 11.5, D118
//! and D119): the `all` node, the `hold` node catching, retrying,
//! counting, and refusing, and the `wait` that counts.

mod common;

use common::{World, build, leaf, ms};
use vc_bt::{
    Caught, Held, MAX_RETRIES, NodeId, NodeStatus, Problem, RetryRefused, Run, Spec, Status, Time,
    Tree,
};
use vc_device::BusDuration;

use NodeStatus as NS;
use Status::{Failure, Running, Success};

fn hold(max_retries: u8, child: common::S, on_hold: common::S) -> common::S {
    Spec::Hold {
        max_retries,
        child: Box::new(child),
        on_hold: Box::new(on_hold),
    }
}

/// A `wait` for `wait_ms` counted while condition 0 holds, failing once it
/// has not held for `grace_ms`.
fn counting(wait_ms: u64, grace_ms: u64) -> common::S {
    Spec::WaitWhile {
        time: BusDuration::from_millis(wait_ms).into(),
        conditions: vec![0],
        grace: BusDuration::from_millis(grace_ms),
    }
}

fn started() -> Run {
    let mut run = Run::new();
    run.start();
    run
}

// The `all` node.

#[test]
fn all_runs_every_child_and_fails_at_the_end_if_any_did() {
    let tree = build(Spec::All(vec![leaf('a'), leaf('b'), leaf('c')]));
    let mut world = World::default();
    world.script('a', 0, Failure);
    world.script('b', 2, Success);
    let mut run = started();
    // `a` fails and `b` runs on.
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(1)), Running);
    assert_eq!(world.ticked('c'), 0, "in order");
    assert_eq!(run.tick(&tree, &mut world, ms(2)), Failure);
    assert_eq!(
        (world.ticked('a'), world.ticked('b'), world.ticked('c')),
        (1, 3, 1)
    );
    assert_eq!(
        run.statuses()[..4],
        [NS::Failure, NS::Failure, NS::Success, NS::Success]
    );
    assert_eq!(run.failed_at(), Some(NodeId(1)), "where it failed");

    let mut world = World::default();
    let mut run = started();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Success);
}

#[test]
fn an_all_entered_again_forgets_the_last_failure() {
    let tree = build(Spec::Repeat {
        times: Some(2),
        child: Box::new(Spec::Invert(Box::new(Spec::All(vec![leaf('a')])))),
    });
    let mut world = World::default();
    world.script('a', 0, Failure);
    let mut run = started();
    // The first round fails, and so does the second: each is judged anew.
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    world.script('a', 0, Success);
    assert_eq!(run.tick(&tree, &mut world, ms(1)), Failure);
}

#[test]
fn an_all_needs_a_child() {
    let error = Tree::<char, usize>::build(Spec::All(vec![])).unwrap_err();
    assert_eq!(error.problem, Problem::NoChildren);
}

// The `hold` node.

#[test]
fn a_hold_catches_its_childs_failure_runs_on_hold_and_waits() {
    // Node 0 the hold, 1 the child `a`, 2 the on_hold `h`.
    let tree = build(hold(2, leaf('a'), leaf('h')));
    let mut world = World::default();
    world.script('a', 0, Failure);
    world.script('h', 1, Success);
    let mut run = started();
    assert_eq!(run.held(&tree), None);
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    // `on_hold` began in the same tick as the failure.
    assert_eq!(world.ticked('h'), 1);
    let holding = Held {
        node: NodeId(0),
        waiting: false,
        retries_left: 2,
        failed_at: Some(NodeId(1)),
    };
    assert_eq!(run.held(&tree), Some(holding));
    assert_eq!(run.tick(&tree, &mut world, ms(1)), Running);
    assert_eq!(
        run.held(&tree),
        Some(Held {
            waiting: true,
            ..holding
        })
    );
    // Held has no timeout, and nothing is ticked while it waits.
    for t in 2..10_000 {
        assert_eq!(run.tick(&tree, &mut world, ms(t)), Running);
    }
    assert_eq!((world.ticked('a'), world.ticked('h')), (1, 2));
    assert_eq!(run.statuses()[..3], [NS::Running, NS::Failure, NS::Success]);
}

#[test]
fn a_retry_runs_the_child_again_from_its_start() {
    let tree = build(hold(
        2,
        Spec::Sequence(vec![leaf('a'), leaf('b')]),
        Spec::Success,
    ));
    let mut world = World::default();
    world.script('b', 0, Failure);
    let mut run = started();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    assert_eq!(run.held(&tree).map(|h| h.waiting), Some(true));

    world.script('b', 0, Success);
    assert_eq!(run.retry(&tree), Ok(()));
    assert_eq!(run.held(&tree), None, "running again");
    assert_eq!(run.tick(&tree, &mut world, ms(1)), Success);
    assert_eq!((world.ticked('a'), world.ticked('b')), (2, 2), "from `a`");
    assert_eq!(run.held(&tree), None);
}

#[test]
fn retries_are_counted_over_the_run_and_refused_when_used_up() {
    // Around the child of a `steps` node: one retry in the whole recipe.
    let tree = build(Spec::Steps(Box::new(hold(1, leaf('a'), Spec::Success))));
    let mut world = World {
        steps: Some(3),
        ..World::default()
    };
    world.script('a', 0, Failure);
    let mut run = started();
    assert_eq!(run.retry(&tree), Err(RetryRefused::NotHeld));
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    assert_eq!(run.held(&tree).map(|h| h.retries_left), Some(1));
    world.script('a', 0, Success);
    assert_eq!(run.retry(&tree), Ok(()));
    assert_eq!(run.tick(&tree, &mut world, ms(1)), Running);
    // A retry repeats the step that was held: step 0 again, and the
    // `steps` node did not say a step began.
    assert_eq!(&world.seen[..world.seen_len], [0, 0]);
    assert_eq!(world.step_calls, 1);

    // Step 1 fails: held again, with none left.
    world.script('a', 0, Failure);
    assert_eq!(run.tick(&tree, &mut world, ms(2)), Running);
    assert_eq!(&world.seen[..world.seen_len], [0, 0, 1]);
    assert_eq!(run.held(&tree).map(|h| h.retries_left), Some(0));
    assert_eq!(run.retry(&tree), Err(RetryRefused::NoRetriesLeft));
    assert_eq!(run.retry(&tree), Err(RetryRefused::NoRetriesLeft));
    assert_eq!(run.tick(&tree, &mut world, ms(3)), Running, "still held");

    // A new run has them all again.
    run.halt(&tree, &mut world);
    run.start();
    assert_eq!(run.tick(&tree, &mut world, ms(4)), Running);
    assert_eq!(run.held(&tree).map(|h| h.retries_left), Some(1));
}

#[test]
fn with_no_retries_a_hold_only_waits() {
    let tree = build(hold(0, Spec::Failure, Spec::Success));
    let mut world = World::default();
    let mut run = started();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    assert_eq!(run.held(&tree).map(|h| h.retries_left), Some(0));
    assert_eq!(run.retry(&tree), Err(RetryRefused::NoRetriesLeft));
}

#[test]
fn a_retry_is_refused_while_on_hold_runs_and_does_not_count() {
    let tree = build(hold(1, leaf('a'), leaf('h')));
    let mut world = World::default();
    world.script('a', 0, Failure);
    world.script('h', 3, Success);
    let mut run = started();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    assert_eq!(run.retry(&tree), Err(RetryRefused::StillHolding));
    for t in 1..4 {
        assert_eq!(run.tick(&tree, &mut world, ms(t)), Running);
    }
    assert_eq!(run.held(&tree).map(|h| h.retries_left), Some(1));
    assert_eq!(run.retry(&tree), Ok(()));
}

#[test]
fn a_caught_fault_halts_the_child_and_holds() {
    let tree = build(Spec::Sequence(vec![
        leaf('b'),
        hold(1, leaf('a'), leaf('h')),
    ]));
    let mut world = World::default();
    world.script('b', 1, Success);
    world.script('a', 100, Success);
    let mut run = started();
    // Before the hold is reached: the fault is the caller's.
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    assert_eq!(run.catch(&tree, &mut world), Caught::NoHold);
    assert_eq!(run.tick(&tree, &mut world, ms(1)), Running);
    assert_eq!(world.ticked('a'), 1);

    assert_eq!(run.catch(&tree, &mut world), Caught::Holding(NodeId(2)));
    assert_eq!(world.halted('a'), 1);
    assert_eq!(world.ticked('h'), 0, "from the next tick");
    let held = run.held(&tree).unwrap();
    assert_eq!((held.waiting, held.failed_at), (false, None));
    // A fault while it holds changes nothing.
    assert_eq!(run.catch(&tree, &mut world), Caught::AlreadyHeld(NodeId(2)));
    assert_eq!(run.tick(&tree, &mut world, ms(2)), Running);
    assert_eq!((world.ticked('a'), world.ticked('h')), (1, 1));
    assert_eq!(run.catch(&tree, &mut world), Caught::AlreadyHeld(NodeId(2)));
    assert_eq!(run.held(&tree).map(|h| h.waiting), Some(true));

    // A retry, and the child faults again: that holds again and counts.
    assert_eq!(run.retry(&tree), Ok(()));
    assert_eq!(run.tick(&tree, &mut world, ms(3)), Running);
    assert_eq!(run.catch(&tree, &mut world), Caught::Holding(NodeId(2)));
    assert_eq!(run.tick(&tree, &mut world, ms(4)), Running);
    assert_eq!(run.held(&tree).map(|h| h.retries_left), Some(0));
}

#[test]
fn a_fault_after_the_hold_has_finished_is_the_callers() {
    let tree = build(Spec::Sequence(vec![
        hold(1, leaf('a'), Spec::Success),
        leaf('b'),
    ]));
    let mut world = World::default();
    world.script('b', 5, Success);
    let mut run = started();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    assert_eq!(run.catch(&tree, &mut world), Caught::NoHold);
    // And a finished run catches nothing.
    let tree = build(hold(1, leaf('a'), Spec::Success));
    let mut run = started();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Success);
    assert_eq!(run.catch(&tree, &mut world), Caught::NoHold);
}

#[test]
fn on_hold_failing_fails_the_run_whatever_is_above() {
    // A selector would try `b`, and an invert would turn the failure
    // round: neither does.
    for tree in [
        build(Spec::Selector(vec![
            hold(1, Spec::Failure, Spec::Failure),
            leaf('b'),
        ])),
        build(Spec::Invert(Box::new(hold(
            1,
            Spec::Failure,
            Spec::Failure,
        )))),
        build(Spec::All(vec![
            hold(1, Spec::Failure, Spec::Failure),
            leaf('b'),
        ])),
    ] {
        let mut world = World::default();
        let mut run = started();
        assert_eq!(run.tick(&tree, &mut world, ms(0)), Failure);
        assert_eq!(world.ticked('b'), 0);
        assert_eq!(run.result(), Some(Failure));
        assert_eq!(run.held(&tree), None);
        assert!(!run.statuses().contains(&NS::Running));
    }
}

#[test]
fn on_hold_goes_on_past_a_failure_inside_an_all() {
    let tree = build(hold(
        1,
        Spec::Failure,
        Spec::All(vec![leaf('r'), leaf('g')]),
    ));
    let mut world = World::default();
    world.script('r', 0, Failure);
    let mut run = started();
    // `r` failed, `g` ran, and the `all` failed: so did on_hold.
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Failure);
    assert_eq!((world.ticked('r'), world.ticked('g')), (1, 1));
}

#[test]
fn a_halt_while_held_leaves_nothing_running() {
    let tree = build(hold(1, leaf('a'), leaf('h')));
    let mut world = World::default();
    world.script('h', 50, Success);
    world.script('a', 0, Failure);
    let mut run = started();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    run.halt(&tree, &mut world);
    assert_eq!(world.halted('h'), 1);
    assert_eq!(run.result(), None);
    assert_eq!(run.held(&tree), None);
    assert!(!run.statuses().contains(&NS::Running));
}

#[test]
fn a_hold_is_never_in_a_parallel_or_another_hold_and_its_retries_are_limited() {
    let refused = |spec: common::S| Tree::build(spec).unwrap_err();
    let error = refused(Spec::Parallel(vec![
        leaf('a'),
        Spec::Sequence(vec![hold(1, leaf('b'), Spec::Success)]),
    ]));
    assert_eq!(error.problem, Problem::HoldInParallel);
    assert_eq!(error.path, [1, 0]);
    // In its child, and in its on_hold.
    let inner = || hold(1, leaf('b'), Spec::Success);
    assert_eq!(
        refused(hold(1, inner(), Spec::Success)).problem,
        Problem::HoldInHold
    );
    let error = refused(hold(1, leaf('a'), inner()));
    assert_eq!((error.problem, error.path), (Problem::HoldInHold, vec![1]));
    assert_eq!(
        refused(hold(MAX_RETRIES + 1, leaf('a'), Spec::Success)).problem,
        Problem::TooManyRetries
    );
    // Two in turn are fine, and so is a parallel inside one.
    build(Spec::Sequence(vec![
        hold(MAX_RETRIES, leaf('a'), Spec::Success),
        hold(0, Spec::Parallel(vec![leaf('b'), leaf('c')]), Spec::Success),
    ]));
}

#[test]
fn a_tree_knows_a_holds_child_and_on_hold() {
    let tree = build(Spec::Sequence(vec![
        leaf('x'),
        hold(1, Spec::Sequence(vec![leaf('a'), leaf('b')]), leaf('h')),
    ]));
    assert_eq!(tree.hold_parts(NodeId(2)), Some((NodeId(3), NodeId(6))));
    assert_eq!(tree.hold_parts(NodeId(0)), None);
    assert!(tree.contains(NodeId(3), NodeId(5)));
    assert!(!tree.contains(NodeId(3), NodeId(6)));
    assert!(tree.contains(NodeId(6), NodeId(6)));
}

// The `on_abort` tree (Goal 11 step 11.6).

#[test]
fn a_tree_carries_its_on_abort_after_its_root() {
    let tree = Tree::build_with(
        Spec::Sequence(vec![leaf('a'), leaf('b')]),
        Some(Spec::All(vec![leaf('g'), leaf('h')])),
    )
    .expect("built");
    assert_eq!(tree.len(), 6);
    assert_eq!(tree.on_abort(), Some(NodeId(3)));
    assert_eq!(
        tree.children(NodeId(0)).count(),
        2,
        "the root ends before it"
    );
    assert_eq!(
        tree.children(NodeId(3)).collect::<Vec<_>>(),
        [NodeId(4), NodeId(5)]
    );
    assert_eq!(build(leaf('a')).on_abort(), None);

    // Running the root never reaches it.
    let mut world = World::default();
    let mut run = started();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Success);
    assert_eq!((world.ticked('g'), world.ticked('h')), (0, 0));
}

#[test]
fn a_run_can_start_at_the_on_abort_once_the_root_is_halted() {
    let tree = Tree::build_with(
        Spec::Sequence(vec![leaf('a'), leaf('b')]),
        Some(Spec::All(vec![leaf('g'), leaf('h')])),
    )
    .expect("built");
    let on_abort = tree.on_abort().expect("an on_abort");
    let mut world = World::default();
    world.script('b', 100, Success);
    world.script('g', 1, Failure);
    let mut run = started();
    assert_eq!(run.root(), NodeId(0));
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    run.halt(&tree, &mut world);
    assert_eq!(world.halted('b'), 1);

    run.start_at(&tree, on_abort);
    assert_eq!(run.root(), on_abort);
    assert!(run.is_running());
    // The root's nodes keep what they were; the on_abort's start Idle.
    assert_eq!(run.statuses()[..3], [NS::Idle, NS::Success, NS::Idle]);
    assert_eq!(run.tick(&tree, &mut world, ms(1)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(2)), Failure);
    assert_eq!((world.ticked('g'), world.ticked('h')), (2, 1));
    assert_eq!(run.failed_at(), Some(NodeId(4)));
    assert_eq!(world.ticked('a'), 1, "the root is not ticked again");

    // Halting it halts the on_abort, and a new start is from the root.
    let mut run = started();
    run.start_at(&tree, on_abort);
    world.script('h', 100, Success);
    world.script('g', 0, Success);
    assert_eq!(run.tick(&tree, &mut world, ms(3)), Running);
    run.halt(&tree, &mut world);
    assert_eq!(world.halted('h'), 1);
    run.start();
    assert_eq!(run.root(), NodeId(0));
}

#[test]
fn an_on_abort_is_checked_and_counted_with_its_root() {
    let error = Tree::build_with(
        leaf('a'),
        Some(Spec::Sequence(vec![
            leaf('x'),
            hold(1, leaf('y'), Spec::Success),
        ])),
    )
    .expect_err("refused");
    assert_eq!(
        (error.problem, error.path.clone(), error.on_abort),
        (Problem::HoldInAbort, vec![1], true)
    );
    assert_eq!(
        error.to_string(),
        "a `hold` cannot be inside `on_abort` (at on_abort.children[1])"
    );

    // The two together are held to the node limit.
    let half = || -> common::S { Spec::Sequence(vec![Spec::Success; vc_bt::MAX_NODES / 2]) };
    let error = Tree::build_with(half(), Some(half())).expect_err("too many");
    assert_eq!(
        (error.problem, error.on_abort),
        (Problem::TooManyNodes, true)
    );
    let error = common::T::build_with(Spec::Sequence(vec![]), Some(leaf('x'))).expect_err("empty");
    assert!(!error.on_abort, "a problem in the root is the root's");
}

// The `wait` that counts.

#[test]
fn a_counting_wait_counts_only_while_its_conditions_hold() {
    let tree = build(counting(5, 100));
    let mut world = World::default();
    world.conditions[0] = true;
    let mut run = started();
    // A tick counts the time since the last one when its conditions hold:
    // 2 ms by 2 ms, nothing from 3 to 6 ms, then 7, 8, and 9 ms bring it
    // to 3, 4, and 5.
    for t in 0..=9u64 {
        world.conditions[0] = !(3..=6).contains(&t);
        let status = run.tick(&tree, &mut world, ms(t));
        assert_eq!(status, if t == 9 { Success } else { Running }, "at {t} ms");
        if t == 6 {
            assert_eq!(run.waited(NodeId(0)), BusDuration::from_millis(2));
        }
    }
    assert_eq!(
        run.waited(NodeId(0)),
        BusDuration::ZERO,
        "cleared at success"
    );
}

#[test]
fn a_counting_wait_fails_once_its_conditions_are_lost_for_the_grace() {
    let tree = build(counting(100, 3));
    let mut world = World::default();
    world.conditions[0] = true;
    let mut run = started();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    // Lost at 1 ms; back at 3 ms: within the grace.
    world.conditions[0] = false;
    assert_eq!(run.tick(&tree, &mut world, ms(1)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(2)), Running);
    world.conditions[0] = true;
    assert_eq!(run.tick(&tree, &mut world, ms(3)), Running);
    // Lost at 4 ms: still lost at 7 ms fails it.
    world.conditions[0] = false;
    for t in 4..7 {
        assert_eq!(run.tick(&tree, &mut world, ms(t)), Running);
    }
    assert_eq!(run.tick(&tree, &mut world, ms(7)), Failure);
    assert_eq!(run.failed_at(), Some(NodeId(0)));

    // With no grace, at once: also on its first tick.
    let tree = build(counting(100, 0));
    let mut run = started();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Failure);
}

#[test]
fn a_counting_wait_keeps_its_count_across_a_retry() {
    // Node 0 hold, 1 sequence, 2 leaf `a`, 3 the counting wait, 4 on_hold.
    let tree = build(hold(
        1,
        Spec::Sequence(vec![leaf('a'), counting(10, 0)]),
        Spec::Success,
    ));
    let wait = NodeId(3);
    let mut world = World::default();
    world.conditions[0] = true;
    let mut run = started();
    for t in 0..=4 {
        assert_eq!(run.tick(&tree, &mut world, ms(t)), Running);
    }
    assert_eq!(run.waited(wait), BusDuration::from_millis(4));
    world.conditions[0] = false;
    assert_eq!(run.tick(&tree, &mut world, ms(5)), Running);
    assert_eq!(run.held(&tree).unwrap().failed_at, Some(wait));
    assert_eq!(run.waited(wait), BusDuration::from_millis(4), "kept");

    // Retried a minute later: the time held does not count, and the step
    // runs for the 6 ms that were left.
    world.conditions[0] = true;
    assert_eq!(run.retry(&tree), Ok(()));
    let mut t = 60_000;
    while run.tick(&tree, &mut world, ms(t)) == Running {
        t += 1;
    }
    assert_eq!(run.result(), Some(Success));
    assert_eq!(t, 60_006);
    assert_eq!(world.ticked('a'), 2, "what comes before it ran again");
}

#[test]
fn a_plain_wait_starts_again_on_a_retry() {
    let tree = build(hold(
        1,
        Spec::Sequence(vec![
            Spec::Wait(BusDuration::from_millis(5).into()),
            leaf('a'),
        ]),
        Spec::Success,
    ));
    let mut world = World::default();
    world.script('a', 0, Failure);
    let mut run = started();
    let mut t = 0;
    while run.held(&tree).is_none() {
        run.tick(&tree, &mut world, ms(t));
        t += 1;
    }
    world.script('a', 0, Success);
    assert_eq!(run.retry(&tree), Ok(()));
    assert_eq!(run.tick(&tree, &mut world, ms(100)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(104)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(105)), Success);
}

#[test]
fn each_step_counts_from_zero() {
    let tree = build(Spec::Steps(Box::new(hold(
        1,
        Spec::WaitWhile {
            time: Time::Param(vc_bt::ParamId(0)),
            conditions: vec![0],
            grace: BusDuration::ZERO,
        },
        Spec::Success,
    ))));
    let mut world = World {
        steps: Some(2),
        ..World::default()
    };
    world.times[0] = Some(BusDuration::from_millis(3));
    world.conditions[0] = true;
    let mut run = started();
    let mut t = 0;
    while run.tick(&tree, &mut world, ms(t)) == Running {
        t += 1;
    }
    // Two steps of 3 ms, the second starting on the tick after the first.
    assert_eq!((run.result(), t), (Some(Success), 7));

    // A step whose wait failed is left with its count when the next step
    // could not begin; a new run clears it.
    world.conditions[0] = false;
    run.start();
    assert_eq!(run.tick(&tree, &mut world, ms(100)), Running);
    assert_eq!(run.waited(NodeId(2)), BusDuration::ZERO);
}

#[test]
fn a_counting_wait_whose_time_cannot_be_read_fails() {
    let tree = build(Spec::WaitWhile {
        time: Time::Param(vc_bt::ParamId(1)),
        conditions: vec![0],
        grace: BusDuration::from_millis(10),
    });
    let mut world = World::default();
    world.conditions[0] = true;
    let mut run = started();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Failure);
}
