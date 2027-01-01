//! The bench heater with its devices and real heat (Goal 17 step 17.8): the
//! contactor's output, the temperature controller, and the instrument behind it: the
//! E5CC, or the Omega CN16DPT (Goal 24 step 24.5). It is
//! heated, its thermocouple is pulled, and its serial line is unplugged.
//!
//! On the simulator each runs with every `cargo test`. On the real bus they
//! are ignored by default. Run them one at a time, in a terminal, with a
//! person at the switch in the heater's supply, who is told what to pull:
//!
//! ```text
//! HEATER_ON=omega cargo test --release -p vc-bench --features igh --test bench_heater \
//!     real_heat -- --ignored --nocapture
//! ```
//!
//! and `real_hold`, `real_relay`, `real_thermocouple`, `real_line`, and `real_power` in
//! place of `real_heat`. `real_power` and `real_restart` want the heater's switch off.
//!
//! `HEATER_ON=e5cc` is the other. The controller's highest output must be 5 %, and
//! its self-tuning or adaptive tuning off, both set on its panel (`bench_e5cc`
//! and `bench_cnpt` print them). Each heats to 30 °C at most and gives
//! up above 45 °C. However it ends, it waits for the controller to say that it is
//! stopped. After a `kill -9`, or with the line unplugged, the controller runs on:
//! use the switch.

#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{
    Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, InstrumentLink, Request, SignalId,
    Snapshot,
};
use vc_config::{
    BENCH_HEATER_CONFIG, BENCH_HEATER_DEVICES, BENCH_OMEGA_CONFIG, BENCH_OMEGA_DEVICES, Catalogue,
    ResolvedBus, resolve, resolve_devices,
};
use vc_device::{ContactorState, TemperatureFault, TemperatureState, TemperatureStatus};
use vc_io::{IoBackend, describe_with_devices};
use vc_rt::CyclicTask;
use vc_sim::{Fault, FaultKind, SimBackend};

const CYCLE: Duration = Duration::from_millis(10);
const CONTACTOR: DeviceId = DeviceId(0);
const HEATER: DeviceId = DeviceId(1);

const SETPOINT: f32 = 30.0;
const TOO_HOT: f32 = 45.0;
/// The controller's highest output must be no more than this, in %: 8 s of full
/// output took the heater from 25 to 71 °C (2026-12-30).
const MOST_OUTPUT: f32 = 5.0;
/// Heating at the most output it gives must warm it by 1 °C in this time, also
/// with a limit of 2 %.
const NO_HEAT: Duration = Duration::from_secs(60);
const LIMIT: Duration = Duration::from_secs(180);
/// Long enough to see where it levels off, and for a deviation to be a fault.
const HOLD: Duration = Duration::from_secs(150);
/// Cool enough to see it heat.
const COOL: f32 = 25.0;
/// A wire is out, or back in, once its reading has been bad or good for this
/// long: a loose one flickers.
const STEADY: Duration = Duration::from_secs(5);
/// For a person to pull something or put it back.
const PERSON: Duration = Duration::from_secs(120);

/// Sleep until the next cycle is due. Those that it is too late for are left out,
/// as the runner does, and counted: run one after the other they would each find
/// the bus without an answer yet, and three of them are a lost bus.
fn until_next(next: &mut Instant) -> u32 {
    *next += CYCLE;
    let late = Instant::now().saturating_duration_since(*next).as_millis() / CYCLE.as_millis();
    let missed = u32::try_from(late).expect("not late by weeks");
    *next += CYCLE * missed;
    sleep(next.saturating_duration_since(Instant::now()));
    missed
}

/// The bench heater on one of its two controllers.
#[derive(Clone, Copy)]
struct Unit {
    /// Its name in the bus file.
    name: &'static str,
    bus: &'static str,
    devices: &'static str,
    /// On while the read that says it is stopped is not recent.
    stale: &'static str,
}

const E5CC: Unit = Unit {
    name: "e5cc",
    bus: BENCH_HEATER_CONFIG,
    devices: BENCH_HEATER_DEVICES,
    stale: "stale.2",
};

