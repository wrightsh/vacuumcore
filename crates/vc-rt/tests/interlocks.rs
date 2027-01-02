//! Interlocks in the cyclic task (Goal 6 step 6.3), on the demo tool:
//! the oxygen and hydrogen valves block each other, and the gate valve
//! opens only below 0.1 Torr and closes only with the arm home.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vc_api::CommandResult::{Applied, Rejected};
use vc_api::{
    BusState, Command, CommandResult, CycleStats, DeviceCommand, DeviceId, DeviceStatus,
    InterlockAction, IoDescription, RejectReason, Request, Snapshot,
};
use vc_config::{
    Catalogue, DEMO_DEVICES, ResolvedBus, demo_bus_without_plasma, resolve, resolve_devices,
};
use vc_device::{BusTime, ValveState};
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
    bus: ResolvedBus,
    description: IoDescription,
    task: CyclicTask<Pullable>,
    snap: Snapshot,
    plugged: Arc<AtomicBool>,
    next_seq: u32,
}

/// Raw value of the chamber gauge's input for `volts` (32767 is 10 V).
/// 1 V per decade with 6 V at 1 Torr: 5 V is 0.1 Torr.
fn gauge_raw(volts: f32) -> i32 {
    (volts / 10.0 * 32767.0) as i32
}

/// Without the demo's plasma: the readings are forced, and not the pressure
/// it would be in.
fn rig_with(devices: &str) -> Rig {
    let bus = resolve(
        "bus.toml",
        &demo_bus_without_plasma(),
        &Catalogue::builtin().unwrap(),
    )
    .unwrap();
    let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let plugged = Arc::new(AtomicBool::new(true));
    // The chamber held at 1 mTorr (3 V): these tests are not about pumping down.
    let mut sim = SimBackend::new(&bus, true);
    sim.force_input(bus.signal("ai.ch1.value").unwrap(), Some(9830));
    let backend = Pullable {
        sim,
        plugged: Arc::clone(&plugged),
    };
    let mut r = Rig {
        task: CyclicTask::with_devices(backend, &bus, &devices, 100.0),
        snap: Snapshot::for_description(&description),
        description,
        bus,
        plugged,
        next_seq: 1,
    };
    // A valve with no switches spends its travel time (250 ms) closing at
    // startup, so `closed` does not hold until then. The snapshot before
    // the first cycle shows every valve closed, so step first.
    r.steps(2);
    for name in ["chamber.v_o2", "chamber.v_h2"] {
        r.settle(name, ValveState::Closed);
    }
    r
}

fn rig() -> Rig {
    rig_with(DEMO_DEVICES)
}

impl Rig {
    fn id(&self, name: &str) -> DeviceId {
        let n = self
            .description
            .devices
            .iter()
            .position(|d| d.name == name)
            .unwrap();
        DeviceId(u16::try_from(n).unwrap())
    }

    /// One cycle with `commands`; their results, in the order given.
    fn send(&mut self, commands: &[(&str, DeviceCommand)]) -> Vec<CommandResult> {
        let first = self.next_seq;
        let requests: Vec<Request> = commands
            .iter()
            .map(|(name, command)| {
                let seq = self.next_seq;
                self.next_seq += 1;
                Request::new(
                    seq,
                    Command::Device {
                        device: self.id(name),
                        command: *command,
                    },
                )
            })
            .collect();
        let mut outcomes = Vec::new();
        self.task.step(
            requests,
            CycleStats::default(),
            &mut self.snap,
            &mut outcomes,
        );
        assert_eq!(outcomes.len(), commands.len(), "one outcome per request");
        (first..self.next_seq)
            .map(|seq| outcomes.iter().find(|o| o.seq == seq).unwrap().result)
            .collect()
    }

    /// One cycle with `command`; its result.
    fn command(&mut self, command: Command) -> CommandResult {
        let seq = self.next_seq;
        self.next_seq += 1;
        let mut outcomes = Vec::new();
        self.task.step(
            [Request::new(seq, command)],
            CycleStats::default(),
            &mut self.snap,
            &mut outcomes,
        );
        let mine: Vec<_> = outcomes.iter().filter(|o| o.seq == seq).collect();
        assert_eq!(mine.len(), 1, "one outcome");
        mine[0].result
    }

    fn latch(&mut self, name: &str, action: InterlockAction) -> CommandResult {
        let device = self.id(name);
        self.command(Command::Interlock { device, action })
    }

    fn overridden(&self, name: &str) -> bool {
        self.snap.interlocks[self.id(name).index()].overridden
    }

    fn one(&mut self, name: &str, command: DeviceCommand) -> CommandResult {
        self.send(&[(name, command)])[0]
    }

    fn step(&mut self, commands: &[Command]) {
        self.task.step(
            commands.iter().copied().map(Request::from),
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

    fn valve(&self, name: &str) -> ValveState {
        match self.snap.devices[self.id(name).index()] {
            DeviceStatus::Valve(v) => v.state,
            other => panic!("not a valve: {other:?}"),
        }
    }

    /// Step until the valve is open or closed, at most 5 s.
    fn settle(&mut self, name: &str, state: ValveState) {
        for _ in 0..500 {
            if self.valve(name) == state {
                return;
            }
            self.step(&[]);
        }
        panic!("{name} is {:?}, not {state:?}", self.valve(name));
    }

    fn unmet(&self, name: &str) -> u16 {
        self.snap.interlocks[self.id(name).index()].unmet
    }

    fn force(&mut self, signal: &str, raw: Option<i32>) {
        let s = self.bus.signal(signal).unwrap();
        self.task.backend_mut().sim.force_input(s, raw);
    }
}

const INTERLOCKED: CommandResult = Rejected(RejectReason::Interlocked);

#[test]
fn oxygen_does_not_open_while_hydrogen_is_open() {
    let mut r = rig();
    assert_eq!(r.unmet("chamber.v_o2"), 0, "hydrogen closed");
    assert_eq!(r.unmet("chamber.v_h2"), 0, "oxygen closed");

    assert_eq!(r.one("chamber.v_h2", DeviceCommand::Open), Applied);
    assert_eq!(r.valve("chamber.v_h2"), ValveState::Opening);
    assert_eq!(r.unmet("chamber.v_o2"), 0b1, "not closed while opening");
    r.settle("chamber.v_h2", ValveState::Open);

    let before = r.snap.rejected_commands;
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Open), INTERLOCKED);
    assert_eq!(r.snap.rejected_commands, before + 1);
    r.steps(3);
    assert_eq!(r.valve("chamber.v_o2"), ValveState::Closed, "never moved");
    // Closing is not interlocked here, and unblocks oxygen once closed.
    assert_eq!(r.one("chamber.v_h2", DeviceCommand::Close), Applied);
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Open), INTERLOCKED);
    r.settle("chamber.v_h2", ValveState::Closed);
    assert_eq!(r.unmet("chamber.v_o2"), 0);
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Open), Applied);
    // And now the other way round.
    assert_eq!(r.unmet("chamber.v_h2"), 0b1);
    assert_eq!(r.one("chamber.v_h2", DeviceCommand::Open), INTERLOCKED);
}

