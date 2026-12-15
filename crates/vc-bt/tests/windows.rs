//! Windows (Goal 13 step 13.4, D143): a `wait` names a window, which the
//! run hands to its caller while that wait runs, and nothing else can.

mod common;

use common::{World, build, leaf, ms};
use vc_bt::{BuildError, MAX_WINDOWS, NodeId, Problem, Run, Spec, Tree};
use vc_device::BusDuration;

fn wait(ms: u64) -> common::S {
    Spec::Wait(BusDuration::from_millis(ms).into())
}

fn window(window: u8, wait: common::S) -> common::S {
    Spec::Window {
        window,
        wait: Box::new(wait),
    }
}

#[test]
fn a_run_says_which_window_runs() {
    let tree = build(Spec::Sequence(vec![
        wait(2),
        window(1, wait(3)),
        window(
            2,
            Spec::WaitWhile {
                time: BusDuration::from_millis(2).into(),
                conditions: vec![0],
                grace: BusDuration::from_millis(5),
            },
        ),
    ]));
    // The window adds no node: the waits are nodes 1 to 3.
    assert_eq!(tree.len(), 4);
    assert_eq!(
        (0..4).map(|n| tree.window(NodeId(n))).collect::<Vec<_>>(),
        [0, 0, 1, 2]
    );
    let mut world = World::default();
    world.conditions[0] = true;
    let mut run = Run::new();
    assert_eq!(run.window(&tree), 0);
    run.start();
    let mut seen = Vec::new();
    for t in 0..12 {
        run.tick(&tree, &mut world, ms(t));
        seen.push(run.window(&tree));
    }
    assert_eq!(seen, [0, 0, 1, 1, 1, 2, 2, 0, 0, 0, 0, 0]);
}

#[test]
fn a_counting_wait_keeps_its_window_while_it_waits_out_its_grace() {
    let tree = build(window(
        3,
        Spec::WaitWhile {
            time: BusDuration::from_millis(10).into(),
            conditions: vec![0],
            grace: BusDuration::from_millis(5),
        },
    ));
    let mut world = World::default();
    world.conditions[0] = false;
    let mut run = Run::new();
    run.start();
    for t in 0..3 {
        run.tick(&tree, &mut world, ms(t));
        assert_eq!(run.window(&tree), 3, "{t}");
    }
}

#[test]
fn only_a_wait_names_a_window_and_numbers_stop_at_fifteen() {
    let refused = |spec| match Tree::build(spec) {
        Err(BuildError { problem, .. }) => problem,
        Ok(_) => panic!("built"),
    };
    assert_eq!(refused(window(1, leaf('a'))), Problem::WindowNotWait);
    assert_eq!(
        refused(window(1, window(2, wait(1)))),
        Problem::WindowNotWait
    );
    assert_eq!(
        refused(window(MAX_WINDOWS + 1, wait(1))),
        Problem::BadWindow
    );
    assert!(Tree::build(window(MAX_WINDOWS, wait(1))).is_ok());
}
