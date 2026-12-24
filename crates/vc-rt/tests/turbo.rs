//! A turbo pump in the cyclic task, on the simulator: the bench relays play
//! its two status inputs through their loopback wires, `relay.ch2` to
//! `di.ch6` (at speed) and `relay.ch3` to `di.ch7` (accelerating).

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vc_api::{
    BusState, Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, OutputMode, SignalId,
    Snapshot,
};
use vc_config::{BENCH_CONFIG, BENCH_TURBO_DEVICES, Catalogue, resolve, resolve_devices};
use vc_device::{BusDuration, BusTime, TurboFault, TurboState, TurboStatus};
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
    start: usize,
    at_speed: SignalId,
    accelerating: SignalId,
    plugged: Arc<AtomicBool>,
}

fn rig(on_fault: &str) -> Rig {
    let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
    let text = BENCH_TURBO_DEVICES.replace("\"off\"", &format!("\"{on_fault}\""));
    let devices = resolve_devices("turbo.toml", &text, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let plugged = Arc::new(AtomicBool::new(true));
    let backend = Pullable {
        sim: SimBackend::new(&bus, true),
        plugged: Arc::clone(&plugged),
    };
    Rig {
        start: bus.signal("do.ch4").unwrap(),
        at_speed: description.signal("relay.ch2").unwrap(),
        accelerating: description.signal("relay.ch3").unwrap(),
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

    /// Play the pump's status contacts through the relays.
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

    fn pump(&self) -> TurboStatus {
        match self.snap.devices[0] {
            DeviceStatus::TurboPump(p) => p,
            other => panic!("not a turbo pump: {other:?}"),
        }
    }

    fn start_on(&self) -> bool {
        self.task.backend().sim.bus_output(self.start) != 0
    }
}

#[test]
fn start_accelerates_reaches_speed_and_stop_runs_down() {
    let mut r = rig("off");
    // It may still turn from the last run: a 2 s rundown first (D174).
    r.steps(200);
    assert_eq!(r.pump().state, TurboState::Decelerating);
    r.steps(3);
    assert_eq!(r.pump().state, TurboState::Stopped);
    r.send(DeviceCommand::Start);
    assert!(r.start_on());
    r.play(false, true);
    r.steps(48);
    let p = r.pump();
    assert_eq!(
        (p.state, p.accelerating),
        (TurboState::Accelerating, Some(true))
    );
    r.play(true, false);
    r.steps(3);
    let p = r.pump();
    assert_eq!(p.state, TurboState::AtSpeed);
    let took = p.last_accel.unwrap();
    assert!(
        took >= BusDuration::from_millis(500) && took <= BusDuration::from_millis(550),
        "{took:?}"
    );

    r.send(DeviceCommand::Stop);
    r.play(false, false);
    assert!(!r.start_on());
    assert_eq!(r.pump().state, TurboState::Decelerating);
    // 2 s rundown.
    r.steps(196);
    assert_eq!(r.pump().state, TurboState::Decelerating);
    r.steps(4);
    assert_eq!(r.pump().state, TurboState::Stopped);
    assert_eq!(r.snap.rejected_commands, 0);
}

#[test]
fn never_reaching_speed_is_an_accel_timeout() {
    let mut r = rig("off");
    r.steps(3);
    r.send(DeviceCommand::Start);
    r.play(false, true);
    // 5 s acceleration timeout.
    r.steps(497);
    assert_eq!(r.pump().state, TurboState::Accelerating);
    r.steps(4);
    let p = r.pump();
    assert_eq!(
        (p.state, p.fault),
        (TurboState::Fault, Some(TurboFault::AccelTimeout))
    );
    assert!(!r.start_on(), "on_fault off");
    assert!(r.snap.devices[0].is_alarm());
}

#[test]
fn losing_speed_faults_and_hold_keeps_it_running_until_reset() {
    let mut r = rig("hold");
    r.steps(3);
    r.send(DeviceCommand::Start);
    r.play(true, false);
    r.steps(3);
    assert_eq!(r.pump().state, TurboState::AtSpeed);
    r.play(false, false);
    r.steps(8);
    let p = r.pump();
    assert_eq!(
        (p.state, p.fault),
        (TurboState::Fault, Some(TurboFault::SpeedLost))
    );
    assert!(r.start_on(), "held");

    let before = r.snap.rejected_commands;
    r.send(DeviceCommand::Stop);
    assert_eq!(r.snap.rejected_commands, before + 1, "refused in fault");
    r.send(DeviceCommand::Reset);
    r.step(&[]);
    assert_eq!(r.pump().state, TurboState::Decelerating);
    assert!(!r.start_on(), "reset switches it off");
}

/// A restarted program finds the pump still turning: a device interlocked
/// on `stopped` waits for the rundown (D174).
#[test]
fn after_a_program_start_stopped_is_not_met_before_the_rundown() {
    let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
    let text = BENCH_TURBO_DEVICES.to_owned()
        + r#"
[[device]]
name = "vent"
type = "valve"
output = "do.ch1"
open_travel_ms = 100
close_travel_ms = 100
normally = "closed"
on_fault = "off"

[[device.interlock]]
commands = ["valve.open"]
require = [{ device = "tmp1", state = "stopped" }]
reason = "the turbo pump must be stopped"
"#;
    let devices = resolve_devices("turbo.toml", &text, &bus).unwrap();
    let mut snap = Snapshot::for_description(&describe_with_devices(&bus, &devices));
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let vent = bus.signal("do.ch1").unwrap();
    let mut opened = Vec::new();
    for cycle in 0..260 {
        // Asked for every half second; only the last one is after 2 s.
        let open = Command::Device {
            device: DeviceId(1),
            command: DeviceCommand::Open,
        };
        let command = (cycle % 50 == 30).then_some(vc_api::Request::from(open));
        task.step(
            command,
            CycleStats::default(),
            &mut snap,
            &mut vc_api::Discard,
        );
        if command.is_some() {
            opened.push(task.backend().bus_output(vent) != 0);
        }
    }
    assert_eq!(opened, [false, false, false, false, true]);
}

#[test]
fn both_contacts_on_is_an_input_conflict() {
    let mut r = rig("off");
    r.steps(3);
    r.play(true, true);
    r.steps(8);
    let p = r.pump();
    assert_eq!(
        (p.state, p.fault),
        (TurboState::Fault, Some(TurboFault::InputConflict))
    );
}

#[test]
fn all_off_stops_it_and_bus_loss_faults_it_with_the_output_off() {
    let mut r = rig("hold");
    r.steps(3);
    r.send(DeviceCommand::Start);
    r.play(true, false);
    r.steps(3);
    r.step(&[Command::AllOff]);
    r.steps(2);
    assert!(!r.start_on());
    assert_eq!(r.pump().state, TurboState::Decelerating);

    let mut r = rig("hold");
    r.steps(3);
    r.send(DeviceCommand::Start);
    r.play(true, false);
    r.steps(3);
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(3);
    let p = r.pump();
    assert_eq!(
        (p.state, p.fault),
        (TurboState::Fault, Some(TurboFault::IoInvalid))
    );
    assert!(!r.start_on(), "off even with hold");
}

// Interlocks (Goal 6): Start is blocked, Stop never is.

#[test]
fn the_bench_turbo_interlock_blocks_start_and_never_stop() {
    common::interlock_blocks_and_releases(
        BENCH_CONFIG,
        &common::with_bench_interlock(BENCH_TURBO_DEVICES),
        "di.ch8",
        DeviceCommand::Start,
        DeviceCommand::Stop,
    );
}

// Trips (Goal 8): losing the input stops the pump.

#[test]
fn the_bench_turbo_stops_when_its_interlock_is_lost() {
    let text = common::with_bench_interlock(BENCH_TURBO_DEVICES) + "on_lost = \"turbo.stop\"\n";
    common::trip_sends_on_lost(BENCH_CONFIG, &text, "di.ch8", &[], DeviceCommand::Start);
}