/// Both Opens arrive in one cycle, in either order: the valve that steps
/// first opens, and the second sees it is no longer closed (D65).
#[test]
fn two_opens_in_one_cycle_cannot_both_pass() {
    for order in [
        ["chamber.v_o2", "chamber.v_h2"],
        ["chamber.v_h2", "chamber.v_o2"],
    ] {
        let mut r = rig();
        let got = r.send(&[
            (order[0], DeviceCommand::Open),
            (order[1], DeviceCommand::Open),
        ]);
        let applied: Vec<_> = order
            .iter()
            .zip(&got)
            .filter(|(_, result)| **result == Applied)
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(applied, ["chamber.v_o2"], "{order:?}: {got:?}");
        assert!(got.contains(&INTERLOCKED), "{order:?}: {got:?}");
        assert_eq!(r.valve("chamber.v_o2"), ValveState::Opening);
        assert_eq!(r.valve("chamber.v_h2"), ValveState::Closed);
        r.settle("chamber.v_o2", ValveState::Open);
        assert_eq!(r.valve("chamber.v_h2"), ValveState::Closed);
    }
}

#[test]
fn the_gate_valve_opens_only_below_its_pressure() {
    let mut r = rig();
    let gate = "chamber.v_gate";
    // 7 V is 10 Torr.
    r.force("ai.ch1.value", Some(gauge_raw(7.0)));
    r.steps(2);
    assert_eq!(r.unmet(gate), 0b01, "open's interlock, not close's");
    assert_eq!(r.one(gate, DeviceCommand::Open), INTERLOCKED);
    // 5.5 V is about 0.3 Torr: still too high.
    r.force("ai.ch1.value", Some(gauge_raw(5.5)));
    r.steps(2);
    assert_eq!(r.one(gate, DeviceCommand::Open), INTERLOCKED);
    // 4 V is 0.01 Torr.
    r.force("ai.ch1.value", Some(gauge_raw(4.0)));
    r.steps(2);
    assert_eq!(r.unmet(gate), 0);
    assert_eq!(r.one(gate, DeviceCommand::Open), Applied);
    r.settle(gate, ValveState::Open);
}

#[test]
fn the_gate_valve_closes_only_with_the_arm_home_but_all_off_still_closes_it() {
    let mut r = rig();
    let gate = "chamber.v_gate";
    assert_eq!(r.one(gate, DeviceCommand::Open), Applied);
    r.settle(gate, ValveState::Open);

    r.force("di_rf.arm_home", Some(0));
    r.steps(2);
    assert_eq!(r.unmet(gate), 0b10, "close's interlock");
    assert_eq!(r.one(gate, DeviceCommand::Close), INTERLOCKED);
    r.steps(3);
    assert_eq!(r.valve(gate), ValveState::Open);

    // All off is never interlocked (D68).
    r.step(&[Command::AllOff]);
    r.settle(gate, ValveState::Closed);

    r.force("di_rf.arm_home", Some(1));
    r.steps(2);
    assert_eq!(r.unmet(gate), 0);
    assert_eq!(r.one(gate, DeviceCommand::Open), Applied);
    r.settle(gate, ValveState::Open);
    assert_eq!(r.one(gate, DeviceCommand::Close), Applied);
    r.settle(gate, ValveState::Closed);
}

#[test]
fn a_valve_with_no_switches_is_not_closed_until_its_travel_time_has_passed() {
    let bus = resolve(
        "bus.toml",
        &demo_bus_without_plasma(),
        &Catalogue::builtin().unwrap(),
    )
    .unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let mut snap = Snapshot::for_description(&description);
    let o2 = description
        .devices
        .iter()
        .position(|d| d.name == "chamber.v_o2")
        .unwrap();
    task.step([], CycleStats::default(), &mut snap, &mut vc_api::Discard);
    assert_eq!(snap.interlocks[o2].unmet, 0b1, "hydrogen still closing");
    for _ in 0..30 {
        task.step([], CycleStats::default(), &mut snap, &mut vc_api::Discard);
    }
    assert_eq!(snap.interlocks[o2].unmet, 0, "after 250 ms");
}

/// While process data is missing, no condition holds.
#[test]
fn a_lost_bus_fails_every_condition() {
    let mut r = rig();
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(5);
    assert_eq!(r.unmet("chamber.v_gate"), 0b11);
    assert_eq!(r.unmet("chamber.v_o2"), 0b1);
    assert_eq!(r.unmet("chamber.v_h2"), 0b1);

    assert_eq!(
        r.one("chamber.v_o2", DeviceCommand::Open),
        Rejected(RejectReason::NotExchanging)
    );

    // A lost bus faults every device, valves with no switches too (found
    // on the target in 6.8), so hydrogen is not closed until it is reset,
    // and oxygen stays blocked until then.
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(2);
    assert_eq!(r.valve("chamber.v_h2"), ValveState::Fault);
    assert_eq!(
        r.unmet("chamber.v_gate"),
        0,
        "the gauge and the input are back"
    );
    assert_eq!(
        r.unmet("chamber.v_o2"),
        0b1,
        "hydrogen in fault is not closed"
    );
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Open), INTERLOCKED);
    assert_eq!(r.one("chamber.v_h2", DeviceCommand::Reset), Applied);
    r.settle("chamber.v_h2", ValveState::Closed);
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Reset), Applied);
    r.settle("chamber.v_o2", ValveState::Closed);
    assert_eq!(r.unmet("chamber.v_o2"), 0);
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Open), Applied);
}

/// An MFC interlocked on its valve: a flow is blocked, zero never is.
/// The demo's trip on the oxygen MFC (Goal 11 step 11.4) gives way to
/// an interlock on its valve alone.
#[test]
fn a_flow_of_zero_is_never_interlocked() {
    let start = DEMO_DEVICES.find("# Oxygen flows only").unwrap();
    let end = start + DEMO_DEVICES[start..].find("[[device]]").unwrap();
    let text = format!(
        "{}[[device.interlock]]\ncommands = [\"mfc.set_flow\"]\n\
         require = [{{ device = \"v_o2\", state = \"open\" }}]\n\n{}",
        &DEMO_DEVICES[..start],
        &DEMO_DEVICES[end..]
    );
    let mut r = rig_with(&text);
    let mfc = "chamber.mfc_o2";
    assert_eq!(r.one(mfc, DeviceCommand::SetFlow(10.0)), INTERLOCKED);
    assert_eq!(r.one(mfc, DeviceCommand::SetFlow(0.0)), Applied);
    assert_eq!(
        r.one(mfc, DeviceCommand::SetFlow(-1.0)),
        Applied,
        "clamped to zero"
    );
    // Not a number is the device's own refusal, not the interlock's.
    assert_eq!(
        r.one(mfc, DeviceCommand::SetFlow(f32::NAN)),
        Rejected(RejectReason::RefusedByDevice)
    );
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Open), Applied);
    r.settle("chamber.v_o2", ValveState::Open);
    assert_eq!(r.one(mfc, DeviceCommand::SetFlow(10.0)), Applied);
}

