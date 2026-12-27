//! A cryo pump and the valve it is behind, in the cyclic task on a simulated
//! chamber (Goal 21 step 21.3): what the device says of each fault of the
//! plant, beside what the plant does.

#![allow(clippy::unwrap_used)] // test helpers

use vc_api::{
    Command, CommandResult, CycleStats, DeviceCommand, DeviceId, DeviceStatus, Request, Snapshot,
};
use vc_config::{CRYO_CHAMBER_BUS, Catalogue, ResolvedBus, resolve, resolve_devices};
use vc_device::{CryoFault, CryoState, CryoStatus, ValveState};
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;
use vc_sim::{Fault, FaultKind, PartKind, PlantDescription, SimBackend};

const DEVICES: &str = r#"
[[device]]
name = "cryo"
type = "cryo_pump"
compressor = "do.ch4"
temperature = "ai.ch2.value"
running_input = "di.ch1"
curve = "DT-500DRC-E1"
cold_below_k = 18.0
warm_above_k = 20.0
cooldown_timeout_ms = 90000
warm_ms = 2000

[[device]]
name = "v_hivac"
type = "valve"
normally = "closed"
output = "do.ch3"
open_travel_ms = 100
close_travel_ms = 100
on_fault = "off"

[[device.interlock]]
require = [{ device = "cryo", state = "cold" }]
on_lost = "valve.close"
reason = "the cryo pump must be cold"
"#;
const CRYO: DeviceId = DeviceId(0);
const HIVAC: DeviceId = DeviceId(1);
const COMPRESSOR: &str = "do.ch4";
const SENSOR: &str = "ai.ch2.value";

struct Rig {
    task: CyclicTask<SimBackend>,
    snap: Snapshot,
    bus: ResolvedBus,
    plant: PlantDescription,
}

impl Rig {
    fn new(devices: &str) -> Self {
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bus.toml", CRYO_CHAMBER_BUS, &catalogue).unwrap();
        let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
        let sim = SimBackend::new(&bus, true);
        Self {
            plant: sim.describe(&bus),
            snap: Snapshot::for_description(&describe_with_devices(&bus, &devices)),
            task: CyclicTask::with_devices(sim, &bus, &devices, 100.0),
            bus,
        }
    }

    /// Its pump cold and pumping the chamber.
    fn at_high_vacuum(devices: &str) -> Self {
        let mut r = Self::new(devices);
        assert_eq!(r.send(HIVAC, DeviceCommand::Open), INTERLOCKED);
        assert_eq!(r.send(CRYO, DeviceCommand::Start), CommandResult::Applied);
        r.seconds(61.0);
        assert_eq!(r.pump().state, CryoState::Cold);
        assert_eq!(r.send(HIVAC, DeviceCommand::Open), CommandResult::Applied);
        r.seconds(20.0);
        assert_eq!(r.valve(), ValveState::Open);
        assert!(r.pressure() < 1e-5, "{}", r.pressure());
        r
    }

    fn seconds(&mut self, s: f32) {
        for _ in 0..(s * 100.0).round() as u32 {
            let stats = CycleStats::default();
            self.task.step([], stats, &mut self.snap, &mut Vec::new());
        }
    }

    fn send(&mut self, device: DeviceId, command: DeviceCommand) -> CommandResult {
        let mut outcomes = Vec::new();
        let request = Request::new(1, Command::Device { device, command });
        let stats = CycleStats::default();
        self.task
            .step([request], stats, &mut self.snap, &mut outcomes);
        outcomes[0].result
    }

    fn fault(&mut self, signal: &str, kind: FaultKind, value: Option<f64>) {
        let fault = Fault::on(self.bus.signal(signal).unwrap(), kind, value);
        self.task.backend_mut().set_fault(fault).unwrap();
    }

    fn pump(&self) -> CryoStatus {
        match self.snap.devices[0] {
            DeviceStatus::CryoPump(p) => p,
            other => panic!("{other:?}"),
        }
    }

    fn valve(&self) -> ValveState {
        match self.snap.devices[1] {
            DeviceStatus::Valve(v) => v.state,
            other => panic!("{other:?}"),
        }
    }

    /// Faulted, and the valve shut by its trip.
    fn tripped(&self, fault: CryoFault) {
        let p = self.pump();
        assert_eq!((p.state, p.fault), (CryoState::Fault, Some(fault)));
        assert_eq!(self.valve(), ValveState::Closed);
        assert_eq!(self.snap.interlocks[1].tripped, 1);
    }

    fn truth(&self, kind: PartKind, name: &str, truth: &str) -> f64 {
        let mut now = self.plant.snapshot();
        self.task.backend().plant(&mut now);
        now.values[self.plant.value(kind, name, truth).unwrap()]
    }

    fn pressure(&self) -> f64 {
        self.truth(PartKind::Chamber, "ai.ch1.value", "pressure")
    }