const OMEGA: Unit = Unit {
    name: "cnpt",
    bus: BENCH_OMEGA_CONFIG,
    devices: BENCH_OMEGA_DEVICES,
    stale: "stale.3",
};

impl Unit {
    fn resolved(&self) -> ResolvedBus {
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        resolve("bus.toml", self.bus, &catalogue).expect("bus file")
    }

    fn signal(&self, name: &str) -> String {
        format!("{}.{name}", self.name)
    }
}

/// The one on the bench's line.
#[cfg(feature = "igh")]
fn on_the_line() -> Unit {
    match std::env::var("HEATER_ON").as_deref() {
        Ok("omega") => OMEGA,
        Ok("e5cc") => E5CC,
        _ => panic!("say which controller is on the line: HEATER_ON=omega or HEATER_ON=e5cc"),
    }
}

struct Rig<B: IoBackend> {
    task: CyclicTask<B>,
    snap: Snapshot,
    /// On the real bus each cycle waits for its place on a 10 ms grid.
    real: bool,
    next: Instant,
    cycles: u32,
    /// Dropped without a word to the controller, as after a `kill -9`.
    leaving: bool,
    stopped: SignalId,
    /// It is in a fault mode of its own, where it has one, and in run.
    faulted: Option<SignalId>,
    running: Option<SignalId>,
    stale: SignalId,
    contactor: SignalId,
}

fn simulated(unit: Unit) -> Rig<SimBackend> {
    let bus = unit.resolved();
    Rig::new(SimBackend::new(&bus, true), unit, &bus, false)
}

#[cfg(feature = "igh")]
fn real() -> Rig<vc_ethercat::IghBackend> {
    let unit = on_the_line();
    let bus = unit.resolved();
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let igh = vc_ethercat::IghBackend::open(0, &bus, &catalogue).expect("open the bus");
    Rig::new(igh, unit, &bus, true)
}