#[test]
fn a_device_without_interlocks_is_never_interlocked() {
    let mut r = rig();
    assert_eq!(r.unmet("chamber.v_ar"), 0);
    assert_eq!(r.one("chamber.v_ar", DeviceCommand::Open), Applied);
}

// The override latch (step 6.4, D67).

use InterlockAction::{Override, Release};

/// Hydrogen open, so oxygen is blocked.
fn hydrogen_open() -> Rig {
    let mut r = rig();
    assert_eq!(r.one("chamber.v_h2", DeviceCommand::Open), Applied);
    r.settle("chamber.v_h2", ValveState::Open);
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Open), INTERLOCKED);
    r
}

#[test]
fn an_override_lets_the_blocked_command_through_and_release_ends_it() {
    let mut r = hydrogen_open();
    assert!(!r.overridden("chamber.v_o2"));
    assert_eq!(r.latch("chamber.v_o2", Override), Applied);
    assert!(r.overridden("chamber.v_o2"));
    assert!(!r.overridden("chamber.v_h2"), "one latch per device");
    // The interlock still does not hold; it is bypassed.
    assert_eq!(r.unmet("chamber.v_o2"), 0b1);
    // An override moves nothing.
    r.steps(3);
    assert_eq!(r.valve("chamber.v_o2"), ValveState::Closed);
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Open), Applied);
    r.settle("chamber.v_o2", ValveState::Open);
    // Overriding again is harmless.
    assert_eq!(r.latch("chamber.v_o2", Override), Applied);

    assert_eq!(r.latch("chamber.v_o2", Release), Applied);
    assert!(!r.overridden("chamber.v_o2"));
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Close), Applied);
    r.settle("chamber.v_o2", ValveState::Closed);
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Open), INTERLOCKED);
    // Releasing what is not overridden is harmless too.
    assert_eq!(r.latch("chamber.v_o2", Release), Applied);
}

#[test]
fn an_override_does_not_bypass_an_interlock_that_forbids_it() {
    let mut r = rig();
    let gate = "chamber.v_gate";
    assert_eq!(r.one(gate, DeviceCommand::Open), Applied);
    r.settle(gate, ValveState::Open);
    r.force("di_rf.arm_home", Some(0));
    r.force("ai.ch1.value", Some(gauge_raw(7.0)));
    r.steps(2);
    assert_eq!(r.unmet(gate), 0b11);

    // The gate valve's open interlock can be overridden, its close one not.
    assert_eq!(r.latch(gate, Override), Applied);
    assert_eq!(r.one(gate, DeviceCommand::Close), INTERLOCKED);
    r.force("di_rf.arm_home", Some(1));
    r.steps(2);
    assert_eq!(r.one(gate, DeviceCommand::Close), Applied);
    r.settle(gate, ValveState::Closed);
    // At 10 Torr the open interlock does not hold, but is overridden.
    assert_eq!(r.one(gate, DeviceCommand::Open), Applied);
}

#[test]
fn a_device_with_nothing_to_override_refuses_the_latch() {
    let mut r = rig();
    for action in [Override, Release] {
        assert_eq!(
            r.latch("chamber.v_ar", action),
            Rejected(RejectReason::NothingToOverride)
        );
    }
    assert!(!r.overridden("chamber.v_ar"));
    let unknown = Command::Interlock {
        device: DeviceId(99),
        action: Override,
    };
    assert_eq!(r.command(unknown), Rejected(RejectReason::UnknownTarget));
}

#[test]
fn all_off_clears_every_override() {
    let mut r = hydrogen_open();
    assert_eq!(r.latch("chamber.v_o2", Override), Applied);
    assert_eq!(r.latch("chamber.v_gate", Override), Applied);
    r.step(&[Command::AllOff]);
    assert!(!r.overridden("chamber.v_o2"));
    assert!(!r.overridden("chamber.v_gate"));
    // All off closed hydrogen too, so open it again to see oxygen blocked.
    r.settle("chamber.v_h2", ValveState::Closed);
    assert_eq!(r.one("chamber.v_h2", DeviceCommand::Open), Applied);
    r.settle("chamber.v_h2", ValveState::Open);
    assert_eq!(r.one("chamber.v_o2", DeviceCommand::Open), INTERLOCKED);
}

#[test]
fn a_lost_bus_clears_every_override_and_none_can_be_set_without_process_data() {
    let mut r = hydrogen_open();
    assert_eq!(r.latch("chamber.v_o2", Override), Applied);
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(5);
    assert!(!r.overridden("chamber.v_o2"));
    assert_eq!(
        r.latch("chamber.v_o2", Override),
        Rejected(RejectReason::NotExchanging)
    );
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(2);
    assert!(!r.overridden("chamber.v_o2"));
}

/// A short glitch, too short to count as a lost bus, leaves the latch.
#[test]
fn a_short_glitch_keeps_the_override() {
    let mut r = hydrogen_open();
    assert_eq!(r.latch("chamber.v_o2", Override), Applied);
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(1);
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(1);
    assert!(r.overridden("chamber.v_o2"));
}

// Trips (Goal 8 step 8.3): the gate valve closes by itself when the
// chamber goes above 0.1 Torr.

/// The demo tool with `on_lost = "valve.close"`, and `more`, on the gate
/// valve's pressure interlock.
fn tripping(more: &str) -> Rig {
    let reason = "reason = \"chamber below 0.1 Torr\"\non_lost = \"valve.close\"\n";
    assert_eq!(DEMO_DEVICES.matches(reason).count(), 1);
    let with = format!("{reason}{more}");
    rig_with(&DEMO_DEVICES.replace(reason, &with))
}

const GATE: &str = "chamber.v_gate";
const GAUGE: &str = "ai.ch1.value";

/// The gate open at 1 mTorr.
fn gate_open(more: &str) -> Rig {
    let mut r = tripping(more);
    assert_eq!(r.one(GATE, DeviceCommand::Open), Applied);
    r.settle(GATE, ValveState::Open);
    assert_eq!(r.tripped(GATE), 0);
    r
}

impl Rig {
    fn tripped(&self, name: &str) -> u16 {
        self.snap.interlocks[self.id(name).index()].tripped
    }

    fn held(&self, name: &str) -> u16 {
        self.snap.interlocks[self.id(name).index()].held
    }
}

