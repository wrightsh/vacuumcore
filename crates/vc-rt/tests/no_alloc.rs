//! The cyclic path does not touch the heap: a full exchange through the
//! link, with commands, on the bench bus.

use assert_no_alloc::{AllocDisabler, assert_no_alloc, violation_count};
use vc_api::{Command, CycleStats, OutputMode, local};
use vc_config::{BENCH_CONFIG, Catalogue, resolve};
use vc_io::{SimBackend, describe};
use vc_rt::CyclicTask;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn a_cycle_does_not_allocate() {
    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).unwrap();
    let (mut client, mut core) = local::link(describe(&bus), 64);
    let mut task = CyclicTask::new(SimBackend::new(&bus, true), &bus, 100.0);
    let digital = client.description().signal("relay.ch1").unwrap();
    let analog = client.description().signal("ao.ch1.value").unwrap();

    let before = violation_count();
    for cycle in 0..500u32 {
        // The client side is allowed to allocate; it is not in the loop.
        let commands = [
            Command::SetDigital {
                signal: digital,
                mode: OutputMode::Toggle {
                    half_period_cycles: cycle % 7,
                },
            },
            Command::SetAnalog {
                signal: analog,
                value: cycle as f32 / 50.0,
            },
            Command::AllOff,
        ];
        client.send(commands[cycle as usize % 3]).unwrap();

        assert_no_alloc(|| {
            core.exchange(|commands, snapshot| {
                if cycle == 499 {
                    task.shutdown_step(CycleStats::default(), snapshot);
                } else {
                    task.step(commands, CycleStats::default(), snapshot);
                }
            });
        });
        assert_eq!(client.latest().cycle, u64::from(cycle));
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");

    // The check itself works: an allocation inside the region is counted.
    assert_no_alloc(|| drop(std::hint::black_box(Box::new(1u8))));
    assert!(violation_count() > before);
}
