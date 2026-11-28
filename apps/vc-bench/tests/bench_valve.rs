//! The bench valve on the real bus (Goal 3 step 3.7). Ignored by default;
//! run on the target with the two extra wires fitted
//! (EL2008 output 2 to EL1008 input 2, output 3 to input 3):
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_valve \
//!     -- --ignored --test-threads 1 --nocapture
//! ```
//!
//! `do.ch1` is the valve output (an LED). The test plays the two limit
//! switches through `do.ch2` (open switch, wired to `di.ch2`) and `do.ch3`
//! (closed switch, wired to `di.ch3`).

#![cfg(feature = "igh")]
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{
    Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, OutputMode, SignalId, Snapshot,
};
use vc_config::{BENCH_CONFIG, BENCH_DEVICES, Catalogue, ResolvedBus, resolve, resolve_devices};
use vc_device::{BusDuration, ValveFault, ValveState, ValveStatus};
use vc_ethercat::IghBackend;
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;

const CYCLE: Duration = Duration::from_millis(10);
/// Cycles after the command at which the played switch changes. With the
/// round trip of the bus and the terminal's input filter the valve sees it
/// about a cycle later, so the measured time comes out near 300 ms.
const PLAY_AFTER_CYCLES: u32 = 29;
const V1: DeviceId = DeviceId(0);

struct Rig {
    bus: ResolvedBus,
    task: CyclicTask<IghBackend>,
    snap: Snapshot,
    next: Instant,
}