    fn kelvin(&self) -> f64 {
        self.truth(PartKind::CryoPump, COMPRESSOR, "temperature")
    }
}

const INTERLOCKED: CommandResult = CommandResult::Rejected(vc_api::RejectReason::Interlocked);

fn without_contact() -> String {
    DEVICES.replace("running_input = \"di.ch1\"\n", "")
}

#[test]
fn it_cools_in_time_and_is_cold_again_after_a_reset() {
    let mut r = Rig::at_high_vacuum(DEVICES);
    // 272 of 275 K at an even rate over 60 s.
    let took = r.pump().last_cooldown.unwrap().as_secs_f32();
    assert!((59.0..60.0).contains(&took), "{took}");
    assert!((r.pump().temperature.unwrap() - 15.0).abs() < 0.05);
    // Too warm and well again: the compressor ran all the time.
    r.fault(COMPRESSOR, FaultKind::HeatLoad, Some(10.0));
    r.seconds(10.0);
    r.tripped(CryoFault::Warm);
    assert!(r.pump().compressor);
    r.task.backend_mut().clear_faults();
    r.seconds(5.0);
    assert_eq!(r.pump().state, CryoState::Fault, "until Reset");
    assert_eq!(r.send(CRYO, DeviceCommand::Reset), CommandResult::Applied);
    r.seconds(0.1);
    assert_eq!(r.pump().state, CryoState::Cold);
    assert_eq!(r.valve(), ValveState::Closed, "it does not open by itself");
}

#[test]
fn a_compressor_that_stops_is_seen_by_its_contact_or_by_the_warmth() {
    let mut r = Rig::at_high_vacuum(DEVICES);
    r.fault(COMPRESSOR, FaultKind::CompressorOff, None);
    r.seconds(1.0);
    r.tripped(CryoFault::CompressorLost);
    assert!(r.kelvin() < 18.0, "before it is warm: {}", r.kelvin());

    // As on the SJ-26, with no contact.
    let mut r = Rig::at_high_vacuum(&without_contact());
    r.fault(COMPRESSOR, FaultKind::CompressorOff, None);
    r.seconds(1.0);
    assert_eq!(r.pump().state, CryoState::Cold);
    r.seconds(5.0);
    r.tripped(CryoFault::Warm);
    let shut = r.pressure();
    r.seconds(60.0);
    assert!(r.pressure() > shut);

    // From the start it never gets cold.
    let mut r = Rig::new(&without_contact());
    r.fault(COMPRESSOR, FaultKind::CompressorOff, None);
    r.send(CRYO, DeviceCommand::Start);
    r.seconds(91.0);
    assert_eq!(r.pump().fault, Some(CryoFault::CooldownTimeout));
}

#[test]
fn a_small_heat_load_shows_only_in_the_temperature() {
    let mut r = Rig::at_high_vacuum(DEVICES);
    r.fault(COMPRESSOR, FaultKind::HeatLoad, Some(2.0));
    r.seconds(30.0);
    assert_eq!(r.pump().state, CryoState::Cold);
    assert!((r.pump().temperature.unwrap() - 17.0).abs() < 0.05);
    // During a cool-down, a larger one is a time-out.
    let mut r = Rig::new(DEVICES);
    r.fault(COMPRESSOR, FaultKind::HeatLoad, Some(10.0));
    r.send(CRYO, DeviceCommand::Start);
    r.seconds(91.0);
    assert_eq!(r.pump().fault, Some(CryoFault::CooldownTimeout));
}

#[test]
fn a_dead_sensor_closes_the_valve_of_a_pump_that_is_cold() {
    let mut r = Rig::at_high_vacuum(DEVICES);
    r.fault(SENSOR, FaultKind::Dead, None);
    r.seconds(1.0);
    r.tripped(CryoFault::IoInvalid);
    assert_eq!(r.kelvin(), 15.0);
}

/// What the device cannot see, pinned as it is today: a pump that is full,
/// and one that warms behind a frozen reading. The chamber's pressure is all
/// that shows either.
#[test]
fn a_saturated_pump_and_a_frozen_reading_still_say_cold() {
    let mut r = Rig::at_high_vacuum(DEVICES);
    let base = r.pressure();
    r.fault(COMPRESSOR, FaultKind::Saturated, Some(0.0));
    r.seconds(60.0);
    assert_eq!(
        (r.pump().state, r.valve()),
        (CryoState::Cold, ValveState::Open)
    );
    assert!(r.pressure() > 100.0 * base);

    let mut r = Rig::at_high_vacuum(&without_contact());
    r.fault(SENSOR, FaultKind::Frozen, None);
    r.fault(COMPRESSOR, FaultKind::CompressorOff, None);
    r.seconds(60.0);
    assert!(r.kelvin() > 100.0);
    assert_eq!(
        (r.pump().state, r.valve()),
        (CryoState::Cold, ValveState::Open)
    );
    assert!(r.pressure() > 100.0 * base);
}
