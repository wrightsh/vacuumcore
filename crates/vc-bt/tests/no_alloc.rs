//! A tick does not touch the heap, with every node kind in the tree, and
//! neither does a halt.

mod common;

use assert_no_alloc::{AllocDisabler, assert_no_alloc, violation_count};
use common::{World, build, leaf, ms};
use vc_bt::{Run, Spec, Status};
use vc_device::BusDuration;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn ticking_and_halting_do_not_allocate() {
    // Every kind: repeat, sequence, selector, parallel, invert, success,
    // failure, wait, check, wait_until, and leaves that run for a while.
    let tree = build(Spec::Repeat {
        times: None,
        child: Box::new(Spec::Sequence(vec![
            Spec::Selector(vec![Spec::Failure, Spec::Check(vec![0]), Spec::Success]),
            Spec::Parallel(vec![
                leaf('a'),
                Spec::Invert(Box::new(Spec::Invert(Box::new(leaf('b'))))),
                Spec::Wait(BusDuration::from_millis(3)),
            ]),
            Spec::WaitUntil {
                conditions: vec![1, 2],
                timeout: Some(BusDuration::from_millis(50)),
            },
            leaf('c'),
        ])),
    });
    let mut world = World::default();
    world.script('a', 2, Status::Success);
    world.script('b', 4, Status::Success);
    world.script('c', 1, Status::Success);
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