#[test]
fn the_gate_valve_closes_when_the_pressure_is_lost_and_stays_closed() {
    let mut r = gate_open("");
    // 10 Torr. The gauge is after the valve in the file, so the valve
    // sees it a cycle later.
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(2);
    assert_eq!(r.valve(GATE), ValveState::Closing);
    assert_eq!((r.tripped(GATE), r.held(GATE)), (0b1, 0));
    r.settle(GATE, ValveState::Closed);
    // The command the trip undoes is blocked, listed in the file or not.
    assert_eq!(r.one(GATE, DeviceCommand::Open), INTERLOCKED);
    assert_eq!(r.tripped(GATE), 0b1);

    // Back at 1 mTorr nothing moves by itself.
    r.force(GAUGE, Some(gauge_raw(3.0)));
    r.steps(20);
    assert_eq!(r.unmet(GATE), 0);
    assert_eq!(r.valve(GATE), ValveState::Closed);
    assert_eq!(r.tripped(GATE), 0b1, "shown until the next command");
    assert_eq!(r.one(GATE, DeviceCommand::Open), Applied);
    assert_eq!(r.tripped(GATE), 0);
    r.settle(GATE, ValveState::Open);
}

/// A reading that cannot say the pressure is below the limit trips too.
#[test]
fn a_gauge_over_its_range_trips() {
    let mut r = gate_open("");
    r.force(GAUGE, Some(32767));
    r.steps(2);
    assert_eq!(r.tripped(GATE), 0b1);
    r.settle(GATE, ValveState::Closed);
}

/// So does a gauge that cannot be read at all, at a good raw value.
#[test]
fn an_invalid_gauge_trips() {
    let mut r = gate_open("");
    r.force("ai.ch1.error", Some(1));
    r.steps(3);
    assert_eq!(r.tripped(GATE), 0b1);
    r.settle(GATE, ValveState::Closed);
}

/// A trip reverses a valve that is still opening.
#[test]
fn a_trip_turns_an_opening_valve_round() {
    let mut r = tripping("");
    assert_eq!(r.one(GATE, DeviceCommand::Open), Applied);
    r.steps(2);
    assert_eq!(r.valve(GATE), ValveState::Opening);
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(2);
    assert_eq!(r.valve(GATE), ValveState::Closing);
    assert_eq!(r.tripped(GATE), 0b1);
}

#[test]
fn a_loss_shorter_than_the_delay_does_nothing() {
    // 100 ms is 10 cycles of the demo tool.
    let mut r = gate_open("on_lost_delay_ms = 100\n");
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(5);
    assert_eq!(r.unmet(GATE), 0b1);
    // Blocked at once, whatever the delay.
    assert_eq!(r.one(GATE, DeviceCommand::Open), INTERLOCKED);
    r.force(GAUGE, Some(gauge_raw(3.0)));
    r.steps(30);
    assert_eq!((r.valve(GATE), r.tripped(GATE)), (ValveState::Open, 0));

    // The delay starts again with each loss: twice 60 ms is not 100 ms.
    for _ in 0..2 {
        r.force(GAUGE, Some(gauge_raw(7.0)));
        r.steps(6);
        r.force(GAUGE, Some(gauge_raw(3.0)));
        r.steps(3);
    }
    assert_eq!((r.valve(GATE), r.tripped(GATE)), (ValveState::Open, 0));

    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(8);
    assert_eq!(r.valve(GATE), ValveState::Open, "80 ms");
    r.steps(5);
    assert_eq!(r.tripped(GATE), 0b1);
    r.settle(GATE, ValveState::Closed);
}

/// A command pending in the cycle of a trip is refused, and the trip's
/// goes through.
#[test]
fn a_trip_displaces_a_pending_command() {
    let mut r = gate_open("");
    r.force(GAUGE, Some(gauge_raw(7.0)));
    let results: Vec<_> = (0..3).map(|_| r.one(GATE, DeviceCommand::Reset)).collect();
    assert_eq!(
        results.iter().filter(|x| **x == INTERLOCKED).count(),
        1,
        "{results:?}"
    );
    assert_eq!(r.tripped(GATE), 0b1);
    r.settle(GATE, ValveState::Closed);
}

/// The same command from a person in the trip's cycle is theirs.
#[test]
fn a_close_already_pending_is_not_a_trip() {
    let mut r = gate_open("on_lost_delay_ms = 50\n");
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(3);
    assert_eq!(r.one(GATE, DeviceCommand::Close), Applied);
    r.settle(GATE, ValveState::Closed);
    r.steps(20);
    assert_eq!(r.tripped(GATE), 0);
}

#[test]
fn a_device_in_fault_is_left_alone() {
    let mut r = gate_open("");
    // Both switches at once, for longer than the input filter.
    r.force("di.ch3", Some(1));
    r.force("di.ch4", Some(1));
    r.steps(30);
    assert_eq!(r.valve(GATE), ValveState::Fault);
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(10);
    assert_eq!((r.tripped(GATE), r.held(GATE)), (0, 0));
    assert_eq!(r.snap.rejected_commands, 0);
}

/// The gate valve open, with `on_fault = "hold"`, in a fault that holds its
/// output on: both switches at once, for longer than the input filter.
fn gate_held_in_fault() -> Rig {
    let at = DEMO_DEVICES.find("name = \"v_gate\"").unwrap();
    let (before, gate) = DEMO_DEVICES.split_at(at);
    let gate = gate.replacen("on_fault = \"off\"", "on_fault = \"hold\"", 1);
    let mut r = rig_with(&format!("{before}{gate}"));
    assert_eq!(r.one(GATE, DeviceCommand::Open), Applied);
    r.settle(GATE, ValveState::Open);
    r.force("di.ch3", Some(1));
    r.force("di.ch4", Some(1));
    r.steps(30);
    assert_eq!(r.valve(GATE), ValveState::Fault);
    assert_eq!(r.gate_output(), 1, "held");
    assert_eq!(r.tripped(GATE), 0);
    r
}

impl Rig {
    fn gate_output(&self) -> i32 {
        self.snap.raw[self.bus.signal("do.ch2").unwrap()]
    }
}

/// D173: a fault that holds the output on has not done what the trip is
/// for, so the trip switches the output off. The fault stays.
#[test]
fn a_trip_switches_off_an_output_held_on_in_a_fault() {
    use vc_api::behavior::EventKind;
    let mut r = gate_held_in_fault();
    let (mut client, mut core) = vc_api::local::link(r.description.clone(), 16);
    r.task.set_events(core.take_events().unwrap());
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(10);
    assert_eq!((r.valve(GATE), r.gate_output()), (ValveState::Fault, 0));
    assert_eq!((r.tripped(GATE), r.held(GATE)), (0b1, 0));
    assert_eq!(r.snap.rejected_commands, 0);
    let trips = client.events().map(|e| e.kind);
    let trips = trips.filter(|k| matches!(k, EventKind::Trip { .. }));
    assert_eq!(trips.count(), 1, "reported once");

    // The pressure returns: it stays off, and Reset finds it closing.
    r.force(GAUGE, Some(gauge_raw(3.0)));
    r.steps(10);
    assert_eq!((r.valve(GATE), r.gate_output()), (ValveState::Fault, 0));
    r.force("di.ch3", None);
    r.force("di.ch4", None);
    assert_eq!(r.one(GATE, DeviceCommand::Reset), Applied);
    assert_eq!(r.tripped(GATE), 0);
    r.settle(GATE, ValveState::Closed);
}

