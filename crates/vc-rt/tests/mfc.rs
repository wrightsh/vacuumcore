//! A mass flow controller in the cyclic task, on the simulator: the bench
//! loopback from `ao.ch1` to `ai.ch1` plays it, with a lag where a test
//! needs one.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vc_api::{BusState, Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, Snapshot};
use vc_config::{BENCH_MFC_CONFIG, BENCH_MFC_DEVICES, Catalogue, resolve, resolve_devices};
use vc_device::{BusDuration, BusTime, MfcFault, MfcState, MfcStatus};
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
    setpoint: usize,
    flow: usize,
    plugged: Arc<AtomicBool>,
}

/// The bench MFC, with the loopback lagging by `lag_ms` and the device
/// file's `on_fault` replaced by `on_fault`.
fn rig(lag_ms: u32, on_fault: &str) -> Rig {
    let text = BENCH_MFC_CONFIG.replace(
        "from = \"ao.flow\"\nto = \"ai.flow\"",
        &format!("from = \"ao.flow\"\nto = \"ai.flow\"\nlag_ms = {lag_ms}"),
    );
    let bus = resolve("bench-mfc.toml", &text, &Catalogue::builtin().unwrap()).unwrap();
    let devices_text = BENCH_MFC_DEVICES.replace("\"zero\"", &format!("\"{on_fault}\""));
    let devices = resolve_devices("mfc.toml", &devices_text, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let plugged = Arc::new(AtomicBool::new(true));
    let backend = Pullable {
        sim: SimBackend::new(&bus, true),
        plugged: Arc::clone(&plugged),
    };
    Rig {
        setpoint: bus.signal("ao.flow").unwrap(),
        flow: bus.signal("ai.flow").unwrap(),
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

    fn mfc(&self) -> MfcStatus {
        match self.snap.devices[0] {
            DeviceStatus::Mfc(m) => m,
            other => panic!("not an MFC: {other:?}"),
        }
    }

    /// The raw value on the setpoint wire.
    fn wire(&self) -> i32 {
        self.task.backend().sim.bus_output(self.setpoint)
    }

    fn force_flow(&mut self, raw: Option<i32>) {
        let flow = self.flow;
        self.task.backend_mut().sim.force_input(flow, raw);
    }
}

#[test]
fn a_setpoint_goes_out_on_the_wire_and_settles_through_the_lag() {
    let mut r = rig(300, "zero");
    r.steps(3);
    assert_eq!(r.mfc().state, MfcState::Idle);
    assert_eq!(r.wire(), 0);
    // 125 sccm of 500 is a quarter of 10 V.
    r.send(DeviceCommand::SetFlow(125.0));
    assert_eq!(r.wire(), 8192);
    assert_eq!(r.mfc().state, MfcState::Settling);
    // A 300 ms lag reaches 2 % of full scale (10 sccm of 125) in about
    // 2.5 time constants, then 200 ms in the band settles it.
    r.steps(150);
    let m = r.mfc();
    assert_eq!(m.state, MfcState::Controlling);
    let settled = m.last_settle.unwrap();
    assert!(
        settled > BusDuration::from_millis(500) && settled < BusDuration::from_millis(1100),
        "{settled:?}"
    );
    assert!((m.flow.unwrap() - 125.0).abs() < 1.0, "{:?}", m.flow);
}

#[test]
fn a_flow_that_never_comes_is_a_settle_timeout_and_reset_leaves_it_idle() {
    let mut r = rig(0, "zero");
    r.steps(3);
    r.force_flow(Some(0));
    r.send(DeviceCommand::SetFlow(250.0));
    // 3 s settle timeout at 10 ms a cycle.
    r.steps(299);
    assert_eq!(r.mfc().state, MfcState::Settling);
    r.steps(2);
    let m = r.mfc();
    assert_eq!(
        (m.state, m.fault),
        (MfcState::Fault, Some(MfcFault::SettleTimeout))
    );
    assert_eq!(r.wire(), 0, "on_fault zero");
    assert!(r.snap.devices[0].is_alarm());

    let before = r.snap.rejected_commands;
    r.send(DeviceCommand::SetFlow(100.0));
    assert_eq!(r.snap.rejected_commands, before + 1, "refused in fault");
    r.send(DeviceCommand::Reset);
    let m = r.mfc();
    assert_eq!((m.state, m.setpoint), (MfcState::Idle, 0.0));
    assert_eq!(r.snap.rejected_commands, before + 1);
}

#[test]
fn a_flow_that_drifts_is_a_deviation_and_hold_keeps_the_setpoint() {
    let mut r = rig(0, "hold");
    r.steps(3);
    r.send(DeviceCommand::SetFlow(250.0));
    r.steps(30);
    assert_eq!(r.mfc().state, MfcState::Controlling);
    // The flow drops to a fifth: out of tolerance, a fault after 1 s.
    r.force_flow(Some(6553));
    r.steps(99);
    assert_eq!(r.mfc().state, MfcState::Controlling);
    r.steps(3);
    let m = r.mfc();
    assert_eq!(
        (m.state, m.fault),
        (MfcState::Fault, Some(MfcFault::Deviation))
    );
    assert_eq!(r.wire(), 16384, "held at 250 sccm");
    // "All off" zeroes it even so.
    r.step(&[Command::AllOff]);
    r.steps(2);
    assert_eq!(r.wire(), 0);
}

#[test]
fn not_a_number_is_rejected_and_counted() {
    let mut r = rig(0, "zero");
    r.steps(3);
    r.send(DeviceCommand::SetFlow(100.0));
    r.steps(2);
    let before = r.snap.rejected_commands;
    r.send(DeviceCommand::SetFlow(f32::NAN));
    r.steps(1);
    assert_eq!(r.snap.rejected_commands, before + 1);
    assert_eq!(r.mfc().setpoint, 100.0);
}

#[test]
fn a_setpoint_above_full_scale_is_clamped() {
    let mut r = rig(0, "zero");
    r.steps(3);
    r.send(DeviceCommand::SetFlow(9000.0));
    assert_eq!(r.mfc().setpoint, 500.0);
    assert_eq!(r.wire(), 32767);
}

#[test]
fn bus_loss_zeroes_the_setpoint_and_faults_a_flowing_mfc() {
    let mut r = rig(0, "hold");
    r.steps(3);
    r.send(DeviceCommand::SetFlow(250.0));
    r.steps(30);
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(3);
    let m = r.mfc();
    assert_eq!(
        (m.state, m.fault),
        (MfcState::Fault, Some(MfcFault::IoInvalid))
    );
    assert_eq!(r.wire(), 0, "zero even with hold");
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(5);
    assert_eq!(r.wire(), 0, "and it comes back zero");
}

// Interlocks (Goal 6): a flow is blocked, Flow off never is.

#[test]
fn the_bench_mfc_interlock_blocks_a_flow_and_never_zero() {
    common::interlock_blocks_and_releases(
        BENCH_MFC_CONFIG,
        &common::with_bench_interlock(BENCH_MFC_DEVICES),
        "di.ch8",
        DeviceCommand::SetFlow(100.0),
        DeviceCommand::SetFlow(0.0),
    );
}

// Trips (Goal 8): losing the input sets the flow to zero.

#[test]
fn the_bench_mfc_flow_goes_to_zero_when_its_interlock_is_lost() {
    let text = common::with_bench_interlock(BENCH_MFC_DEVICES) + "on_lost = \"mfc.set_flow\"\n";
    common::trip_sends_on_lost(
        BENCH_MFC_CONFIG,
        &text,
        "di.ch8",
        &[],
        DeviceCommand::SetFlow(100.0),
    );
}

/// D173: a flow held on in a fault goes to zero with the interlock.
#[test]
fn a_flow_held_in_a_fault_goes_to_zero_when_its_interlock_is_lost() {
    let text = common::with_bench_interlock(BENCH_MFC_DEVICES) + "on_lost = \"mfc.set_flow\"\n";
    let bus = resolve("bus.toml", BENCH_MFC_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("mfc.toml", &text.replace("\"zero\"", "\"hold\""), &bus).unwrap();
    let mut snap = Snapshot::for_description(&describe_with_devices(&bus, &devices));
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let [setpoint, flow, ok] = ["ao.flow", "ai.flow", "di.ch8"].map(|n| bus.signal(n).unwrap());
    let mut steps = |task: &mut CyclicTask<SimBackend>, commands: &[Command], n: u32| {
        for i in 0..n {
            let now = if i == 0 { commands } else { &[] };
            task.step(
                now.iter().copied().map(vc_api::Request::from),
                CycleStats::default(),
                &mut snap,
                &mut vc_api::Discard,
            );
        }
        let DeviceStatus::Mfc(m) = snap.devices[0] else {
            panic!("not an MFC");
        };
        (m, snap.raw[setpoint])
    };
    task.backend_mut().force_input(ok, Some(1));
    steps(&mut task, &[], 3);
    let set = Command::Device {
        device: DeviceId(0),
        command: DeviceCommand::SetFlow(250.0),
    };
    assert_eq!(steps(&mut task, &[set], 30).0.state, MfcState::Controlling);
    task.backend_mut().force_input(flow, Some(0));
    let (m, raw) = steps(&mut task, &[], 110);
    assert_eq!((m.fault, raw), (Some(MfcFault::Deviation), 16384), "held");
    task.backend_mut().force_input(ok, Some(0));
    let (m, raw) = steps(&mut task, &[], 3);
    assert_eq!((m.state, m.output, raw), (MfcState::Fault, 0.0, 0));
}

/// A setpoint sent while the terminal flags the readback faults the MFC and
/// never reaches the output, also with `hold` (D174).
#[test]
fn a_setpoint_sent_with_a_flagged_readback_does_not_reach_the_output() {
    for on_fault in ["zero", "hold"] {
        let mut r = rig(0, on_fault);
        let bus = resolve(
            "bench-mfc.toml",
            BENCH_MFC_CONFIG,
            &Catalogue::builtin().unwrap(),
        )
        .unwrap();
        let error = bus.signal("ai.ch1.error").unwrap();
        r.steps(3);
        r.task.backend_mut().sim.force_input(error, Some(1));
        r.send(DeviceCommand::SetFlow(250.0));
        r.steps(3);
        let m = r.mfc();
        assert_eq!(
            (m.state, m.fault, m.output),
            (MfcState::Fault, Some(MfcFault::IoInvalid), 0.0),
            "{on_fault}"
        );
        assert_eq!(r.task.backend().sim.bus_output(r.setpoint), 0, "{on_fault}");
    }
}
