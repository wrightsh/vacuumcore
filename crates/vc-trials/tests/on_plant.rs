//! Actual values by device, and conditions asked of the plant (step 23.2),
//! on the tools' own files and against the simulator as it runs.

#![allow(clippy::unwrap_used)] // test helpers

use vc_api::{ConditionState as S, DeviceKind};
use vc_config::{
    Catalogue, DEMO_BUS, DEMO_DEVICES, EVAPORATOR_BUS, EVAPORATOR_DEVICES, ResolvedBus,
    ResolvedDevices, SimFault, resolve, resolve_devices,
};
use vc_io::IoBackend;
use vc_sim::{PlantSnapshot, SimBackend};
use vc_trials::{Actuals, list};

struct Rig {
    bus: ResolvedBus,
    devices: ResolvedDevices,
    actuals: Actuals,
    sim: SimBackend,
    now: PlantSnapshot,
    image: Vec<i32>,
}

fn rig(bus: &str, devices: &str) -> Rig {
    let bus = resolve("bus.toml", bus, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
    let sim = SimBackend::new(&bus, true);
    let plant = sim.describe(&bus);
    Rig {
        actuals: Actuals::new(&bus, &devices, &plant),
        now: plant.snapshot(),
        image: vec![0; bus.signals.len()],
        bus,
        devices,
        sim,
    }
}

fn demo() -> Rig {
    rig(DEMO_BUS, DEMO_DEVICES)
}

impl Rig {
    fn seconds(&mut self, s: u32) {
        for _ in 0..s * 1000 / self.bus.cycle_ms {
            self.sim.receive();
            self.sim.write_outputs(&self.image);
            self.sim.send();
        }
        self.sim.plant(&mut self.now);
    }

    fn set(&mut self, output: &str, raw: i32) {
        self.image[self.bus.signal(output).unwrap()] = raw;
    }

    fn fault(&mut self, text: &str) {
        let fault = SimFault::parse(text).unwrap();
        self.sim.set_named(&self.bus, &[fault]).unwrap();
    }

    fn device(&self, name: &str) -> usize {
        let mut all = self.devices.devices.iter();
        all.position(|d| format!("{}.{}", d.system.as_deref().unwrap(), d.name) == name)
            .unwrap()
    }

    fn is(&self, device: &str, state: S) -> bool {
        let n = self.device(device);
        let test = self.actuals.state_on_plant(&self.devices, n, state);
        test.unwrap().holds(&self.now)
    }

    fn within(&self, device: &str, above: Option<f64>, below: Option<f64>) -> bool {
        let n = self.device(device);
        let test = self
            .actuals
            .threshold_on_plant(&self.devices, n, above, below);
        test.unwrap().holds(&self.now)
    }

    fn actual(&self, path: &str) -> f64 {
        self.actuals.find(path).unwrap().of(&self.now)
    }
}

/// A valve with switches, one without, and a turbo pump, each at both ends
/// and the slow ones on the way, where they are neither.
#[test]
fn a_state_holds_at_its_end_and_nowhere_on_the_way() {
    let mut r = demo();
    r.seconds(1);
    for v in ["v_rough", "v_gate", "v_ar", "v_o2", "v_vent", "v_fore"] {
        let v = format!("chamber.{v}");
        assert!(r.is(&v, S::Closed) && !r.is(&v, S::Open), "{v}");
    }
    assert!(r.is("chamber.tmp", S::Stopped) && !r.is("chamber.tmp", S::AtSpeed));
    r.set("do.ch2", 1);
    r.set("do_h2.ch3", 1);
    r.set("do.ch5", 1);
    r.seconds(2);
    assert!(r.is("chamber.v_gate", S::Open) && !r.is("chamber.v_gate", S::Closed));
    assert!(r.is("chamber.v_fore", S::Open) && !r.is("chamber.v_fore", S::Closed));
    // It takes 6 s.
    assert!(!r.is("chamber.tmp", S::Stopped) && !r.is("chamber.tmp", S::AtSpeed));
    r.seconds(5);
    assert!(r.is("chamber.tmp", S::AtSpeed));
}

/// What the whole goal rests on: the answer is the plant's, whatever the
/// tool's switch or gauge says.
#[test]
fn a_lying_sensor_does_not_change_the_answer() {
    let mut r = demo();
    r.fault("do.ch1:stuck");
    r.fault("di.ch1:force=1");
    r.fault("ai.ch1.value:dead");
    r.set("do.ch1", 1);
    r.seconds(2);
    assert!(r.is("chamber.v_rough", S::Closed));
    assert!(r.within("chamber.g_chamber", Some(700.0), None));
    assert!(!r.within("chamber.g_chamber", None, Some(1e-4)));
    assert!((r.actual("chamber.g_chamber.pressure") - 760.0).abs() < 1.0);
}

/// Each gauge is on its own volume, and a line's gas is what enters.
#[test]
fn a_gauge_gives_its_volume_and_an_mfc_the_gas_that_enters() {
    let mut r = demo();
    r.fault("ai.ch1.value:leak=0");
    r.set("do.ch1", 1);
    r.set("do.ch3", 1);
    r.set("ao.ar_setpoint", 16_384);
    r.fault("ai_mfc.ar_flow:delivers_pct=80");
    r.seconds(20);
    let chamber = r.actual("chamber.g_chamber.pressure");
    assert_eq!(r.actual("chamber.g_baratron.pressure"), chamber);
    assert_eq!(r.actual("chamber.apc.pressure"), chamber);
    assert!(r.actual("chamber.g_fore.pressure") < chamber);
    assert!((r.actual("loadlock.g_lock.pressure") - 760.0).abs() < 1.0);
    let (flow, entering) = (
        r.actual("chamber.mfc_ar.flow"),
        r.actual("chamber.mfc_ar.entering"),
    );
    assert!(flow > 50.0, "{flow}");
    assert!((entering / flow - 0.8).abs() < 1e-3, "{entering} of {flow}");
    assert!(!r.is("chamber.mfc_ar", S::Idle) && r.is("chamber.mfc_o2", S::Idle));
}

/// The simulator has the power in volts on the analog line. A hazard and a
/// rest are written in watts, and "off" is under 1 W, not under 1 V.
#[test]
fn rf_power_is_in_the_generators_watts() {
    let mut r = demo();
    r.set("do.ch6", 1);
    // 40 W of 1250.
    r.set("ao_rf.setpoint", 1049);
    r.seconds(1);
    let watts = r.actual("chamber.rf.forward");
    assert!((watts - 40.0).abs() < 0.1, "{watts}");
    assert!(r.actual("chamber.rf.reflected") <= watts);
    assert!(r.is("chamber.rf", S::On) && !r.is("chamber.rf", S::Off));
    r.fault("ai_rf.forward:no_forward");
    r.seconds(1);
    assert!(r.is("chamber.rf", S::Off) && !r.is("chamber.rf", S::On));
}

/// What the table says of the other ends: a throttle valve's.
#[test]
fn a_throttle_valve_is_at_an_end_or_on_its_way() {
    let mut r = demo();
    r.set("do_h2.apc_open", 1);
    r.seconds(4);
    assert!(r.is("chamber.apc", S::Open) && !r.is("chamber.apc", S::Closed));
    r.set("do_h2.apc_open", 0);
    r.set("do_h2.apc_close", 1);
    r.seconds(1);
    assert!(!r.is("chamber.apc", S::Open) && !r.is("chamber.apc", S::Closed));
    r.seconds(3);
    assert!(r.is("chamber.apc", S::Closed));
}

/// The parts of the demo and the evaporator do not cover a contactor and an
/// instrument, which the bench's heater has.
#[test]
fn a_heaters_contactor_and_controller_are_answered() {
    let bus = include_str!("../../../tools/bench/heater/bus.toml");
    let devices = include_str!("../../../tools/bench/heater/devices.toml");
    let mut r = rig(bus, devices);
    r.seconds(1);
    assert!(r.is("heater.k_heater", S::Off) && !r.is("heater.k_heater", S::On));
    r.set("do.ch6", 1);
    r.seconds(1);
    assert!(r.is("heater.k_heater", S::On));
    let mut controllers = r.devices.devices.iter();
    let n = controllers
        .position(|d| d.kind() == DeviceKind::TemperatureController)
        .unwrap();
    let cool = r
        .actuals
        .threshold_on_plant(&r.devices, n, Some(0.0), Some(60.0));
    assert!(cool.unwrap().holds(&r.now));
}

#[test]
fn the_evaporators_devices_are_answered_too() {
    let mut r = rig(EVAPORATOR_BUS, EVAPORATOR_DEVICES);
    r.seconds(1);
    assert!(!r.is("chamber.cryo", S::Cold));
    assert!(r.within("chamber.cryo", Some(280.0), None));
    assert!(r.is("chamber.dome", S::Stopped) && !r.is("chamber.dome", S::Running));
    let pocket = |r: &Rig, n| {
        let device = r.device("chamber.crucible");
        r.actuals.pocket_on_plant(device, n).unwrap().holds(&r.now)
    };
    assert!(pocket(&r, 1) && !pocket(&r, 2));
    // The cryo gauge is in the pump, and not in the chamber.
    let inside = r.actual("chamber.cryo.pressure");
    assert_eq!(r.actual("chamber.g_cryo.pressure"), inside);
    r.set("do_108.cryo_compressor", 1);
    r.set("ao_104.dome_speed", 32_767);
    r.set("do_110.crucible_on", 1);
    r.seconds(7);
    r.set("do_110.crucible_on", 0);
    assert!(r.is("chamber.dome", S::Running) && !r.is("chamber.dome", S::Stopped));
    assert!(!pocket(&r, 1));
    r.seconds(300);
    assert!(r.is("chamber.cryo", S::Cold));
}

#[test]
fn a_name_that_is_nothing_is_refused_with_what_there_is() {
    let r = demo();
    let why = |path: &str| r.actuals.find(path).unwrap_err().to_string();
    assert_eq!(
        why("chamber.mfc_ar.speed"),
        "`chamber.mfc_ar` has no actual value `speed`; it has flow, entering"
    );
    assert_eq!(
        why("chamber.v_h2.position"),
        "nothing is simulated behind `chamber.v_h2`"
    );
    assert_eq!(
        why("chamber.v_x.position"),
        "there is no device `chamber.v_x`"
    );
    assert_eq!(
        why("tmp.speed"),
        "`tmp.speed` is not <system>.<device>.<value>"
    );
}

/// Every device of both tools but the hydrogen valve and the power contactor
/// has a part, and a kind's answers do not go missing.
#[test]
fn the_list_has_every_device_and_says_how_each_condition_is_asked() {
    let r = demo();
    let plant = r.sim.describe(&r.bus);
    let text = list(&r.bus, &r.devices, &plant);
    for d in &r.devices.devices {
        assert!(text.contains(&format!(".{}", d.name)), "{}", d.name);
    }
    for line in [
        "  chamber.rf.forward                    W\n",
        "\nchamber.tmp (turbo pump)\n  chamber.tmp.speed ",
        "    asked of the plant: open, closed\n",
        "    asked of the plant: below, above\n",
        "    by reading only: auto, holding, ready\n",
        "by reading only, and a\nhazard can name only what the tool drives",
        "\n  chamber.v_h2\n",
    ] {
        assert!(text.contains(line), "{line:?} is not in\n{text}");
    }
}

/// A pressure is asked in the gauge's own unit.
#[test]
fn a_threshold_is_in_the_devices_unit() {
    let devices = DEMO_DEVICES.replacen(
        "offset_v = 6.0\nmin = 1e-6\nmax = 1000.0\nunit = \"Torr\"",
        "offset_v = 6.0\nmin = 1e-6\nmax = 1000.0\nunit = \"Pa\"",
        1,
    );
    assert_ne!(devices, DEMO_DEVICES);
    let mut r = rig(DEMO_BUS, &devices);
    r.seconds(1);
    assert_eq!(
        r.devices.devices[r.device("chamber.g_chamber")].kind(),
        DeviceKind::Gauge
    );
    // 760 Torr is 101325 Pa.
    assert!(r.within("chamber.g_chamber", Some(101_000.0), Some(102_000.0)));
}
