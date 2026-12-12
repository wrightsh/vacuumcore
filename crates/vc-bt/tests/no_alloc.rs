//! A tick does not touch the heap, with every node kind in the tree, and
//! neither does a halt.

mod common;

use assert_no_alloc::{AllocDisabler, assert_no_alloc, violation_count};
use common::{World, build, leaf, ms};
use vc_bt::{Caught, ParamId, Run, Spec, Status, Time};
use vc_device::BusDuration;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn ticking_and_halting_do_not_allocate() {
    // Every kind: repeat, sequence, selector, parallel, invert, steps,
    // success, failure, wait (fixed and a parameter), check, wait_until,
    // and leaves that run for a while.
    let tree = build(Spec::Repeat {
        times: None,
        child: Box::new(Spec::Sequence(vec![
            Spec::Selector(vec![Spec::Failure, Spec::Check(vec![0]), Spec::Success]),
            Spec::Parallel(vec![
                leaf('a'),
                Spec::Invert(Box::new(Spec::Invert(Box::new(leaf('b'))))),
                Spec::Wait(BusDuration::from_millis(3).into()),
            ]),
            Spec::WaitUntil {
                conditions: vec![1, 2],
                timeout: Some(BusDuration::from_millis(50).into()),
            },
            Spec::Steps(Box::new(Spec::Sequence(vec![
                leaf('c'),
                Spec::Wait(Time::Param(ParamId(0))),
            ]))),
        ])),
    });
    let mut world = World::default();
    world.script('a', 2, Status::Success);
    world.script('b', 4, Status::Success);
    world.script('c', 3, Status::Success);
    world.steps = Some(3);
    world.times[0] = Some(BusDuration::from_millis(2));
    // The run is made before the loop, as the cyclic task will make it.
    let mut run = Box::new(Run::new());

    let before = violation_count();
    let mut finished = 0;
    for t in 0..2_000u64 {
        // The conditions come and go, so every branch is taken.
        world.conditions[0] = t % 3 == 0;
        world.conditions[1] = t % 5 != 0;
        world.conditions[2] = t % 7 != 0;
        assert_no_alloc(|| {
            if !run.is_running() {
                run.start();
            }
            let status = run.tick(&tree, &mut world, ms(t));
            assert_eq!(status, Status::Running, "a repeat without end");
            if t % 97 == 96 {
                run.halt(&tree, &mut world);
                finished += 1;
            }
        });
    }
    assert_eq!(violation_count(), before, "a tick or a halt allocated");
    assert!(finished > 10);
    assert!(world.ticked('c') > 50, "the tree ran to its last leaf");
    assert!(world.halted('a') + world.halted('b') + world.halted('c') > 0);

    // The check itself works: an allocation inside the region is counted.
    assert_no_alloc(|| drop(std::hint::black_box(Box::new(1u8))));
    assert!(violation_count() > before);
}

/// The same for abort, hold, and retry (Goal 11 step 11.5): `all`, a
/// `hold` catching failures and the caller's faults, retries, and a
/// counting `wait` that loses its conditions and keeps its count.
#[test]
fn holding_and_retrying_do_not_allocate() {
    let tree = build(Spec::Repeat {
        times: None,
        child: Box::new(Spec::Steps(Box::new(Spec::Hold {
            max_retries: 3,
            child: Box::new(Spec::Sequence(vec![
                leaf('a'),
                Spec::WaitWhile {
                    time: Time::Param(ParamId(0)),
                    conditions: vec![0],
                    grace: BusDuration::from_millis(2),
                },
            ])),
            on_hold: Box::new(Spec::All(vec![leaf('b'), leaf('c')])),
        }))),
    });
    let mut world = World::default();
    world.script('a', 2, Status::Success);
    world.script('b', 1, Status::Success);
    world.script('c', 2, Status::Success);
    world.steps = Some(4);
    world.times[0] = Some(BusDuration::from_millis(5));
    let mut run = Box::new(Run::new());

    let before = violation_count();
    let (mut caught, mut retried, mut ended) = (0, 0, 0);
    for t in 0..5_000u64 {
        world.conditions[0] = t % 23 > 3;
        assert_no_alloc(|| {
            if !run.is_running() {
                run.start();
                ended += 1;
            }
            if t % 41 == 40 && matches!(run.catch(&tree, &mut world), Caught::Holding(_)) {
                caught += 1;
            }
            if run.held(&tree).is_some_and(|h| h.waiting) && t % 5 == 0 {
                // Out of retries: the caller ends the run.
                match run.retry(&tree) {
                    Ok(()) => retried += 1,
                    Err(_) => run.halt(&tree, &mut world),
                }
            }
            let _ = run.waited(vc_bt::NodeId(4));
            run.tick(&tree, &mut world, ms(t));
        });
    }
    assert_eq!(
        violation_count(),
        before,
        "a hold, a catch, or a retry allocated"
    );
    assert!(caught > 10, "{caught}");
    assert!(retried > 50, "{retried}");
    assert!(ended > 1, "runs ended and started again: {ended}");
    assert!(world.halted('a') > 0);
}
