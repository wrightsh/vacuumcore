//! A pressure gauge on the real bus (Goal 4 step 4.7). Ignored by default;
//! run on the target with the `ao.ch2` to `ai.ch2` loopback wire in place:
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_gauge \
//!     -- --ignored --test-threads 1 --nocapture
//! ```
//!
//! There is no real gauge: `ao.ch2` plays its output voltage.

#![cfg(feature = "igh")]
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{Command, CycleStats, DeviceStatus, SignalId, Snapshot};
use vc_config::{BENCH_CONFIG, BENCH_GAUGE_DEVICES, Catalogue, resolve, resolve_devices};
use vc_device::{GaugeState, GaugeStatus};
use vc_ethercat::IghBackend;
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;

const CYCLE: Duration = Duration::from_millis(10);
/// Cycles for the analog loopback and the terminal's filter to settle.
const SETTLE_CYCLES: u32 = 30;

struct Rig {
    task: CyclicTask<IghBackend>,
    snap: Snapshot,
    out: SignalId,
    next: Instant,
}

impl Rig {
    fn open() -> Self {
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).expect("bench file");
        let devices = resolve_devices("gauge", BENCH_GAUGE_DEVICES, &bus).expect("devices");
        let igh = IghBackend::open(0, &bus, &catalogue).expect("open the bus");
        let description = describe_with_devices(&bus, &devices);
        let mut rig = Rig {
            out: description.signal("ao.ch2.value").expect("ao.ch2"),
            snap: Snapshot::for_description(&description),
            task: CyclicTask::with_devices(igh, &bus, &devices, 100.0),
            next: Instant::now(),
        };
        // Operational and quiet: see the note in `bench_valve`.
        let give_up = Instant::now() + Duration::from_secs(15);
        let (mut quiet, mut losses) = (0, 0);
        while quiet < 100 {
            assert!(Instant::now() < give_up, "the bus never settled");
            rig.step(&[]);
            if rig.snap.bus.is_operational() && rig.snap.bus_losses == losses {
                quiet += 1;
            } else {
                quiet = 0;
                losses = rig.snap.bus_losses;
            }
        }
        rig
    }

    fn step(&mut self, commands: &[Command]) {
        self.task.step(
            commands.iter().copied().map(vc_api::Request::from),
            CycleStats::default(),
            &mut self.snap,
            &mut vc_api::Discard,
        );
        self.next += CYCLE;
        sleep(self.next.saturating_duration_since(Instant::now()));
    }

    /// Put `value` volts on the gauge's input and let it settle.
    fn play(&mut self, value: f32) -> GaugeStatus {
        self.step(&[Command::SetAnalog {
            signal: self.out,
            value,
        }]);
        for _ in 0..SETTLE_CYCLES {
            self.step(&[]);
        }
        match self.snap.devices[0] {
            DeviceStatus::Gauge(g) => g,
            other => panic!("not a gauge: {other:?}"),
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        for _ in 0..3 {
            self.task
                .shutdown_step(CycleStats::default(), &mut self.snap);
            sleep(CYCLE);
        }
    }
}

#[test]
#[ignore = "needs the bench hardware"]
fn the_gauge_reads_the_played_voltage_through_every_state() {
    let mut rig = Rig::open();
    for (volts, expected) in [(3.0_f32, 1e-3_f32), (4.0, 1e-2), (6.0, 1.0), (7.0, 10.0)] {
        let g = rig.play(volts);
        let pressure = g.pressure.expect("a pressure");
        println!("{volts:.1} V: {pressure:.3e} mbar (expected {expected:.3e})");
        assert_eq!(g.state, GaugeState::Ok, "{volts} V");
        // 0.05 V of analog error is 12 % at one volt per decade.
        let ratio = pressure / expected;
        assert!((0.88..=1.13).contains(&ratio), "{volts} V reads {pressure}");
    }
    let under = rig.play(1.0);
    println!("1.0 V: {under:?}");
    assert_eq!(under.state, GaugeState::UnderRange);
    let over = rig.play(9.0);
    println!("9.0 V: {over:?}");
    assert_eq!(over.state, GaugeState::OverRange);
    assert_eq!(rig.snap.bus_losses, 0);
}
