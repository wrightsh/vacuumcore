//! An RF match in the cyclic task, on the bench set-up whose wires play one
//! (Goal 19, D192 to D195): the hold relay, the two set positions, and the
//! positions that follow them.

#![allow(clippy::unwrap_used)] // test helpers

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use vc_api::{BusState, Command, CycleStats, DeviceCommand as C, DeviceId, DeviceStatus, Snapshot};
use vc_config::{BENCH_MATCH_CONFIG, BENCH_MATCH_DEVICES, Catalogue, resolve, resolve_devices};
use vc_device::{BusTime, RfMatchFault as F, RfMatchState as S, RfMatchStatus};
use vc_io::{IoBackend, describe_with_devices};
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

struct Pullable {
    sim: SimBackend,
    plugged: Arc<AtomicBool>,
    /// Hold and the two set positions, as last sent, readable after the
    /// task is dropped.
    sent: Arc<[AtomicI32; 3]>,
    watch: [Option<usize>; 3],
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
            if let Some(signal) = signal {
                slot.store(self.sim.bus_output(signal), Ordering::Relaxed);
            }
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
    bus: vc_config::ResolvedBus,
    plugged: Arc<AtomicBool>,
    sent: Arc<[AtomicI32; 3]>,
}

/// An EL3064 for the readings the bench does not wire.
const MORE: &str = "\n[[slave]]\nposition = 6\ntype = \"EL3064\"\nname = \"ai2\"\n";

fn rig_on(devices: &str) -> Rig {
    let text = format!("{BENCH_MATCH_CONFIG}{MORE}");
    let bus = resolve("match.toml", &text, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let plugged = Arc::new(AtomicBool::new(true));
    let sent = Arc::new([const { AtomicI32::new(-1) }; 3]);
    let backend = Pullable {
        sim: SimBackend::new(&bus, true),
        plugged: Arc::clone(&plugged),
        sent: Arc::clone(&sent),
        watch: ["relay.ch1", "ao.load", "ao.tune"].map(|n| bus.signal(n)),
    };
    let mut r = Rig {
        snap: Snapshot::for_description(&description),
        task: CyclicTask::with_devices(backend, &bus, &devices, 100.0),
        bus,
        plugged,
        sent,
    };
    r.steps(3);
    r
}

fn rig() -> Rig {
    rig_on(BENCH_MATCH_DEVICES)
}

const OFF: (bool, i32, i32) = (false, 0, 0);
/// The bench presets, 40 % and 60 %.
const HELD: (bool, i32, i32) = (true, 13107, 19660);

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

    fn send(&mut self, command: C) {
        let device = DeviceId(0);
        self.step(&[Command::Device { device, command }]);
    }

    fn status(&self) -> RfMatchStatus {
        match self.snap.devices[0] {
            DeviceStatus::RfMatch(s) => s,
            other => panic!("not a match: {other:?}"),
        }
    }

    fn wire(&self) -> (bool, i32, i32) {
        let [hold, load, tune] = [0, 1, 2].map(|n| self.sent[n].load(Ordering::Relaxed));
        (hold != 0, load, tune)
    }

    fn force(&mut self, name: &str, raw: Option<i32>) {
        let signal = self.bus.signal(name).unwrap();
        self.task.backend_mut().sim.force_input(signal, raw);
    }

    fn held(&mut self) {
        self.send(C::MatchHold);
        self.steps(5);
        assert_eq!((self.status().state, self.wire()), (S::Holding, HELD));
    }

    fn assert_fault(&self, cause: F) {
        let s = self.status();
        assert_eq!((s.state, s.fault), (S::Fault, Some(cause)));
        assert_eq!(self.wire(), OFF, "{cause:?}");
        assert!(self.snap.devices[0].is_alarm());
    }
}

#[test]
fn it_starts_in_auto_with_every_output_off() {
    let mut r = rig();
    r.steps(300);
    let s = r.status();
    assert_eq!((s.state, r.wire()), (S::Auto, OFF));
    assert_eq!((s.load_setpoint, s.tune_setpoint), (Some(40.0), Some(60.0)));
}

#[test]
fn it_holds_at_its_set_positions_and_is_let_go_with_them_still_on_the_wire() {
    let mut r = rig();
    r.held();
    let s = r.status();
    assert!((s.load_position.unwrap() - 40.0).abs() < 0.1, "{s:?}");
    assert!((s.tune_position.unwrap() - 60.0).abs() < 0.1, "{s:?}");
    r.send(C::SetTune(25.0));
    assert_eq!(r.wire(), (true, 13107, 8192));
    r.steps(5);
    assert_eq!(r.status().state, S::Holding);
    r.send(C::MatchAuto);
    assert_eq!(
        (r.status().state, r.wire()),
        (S::Auto, (false, 13107, 8192))
    );
}

