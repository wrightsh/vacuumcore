//! The bench heater with its devices and real heat (Goal 17 step 17.8): the
//! contactor's output, the temperature controller, and the E5CC. It is
//! heated, its thermocouple is pulled, and its serial line is unplugged.
//!
//! On the simulator each runs with every `cargo test`. On the real bus they
//! are ignored by default. Run them one at a time, in a terminal, with a
//! person at the switch in the heater's supply, who is told what to pull:
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_heater \
//!     real_heat -- --ignored --nocapture
//! ```
//!
//! and `real_relay`, `real_thermocouple`, `real_line`, and `real_power` in
//! place of `real_heat`. `real_power` and `real_restart` want the heater's switch off.
//!
//! The E5CC's MV upper limit must be 5 % and its self-tuning off, both set on
//! its panel (`bench_e5cc` prints them). Each heats to 30 °C at most and gives
//! up above 45 °C. However it ends, it waits for the E5CC to say that it is
//! stopped. After a `kill -9`, or with the line unplugged, the E5CC runs on:
//! use the switch.

#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{
    Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, InstrumentLink, Request, SignalId,
    Snapshot,
};
use vc_config::{
    BENCH_HEATER_CONFIG, BENCH_HEATER_DEVICES, Catalogue, ResolvedBus, resolve, resolve_devices,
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
/// The E5CC's MV upper limit must be no more than this, in %: 8 s of full
/// output took the heater from 25 to 71 °C (2026-12-30).
const MOST_OUTPUT: f32 = 5.0;
/// Heating for this long must warm it by 1 °C.
const NO_HEAT: Duration = Duration::from_secs(40);
const LIMIT: Duration = Duration::from_secs(180);
/// Cool enough to see it heat.
const COOL: f32 = 25.0;
/// A wire is out, or back in, once its reading has been bad or good for this
/// long: a loose one flickers.
const STEADY: Duration = Duration::from_secs(5);
/// For a person to pull something or put it back.
const PERSON: Duration = Duration::from_secs(120);

struct Rig<B: IoBackend> {
    task: CyclicTask<B>,
    snap: Snapshot,
    /// On the real bus each cycle waits for its place on a 10 ms grid.
    real: bool,
    next: Instant,
    cycles: u32,
    /// Dropped without a word to the E5CC, as after a `kill -9`.
    leaving: bool,
    stopped: SignalId,
    stale: SignalId,
    contactor: SignalId,
}

fn heater_bus() -> ResolvedBus {
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    resolve("bus.toml", BENCH_HEATER_CONFIG, &catalogue).expect("bus file")
}

fn simulated() -> Rig<SimBackend> {
    let bus = heater_bus();
    Rig::new(SimBackend::new(&bus, true), &bus, false)
}

#[cfg(feature = "igh")]
fn real() -> Rig<vc_ethercat::IghBackend> {
    let bus = heater_bus();
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let igh = vc_ethercat::IghBackend::open(0, &bus, &catalogue).expect("open the bus");
    Rig::new(igh, &bus, true)
}

impl<B: IoBackend> Rig<B> {
    /// With the E5CC answering, stopped, and the controller off.
    fn new(backend: B, bus: &ResolvedBus, real: bool) -> Self {
        let devices = resolve_devices("devices.toml", BENCH_HEATER_DEVICES, bus).expect("devices");
        let description = describe_with_devices(bus, &devices);
        let signal = |name: &str| description.signal(name).expect("signal");
        let mut rig = Rig {
            stopped: signal("e5cc.status.stopped"),
            stale: signal("e5cc.stale.2"),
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
            self.next += CYCLE;
            sleep(self.next.saturating_duration_since(Instant::now()));
        }
    }

    /// By the cycles run.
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

    /// The E5CC says so itself, and lately.
    fn is_stopped(&self) -> bool {
        self.snap.is_on(self.stopped) && !self.snap.is_on(self.stale)
    }

    /// Too hot, or more output than the heater can take.
    fn check(&self) {
        let s = self.tc();
        assert!(s.temperature.is_none_or(|t| t < TOO_HOT), "{s:?}");
        // The simulated E5CC has no such limit.
        assert!(
            !self.real || s.power.is_none_or(|p| p <= MOST_OUTPUT + 0.05),
            "lower the MV upper limit: {s:?}"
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
        self.send(CONTACTOR, DeviceCommand::SwitchOn);
        let closed = self.until(Duration::from_secs(1), |r| {
            r.contactor() == ContactorState::On
        });
        assert!(closed, "{:?}", self.contactor());
        self.send(HEATER, DeviceCommand::SetTemperature(SETPOINT));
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
        if self.until(Duration::from_secs(5), Rig::is_stopped) {
            println!("the E5CC is stopped");
        } else {
            println!("THE E5CC DOES NOT SAY IT IS STOPPED: use the switch");
        }
        for _ in 0..3 {
            self.task
                .shutdown_step(CycleStats::default(), &mut self.snap);
            self.wait();
        }
    }
}

fn heats_to_30_and_stops<B: IoBackend>(mut rig: Rig<B>) {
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
    // Since when the output is near its limit, and the temperature then.
    let mut pushing: Option<(Duration, f32)> = None;
    let mut line = 0;
    while rig.time() - began < LIMIT {
        rig.step(None);
        rig.check();
        let s = rig.tc();
        assert_ne!(s.state, TemperatureState::Fault, "{s:?}");
        assert_ne!(s.state, TemperatureState::Off, "stopped by itself: {s:?}");
        let t = s.temperature.expect("a temperature");
        hottest = hottest.max(t);
        let power = s.power.unwrap_or(0.0);
        let now = rig.time() - began;
        if power < 0.8 * MOST_OUTPUT {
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
        if s.state == TemperatureState::AtTemperature
            && now > *settled.get_or_insert(now) + Duration::from_secs(10)
        {
            break;
        }
    }
    println!("settled after {settled:?}, hottest {hottest:.1} °C");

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
    println!("{s:?}, E5CC {:?}", rig.snap.instruments[0].link);
    assert_eq!(s.state, TemperatureState::Fault);
    // A loose thermocouple may read above the alarm before it reads nothing.
    let alarm = what == Pulled::Thermocouple && s.fault == Some(TemperatureFault::Alarm);
    assert!(
        alarm || s.fault == Some(TemperatureFault::IoInvalid),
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
            assert!(rig.is_stopped(), "the E5CC was not stopped");
            assert_eq!(s.power, Some(0.0));
            println!("the E5CC says that it is stopped, at 0 %");
        }
        // It cannot be told, so it runs on: the contactor cuts the heat.
        Pulled::Line => {
            assert_eq!(rig.snap.instruments[0].link, InstrumentLink::Lost);
            println!("the E5CC runs on by itself: look for its STOP light, which should be off");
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
    let back = rig.steady(|r| {
        r.tc().temperature.is_some() && r.snap.instruments[0].link == InstrumentLink::Answering
    });
    assert!(back, "not put back in {PERSON:?}");
    rig.check();
    let s = rig.tc();
    println!("back: {s:?}");
    assert!(
        rig.is_stopped(),
        "the E5CC was not stopped when it came back"
    );
    // Nothing starts by itself.
    assert_eq!((s.state, s.run), (TemperatureState::Fault, false));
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
    heats_to_30_and_stops(simulated());
}

#[test]
fn simulated_thermocouple_pulled() {
    let pull = play(FaultKind::InputError);
    pulled_while_heating(simulated(), Pulled::Thermocouple, pull);
}

#[test]
fn simulated_loose_thermocouple() {
    let pull = play(FaultKind::InputError);
    pulled_while_heating(simulated(), Pulled::Thermocouple, |rig, out| {
        for n in 0..20 {
            pull(rig, n % 2 == 0);
            rig.run(Duration::from_millis(130 + 70 * n));
        }
        pull(rig, out);
    });
}

#[test]
fn simulated_line_unplugged() {
    pulled_while_heating(simulated(), Pulled::Line, play(FaultKind::Silent));
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the heater's switch"]
fn real_heat() {
    heats_to_30_and_stops(real());
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the heater's switch"]
fn real_thermocouple_pulled() {
    let pull = ask("one wire of the THERMOCOUPLE at the E5CC");
    pulled_while_heating(real(), Pulled::Thermocouple, pull);
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the heater's switch"]
fn real_line_unplugged() {
    let pull = ask("one wire of the SERIAL LINE, 13 or 14, at the E5CC");
    pulled_while_heating(real(), Pulled::Line, pull);
}

/// Only listens: its instrument file has no output and no set-up, so nothing
/// is written to the E5CC.
#[cfg(feature = "igh")]
mod listen {
    use super::*;

    const FILE: &str = r#"
name = "E5CC-LISTEN"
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
[signal.mv]
register = 0x2004
type = "i16"
[signal.status]
register = 0x2407
type = "u16"
[signal.sp]
register = 0x2103
type = "i16"
"#;

    #[derive(Clone, Copy, Debug)]
    #[allow(dead_code)] // all of it is printed
    pub struct Heard {
        pub stopped: bool,
        pub ram_mode: bool,
        pub setpoint: f32,
        pub output: f32,
        pub temperature: f32,
    }

    pub struct Listener {
        task: CyclicTask<vc_ethercat::IghBackend>,
        snap: Snapshot,
        next: Instant,
        /// pv, mv, status, sp.
        signals: [SignalId; 4],
    }

    impl Listener {
        pub fn open() -> Result<Self, String> {
            let mut catalogue = Catalogue::builtin().map_err(|e| e.to_string())?;
            let added = catalogue.add_str("listen.toml", FILE);
            added.map_err(|e| e.to_string())?;
            let (slaves, _) = BENCH_HEATER_CONFIG
                .split_once("[[instrument]]")
                .ok_or("no instrument in the bus file")?;
            let text = format!(
                "{slaves}[[instrument]]\nname = \"e5cc\"\nport = \"com\"\naddress = 1\n\
                 type = \"E5CC-LISTEN\"\n"
            );
            let bus = resolve("bus.toml", &text, &catalogue).map_err(|e| e.to_string())?;
            let igh = vc_ethercat::IghBackend::open(0, &bus, &catalogue);
            let igh = igh.map_err(|e| e.to_string())?;
            let description = vc_io::describe(&bus);
            let id = |name: &str| description.signal(name).expect("signal");
            Ok(Listener {
                signals: ["e5cc.pv", "e5cc.mv", "e5cc.status", "e5cc.sp"].map(id),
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
            self.next += CYCLE;
            sleep(self.next.saturating_duration_since(Instant::now()));
        }

        /// What it says now; `None` while any of it is not known.
        pub fn heard(&self) -> Option<Heard> {
            let known = self.signals.iter().all(|s| self.snap.valid[s.index()]);
            let answers = self.snap.instruments[0].link == InstrumentLink::Answering;
            let [pv, mv, status, sp] = self.signals.map(|s| self.snap.raw[s.index()]);
            (known && answers).then_some(Heard {
                stopped: status >> 8 & 1 == 1,
                ram_mode: status >> 4 & 1 == 1,
                setpoint: sp as f32 / 10.0,
                output: mv as f32 / 10.0,
                temperature: pv as f32 / 10.0,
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

/// The E5CC in RUN with nobody there, as after a `kill -9`.
#[cfg(feature = "igh")]
fn leave_running() {
    let mut rig = real();
    let start = rig.tc().temperature.unwrap();
    assert!(start < SETPOINT, "let it cool below {SETPOINT} °C first");
    rig.heat();
    rig.run(Duration::from_millis(2500));
    let ran = !rig.is_stopped();
    rig.leaving = ran;
    drop(rig);
    assert!(ran, "it did not start");
}

/// The relay alone cuts the heat: it drops out while the E5CC, with nobody to
/// tell it to stop, goes on asking for output, and the heater cools.
#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the heater's switch"]
fn real_relay_cuts_the_heat() {
    // Nothing here panics: the E5CC must be stopped at the end.
    fn watched() -> Result<Vec<listen::Heard>, String> {
        // It writes no output, so the relay is off.
        let mut line = listen::Listener::open()?;
        let mut heard = Vec::new();
        for n in 0..=30 {
            let h = line.hear(Duration::from_secs(20))?;
            println!(
                "{:3} s  {:5.1} °C  {:5.1} %{}",
                2 * n,
                h.temperature,
                h.output,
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
    let cool = rig.until(Duration::from_secs(240), |r| {
        r.tc().temperature.is_some_and(|t| t < COOL)
    });
    assert!(cool, "did not cool: {:?}", rig.tc());
    println!(
        "{:?} °C: the relay should click ON now",
        rig.tc().temperature
    );
    rig.heat();
    let end = rig.time() + Duration::from_secs(60);
    while rig.tc().temperature.is_none_or(|t| t < COOL + 1.0) {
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
    // Ready when the E5CC says that it is stopped.
    drop(real());
    let heard = heard.expect("the E5CC's readings");
    // The heat already in it is out after 30 s.
    let late = &heard[15..];
    let asked = late.iter().map(|h| h.output).sum::<f32>() / late.len() as f32;
    let fell = late[0].temperature - late[late.len() - 1].temperature;
    println!("in the last 30 s: {asked:.1} % asked for, {fell:.1} °C cooler");
    assert!(late.iter().all(|h| !h.stopped), "the E5CC had stopped");
    // 2 % through a closed relay warms it by some 0.1 °C/s.
    assert!(asked >= 2.0, "too little output to tell");
    assert!(fell >= 0.3, "THE RELAY DOES NOT CUT THE HEAT");
}

/// Left in RUN, the E5CC is told to stop as soon as VacuumCore is back.
#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware"]
fn real_restart_stops_it() {
    leave_running();
    let began = Instant::now();
    // Ready when the E5CC says that it is stopped.
    let rig = real();
    let took = began.elapsed();
    println!(
        "stopped {took:.1?} after the start, {:.1?} of it on the bus",
        rig.time()
    );
    drop(rig);
    assert!(took < Duration::from_secs(10), "{took:?}");
}

/// The E5CC is left in RUN, as by a VacuumCore that was killed, and its power
/// is cycled with nobody writing to it. Then VacuumCore starts again.
#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench hardware, and a person at the E5CC's power"]
fn real_power_cycle_while_running() {
    // Nothing here panics: the E5CC must be stopped at the end.
    fn cycled() -> Result<[listen::Heard; 3], String> {
        let mut line = listen::Listener::open()?;
        let before = line.hear(Duration::from_secs(20))?;
        println!("left alone: {before:?}");
        println!(
            "\n>>> TURN THE E5CC'S POWER OFF now, and on again after some 3 s ({} s)\n",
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
    // Ready when the E5CC says that it is stopped.
    drop(real());
    let [before, first, later] = heard.expect("the power cycle");
    assert!(!before.stopped, "it stopped when VacuumCore went away");
    println!(
        "RESULT: after a power cycle the E5CC {}, set to {} °C",
        match (first.stopped, later.stopped) {
            (true, true) => "stays stopped",
            (false, false) => "RUNS AGAIN by itself",
            _ => "changed its mind: see above",
        },
        later.setpoint
    );
}
