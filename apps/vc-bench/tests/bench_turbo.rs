//! A turbo pump on the real bus (Goal 4 step 4.9). Ignored by default; run
//! on the target with the relay loopback wires in place:
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_turbo \
//!     -- --ignored --test-threads 1 --nocapture
//! ```
//!
//! `VC_BENCH_BUS` names another bus file, for a bench whose terminals are not
//! those of `tools/bench/bus.toml` (the EL3314 is off the rail since Goal
//! 8).
//!
//! There is no real pump: `do.ch4` is its start output (an LED), and the
//! test plays its status contacts through `relay.ch2` (at speed, wired to
//! `di.ch6`) and `relay.ch3` (accelerating, wired to `di.ch7`).

#![cfg(feature = "igh")]
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{
    Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, OutputMode, SignalId, Snapshot,
};
use vc_config::{BENCH_CONFIG, BENCH_TURBO_DEVICES, Catalogue, resolve, resolve_devices};
use vc_device::{TurboFault, TurboState, TurboStatus};
use vc_ethercat::IghBackend;
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;

const CYCLE: Duration = Duration::from_millis(10);

struct Rig {
    task: CyclicTask<IghBackend>,
    snap: Snapshot,
    at_speed: SignalId,
    accelerating: SignalId,
    next: Instant,
}

impl Rig {
    fn open() -> Self {
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        let bus = match std::env::var("VC_BENCH_BUS") {
            Ok(path) => {
                let text = std::fs::read_to_string(&path).expect("the bus file");
                resolve(&path, &text, &catalogue).expect("bus file")
            }
            Err(_) => resolve("bench.toml", BENCH_CONFIG, &catalogue).expect("bench file"),
        };
        let devices = resolve_devices("turbo", BENCH_TURBO_DEVICES, &bus).expect("devices");
        let igh = IghBackend::open(0, &bus, &catalogue).expect("open the bus");
        let description = describe_with_devices(&bus, &devices);
        let mut rig = Rig {
            at_speed: description.signal("relay.ch2").expect("relay.ch2"),
            accelerating: description.signal("relay.ch3").expect("relay.ch3"),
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

    fn pump(&self) -> TurboStatus {
        match self.snap.devices[0] {
            DeviceStatus::TurboPump(p) => p,
            other => panic!("not a turbo pump: {other:?}"),
        }
    }

    fn send(&mut self, command: DeviceCommand) {
        self.step(&[Command::Device {
            device: DeviceId(0),
            command,
        }]);
    }

    /// Set the two relays that play the pump's status contacts.
    fn play(&mut self, at_speed: bool, accelerating: bool) {
        let set = |signal, on| Command::SetDigital {
            signal,
            mode: OutputMode::Manual { on },
        };
        self.step(&[
            set(self.at_speed, at_speed),
            set(self.accelerating, accelerating),
        ]);
    }

    /// Step until `done`, or fail after `limit`.
    fn until(&mut self, limit: Duration, what: &str, done: impl Fn(&TurboStatus) -> bool) {
        let give_up = Instant::now() + limit;
        while !done(&self.pump()) {
            assert!(Instant::now() < give_up, "{what}: {}", self.report());
            self.step(&[]);
        }
        self.no_bus_loss(what);
    }

    /// The pump and the bus, for a failure message.
    fn report(&self) -> String {
        format!(
            "{:?}; cycle {}, bus losses {}, bus {:?}",
            self.pump(),
            self.snap.cycle,
            self.snap.bus_losses,
            self.snap.bus
        )
    }

    /// Fail, naming the step, if the bus has been lost at any point.
    fn no_bus_loss(&self, what: &str) {
        assert_eq!(
            self.snap.bus_losses,
            0,
            "the bus was lost by `{what}`: {}",
            self.report()
        );
    }

    fn wait(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.step(&[]);
        }
    }

    /// Back to stopped with both relays off.
    fn stop_and_reset(&mut self) {
        self.play(false, false);
        if self.pump().state == TurboState::Fault {
            self.send(DeviceCommand::Reset);
        } else {
            self.send(DeviceCommand::Stop);
        }
        self.until(Duration::from_secs(3), "rundown", |p| {
            p.state == TurboState::Stopped
        });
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
fn the_turbo_pump_through_every_state_and_fault() {
    let mut rig = Rig::open();
    // The rundown a program start begins with (D174).
    rig.until(Duration::from_secs(3), "first rundown", |p| {
        p.state == TurboState::Stopped
    });

    // Start, accelerate for a second, reach speed.
    rig.send(DeviceCommand::Start);
    rig.play(false, true);
    println!("started: the do.ch4 LED should be on");
    rig.wait(Duration::from_secs(1));
    rig.no_bus_loss("accelerating");
    let p = rig.pump();
    assert_eq!(
        (p.state, p.output, p.accelerating),
        (TurboState::Accelerating, true, Some(true))
    );
    rig.play(true, false);
    rig.until(Duration::from_millis(200), "at speed", |p| {
        p.state == TurboState::AtSpeed
    });
    let took = rig.pump().last_accel.expect("an acceleration time");
    println!("at speed after {:.3} s", took.as_secs_f32());

    // Stop: the LED goes off and the rundown takes 2 s.
    rig.play(false, false);
    rig.send(DeviceCommand::Stop);
    let stopped_at = Instant::now();
    assert!(!rig.pump().output);
    println!("stopping: the LED should be off");
    rig.until(Duration::from_secs(3), "rundown", |p| {
        p.state == TurboState::Stopped
    });
    println!(
        "stopped after a {:.2} s rundown",
        stopped_at.elapsed().as_secs_f32()
    );

    // At speed lost while at speed.
    rig.send(DeviceCommand::Start);
    rig.play(true, false);
    rig.until(Duration::from_millis(200), "at speed", |p| {
        p.state == TurboState::AtSpeed
    });
    rig.play(false, false);
    rig.until(Duration::from_millis(300), "speed lost", |p| {
        p.state == TurboState::Fault
    });
    let p = rig.pump();
    assert_eq!(
        (p.fault, p.output),
        (Some(TurboFault::SpeedLost), false),
        "{}",
        rig.report()
    );
    println!("speed lost: Fault, LED off");
    rig.stop_and_reset();

    // Never at speed: the 5 s acceleration timeout.
    rig.send(DeviceCommand::Start);
    rig.play(false, true);
    rig.until(Duration::from_secs(6), "accel timeout", |p| {
        p.state == TurboState::Fault
    });
    let p = rig.pump();
    assert_eq!(
        (p.fault, p.output),
        (Some(TurboFault::AccelTimeout), false),
        "{}",
        rig.report()
    );
    println!(
        "accel timeout after {:.2} s",
        p.elapsed.expect("elapsed").as_secs_f32()
    );
    rig.stop_and_reset();

    // Both contacts on.
    rig.play(true, true);
    rig.until(Duration::from_millis(300), "input conflict", |p| {
        p.state == TurboState::Fault
    });
    assert_eq!(
        rig.pump().fault,
        Some(TurboFault::InputConflict),
        "{}",
        rig.report()
    );
    println!("both contacts on: InputConflict");
    rig.stop_and_reset();

    assert_eq!(rig.snap.bus_losses, 0);
    assert_eq!(rig.snap.rejected_commands, 0);
}
