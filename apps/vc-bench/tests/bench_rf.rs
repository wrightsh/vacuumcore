//! An RF generator on the real bus (Goal 4 step 4.10). Ignored by default;
//! run on the target with the bench loopback wires in place and a meter on
//! `ao.ch1`:
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_rf \
//!     -- --ignored --test-threads 1 --nocapture
//! ```
//!
//! There is no real generator. `do.ch5` is RF on (an LED); `ao.ch1` is the
//! setpoint, read back as forward power on `ai.ch1` through the loopback
//! wire, so a fault that zeroes the setpoint shows as forward power falling
//! to zero. `do.ch6` (an LED) is the regulation mode output, on for load.
//! The test plays reflected power on `ao.ch2` (into `ai.ch2`) and
//! the status contacts through the relays: `relay.ch1` RF status,
//! `relay.ch2` AC on, `relay.ch3` overtemp, `relay.ch4` at limit.

#![cfg(feature = "igh")]
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{
    Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, OutputMode, SignalId, Snapshot,
};
use vc_config::{BENCH_RF_CONFIG, BENCH_RF_DEVICES, Catalogue, resolve, resolve_devices};
use vc_device::{RfFault, RfMode, RfState, RfStatus};
use vc_ethercat::IghBackend;
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;

const CYCLE: Duration = Duration::from_millis(10);
/// How long each power is held for the meter.
const HOLD: Duration = Duration::from_secs(3);

struct Rig {
    task: CyclicTask<IghBackend>,
    snap: Snapshot,
    reflected: SignalId,
    relays: [SignalId; 4],
    /// Bus losses seen while the bus was settling, before the test.
    losses: u64,
    next: Instant,
}

