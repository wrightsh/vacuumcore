//! A heater as two devices in the cyclic task, on the simulator (Goal 17,
//! D177): the bench contactor and temperature controller, with the
//! simulated E5CC behind its serial line. A cycle is 10 ms.

#![allow(clippy::unwrap_used)] // test helpers

use assert_no_alloc::{AllocDisabler, assert_no_alloc, violation_count};
use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, OwnerStatus, RunStatus};
use vc_api::{
    BusState, Command, CommandResult, CycleStats, DeviceCommand, DeviceId, DeviceStatus, Outcome,
    RejectReason, Request, Snapshot,
};
use vc_config::{
    BENCH_HEATER_BEHAVIORS, BENCH_HEATER_CONFIG, BENCH_HEATER_DEVICES, BehaviorSource, Catalogue,
    ResolvedBus, resolve, resolve_behaviors, resolve_devices,
};
use vc_device::{BusTime, TemperatureFault, TemperatureState, TemperatureStatus};
use vc_io::{IoBackend, describe_tool};
use vc_rt::CyclicTask;
use vc_sim::{InstrumentFault, SimBackend};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const CONTACTOR: DeviceId = DeviceId(0);
const HEATER: DeviceId = DeviceId(1);
const INTERLOCKED: CommandResult = CommandResult::Rejected(RejectReason::Interlocked);

/// The bench heater with none of its interlocks.
fn without_interlocks() -> String {
    let mut inside = false;
    let kept = BENCH_HEATER_DEVICES.lines().filter(|line| {
        inside = *line == "[[device.interlock]]" || (inside && !line.is_empty());
        !inside
    });
    kept.collect::<Vec<_>>().join("\n") + "\n"
}

struct Pullable {
    sim: SimBackend,
    plugged: bool,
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
        if self.plugged {
            self.sim.send();
        }
    }
    fn bus_state(&self) -> BusState {
        BusState {
            wkc_ok: self.plugged,
            ..self.sim.bus_state()
        }
    }
    fn bus_time(&self) -> BusTime {
        self.sim.bus_time()
    }
}

struct Rig {
    bus: ResolvedBus,
    task: CyclicTask<Pullable>,
    snap: Snapshot,
    outcomes: Vec<Outcome>,
}

/// The bench heater with quicker times, and `more` in the device file for
/// the controller.
fn rig(more: &str) -> Rig {
    rig_on(BENCH_HEATER_DEVICES, more)
}

