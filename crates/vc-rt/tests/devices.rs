//! Devices in the cyclic task, on the simulator: the bench valve on do.ch1
//! with its switches on di.ch2 (open) and di.ch3 (closed), 300 ms of travel.

#![allow(clippy::unwrap_used)] // test helpers

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vc_api::{
    BusState, Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, IoDescription,
    OutputMode, SignalId, Snapshot,
};
use vc_config::{BENCH_CONFIG, BENCH_DEVICES, Catalogue, ResolvedBus, resolve, resolve_devices};
use vc_device::{BusDuration, BusTime, ValveFault, ValveState, ValveStatus};
use vc_io::{IoBackend, SimBackend, describe_with_devices};
use vc_rt::CyclicTask;

/// The simulator with the working counter under the test's control.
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
        let plugged = self.plugged.load(Ordering::Relaxed);
        BusState {
            wkc_ok: plugged,
            ..self.sim.bus_state()
        }
    }
    fn bus_time(&self) -> BusTime {
        self.sim.bus_time()
    }
}

struct Rig {
    bus: ResolvedBus,
    description: IoDescription,
    task: CyclicTask<Pullable>,
    snap: Snapshot,
    plugged: Arc<AtomicBool>,
}

/// The bench valve with `on_fault` set as given.
fn rig(on_fault: &str) -> Rig {
    let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
    let text = BENCH_DEVICES.replace("on_fault = \"off\"", &format!("on_fault = \"{on_fault}\""));
    let devices = resolve_devices("devices.toml", &text, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let plugged = Arc::new(AtomicBool::new(true));
    let backend = Pullable {
        sim: SimBackend::new(&bus, true),
        plugged: Arc::clone(&plugged),
    };
    Rig {
        task: CyclicTask::with_devices(backend, &bus, &devices, 100.0),
        snap: Snapshot::for_description(&description),
        description,
        bus,
        plugged,
    }
}

impl Rig {
    fn step(&mut self, commands: &[Command]) {
        self.task.step(
            commands.iter().copied(),
            CycleStats::default(),
            &mut self.snap,
        );
    }

    fn steps(&mut self, n: u32) {
        for _ in 0..n {
            self.step(&[]);
        }
    }

    fn valve(&self) -> ValveStatus {
        match self.snap.devices[0] {
            DeviceStatus::Valve(v) => v,
            other => panic!("not a valve: {other:?}"),
        }
    }

    fn sig(&self, name: &str) -> usize {
        self.bus.signal(name).unwrap()
    }

    fn raw(&self, name: &str) -> i32 {
        self.snap.raw[self.sig(name)]
    }

    /// What is on the simulated wire, as opposed to in the image.
    fn wire(&self, name: &str) -> i32 {
        self.task.backend().sim.bus_output(self.sig(name))
    }

    fn command(&mut self, command: DeviceCommand) {
        self.step(&[Command::Device {
            device: V1_ID,
            command,
        }]);
    }

    fn force(&mut self, name: &str, raw: Option<i32>) {
        let id = self.sig(name);
        self.task.backend_mut().sim.force_input(id, raw);
    }

    fn open_to_completion(&mut self) {
        self.command(DeviceCommand::Open);
        self.steps(40);
        assert_eq!(self.valve().state, ValveState::Open);
    }

    fn pull(&mut self) {
        self.plugged.store(false, Ordering::Relaxed);
    }
    fn replug(&mut self) {
        self.plugged.store(true, Ordering::Relaxed);
    }
}

const V1_ID: DeviceId = DeviceId(0);

fn ms(n: u64) -> Option<BusDuration> {
    Some(BusDuration::from_millis(n))
}

#[test]
fn the_description_names_the_device_and_its_signals() {
    let r = rig("off");
    let d = &r.description.devices[0];
    assert_eq!(d.name, "v1");
    assert_eq!(
        d.signals
            .iter()
            .map(|(role, s)| (
                role.as_str(),
                r.description.signals[s.index()].name.as_str()
            ))
            .collect::<Vec<_>>(),
        [
            ("output", "do.ch1"),
            ("open_input", "di.ch2"),
            ("closed_input", "di.ch3")
        ]
    );
    for name in ["do.ch1", "di.ch2", "di.ch3"] {
        let s = r.description.signal(name).unwrap();
        assert_eq!(
            r.description.signals[s.index()].owner,
            Some(V1_ID),
            "{name}"
        );
    }
    for name in ["do.ch2", "di.ch1", "relay.ch1"] {
        let s = r.description.signal(name).unwrap();
        assert_eq!(r.description.signals[s.index()].owner, None, "{name}");
    }
}

#[test]
fn a_valve_opens_and_closes_and_reports_the_simulated_travel_time() {
    let mut r = rig("off");
    r.steps(3);
    assert_eq!(r.valve().state, ValveState::Closed);

    r.command(DeviceCommand::Open);
    assert_eq!(r.valve().state, ValveState::Opening);
    assert_eq!(r.raw("do.ch1"), 1);
    assert_eq!(r.valve().timeout, ms(2000));
    r.steps(5);
    assert_eq!(r.valve().state, ValveState::Opening);
    assert_eq!(r.valve().elapsed, ms(50));
    r.steps(40);
    let v = r.valve();
    assert_eq!(v.state, ValveState::Open);
    // The simulator's travel is 300 ms and its latency is none.
    assert_eq!(v.last_open, ms(300));
    assert_eq!(v.last_close, None);

    r.command(DeviceCommand::Close);
    assert_eq!(r.valve().state, ValveState::Closing);
    assert_eq!(r.raw("do.ch1"), 0);
    r.steps(40);
    let v = r.valve();
    assert_eq!(
        (v.state, v.last_close, v.last_open),
        (ValveState::Closed, ms(300), ms(300))
    );
}

#[test]
fn a_held_input_gives_the_timeout_and_the_configured_output() {
    for (on_fault, expect) in [("off", 0), ("on", 1), ("hold", 1)] {
        let mut r = rig(on_fault);
        r.steps(2);
        r.force("di.ch2", Some(0));
        r.command(DeviceCommand::Open);
        // 2000 ms: the 200th cycle after the command is the one that fires.
        r.steps(199);
        assert_eq!(
            r.valve().state,
            ValveState::Opening,
            "{on_fault}: one early"
        );
        r.steps(1);
        let v = r.valve();
        assert_eq!(v.state, ValveState::Fault, "{on_fault}");
        assert_eq!(v.fault, Some(ValveFault::OpenTimeout));
        assert_eq!((v.elapsed, v.timeout), (ms(2000), ms(2000)));
        assert_eq!(r.raw("do.ch1"), expect, "{on_fault}");
        r.steps(1);
        assert_eq!(r.wire("do.ch1"), expect, "{on_fault}: on the wire");
    }
}

#[test]
fn a_held_closed_switch_gives_a_close_timeout() {
    let mut r = rig("off");
    r.open_to_completion();
    r.force("di.ch3", Some(1)); // both switches on
    r.steps(1);
    r.force("di.ch3", None);
    r.force("di.ch2", Some(0)); // open switch lost, closed not yet on
    r.steps(1);
    r.force("di.ch2", Some(1));
    r.command(DeviceCommand::Close);
    r.force("di.ch3", Some(0));
    r.steps(300);
    assert_eq!(r.valve().fault, Some(ValveFault::CloseTimeout));
}

#[test]
fn reset_returns_the_valve_to_service() {
    let mut r = rig("off");
    r.force("di.ch2", Some(0));
    r.command(DeviceCommand::Open);
    r.steps(200);
    assert_eq!(r.valve().state, ValveState::Fault);
    let rejected = r.snap.rejected_commands;

    // Open and Close do nothing while faulted.
    r.command(DeviceCommand::Open);
    r.command(DeviceCommand::Close);
    assert_eq!(r.snap.rejected_commands, rejected + 2);
    assert_eq!(r.valve().state, ValveState::Fault);

    // Cause gone: Reset puts it back in service, closed.
    r.force("di.ch2", None);
    r.command(DeviceCommand::Reset);
    // Reset moves nothing: the output is off, so the valve is closing
    // until the simulated actuator has travelled back.
    assert_eq!(r.valve().state, ValveState::Closing);
    r.steps(40);
    assert_eq!(r.valve().state, ValveState::Closed);
    r.command(DeviceCommand::Open);
    r.steps(40);
    assert_eq!(r.valve().state, ValveState::Open);
}

#[test]
fn raw_commands_to_an_owned_output_are_rejected() {
    let mut r = rig("off");
    r.steps(2);
    let before = r.snap.rejected_commands;
    r.step(&[Command::SetDigital {
        signal: SignalId(r.sig("do.ch1") as u16),
        mode: OutputMode::Manual { on: true },
    }]);
    assert_eq!(r.snap.rejected_commands, before + 1);
    assert_eq!(r.raw("do.ch1"), 0);
    // An unowned output still takes raw commands.
    r.step(&[Command::SetDigital {
        signal: SignalId(r.sig("do.ch2") as u16),
        mode: OutputMode::Manual { on: true },
    }]);
    assert_eq!(r.snap.rejected_commands, before + 1);
    assert_eq!(r.raw("do.ch2"), 1);
}

#[test]
fn bad_device_commands_are_rejected() {
    let mut r = rig("off");
    r.steps(2);
    let before = r.snap.rejected_commands;
    // A two-position command to a valve, and a device that does not exist.
    r.command(DeviceCommand::Actuate);
    r.step(&[Command::Device {
        device: DeviceId(7),
        command: DeviceCommand::Open,
    }]);
    // Two commands in one cycle: the second is turned away.
    r.step(&[
        Command::Device {
            device: V1_ID,
            command: DeviceCommand::Open,
        },
        Command::Device {
            device: V1_ID,
            command: DeviceCommand::Close,
        },
    ]);
    assert_eq!(r.snap.rejected_commands, before + 3);
    assert_eq!(r.valve().state, ValveState::Opening);
}

#[test]
fn bus_loss_faults_the_device_with_its_output_off() {
    for on_fault in ["off", "on", "hold"] {
        let mut r = rig(on_fault);
        r.open_to_completion();
        assert_eq!(r.raw("do.ch1"), 1);

        r.pull();
        r.steps(2);
        // A short glitch does not fault anything.
        assert_eq!(r.valve().state, ValveState::Open, "{on_fault}");
        r.steps(1);
        let v = r.valve();
        assert_eq!(
            (v.state, v.fault),
            (ValveState::Fault, Some(ValveFault::IoInvalid))
        );
        assert!(!v.output);
        assert_eq!(r.raw("do.ch1"), 0, "{on_fault}");
        assert_eq!(r.wire("do.ch1"), 0, "{on_fault}");

        // The bus comes back: output stays off until Reset and a command.
        r.replug();
        r.steps(5);
        assert_eq!(r.raw("do.ch1"), 0);
        assert_eq!(r.valve().state, ValveState::Fault);
        let rejected = r.snap.rejected_commands;
        r.command(DeviceCommand::Open);
        assert_eq!(r.snap.rejected_commands, rejected + 1);
        r.command(DeviceCommand::Reset);
        r.steps(40);
        assert_eq!(
            r.valve().state,
            ValveState::Closed,
            "the output is off, so it rests closed"
        );
        r.open_to_completion();
    }
}

#[test]
fn a_short_glitch_leaves_devices_alone() {
    let mut r = rig("off");
    r.command(DeviceCommand::Open);
    r.steps(5);
    r.pull();
    r.steps(2);
    r.replug();
    r.steps(1);
    assert_eq!(r.valve().state, ValveState::Opening);
    assert_eq!(r.raw("do.ch1"), 1);
    r.steps(60);
    assert_eq!(r.valve().state, ValveState::Open);
}

#[test]
fn device_commands_are_refused_while_process_data_is_missing() {
    let mut r = rig("off");
    r.steps(2);
    r.pull();
    let before = r.snap.rejected_commands;
    r.command(DeviceCommand::Open);
    assert_eq!(r.snap.rejected_commands, before + 1);
    r.replug();
    r.steps(2);
    assert_eq!(r.raw("do.ch1"), 0);
}

#[test]
fn all_off_leaves_every_output_off_and_the_valve_closing() {
    let mut r = rig("off");
    r.open_to_completion();
    r.step(&[Command::SetDigital {
        signal: SignalId(r.sig("do.ch2") as u16),
        mode: OutputMode::Manual { on: true },
    }]);
    r.step(&[Command::AllOff]);
    assert_eq!(r.raw("do.ch1"), 0);
    assert_eq!(r.raw("do.ch2"), 0);
    assert_eq!(r.valve().state, ValveState::Closing);
    r.steps(40);
    assert_eq!(r.valve().state, ValveState::Closed);
}

#[test]
fn all_off_clears_the_output_of_a_faulted_device() {
    for on_fault in ["on", "hold"] {
        let mut r = rig(on_fault);
        r.force("di.ch2", Some(0));
        r.command(DeviceCommand::Open);
        r.steps(200);
        assert_eq!(r.valve().state, ValveState::Fault);
        assert_eq!(r.raw("do.ch1"), 1, "{on_fault}");
        let rejected = r.snap.rejected_commands;
        r.step(&[Command::AllOff]);
        assert_eq!(r.raw("do.ch1"), 0, "{on_fault}");
        assert_eq!(r.valve().state, ValveState::Fault);
        assert_eq!(
            r.snap.rejected_commands, rejected,
            "all off is not a mistake"
        );
        r.steps(2);
        assert_eq!(r.wire("do.ch1"), 0, "{on_fault}");
    }
}

#[test]
fn shutdown_and_drop_leave_every_output_off() {
    for on_fault in ["off", "on", "hold"] {
        let mut r = rig(on_fault);
        r.force("di.ch2", Some(0));
        r.command(DeviceCommand::Open);
        r.steps(200); // faulted, output per on_fault
        r.task.shutdown_step(CycleStats::default(), &mut r.snap);
        r.steps(1);
        assert_eq!(r.wire("do.ch1"), 0, "{on_fault}");
        assert_eq!(r.raw("do.ch1"), 0, "{on_fault}");
    }
}

#[test]
fn bus_time_advances_one_period_per_cycle() {
    let mut r = rig("off");
    r.steps(1);
    assert_eq!(r.task.backend().bus_time(), BusTime(0));
    r.steps(10);
    assert_eq!(r.task.backend().bus_time(), BusTime(100_000_000));
}
