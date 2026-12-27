//! The evaporator (`tools/evaporator`, Goal 21 step 21.8) in the cyclic task
//! on the simulator: each behavior ends as written, and each interlock
//! refuses, or acts, as the user approved it.

#![allow(clippy::unwrap_used)] // test helpers

use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, RunStatus};
use vc_api::{
    Command, CommandResult, CycleStats, DeviceCommand, DeviceId, DeviceStatus, IoDescription,
    RejectReason, Request, Snapshot,
};
use vc_config::{
    BehaviorSource, Catalogue, EVAPORATOR_BEHAVIORS, EVAPORATOR_BUS, EVAPORATOR_DEVICES,
    ResolvedBus, resolve, resolve_behaviors, resolve_devices,
};
use vc_device::{ContactorState, CryoFault, CryoState, DriveState, GenevaState, ValveState};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::{Fault, FaultKind, SimBackend};

const INTERLOCKED: CommandResult = CommandResult::Rejected(RejectReason::Interlocked);

struct Rig {
    task: CyclicTask<SimBackend>,
    snap: Snapshot,
    bus: ResolvedBus,
    description: IoDescription,
}

impl Rig {
    fn new() -> Self {
        let bus = resolve("bus.toml", EVAPORATOR_BUS, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", EVAPORATOR_DEVICES, &bus).unwrap();
        let sources = EVAPORATOR_BEHAVIORS.map(|(owner, text)| BehaviorSource {
            owner,
            file: owner,
            text,
        });
        let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
        let description = describe_tool(&bus, &devices, &behaviors);
        let sim = SimBackend::new(&bus, true);
        let mut r = Self {
            snap: Snapshot::for_description(&description),
            task: CyclicTask::with_behaviors(sim, &bus, &devices, &behaviors, 100.0),
            bus,
            description,
        };
        r.seconds(4.0);
        r
    }

    /// The pump cold and the chamber at high vacuum, by its behaviors.
    fn at_high_vacuum() -> Self {
        let mut r = Self::new();
        r.run_to_end("cool_down", 120);
        r.run_to_end("pump_down", 180);
        r
    }

    fn seconds(&mut self, s: f32) {
        for _ in 0..(s * 100.0).round() as u32 {
            let stats = CycleStats::default();
            self.task.step([], stats, &mut self.snap, &mut Vec::new());
        }
    }

    fn request(&mut self, command: Command) -> CommandResult {
        let mut outcomes = Vec::new();
        let request = Request::new(1, command);
        let stats = CycleStats::default();
        self.task
            .step([request], stats, &mut self.snap, &mut outcomes);
        outcomes[0].result
    }

    fn mode(&mut self, mode: Mode) {
        for system in 0..self.description.systems.len() {
            let system = u16::try_from(system).unwrap();
            self.request(Command::System { system, mode });
        }
        self.seconds(0.1);
    }

    fn owner(&self) -> (usize, Owner) {
        let owners = &self.description.owners;
        let n = owners.iter().position(|o| o.name == "chamber").unwrap();
        (n, owners[n].owner)
    }

    fn start(&mut self, behavior: &str) {
        self.mode(Mode::Behavior);
        let (n, id) = self.owner();
        let list = &self.description.owners[n].behaviors;
        let b = list.iter().position(|b| b.name == behavior).unwrap();
        let command = Command::Behavior {
            owner: id,
            behavior: BehaviorId(u8::try_from(b).unwrap()),
            action: BehaviorAction::Start,
            recipe: None,
        };
        assert_eq!(self.request(command), CommandResult::Applied, "{behavior}");
    }

    /// How it ended, within `seconds`.
    fn finish(&mut self, seconds: u32) -> RunStatus {
        let n = self.owner().0;
        for _ in 0..seconds {
            if !self.snap.owners[n].run.is_active() {
                break;
            }
            self.seconds(1.0);
        }
        self.snap.owners[n].run
    }

    fn run_to_end(&mut self, behavior: &str, seconds: u32) {
        self.start(behavior);
        assert_eq!(self.finish(seconds), RunStatus::Succeeded, "{behavior}");
    }

    fn state(&self) -> Option<&str> {
        let n = self.owner().0;
        let s = self.snap.owners[n].state?;
        Some(&self.description.owners[n].states[usize::from(s.0)])
    }

    fn id(&self, device: &str) -> usize {
        let mut devices = self.description.devices.iter();
        devices.position(|d| d.name == device).unwrap()
    }

    fn send(&mut self, device: &str, command: DeviceCommand) -> CommandResult {
        let device = DeviceId(u16::try_from(self.id(device)).unwrap());
        self.request(Command::Device { device, command })
    }

    /// Sent by hand, and done.
    fn hand(&mut self, device: &str, command: DeviceCommand) {
        self.mode(Mode::Manual);
        assert_eq!(self.send(device, command), CommandResult::Applied);
        self.seconds(1.0);
    }

    fn status(&self, device: &str) -> DeviceStatus {
        self.snap.devices[self.id(device)]
    }

    fn valve(&self, device: &str) -> ValveState {
        match self.status(device) {
            DeviceStatus::Valve(v) => v.state,
            other => panic!("{other:?}"),
        }
    }

    fn fault(&mut self, signal: &str, kind: FaultKind, value: Option<f64>) {
        let fault = Fault::on(self.bus.signal(signal).unwrap(), kind, value);
        self.task.backend_mut().set_fault(fault).unwrap();
    }

    fn force(&mut self, signal: &str, raw: i32) {
        let signal = self.bus.signal(signal).unwrap();
        self.task.backend_mut().force_input(signal, Some(raw));
    }

    /// An interlock refuses it.
    fn blocked(&mut self, device: &str, command: DeviceCommand) {
        let result = self.send(device, command);
        assert_eq!(result, INTERLOCKED, "{device} {command:?}");
    }

    fn torr(&self, device: &str) -> f32 {
        match self.status(device) {
            DeviceStatus::Gauge(g) => g.pressure.unwrap(),
            other => panic!("{other:?}"),
        }
    }

    fn dome(&self) -> DriveState {
        match self.status("chamber.dome") {
            DeviceStatus::RotationDrive(d) => d.state,
            other => panic!("{other:?}"),
        }
    }

    fn contactor(&self) -> ContactorState {
        match self.status("chamber.k_dome") {
            DeviceStatus::Contactor(c) => c.state,
            other => panic!("{other:?}"),
        }
    }

    fn pump(&self) -> (CryoState, Option<CryoFault>) {
        match self.status("chamber.cryo") {
            DeviceStatus::CryoPump(p) => (p.state, p.fault),
            other => panic!("{other:?}"),
        }
    }
}

const ROUGH: &str = "chamber.v_rough";
const HIVAC: &str = "chamber.v_hivac";
const VENT: &str = "chamber.v_vent";
const REGEN: &str = "chamber.v_regen";
const PURGE: &str = "chamber.v_purge";
const PUMP: &str = "chamber.cryo";
const DOME: &str = "chamber.dome";
const POWER: &str = "chamber.k_dome";

/// The user's check: the compressor fails at high vacuum.
#[test]
fn the_high_vacuum_valve_closes_when_the_pump_warms() {
    let mut r = Rig::at_high_vacuum();
    r.fault("do_108.cryo_compressor", FaultKind::CompressorOff, None);
    r.seconds(30.0);
    assert_eq!(r.pump(), (CryoState::Fault, Some(CryoFault::Warm)));
    assert_eq!(r.valve(HIVAC), ValveState::Closed);
    assert_eq!(r.state(), None);
}

#[test]
fn the_dome_needs_its_contactor_and_a_closed_door() {
    let mut r = Rig::new();
    r.mode(Mode::Manual);
    r.blocked(DOME, DeviceCommand::StartAt(30.0));
    r.blocked(DOME, DeviceCommand::Park);
    r.hand(POWER, DeviceCommand::SwitchOn);
    r.force("di_105.door_closed", 0);
    r.seconds(0.1);
    r.blocked(DOME, DeviceCommand::StartAt(30.0));
    r.blocked(DOME, DeviceCommand::Park);

    // It stops by itself when either is lost.
    for door in [true, false] {
        r.force("di_105.door_closed", 1);
        r.hand(POWER, DeviceCommand::SwitchOn);
        r.hand(DOME, DeviceCommand::StartAt(30.0));
        r.seconds(10.0);
        assert_eq!(r.dome(), DriveState::Running);
        if door {
            r.force("di_105.door_closed", 0);
        } else {
            r.hand(POWER, DeviceCommand::SwitchOff);
        }
        r.seconds(5.0);
        assert_eq!(r.dome(), DriveState::Stopped);
    }
}

#[test]
fn the_crucible_reaches_every_pocket_with_the_shutter_open() {
    let mut r = Rig::new();
    r.hand("chamber.shutter", DeviceCommand::Open);
    for pocket in [2, 6, 1, 4, 3, 5] {
        r.hand("chamber.crucible", DeviceCommand::GoTo(f32::from(pocket)));
        r.seconds(30.0);
        match r.status("chamber.crucible") {
            DeviceStatus::GenevaIndexer(g) => {
                assert_eq!((g.state, g.pocket), (GenevaState::AtPosition, Some(pocket)));
            }
            other => panic!("{other:?}"),
        }
    }
}

/// Each valve is refused while a valve that it may not be open with is open.
/// The high-vacuum valve is tried with the pump cold and the chamber low.
#[test]
fn valves_that_may_not_be_open_together() {
    use DeviceCommand::{Close, Open, Start, Stop};
    let mut r = Rig::new();
    r.mode(Mode::Manual);
    // The pump is warm, and the chamber at atmosphere.
    r.blocked(HIVAC, Open);

    for (open, refused) in [
        (VENT, &[ROUGH][..]),
        (ROUGH, &[VENT, REGEN]),
        (REGEN, &[ROUGH]),
    ] {
        r.hand(open, Open);
        for other in refused {
            r.blocked(other, Open);
        }
        r.hand(open, Close);
    }
    // Neither the purge with the compressor on, nor the compressor with the
    // purge on.
    r.hand(PURGE, Open);
    r.blocked(PUMP, Start);
    r.hand(PURGE, Close);
    r.hand(PUMP, Start);
    r.blocked(PURGE, Open);
    r.hand(PUMP, Stop);

    let mut r = Rig::at_high_vacuum();
    r.mode(Mode::Manual);
    for other in [ROUGH, VENT, REGEN, PURGE] {
        r.blocked(other, Open);
    }
    r.hand(HIVAC, Close);
    for open in [REGEN, ROUGH] {
        r.hand(open, Open);
        r.blocked(HIVAC, Open);
        r.hand(open, Close);
    }
    r.hand(HIVAC, Open);
}

#[test]
fn it_cools_pumps_down_and_vents() {
    let mut r = Rig::new();
    r.run_to_end("cool_down", 120);
    assert_eq!(r.state(), Some("pump_cold"));
    // Cold, it has pumped out what was roughed to 50 mTorr.
    assert!(
        r.torr("chamber.g_cryo") < 1e-5,
        "{}",
        r.torr("chamber.g_cryo")
    );
    r.run_to_end("pump_down", 180);
    assert_eq!(r.state(), Some("high_vacuum"));
    assert_eq!(r.valve(HIVAC), ValveState::Open);
    // Cold already: there is nothing to do, and the chamber stays as it is.
    r.run_to_end("cool_down", 5);
    assert_eq!(r.state(), Some("high_vacuum"));
    assert_eq!(r.valve(HIVAC), ValveState::Open);

    r.run_to_end("vent", 120);
    assert_eq!(r.state(), Some("vented"));
    assert_eq!(r.valve(HIVAC), ValveState::Closed);
    // The pump is left cold for the next one.
    assert_eq!(r.pump(), (CryoState::Cold, None));
    r.run_to_end("pump_down", 180);
    assert_eq!(r.state(), Some("high_vacuum"));
}

/// From high vacuum, from cold to cold, and good for another pump-down.
#[test]
fn it_regenerates_from_cold_to_cold() {
    let mut r = Rig::at_high_vacuum();
    r.run_to_end("regenerate", 600);
    assert_eq!(r.state(), Some("pump_cold"));
    assert_eq!(r.pump(), (CryoState::Cold, None));
    for valve in [HIVAC, REGEN, PURGE] {
        assert_eq!(r.valve(valve), ValveState::Closed, "{valve}");
    }
    r.run_to_end("pump_down", 180);
}

/// Aborted while it warms: nothing is left open, and the pump is off.
#[test]
fn an_aborted_regeneration_closes_its_valves() {
    let mut r = Rig::at_high_vacuum();
    r.start("regenerate");
    r.seconds(20.0);
    assert_eq!(r.valve(PURGE), ValveState::Open);
    let (n, owner) = r.owner();
    let command = Command::Behavior {
        owner,
        behavior: r.snap.owners[n].behavior.unwrap(),
        action: BehaviorAction::Abort,
        recipe: None,
    };
    assert_eq!(r.request(command), CommandResult::Applied);
    r.finish(10);
    assert_eq!(r.state(), Some("stopped"));
    for valve in [HIVAC, REGEN, PURGE] {
        assert_eq!(r.valve(valve), ValveState::Closed, "{valve}");
    }
    assert_eq!(r.pump().0, CryoState::Off);
}

#[test]
fn it_does_not_pump_down_with_a_warm_pump() {
    let mut r = Rig::new();
    r.start("pump_down");
    assert_eq!(r.finish(10), RunStatus::Failed);
    assert_eq!(r.valve(ROUGH), ValveState::Closed);
}

/// Parked, and without power: at atmosphere from a standstill, and under
/// vacuum from turning, which leaves the vacuum as it is.
#[test]
fn it_parks_the_dome_vented_and_under_vacuum() {
    let parked = (DriveState::Parked, ContactorState::Off);
    let mut r = Rig::new();
    r.run_to_end("park_dome", 60);
    r.seconds(5.0);
    assert_eq!((r.dome(), r.contactor()), parked);

    r.run_to_end("cool_down", 120);
    r.run_to_end("pump_down", 180);
    r.run_to_end("park_dome", 60);
    assert_eq!((r.dome(), r.contactor()), parked);
    assert_eq!(r.state(), Some("high_vacuum"));

    r.hand(POWER, DeviceCommand::SwitchOn);
    r.hand(DOME, DeviceCommand::StartAt(30.0));
    r.seconds(10.0);
    assert_eq!(r.dome(), DriveState::Running);
    r.run_to_end("park_dome", 60);
    assert_eq!((r.dome(), r.contactor()), parked);
    assert_eq!(r.valve(HIVAC), ValveState::Open);
}
