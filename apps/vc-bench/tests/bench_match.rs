//! An RF match on the bench whose wires play one (Goal 19 step 19.10), as
//! `tools/bench/match/bus.toml` describes it: `ao.ch1` to `ai.ch1` and `ao.ch2`
//! to `ai.ch2` are its two capacitors, `relay.ch1` its hold line, with a wire on
//! to `di.ch5` that shows the contact, `do.ch2` to `di.ch2` its failure output,
//! and `do.ch3` to `di.ch3` its motors.
//!
//! On the simulator each runs with every `cargo test`. On the real bus they
//! are ignored by default:
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_match \
//!     real_match -- --ignored --nocapture
//! ```
//!
//! and `real_wire` and `real_cable`, which ask a person to pull something, in
//! place of `real_match`. No relay is switched more than once a second.

#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{
    Command, CycleStats, DeviceCommand as C, DeviceId, DeviceStatus, OutputMode, Request, SignalId,
    Snapshot,
};
use vc_config::{
    BENCH_MATCH_CONFIG, BENCH_MATCH_DEVICES, Catalogue, ResolvedBus, resolve, resolve_devices,
};
use vc_device::{RfMatchFault as F, RfMatchState as S, RfMatchStatus};
use vc_io::{IoBackend, describe_with_devices};
use vc_rt::CyclicTask;
use vc_sim::{Fault, FaultKind, SimBackend, Target};

const CYCLE: Duration = Duration::from_millis(10);
/// For a relay's contact, and the terminals on the way.
const CONTACT: Duration = Duration::from_millis(100);
/// Between two changes of a relay.
const REST: Duration = Duration::from_millis(1100);
/// For a person to pull something or put it back.
const PERSON: Duration = Duration::from_secs(120);
/// In % of travel.
const TOLERANCE: f32 = 1.0;

struct Rig<B: IoBackend> {
    task: CyclicTask<B>,
    snap: Snapshot,
    /// On the real bus each cycle waits for its place on a 10 ms grid.
    real: bool,
    next: Instant,
    cycles: u32,
    contact: SignalId,
    failed: SignalId,
    motors: SignalId,
    outputs: [SignalId; 2],
}

fn match_bus() -> ResolvedBus {
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    resolve("bus.toml", BENCH_MATCH_CONFIG, &catalogue).expect("bus file")
}

fn simulated() -> Rig<SimBackend> {
    let bus = match_bus();
    Rig::new(SimBackend::new(&bus, true), &bus, false)
}

#[cfg(feature = "igh")]
fn real() -> Rig<vc_ethercat::IghBackend> {
    let bus = match_bus();
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let igh = vc_ethercat::IghBackend::open(0, &bus, &catalogue).expect("open the bus");
    Rig::new(igh, &bus, true)
}

impl<B: IoBackend> Rig<B> {
    /// With the bus running, the match in auto, and its contact open.
    fn new(backend: B, bus: &ResolvedBus, real: bool) -> Self {
        let devices = resolve_devices("devices.toml", BENCH_MATCH_DEVICES, bus).expect("devices");
        let description = describe_with_devices(bus, &devices);
        let signal = |name: &str| description.signal(name).expect("signal");
        let mut rig = Rig {
            contact: signal("di.ch5"),
            failed: signal("do.ch2"),
            motors: signal("do.ch3"),
            outputs: ["ao.load", "ao.tune"].map(signal),
            snap: Snapshot::for_description(&description),
            task: CyclicTask::with_devices(backend, bus, &devices, 100.0),
            real,
            next: Instant::now(),
            cycles: 0,
        };
        rig.settle();
        let s = rig.status();
        assert_eq!((s.state, s.hold), (S::Auto, false), "{s:?}");
        assert!(!rig.closed(), "the contact is closed, or di.ch5 is on");
        rig
    }

    /// Step until the bus has run for a second without a loss.
    fn settle(&mut self) {
        let end = self.time() + Duration::from_secs(40);
        let (mut quiet, mut losses) = (0, self.snap.bus_losses);
        while quiet < 100 {
            assert!(self.time() < end, "the bus never settled");
            self.step(None);
            if self.snap.bus.is_operational() && self.snap.bus_losses == losses {
                quiet += 1;
            } else {
                (quiet, losses) = (0, self.snap.bus_losses);
            }
        }
    }

    fn step(&mut self, command: Option<Command>) {
        self.task.step(
            command.into_iter().map(Request::from),
            CycleStats::default(),
            &mut self.snap,
            &mut vc_api::Discard,
        );
        self.cycles += 1;
        self.wait();
    }

    fn wait(&mut self) {
        if self.real {
            self.next += CYCLE;
            sleep(self.next.saturating_duration_since(Instant::now()));
        }
    }

    /// By the cycles run.
    fn time(&self) -> Duration {
        CYCLE * self.cycles
    }

    fn send(&mut self, command: C) {
        let device = DeviceId(0);
        self.step(Some(Command::Device { device, command }));
    }

    fn run(&mut self, time: Duration) {
        let end = self.time() + time;
        while self.time() < end {
            self.step(None);
        }
    }

