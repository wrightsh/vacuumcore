//! The engine with no bus (Goal 7 step 7.2): what each node kind returns,
//! what is and is not run again, halting, and the limits.

mod common;

use common::{World, build, leaf, ms};
use vc_bt::{
    BuildError, MAX_CONDITIONS, MAX_DEPTH, MAX_NODES, NodeId, NodeStatus, ParamId, Problem, Run,
    Spec, Status, Time, Tree,
};
use vc_device::BusDuration;

use NodeStatus as NS;
use Status::{Failure, Running, Success};

/// Start `tree` and tick it at 1 ms steps until it finishes or `max` ticks
/// have passed. Returns each tick's result.
fn run(tree: &common::T, world: &mut World, max: u64) -> (Run, Vec<Status>) {
    let mut run = Run::new();
    run.start();
    let mut results = Vec::new();
    for t in 0..max {
        let status = run.tick(tree, world, ms(t));
        results.push(status);
        if status != Running {
            break;
        }
    }
    (run, results)
}

fn statuses(run: &Run, n: usize) -> Vec<NodeStatus> {
    run.statuses()[..n].to_vec()
}

#[test]
fn success_and_failure_return_at_once() {
    let mut world = World::default();
    let (run, results) = run(&build(Spec::Success), &mut world, 5);
    assert_eq!(results, [Success]);
    assert_eq!(run.failed_at(), None);

    let (run, results) = self::run(&build(Spec::Failure), &mut world, 5);
    assert_eq!(results, [Failure]);
    assert_eq!(run.failed_at(), Some(NodeId(0)));
}

#[test]
fn a_run_never_started_fails_and_ticks_nothing() {
    let mut world = World::default();
    let tree = build(leaf('a'));
    let mut run = Run::new();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Failure);
    assert_eq!(world.ticked('a'), 0);
    assert!(!run.is_running());
    assert_eq!(run.result(), None);
}

#[test]
fn a_finished_run_is_not_ticked_again() {
    let mut world = World::default();
    let tree = build(leaf('a'));
    let (mut run, results) = run(&tree, &mut world, 5);
    assert_eq!(results, [Success]);
    assert_eq!(run.tick(&tree, &mut world, ms(9)), Success);
    assert_eq!(world.ticked('a'), 1);
    assert_eq!(run.result(), Some(Success));
}

#[test]
fn sequence_runs_in_order_and_fails_at_the_first_failure() {
    let mut world = World::default();
    let tree = build(Spec::Sequence(vec![leaf('a'), leaf('b'), leaf('c')]));
    let (run, results) = run(&tree, &mut world, 5);
    // Children that finish at once all run in the one tick.
    assert_eq!(results, [Success]);
    assert_eq!(statuses(&run, 4), [NS::Success; 4]);

    let mut world = World::default();
    world.script('b', 0, Failure);
    let (run, results) = self::run(&tree, &mut world, 5);
    assert_eq!(results, [Failure]);
    assert_eq!(world.ticked('c'), 0, "nothing after the failure runs");
    assert_eq!(
        statuses(&run, 4),
        [NS::Failure, NS::Success, NS::Failure, NS::Idle]
    );
    assert_eq!(run.failed_at(), Some(NodeId(2)));
}

#[test]
fn sequence_goes_back_to_its_running_child() {
    let mut world = World::default();
    world.script('b', 3, Success);
    let tree = build(Spec::Sequence(vec![leaf('a'), leaf('b'), leaf('c')]));
    let (_, results) = run(&tree, &mut world, 10);
    assert_eq!(results, [Running, Running, Running, Success]);
    assert_eq!(world.ticked('a'), 1, "a finished child is not run again");
    assert_eq!(world.ticked('b'), 4);
    assert_eq!(world.ticked('c'), 1);
}

#[test]
fn a_condition_is_checked_when_reached_and_not_watched() {
    let mut world = World::default();
    world.conditions[0] = true;
    world.script('a', 3, Success);
    let tree = build(Spec::Sequence(vec![Spec::Check(vec![0]), leaf('a')]));
    let mut run = Run::new();
    run.start();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    // The condition stops holding while the leaf runs: nothing happens.
    world.conditions[0] = false;
    assert_eq!(run.tick(&tree, &mut world, ms(1)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(2)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(3)), Success);
}

