//! Tests against the bench described by `tools/bench/bus.toml`. Ignored by
//! default; run on the target with the bench loopback wiring in place:
//!
//! ```text
//! cargo test -p vc-ethercat --features igh -- --ignored --test-threads 1
//! ```

#![cfg(feature = "igh")]

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{BusState, SlaveState};
use vc_config::{BENCH_CONFIG, Catalogue, Direction, ResolvedBus, resolve};
use vc_ethercat::IghBackend;
use vc_io::IoBackend;

const CYCLE: Duration = Duration::from_millis(10);

struct Rig {
    bus: ResolvedBus,
    igh: IghBackend,
    image: Vec<i32>,
}

impl Rig {
    fn open() -> Self {
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).expect("bench file");
        let igh = IghBackend::open(0, &bus, &catalogue).expect("open the bus");
        let image = bus.signals.iter().map(|s| s.safe).collect();
        Self { bus, igh, image }
    }

    fn id(&self, name: &str) -> usize {
        self.bus.signal(name).expect("signal on the bench")
    }

    fn set(&mut self, name: &str, raw: i32) {
        let id = self.id(name);
        assert_eq!(self.bus.signals[id].direction, Direction::Output);
        self.image[id] = raw;
    }

    fn get(&self, name: &str) -> i32 {
        self.image[self.id(name)]
    }

    fn cycle(&mut self) {
        self.igh.receive();
        self.igh.read_inputs(&mut self.image);
        self.igh.write_outputs(&self.image);
        self.igh.send();
        sleep(CYCLE);
    }

    /// Run cycles until `done` holds, or panic after `limit`.
    fn run_until(&mut self, limit: Duration, what: &str, done: impl Fn(&Self) -> bool) {
        let give_up = Instant::now() + limit;
        loop {
            self.cycle();
            if done(self) {
                return;
            }
            assert!(
                Instant::now() < give_up,
                "{what}: gave up; bus {:?}",
                self.igh.bus_state()
            );
        }
    }

    fn slaves(&self) -> Vec<SlaveState> {
        let mut states = vec![SlaveState::default(); self.bus.slaves.len()];
        self.igh.slave_states(&mut states);
        states
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        for (slot, signal) in self.image.iter_mut().zip(&self.bus.signals) {
            if signal.direction == Direction::Output {
                *slot = signal.safe;
            }
        }
        for _ in 0..3 {
            self.cycle();
        }
    }
}

#[test]
#[ignore = "needs the bench hardware"]
fn every_slave_reaches_op_and_the_loopbacks_follow() {
    let mut rig = Rig::open();
    rig.run_until(Duration::from_secs(10), "reach OP", |r| {
        r.igh.bus_state().is_operational() && r.slaves().iter().all(|s| s.operational)
    });
    let state = rig.igh.bus_state();
    assert_eq!(usize::from(state.slaves_responding), rig.bus.slaves.len());
    assert_eq!(state.al_states, BusState::AL_OP);

    // EL2008 output 1 to EL1008 input 1.
    for _ in 0..3 {
        rig.set("do.ch1", 1);
        rig.run_until(Duration::from_millis(500), "di.ch1 on", |r| {
            r.get("di.ch1") == 1
        });
        rig.set("do.ch1", 0);
        rig.run_until(Duration::from_millis(500), "di.ch1 off", |r| {
            r.get("di.ch1") == 0
        });
    }

    // Relays 1-4 to EL1008 inputs 5-8.
    for n in 1..=4 {
        let (relay, input) = (format!("relay.ch{n}"), format!("di.ch{}", n + 4));
        rig.set(&relay, 1);
        rig.run_until(Duration::from_secs(1), &format!("{input} on"), |r| {
            r.get(&input) == 1
        });
        rig.set(&relay, 0);
        rig.run_until(Duration::from_secs(1), &format!("{input} off"), |r| {
            r.get(&input) == 0
        });
    }

    // EL4002 to EL3062: both 0-10 V over 0-32767, so the raw values agree
    // to within the 12-bit input's resolution and the analog error.
    for (n, raw) in [(1, 16384), (2, 8192), (1, 0)] {
        let (out, input) = (format!("ao.ch{n}.value"), format!("ai.ch{n}.value"));
        rig.set(&out, raw);
        rig.run_until(
            Duration::from_secs(1),
            &format!("{input} near {raw}"),
            |r| (r.get(&input) - raw).abs() < 200,
        );
        assert_eq!(rig.get(&format!("ai.ch{n}.error")), 0);
    }
    assert!(rig.igh.bus_state().is_operational());
}
