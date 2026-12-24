//! Devices in the cyclic task, on the simulator: the bench valve on do.ch1
//! with its switches on di.ch2 (open) and di.ch3 (closed), 300 ms of travel.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vc_api::{
    BusState, Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, IoDescription,
    OutputMode, SignalId, Snapshot,
};
use vc_config::{BENCH_CONFIG, BENCH_DEVICES, Catalogue, ResolvedBus, resolve, resolve_devices};
use vc_device::{BusDuration, BusTime, ValveFault, ValveState, ValveStatus};
use vc_io::{IoBackend, describe_with_devices};
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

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
    let text = BENCH_DEVICES.replace("on_fault = \"off\"", &format!("on_fault = \"{on_fault}\""));
    rig_text(&text)
}

/// One device, the first of `text`, on the bench.
fn rig_text(text: &str) -> Rig {
    let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", text, &bus).unwrap();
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
            commands.iter().copied().map(vc_api::Request::from),
            CycleStats::default(),
            &mut self.snap,
            &mut vc_api::Discard,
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
    for (on_fault, expect) in [("off", 0), ("hold", 1)] {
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

/// The valve is in a fault with its output held on when the cable is
/// pulled: plugged back in, nothing drives it (D24).
#[test]
fn an_output_held_in_a_fault_stays_off_after_a_lost_bus() {
    let mut r = rig("hold");
    r.steps(2);
    r.force("di.ch2", Some(0));
    r.command(DeviceCommand::Open);
    r.steps(201);
    assert_eq!(r.valve().fault, Some(ValveFault::OpenTimeout));
    assert_eq!(r.wire("do.ch1"), 1, "held");
    r.pull();
    r.steps(5);
    assert_eq!(r.raw("do.ch1"), 0);
    r.replug();
    for _ in 0..10 {
        r.steps(1);
        assert_eq!((r.raw("do.ch1"), r.wire("do.ch1")), (0, 0));
    }
    assert_eq!(r.valve().state, ValveState::Fault);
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
    for on_fault in ["off", "hold"] {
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
    let mut r = rig("hold");
    r.force("di.ch2", Some(0));
    r.command(DeviceCommand::Open);
    r.steps(200);
    assert_eq!(r.valve().state, ValveState::Fault);
    assert_eq!(r.raw("do.ch1"), 1);
    let rejected = r.snap.rejected_commands;
    r.step(&[Command::AllOff]);
    assert_eq!(r.raw("do.ch1"), 0);
    assert_eq!(r.valve().state, ValveState::Fault);
    assert_eq!(
        r.snap.rejected_commands, rejected,
        "all off is not a mistake"
    );
    r.steps(2);
    assert_eq!(r.wire("do.ch1"), 0);
}

#[test]
fn shutdown_and_drop_leave_every_output_off() {
    for on_fault in ["off", "hold"] {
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

// Outcomes (Goal 5, D53): one per request, in the cycle that handles it.

/// A sink with no room, as a full outcome ring.
struct Full;

impl vc_api::OutcomeSink for Full {
    fn push(&mut self, _: vc_api::Outcome) -> bool {
        false
    }
}

impl Rig {
    /// One cycle with `commands` numbered from 1; the outcomes, by seq.
    fn outcomes(&mut self, commands: &[Command]) -> Vec<(u32, vc_api::CommandResult)> {
        let cycle = self.task.next_cycle();
        let mut outcomes = Vec::new();
        let requests = (1..)
            .zip(commands)
            .map(|(seq, c)| vc_api::Request::new(seq, *c));
        self.task.step(
            requests,
            CycleStats::default(),
            &mut self.snap,
            &mut outcomes,
        );
        assert_eq!(outcomes.len(), commands.len(), "one outcome per request");
        assert!(outcomes.iter().all(|o| o.cycle == cycle));
        let mut by_seq: Vec<_> = outcomes.iter().map(|o| (o.seq, o.result)).collect();
        by_seq.sort_by_key(|(seq, _)| *seq);
        by_seq
    }

    fn digital(&self, name: &str, on: bool) -> Command {
        Command::SetDigital {
            signal: SignalId(u16::try_from(self.sig(name)).unwrap()),
            mode: OutputMode::Manual { on },
        }
    }

    fn analog(&self, name: &str, value: f32) -> Command {
        Command::SetAnalog {
            signal: SignalId(u16::try_from(self.sig(name)).unwrap()),
            value,
        }
    }
}

fn device(device: DeviceId, command: DeviceCommand) -> Command {
    Command::Device { device, command }
}

#[test]
fn each_reject_reason_is_reported_as_its_outcome() {
    use vc_api::CommandResult::{Applied, Rejected};
    use vc_api::RejectReason as R;
    let mut r = rig("off");
    r.steps(3);
    let before = r.snap.rejected_commands;
    let commands = [
        r.digital("do.ch2", true),
        r.digital("di.ch1", true),
        r.digital("do.ch1", true),
        r.analog("ao.ch1.value", f32::NAN),
        r.analog("do.ch2", 1.0),
        r.analog("ao.ch1.value", 2.0),
        Command::SetDigital {
            signal: SignalId(999),
            mode: OutputMode::Manual { on: true },
        },
        device(DeviceId(9), DeviceCommand::Open),
        device(V1_ID, DeviceCommand::SetFlow(1.0)),
        device(V1_ID, DeviceCommand::Reset),
        device(V1_ID, DeviceCommand::Open),
    ];
    let got = r.outcomes(&commands);
    let expected = [
        Applied,
        Rejected(R::WrongKind),
        Rejected(R::OwnedByDevice),
        Rejected(R::NotANumber),
        Rejected(R::WrongKind),
        Applied,
        Rejected(R::UnknownTarget),
        Rejected(R::UnknownTarget),
        Rejected(R::WrongKind),
        // Reset is the device's own refusal: the valve is not in fault.
        Rejected(R::RefusedByDevice),
        Rejected(R::AlreadyPending),
    ];
    let got: Vec<_> = got.into_iter().map(|(_, result)| result).collect();
    assert_eq!(got, expected);
    let rejected = expected.iter().filter(|e| **e != Applied).count() as u64;
    assert_eq!(r.snap.rejected_commands, before + rejected);

    // Open, on its own, is applied when the valve steps in the same cycle.
    assert_eq!(
        r.outcomes(&[device(V1_ID, DeviceCommand::Open)]),
        [(1, Applied)]
    );
    assert_eq!(r.valve().state, ValveState::Opening);
}

#[test]
fn all_off_overrides_a_device_command_of_the_same_cycle() {
    use vc_api::CommandResult::{Applied, Rejected};
    let mut r = rig("off");
    r.steps(3);
    let got = r.outcomes(&[device(V1_ID, DeviceCommand::Open), Command::AllOff]);
    assert_eq!(
        got,
        [
            (1, Rejected(vc_api::RejectReason::OverriddenByAllOff)),
            (2, Applied)
        ]
    );
    assert_eq!(r.valve().state, ValveState::Closed);
}

#[test]
fn without_process_data_only_all_off_is_applied() {
    use vc_api::CommandResult::{Applied, Rejected};
    use vc_api::RejectReason as R;
    let mut r = rig("off");
    r.steps(3);
    r.pull();
    let got = r.outcomes(&[
        r.digital("do.ch2", true),
        device(V1_ID, DeviceCommand::Open),
        Command::AllOff,
    ]);
    assert_eq!(
        got,
        [
            (1, Rejected(R::NotExchanging)),
            (2, Rejected(R::NotExchanging)),
            (3, Applied)
        ]
    );
}

#[test]
fn a_full_outcome_ring_is_counted_and_control_goes_on() {
    let mut r = rig("off");
    r.steps(3);
    let before = r.snap.rejected_commands;
    let commands = [
        device(V1_ID, DeviceCommand::Open),
        r.digital("do.ch2", true),
        r.digital("di.ch1", true),
    ];
    let requests = commands.iter().copied().map(vc_api::Request::from);
    r.task
        .step(requests, CycleStats::default(), &mut r.snap, &mut Full);
    assert_eq!(r.snap.outcomes_lost, 3);
    assert_eq!(r.snap.rejected_commands, before + 1);
    assert_eq!(r.valve().state, ValveState::Opening, "applied all the same");
    assert_eq!(r.raw("do.ch2"), 1);
    r.step(&[]);
    assert_eq!(r.snap.outcomes_lost, 3, "the count is carried");
}

// Interlocks (Goal 6): the bench valve with its commented interlock, and a
// two-position device, which can be interlocked in both directions.

#[test]
fn the_bench_valve_interlock_blocks_open_and_never_close() {
    common::interlock_blocks_and_releases(
        BENCH_CONFIG,
        &common::with_bench_interlock(BENCH_DEVICES),
        "di.ch8",
        DeviceCommand::Open,
        DeviceCommand::Close,
    );
}

/// Either direction can be interlocked; with only Actuate interlocked,
/// Return is never blocked, and the other way round.
#[test]
fn a_two_position_device_can_be_interlocked_either_way() {
    for (blocked, safe, id) in [
        (
            DeviceCommand::Actuate,
            DeviceCommand::Return,
            "two_position.actuate",
        ),
        (
            DeviceCommand::Return,
            DeviceCommand::Actuate,
            "two_position.return",
        ),
    ] {
        let text = format!(
            r#"
[[device]]
name = "pins"
type = "two_position"
output = "do.ch4"
actuated_travel_ms = 100
rest_travel_ms = 100
on_fault = "off"

[[device.interlock]]
commands = ["{id}"]
require = [{{ signal = "di.ch8", on = true }}]
"#
        );
        common::interlock_blocks_and_releases(BENCH_CONFIG, &text, "di.ch8", blocked, safe);
    }
}

/// Found on the target in Goal 6 step 6.8: a valve with no switches has no
/// inputs to go invalid, so a lost bus did not fault it, and when the
/// cable was plugged back in its output came back on. It must fault like
/// any other device and stay off until Reset and a new command.
#[test]
fn bus_loss_faults_a_valve_with_no_switches_and_its_output_stays_off() {
    for on_fault in ["off", "hold"] {
        let mut r = rig_text(&format!(
            r#"
[[device]]
name = "v_travel"
type = "valve"
normally = "closed"
output = "do.ch1"
open_travel_ms = 100
close_travel_ms = 100
on_fault = "{on_fault}"
"#
        ));
        r.steps(20);
        r.command(DeviceCommand::Open);
        r.steps(20);
        assert_eq!(r.valve().state, ValveState::Open);
        assert_eq!(r.wire("do.ch1"), 1);

        r.pull();
        r.steps(5);
        let v = r.valve();
        assert_eq!(
            (v.state, v.fault),
            (ValveState::Fault, Some(ValveFault::IoInvalid)),
            "{on_fault}"
        );
        assert_eq!(r.wire("do.ch1"), 0, "{on_fault}");

        r.replug();
        r.steps(10);
        assert_eq!(r.valve().state, ValveState::Fault, "{on_fault}");
        assert_eq!(r.raw("do.ch1"), 0, "{on_fault}: stays off");
        assert_eq!(r.wire("do.ch1"), 0, "{on_fault}: stays off");
        r.command(DeviceCommand::Reset);
        r.steps(20);
        assert_eq!(r.valve().state, ValveState::Closed, "{on_fault}");
        assert_eq!(r.wire("do.ch1"), 0);
    }
}

// Trips (Goal 8): losing the input sends `on_lost`.

#[test]
fn the_bench_valve_closes_when_its_interlock_is_lost() {
    let text = common::with_bench_interlock(BENCH_DEVICES) + "on_lost = \"valve.close\"\n";
    common::trip_sends_on_lost(BENCH_CONFIG, &text, "di.ch8", &[], DeviceCommand::Open);
}

/// Towards rest, with `commands` left out.
#[test]
fn a_two_position_device_and_a_valve_trip_towards_rest() {
    for (kind, extra, on_lost, away) in [
        (
            "two_position",
            "actuated_travel_ms = 100\nrest_travel_ms = 100",
            "two_position.return",
            DeviceCommand::Actuate,
        ),
        (
            "valve",
            "normally = \"closed\"\nopen_travel_ms = 100\nclose_travel_ms = 100",
            "valve.close",
            DeviceCommand::Open,
        ),
    ] {
        let text = format!(
            r#"
[[device]]
name = "d"
type = "{kind}"
output = "do.ch4"
{extra}
on_fault = "off"

[[device.interlock]]
require = [{{ signal = "di.ch8", on = true }}]
on_lost = "{on_lost}"
"#
        );
        common::trip_sends_on_lost(BENCH_CONFIG, &text, "di.ch8", &[], away);
    }
}