impl<B: IoBackend> Rig<B> {
    /// With the controller answering, stopped, and the controller off.
    fn new(backend: B, unit: Unit, bus: &ResolvedBus, real: bool) -> Self {
        let devices = resolve_devices("devices.toml", unit.devices, bus).expect("devices");
        let description = describe_with_devices(bus, &devices);
        let signal = |name: &str| description.signal(name).expect("signal");
        let mut rig = Rig {
            stopped: signal(&unit.signal("status.stopped")),
            faulted: description.signal(&unit.signal("status.fault")),
            running: description.signal(&unit.signal("status.running")),
            stale: signal(&unit.signal(unit.stale)),
            contactor: signal("do.ch6"),
            snap: Snapshot::for_description(&description),
            task: CyclicTask::with_devices(backend, bus, &devices, 100.0),
            real,
            next: Instant::now(),
            cycles: 0,
            leaving: false,
        };
        let ready = rig.until(Duration::from_secs(20), |r| {
            r.is_stopped() && r.tc().temperature.is_some()
        });
        assert!(ready, "no answer, or not stopped: {:?}", rig.tc());
        assert_eq!(rig.tc().state, TemperatureState::Off, "{:?}", rig.tc());
        rig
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
            self.cycles += until_next(&mut self.next);
        }
    }

    /// By the cycles run, and those that it was too late for.
    fn time(&self) -> Duration {
        CYCLE * self.cycles
    }

    fn send(&mut self, device: DeviceId, command: DeviceCommand) {
        self.step(Some(Command::Device { device, command }));
    }

    /// Step until `done`; false after `limit`.
    fn until(&mut self, limit: Duration, done: impl Fn(&Self) -> bool) -> bool {
        let end = self.time() + limit;
        while !done(self) {
            if self.time() > end {
                return false;
            }
            self.step(None);
        }
        true
    }

    fn run(&mut self, time: Duration) {
        self.until(time, |_| false);
    }

    fn tc(&self) -> TemperatureStatus {
        match self.snap.devices[1] {
            DeviceStatus::TemperatureController(s) => s,
            other => panic!("not a controller: {other:?}"),
        }
    }

    fn contactor(&self) -> ContactorState {
        match self.snap.devices[0] {
            DeviceStatus::Contactor(s) => s.state,
            other => panic!("not a contactor: {other:?}"),
        }
    }

    /// The controller says so itself, and lately.
    fn is_stopped(&self) -> bool {
        self.snap.is_on(self.stopped) && !self.snap.is_on(self.stale)
    }

    /// Stopped, or in its own fault mode, which the Omega stays in with its
    /// sensor open whatever it is told, and gives nothing.
    fn gives_nothing(&self) -> bool {
        let faulted = self.faulted.is_some_and(|s| self.snap.is_on(s));
        let nothing = self.tc().power == Some(0.0) && !self.snap.is_on(self.stale);
        self.is_stopped() || (faulted && nothing)
    }

    /// Too hot, or more output than the heater can take.
    fn check(&self) {
        let s = self.tc();
        assert!(s.temperature.is_none_or(|t| t < TOO_HOT), "{s:?}");
        // The simulated ones have no such limit.
        assert!(
            !self.real || s.power.is_none_or(|p| p <= MOST_OUTPUT + 0.05),
            "lower the controller's highest output: {s:?}"
        );
    }

    /// Step until `is` has held for [`STEADY`]; false after [`PERSON`]. A
    /// loose wire may read anything for a moment, so too hot counts after a
    /// second.
    fn steady(&mut self, is: impl Fn(&Self) -> bool) -> bool {
        let (mut since, mut hot) = (self.time(), self.time());
        let end = self.time() + PERSON;
        while self.time() - since < STEADY {
            if self.time() > end {
                return false;
            }
            self.step(None);
            let now = self.time();
            if !is(self) {
                since = now;
            }
            if self.tc().temperature.is_none_or(|t| t < TOO_HOT) {
                hot = now;
            } else if now - hot > Duration::from_secs(1) {
                self.check();
            }
        }
        true
    }

    fn heat(&mut self) {
        self.heat_to(SETPOINT);
    }

    fn heat_to(&mut self, setpoint: f32) {
        self.send(CONTACTOR, DeviceCommand::SwitchOn);
        let closed = self.until(Duration::from_secs(1), |r| {
            r.contactor() == ContactorState::On
        });
        assert!(
            closed,
            "{:?}, {} bus losses",
            self.contactor(),
            self.snap.bus_losses
        );
        self.send(HEATER, DeviceCommand::SetTemperature(setpoint));
    }
}

impl<B: IoBackend> Drop for Rig<B> {
    /// Also after a panic.
    fn drop(&mut self) {
        if self.leaving {
            return;
        }
        self.step(Some(Command::AllOff));
        // The upper half of the status is read once a second.
        self.run(Duration::from_millis(1500));
        if self.until(Duration::from_secs(5), Rig::gives_nothing) {
            println!("the controller is stopped, or in its own fault, at 0 %");
        } else {
            println!("THE CONTROLLER DOES NOT SAY IT IS STOPPED: use the switch");
        }
        for _ in 0..3 {
            self.task
                .shutdown_step(CycleStats::default(), &mut self.snap);
            self.wait();
        }
    }
}