impl Rig {
    fn open() -> Self {
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        let bus = resolve("bench-rf.toml", BENCH_RF_CONFIG, &catalogue).expect("bench file");
        let devices = resolve_devices("rf", BENCH_RF_DEVICES, &bus).expect("devices");
        let igh = IghBackend::open(0, &bus, &catalogue).expect("open the bus");
        let description = describe_with_devices(&bus, &devices);
        let relay = |n: u8| {
            description
                .signal(&format!("relay.ch{n}"))
                .expect("a relay")
        };
        let mut rig = Rig {
            reflected: description
                .signal("ao.reflected_play")
                .expect("ao.reflected_play"),
            relays: [relay(1), relay(2), relay(3), relay(4)],
            snap: Snapshot::for_description(&description),
            task: CyclicTask::with_devices(igh, &bus, &devices, 100.0),
            losses: 0,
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
        rig.losses = rig.snap.bus_losses;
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

    fn rf(&self) -> RfStatus {
        match self.snap.devices[0] {
            DeviceStatus::RfGenerator(s) => s,
            other => panic!("not an RF generator: {other:?}"),
        }
    }

    fn report(&self) -> String {
        format!(
            "{:?}; cycle {}, bus losses {}, bus {:?}",
            self.rf(),
            self.snap.cycle,
            self.snap.bus_losses,
            self.snap.bus
        )
    }

    fn send(&mut self, command: DeviceCommand) {
        self.step(&[Command::Device {
            device: DeviceId(0),
            command,
        }]);
    }

    /// RF status, AC on, overtemp, at limit.
    fn contacts(&mut self, rf_status: bool, ac_on: bool, overtemp: bool, at_limit: bool) {
        let set = |signal, on| Command::SetDigital {
            signal,
            mode: OutputMode::Manual { on },
        };
        let r = self.relays;
        self.step(&[
            set(r[0], rf_status),
            set(r[1], ac_on),
            set(r[2], overtemp),
            set(r[3], at_limit),
        ]);
    }

    fn reflect(&mut self, watts: f32) {
        self.step(&[Command::SetAnalog {
            signal: self.reflected,
            value: watts,
        }]);
    }

    fn until(&mut self, limit: Duration, what: &str, done: impl Fn(&RfStatus) -> bool) {
        let give_up = Instant::now() + limit;
        while !done(&self.rf()) {
            assert!(Instant::now() < give_up, "{what}: {}", self.report());
            self.step(&[]);
        }
        assert_eq!(
            self.snap.bus_losses,
            self.losses,
            "bus lost by `{what}`: {}",
            self.report()
        );
    }

    fn wait(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.step(&[]);
        }
    }

    /// `power` watts, RF on, RF status played: On. Returns the ramp time.
    fn on_at(&mut self, power: f32) -> f32 {
        self.send(DeviceCommand::SetPower(power));
        self.send(DeviceCommand::RfOn);
        self.contacts(true, true, false, false);
        self.until(Duration::from_secs(1), "ramp", |s| s.state == RfState::On);
        self.rf().last_ramp.expect("a ramp time").as_secs_f32()
    }

    /// The fault is `cause`, RF is off, and the setpoint on the wire has
    /// fallen to zero: forward power, read back through the loopback, is
    /// near zero.
    fn faulted_off(&mut self, cause: RfFault) {
        let s = self.rf();
        assert_eq!(
            (s.state, s.fault),
            (RfState::Fault, Some(cause)),
            "{}",
            self.report()
        );
        assert!(!s.rf_on, "RF on in {cause:?}");
        self.until(Duration::from_millis(300), "forward power to zero", |s| {
            s.forward.is_some_and(|f| f < 10.0)
        });
        println!(
            "{cause:?}: RF off, forward {:.1} W",
            self.rf().forward.unwrap_or(f32::NAN)
        );
    }

    /// Clear everything played, Reset, and wait for Off.
    fn reset(&mut self) {
        self.reflect(0.0);
        self.contacts(false, true, false, false);
        self.wait(Duration::from_millis(200));
        self.send(DeviceCommand::Reset);
        self.until(Duration::from_millis(200), "reset", |s| {
            s.state == RfState::Off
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
fn the_rf_generator_through_every_state_and_fault() {
    let mut rig = Rig::open();
    rig.contacts(false, true, false, false);
    rig.wait(Duration::from_millis(200));
    assert_eq!(rig.rf().state, RfState::Off);

    // Two powers held for the meter, then RF off.
    for power in [500.0_f32, 1000.0] {
        let took = rig.on_at(power);
        let s = rig.rf();
        println!(
            "{power:.0} W: meter should read {:.2} V; forward {:.1} W, ramped in {took:.3} s; \
             the do.ch5 LED should be on",
            power / 125.0,
            s.forward.unwrap_or(f32::NAN)
        );
        assert!(
            (s.forward.unwrap() - power).abs() <= power * 0.02,
            "{}",
            rig.report()
        );
        rig.wait(HOLD);
        assert_eq!(
            rig.rf().state,
            RfState::On,
            "no deviation: {}",
            rig.report()
        );
    }
    rig.send(DeviceCommand::RfOff);
    rig.until(Duration::from_millis(300), "RF off", |s| {
        s.state == RfState::Off && s.forward.is_some_and(|f| f < 10.0)
    });
    println!("RF off: meter should read 0.00 V, the LED off");

    // Reflected power above its limit for 0.5 s.
    rig.on_at(500.0);
    rig.reflect(150.0);
    rig.until(Duration::from_secs(1), "reflected high", |s| {
        s.state == RfState::Fault
    });
    rig.faulted_off(RfFault::ReflectedHigh);
    rig.reset();

    // RF status released while on.
    rig.on_at(500.0);
    rig.contacts(false, true, false, false);
    rig.until(Duration::from_millis(300), "RF lost", |s| {
        s.state == RfState::Fault
    });
    rig.faulted_off(RfFault::RfLost);
    rig.reset();

    // Overtemperature.
    rig.on_at(500.0);
    rig.contacts(true, true, true, false);
    rig.until(Duration::from_millis(300), "overtemp", |s| {
        s.state == RfState::Fault
    });
    rig.faulted_off(RfFault::Overtemp);
    rig.reset();

    // AC dropping with RF on.
    rig.on_at(500.0);
    rig.contacts(true, false, false, false);
    rig.until(Duration::from_millis(300), "not ready", |s| {
        s.state == RfState::Fault
    });
    rig.faulted_off(RfFault::NotReady);
    rig.reset();

    // No RF status: the 3 s ramp timeout.
    rig.send(DeviceCommand::SetPower(500.0));
    rig.send(DeviceCommand::RfOn);
    rig.until(Duration::from_secs(4), "ramp timeout", |s| {
        s.state == RfState::Fault
    });
    let after = rig.rf().elapsed.expect("elapsed").as_secs_f32();
    rig.faulted_off(RfFault::RampTimeout);
    println!("ramp timeout after {after:.2} s");
    rig.reset();

    // The fault cleared the setpoint, so RF on now is at 0 W: on, with
    // nothing on the wire, and no RF status needed.
    rig.send(DeviceCommand::RfOn);
    rig.wait(Duration::from_millis(200));
    let s = rig.rf();
    assert_eq!(
        (s.state, s.setpoint, s.rf_on),
        (RfState::On, 0.0, true),
        "{}",
        rig.report()
    );
    assert!(s.forward.is_some_and(|f| f < 10.0), "{}", rig.report());
    println!(
        "RF on at 0 W: On, forward {:.1} W",
        s.forward.unwrap_or(f32::NAN)
    );
    rig.send(DeviceCommand::RfOff);

    // The regulation mode output, do.ch6: only with RF off.
    rig.send(DeviceCommand::SetMode(RfMode::Load));
    rig.wait(Duration::from_millis(100));
    assert_eq!(rig.rf().mode, RfMode::Load);
    println!("load regulation: the do.ch6 LED should be on");
    rig.wait(Duration::from_secs(2));
    rig.on_at(500.0);
    let rejected = rig.snap.rejected_commands;
    rig.send(DeviceCommand::SetMode(RfMode::Forward));
    assert_eq!(rig.snap.rejected_commands, rejected + 1, "not with RF on");
    assert_eq!(rig.rf().mode, RfMode::Load);
    rig.send(DeviceCommand::RfOff);
    rig.send(DeviceCommand::SetMode(RfMode::Forward));
    rig.wait(Duration::from_millis(100));
    assert_eq!(rig.rf().mode, RfMode::Forward);
    println!("forward regulation: the do.ch6 LED should be off");

    assert_eq!(rig.snap.bus_losses, rig.losses, "{}", rig.report());
    println!(
        "done: {} commands rejected, all of them on purpose",
        rig.snap.rejected_commands
    );
}