fn rig_on(devices: &str, more: &str) -> Rig {
    let faster = |text: &str, pairs: &[(&str, &str)]| {
        pairs.iter().fold(text.to_owned(), |text, (from, to)| {
            assert!(text.contains(from), "{from}");
            text.replace(from, to)
        })
    };
    let bus_text = faster(
        BENCH_HEATER_CONFIG,
        &[("time_constant_s = 120.0", "time_constant_s = 10.0")],
    );
    let devices_text = faster(
        devices,
        &[
            ("settle_ms = 10000", "settle_ms = 1000"),
            ("settle_timeout_ms = 1800000", "settle_timeout_ms = 30000"),
            (
                "deviation_ms = 30000",
                &format!("deviation_ms = 2000\n{more}"),
            ),
        ],
    );
    let bus = resolve("bus.toml", &bus_text, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", &devices_text, &bus).unwrap();
    let sources = BENCH_HEATER_BEHAVIORS.map(|(owner, text)| BehaviorSource {
        owner,
        file: owner,
        text,
    });
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let backend = Pullable {
        sim: SimBackend::new(&bus, true),
        plugged: true,
    };
    let mut r = Rig {
        task: CyclicTask::with_behaviors(backend, &bus, &devices, &behaviors, 100.0),
        snap: Snapshot::for_description(&describe_tool(&bus, &devices, &behaviors)),
        outcomes: Vec::with_capacity(8),
        bus,
    };
    // Long enough for the first answers.
    r.steps(300);
    r
}

impl Rig {
    /// Every cycle of every test is checked for allocation.
    fn step(&mut self, command: Option<Command>) {
        self.outcomes.clear();
        let request = command.map(|c| Request::new(1, c));
        let before = violation_count();
        assert_no_alloc(|| {
            self.task.step(
                request,
                CycleStats::default(),
                &mut self.snap,
                &mut self.outcomes,
            );
        });
        assert_eq!(violation_count(), before, "the cyclic path allocated");
    }

    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            self.step(None);
        }
    }

    fn send(&mut self, device: DeviceId, command: DeviceCommand) -> CommandResult {
        self.step(Some(Command::Device { device, command }));
        self.outcomes[0].result
    }

    fn tc(&self) -> TemperatureStatus {
        match self.snap.devices[1] {
            DeviceStatus::TemperatureController(s) => s,
            other => panic!("not a temperature controller: {other:?}"),
        }
    }

    fn raw(&self, name: &str) -> i32 {
        self.snap.raw[self.bus.signal(name).unwrap()]
    }

    /// The heater system, after the tool.
    fn owner(&self) -> OwnerStatus {
        self.snap.owners[1]
    }

    fn start_heat(&mut self) {
        let mode = Mode::Behavior;
        self.step(Some(Command::System { system: 0, mode }));
        self.step(Some(Command::Behavior {
            owner: Owner::System(0),
            behavior: BehaviorId(0),
            action: BehaviorAction::Start,
            recipe: None,
        }));
        assert_eq!(self.outcomes[0].result, CommandResult::Applied);
    }

    fn close_contactor(&mut self) {
        assert_eq!(
            self.send(CONTACTOR, DeviceCommand::SwitchOn),
            CommandResult::Applied
        );
        self.steps(20);
    }

    fn set(&mut self, celsius: f32) {
        let set = DeviceCommand::SetTemperature(celsius);
        assert_eq!(self.send(HEATER, set), CommandResult::Applied);
    }

    /// At 80 °C.
    fn heat(&mut self) {
        self.close_contactor();
        self.set(80.0);
        for _ in 0..3000 {
            self.step(None);
            if self.tc().state != TemperatureState::Settling {
                break;
            }
        }
        assert_eq!(self.tc().state, TemperatureState::AtTemperature);
    }

    fn fault(&mut self, fault: InstrumentFault) {
        let sim = &mut self.task.backend_mut().sim;
        assert!(sim.set_instrument_fault(0, fault));
    }
}

const SILENT: InstrumentFault = InstrumentFault {
    silent: true,
    bad_crc: false,
    exception: None,
    late_ms: 0,
    input_error: false,
};

#[test]
fn heats_settles_and_goes_off() {
    let mut r = rig("");
    let s = r.tc();
    assert_eq!((s.state, s.setpoint), (TemperatureState::Off, None));
    assert_eq!((s.temperature, s.alarm), (Some(22.0), Some(false)));
    r.heat();
    let s = r.tc();
    assert!((s.temperature.unwrap() - 80.0).abs() <= 2.0, "{s:?}");
    assert!(s.power.unwrap() > 0.0 && s.last_settle.is_some(), "{s:?}");
    // The E5CC says so itself.
    assert_eq!(r.raw("e5cc.internal_sp"), 800);
    assert_eq!(r.raw("e5cc.status.stopped"), 0);

    assert_eq!(
        r.send(HEATER, DeviceCommand::TempOff),
        CommandResult::Applied
    );
    assert_eq!(r.tc().state, TemperatureState::Off);
    r.steps(200);
    // Told to stop, still hot, and the set point left as it was.
    assert_eq!(r.raw("e5cc.status.stopped"), 1);
    assert_eq!(r.raw("e5cc.internal_sp"), 800);
    assert!(r.tc().temperature.unwrap() > 60.0);
}

#[test]
fn no_set_point_without_the_contactor_and_off_when_it_opens() {
    let mut r = rig("");
    let set = DeviceCommand::SetTemperature(80.0);
    assert_eq!(r.send(HEATER, set), INTERLOCKED);
    assert_eq!(r.tc().state, TemperatureState::Off);
    r.heat();
    r.send(CONTACTOR, DeviceCommand::SwitchOff);
    r.steps(3);
    let s = r.tc();
    assert_eq!((s.state, s.run), (TemperatureState::Off, false), "{s:?}");
    assert_eq!(r.snap.interlocks[1].tripped, 1);
    // Closing it again starts nothing.
    r.close_contactor();
    r.steps(100);
    assert!(!r.tc().run);
}

