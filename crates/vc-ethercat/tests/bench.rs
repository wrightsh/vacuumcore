//! Tests against the Goal 1 bench. Ignored by default; run on the target
//! with EL2008 output 1 looped back to EL1008 input 1:
//!
//! ```text
//! cargo test -p vc-ethercat --features igh -- --ignored --test-threads 1
//! ```

#![cfg(feature = "igh")]

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_ethercat::IghBackend;
use vc_io::goal1::IoBackend;

const CYCLE: Duration = Duration::from_millis(10);

/// One cycle; returns the inputs.
fn cycle(bus: &mut IghBackend, outputs: u8) -> u8 {
    bus.receive();
    let inputs = bus.inputs();
    bus.set_outputs(outputs);
    bus.send();
    sleep(CYCLE);
    inputs
}

/// Run cycles until `done` holds, or panic after `limit`.
fn run_until(
    bus: &mut IghBackend,
    outputs: u8,
    limit: Duration,
    what: &str,
    done: impl Fn(&IghBackend, u8) -> bool,
) {
    let give_up = Instant::now() + limit;
    loop {
        let inputs = cycle(bus, outputs);
        if done(bus, inputs) {
            return;
        }
        assert!(
            Instant::now() < give_up,
            "{what}: gave up; bus {:?}, inputs {inputs:#010b}",
            bus.bus_state()
        );
    }
}

#[test]
#[ignore = "needs the bench hardware"]
fn reaches_op_and_loopback_follows_output_1() {
    let mut bus = IghBackend::open(0).expect("open the bus");
    let layout = bus.layout().clone();
    assert!(layout.unknown.is_empty(), "unexpected slaves: {layout:?}");

    run_until(&mut bus, 0, Duration::from_secs(5), "reach OP", |b, _| {
        b.bus_state().is_operational()
    });
    let state = bus.bus_state();
    assert_eq!(state.slaves_responding, 3);

    for _ in 0..3 {
        run_until(
            &mut bus,
            0b1,
            Duration::from_millis(500),
            "input 1 on",
            |_, i| i & 1 != 0,
        );
        run_until(
            &mut bus,
            0,
            Duration::from_millis(500),
            "input 1 off",
            |_, i| i & 1 == 0,
        );
    }
    assert!(bus.bus_state().is_operational());
}