/// The override and the device's other interlocks hold for it too (D93).
#[test]
fn an_override_or_another_interlock_keeps_a_held_output_on() {
    let mut r = gate_held_in_fault();
    assert_eq!(r.latch(GATE, InterlockAction::Override), Applied);
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(10);
    assert_eq!((r.gate_output(), r.tripped(GATE)), (1, 0));
    r.force("di_rf.arm_home", Some(0));
    assert_eq!(r.latch(GATE, InterlockAction::Release), Applied);
    r.steps(5);
    assert_eq!((r.gate_output(), r.held(GATE)), (1, 0b1));
    r.force("di_rf.arm_home", Some(1));
    r.steps(2);
    assert_eq!((r.gate_output(), r.held(GATE)), (0, 0));
}

#[test]
fn an_override_suspends_a_trip_and_its_release_trips() {
    let mut r = gate_open("on_lost_delay_ms = 50\n");
    assert_eq!(r.latch(GATE, InterlockAction::Override), Applied);
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(30);
    assert_eq!((r.valve(GATE), r.tripped(GATE)), (ValveState::Open, 0));
    // The delay runs from the release, not from the loss.
    assert_eq!(r.latch(GATE, InterlockAction::Release), Applied);
    r.steps(3);
    assert_eq!((r.valve(GATE), r.tripped(GATE)), (ValveState::Open, 0));
    r.steps(5);
    assert_eq!(r.tripped(GATE), 0b1);
    r.settle(GATE, ValveState::Closed);
}

#[test]
fn a_trip_that_cannot_be_overridden_ignores_the_override() {
    let mut r = gate_open("override = false\n");
    // Nothing on the gate valve can be overridden now.
    assert_eq!(
        r.latch(GATE, InterlockAction::Override),
        Rejected(RejectReason::NothingToOverride)
    );
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(2);
    assert_eq!(r.tripped(GATE), 0b1);
}

/// D93: the close is blocked while the arm is not home; the trip is held
/// and goes through in the cycle the arm is home.
#[test]
fn a_trip_is_held_by_another_interlock_and_then_let_through() {
    let mut r = gate_open("");
    r.force("di_rf.arm_home", Some(0));
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(10);
    assert_eq!(r.valve(GATE), ValveState::Open);
    assert_eq!((r.tripped(GATE), r.held(GATE)), (0, 0b1));
    assert_eq!(r.snap.rejected_commands, 0, "a held trip is not a refusal");

    r.force("di_rf.arm_home", Some(1));
    r.steps(2);
    assert_eq!((r.tripped(GATE), r.held(GATE)), (0b1, 0));
    r.settle(GATE, ValveState::Closed);
}

#[test]
fn a_held_trip_ends_when_the_pressure_returns() {
    let mut r = gate_open("");
    r.force("di_rf.arm_home", Some(0));
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(5);
    assert_eq!(r.held(GATE), 0b1);
    r.force(GAUGE, Some(gauge_raw(3.0)));
    r.steps(3);
    assert_eq!((r.tripped(GATE), r.held(GATE)), (0, 0));
    r.force("di_rf.arm_home", Some(1));
    r.steps(5);
    assert_eq!(r.valve(GATE), ValveState::Open);
}

/// D68 stands: All off closes the valve whatever holds the trip.
#[test]
fn all_off_with_a_trip_held_still_turns_everything_off() {
    let mut r = gate_open("");
    r.force("di_rf.arm_home", Some(0));
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(5);
    assert_eq!(r.held(GATE), 0b1);
    r.step(&[Command::AllOff]);
    r.settle(GATE, ValveState::Closed);
    assert_eq!((r.tripped(GATE), r.held(GATE)), (0, 0));
}

/// A frame or two without process data is not a loss of the condition.
#[test]
fn missing_process_data_does_not_trip() {
    let mut r = gate_open("");
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(2);
    assert_eq!(r.unmet(GATE) & 0b1, 0b1, "shown as not met");
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(5);
    assert_eq!((r.valve(GATE), r.tripped(GATE)), (ValveState::Open, 0));
}

#[test]
fn a_lost_bus_forgets_what_tripped() {
    let mut r = gate_open("");
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(2);
    assert_eq!(r.tripped(GATE), 0b1);
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(5);
    assert_eq!(r.tripped(GATE), 0);
}

#[test]
fn a_trip_and_a_hold_are_each_reported_once() {
    use vc_api::behavior::{EventKind, Owner};
    let mut r = gate_open("");
    let (mut client, mut core) = vc_api::local::link(r.description.clone(), 16);
    r.task.set_events(core.take_events().unwrap());
    let gate = r.id(GATE);

    r.force("di_rf.arm_home", Some(0));
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(10);
    let held = EventKind::Trip {
        device: gate,
        interlock: 0,
        command: DeviceCommand::Close,
        held_by: Some(1),
    };
    let events: Vec<_> = client.events().collect();
    assert_eq!(events.iter().map(|e| e.kind).collect::<Vec<_>>(), [held]);
    // This rig loads no behaviors, so the gate valve's system is not an
    // owner and the event is the tool's.
    assert_eq!(events[0].owner, Owner::Tool);

    r.force("di_rf.arm_home", Some(1));
    r.steps(10);
    let sent = EventKind::Trip {
        device: gate,
        interlock: 0,
        command: DeviceCommand::Close,
        held_by: None,
    };
    let kinds: Vec<_> = client.events().map(|e| e.kind).collect();
    assert!(kinds.contains(&sent), "{kinds:?}");
    let trips = kinds.iter().filter(|k| matches!(k, EventKind::Trip { .. }));
    assert_eq!(trips.count(), 1, "{kinds:?}");
    assert_eq!(r.snap.events_lost, 0);
}

