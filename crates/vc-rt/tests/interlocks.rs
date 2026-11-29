//! Interlocks in the cyclic task (Goal 6 step 6.3), on the demo tool:
//! the oxygen and hydrogen valves block each other, and the gate valve
//! opens only below 0.1 Torr and closes only with the arm home.

#![allow(clippy::unwrap_used)] // test helpers

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use vc_api::CommandResult::{Applied, Rejected};
use vc_api::{
    BusState, Command, CommandResult, CycleStats, DeviceCommand, DeviceId, DeviceStatus,
    InterlockAction, IoDescription, RejectReason, Request, Snapshot,
};
use vc_config::{Catalogue, DEMO_BUS, DEMO_DEVICES, ResolvedBus, resolve, resolve_devices};
use vc_device::{BusTime, ValveState};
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

fn rig_with(devices: &str) -> Rig {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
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
    for name in ["gasbox.v_o2", "gasbox.v_h2"] {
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
    assert_eq!(r.unmet("gasbox.v_o2"), 0, "hydrogen closed");
    assert_eq!(r.unmet("gasbox.v_h2"), 0, "oxygen closed");

    assert_eq!(r.one("gasbox.v_h2", DeviceCommand::Open), Applied);
    assert_eq!(r.valve("gasbox.v_h2"), ValveState::Opening);
    assert_eq!(r.unmet("gasbox.v_o2"), 0b1, "not closed while opening");
    r.settle("gasbox.v_h2", ValveState::Open);

    let before = r.snap.rejected_commands;
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Open), INTERLOCKED);
    assert_eq!(r.snap.rejected_commands, before + 1);
    r.steps(3);
    assert_eq!(r.valve("gasbox.v_o2"), ValveState::Closed, "never moved");
    // Closing is not interlocked here, and unblocks oxygen once closed.
    assert_eq!(r.one("gasbox.v_h2", DeviceCommand::Close), Applied);
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Open), INTERLOCKED);
    r.settle("gasbox.v_h2", ValveState::Closed);
    assert_eq!(r.unmet("gasbox.v_o2"), 0);
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Open), Applied);
    // And now the other way round.
    assert_eq!(r.unmet("gasbox.v_h2"), 0b1);
    assert_eq!(r.one("gasbox.v_h2", DeviceCommand::Open), INTERLOCKED);
}

/// Both Opens arrive in one cycle, in either order: the valve that steps
/// first opens, and the second sees it is no longer closed (D65).
#[test]
fn two_opens_in_one_cycle_cannot_both_pass() {
    for order in [
        ["gasbox.v_o2", "gasbox.v_h2"],
        ["gasbox.v_h2", "gasbox.v_o2"],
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
        assert_eq!(applied, ["gasbox.v_o2"], "{order:?}: {got:?}");
        assert!(got.contains(&INTERLOCKED), "{order:?}: {got:?}");
        assert_eq!(r.valve("gasbox.v_o2"), ValveState::Opening);
        assert_eq!(r.valve("gasbox.v_h2"), ValveState::Closed);
        r.settle("gasbox.v_o2", ValveState::Open);
        assert_eq!(r.valve("gasbox.v_h2"), ValveState::Closed);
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
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let mut snap = Snapshot::for_description(&description);
    let o2 = description
        .devices
        .iter()
        .position(|d| d.name == "gasbox.v_o2")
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
    assert_eq!(r.unmet("gasbox.v_o2"), 0b1);
    assert_eq!(r.unmet("gasbox.v_h2"), 0b1);

    assert_eq!(
        r.one("gasbox.v_o2", DeviceCommand::Open),
        Rejected(RejectReason::NotExchanging)
    );

    // A lost bus faults every device, valves with no switches too (found
    // on the target in 6.8), so hydrogen is not closed until it is reset,
    // and oxygen stays blocked until then.
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(2);
    assert_eq!(r.valve("gasbox.v_h2"), ValveState::Fault);
    assert_eq!(
        r.unmet("chamber.v_gate"),
        0,
        "the gauge and the input are back"
    );
    assert_eq!(
        r.unmet("gasbox.v_o2"),
        0b1,
        "hydrogen in fault is not closed"
    );
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Open), INTERLOCKED);
    assert_eq!(r.one("gasbox.v_h2", DeviceCommand::Reset), Applied);
    r.settle("gasbox.v_h2", ValveState::Closed);
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Reset), Applied);
    r.settle("gasbox.v_o2", ValveState::Closed);
    assert_eq!(r.unmet("gasbox.v_o2"), 0);
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Open), Applied);
}