#[test]
fn a_capacitor_that_does_not_arrive_is_a_move_timeout_and_reset_clears_it() {
    let mut r = rig();
    r.force("ai.load", Some(0));
    r.send(C::MatchHold);
    r.steps(495);
    assert_eq!((r.status().state, r.wire()), (S::Moving, HELD));
    r.steps(10);
    r.assert_fault(F::MoveTimeout);
    r.send(C::MatchHold);
    r.assert_fault(F::MoveTimeout);
    r.force("ai.load", None);
    r.send(C::Reset);
    assert_eq!((r.status().state, r.wire()), (S::Auto, OFF));
    r.held();
}

#[test]
fn a_capacitor_that_leaves_is_position_lost() {
    let mut r = rig();
    r.held();
    r.force("ai.tune", Some(0));
    r.steps(95);
    assert_eq!(r.status().state, S::Holding);
    r.steps(10);
    r.assert_fault(F::PositionLost);
}

#[test]
fn a_failure_faults_in_auto_too_and_the_motors_running_never_do() {
    let mut r = rig();
    r.force("di.ch3", Some(1));
    r.steps(1000);
    assert_eq!((r.status().state, r.status().tuning), (S::Auto, Some(true)));
    r.force("di.ch2", Some(1));
    r.steps(10);
    r.assert_fault(F::MatchFailed);
}

/// A channel the terminal flags: a position faults a held match after the
/// filter, and a reading nothing acts on is only not shown (D194).
#[test]
fn only_an_input_that_is_acted_on_faults_when_it_is_not_valid() {
    let text = format!(
        "{BENCH_MATCH_DEVICES}dc_bias = \"ai2.ch1.value\"\nmag_error = \"ai2.ch2.value\"\n\
         phase_error = \"ai2.ch3.value\"\n"
    );
    let mut r = rig_on(&text);
    r.force("ai2.ch1.value", Some(16384));
    r.held();
    let s = r.status();
    assert!((s.dc_bias.unwrap() - 5.0).abs() < 0.01, "{s:?}");
    assert!(s.mag_error.is_some() && s.phase_error.is_some());
    r.force("ai2.ch1.error", Some(1));
    r.force("ai2.ch2.error", Some(1));
    r.steps(100);
    let s = r.status();
    assert_eq!((s.state, s.dc_bias, s.mag_error), (S::Holding, None, None));
    assert!(s.phase_error.is_some());

    r.force("ai.ch1.error", Some(1));
    r.steps(10);
    r.assert_fault(F::IoInvalid);
}

#[test]
fn all_off_lets_go_with_every_output_off() {
    let mut r = rig();
    r.held();
    r.step(&[Command::AllOff]);
    assert_eq!(r.wire(), OFF);
    r.steps(2);
    assert_eq!((r.status().state, r.wire()), (S::Auto, OFF));
    // Let go before, the set positions go too.
    r.held();
    r.send(C::MatchAuto);
    r.step(&[Command::AllOff]);
    assert_eq!((r.status().state, r.wire()), (S::Auto, OFF));
}

#[test]
fn a_lost_bus_faults_a_held_match_and_leaves_one_in_auto() {
    let mut r = rig();
    r.held();
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(3);
    r.assert_fault(F::IoInvalid);
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(20);
    r.assert_fault(F::IoInvalid);

    let mut r = rig();
    r.held();
    r.send(C::MatchAuto);
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(3);
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(20);
    assert_eq!((r.status().state, r.wire()), (S::Auto, OFF));
}

#[test]
fn shutdown_and_drop_leave_every_output_off() {
    let mut r = rig();
    r.held();
    r.task.shutdown_step(CycleStats::default(), &mut r.snap);
    assert_eq!(r.wire(), OFF, "shutdown cycle");

    let mut r = rig();
    r.held();
    let sent = Arc::clone(&r.sent);
    drop(r);
    let left = [0, 1, 2].map(|n| sent[n].load(Ordering::Relaxed));
    assert_eq!(left, [0, 0, 0], "dropped");
}

/// As an AE Navio (D192): it holds where it is, and takes no set position.
#[test]
fn a_match_without_set_positions_holds_where_it_is() {
    let mut r = rig_on(
        "[[device]]\nname = \"m\"\ntype = \"rf_match\"\nhold = \"relay.ch1\"\n\
         load_position = \"ai.load\"\ntune_position = \"ai.tune\"\n",
    );
    r.force("ai.load", Some(9000));
    r.send(C::MatchHold);
    assert_eq!((r.status().state, r.wire()), (S::Holding, (true, 0, 0)));
    r.force("ai.load", Some(20000));
    r.steps(500);
    assert_eq!(r.status().state, S::Holding);
    r.send(C::SetLoad(50.0));
    assert_eq!((r.status().load_setpoint, r.wire()), (None, (true, 0, 0)));
    r.step(&[Command::AllOff]);
    r.steps(2);
    assert_eq!((r.status().state, r.wire()), (S::Auto, OFF));
}