#[test]
fn a_silent_instrument_is_a_fault_and_opens_the_contactor() {
    let mut r = rig("");
    r.heat();
    r.fault(SILENT);
    r.steps(150);
    let s = r.tc();
    assert_eq!(s.fault, Some(TemperatureFault::IoInvalid));
    assert_eq!((s.temperature, s.run), (None, false));
    // It could not be told, so it still runs: the contactor is what cuts
    // the heat (D177), and stays open while the temperature is not known.
    assert_eq!(r.raw("do.ch6"), 0);
    assert_eq!(r.snap.interlocks[0].tripped, 1);
    assert_eq!(r.send(CONTACTOR, DeviceCommand::SwitchOn), INTERLOCKED);
    // When it answers again it hears of it. Nothing closes by itself.
    r.fault(InstrumentFault::default());
    r.steps(400);
    assert_eq!(r.raw("e5cc.status.stopped"), 1);
    assert_eq!(r.tc().state, TemperatureState::Fault);
    r.send(HEATER, DeviceCommand::Reset);
    assert_eq!(r.tc().state, TemperatureState::Off);
    assert_eq!(r.raw("do.ch6"), 0);
    r.close_contactor();
    r.set(80.0);
    assert_eq!(r.tc().state, TemperatureState::Settling);
}

/// Goal 17 step 17.10: too hot opens the contactor, and the controller goes
/// off with it.
#[test]
fn above_its_limit_the_contactor_opens() {
    let limited =
        BENCH_HEATER_DEVICES.replace("temperature_below = 160.0", "temperature_below = 60.0");
    assert_ne!(limited, BENCH_HEATER_DEVICES);
    let mut r = rig_on(&limited, "");
    r.close_contactor();
    r.set(80.0);
    let mut hottest = 0.0f32;
    for _ in 0..2000 {
        r.step(None);
        hottest = hottest.max(r.tc().temperature.unwrap());
        if hottest >= 60.0 {
            break;
        }
        assert_eq!(r.raw("do.ch6"), 1, "at {hottest}");
    }
    // The contactor is stepped before the controller, so it sees the
    // temperature one cycle later.
    r.step(None);
    assert_eq!(r.raw("do.ch6"), 0);
    assert!((60.0..63.0).contains(&hottest), "{hottest}");
    r.steps(5);
    assert_eq!(r.tc().state, TemperatureState::Off);
    assert_eq!(r.send(CONTACTOR, DeviceCommand::SwitchOn), INTERLOCKED);
    // Cooled down it may be closed again, and is not by itself.
    r.steps(1500);
    assert_eq!(r.raw("do.ch6"), 0);
    r.close_contactor();
}

/// With no temperature known it cannot be closed, and nobody can override
/// that (D183).
#[test]
fn the_contactors_limit_cannot_be_overridden() {
    let mut r = rig("");
    r.fault(SILENT);
    r.steps(150);
    assert_eq!(r.send(CONTACTOR, DeviceCommand::SwitchOn), INTERLOCKED);
    r.step(Some(Command::Interlock {
        device: CONTACTOR,
        action: vc_api::InterlockAction::Override,
    }));
    let refused = CommandResult::Rejected(RejectReason::NothingToOverride);
    assert_eq!(r.outcomes[0].result, refused);
    assert_eq!(r.send(CONTACTOR, DeviceCommand::SwitchOn), INTERLOCKED);
    assert_eq!(r.raw("do.ch6"), 0);
}

#[test]
fn the_heat_behavior_heats_soaks_and_cools_down() {
    let mut r = rig("");
    r.start_heat();
    let mut states = Vec::new();
    for _ in 0..12_000 {
        r.step(None);
        let owner = r.owner();
        if states.last() != Some(&owner.state) {
            states.push(owner.state);
        }
        if owner.run != RunStatus::Running {
            break;
        }
    }
    let owner = r.owner();
    assert_eq!(owner.run, RunStatus::Succeeded, "{owner:?}");
    let names: Vec<u8> = states.iter().flatten().map(|s| s.0).collect();
    // Heating, hot, cooling, cold.
    assert_eq!(names, [1, 2, 3, 0]);
    assert_eq!((r.raw("e5cc.run"), r.raw("do.ch6")), (0, 0));
    assert!(r.tc().temperature.unwrap() < 40.0);
}