    /// Step until `done`, and say how long it took.
    fn until(&mut self, limit: Duration, what: &str, done: impl Fn(&Self) -> bool) -> Duration {
        let from = self.time();
        while !done(self) {
            assert!(
                self.time() - from <= limit,
                "{what}: gave up after {limit:?}; {:?}",
                self.status()
            );
            self.step(None);
        }
        self.time() - from
    }

    /// The match's own outputs, played.
    fn play(&mut self, signal: SignalId, on: bool) {
        self.step(Some(Command::SetDigital {
            signal,
            mode: OutputMode::Manual { on },
        }));
    }

    fn status(&self) -> RfMatchStatus {
        match self.snap.devices[0] {
            DeviceStatus::RfMatch(s) => s,
            other => panic!("not a match: {other:?}"),
        }
    }

    /// The hold relay's contact, by its wire.
    fn closed(&self) -> bool {
        self.snap.is_on(self.contact)
    }

    /// The set position outputs, in counts.
    fn written(&self) -> [i32; 2] {
        self.outputs.map(|s| self.snap.raw[s.index()])
    }

    fn at(&self, load: f32, tune: f32) -> bool {
        let s = self.status();
        let near = |read: Option<f32>, at: f32| read.is_some_and(|r| (r - at).abs() <= TOLERANCE);
        near(s.load_position, load) && near(s.tune_position, tune)
    }

    fn hold(&mut self) {
        self.send(C::MatchHold);
        self.until(Duration::from_secs(1), "hold", |r| {
            r.status().state == S::Holding
        });
        let took = self.until(CONTACT, "the contact closes", Self::closed);
        let s = self.status();
        println!(
            "held at {:.1} / {:.1} %, there after {:?}; the contact closed within {took:?} of it",
            s.load_position.unwrap(),
            s.tune_position.unwrap(),
            s.last_move.unwrap()
        );
    }

    /// In fault for `fault`, let go, and every output off.
    fn faulted(&mut self, limit: Duration, fault: F) {
        let what = format!("{fault:?}");
        let took = self.until(limit, &what, |r| r.status().state == S::Fault);
        let s = self.status();
        assert_eq!((s.fault, s.hold), (Some(fault), false), "{s:?}");
        assert_eq!(self.written(), [0, 0], "the set positions in {what}");
        println!("{what} after {took:?}: hold off, both set positions 0");
    }

    /// Reset, to auto. Its contact has been open.
    fn reset(&mut self) {
        self.send(C::Reset);
        self.run(REST);
        let s = self.status();
        assert_eq!((s.state, s.hold), (S::Auto, false), "{s:?}");
        assert!(!self.closed(), "the contact closed by itself");
    }
}

impl<B: IoBackend> Drop for Rig<B> {
    /// Also after a panic.
    fn drop(&mut self) {
        for _ in 0..3 {
            self.task
                .shutdown_step(CycleStats::default(), &mut self.snap);
            self.wait();
        }
    }
}

fn holds_moves_and_lets_go<B: IoBackend>(mut rig: Rig<B>) {
    assert_eq!(rig.written(), [0, 0], "before the first hold");
    let losses = rig.snap.bus_losses;

    // Its presets, and then another set position while it is held.
    rig.hold();
    assert!(rig.at(40.0, 60.0), "{:?}", rig.status());
    rig.run(REST);
    for (command, load, tune) in [
        (C::SetLoad(75.0), 75.0, 60.0),
        (C::SetTune(12.5), 75.0, 12.5),
        (C::SetLoad(0.0), 0.0, 12.5),
        (C::SetTune(100.0), 0.0, 100.0),
    ] {
        rig.send(command);
        rig.until(Duration::from_secs(1), "a move", |r| {
            r.status().state == S::Holding && r.at(load, tune)
        });
        assert!(rig.closed(), "let go on the way");
        let s = rig.status();
        println!(
            "{command:?}: reads {:.2} / {:.2} %",
            s.load_position.unwrap(),
            s.tune_position.unwrap()
        );
    }

    // Let go: the set positions stay, so that no capacitor is pulled to 0.
    rig.send(C::MatchAuto);
    let took = rig.until(CONTACT, "the contact opens", |r| !r.closed());
    println!("auto: the contact open within {took:?}");
    assert_eq!(rig.status().state, S::Auto);
    rig.run(REST);
    assert!(rig.at(0.0, 100.0), "{:?}", rig.status());

    // Its motors are shown, and nothing acts on them.
    for on in [true, false] {
        rig.play(rig.motors, on);
        rig.until(CONTACT, "motors", |r| r.status().tuning == Some(on));
        assert_eq!(rig.status().state, S::Auto);
    }

    // It reports a failure while held, and again for as long as it does.
    rig.hold();
    rig.run(REST);
    rig.play(rig.failed, true);
    rig.faulted(Duration::from_millis(500), F::MatchFailed);
    rig.until(CONTACT, "the contact opens", |r| !r.closed());
    rig.send(C::MatchHold);
    rig.run(REST);
    assert!(!rig.closed() && !rig.status().hold, "held in fault");
    rig.send(C::Reset);
    rig.faulted(Duration::from_millis(500), F::MatchFailed);
    rig.play(rig.failed, false);
    rig.run(CONTACT);
    rig.reset();

    // All off while held.
    rig.hold();
    rig.run(REST);
    rig.step(Some(Command::AllOff));
    rig.until(CONTACT, "the contact opens", |r| !r.closed());
    rig.step(None);
    let s = rig.status();
    assert_eq!((s.state, s.hold), (S::Auto, false), "{s:?}");
    assert_eq!(rig.written(), [0, 0], "after all off");
    assert_eq!(rig.snap.bus_losses, losses, "the bus was lost");
    println!("PASSED: all off, the contact open, both set positions 0");
}