#[test]
fn selector_succeeds_at_the_first_success() {
    let mut world = World::default();
    world.script('a', 0, Failure);
    let tree = build(Spec::Selector(vec![leaf('a'), leaf('b'), leaf('c')]));
    let (run, results) = run(&tree, &mut world, 5);
    assert_eq!(results, [Success]);
    assert_eq!(world.ticked('c'), 0);
    assert_eq!(
        statuses(&run, 4),
        [NS::Success, NS::Failure, NS::Success, NS::Idle]
    );

    let mut world = World::default();
    for c in ['a', 'b', 'c'] {
        world.script(c, 0, Failure);
    }
    let (run, results) = self::run(&tree, &mut world, 5);
    assert_eq!(results, [Failure]);
    assert_eq!(run.failed_at(), Some(NodeId(3)), "the last one tried");
}

#[test]
fn selector_goes_back_to_its_running_child() {
    let mut world = World::default();
    world.script('a', 0, Failure);
    world.script('b', 2, Failure);
    let tree = build(Spec::Selector(vec![leaf('a'), leaf('b'), leaf('c')]));
    let (_, results) = run(&tree, &mut world, 10);
    assert_eq!(results, [Running, Running, Success]);
    assert_eq!(world.ticked('a'), 1, "a finished child is not run again");
    assert_eq!(world.ticked('b'), 3);
    assert_eq!(world.ticked('c'), 1);
}

#[test]
fn a_selector_recovers_from_a_failed_sequence() {
    // selector(sequence(a, b), c): the recovery shape of the goal document.
    let mut world = World::default();
    world.script('b', 1, Failure);
    let tree = build(Spec::Selector(vec![
        Spec::Sequence(vec![leaf('a'), leaf('b')]),
        leaf('c'),
    ]));
    let (run, results) = run(&tree, &mut world, 10);
    assert_eq!(results, [Running, Success]);
    assert_eq!(world.ticked('c'), 1);
    assert_eq!(
        statuses(&run, 5),
        [
            NS::Success,
            NS::Failure,
            NS::Success,
            NS::Failure,
            NS::Success
        ]
    );
}

#[test]
fn parallel_ticks_every_unfinished_child_and_succeeds_when_all_have() {
    let mut world = World::default();
    world.script('a', 1, Success);
    world.script('b', 3, Success);
    let tree = build(Spec::Parallel(vec![leaf('a'), leaf('b'), leaf('c')]));
    let (run, results) = run(&tree, &mut world, 10);
    assert_eq!(results, [Running, Running, Running, Success]);
    assert_eq!(world.ticked('a'), 2);
    assert_eq!(world.ticked('b'), 4);
    assert_eq!(world.ticked('c'), 1, "a finished child is not run again");
    assert_eq!(statuses(&run, 4), [NS::Success; 4]);
}

#[test]
fn parallel_fails_when_one_fails_and_halts_the_rest() {
    let mut world = World::default();
    world.script('a', 5, Success);
    world.script('b', 2, Failure);
    world.script('c', 5, Success);
    let tree = build(Spec::Parallel(vec![leaf('a'), leaf('b'), leaf('c')]));
    let (run, results) = run(&tree, &mut world, 10);
    assert_eq!(results, [Running, Running, Failure]);
    assert_eq!(world.halted('a'), 1);
    assert_eq!(world.halted('b'), 0, "the one that failed is not halted");
    assert_eq!(world.halted('c'), 1);
    // `c` comes after `b`, so it was not ticked in the tick `b` failed.
    assert_eq!(world.ticked('a'), 3);
    assert_eq!(world.ticked('c'), 2);
    assert_eq!(
        statuses(&run, 4),
        [NS::Failure, NS::Idle, NS::Failure, NS::Idle]
    );
    assert_eq!(run.failed_at(), Some(NodeId(2)));
}