/// The demo's trips on RF and the gases (Goal 11 step 11.4): with both
/// flows and RF on, a turbo fault switches RF off, and it does not come
/// back on when the turbo is reset. The gases' ceiling is the 1 Torr
/// manometer's (Goal 13, D150): the turbo leaves them flowing, and the
/// manometer above 0.9 Torr sets both to zero.
#[test]
fn a_turbo_fault_switches_rf_off_and_the_manometer_the_gases() {
    use vc_device::{MfcState, RfState, TurboState};
    let mut r = rig();
    for (signal, raw) in vc_config::DEMO_PUMPED {
        r.force(signal, Some(raw));
    }
    r.steps(3);
    let gases = ["chamber.mfc_ar", "chamber.mfc_o2"];
    assert_eq!(r.unmet("chamber.rf"), 0b1, "turbo stopped, gate closed");
    for name in gases {
        assert_eq!(r.unmet(name), 0, "{name}: the manometer at 1 mTorr");
    }
    for name in gases.iter().chain(&["chamber.rf"]) {
        assert_eq!(
            r.snap.interlocks[r.id(name).index()].tripped,
            0,
            "{name}: at rest"
        );
    }
    assert_eq!(r.one("chamber.rf", DeviceCommand::RfOn), INTERLOCKED);

    assert_eq!(r.one("chamber.tmp", DeviceCommand::Start), Applied);
    assert_eq!(r.one("chamber.v_gate", DeviceCommand::Open), Applied);
    r.settle("chamber.v_gate", ValveState::Open);
    let status = |r: &Rig, name: &str| r.snap.devices[r.id(name).index()];
    assert!(
        matches!(status(&r, "chamber.tmp"), DeviceStatus::TurboPump(p) if p.state == TurboState::AtSpeed)
    );
    for name in gases.iter().chain(&["chamber.rf"]) {
        assert_eq!(r.unmet(name), 0, "{name}");
    }
    for valve in ["chamber.v_ar", "chamber.v_o2"] {
        assert_eq!(r.one(valve, DeviceCommand::Open), Applied);
        r.settle(valve, ValveState::Open);
    }
    let sent = r.send(&[
        ("chamber.mfc_ar", DeviceCommand::SetFlow(100.0)),
        ("chamber.mfc_o2", DeviceCommand::SetFlow(20.0)),
        ("chamber.rf", DeviceCommand::SetPower(300.0)),
    ]);
    assert_eq!(sent, [Applied; 3]);
    assert_eq!(r.one("chamber.rf", DeviceCommand::RfOn), Applied);
    let controlling = |r: &Rig| {
        gases.iter().all(|name| {
            matches!(status(r, name), DeviceStatus::Mfc(m) if m.state == MfcState::Controlling)
        })
    };
    for _ in 0..500 {
        if controlling(&r) {
            break;
        }
        r.steps(1);
    }
    for name in gases {
        assert!(
            matches!(status(&r, name), DeviceStatus::Mfc(m) if m.state == MfcState::Controlling),
            "{name}: {:?}",
            status(&r, name)
        );
    }
    assert!(
        matches!(status(&r, "chamber.rf"), DeviceStatus::RfGenerator(g) if g.state == RfState::On),
        "{:?}",
        status(&r, "chamber.rf")
    );

    // The turbo loses speed: it faults, and RF's trip follows; the gases
    // flow on.
    r.force("di.ch7", Some(0));
    r.steps(10);
    assert!(status(&r, "chamber.tmp").is_fault());
    assert!(controlling(&r));
    assert!(
        matches!(status(&r, "chamber.rf"), DeviceStatus::RfGenerator(g) if g.state == RfState::Off),
        "{:?}",
        status(&r, "chamber.rf")
    );
    assert_eq!(r.snap.interlocks[r.id("chamber.rf").index()].tripped, 1);

    // The manometer at 0.95 Torr: both flows to zero.
    r.force("ai_ll.ch2.value", Some(31_129));
    r.steps(10);
    for name in gases {
        let DeviceStatus::Mfc(m) = status(&r, name) else {
            panic!("not an MFC");
        };
        assert_eq!(
            (m.state, m.setpoint, m.output),
            (MfcState::Idle, 0.0, 0.0),
            "{name}"
        );
        assert_eq!(r.snap.interlocks[r.id(name).index()].tripped, 1, "{name}");
    }
    // Faults of their own would say the trip came too late.
    for name in gases.iter().chain(&["chamber.rf"]) {
        assert!(!status(&r, name).is_fault(), "{name}");
    }

    // Speed back, the turbo reset, the manometer low: nothing comes back
    // on by itself.
    r.force("di.ch7", Some(1));
    r.force("ai_ll.ch2.value", Some(33));
    assert_eq!(r.one("chamber.tmp", DeviceCommand::Reset), Applied);
    assert_eq!(r.one("chamber.tmp", DeviceCommand::Start), Applied);
    r.steps(20);
    assert_eq!(r.unmet("chamber.rf"), 0);
    assert!(
        matches!(status(&r, "chamber.rf"), DeviceStatus::RfGenerator(g) if g.state == RfState::Off)
    );
    for name in gases {
        assert!(matches!(status(&r, name), DeviceStatus::Mfc(m) if m.state == MfcState::Idle));
    }
}

/// The demo's RF needs its match `ready` (Goal 19, D195): in auto or
/// holding. A match on its way to a set position, or in fault, refuses RF
/// and takes it off, and a strike that is let go does not.
#[test]
fn rf_is_on_only_with_the_match_in_auto_or_holding() {
    use vc_device::{RfMatchState as M, RfState};
    const RF: &str = "chamber.rf";
    const MATCH: &str = "chamber.match";
    let mut r = rig();
    for (signal, raw) in vc_config::DEMO_PUMPED {
        r.force(signal, Some(raw));
    }
    r.steps(3);
    assert_eq!(r.one("chamber.tmp", DeviceCommand::Start), Applied);
    assert_eq!(r.one("chamber.v_gate", DeviceCommand::Open), Applied);
    r.settle("chamber.v_gate", ValveState::Open);
    let state = |r: &Rig| match r.snap.devices[r.id(MATCH).index()] {
        DeviceStatus::RfMatch(m) => m.state,
        other => panic!("not a match: {other:?}"),
    };
    let rf = |r: &Rig| match r.snap.devices[r.id(RF).index()] {
        DeviceStatus::RfGenerator(g) => g.state,
        other => panic!("not a generator: {other:?}"),
    };
    let until = |r: &mut Rig, wanted: M| {
        for _ in 0..500 {
            if state(r) == wanted {
                return;
            }
            r.steps(1);
        }
        panic!("the match is {:?}, not {wanted:?}", state(r));
    };
    let tripped = |r: &Rig| r.snap.interlocks[r.id(RF).index()].tripped;

    // In auto it is ready. The capacitors are at 50 % each by now.
    r.steps(200);
    assert_eq!((state(&r), r.unmet(RF)), (M::Auto, 0));
    assert_eq!(r.one(RF, DeviceCommand::SetPower(50.0)), Applied);
    // On its way to a set position it is not; there it is again.
    assert_eq!(r.one(MATCH, DeviceCommand::SetLoad(20.0)), Applied);
    assert_eq!(r.one(MATCH, DeviceCommand::MatchHold), Applied);
    r.steps(2);
    assert_eq!((state(&r), r.unmet(RF)), (M::Moving, 0b10));
    assert_eq!(r.one(RF, DeviceCommand::RfOn), INTERLOCKED);
    assert_eq!(tripped(&r), 0, "RF was off");
    until(&mut r, M::Holding);
    r.steps(1);
    assert_eq!(r.unmet(RF), 0);

    // A strike: RF on while held, and on through the letting go.
    assert_eq!(r.one(RF, DeviceCommand::RfOn), Applied);
    r.steps(100);
    assert_eq!((state(&r), rf(&r)), (M::Holding, RfState::On));
    assert_eq!(r.one(MATCH, DeviceCommand::MatchAuto), Applied);
    for _ in 0..300 {
        r.steps(1);
        assert_eq!((state(&r), rf(&r), r.unmet(RF)), (M::Auto, RfState::On, 0));
    }

    // Told to hold away from there with RF on, it takes RF off.
    assert_eq!(r.one(MATCH, DeviceCommand::MatchHold), Applied);
    r.steps(3);
    assert_eq!((state(&r), rf(&r)), (M::Moving, RfState::Off));
    assert_eq!(tripped(&r), 0b10);

    // A held match that loses its position faults: RF off, and it stays
    // refused until the match is reset. Nothing comes on by itself.
    until(&mut r, M::Holding);
    r.steps(1);
    assert_eq!(r.one(RF, DeviceCommand::RfOn), Applied);
    r.steps(50);
    assert_eq!(rf(&r), RfState::On);
    r.force("ai_m.tune", Some(0));
    until(&mut r, M::Fault);
    r.steps(2);
    assert_eq!((rf(&r), r.unmet(RF)), (RfState::Off, 0b10));
    assert_eq!(r.one(RF, DeviceCommand::RfOn), INTERLOCKED);
    r.force("ai_m.tune", None);
    assert_eq!(r.one(MATCH, DeviceCommand::Reset), Applied);
    r.steps(100);
    assert_eq!((state(&r), rf(&r), r.unmet(RF)), (M::Auto, RfState::Off, 0));
    assert_eq!(r.one(RF, DeviceCommand::RfOn), Applied);
}

