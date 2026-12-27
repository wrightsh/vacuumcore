//! A rotation drive in the cyclic task on a simulated dome (Goal 21 step
//! 21.7): its speeds, parking, each fault of the plant beside what the device
//! says of it, and its interlocks.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use vc_api::{
    Command, CycleStats, DeviceCommand as C, DeviceId, DeviceStatus, OutputMode, Reading, Request,
    SignalId, Snapshot,
};
use vc_config::{
    BENCH_DRIVE_CONFIG, BENCH_DRIVE_DEVICES, Catalogue, ResolvedBus, resolve, resolve_devices,
};
use vc_device::{DriveFault as F, DriveState as S, DriveStatus};
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;
use vc_sim::{Fault, FaultKind, PartKind, PlantDescription, SimBackend, Target};

const DOME: DeviceId = DeviceId(0);
const SPEED: &str = "ao.speed";
const SENSOR: &str = "di.ch6";

struct Rig {
    task: CyclicTask<SimBackend>,
    snap: Snapshot,
    bus: ResolvedBus,
    plant: PlantDescription,
}

impl Rig {
    /// The bench's dome, at rest.
    fn new(devices: &str) -> Self {
        let bus = resolve(
            "bus.toml",
            BENCH_DRIVE_CONFIG,
            &Catalogue::builtin().unwrap(),
        )
        .unwrap();
        let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
        let sim = SimBackend::new(&bus, true);
        let plant = sim.describe(&bus);
        let mut r = Rig {
            snap: Snapshot::for_description(&describe_with_devices(&bus, &devices)),
            task: CyclicTask::with_devices(sim, &bus, &devices, 100.0),
            bus,
            plant,
        };
        r.run(3.1);
        assert_eq!(r.status().state, S::Stopped);
        r
    }

    fn step(&mut self, command: Option<Command>) {
        self.task.step(
            command.into_iter().map(Request::from),
            CycleStats::default(),
            &mut self.snap,
            &mut vc_api::Discard,
        );
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * 100.0) as u32 {
            self.step(None);
        }
    }

    fn send(&mut self, command: C) {
        self.step(Some(Command::Device {
            device: DOME,
            command,
        }));
    }

    fn output(&mut self, name: &str, on: bool) {
        let signal = SignalId(u16::try_from(self.bus.signal(name).unwrap()).unwrap());
        let mode = OutputMode::Manual { on };
        self.step(Some(Command::SetDigital { signal, mode }));
        self.run(0.1);
    }

    fn status(&self) -> DriveStatus {
        match self.snap.devices[0] {
            DeviceStatus::RotationDrive(s) => s,
            other => panic!("not a drive: {other:?}"),
        }
    }

    fn until(&mut self, state: S, seconds: f64) {
        for _ in 0..(seconds * 100.0) as u32 {
            if self.status().state == state {
                return;
            }
            self.step(None);
        }
        panic!("not {state:?}: {:?}", self.status());
    }

    fn fault(&mut self, name: &str, kind: FaultKind) {
        let fault = Fault::on(self.bus.signal(name).unwrap(), kind, None);
        self.task.backend_mut().set_fault(fault).unwrap();
    }

    fn truth(&self, what: &str) -> f64 {
        let mut plant = self.plant.snapshot();
        self.task.backend().plant(&mut plant);
        plant.values[self.plant.value(PartKind::Drive, SPEED, what).unwrap()]
    }

    fn raw(&self) -> i32 {
        self.task
            .backend()
            .bus_output(self.bus.signal(SPEED).unwrap())
    }

    fn failed(&self, fault: F) {
        let s = self.status();
        assert_eq!((s.state, s.fault, s.speed), (S::Fault, Some(fault), 0.0));
        assert_eq!(self.raw(), 0);
        assert!(self.snap.devices[0].is_alarm());
    }
}

#[test]
fn it_turns_at_the_speed_it_is_told_and_measures_it() {
    let mut r = Rig::new(BENCH_DRIVE_DEVICES);
    for speed in [7.5f32, 30.0, 60.0, 12.0] {
        r.send(C::StartAt(speed));
        r.until(S::Running, 20.0);
        r.run(25.0);
        let device = &r.snap.devices[0];
        assert_eq!(device.reading(Reading::Setpoint), Some(speed));
        let measured = device.reading(Reading::Rpm).unwrap();
        assert!(
            (measured - speed).abs() < speed * 0.03,
            "{speed}: {measured}"
        );
        assert!((r.truth("speed") - f64::from(speed)).abs() < 0.1);
        assert_eq!(r.status().state, S::Running);
    }
    r.send(C::Stop);
    assert_eq!(r.raw(), 0);
    r.until(S::Stopped, 3.1);
    assert_eq!(r.truth("speed"), 0.0);
    r.run(30.0);
    assert_eq!(r.status().state, S::Stopped);
    assert_eq!(r.snap.rejected_commands, 0);
    for v in [0.0, 7.0, 61.0, f32::NAN] {
        let before = r.snap.rejected_commands;
        r.send(C::StartAt(v));
        assert_eq!(r.snap.rejected_commands, before + 1, "{v}");
        assert_eq!(r.raw(), 0);
    }
}

