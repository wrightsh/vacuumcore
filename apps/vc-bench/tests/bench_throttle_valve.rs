//! A throttle valve on the real bus (Goal 11 step 11.3, D124). Ignored by
//! default; run on the target, the bench as `tools/bench/apc/bus.toml`
//! describes it (no EL3314), with the loopback wires `ao.ch1` to `ai.ch1`
//! and `ao.ch2` to `ai.ch2`, the extra wires `do.ch2` to `di.ch2` and
//! `do.ch3` to `di.ch3`, and a meter on `ao.ch1`:
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_throttle_valve \
//!     -- --ignored --test-threads 1 --nocapture
//! ```
//!
//! There is no MKS 153E: the `ao.ch1` wire is a valve that holds its set
//! point at once, `ao.ch2` plays its position, the relays are its open and
//! close lines, and the test plays its limit switches through `do.ch2`
//! (open) and `do.ch3` (closed). Each step prints the bus losses since the
//! bus settled, so a loss names its step.

#![cfg(feature = "igh")]
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{
    Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, OutputMode, SignalId, Snapshot,
};
use vc_config::{
    BENCH_APC_CONFIG, BENCH_APC_DEVICES, Catalogue, ResolvedBus, resolve, resolve_devices,
};
use vc_device::{ThrottleValveFault, ThrottleValveState as S, ThrottleValveStatus};
use vc_ethercat::IghBackend;
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;

const CYCLE: Duration = Duration::from_millis(10);
/// How long a set point is held for the meter.
const HOLD: Duration = Duration::from_secs(4);
/// Cycles after a command at which the played limit switch comes.
const PLAY_AFTER_CYCLES: u32 = 29;
const APC: DeviceId = DeviceId(0);

struct Rig {
    bus: ResolvedBus,
    task: CyclicTask<IghBackend>,
    snap: Snapshot,
    next: Instant,
    /// Bus losses once the bus had settled.
    baseline: u64,
}

