//! A cryo pump in the cyclic task, on the simulator (Goal 21): the bench's
//! analog output plays its sensor's volts through the loopback wire,
//! `ao.ch1` to `ai.ch1`, and a relay the compressor's contact, `relay.ch2`
//! to `di.ch6`.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vc_api::{
    BusState, Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, OutputMode, Reading,
    SignalId, Snapshot,
};
use vc_config::{BENCH_CONFIG, Catalogue, resolve, resolve_devices};
use vc_device::{BusTime, CryoFault, CryoState, CryoStatus};
use vc_io::{IoBackend, describe_with_devices};
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

/// The volts of curve E1 at 15 K, 30 K, and 290 K.
const COLD: f32 = 1.8390;
const WARM: f32 = 1.1080;
const ROOM: f32 = 0.4045;

struct Pullable {
    sim: SimBackend,
    plugged: Arc<AtomicBool>,
}

impl IoBackend for Pullable {
    fn receive(&mut self) {
        self.sim.receive();
    }
    fn read_inputs(&self, image: &mut [i32]) {
        self.sim.read_inputs(image);
    }
    fn write_outputs(&mut self, image: &[i32]) {
        self.sim.write_outputs(image);
    }
    fn send(&mut self) {
        self.sim.send();
    }
    fn bus_state(&self) -> BusState {
        BusState {
            wkc_ok: self.plugged.load(Ordering::Relaxed),
            ..self.sim.bus_state()
        }
    }
    fn bus_time(&self) -> BusTime {
        self.sim.bus_time()
    }
}

struct Rig {
    task: CyclicTask<Pullable>,
    snap: Snapshot,
    compressor: usize,
    volts: SignalId,
    contact: SignalId,
    plugged: Arc<AtomicBool>,
}

fn rig(on_fault: &str) -> Rig {
    let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
    let text = common::cryo().replace("\"hold\"", &format!("\"{on_fault}\""));
    let devices = resolve_devices("cryo.toml", &text, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let plugged = Arc::new(AtomicBool::new(true));
    let backend = Pullable {
        sim: SimBackend::new(&bus, true),
        plugged: Arc::clone(&plugged),
    };
    let mut r = Rig {
        compressor: bus.signal("do.ch4").unwrap(),
        volts: description.signal("ao.ch1.value").unwrap(),
        contact: description.signal("relay.ch2").unwrap(),
        snap: Snapshot::for_description(&description),
        task: CyclicTask::with_devices(backend, &bus, &devices, 100.0),
        plugged,
    };
    r.play(ROOM, true);
    r
}

impl Rig {
    fn step(&mut self, commands: &[Command]) {
        self.task.step(
            commands.iter().copied().map(vc_api::Request::from),
            CycleStats::default(),
            &mut self.snap,
            &mut vc_api::Discard,
        );
    }

    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            self.step(&[]);
        }
    }

    fn send(&mut self, command: DeviceCommand) {
        self.step(&[Command::Device {
            device: DeviceId(0),
            command,
        }]);
    }

    /// Play the sensor's volts and the compressor's contact, and let them
    /// arrive.
    fn play(&mut self, volts: f32, contact: bool) {
        self.step(&[
            Command::SetAnalog {
                signal: self.volts,
                value: volts,
            },
            Command::SetDigital {
                signal: self.contact,
                mode: OutputMode::Manual { on: contact },
            },
        ]);
        self.steps(3);
    }

    fn pump(&self) -> CryoStatus {
        match self.snap.devices[0] {
            DeviceStatus::CryoPump(p) => p,
            other => panic!("not a cryo pump: {other:?}"),
        }
    }

    fn compressor_on(&self) -> bool {
        self.task.backend().sim.bus_output(self.compressor) != 0
    }

    fn cold(on_fault: &str) -> Rig {
        let mut r = rig(on_fault);
        r.send(DeviceCommand::Start);
        r.play(COLD, true);
        assert_eq!(r.pump().state, CryoState::Cold);
        assert!(r.compressor_on());
        r
    }

    fn faulted(&self, fault: CryoFault, runs_on: bool) {
        let p = self.pump();
        assert_eq!((p.state, p.fault), (CryoState::Fault, Some(fault)));
        assert_eq!(self.compressor_on(), runs_on);
        assert!(self.snap.devices[0].is_alarm());
    }
}

#[test]
fn volts_become_kelvin_through_the_curve() {
    let mut r = rig("hold");
    for (volts, kelvin, within) in [(ROOM, 290.0, 1.0), (WARM, 30.0, 0.5), (COLD, 15.0, 0.1)] {
        r.play(volts, true);
        let t = r.snap.devices[0].reading(Reading::Temperature).unwrap();
        assert!((t - kelvin).abs() < within, "{volts} V: {t} K");
    }
    assert_eq!(r.pump().state, CryoState::Off, "read and not judged");
    // A wire that is off: 0 V, hotter than the table's end.
    r.play(0.0, true);
    assert_eq!(r.pump().temperature, None);
    assert_eq!(r.pump().state, CryoState::Off);
}

