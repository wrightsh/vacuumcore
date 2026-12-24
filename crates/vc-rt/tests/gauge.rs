//! A pressure gauge in the cyclic task, on the simulator: `ao.ch2` plays it
//! through the bench loopback to `ai.ch2`.

#![allow(clippy::unwrap_used)] // test helpers

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vc_api::{
    BusState, Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, SignalId, Snapshot,
};
use vc_config::{BENCH_CONFIG, BENCH_GAUGE_DEVICES, Catalogue, resolve, resolve_devices};
use vc_device::{BusTime, GaugeState, GaugeStatus};
use vc_io::{IoBackend, describe_with_devices};
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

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
    out: SignalId,
    plugged: Arc<AtomicBool>,
}

fn rig() -> Rig {
    let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("gauge.toml", BENCH_GAUGE_DEVICES, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let plugged = Arc::new(AtomicBool::new(true));
    let backend = Pullable {
        sim: SimBackend::new(&bus, true),
        plugged: Arc::clone(&plugged),
    };
    Rig {
        out: description.signal("ao.ch2.value").unwrap(),
        snap: Snapshot::for_description(&description),
        task: CyclicTask::with_devices(backend, &bus, &devices, 100.0),
        plugged,
    }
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

    fn volts(&mut self, value: f32) {
        self.step(&[Command::SetAnalog {
            signal: self.out,
            value,
        }]);
        self.step(&[]);
        self.step(&[]);
    }

    fn gauge(&self) -> GaugeStatus {
        match self.snap.devices[0] {
            DeviceStatus::Gauge(g) => g,
            other => panic!("not a gauge: {other:?}"),
        }
    }
}

#[test]
fn the_gauge_follows_its_input_through_every_state() {
    let mut r = rig();
    for (volts, expected) in [(3.0_f32, 1e-3_f32), (4.0, 1e-2), (6.0, 1.0), (7.0, 10.0)] {
        r.volts(volts);
        let g = r.gauge();
        assert_eq!(g.state, GaugeState::Ok, "{volts} V");
        let ratio = g.pressure.unwrap() / expected;
        assert!(
            (ratio - 1.0).abs() < 0.01,
            "{volts} V reads {:?}",
            g.pressure
        );
    }
    r.volts(1.0);
    assert_eq!(
        (r.gauge().state, r.gauge().pressure),
        (GaugeState::UnderRange, Some(1e-4))
    );
    r.volts(9.0);
    assert_eq!(
        (r.gauge().state, r.gauge().pressure),
        (GaugeState::OverRange, Some(100.0))
    );
}

#[test]
fn a_lost_bus_makes_it_invalid_and_it_recovers_by_itself() {
    let mut r = rig();
    r.volts(6.0);
    r.plugged.store(false, Ordering::Relaxed);
    r.step(&[]);
    r.step(&[]);
    assert_eq!(
        r.gauge().state,
        GaugeState::Ok,
        "a short glitch changes nothing"
    );
    r.step(&[]);
    assert_eq!(
        (r.gauge().state, r.gauge().pressure),
        (GaugeState::Invalid, None)
    );
    assert!(!r.snap.devices[0].is_fault(), "a reading, not a fault");

    // The bus switched the output off, so it comes back reading 0 V.
    r.plugged.store(true, Ordering::Relaxed);
    r.step(&[]);
    r.step(&[]);
    assert_eq!(r.gauge().state, GaugeState::UnderRange);
    r.volts(6.0);
    assert_eq!(r.gauge().state, GaugeState::Ok);
}

#[test]
fn a_gauge_takes_no_commands() {
    let mut r = rig();
    r.step(&[]);
    let before = r.snap.rejected_commands;
    r.step(&[Command::Device {
        device: DeviceId(0),
        command: DeviceCommand::Reset,
    }]);
    assert_eq!(r.snap.rejected_commands, before + 1);
    // "All off" reaches every device and is not a mistake.
    r.step(&[Command::AllOff]);
    r.step(&[]);
    assert_eq!(r.snap.rejected_commands, before + 1);
}