/// From a standstill and from full speed it comes to rest a little past its
/// sensor, never a long way.
#[test]
fn it_parks_a_little_past_its_sensor() {
    let mut r = Rig::new(BENCH_DRIVE_DEVICES);
    for from in [0.0f32, 60.0, 20.0] {
        if from > 0.0 {
            r.send(C::StartAt(from));
            r.until(S::Running, 20.0);
            r.run(7.3);
        }
        r.send(C::Park);
        assert_eq!(r.status().state, S::Parking);
        assert_eq!(r.status().speed, 7.5);
        r.until(S::Parked, 40.0);
        let angle = r.truth("angle");
        assert!(angle < 20.0, "from {from}: {angle}");
        assert_eq!(r.truth("speed"), 0.0);
        r.run(20.0);
        assert_eq!(r.status().state, S::Parked);
    }
}

#[test]
fn what_the_device_says_of_each_fault() {
    // Before a start.
    for (name, kind) in [
        (SPEED, FaultKind::Stalled),
        (SENSOR, FaultKind::Dead),
        (SENSOR, FaultKind::Frozen),
    ] {
        for command in [C::StartAt(30.0), C::Park] {
            let mut r = Rig::new(BENCH_DRIVE_DEVICES);
            r.fault(name, kind);
            r.send(command);
            r.run(19.9);
            assert_eq!(r.status().fault, None, "{kind:?}");
            r.run(0.2);
            r.failed(F::StartTimeout);
        }
        // While it runs: a turn is 2 s, and 3 s is too long.
        let mut r = Rig::new(BENCH_DRIVE_DEVICES);
        r.send(C::StartAt(30.0));
        r.run(20.0);
        assert_eq!(r.status().state, S::Running);
        r.fault(name, kind);
        r.run(3.1);
        r.failed(F::Stalled);
    }
    // It turns on, and the device says so; it cannot stop it.
    let mut r = Rig::new(BENCH_DRIVE_DEVICES);
    r.send(C::StartAt(30.0));
    r.run(20.0);
    r.fault(SPEED, FaultKind::RunsOn);
    r.send(C::Stop);
    r.run(8.0);
    r.failed(F::TurnsWhenStopped);
    assert!(r.truth("speed") > 29.0);
    // Reset with it still turning, and it is a fault again.
    r.send(C::Reset);
    r.run(8.0);
    r.failed(F::TurnsWhenStopped);
}

#[test]
fn stop_all_off_a_lost_bus_and_the_end_set_the_speed_to_zero() {
    let turning = || {
        let mut r = Rig::new(BENCH_DRIVE_DEVICES);
        r.send(C::StartAt(30.0));
        r.until(S::Running, 20.0);
        assert!(r.raw() > 0);
        r
    };
    let mut r = turning();
    r.step(Some(Command::AllOff));
    assert_eq!(r.raw(), 0);
    r.run(4.0);
    assert_eq!((r.status().state, r.status().fault), (S::Stopped, None));

    let mut r = turning();
    let lost = Fault {
        target: Target::Bus,
        kind: FaultKind::Lost,
        value: None,
    };
    r.task.backend_mut().set_fault(lost).unwrap();
    r.run(0.5);
    assert_eq!(r.status().fault, Some(F::IoInvalid));
    r.task.backend_mut().clear_faults();
    r.run(5.0);
    r.failed(F::IoInvalid);
    r.send(C::Reset);
    r.run(4.0);
    assert_eq!(r.status().state, S::Stopped);

    let mut r = turning();
    r.task.shutdown_step(CycleStats::default(), &mut r.snap);
    assert_eq!(r.raw(), 0, "shutdown");
}

/// With only `on_lost`, neither Start nor Park turns it while the condition
/// is lost, and it stops when it is lost.
#[test]
fn its_interlock_blocks_start_and_park_and_stops_it() {
    let mut r = Rig::new(&format!(
        "{BENCH_DRIVE_DEVICES}\n[[device.interlock]]\n\
         require = [{{ signal = \"di.ch8\", on = true }}]\non_lost = \"drive.stop\"\n"
    ));
    for command in [C::StartAt(30.0), C::Park] {
        r.send(command);
        r.run(0.1);
        assert_eq!((r.status().state, r.raw()), (S::Stopped, 0), "{command:?}");
    }
    for command in [C::StartAt(30.0), C::Park] {
        r.output("relay.ch4", true);
        r.send(command);
        r.run(0.5);
        assert!(r.raw() > 0, "{command:?}");
        r.output("relay.ch4", false);
        assert_eq!((r.status().state, r.raw()), (S::Stopping, 0));
        r.run(4.0);
        assert_eq!(r.status().state, S::Stopped);
    }
}

/// The interlock in the bench's own file, uncommented.
#[test]
fn the_bench_files_interlock_blocks_and_releases() {
    let text = common::with_bench_interlock(BENCH_DRIVE_DEVICES);
    let mut r = Rig::new(&text);
    r.send(C::StartAt(30.0));
    r.run(0.1);
    assert_eq!(r.raw(), 0);
    r.output("relay.ch4", true);
    r.send(C::StartAt(30.0));
    assert!(r.raw() > 0);
}