/// At temperature it stays for `hold`, in which it must not drift off.
fn heats_to_30_and_stops<B: IoBackend>(mut rig: Rig<B>, hold: Duration) {
    // Heat left from an earlier run: nothing is on while it goes.
    let warm = |r: &Rig<B>| r.tc().temperature.is_none_or(|t| t >= COOL);
    if warm(&rig) {
        println!("{:?} °C: waiting for {COOL} °C", rig.tc().temperature);
        let cooled = rig.until(Duration::from_secs(240), |r| !warm(r));
        assert!(cooled, "did not cool: {:?}", rig.tc());
    }
    let start = rig.tc().temperature.unwrap();
    println!("{start:.1} °C at the start");
    rig.heat();

    let began = rig.time();
    let (mut hottest, mut settled) = (start, None);
    // The most output so far, which is the controller's own limit from the
    // start on. Since when the output is near it, and the temperature then.
    let mut most = 1.0f32;
    let mut pushing: Option<(Duration, f32)> = None;
    let mut line = 0;
    while rig.time() - began < settled.unwrap_or(LIMIT) + hold {
        rig.step(None);
        rig.check();
        let s = rig.tc();
        assert_ne!(s.state, TemperatureState::Fault, "{s:?}");
        assert_ne!(s.state, TemperatureState::Off, "stopped by itself: {s:?}");
        let t = s.temperature.expect("a temperature");
        hottest = hottest.max(t);
        let power = s.power.unwrap_or(0.0);
        let now = rig.time() - began;
        most = most.max(power);
        if power < 0.8 * most {
            pushing = None;
        } else {
            let (since, from) = *pushing.get_or_insert((now, t));
            if t >= from + 1.0 {
                pushing = Some((now, t));
            } else {
                assert!(
                    now - since < NO_HEAT,
                    "no heat at {power} %, {t} °C: is the switch on, is the thermocouple in place?"
                );
            }
        }
        if now.as_secs() >= line {
            println!("{line:3} s  {t:5.1} °C  {power:5.1} %  {:?}", s.state);
            line += 2;
        }
        if s.state == TemperatureState::AtTemperature {
            settled.get_or_insert(now);
        }
    }
    println!(
        "settled after {settled:?}, hottest {hottest:.1} °C, {:?} °C after {hold:?} there",
        rig.tc().temperature
    );

    rig.send(HEATER, DeviceCommand::TempOff);
    let sent = rig.time();
    assert!(rig.until(Duration::from_secs(5), |r| {
        r.is_stopped() && r.tc().power == Some(0.0)
    }));
    println!(
        "stopped and 0 % read back after {:?}",
        rig.time().saturating_sub(sent)
    );
    rig.send(CONTACTOR, DeviceCommand::SwitchOff);
    assert!(settled.is_some(), "not at temperature in {LIMIT:?}");
    assert_eq!(rig.snap.bus_losses, 0);
}

#[derive(Clone, Copy, PartialEq)]
enum Pulled {
    Thermocouple,
    Line,
}