impl Rig {
    fn open() -> Self {
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).expect("bench file");
        let devices = resolve_devices("bench-devices.toml", BENCH_DEVICES, &bus).expect("devices");
        let igh = IghBackend::open(0, &bus, &catalogue).expect("open the bus");
        let description = describe_with_devices(&bus, &devices);
        let mut rig = Rig {
            task: CyclicTask::with_devices(igh, &bus, &devices, 100.0),
            snap: Snapshot::for_description(&description),
            next: Instant::now(),
            bus,
        };
        // Operational and quiet, with the closed switch on. Opening the
        // master straight after another session's master was released can
        // cost a few cycles of working counter (the slaves are still in OP
        // from the last session and are reconfigured), which the task
        // rightly treats as a bus loss and faults the valve for. Wait that
        // out, then reset, as an operator would.
        let give_up = Instant::now() + Duration::from_secs(15);
        let closed = rig.id("do.ch3");
        let mut quiet = 0;
        let mut losses = 0;
        while quiet < 100 || !rig.snap.is_on(closed) {
            assert!(Instant::now() < give_up, "the bus never settled");
            rig.play("do.ch3", true);
            if rig.snap.bus.is_operational() && rig.snap.bus_losses == losses {
                quiet += 1;
            } else {
                quiet = 0;
                losses = rig.snap.bus_losses;
            }
        }
        if rig.valve().state == ValveState::Fault {
            assert_eq!(rig.valve().fault, Some(ValveFault::IoInvalid));
            rig.device(DeviceCommand::Reset);
        }
        rig.run(10);
        assert_eq!(rig.valve().state, ValveState::Closed, "{:?}", rig.valve());
        rig
    }

    fn id(&self, name: &str) -> SignalId {
        SignalId(u16::try_from(self.bus.signal(name).expect("signal")).unwrap())
    }

    /// One cycle on an absolute 10 ms grid.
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

    fn run(&mut self, cycles: u32) {
        for _ in 0..cycles {
            self.step(&[]);
        }
    }

    /// Play a limit switch: set `do.chN` (not owned by any device).
    fn play(&mut self, name: &str, on: bool) {
        let signal = self.id(name);
        self.step(&[Command::SetDigital {
            signal,
            mode: OutputMode::Manual { on },
        }]);
    }

    fn device(&mut self, command: DeviceCommand) {
        self.step(&[Command::Device {
            device: V1,
            command,
        }]);
    }

    fn valve(&self) -> ValveStatus {
        match self.snap.devices[0] {
            DeviceStatus::Valve(v) => v,
            other => panic!("not a valve: {other:?}"),
        }
    }

    fn wait_for(&mut self, limit: Duration, what: &str, done: impl Fn(&Rig) -> bool) {
        let give_up = Instant::now() + limit;
        while !done(self) {
            assert!(
                Instant::now() < give_up,
                "{what}: gave up; {:?}",
                self.valve()
            );
            self.step(&[]);
        }
    }

    /// One played operation. `open`: command Open and play the open switch
    /// in, the closed switch out; otherwise the other way round. Returns
    /// the transition time the valve reports.
    fn operate(&mut self, open: bool) -> BusDuration {
        let (command, leaving, arriving) = if open {
            (DeviceCommand::Open, "do.ch3", "do.ch2")
        } else {
            (DeviceCommand::Close, "do.ch2", "do.ch3")
        };
        self.device(command);
        self.play(leaving, false);
        // The command and the leaving switch took two cycles already.
        self.run(PLAY_AFTER_CYCLES - 2);
        self.play(arriving, true);
        let target = if open {
            ValveState::Open
        } else {
            ValveState::Closed
        };
        self.wait_for(Duration::from_secs(1), "arrival", |r| {
            r.valve().state == target
        });
        let v = self.valve();
        if open { v.last_open } else { v.last_close }.expect("a transition time")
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
fn open_switches_the_output_and_a_played_switch_shows_open_with_a_time() {
    let mut rig = Rig::open();
    let (out, loop_in) = (rig.id("do.ch1"), rig.id("di.ch1"));

    rig.device(DeviceCommand::Open);
    rig.run(3);
    assert!(rig.snap.is_on(out), "Open switches do.ch1 on");
    assert!(rig.snap.is_on(loop_in), "and its loopback input follows");
    assert_eq!(rig.valve().state, ValveState::Opening);

    // The closed switch leaves; the open switch arrives within the timeout.
    rig.play("do.ch3", false);
    rig.run(PLAY_AFTER_CYCLES - 6);
    rig.play("do.ch2", true);
    rig.wait_for(Duration::from_secs(1), "Open", |r| {
        r.valve().state == ValveState::Open
    });
    let t = rig.valve().last_open.expect("a time").as_secs_f32();
    println!("open time {t:.3} s");
    assert!((0.27..=0.33).contains(&t), "{t}");
}

#[test]
#[ignore = "needs the bench hardware"]
fn not_playing_the_switch_gives_open_timeout_then_reset_recovers() {
    let mut rig = Rig::open();
    let out = rig.id("do.ch1");
    rig.device(DeviceCommand::Open);
    rig.play("do.ch3", false);
    rig.wait_for(Duration::from_secs(4), "OpenTimeout", |r| {
        r.valve().state == ValveState::Fault
    });
    let v = rig.valve();
    assert_eq!(v.fault, Some(ValveFault::OpenTimeout));
    let elapsed = v.elapsed.expect("elapsed").as_secs_f32();
    println!("timed out after {elapsed:.3} s");
    assert!((1.99..=2.02).contains(&elapsed), "{elapsed}");
    assert!(!rig.snap.is_on(out), "on_fault = off");

    // Cause removed: the closed switch back, then Reset.
    rig.play("do.ch3", true);
    rig.run(5);
    rig.device(DeviceCommand::Reset);
    rig.wait_for(Duration::from_secs(2), "Closed", |r| {
        r.valve().state == ValveState::Closed
    });
}

#[test]
#[ignore = "needs the bench hardware"]
fn the_valve_output_cannot_be_changed_from_its_io_row() {
    let mut rig = Rig::open();
    let out = rig.id("do.ch1");
    let before = rig.snap.rejected_commands;
    rig.step(&[Command::SetDigital {
        signal: out,
        mode: OutputMode::Manual { on: true },
    }]);
    rig.run(3);
    assert_eq!(rig.snap.rejected_commands, before + 1);
    assert!(!rig.snap.is_on(out));
}

#[test]
#[ignore = "needs the bench hardware"]
fn a_hundred_played_operations_measure_300_ms_within_30() {
    let mut rig = Rig::open();
    // Commands sent before the bus was operational were turned away.
    let rejected_at_start = rig.snap.rejected_commands;
    let mut times = Vec::new();
    for _ in 0..50 {
        times.push(rig.operate(true));
        times.push(rig.operate(false));
    }
    let ms: Vec<f32> = times.iter().map(|t| t.as_secs_f32() * 1000.0).collect();
    let (min, max) = ms
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
    let mean = ms.iter().sum::<f32>() / ms.len() as f32;
    println!(
        "{} operations: min {min:.0} / mean {mean:.1} / max {max:.0} ms",
        ms.len()
    );
    assert_eq!(ms.len(), 100);
    assert!(min >= 270.0 && max <= 330.0, "min {min}, max {max}");
    assert_eq!(rig.snap.rejected_commands, rejected_at_start);
}