impl Rig {
    fn open() -> Self {
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        let bus = resolve("bench-apc.toml", BENCH_APC_CONFIG, &catalogue).expect("bench file");
        let devices =
            resolve_devices("bench-apc-devices.toml", BENCH_APC_DEVICES, &bus).expect("devices");
        let igh = IghBackend::open(0, &bus, &catalogue).expect("open the bus");
        let description = describe_with_devices(&bus, &devices);
        let mut rig = Rig {
            task: CyclicTask::with_devices(igh, &bus, &devices, 100.0),
            snap: Snapshot::for_description(&description),
            next: Instant::now(),
            bus,
            baseline: 0,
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
        rig.baseline = rig.snap.bus_losses;
        rig.play("do.ch2", false);
        rig.play("do.ch3", false);
        rig.position(0.0);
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

    fn hold(&mut self) {
        let end = Instant::now() + HOLD;
        while Instant::now() < end {
            self.step(&[]);
        }
    }

    /// Play a limit switch through `do.chN`, which no device owns.
    fn play(&mut self, name: &str, on: bool) {
        let signal = self.id(name);
        self.step(&[Command::SetDigital {
            signal,
            mode: OutputMode::Manual { on },
        }]);
    }

    /// Play the valve's position, in % open, through `ao.ch2`.
    fn position(&mut self, percent: f32) {
        let signal = self.id("ao.position_play");
        self.step(&[Command::SetAnalog {
            signal,
            value: percent,
        }]);
    }

    fn device(&mut self, command: DeviceCommand) {
        self.step(&[Command::Device {
            device: APC,
            command,
        }]);
    }

    fn apc(&self) -> ThrottleValveStatus {
        match self.snap.devices[0] {
            DeviceStatus::ThrottleValve(s) => s,
            other => panic!("not a throttle valve: {other:?}"),
        }
    }

    /// The open and close lines (the relays) as last written.
    fn lines(&self) -> (bool, bool) {
        let s = self.apc();
        (s.open_output, s.close_output)
    }

    fn wait_for(
        &mut self,
        limit: Duration,
        what: &str,
        done: impl Fn(&ThrottleValveStatus) -> bool,
    ) {
        let give_up = Instant::now() + limit;
        while !done(&self.apc()) {
            assert!(
                Instant::now() < give_up,
                "{what}: gave up; {:?}",
                self.apc()
            );
            self.step(&[]);
        }
    }

    /// The step's name and the bus losses since the bus settled, which
    /// must be none.
    fn report(&self, what: &str) {
        let lost = self.snap.bus_losses - self.baseline;
        println!(
            "{what}: {:?}; bus losses since settling: {lost}",
            self.apc().state
        );
        assert_eq!(lost, 0, "{what}: the bus was lost");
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
fn the_throttle_valve_opens_closes_controls_and_faults_on_the_bench() {
    let mut rig = Rig::open();
    let s = rig.apc();
    assert_eq!(s.state, S::Idle, "{s:?}");
    assert_eq!(
        (s.output, s.open_output, s.close_output),
        (0.0, false, false)
    );
    rig.report("idle: both relays open, the meter 0.00 V");

    // Open: relay 1 closes; the open switch comes about 0.3 s later.
    rig.device(DeviceCommand::Open);
    assert_eq!(rig.lines(), (true, false));
    rig.run(PLAY_AFTER_CYCLES);
    assert_eq!(rig.apc().state, S::Opening);
    rig.play("do.ch2", true);
    rig.wait_for(Duration::from_millis(200), "open", |s| s.state == S::Open);
    let travel = rig.apc().last_travel.expect("a travel time");
    println!("open in {:.3} s", travel.as_secs_f32());
    rig.report("open: relay 1 closed");

    // Close: relay 1 opens, relay 2 closes.
    rig.device(DeviceCommand::Close);
    assert_eq!(rig.lines(), (false, true));
    rig.play("do.ch2", false);
    rig.run(PLAY_AFTER_CYCLES);
    rig.play("do.ch3", true);
    rig.wait_for(Duration::from_millis(200), "closed", |s| {
        s.state == S::Closed
    });
    rig.report("closed: relay 2 closed");

    // A travel timeout: open, and no switch comes.
    rig.play("do.ch3", false);
    rig.device(DeviceCommand::Open);
    rig.wait_for(Duration::from_millis(1500), "travel timeout", |s| {
        s.state == S::Fault
    });
    assert_eq!(rig.apc().fault, Some(ThrottleValveFault::TravelTimeout));
    assert_eq!(rig.lines(), (false, false), "both relays open in fault");
    rig.report("travel timeout: both relays open");
    rig.device(DeviceCommand::Reset);
    assert_eq!(rig.apc().state, S::Idle);

    // Both limit switches made: a fault after the 50 ms filter.
    rig.device(DeviceCommand::Open);
    rig.play("do.ch2", true);
    rig.wait_for(Duration::from_millis(200), "open again", |s| {
        s.state == S::Open
    });
    rig.play("do.ch3", true);
    rig.wait_for(Duration::from_millis(300), "both limits", |s| {
        s.state == S::Fault
    });
    assert_eq!(rig.apc().fault, Some(ThrottleValveFault::BothLimits));
    assert_eq!(rig.lines(), (false, false));
    rig.report("both limits: both relays open");
    rig.play("do.ch2", false);
    rig.play("do.ch3", false);
    rig.device(DeviceCommand::Reset);

    // A set point: the loopback wire holds it at once. 250 mTorr is
    // 2.5 V; the position played at 40 % reads back.
    rig.position(40.0);
    rig.device(DeviceCommand::SetPressure(250.0));
    assert_eq!(
        rig.lines(),
        (false, false),
        "a set point releases both lines"
    );
    rig.wait_for(Duration::from_secs(2), "controlling", |s| {
        s.state == S::Controlling
    });
    let s = rig.apc();
    let pressure = s.pressure.expect("a pressure");
    let position = s.position.expect("a position");
    println!(
        "250 mTorr: the meter on ao.ch1 should read 2.50 V; pressure reads {pressure:.1} mTorr, \
         position {position:.1} %, settled in {:.3} s",
        s.last_settle.expect("a settling time").as_secs_f32()
    );
    assert!((pressure - 250.0).abs() <= 12.5, "{pressure}");
    assert!((position - 40.0).abs() <= 1.0, "{position}");
    rig.hold();
    assert_eq!(rig.apc().state, S::Controlling, "no deviation");
    rig.report("250 mTorr: controlling");

    // Zero opens it: relay 1 closes and the open switch ends settling.
    rig.device(DeviceCommand::SetPressure(0.0));
    assert_eq!(rig.lines(), (true, false));
    rig.run(PLAY_AFTER_CYCLES);
    rig.play("do.ch2", true);
    rig.wait_for(Duration::from_millis(200), "open at zero", |s| {
        s.state == S::Controlling
    });
    rig.report("0 mTorr: relay 1 closed, the meter 0.00 V");

    // All off: everything off, Idle.
    rig.step(&[Command::AllOff]);
    rig.run(2);
    let s = rig.apc();
    assert_eq!(s.state, S::Idle);
    assert_eq!(
        (s.output, s.open_output, s.close_output),
        (0.0, false, false)
    );
    rig.play("do.ch2", false);
    rig.position(0.0);
    rig.report("all off: both relays open, the meter 0.00 V");
    assert_eq!(rig.snap.rejected_commands, 0);
}
