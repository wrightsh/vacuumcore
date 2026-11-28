//! A mass flow controller on the real bus (Goal 4 step 4.8). Ignored by
//! default; run on the target with the `ao.ch1` to `ai.ch1` loopback wire in
//! place and a meter on `ao.ch1`:
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_mfc \
//!     -- --ignored --test-threads 1 --nocapture
//! ```
//!
//! There is no real MFC: the loopback wire is one whose flow follows its
//! setpoint at once. Each setpoint is held for a few seconds so the meter
//! can be read; 0-500 sccm is 0-10 V.

#![cfg(feature = "igh")]
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, Snapshot};
use vc_config::{BENCH_MFC_CONFIG, BENCH_MFC_DEVICES, Catalogue, resolve, resolve_devices};
use vc_device::{MfcState, MfcStatus};
use vc_ethercat::IghBackend;
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;

const CYCLE: Duration = Duration::from_millis(10);
/// How long each setpoint is held for the meter.
const HOLD: Duration = Duration::from_secs(4);

struct Rig {
    task: CyclicTask<IghBackend>,
    snap: Snapshot,
    next: Instant,
}

impl Rig {
    fn open() -> Self {
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        let bus = resolve("bench-mfc.toml", BENCH_MFC_CONFIG, &catalogue).expect("bench file");
        let devices = resolve_devices("mfc", BENCH_MFC_DEVICES, &bus).expect("devices");
        let igh = IghBackend::open(0, &bus, &catalogue).expect("open the bus");
        let description = describe_with_devices(&bus, &devices);
        let mut rig = Rig {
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

    fn mfc(&self) -> MfcStatus {
        match self.snap.devices[0] {
            DeviceStatus::Mfc(m) => m,
            other => panic!("not an MFC: {other:?}"),
        }
    }

    fn send(&mut self, command: DeviceCommand) {
        self.step(&[Command::Device {
            device: DeviceId(0),
            command,
        }]);
    }

    /// Step until `done` or `limit` has passed.
    fn until(&mut self, limit: Duration, done: impl Fn(&MfcStatus) -> bool) {
        let give_up = Instant::now() + limit;
        while !done(&self.mfc()) && Instant::now() < give_up {
            self.step(&[]);
        }
    }

    fn hold(&mut self) {
        let end = Instant::now() + HOLD;
        while Instant::now() < end {
            self.step(&[]);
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
fn the_mfc_settles_at_each_setpoint_and_zero_is_off() {
    let mut rig = Rig::open();
    assert_eq!(rig.mfc().state, MfcState::Idle);
    for setpoint in [125.0_f32, 250.0, 400.0] {
        rig.send(DeviceCommand::SetFlow(setpoint));
        rig.until(Duration::from_secs(4), |m| m.state != MfcState::Settling);
        let m = rig.mfc();
        assert_eq!(m.state, MfcState::Controlling, "{setpoint} sccm: {m:?}");
        let flow = m.flow.expect("a flow");
        println!(
            "{setpoint:.0} sccm: meter should read {:.2} V; flow reads {flow:.1} sccm, \
             settled in {:.3} s",
            setpoint / 50.0,
            m.last_settle.expect("a settling time").as_secs_f32()
        );
        // 2 % of full scale is the device file's tolerance.
        assert!((flow - setpoint).abs() <= 10.0, "{setpoint}: {flow}");
        rig.hold();
        assert_eq!(rig.mfc().state, MfcState::Controlling, "no deviation");
    }
    rig.send(DeviceCommand::SetFlow(0.0));
    let m = rig.mfc();
    assert_eq!((m.state, m.output), (MfcState::Idle, 0.0));
    println!("0 sccm: meter should read 0.00 V");
    rig.hold();
    assert_eq!(rig.snap.bus_losses, 0);
    assert_eq!(rig.snap.rejected_commands, 0);
}