#[test]
fn start_cools_to_cold_and_stop_is_off() {
    let mut r = rig("hold");
    r.send(DeviceCommand::Start);
    assert!(r.compressor_on());
    r.play(WARM, true);
    r.steps(50);
    assert_eq!(r.pump().state, CryoState::Cooling);
    r.play(COLD, true);
    let p = r.pump();
    assert_eq!(p.state, CryoState::Cold);
    assert!(p.last_cooldown.is_some());
    r.send(DeviceCommand::Stop);
    assert!(!r.compressor_on());
    assert_eq!(r.pump().state, CryoState::Off);
    assert_eq!(r.snap.rejected_commands, 0);
}

#[test]
fn never_cold_is_a_cooldown_timeout() {
    for (on_fault, runs_on) in [("hold", true), ("off", false)] {
        let mut r = rig(on_fault);
        r.send(DeviceCommand::Start);
        r.play(WARM, true);
        // 5 s.
        r.steps(490);
        assert_eq!(r.pump().state, CryoState::Cooling);
        r.steps(10);
        r.faulted(CryoFault::CooldownTimeout, runs_on);
    }
}

#[test]
fn a_cold_pump_that_warms_faults_and_reset_cools_it_again() {
    for (on_fault, runs_on, after) in [
        ("hold", true, CryoState::Cooling),
        ("off", false, CryoState::Off),
    ] {
        let mut r = Rig::cold(on_fault);
        r.play(WARM, true);
        assert_eq!(r.pump().state, CryoState::Cold, "within its time");
        r.steps(50);
        r.faulted(CryoFault::Warm, runs_on);
        let before = r.snap.rejected_commands;
        r.send(DeviceCommand::Stop);
        assert_eq!(r.snap.rejected_commands, before + 1, "refused in fault");
        r.send(DeviceCommand::Reset);
        assert_eq!(r.pump().state, after);
        assert_eq!(r.compressor_on(), runs_on, "Reset does not switch it");
    }
}

#[test]
fn a_dead_sensor_and_a_stopped_compressor_are_faults() {
    let mut r = Rig::cold("hold");
    r.play(0.0, true);
    r.faulted(CryoFault::IoInvalid, true);

    let mut r = Rig::cold("hold");
    r.play(COLD, false);
    assert_eq!(r.pump().state, CryoState::Cold, "within the filter");
    r.steps(50);
    r.faulted(CryoFault::CompressorLost, true);
}

/// The compressor is an output like any other (D202).
#[test]
fn all_off_a_lost_bus_and_the_end_stop_the_compressor() {
    let mut r = Rig::cold("hold");
    r.step(&[Command::AllOff]);
    r.steps(2);
    assert!(!r.compressor_on());
    assert_eq!(r.pump().state, CryoState::Off);

    // In a held fault too, and Reset then leaves it off.
    let mut r = Rig::cold("hold");
    r.play(WARM, true);
    r.steps(50);
    r.faulted(CryoFault::Warm, true);
    r.step(&[Command::AllOff]);
    r.steps(2);
    r.faulted(CryoFault::Warm, false);
    r.send(DeviceCommand::Reset);
    r.steps(2);
    assert!(!r.compressor_on());
    assert_eq!(r.pump().state, CryoState::Off);

    let mut r = Rig::cold("hold");
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(3);
    r.faulted(CryoFault::IoInvalid, false);
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(10);
    r.faulted(CryoFault::IoInvalid, false);
    r.send(DeviceCommand::Reset);
    r.steps(2);
    assert!(!r.compressor_on(), "it does not come back by itself");

    let mut r = Rig::cold("hold");
    r.task.shutdown_step(CycleStats::default(), &mut r.snap);
    assert!(!r.compressor_on(), "shutdown");
}

#[test]
fn its_interlock_blocks_start_and_never_stop() {
    common::interlock_blocks_and_releases(
        &common::cold_bench(),
        &common::with_bench_interlock(&common::cryo()),
        "di.ch8",
        DeviceCommand::Start,
        DeviceCommand::Stop,
    );
}

#[test]
fn it_stops_when_its_interlock_is_lost() {
    let text = common::with_bench_interlock(&common::cryo()) + "on_lost = \"cryo.stop\"\n";
    let bus = common::cold_bench();
    common::trip_sends_on_lost(&bus, &text, "di.ch8", &[], DeviceCommand::Start);
}