/// Heat, have `what` pulled, and have it put back. `pull` does it, or asks a
/// person to: `true` for out.
fn pulled_while_heating<B: IoBackend>(
    mut rig: Rig<B>,
    what: Pulled,
    pull: impl Fn(&mut Rig<B>, bool),
) {
    let start = rig.tc().temperature.unwrap();
    println!("{start:.1} °C at the start");
    assert!(start < SETPOINT, "let it cool below {SETPOINT} °C first");
    rig.heat();
    rig.run(Duration::from_millis(2500));
    assert!(rig.tc().run && !rig.is_stopped(), "it did not start");
    println!("heating to {SETPOINT} °C");

    pull(&mut rig, true);
    let out = rig.steady(|r| r.tc().temperature.is_none());
    assert!(out, "nothing was pulled in {PERSON:?}");
    // The upper half of the status is read once a second.
    rig.run(Duration::from_millis(1500));
    let s = rig.tc();
    println!("{s:?}, controller {:?}", rig.snap.instruments[0].link);
    // A loose thermocouple may read above the contactor's limit before it reads
    // nothing. The contactor then opens first, and sends the controller off.
    let tripped = what == Pulled::Thermocouple
        && s.state == TemperatureState::Off
        && rig.snap.interlocks[0].tripped > 0;
    if tripped {
        println!("the contactor tripped first, on its limit");
    }
    assert!(tripped || s.state == TemperatureState::Fault, "{s:?}");
    // A loose thermocouple may read above the alarm before it reads nothing.
    let alarm = what == Pulled::Thermocouple && s.fault == Some(TemperatureFault::Alarm);
    assert!(
        tripped || alarm || s.fault == Some(TemperatureFault::IoInvalid),
        "{s:?}"
    );
    assert!(
        !rig.snap.is_on(rig.contactor),
        "the contactor's output is on"
    );
    assert_eq!((s.run, s.temperature), (false, None));
    match what {
        // It still hears, and is told.
        Pulled::Thermocouple => {
            assert!(rig.gives_nothing(), "the controller was not stopped");
            assert_eq!(s.power, Some(0.0));
            println!("the controller gives 0 %");
        }
        // It cannot be told, so it runs on: the contactor cuts the heat.
        Pulled::Line => {
            assert_eq!(rig.snap.instruments[0].link, InstrumentLink::Lost);
            println!(
                "the controller runs on by itself: look for its STOP light, which should be off"
            );
        }
    }
    // Nobody gets the power back before the temperature is known.
    rig.send(CONTACTOR, DeviceCommand::SwitchOn);
    rig.run(Duration::from_secs(1));
    assert!(
        !rig.snap.is_on(rig.contactor),
        "switched on without a reading"
    );

    pull(&mut rig, false);
    // It may go on by itself when its sensor is back, until it is told again.
    let ran = std::cell::Cell::new(false);
    let back = rig.steady(|r| {
        ran.set(ran.get() || r.running.is_some_and(|s| r.snap.is_on(s)));
        r.tc().temperature.is_some() && r.snap.instruments[0].link == InstrumentLink::Answering
    });
    assert!(back, "not put back in {PERSON:?}");
    if what == Pulled::Thermocouple {
        println!("it ran by itself when the sensor was back: {}", ran.get());
    }
    rig.check();
    let s = rig.tc();
    println!("back: {s:?}");
    assert!(
        rig.is_stopped(),
        "the controller was not stopped when it came back"
    );
    // Nothing starts by itself.
    let rests = if tripped {
        TemperatureState::Off
    } else {
        TemperatureState::Fault
    };
    assert_eq!((s.state, s.run), (rests, false));
    assert!(!rig.snap.is_on(rig.contactor));
    rig.send(HEATER, DeviceCommand::Reset);
    rig.run(Duration::from_secs(1));
    assert_eq!(rig.tc().state, TemperatureState::Off, "{:?}", rig.tc());
    assert!(rig.is_stopped());
    assert_eq!(rig.snap.bus_losses, 0);
    println!("PASSED: reset, off, and stopped");
}

