//! An RF generator in the cyclic task, on the simulator, wired as on the
//! bench: the analog loopback plays forward power, `ao.reflected_play`
//! plays reflected power, and the relays play the status contacts
//! (`relay.ch1` RF status, `relay.ch2` AC on, `relay.ch3` overtemp,
//! `relay.ch4` at limit).
//!
//! Every fault, and every way out, must leave RF off and the setpoint at
//! zero on the wire.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use vc_api::{
    BusState, Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, OutputMode, SignalId,
    Snapshot,
};
use vc_config::{BENCH_RF_CONFIG, BENCH_RF_DEVICES, Catalogue, resolve, resolve_devices};
use vc_device::{BusTime, RfFault, RfState, RfStatus};
use vc_io::{IoBackend, describe_with_devices};
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

struct Pullable {
    sim: SimBackend,
    plugged: Arc<AtomicBool>,
    /// RF on and the setpoint, as last sent, readable after the task is
    /// dropped.
    sent: Arc<[AtomicI32; 2]>,
    watch: [usize; 2],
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
        for (slot, signal) in self.sent.iter().zip(self.watch) {
            slot.store(self.sim.bus_output(signal), Ordering::Relaxed);
        }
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
    rf_on: usize,
    setpoint: usize,
    mode: usize,
    reflected: SignalId,
    relays: [SignalId; 4],
    plugged: Arc<AtomicBool>,
    sent: Arc<[AtomicI32; 2]>,
}