#[test]
fn repeat_counts_its_rounds() {
    let mut world = World::default();
    let tree = build(Spec::Repeat {
        times: Some(3),
        child: Box::new(leaf('a')),
    });
    let (_, results) = run(&tree, &mut world, 10);
    // One round a tick, so a tick's work is bounded.
    assert_eq!(results, [Running, Running, Success]);
    assert_eq!(world.ticked('a'), 3);
    // Each round enters the leaf afresh.
    assert_eq!(world.last[0].map(|at| at.ticks), Some(0));
}

#[test]
fn repeat_fails_when_its_child_fails() {
    let mut world = World::default();
    world.script('a', 1, Failure);
    let tree = build(Spec::Repeat {
        times: None,
        child: Box::new(leaf('a')),
    });
    let (run, results) = run(&tree, &mut world, 10);
    assert_eq!(results, [Running, Failure]);
    assert_eq!(run.failed_at(), Some(NodeId(1)));
}

#[test]
fn repeat_forever_goes_on_and_each_round_starts_afresh() {
    let mut world = World::default();
    let tree = build(Spec::Repeat {
        times: None,
        child: Box::new(Spec::Sequence(vec![
            leaf('a'),
            Spec::Wait(BusDuration::from_millis(2).into()),
        ])),
    });
    let (run, results) = run(&tree, &mut world, 30);
    assert_eq!(results.len(), 30);
    assert!(results.iter().all(|s| *s == Running));
    // A round is three ticks: the wait is entered at t, done at t + 2.
    assert_eq!(world.ticked('a'), 10);
    assert!(run.is_running());
}

#[test]
fn invert_swaps_success_and_failure() {
    let mut world = World::default();
    world.script('a', 2, Success);
    let tree = build(Spec::Invert(Box::new(leaf('a'))));
    let (run, results) = run(&tree, &mut world, 10);
    assert_eq!(results, [Running, Running, Failure]);
    assert_eq!(run.failed_at(), Some(NodeId(0)), "the invert itself");
    assert_eq!(statuses(&run, 2), [NS::Failure, NS::Success]);

    world.script('a', 0, Failure);
    let (run, results) = self::run(&tree, &mut world, 10);
    assert_eq!(results, [Success]);
    assert_eq!(statuses(&run, 2), [NS::Success, NS::Failure]);
}

#[test]
fn wait_runs_for_its_time_in_bus_time() {
    let mut world = World::default();
    let tree = build(Spec::Sequence(vec![
        leaf('a'),
        Spec::Wait(BusDuration::from_millis(5).into()),
    ]));
    let mut run = Run::new();
    run.start();
    // Entered at 100 ms, whatever the time was before.
    assert_eq!(run.tick(&tree, &mut world, ms(100)), Running);
    assert_eq!(run.started(NodeId(2)), ms(100));
    assert_eq!(run.tick(&tree, &mut world, ms(104)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(105)), Success);
}

#[test]
fn check_needs_every_condition_now() {
    let mut world = World::default();
    let tree = build(Spec::Check(vec![0, 1]));
    world.conditions[0] = true;
    let (run, results) = run(&tree, &mut world, 5);
    assert_eq!(results, [Failure]);
    assert_eq!(run.failed_at(), Some(NodeId(0)));
    world.conditions[1] = true;
    let (_, results) = self::run(&tree, &mut world, 5);
    assert_eq!(results, [Success]);
}

#[test]
fn wait_until_waits_for_every_condition() {
    let mut world = World::default();
    let tree = build(Spec::WaitUntil {
        conditions: vec![0, 1],
        timeout: None,
    });
    let mut run = Run::new();
    run.start();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    world.conditions[0] = true;
    assert_eq!(run.tick(&tree, &mut world, ms(1)), Running);
    // No timeout: it waits as long as it takes.
    assert_eq!(run.tick(&tree, &mut world, ms(1_000_000)), Running);
    world.conditions[1] = true;
    assert_eq!(run.tick(&tree, &mut world, ms(1_000_001)), Success);
}