/// The wire of the load capacitor comes off while the match is held, and is
/// off when it is held again. `pull` does it, or asks a person to: `true` for
/// off.
fn wire_off<B: IoBackend>(mut rig: Rig<B>, pull: impl Fn(&mut Rig<B>, bool)) {
    rig.hold();
    pull(&mut rig, true);
    rig.faulted(PERSON, F::PositionLost);
    rig.until(CONTACT, "the contact opens", |r| !r.closed());
    // A wire in a hand may touch again.
    rig.run(Duration::from_secs(5));
    rig.reset();

    rig.send(C::MatchHold);
    rig.until(CONTACT, "the contact closes", Rig::closed);
    assert_eq!(rig.status().state, S::Moving, "is the wire off?");
    rig.faulted(Duration::from_secs(6), F::MoveTimeout);
    rig.until(CONTACT, "the contact opens", |r| !r.closed());

    // Put back, the load follows its output again; in fault that is 0, so
    // only a hold shows it.
    pull(&mut rig, false);
    let end = rig.time() + PERSON;
    loop {
        rig.reset();
        rig.send(C::MatchHold);
        rig.run(REST);
        if rig.status().state == S::Holding && rig.at(40.0, 60.0) {
            break;
        }
        assert!(rig.time() < end, "not put back in {PERSON:?}");
        // Put back meanwhile, it arrives after all.
        rig.until(Duration::from_secs(6), "a verdict", |r| {
            r.status().state != S::Moving
        });
        if rig.status().state == S::Holding {
            break;
        }
    }
    rig.send(C::MatchAuto);
    rig.run(REST);
    assert!(!rig.closed());
    println!("PASSED: it holds again with the wire back");
}

/// The bus is lost while the match is held.
fn bus_lost<B: IoBackend>(mut rig: Rig<B>, pull: impl Fn(&mut Rig<B>, bool)) {
    rig.hold();
    pull(&mut rig, true);
    rig.faulted(PERSON, F::IoInvalid);
    rig.run(Duration::from_secs(3));
    pull(&mut rig, false);
    rig.until(PERSON, "the bus is back", |r| r.snap.bus.is_operational());
    rig.settle();
    let s = rig.status();
    assert_eq!((s.state, s.hold), (S::Fault, false), "{s:?}");
    assert!(!rig.closed(), "held again by itself");
    assert_eq!(rig.written(), [0, 0]);
    println!("the bus is back, and nothing with it");
    rig.reset();
    rig.hold();
    rig.run(REST);
    rig.send(C::MatchAuto);
    rig.run(REST);
    assert!(!rig.closed());
    println!("PASSED: reset, held, and let go");
}

fn play(target: Target, kind: FaultKind) -> impl Fn(&mut Rig<SimBackend>, bool) {
    move |rig, out| {
        let sim = rig.task.backend_mut();
        if out {
            let value = (kind == FaultKind::Force).then_some(0.0);
            let fault = Fault {
                target,
                kind,
                value,
            };
            sim.set_fault(fault).unwrap();
        } else {
            sim.clear_faults();
        }
    }
}

#[cfg(feature = "igh")]
fn ask<B: IoBackend>(what: &'static str) -> impl Fn(&mut Rig<B>, bool) {
    move |_, out| {
        let act = if out { "PULL OUT" } else { "PUT BACK" };
        println!("\n>>> {act} {what} now ({} s)\n", PERSON.as_secs());
    }
}

#[test]
fn simulated_match() {
    holds_moves_and_lets_go(simulated());
}

#[test]
fn simulated_wire_off() {
    let load = match_bus().signal("ai.load").unwrap();
    wire_off(simulated(), play(Target::Signal(load), FaultKind::Force));
}

#[test]
fn simulated_bus_lost() {
    bus_lost(simulated(), play(Target::Bus, FaultKind::Lost));
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware"]
fn real_match() {
    holds_moves_and_lets_go(real());
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the wires"]
fn real_wire_off() {
    wire_off(
        real(),
        ask("the wire on EL3062 INPUT 1 (from EL4002 output 1)"),
    );
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the EtherCAT cable"]
fn real_cable_pulled() {
    bus_lost(real(), ask("the ETHERCAT CABLE"));
}