fn rig() -> Rig {
    let bus = resolve(
        "bench-rf.toml",
        BENCH_RF_CONFIG,
        &Catalogue::builtin().unwrap(),
    )
    .unwrap();
    let devices = resolve_devices("rf.toml", BENCH_RF_DEVICES, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let plugged = Arc::new(AtomicBool::new(true));
    let sent = Arc::new([AtomicI32::new(0), AtomicI32::new(0)]);
    let (rf_on, setpoint) = (
        bus.signal("do.ch5").unwrap(),
        bus.signal("ao.setpoint").unwrap(),
    );
    let backend = Pullable {
        sim: SimBackend::new(&bus, true),
        plugged: Arc::clone(&plugged),
        sent: Arc::clone(&sent),
        watch: [rf_on, setpoint],
    };
    let relay = |n: u8| description.signal(&format!("relay.ch{n}")).unwrap();
    let mut r = Rig {
        rf_on,
        setpoint,
        mode: bus.signal("do.ch6").unwrap(),
        sent,
        reflected: description.signal("ao.reflected_play").unwrap(),
        relays: [relay(1), relay(2), relay(3), relay(4)],
        snap: Snapshot::for_description(&description),
        task: CyclicTask::with_devices(backend, &bus, &devices, 100.0),
        plugged,
    };
    r.steps(3);
    // AC on, as a healthy generator says.
    r.contacts(false, true, false, false);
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

    fn rf(&self) -> RfStatus {
        match self.snap.devices[0] {
            DeviceStatus::RfGenerator(s) => s,
            other => panic!("not an RF generator: {other:?}"),
        }
    }

    /// RF on and the setpoint, as last sent on the bus.
    fn wire(&self) -> (bool, i32) {
        let sim = &self.task.backend().sim;
        (
            sim.bus_output(self.rf_on) != 0,
            sim.bus_output(self.setpoint),
        )
    }

    /// 500 W, RF on, RF status played: On.
    fn on_at_500(&mut self) {
        self.send(DeviceCommand::SetPower(500.0));
        self.send(DeviceCommand::RfOn);
        self.contacts(true, true, false, false);
        self.steps(5);
        assert_eq!(self.rf().state, RfState::On, "{:?}", self.rf());
    }

    fn assert_off_in(&self, cause: RfFault) {
        let s = self.rf();
        assert_eq!((s.state, s.fault), (RfState::Fault, Some(cause)));
        assert_eq!(
            self.wire(),
            (false, 0),
            "RF off and no setpoint in {cause:?}"
        );
    }
}

#[test]
fn set_power_then_rf_on_ramps_to_on_with_the_setpoint_on_the_wire() {
    let mut r = rig();
    r.send(DeviceCommand::SetPower(500.0));
    assert_eq!(r.wire(), (false, 0), "stored only");
    r.send(DeviceCommand::RfOn);
    // 500 W of 1250 is 4 V.
    assert_eq!(r.wire(), (true, 13107));
    assert_eq!(r.rf().state, RfState::Ramping, "waiting for RF status");
    r.contacts(true, true, false, false);
    r.steps(3);
    let s = r.rf();
    assert_eq!(s.state, RfState::On);
    assert!((s.forward.unwrap() - 500.0).abs() < 1.0, "{:?}", s.forward);
    assert!(s.last_ramp.is_some());
    r.send(DeviceCommand::RfOff);
    assert_eq!(r.wire(), (false, 0));
    assert_eq!((r.rf().state, r.rf().setpoint), (RfState::Off, 500.0));
}

#[test]
fn no_rf_status_is_a_ramp_timeout() {
    let mut r = rig();
    r.send(DeviceCommand::SetPower(500.0));
    r.send(DeviceCommand::RfOn);
    r.steps(302);
    r.assert_off_in(RfFault::RampTimeout);
}

#[test]
fn high_reflected_power_faults() {
    let mut r = rig();
    r.on_at_500();
    r.reflect(150.0);
    r.steps(45);
    assert_eq!(r.rf().state, RfState::On);
    r.steps(10);
    r.assert_off_in(RfFault::ReflectedHigh);
}

#[test]
fn rf_status_lost_faults() {
    let mut r = rig();
    r.on_at_500();
    r.contacts(false, true, false, false);
    r.steps(8);
    r.assert_off_in(RfFault::RfLost);
}

#[test]
fn overtemperature_faults_even_with_rf_off() {
    let mut r = rig();
    r.on_at_500();
    r.contacts(true, true, true, false);
    r.steps(8);
    r.assert_off_in(RfFault::Overtemp);
    let mut r = rig();
    r.contacts(false, true, true, false);
    r.steps(8);
    r.assert_off_in(RfFault::Overtemp);
}

#[test]
fn ac_dropping_with_rf_on_is_not_ready() {
    let mut r = rig();
    r.on_at_500();
    r.contacts(true, false, false, false);
    r.steps(8);
    r.assert_off_in(RfFault::NotReady);
}

#[test]
fn reset_leaves_it_off_at_zero_watts() {
    let mut r = rig();
    r.on_at_500();
    r.contacts(false, true, false, false);
    r.steps(8);
    let before = r.snap.rejected_commands;
    r.send(DeviceCommand::RfOn);
    assert_eq!(r.snap.rejected_commands, before + 1, "refused in fault");
    r.send(DeviceCommand::Reset);
    let s = r.rf();
    assert_eq!((s.state, s.setpoint), (RfState::Off, 0.0));
    // RF on now is at 0 W: on, with no setpoint on the wire.
    r.send(DeviceCommand::RfOn);
    assert_eq!(r.snap.rejected_commands, before + 1);
    assert_eq!(r.wire(), (true, 0));
    assert_eq!(r.rf().state, RfState::On);
}

#[test]
fn the_regulation_output_follows_the_mode_and_only_changes_with_rf_off() {
    let mut r = rig();
    let mode = |r: &Rig| r.task.backend().sim.bus_output(r.mode) != 0;
    assert!(!mode(&r), "forward at startup");
    r.send(DeviceCommand::SetMode(vc_device::RfMode::Load));
    assert!(mode(&r));
    r.on_at_500();
    let before = r.snap.rejected_commands;
    r.send(DeviceCommand::SetMode(vc_device::RfMode::Forward));
    assert_eq!(r.snap.rejected_commands, before + 1, "not with RF on");
    assert!(mode(&r));
    // A fault returns it to forward.
    r.contacts(false, true, false, false);
    r.steps(8);
    assert_eq!(r.rf().state, RfState::Fault);
    assert!(!mode(&r));
}

#[test]
fn all_off_switches_rf_off() {
    let mut r = rig();
    r.on_at_500();
    r.step(&[Command::AllOff]);
    assert_eq!(r.wire(), (false, 0), "in the same cycle");
    r.steps(2);
    assert_eq!(r.rf().state, RfState::Off);
}

/// Every output goes to its safe value and stays there until it is
/// commanded again (D24), the regulation output too (D175).
#[test]
fn all_off_and_a_lost_bus_switch_the_regulation_output_off() {
    let mode = |r: &Rig| r.task.backend().sim.bus_output(r.mode) != 0;
    let mut r = rig();
    r.send(DeviceCommand::SetMode(vc_device::RfMode::Load));
    assert!(mode(&r));
    r.step(&[Command::AllOff]);
    assert!(!mode(&r), "in the same cycle");
    r.steps(3);
    assert!(!mode(&r));

    r.send(DeviceCommand::SetMode(vc_device::RfMode::Load));
    assert!(mode(&r));
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(3);
    assert!(!mode(&r), "the bus is lost");
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(5);
    assert!(!mode(&r), "and back");
    assert_eq!(r.rf().state, RfState::Off);
}

/// Setting the power again does not put the fault off (D175).
#[test]
fn high_reflected_power_faults_while_the_power_is_set_again() {
    let mut r = rig();
    r.on_at_500();
    r.reflect(150.0);
    // Every 200 ms; the time is 500 ms.
    for _ in 0..2 {
        r.steps(19);
        r.send(DeviceCommand::SetPower(500.0));
        assert_eq!(r.rf().state, RfState::On);
    }
    r.steps(15);
    r.assert_off_in(RfFault::ReflectedHigh);
}

#[test]
fn bus_loss_faults_it_with_rf_off() {
    let mut r = rig();
    r.on_at_500();
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(3);
    r.assert_off_in(RfFault::IoInvalid);
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(5);
    assert_eq!(r.wire(), (false, 0), "and it comes back off");
}

#[test]
fn shutdown_and_drop_leave_rf_off() {
    let mut r = rig();
    r.on_at_500();
    r.task.shutdown_step(CycleStats::default(), &mut r.snap);
    assert_eq!(r.wire(), (false, 0), "shutdown cycle");

    // Dropping the task, as a panic unwinding through it would, writes
    // the safe values and sends them.
    let mut r = rig();
    r.on_at_500();
    let sent = Arc::clone(&r.sent);
    assert_ne!(sent[0].load(Ordering::Relaxed), 0, "RF was on");
    drop(r);
    assert_eq!(
        (
            sent[0].load(Ordering::Relaxed),
            sent[1].load(Ordering::Relaxed)
        ),
        (0, 0),
        "dropped"
    );
}

// Interlocks (Goal 6): RF on is blocked, RF off never is.

#[test]
fn the_bench_rf_interlock_blocks_rf_on_and_never_rf_off() {
    common::interlock_blocks_and_releases(
        BENCH_RF_CONFIG,
        &common::with_bench_interlock(BENCH_RF_DEVICES),
        "di.ch1",
        DeviceCommand::RfOn,
        DeviceCommand::RfOff,
    );
}

// Trips (Goal 8): losing the input turns RF off.

#[test]
fn the_bench_rf_goes_off_when_its_interlock_is_lost() {
    let text = common::with_bench_interlock(BENCH_RF_DEVICES) + "on_lost = \"rf.off\"\n";
    common::trip_sends_on_lost(
        BENCH_RF_CONFIG,
        &text,
        "di.ch1",
        &[DeviceCommand::SetPower(500.0)],
        DeviceCommand::RfOn,
    );
}