#[test]
fn wait_until_fails_after_its_timeout() {
    let mut world = World::default();
    let tree = build(Spec::WaitUntil {
        conditions: vec![0],
        timeout: Some(BusDuration::from_millis(60).into()),
    });
    let mut run = Run::new();
    run.start();
    assert_eq!(run.tick(&tree, &mut world, ms(10)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(69)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(70)), Failure);
    assert_eq!(run.failed_at(), Some(NodeId(0)));

    // A condition that holds on the tick the timeout passes still wins.
    run.start();
    assert_eq!(run.tick(&tree, &mut world, ms(100)), Running);
    world.conditions[0] = true;
    assert_eq!(run.tick(&tree, &mut world, ms(160)), Success);
}

#[test]
fn a_leaf_is_told_its_ticks_and_when_it_started() {
    let mut world = World::default();
    world.script('b', 2, Success);
    let tree = build(Spec::Sequence(vec![leaf('a'), leaf('b')]));
    let mut run = Run::new();
    run.start();
    run.tick(&tree, &mut world, ms(7));
    let first = world.last[1].expect("b was ticked");
    assert!(first.is_first());
    assert_eq!((first.started, first.now), (ms(7), ms(7)));
    run.tick(&tree, &mut world, ms(8));
    run.tick(&tree, &mut world, ms(9));
    let last = world.last[1].expect("b was ticked");
    assert_eq!((last.ticks, last.started, last.now), (2, ms(7), ms(9)));
}

#[test]
fn halt_reaches_every_running_leaf_and_no_other() {
    // sequence(a, parallel(b, sequence(c, d), e), f)
    let mut world = World::default();
    world.script('b', 9, Success);
    world.script('c', 0, Success);
    world.script('d', 9, Success);
    world.script('e', 1, Success);
    let tree = build(Spec::Sequence(vec![
        leaf('a'),
        Spec::Parallel(vec![
            leaf('b'),
            Spec::Sequence(vec![leaf('c'), leaf('d')]),
            leaf('e'),
        ]),
        leaf('f'),
    ]));
    let mut run = Run::new();
    run.start();
    assert_eq!(run.tick(&tree, &mut world, ms(0)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(1)), Running);
    run.halt(&tree, &mut world);

    assert_eq!(world.halts[..6], [0, 1, 0, 1, 0, 0], "b and d were running");
    assert!(!run.is_running());
    assert_eq!(run.result(), None);
    // Running nodes go back to Idle; finished ones keep their status.
    assert_eq!(
        statuses(&run, 8),
        [
            NS::Idle,    // sequence
            NS::Success, // a
            NS::Idle,    // parallel
            NS::Idle,    // b
            NS::Idle,    // sequence
            NS::Success, // c
            NS::Idle,    // d
            NS::Success, // e
        ]
    );
    // Halted is halted: a second halt and a tick do nothing.
    run.halt(&tree, &mut world);
    assert_eq!(run.tick(&tree, &mut world, ms(2)), Failure);
    assert_eq!(world.halts[..6], [0, 1, 0, 1, 0, 0]);
    assert_eq!(world.ticked('f'), 0);
}

#[test]
fn start_clears_the_last_run() {
    let mut world = World::default();
    world.script('b', 0, Failure);
    let tree = build(Spec::Sequence(vec![leaf('a'), leaf('b')]));
    let (mut run, _) = run(&tree, &mut world, 5);
    // The failure stays readable until the next start.
    assert_eq!(statuses(&run, 3), [NS::Failure, NS::Success, NS::Failure]);
    run.start();
    assert_eq!(statuses(&run, 3), [NS::Idle; 3]);
    assert_eq!(run.failed_at(), None);
    assert!(run.is_running());
}

