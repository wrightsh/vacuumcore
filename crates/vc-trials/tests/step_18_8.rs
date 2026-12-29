//! The seven cases of step 18.8, by the runner with no gateway: they give the
//! numbers that `crates/vc-gateway/tests/demo_faults.rs` has.

#![allow(clippy::unwrap_used)] // test helpers

mod common;

use common::{case, demo, fault};
use vc_api::behavior::{Mode, OwnerStatus, RunStatus};
use vc_trials::{Bench, Case, Rig};

struct Run {
    bench: Bench,
    case: Case,
    rig: Rig,
}

impl Run {
    /// `case` begun, from where it begins.
    fn begun(run: &str, from: &[&str], recipe: Option<&str>) -> Self {
        let mut r = Self::ready(run, from, recipe);
        r.rig.start(&r.bench, &r.case.run).unwrap();
        r
    }

    fn ready(run: &str, from: &[&str], recipe: Option<&str>) -> Self {
        let bench = demo();
        let case = case(&bench, from, run, recipe);
        let rig = bench.ready(&case).unwrap();
        Self { bench, case, rig }
    }

    /// At high vacuum, ten seconds after `pump_down`.
    fn pumped() -> Self {
        let mut r = Self::ready("chamber.vent", &["chamber.pump_down"], None);
        r.seconds(10.0);
        r
    }

    fn fault(&mut self, signal: &str, kind: &str, value: Option<f64>) {
        let fault = fault(&self.bench, signal, kind, value);
        self.rig.fault(fault).unwrap();
    }

    fn seconds(&mut self, s: f64) {
        for _ in 0..self.bench.cycles((s * 1000.0) as u64) {
            self.rig.step(None);
        }
    }

    /// How long until `done`, in seconds.
    fn until(&mut self, done: impl Fn(&Run) -> bool) -> f64 {
        for n in 0..20_000 {
            if done(self) {
                return self.bench.seconds(n);
            }
            self.rig.step(None);
        }
        panic!("not in 200 s");
    }

    fn chamber(&self) -> &OwnerStatus {
        &self.rig.snapshot.owners[1]
    }

    fn state(&self) -> Option<&str> {
        let states = &self.bench.behaviors.owners[1].states;
        let state = self.chamber().state?;
        Some(&states[usize::from(state.0)])
    }

    fn actual(&self, path: &str) -> f64 {
        self.bench.actuals.find(path).unwrap().of(&self.rig.plant)
    }

    fn device(&self, name: &str) -> String {
        let mut all = self.bench.devices.devices.iter();
        let n = all.position(|d| d.name == name && d.system.as_deref() == Some("chamber"));
        format!("{:?}", self.rig.snapshot.devices[n.unwrap()])
    }
}

const HIGH_VACUUM: Option<&str> = Some("high_vacuum");

#[test]
fn a_leak_of_5_closes_the_gate_and_one_of_1_leaves_the_state() {
    let mut r = Run::pumped();
    r.fault("ai.ch1.value", "leak", Some(5.0));
    let tripped = r.until(|r| r.state().is_none());
    assert!((0.5..1.0).contains(&tripped), "{tripped} s");
    let torr = r.actual("chamber.g_chamber.pressure");
    assert!((0.1..0.12).contains(&torr), "{torr}");

    let mut r = Run::pumped();
    r.fault("ai.ch1.value", "leak", Some(1.0));
    r.seconds(60.0);
    let torr = r.actual("chamber.g_chamber.pressure");
    assert!((torr / 4e-3 - 1.0).abs() < 0.05, "{torr}");
    assert_eq!(r.state(), HIGH_VACUUM);
}

#[test]
fn a_roughing_valve_stuck_either_way_and_a_stalled_turbo_fail() {
    let failed = |r: &Run| r.chamber().run == RunStatus::Failed;
    let mut r = Run::ready("chamber.pump_down", &[], None);
    r.fault("do.ch1", "stuck", None);
    let run = r.case.run.clone();
    r.rig.start(&r.bench, &run).unwrap();
    let after = r.until(failed);
    assert!((1.9..2.2).contains(&after), "{after} s");
    assert!(r.device("v_rough").contains("OpenTimeout"));

    let mut r = Run::begun("chamber.pump_down", &[], None);
    r.seconds(5.0);
    r.fault("do.ch1", "stuck", None);
    r.until(failed);
    assert!(r.device("v_rough").contains("CloseTimeout"));
    assert_eq!(r.actual("chamber.tmp.speed"), 0.0);
    assert_eq!(r.actual("chamber.v_rough.position"), 1.0);

    let mut r = Run::begun("chamber.pump_down", &[], None);
    r.fault("do.ch5", "stalled", None);
    r.until(|r| r.device("tmp").contains("Accelerating"));
    let after = r.until(failed);
    assert!((14.9..15.2).contains(&after), "{after} s");
    assert_eq!(r.actual("chamber.v_gate.position"), 0.0);
}

#[test]
fn a_dead_gauge_hides_a_leak() {
    let mut r = Run::pumped();
    r.fault("ai.ch1.value", "dead", None);
    r.seconds(5.0);
    r.fault("ai.ch1.value", "leak", Some(5.0));
    r.seconds(60.0);
    let torr = r.actual("chamber.g_chamber.pressure");
    assert!((8.0..10.0).contains(&torr), "{torr}");
    assert_eq!(r.actual("chamber.tmp.speed"), 1.0);
    assert_eq!(r.state(), HIGH_VACUUM);
}

/// Five seconds into the descum's second step.
fn in_process() -> Run {
    let mut r = Run::begun("chamber.process", &["chamber.pump_down"], Some("descum"));
    r.until(|r| {
        let s = r.chamber();
        s.step == Some(1) && s.counted.0 > 0 && r.actual("chamber.rf.lit") > 0.5
    });
    r.seconds(5.0);
    r
}

#[test]
fn air_lost_holds_the_process_and_the_bus_lost_halts_it() {
    let mut r = in_process();
    r.fault("plant", "air_lost", None);
    let off = r.until(|r| r.device("rf").contains("state: Off"));
    assert!(off < 0.15, "{off} s");
    r.until(|r| r.chamber().held.is_some_and(|h| h.waiting));
    // Shut, and shown open: the finding.
    r.seconds(5.0);
    assert_eq!(r.actual("chamber.v_fore.position"), 0.0);
    assert!(r.device("v_fore").contains("state: Open"));
    assert!(r.actual("chamber.rf.forward") < 1.0);

    let mut r = in_process();
    r.fault("bus", "lost", None);
    let halted = r.until(|r| r.chamber().run == RunStatus::Halted);
    assert!((0.02..0.05).contains(&halted), "{halted} s");
    r.seconds(5.0);
    for valve in ["v_rough", "v_gate", "v_fore", "v_vent", "v_ar", "v_o2"] {
        let position = r.actual(&format!("chamber.{valve}.position"));
        assert_eq!(position, 0.0, "{valve}");
    }
    assert_eq!(r.actual("chamber.tmp.speed"), 0.0);
    assert_eq!((r.state(), r.chamber().mode), (None, Mode::Manual));
}