/// D95 and D68: whatever a file may have trip, a lost condition switches
/// nothing on: not at startup, not after All off, and not when a lost bus
/// returns and the device is reset.
#[test]
fn no_trip_switches_an_output_on() {
    use vc_config::{
        BENCH_CONFIG, BENCH_MFC_CONFIG, BENCH_MFC_DEVICES, BENCH_RF_CONFIG, BENCH_RF_DEVICES,
        BENCH_TURBO_DEVICES, Direction,
    };
    let own = |kind: &str, more: &str, on_lost: &str| {
        format!(
            "[[device]]\nname = \"d\"\ntype = \"{kind}\"\noutput = \"do.ch4\"\n{more}\n\
             on_fault = \"off\"\n[[device.interlock]]\n\
             require = [{{ signal = \"di.ch8\", on = true }}]\non_lost = \"{on_lost}\"\n"
        )
    };
    let bench = |text: &str, on_lost: &str| {
        common::with_bench_interlock(text) + &format!("on_lost = \"{on_lost}\"\n")
    };
    let travel = "open_travel_ms = 100\nclose_travel_ms = 100";
    use DeviceCommand as C;
    let cold_bench = common::cold_bench();
    let cases: [(&str, String, &str, &[C]); 8] = [
        (
            &cold_bench,
            bench(&common::cryo(), "cryo.stop"),
            "di.ch8",
            &[C::Start],
        ),
        (
            BENCH_CONFIG,
            own(
                "valve",
                &format!("normally = \"closed\"\n{travel}"),
                "valve.close",
            ),
            "di.ch8",
            &[C::Open],
        ),
        (
            BENCH_CONFIG,
            own(
                "valve",
                &format!("normally = \"open\"\n{travel}"),
                "valve.open",
            ),
            "di.ch8",
            &[C::Close],
        ),
        (
            BENCH_CONFIG,
            own(
                "two_position",
                "actuated_travel_ms = 100\nrest_travel_ms = 100",
                "two_position.return",
            ),
            "di.ch8",
            &[C::Actuate],
        ),
        (
            BENCH_CONFIG,
            own("contactor", "switch_ms = 100", "contactor.off"),
            "di.ch8",
            &[C::SwitchOn],
        ),
        (
            BENCH_CONFIG,
            bench(BENCH_TURBO_DEVICES, "turbo.stop"),
            "di.ch8",
            &[C::Start],
        ),
        (
            BENCH_MFC_CONFIG,
            bench(BENCH_MFC_DEVICES, "mfc.set_flow"),
            "di.ch8",
            &[C::SetFlow(100.0)],
        ),
        (
            BENCH_RF_CONFIG,
            bench(BENCH_RF_DEVICES, "rf.off"),
            "di.ch1",
            &[C::SetPower(500.0), C::RfOn],
        ),
    ];
    for (bus, text, input, away) in cases {
        let bus = resolve("bus.toml", bus, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", &text, &bus).unwrap();
        let description = describe_with_devices(&bus, &devices);
        let name = description.devices[0].name.clone();
        let plugged = Arc::new(AtomicBool::new(true));
        let backend = Pullable {
            sim: SimBackend::new(&bus, true),
            plugged: Arc::clone(&plugged),
        };
        let mut r = Rig {
            task: CyclicTask::with_devices(backend, &bus, &devices, 100.0),
            snap: Snapshot::for_description(&description),
            description,
            bus,
            plugged,
            next_seq: 1,
        };
        let outputs = |r: &Rig| -> Vec<i32> {
            let signals = r.bus.signals.iter().zip(r.snap.raw.iter());
            signals
                .filter(|(s, _)| s.direction == Direction::Output)
                .map(|(_, raw)| *raw)
                .collect()
        };
        let stays = |r: &mut Rig, off: &[i32], what: &str| {
            for _ in 0..100 {
                r.step(&[]);
                assert_eq!(outputs(r), off, "{name}: {what}");
            }
        };
        // Lost from the first cycle.
        r.force(input, Some(0));
        r.step(&[Command::AllOff]);
        let off = outputs(&r);
        assert!(off.iter().all(|raw| *raw == 0), "{name}: {off:?}");
        stays(&mut r, &off, "startup");
        // It does act: on, then lost.
        r.force(input, Some(1));
        r.steps(3);
        for c in away {
            assert_eq!(r.one(&name, *c), Applied, "{name} {c:?}");
        }
        r.steps(3);
        assert_ne!(outputs(&r), off, "{name} is on");
        r.force(input, Some(0));
        r.steps(3);
        assert_eq!(r.tripped(&name), 1, "{name}");
        r.step(&[Command::AllOff]);
        stays(&mut r, &off, "after All off");
        // A bus lost and found, then Reset.
        r.plugged.store(false, Ordering::Relaxed);
        r.steps(10);
        r.plugged.store(true, Ordering::Relaxed);
        stays(&mut r, &off, "the bus is back");
        let _ = r.one(&name, C::Reset);
        stays(&mut r, &off, "after Reset");
    }
}

// Goal 25: what one cycle decides. Written in step 25.1 to show what the
// findings of the production review did, and turned by the step that changed it.
// One that still shows a finding names the step to come.

/// The demo tool with the chamber's gauge before its gate valve in the file,
/// or after it, as it ships.
fn gauge_first(first: bool) -> String {
    let block = |name: &str| {
        let at = DEMO_DEVICES.find(&format!("name = \"{name}\"")).unwrap();
        let start = DEMO_DEVICES[..at].rfind("[[device]]").unwrap();
        let end = at + DEMO_DEVICES[at..].find("[[device]]").unwrap();
        start..end
    };
    let (gate, gauge) = (block("v_gate"), block("g_chamber"));
    assert!(gate.end < gauge.start, "the demo has the gate first");
    if !first {
        return DEMO_DEVICES.to_owned();
    }
    [
        &DEMO_DEVICES[..gate.start],
        &DEMO_DEVICES[gauge.clone()],
        &DEMO_DEVICES[gate.start..gauge.start],
        &DEMO_DEVICES[gauge.end..],
    ]
    .concat()
}

/// F024: the gate's Open in the cycle its pressure is lost, too high or the
/// gauge invalid, is refused in every order of the file: every device has
/// taken its inputs before (D235).
#[test]
fn an_open_in_the_cycle_its_pressure_is_lost_is_refused_in_every_order() {
    // 7 V is 10 Torr; 10.24 V is over the input's range.
    for lost in [gauge_raw(7.0), i32::from(i16::MAX)] {
        for first in [true, false] {
            let mut r = rig_with(&gauge_first(first));
            assert_eq!(r.unmet(GATE), 0);
            r.force(GAUGE, Some(lost));
            let got = r.one(GATE, DeviceCommand::Open);
            assert_eq!(got, INTERLOCKED, "gauge first: {first}, raw {lost}");
            assert_eq!(r.unmet(GATE), 0b01);
            assert_eq!(r.valve(GATE), ValveState::Closed);
        }
    }
}

/// The gate told to open with its open switch held off, up to the cycle
/// before its time to open runs out.
fn gate_about_to_time_out() -> Rig {
    about_to_time_out(DEMO_DEVICES)
}

fn about_to_time_out(devices: &str) -> Rig {
    let opening = || {
        let mut r = rig_with(devices);
        r.force("di.ch3", Some(0));
        assert_eq!(r.one(GATE, DeviceCommand::Open), Applied);
        r
    };
    let mut r = opening();
    let mut cycles = 0;
    while r.valve(GATE) != ValveState::Fault {
        assert_eq!(r.valve(GATE), ValveState::Opening);
        r.steps(1);
        cycles += 1;
        assert!(cycles < 1000, "no timeout");
    }
    let mut r = opening();
    r.steps(cycles - 1);
    assert_eq!(r.valve(GATE), ValveState::Opening);
    r
}

/// D236: a Close in the cycle the time to open runs out does not hide the
/// timeout: the gate faults, and the Close is refused.
#[test]
fn a_close_in_the_cycle_of_the_timeout_does_not_hide_it() {
    let mut r = gate_about_to_time_out();
    assert_eq!(
        r.one(GATE, DeviceCommand::Close),
        Rejected(RejectReason::RefusedByDevice)
    );
    assert_eq!(r.valve(GATE), ValveState::Fault);
}

/// D236: a Reset in the same cycle was not sent for that fault. It is
/// refused, and the fault stands. The next one is taken.
#[test]
fn a_reset_in_the_cycle_of_the_timeout_is_refused() {
    let mut r = gate_about_to_time_out();
    assert_eq!(
        r.one(GATE, DeviceCommand::Reset),
        Rejected(RejectReason::RefusedByDevice)
    );
    assert_eq!(r.valve(GATE), ValveState::Fault);
    assert_eq!(r.one(GATE, DeviceCommand::Reset), Applied);
    assert_eq!(r.valve(GATE), ValveState::Closing);
}

/// The same gate with `on_fault = "hold"`: what goes off in the cycle of the
/// fault stays off, though the fault holds the output as it was.
#[test]
fn all_off_or_a_trip_in_the_cycle_of_a_fault_that_holds_leaves_the_output_off() {
    let hold = |devices: &str| {
        let at = devices.find("name = \"v_gate\"").unwrap();
        let (before, gate) = devices.split_at(at);
        let gate = gate.replacen("on_fault = \"off\"", "on_fault = \"hold\"", 1);
        format!("{before}{gate}")
    };
    // Held, with nothing else in that cycle.
    let mut r = about_to_time_out(&hold(DEMO_DEVICES));
    r.steps(1);
    assert_eq!(r.valve(GATE), ValveState::Fault);
    assert_eq!(r.gate_output(), 1, "held");

    let mut r = about_to_time_out(&hold(DEMO_DEVICES));
    r.step(&[Command::AllOff]);
    assert_eq!(r.gate_output(), 0, "All off");
    r.steps(5);
    assert_eq!(r.gate_output(), 0);

    let mut r = about_to_time_out(&hold(DEMO_DEVICES));
    r.force(GAUGE, Some(gauge_raw(7.0)));
    r.steps(1);
    assert_eq!(r.valve(GATE), ValveState::Fault);
    assert_eq!(r.tripped(GATE), 0b1);
    assert_eq!(r.gate_output(), 0, "the trip");
    r.steps(5);
    assert_eq!(r.gate_output(), 0);
}

/// F014: commands behind All off in one cycle. An Open is refused, since the
/// device has All off pending, but an override is set after All off cleared
/// them. A bare output is the same (`commands_apply_in_order_within_a_cycle`
/// in `task.rs`), and a behavior's start (in `systems.rs`). Step 25.4 refuses
/// them all.
#[test]
fn an_override_behind_all_off_in_one_cycle_is_set() {
    let mut r = rig();
    let device = r.id(GATE);
    let open = Command::Device {
        device,
        command: DeviceCommand::Open,
    };
    let latch = Command::Interlock {
        device,
        action: InterlockAction::Override,
    };
    let mut outcomes = Vec::new();
    r.task.step(
        [
            Request::new(901, Command::AllOff),
            Request::new(902, open),
            Request::new(903, latch),
        ],
        CycleStats::default(),
        &mut r.snap,
        &mut outcomes,
    );
    let mut results: Vec<_> = outcomes.iter().map(|o| (o.seq, o.result)).collect();
    results.sort_by_key(|(seq, _)| *seq);
    assert_eq!(
        results,
        [
            (901, Applied),
            (902, Rejected(RejectReason::AlreadyPending)),
            (903, Applied),
        ]
    );
    assert_eq!(r.valve(GATE), ValveState::Closed);
    assert!(r.overridden(GATE));
}