#[test]
fn children_and_conditions_can_be_read_back() {
    let tree = build(Spec::Sequence(vec![
        Spec::Selector(vec![leaf('a'), leaf('b')]),
        Spec::Check(vec![3, 4]),
        Spec::WaitUntil {
            conditions: vec![5],
            timeout: None,
        },
    ]));
    assert_eq!(tree.len(), 6);
    let ids = |id| tree.children(NodeId(id)).map(|c| c.0).collect::<Vec<_>>();
    assert_eq!(ids(0), [1, 4, 5]);
    assert_eq!(ids(1), [2, 3]);
    assert_eq!(ids(2), [] as [u16; 0]);
    assert_eq!(tree.conditions(NodeId(4)), [3, 4]);
    assert_eq!(tree.conditions(NodeId(5)), [5]);
    assert_eq!(tree.conditions(NodeId(0)), [] as [usize; 0]);
}

// The limits and the child counts.

fn problem(spec: common::S) -> (Problem, Vec<usize>) {
    let BuildError { problem, path, .. } = Tree::build(spec).expect_err("the tree is refused");
    (problem, path)
}

/// A chain of inverts `depth` levels deep, a leaf at the bottom.
fn chain(depth: usize) -> common::S {
    (1..depth).fold(leaf('a'), |child, _| Spec::Invert(Box::new(child)))
}

#[test]
fn the_node_limit() {
    let wide = |children: usize| Spec::Sequence(vec![leaf('a'); children]);
    assert_eq!(build(wide(MAX_NODES - 1)).len(), MAX_NODES);
    assert_eq!(
        problem(wide(MAX_NODES)),
        (Problem::TooManyNodes, vec![MAX_NODES - 1])
    );
}

#[test]
fn the_depth_limit() {
    assert_eq!(build(chain(MAX_DEPTH)).len(), MAX_DEPTH);
    assert_eq!(
        problem(chain(MAX_DEPTH + 1)),
        (Problem::TooDeep, vec![0; MAX_DEPTH])
    );
}

#[test]
fn the_condition_limit() {
    build(Spec::Check(vec![0; MAX_CONDITIONS]));
    assert_eq!(
        problem(Spec::Check(vec![0; MAX_CONDITIONS + 1])),
        (Problem::TooManyConditions, vec![])
    );
    let wait = |conditions| Spec::WaitUntil {
        conditions,
        timeout: None,
    };
    assert_eq!(
        problem(wait(vec![0; MAX_CONDITIONS + 1])),
        (Problem::TooManyConditions, vec![])
    );
    assert_eq!(
        problem(Spec::Check(vec![])),
        (Problem::NoConditions, vec![])
    );
    assert_eq!(problem(wait(vec![])), (Problem::NoConditions, vec![]));
}

#[test]
fn child_counts_are_checked_with_the_path_to_the_node() {
    let inside = |bad| Spec::Sequence(vec![leaf('a'), Spec::Selector(vec![leaf('b'), bad])]);
    assert_eq!(
        problem(inside(Spec::Sequence(vec![]))),
        (Problem::NoChildren, vec![1, 1])
    );
    assert_eq!(
        problem(inside(Spec::Selector(vec![]))),
        (Problem::NoChildren, vec![1, 1])
    );
    assert_eq!(
        problem(inside(Spec::Parallel(vec![leaf('c')]))),
        (Problem::OneChild, vec![1, 1])
    );
    let zero = Spec::Repeat {
        times: Some(0),
        child: Box::new(leaf('c')),
    };
    assert_eq!(problem(inside(zero)), (Problem::ZeroTimes, vec![1, 1]));

    let error = Tree::build(inside(Spec::Sequence(vec![]))).expect_err("refused");
    assert_eq!(
        error.to_string(),
        "needs at least one child (at root.children[1].children[1])"
    );
}

#[test]
fn the_deepest_and_widest_trees_run() {
    let mut world = World::default();
    let (_, results) = run(&build(chain(MAX_DEPTH)), &mut world, 5);
    // Fifteen inverts over a success.
    assert_eq!(results, [Failure]);

    let mut world = World::default();
    let wide = build(Spec::Parallel(vec![leaf('a'); MAX_NODES - 1]));
    let (run, results) = self::run(&wide, &mut world, 5);
    assert_eq!(results, [Success]);
    assert_eq!(world.ticked('a'), MAX_NODES as u32 - 1);
    assert!(run.statuses().iter().all(|s| *s == NS::Success));
}