#[test]
fn a_silent_instrument_ends_the_behavior_with_the_heat_off() {
    let mut r = rig("");
    r.start_heat();
    r.steps(400);
    assert_eq!(r.owner().run, RunStatus::Running);
    assert_eq!(r.raw("do.ch6"), 1);
    r.fault(SILENT);
    r.steps(400);
    let owner = r.owner();
    assert_eq!(owner.run, RunStatus::Failed, "{owner:?}");
    // `stopped`, set by its `on_abort`.
    assert_eq!(owner.state.map(|s| s.0), Some(4));
    assert_eq!((r.raw("e5cc.run"), r.raw("do.ch6")), (0, 0));
}

#[test]
fn an_open_sensor_is_a_fault() {
    let mut r = rig("");
    r.heat();
    r.fault(InstrumentFault {
        input_error: true,
        ..InstrumentFault::default()
    });
    r.steps(50);
    assert_eq!(r.tc().fault, Some(TemperatureFault::IoInvalid));
    // Its power has no fault of its own, and is shown.
    assert!(r.tc().power.is_some());
}

/// With no interlock on the contactor, its opening is seen only in the
/// temperature.
#[test]
fn without_power_it_deviates_and_then_times_out() {
    let mut r = rig_on(&without_interlocks(), "");
    r.heat();
    r.send(CONTACTOR, DeviceCommand::SwitchOff);
    r.steps(1000);
    let s = r.tc();
    assert_eq!((s.fault, s.run), (Some(TemperatureFault::Deviation), false));
    r.send(HEATER, DeviceCommand::Reset);
    r.set(80.0);
    r.steps(3100);
    let s = r.tc();
    assert_eq!(s.fault, Some(TemperatureFault::SettleTimeout));
    assert!(s.temperature.unwrap() < 40.0, "{s:?}");
}

/// Without an interlock on the contactor, so that it is the controller's
/// own `on_fault` that is seen.
#[test]
fn hold_runs_on_and_all_off_stops() {
    for (more, runs) in [("", false), ("on_fault = \"hold\"", true)] {
        let mut r = rig_on(&without_interlocks(), more);
        r.heat();
        r.fault(SILENT);
        r.steps(150);
        assert_eq!(r.tc().state, TemperatureState::Fault, "{more}");
        assert_eq!(r.tc().run, runs, "{more}");
        assert_eq!(r.raw("e5cc.run"), i32::from(runs));
        assert_eq!(r.raw("do.ch6"), 1);
        r.step(Some(Command::AllOff));
        r.steps(2);
        assert_eq!((r.raw("e5cc.run"), r.raw("do.ch6")), (0, 0), "{more}");
        // The set point's register keeps its value.
        assert_eq!(r.raw("e5cc.sp"), 800, "{more}");
        assert_eq!(r.tc().state, TemperatureState::Fault, "until Reset");
    }
}

/// With them, the contactor opens however the controller was set up.
#[test]
fn hold_does_not_keep_the_contactor_closed() {
    let mut r = rig("on_fault = \"hold\"");
    r.heat();
    r.fault(SILENT);
    r.steps(150);
    assert_eq!(r.raw("do.ch6"), 0);
    // Its own interlock on the contactor is lost, and stops it in its fault.
    assert_eq!((r.tc().state, r.tc().run), (TemperatureState::Fault, false));
}

#[test]
fn all_off_leaves_it_off_with_its_set_point() {
    let mut r = rig("");
    r.heat();
    r.step(Some(Command::AllOff));
    assert_eq!((r.raw("e5cc.run"), r.raw("do.ch6")), (0, 0));
    assert_eq!(r.raw("e5cc.sp"), 800);
    r.steps(200);
    assert_eq!(r.tc().state, TemperatureState::Off);
    assert_eq!(r.raw("e5cc.status.stopped"), 1);
}

#[test]
fn a_lost_bus_is_a_fault_and_nothing_starts_when_it_is_back() {
    let mut r = rig("on_fault = \"hold\"");
    r.heat();
    r.task.backend_mut().plugged = false;
    r.steps(20);
    let s = r.tc();
    assert_eq!(s.fault, Some(TemperatureFault::IoInvalid));
    assert!(!s.run, "hold does not hold without the bus");
    r.task.backend_mut().plugged = true;
    r.steps(400);
    assert_eq!((r.raw("e5cc.run"), r.raw("do.ch6")), (0, 0));
    assert_eq!(r.raw("e5cc.status.stopped"), 1);
}