/// An MFC interlocked on its valve: a flow is blocked, zero never is.
#[test]
fn a_flow_of_zero_is_never_interlocked() {
    let end_of_mfc_o2 = "deviation_ms = 1000\non_fault = \"zero\"\n\n[[device]]\nname = \"tmp\"";
    assert!(DEMO_DEVICES.contains(end_of_mfc_o2));
    let text = DEMO_DEVICES.replacen(
        end_of_mfc_o2,
        "deviation_ms = 1000\non_fault = \"zero\"\n\n[[device.interlock]]\n\
         commands = [\"mfc.set_flow\"]\nrequire = [{ device = \"v_o2\", state = \"open\" }]\n\n\
         [[device]]\nname = \"tmp\"",
        1,
    );
    let mut r = rig_with(&text);
    let mfc = "gasbox.mfc_o2";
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
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Open), Applied);
    r.settle("gasbox.v_o2", ValveState::Open);
    assert_eq!(r.one(mfc, DeviceCommand::SetFlow(10.0)), Applied);
}

#[test]
fn a_device_without_interlocks_is_never_interlocked() {
    let mut r = rig();
    assert_eq!(r.unmet("gasbox.v_ar"), 0);
    assert_eq!(r.one("gasbox.v_ar", DeviceCommand::Open), Applied);
}

// The override latch (step 6.4, D67).

use InterlockAction::{Override, Release};

/// Hydrogen open, so oxygen is blocked.
fn hydrogen_open() -> Rig {
    let mut r = rig();
    assert_eq!(r.one("gasbox.v_h2", DeviceCommand::Open), Applied);
    r.settle("gasbox.v_h2", ValveState::Open);
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Open), INTERLOCKED);
    r
}

#[test]
fn an_override_lets_the_blocked_command_through_and_release_ends_it() {
    let mut r = hydrogen_open();
    assert!(!r.overridden("gasbox.v_o2"));
    assert_eq!(r.latch("gasbox.v_o2", Override), Applied);
    assert!(r.overridden("gasbox.v_o2"));
    assert!(!r.overridden("gasbox.v_h2"), "one latch per device");
    // The interlock still does not hold; it is bypassed.
    assert_eq!(r.unmet("gasbox.v_o2"), 0b1);
    // An override moves nothing.
    r.steps(3);
    assert_eq!(r.valve("gasbox.v_o2"), ValveState::Closed);
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Open), Applied);
    r.settle("gasbox.v_o2", ValveState::Open);
    // Overriding again is harmless.
    assert_eq!(r.latch("gasbox.v_o2", Override), Applied);

    assert_eq!(r.latch("gasbox.v_o2", Release), Applied);
    assert!(!r.overridden("gasbox.v_o2"));
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Close), Applied);
    r.settle("gasbox.v_o2", ValveState::Closed);
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Open), INTERLOCKED);
    // Releasing what is not overridden is harmless too.
    assert_eq!(r.latch("gasbox.v_o2", Release), Applied);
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
            r.latch("gasbox.v_ar", action),
            Rejected(RejectReason::NothingToOverride)
        );
    }
    assert!(!r.overridden("gasbox.v_ar"));
    let unknown = Command::Interlock {
        device: DeviceId(99),
        action: Override,
    };
    assert_eq!(r.command(unknown), Rejected(RejectReason::UnknownTarget));
}

#[test]
fn all_off_clears_every_override() {
    let mut r = hydrogen_open();
    assert_eq!(r.latch("gasbox.v_o2", Override), Applied);
    assert_eq!(r.latch("chamber.v_gate", Override), Applied);
    r.step(&[Command::AllOff]);
    assert!(!r.overridden("gasbox.v_o2"));
    assert!(!r.overridden("chamber.v_gate"));
    // All off closed hydrogen too, so open it again to see oxygen blocked.
    r.settle("gasbox.v_h2", ValveState::Closed);
    assert_eq!(r.one("gasbox.v_h2", DeviceCommand::Open), Applied);
    r.settle("gasbox.v_h2", ValveState::Open);
    assert_eq!(r.one("gasbox.v_o2", DeviceCommand::Open), INTERLOCKED);
}

#[test]
fn a_lost_bus_clears_every_override_and_none_can_be_set_without_process_data() {
    let mut r = hydrogen_open();
    assert_eq!(r.latch("gasbox.v_o2", Override), Applied);
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(5);
    assert!(!r.overridden("gasbox.v_o2"));
    assert_eq!(
        r.latch("gasbox.v_o2", Override),
        Rejected(RejectReason::NotExchanging)
    );
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(2);
    assert!(!r.overridden("gasbox.v_o2"));
}

/// A short glitch, too short to count as a lost bus, leaves the latch.
#[test]
fn a_short_glitch_keeps_the_override() {
    let mut r = hydrogen_open();
    assert_eq!(r.latch("gasbox.v_o2", Override), Applied);
    r.plugged.store(false, Ordering::Relaxed);
    r.steps(1);
    r.plugged.store(true, Ordering::Relaxed);
    r.steps(1);
    assert!(r.overridden("gasbox.v_o2"));
}