fn play(kind: FaultKind) -> impl Fn(&mut Rig<SimBackend>, bool) {
    move |rig, out| {
        let sim = rig.task.backend_mut();
        if out {
            sim.set_fault(Fault::on_instrument(0, kind, None)).unwrap();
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
fn simulated_heat() {
    for unit in [E5CC, OMEGA] {
        heats_to_30_and_stops(simulated(unit), HOLD);
    }
}

#[test]
fn simulated_thermocouple_pulled() {
    for unit in [E5CC, OMEGA] {
        let pull = play(FaultKind::InputError);
        pulled_while_heating(simulated(unit), Pulled::Thermocouple, pull);
    }
}

#[test]
fn simulated_loose_thermocouple() {
    for unit in [E5CC, OMEGA] {
        let pull = play(FaultKind::InputError);
        pulled_while_heating(simulated(unit), Pulled::Thermocouple, |rig, out| {
            for n in 0..20 {
                pull(rig, n % 2 == 0);
                rig.run(Duration::from_millis(130 + 70 * n));
            }
            pull(rig, out);
        });
    }
}

#[test]
fn simulated_line_unplugged() {
    for unit in [E5CC, OMEGA] {
        pulled_while_heating(simulated(unit), Pulled::Line, play(FaultKind::Silent));
    }
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the heater's switch"]
fn real_heat() {
    heats_to_30_and_stops(real(), Duration::from_secs(10));
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the heater's switch"]
fn real_hold() {
    heats_to_30_and_stops(real(), HOLD);
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the heater's switch"]
fn real_thermocouple_pulled() {
    let pull = ask("one wire of the THERMOCOUPLE at the controller");
    pulled_while_heating(real(), Pulled::Thermocouple, pull);
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the heater's switch"]
fn real_line_unplugged() {
    let pull = ask("one wire of the SERIAL LINE at the controller");
    pulled_while_heating(real(), Pulled::Line, pull);
}

/// Only listens: its instrument file has no output and no set-up, so nothing
/// is written to the controller.
#[cfg(feature = "igh")]
mod listen {
    use super::*;

    /// The parts of `catalog/omron/e5cc.toml` that are asked for here.
    const E5CC_READS: &str = r#"
name = "LISTEN"
protocol = ["modbus-rtu"]
[[read]]
register = 0x2000
count = 5
every_ms = 100
[[read]]
register = 0x2407
count = 1
every_ms = 200
[[read]]
register = 0x2103
count = 1
every_ms = 500
[signal.pv]
register = 0x2000
type = "i16"
scale = { raw = [0, 10], eng = [0.0, 1.0] }
[signal.mv]
register = 0x2004
type = "i16"
scale = { raw = [0, 10], eng = [0.0, 1.0] }
[signal."status.stopped"]
register = 0x2407
bit = 8
[signal.internal_sp]
register = 0x2103
type = "i16"
scale = { raw = [0, 10], eng = [0.0, 1.0] }
"#;

    /// The Omega's own file without its outputs, which come last in it.
    fn omega_reads() -> String {
        let file = include_str!("../../../catalog/omega/cnpt.toml");
        let (reads, outputs) = file.split_once("[signal.sp]").expect("its outputs");
        assert!(!reads.contains("direction") && outputs.contains("direction"));
        reads.replace("name = \"CNPT\"", "name = \"LISTEN\"")
    }

    #[derive(Clone, Copy, Debug)]
    #[allow(dead_code)] // all of it is printed
    pub struct Heard {
        pub stopped: bool,
        /// The Omega's run mode: 5 waits for a person, 6 runs, 8 is stopped.
        /// `None` on the E5CC, which has none.
        pub mode: Option<f32>,
        pub setpoint: f32,
        pub output: f32,
        pub temperature: f32,
    }

    pub struct Listener {
        task: CyclicTask<vc_ethercat::IghBackend>,
        snap: Snapshot,
        next: Instant,
        /// Temperature, output, stopped, set point.
        signals: [SignalId; 4],
        mode: Option<SignalId>,
    }

    impl Listener {
        pub fn open() -> Result<Self, String> {
            let mut catalogue = Catalogue::builtin().map_err(|e| e.to_string())?;
            let unit = on_the_line();
            let file = match unit.name {
                "cnpt" => omega_reads(),
                _ => E5CC_READS.to_owned(),
            };
            let added = catalogue.add_str("listen.toml", &file);
            added.map_err(|e| e.to_string())?;
            let (slaves, _) = unit
                .bus
                .split_once("[[instrument]]")
                .ok_or("no instrument in the bus file")?;
            let text = format!(
                "{slaves}[[instrument]]\nname = \"{}\"\nport = \"com\"\naddress = 1\n\
                 type = \"LISTEN\"\n",
                unit.name
            );
            let bus = resolve("bus.toml", &text, &catalogue).map_err(|e| e.to_string())?;
            let igh = vc_ethercat::IghBackend::open(0, &bus, &catalogue);
            let igh = igh.map_err(|e| e.to_string())?;
            let description = vc_io::describe(&bus);
            let id = |name: &str| description.signal(name).expect("signal");
            Ok(Listener {
                mode: description.signal(&unit.signal("run_mode")),
                signals: ["pv", "mv", "status.stopped", "internal_sp"]
                    .map(|name| id(&unit.signal(name))),
                snap: Snapshot::for_description(&description),
                task: CyclicTask::new(igh, &bus, 100.0),
                next: Instant::now(),
            })
        }

        fn step(&mut self) {
            self.task.step(
                std::iter::empty::<Request>(),
                CycleStats::default(),
                &mut self.snap,
                &mut vc_api::Discard,
            );
            until_next(&mut self.next);
        }

        /// What it says now; `None` while any of it is not known.
        pub fn heard(&self) -> Option<Heard> {
            let known = self.signals.iter().all(|s| self.snap.valid[s.index()]);
            let answers = self.snap.instruments[0].link == InstrumentLink::Answering;
            let [pv, mv, _, sp] = self.signals.map(|s| self.snap.eng[s.index()]);
            (known && answers).then_some(Heard {
                mode: self.mode.map(|s| self.snap.eng[s.index()]),
                stopped: self.snap.is_on(self.signals[2]),
                setpoint: sp,
                output: mv,
                temperature: pv,
            })
        }

        /// The first thing heard within `limit`.
        pub fn hear(&mut self, limit: Duration) -> Result<Heard, String> {
            let end = Instant::now() + limit;
            loop {
                self.step();
                if let Some(heard) = self.heard() {
                    return Ok(heard);
                }
                if Instant::now() > end {
                    return Err(format!("nothing heard in {limit:?}"));
                }
            }
        }

        pub fn silence(&mut self, limit: Duration) -> Result<(), String> {
            let end = Instant::now() + limit;
            while self.snap.instruments[0].link != InstrumentLink::Lost {
                self.step();
                if Instant::now() > end {
                    return Err(format!("still answering after {limit:?}"));
                }
            }
            Ok(())
        }

        pub fn run(&mut self, time: Duration) {
            let end = Instant::now() + time;
            while Instant::now() < end {
                self.step();
            }
        }
    }
}

/// The controller in RUN with nobody there, as after a `kill -9`.
#[cfg(feature = "igh")]
fn leave_running() {
    const BELOW: f32 = SETPOINT - 2.0;
    let mut rig = real();
    println!("{:?} °C, to be below {BELOW}", rig.tc().temperature);
    let cool = rig.until(Duration::from_secs(600), |r| {
        r.tc().temperature.is_some_and(|t| t < BELOW)
    });
    assert!(cool, "did not cool: {:?}", rig.tc());
    rig.heat();
    rig.run(Duration::from_millis(2500));
    let ran = !rig.is_stopped();
    rig.leaving = ran;
    drop(rig);
    assert!(ran, "it did not start");
}

/// How long the heater is watched with the relay off, in steps of 2 s.
#[cfg(feature = "igh")]
const WATCHED: usize = 75;
/// The relay drops out here, and the heater goes on to some 40 °C.
#[cfg(feature = "igh")]
const CUT_AT: f32 = 31.0;
/// Above all that the heater reaches, so that the controller asks for its most
/// output all the time; above [`TOO_HOT`] too, which ends the test.
#[cfg(feature = "igh")]
const ASKED: f32 = 50.0;

/// The relay alone cuts the heat: it drops out while the controller, with nobody to
/// tell it to stop, goes on asking for output, and the heater cools.
#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the heater's switch"]
fn real_relay_cuts_the_heat() {
    // Nothing here panics: the controller must be stopped at the end.
    fn watched() -> Result<Vec<listen::Heard>, String> {
        // It writes no output, so the relay is off.
        let mut line = listen::Listener::open()?;
        let mut heard = Vec::new();
        for n in 0..=WATCHED {
            let h = line.hear(Duration::from_secs(20))?;
            println!(
                "{:3} s  {:5.1} °C  {:5.1} %  set to {:.1}{}",
                2 * n,
                h.temperature,
                h.output,
                h.setpoint,
                if h.stopped { "  STOPPED" } else { "" }
            );
            heard.push(h);
            if h.temperature > TOO_HOT {
                return Err("too hot with the relay off: use the switch".into());
            }
            line.run(Duration::from_secs(2));
        }
        Ok(heard)
    }

    let mut rig = real();
    println!("{:?} °C, to be below {COOL}", rig.tc().temperature);
    let cool = rig.until(Duration::from_secs(600), |r| {
        r.tc().temperature.is_some_and(|t| t < COOL)
    });
    assert!(cool, "did not cool: {:?}", rig.tc());
    println!(
        "{:?} °C: the relay should click ON now",
        rig.tc().temperature
    );
    rig.heat_to(ASKED);
    let end = rig.time() + Duration::from_secs(120);
    while rig.tc().temperature.is_none_or(|t| t < CUT_AT) {
        assert!(
            rig.time() < end,
            "no heat through the relay: {:?}",
            rig.tc()
        );
        rig.step(None);
        rig.check();
    }
    println!(
        "{:?} °C: the relay should click OFF now",
        rig.tc().temperature
    );
    rig.leaving = true;
    drop(rig);

    let heard = watched();
    // Ready when the controller says that it is stopped.
    drop(real());
    let heard = heard.expect("the controller's readings");
    // The heat already in it takes up to a minute to reach the thermocouple.
    let late = &heard[WATCHED / 2..];
    let asked = late.iter().map(|h| h.output).fold(f32::MAX, f32::min);
    let fell = late[0].temperature - late[late.len() - 1].temperature;
    println!(
        "in the last {} s: at least {asked:.1} % asked for, {fell:.1} °C cooler",
        2 * late.len()
    );
    assert!(
        late.iter().all(|h| !h.stopped),
        "the controller had stopped"
    );
    // 5 % through a closed relay warms it by some 0.3 °C/s.
    assert!(asked >= MOST_OUTPUT - 0.5, "too little output to tell");
    assert!(fell >= 1.0, "THE RELAY DOES NOT CUT THE HEAT");
}

/// Linux may hold this program up, as it is not a real-time one. That is not a
/// lost bus. Everything stays off. At 80 ms it is one (2026-12-31), near the 100 ms
/// watchdog of the output terminals.
#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware"]
fn real_stall_is_no_bus_loss() {
    let mut rig = real();
    for stall in [20, 40, 60] {
        sleep(Duration::from_millis(stall));
        rig.run(Duration::from_secs(1));
        println!(
            "held up {stall} ms: {} losses, contactor {:?}",
            rig.snap.bus_losses,
            rig.contactor()
        );
    }
    assert_eq!(rig.snap.bus_losses, 0);
}

/// Left in RUN, the controller is told to stop as soon as VacuumCore is back.
#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware"]
fn real_restart_stops_it() {
    leave_running();
    let began = Instant::now();
    // Ready when the controller says that it is stopped.
    let rig = real();
    let took = began.elapsed();
    println!(
        "stopped {took:.1?} after the start, {:.1?} of it on the bus",
        rig.time()
    );
    drop(rig);
    assert!(took < Duration::from_secs(10), "{took:?}");
}

/// The controller is left in RUN, as by a VacuumCore that was killed, and its power
/// is cycled with nobody writing to it. Then VacuumCore starts again.
#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the controller's power"]
fn real_power_cycle_while_running() {
    // Nothing here panics: the controller must be stopped at the end.
    fn cycled() -> Result<[listen::Heard; 3], String> {
        let mut line = listen::Listener::open()?;
        let before = line.hear(Duration::from_secs(20))?;
        println!("left alone: {before:?}");
        println!(
            "\n>>> TURN THE CONTROLLER'S POWER OFF now, and on again after some 3 s ({} s)\n",
            PERSON.as_secs()
        );
        line.silence(PERSON)?;
        println!("it is silent");
        let silent = Instant::now();
        let first = line.hear(PERSON)?;
        println!("back after {:.1?}: {first:?}", silent.elapsed());
        line.run(Duration::from_secs(5));
        let later = line.hear(Duration::from_secs(5))?;
        println!("5 s later: {later:?}");
        Ok([before, first, later])
    }

    leave_running();
    let heard = cycled();
    // Ready when the controller says that it is stopped.
    drop(real());
    let [before, first, later] = heard.expect("the power cycle");
    assert!(!before.stopped, "it stopped when VacuumCore went away");
    println!(
        "RESULT: after a power cycle the controller {}, set to {} °C",
        match (first.stopped, later.stopped, later.mode) {
            (true, true, _) => "stays stopped",
            (_, false, Some(5.0)) => "WAITS for a person at its panel",
            (_, false, None | Some(6.0)) => "RUNS AGAIN by itself",
            _ => "does something else: see above",
        },
        later.setpoint
    );
}