// Recipes (Goal 9, D98): `steps`, and times that are parameters.

#[test]
fn steps_runs_its_child_once_per_step_one_step_a_tick() {
    let mut world = World {
        steps: Some(3),
        ..World::default()
    };
    let tree = build(Spec::Steps(Box::new(leaf('a'))));
    let (run, results) = run(&tree, &mut world, 10);
    // Each step finishes at once, and the next starts on the next tick.
    assert_eq!(results, [Running, Running, Success]);
    assert_eq!(world.ticked('a'), 3);
    assert_eq!(&world.seen[..world.seen_len], [0, 1, 2]);
    assert_eq!(statuses(&run, 2), [NS::Success, NS::Success]);
}

#[test]
fn steps_tells_the_step_on_every_tick_of_a_long_step() {
    let mut world = World {
        steps: Some(2),
        ..World::default()
    };
    world.script('a', 2, Success);
    let tree = build(Spec::Steps(Box::new(leaf('a'))));
    let (_, results) = run(&tree, &mut world, 20);
    assert_eq!(results.last(), Some(&Success));
    assert_eq!(&world.seen[..world.seen_len], [0, 0, 0, 1, 1, 1]);
    // Told once per step, when it begins, not on every tick.
    assert_eq!(world.step_calls, 2);
}

#[test]
fn steps_fails_with_its_child_and_with_no_steps() {
    let mut world = World {
        steps: Some(3),
        ..World::default()
    };
    world.script('a', 0, Failure);
    let tree = build(Spec::Steps(Box::new(leaf('a'))));
    let (run, results) = run(&tree, &mut world, 10);
    assert_eq!(results, [Failure]);
    assert_eq!(
        run.failed_at(),
        Some(NodeId(1)),
        "the child, not the steps node"
    );
    assert_eq!(world.ticked('a'), 1);

    // No recipe, or one with no steps: the node fails and runs nothing.
    for steps in [None, Some(0)] {
        let mut world = World {
            steps,
            ..World::default()
        };
        let (run, results) = self::run(&tree, &mut world, 10);
        assert_eq!(results, [Failure]);
        assert_eq!(run.failed_at(), Some(NodeId(0)));
        assert_eq!(world.ticked('a'), 0);
    }
}

#[test]
fn steps_entered_again_starts_from_the_first_step() {
    let mut world = World {
        steps: Some(2),
        ..World::default()
    };
    let tree = build(Spec::Repeat {
        times: Some(2),
        child: Box::new(Spec::Steps(Box::new(leaf('a')))),
    });
    let (_, results) = run(&tree, &mut world, 20);
    assert_eq!(results.last(), Some(&Success));
    assert_eq!(&world.seen[..world.seen_len], [0, 1, 0, 1]);
}

#[test]
fn a_wait_and_a_timeout_can_be_parameters() {
    let mut world = World::default();
    world.times[2] = Some(BusDuration::from_millis(5));
    let tree = build(Spec::Wait(Time::Param(ParamId(2))));
    let mut run = Run::new();
    run.start();
    assert_eq!(run.tick(&tree, &mut world, ms(100)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(104)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(105)), Success);

    let tree = build(Spec::WaitUntil {
        conditions: vec![0],
        timeout: Some(Time::Param(ParamId(2))),
    });
    run.start();
    assert_eq!(run.tick(&tree, &mut world, ms(10)), Running);
    assert_eq!(run.tick(&tree, &mut world, ms(15)), Failure);
}

#[test]
fn a_time_that_cannot_be_read_fails_the_node_at_once() {
    let mut world = World::default();
    world.conditions[0] = true;
    for tree in [
        build(Spec::Wait(Time::Param(ParamId(1)))),
        // Even with its conditions met: the node cannot be trusted.
        build(Spec::WaitUntil {
            conditions: vec![0],
            timeout: Some(Time::Param(ParamId(1))),
        }),
    ] {
        let (run, results) = run(&tree, &mut world, 5);
        assert_eq!(results, [Failure]);
        assert_eq!(run.failed_at(), Some(NodeId(0)));
    }
}
