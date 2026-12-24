//! A throttle valve in the cyclic task, on the demo tool's simulated
//! chamber (Goal 11, D124): the simulated 153E closes its own loop on the
//! chamber's pressure, which follows the argon flow and how far the valve
//! lets the turbo pump.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vc_api::{
    BusState, Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, IoDescription, Snapshot,
};
use vc_config::{Catalogue, DEMO_BUS, DEMO_DEVICES, resolve, resolve_devices};
use vc_device::{BusTime, ThrottleValveFault, ThrottleValveState, ThrottleValveStatus};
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
    description: IoDescription,
    bus: vc_config::ResolvedBus,
    plugged: Arc<AtomicBool>,
}

/// The demo tool with its chamber already at base pressure.
fn rig() -> Rig {
    let text = DEMO_BUS.replace("leak = 2.5e-3", "leak = 2.5e-3\nstart = 1e-5");
    let bus = resolve("bus.toml", &text, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let plugged = Arc::new(AtomicBool::new(true));
    let backend = Pullable {
        sim: SimBackend::new(&bus, true),
        plugged: Arc::clone(&plugged),
    };
    let mut r = Rig {
        snap: Snapshot::for_description(&description),
        task: CyclicTask::with_devices(backend, &bus, &devices, 100.0),
        description,
        bus,
        plugged,
    };
    r.steps(3);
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

    fn id(&self, name: &str) -> DeviceId {
        let n = self
            .description
            .devices
            .iter()
            .position(|d| d.name == name)
            .unwrap_or_else(|| panic!("no device {name}"));
        DeviceId(n as u16)
    }

    fn send(&mut self, name: &str, command: DeviceCommand) {
        let device = self.id(name);
        self.step(&[Command::Device { device, command }]);
    }

    fn apc(&self) -> ThrottleValveStatus {
        match self.snap.devices[self.id("chamber.apc").index()] {
            DeviceStatus::ThrottleValve(s) => s,
            other => panic!("not a throttle valve: {other:?}"),
        }
    }

    fn signal(&self, name: &str) -> usize {
        self.bus.signal(name).unwrap()
    }

    /// The set point's raw value and the two lines, as on the wire.
    fn wire(&self) -> (i32, bool, bool) {
        let sim = &self.task.backend().sim;
        (
            sim.bus_output(self.signal("ao_rf.apc_setpoint")),
            sim.bus_output(self.signal("do_h2.apc_open")) != 0,
            sim.bus_output(self.signal("do_h2.apc_close")) != 0,
        )
    }

    fn force(&mut self, name: &str, raw: Option<i32>) {
        let signal = self.signal(name);
        self.task.backend_mut().sim.force_input(signal, raw);
    }

    /// Gate and foreline open, the turbo at speed, argon flowing at
    /// `sccm` into the chamber.
    fn pumping_argon(&mut self, sccm: f32) {
        self.send("chamber.v_fore", DeviceCommand::Open);
        self.send("chamber.v_gate", DeviceCommand::Open);
        self.send("chamber.tmp", DeviceCommand::Start);
        self.steps(700);
        let tmp = self.snap.devices[self.id("chamber.tmp").index()];
        assert!(
            matches!(tmp, DeviceStatus::TurboPump(s) if s.state == vc_device::TurboState::AtSpeed),
            "{tmp:?}"
        );
        self.send("chamber.v_ar", DeviceCommand::Open);
        self.send("chamber.mfc_ar", DeviceCommand::SetFlow(sccm));
        self.steps(150);
    }

    /// Step until the valve is in `state`, at most `max` cycles; the
    /// cycles it took.
    fn until(&mut self, state: ThrottleValveState, max: usize) -> usize {
        for n in 0..max {
            if self.apc().state == state {
                return n;
            }
            self.step(&[]);
        }
        panic!("not {state:?} after {max} cycles: {:?}", self.apc());
    }
}

#[test]
fn it_starts_idle_with_every_output_off() {
    let mut r = rig();
    let s = r.apc();
    assert_eq!((s.state, s.setpoint), (ThrottleValveState::Idle, None));
    assert_eq!(r.wire(), (0, false, false));
    // Left to itself with a 0 V set point, the simulated valve opens, and
    // VacuumCore only watches: still Idle. What the real one does is a
    // bench check (step 11.3).
    r.steps(300);
    let s = r.apc();
    assert_eq!(
        (s.state, s.position),
        (ThrottleValveState::Idle, Some(100.0))
    );
    assert_eq!(r.wire(), (0, false, false));
}

#[test]
fn the_chamber_holds_a_set_pressure_and_a_new_one() {
    let mut r = rig();
    r.pumping_argon(100.0);
    // 20 mTorr of a 1000 mTorr transducer is 2 % of 10 V.
    r.send("chamber.apc", DeviceCommand::SetPressure(20.0));
    assert_eq!(r.wire(), (655, false, false));
    assert_eq!(r.apc().state, ThrottleValveState::Settling);
    let took = r.until(ThrottleValveState::Controlling, 1000);
    assert!(took < 600, "settled in {took} cycles");
    // It holds: ten seconds on, still controlling, within 5 %.
    r.steps(1000);
    let s = r.apc();
    assert_eq!(s.state, ThrottleValveState::Controlling);
    let p = s.pressure.unwrap();
    assert!((p - 20.0).abs() <= 1.0, "{p}");
    let open = s.position.unwrap();
    assert!((5.0..95.0).contains(&open), "part open: {open}");
    // The chamber's own gauge agrees.
    let g = match r.snap.devices[r.id("chamber.g_chamber").index()] {
        DeviceStatus::Gauge(g) => g.pressure.unwrap(),
        other => panic!("{other:?}"),
    };
    assert!((g - 0.02).abs() < 0.002, "{g}");

    // Higher: the valve closes further and settles again.
    r.send("chamber.apc", DeviceCommand::SetPressure(50.0));
    assert_eq!(r.apc().state, ThrottleValveState::Settling);
    r.until(ThrottleValveState::Controlling, 1000);
    r.steps(500);
    let s = r.apc();
    assert!((s.pressure.unwrap() - 50.0).abs() <= 2.5, "{s:?}");
    assert!(s.position.unwrap() < open, "{s:?}");
}

#[test]
fn open_and_close_drive_their_lines_to_the_limit_switches() {
    let mut r = rig();
    r.send("chamber.apc", DeviceCommand::Open);
    assert_eq!(r.wire(), (0, true, false));
    // 1.5 s end to end.
    let took = r.until(ThrottleValveState::Open, 300);
    assert!((140..=170).contains(&took), "{took}");
    let s = r.apc();
    assert_eq!(s.position, Some(100.0));
    assert_eq!(r.wire(), (0, true, false), "held open");

    r.send("chamber.apc", DeviceCommand::Close);
    assert_eq!(r.wire(), (0, false, true));
    r.until(ThrottleValveState::Closed, 300);
    assert_eq!(r.apc().position, Some(0.0));
}

#[test]
fn a_set_point_of_zero_opens_the_valve() {
    let mut r = rig();
    r.pumping_argon(100.0);
    r.send("chamber.apc", DeviceCommand::SetPressure(0.0));
    assert_eq!(r.wire(), (0, true, false));
    r.until(ThrottleValveState::Controlling, 300);
    r.steps(500);
    let s = r.apc();
    assert_eq!(s.state, ThrottleValveState::Controlling);
    assert_eq!(s.position, Some(100.0));
}

#[test]
fn a_pressure_held_away_is_a_deviation_with_every_output_off() {
    let mut r = rig();
    r.pumping_argon(100.0);
    r.send("chamber.apc", DeviceCommand::SetPressure(20.0));
    r.until(ThrottleValveState::Controlling, 1000);
    // The transducer reads 100 mTorr: out of tolerance, a fault after 2 s.
    r.force("ai_apc.pressure", Some(3277));
    r.steps(195);
    assert_eq!(r.apc().state, ThrottleValveState::Controlling);
    r.steps(10);
    let s = r.apc();
    assert_eq!(
        (s.state, s.fault),
        (
            ThrottleValveState::Fault,
            Some(ThrottleValveFault::Deviation)
        )
    );
    assert_eq!(r.wire(), (0, false, false));
    assert!(r.snap.devices[r.id("chamber.apc").index()].is_alarm());
    r.force("ai_apc.pressure", None);
    r.send("chamber.apc", DeviceCommand::Reset);
    assert_eq!(r.apc().state, ThrottleValveState::Idle);
}

#[test]
fn a_limit_switch_that_never_comes_is_a_travel_timeout() {
    let mut r = rig();
    r.force("di_rf.apc_open", Some(0));
    r.send("chamber.apc", DeviceCommand::Open);
    // 3 s at 10 ms a cycle.
    r.steps(295);
    assert_eq!(r.apc().state, ThrottleValveState::Opening);
    r.steps(10);
    let s = r.apc();
    assert_eq!(
        (s.state, s.fault),
        (
            ThrottleValveState::Fault,
            Some(ThrottleValveFault::TravelTimeout)
        )
    );
    assert_eq!(r.wire(), (0, false, false));
}

#[test]
fn all_off_turns_every_output_off_and_leaves_it_idle() {
    let mut r = rig();
    r.pumping_argon(100.0);
    r.send("chamber.apc", DeviceCommand::SetPressure(20.0));
    r.steps(20);
    assert_ne!(r.wire().0, 0);
    r.step(&[Command::AllOff]);
    assert_eq!(r.wire(), (0, false, false));
    r.steps(2);
    assert_eq!(r.apc().state, ThrottleValveState::Idle);
    r.send("chamber.apc", DeviceCommand::Close);
    r.step(&[Command::AllOff]);
    assert_eq!(r.wire(), (0, false, false));
}

#[test]
fn a_lost_bus_faults_it_with_every_output_off() {
    let mut r = rig();
    r.send("chamber.apc", DeviceCommand::Open);
    r.steps(5);
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(3);
    let s = r.apc();
    assert_eq!(
        (s.state, s.fault),
        (
            ThrottleValveState::Fault,
            Some(ThrottleValveFault::IoInvalid)
        )
    );
    assert_eq!(r.wire(), (0, false, false));
}

/// The bench file's interlock (Goal 6, the add-device skill, section 6):
/// apc.open is refused while di.ch8 is off, and so is a set point of zero,
/// which opens the valve with the same line; close is not.
#[test]
fn the_bench_interlock_blocks_open_and_releases() {
    use vc_config::{BENCH_APC_CONFIG, BENCH_APC_DEVICES};
    for opens in [DeviceCommand::Open, DeviceCommand::SetPressure(0.0)] {
        common::interlock_blocks_and_releases(
            BENCH_APC_CONFIG,
            &common::with_bench_interlock(BENCH_APC_DEVICES),
            "di.ch8",
            opens,
            DeviceCommand::Close,
        );
    }
}
