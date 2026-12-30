//! The E5CC on the EL6021's line, with no device (Goal 17 step 17.2a).
//! Ignored by default; run on the target, with the heater's power off:
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_e5cc \
//!     -- --ignored --test-threads 1 --nocapture
//! ```
//!
//! The controller is told STOP and is never started. `E5CC_BAUD` names
//! another baud rate than the bus file's; the terminal and the E5CC must
//! have been set to it.

#![cfg(feature = "igh")]
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::fmt::Write as _;
use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{Command, CycleStats, InstrumentLink, Request, SignalId, Snapshot};
use vc_config::{BENCH_HEATER_CONFIG, Catalogue, resolve};
use vc_ethercat::IghBackend;
use vc_io::describe;
use vc_rt::CyclicTask;

/// How it stands, and the settings that decide what it does, by their addresses in
/// two-byte mode (H175, section 5-1). As the instrument sends them: whole
/// numbers without their decimal point.
const SETTINGS: [(&str, u16); 37] = [
    ("temperature", 0x2000),
    ("status_low", 0x2001),
    ("status_high", 0x2407),
    ("output", 0x2004),
    ("set_point", 0x2103),
    ("input_type", 0x2c00),
    ("fahrenheit", 0x2c01),
    ("input_shift", 0x2723),
    ("input_slope", 0x2718),
    ("sp_upper_limit", 0x2d0f),
    ("sp_lower_limit", 0x2d10),
    ("sp_ramp", 0x270d),
    ("pid_not_on_off", 0x2d14),
    ("self_tuning", 0x2d15),
    ("heating_and_cooling", 0x2d11),
    ("direct_operation", 0x2d12),
    ("proportional_band", 0x2a00),
    ("integral_time", 0x2a01),
    ("derivative_time", 0x2a02),
    ("control_period", 0x2708),
    ("mv_at_stop", 0x270f),
    ("mv_at_pv_error", 0x2711),
    ("mv_upper_limit", 0x2a05),
    ("mv_lower_limit", 0x2a06),
    ("control_output_1", 0x2e06),
    ("auxiliary_output_1", 0x2e10),
    ("auxiliary_output_2", 0x2e11),
    ("alarm_1_type", 0x2f00),
    ("alarm_1_latch", 0x2f01),
    ("alarm_1_hysteresis", 0x2f02),
    ("alarm_1_value", 0x2104),
    ("alarm_1_upper", 0x2105),
    ("alarm_1_lower", 0x2106),
    ("alarm_2_type", 0x2f03),
    ("alarm_2_latch", 0x2f04),
    ("alarm_2_hysteresis", 0x2f05),
    ("alarm_2_value", 0x2107),
];

const CYCLE: Duration = Duration::from_millis(10);

struct Rig {
    task: CyclicTask<IghBackend>,
    snap: Snapshot,
    /// Every signal of the E5CC, by name.
    signals: Vec<(String, SignalId)>,
    next: Instant,
}

impl Rig {
    fn open() -> Self {
        Self::with(
            BENCH_HEATER_CONFIG,
            Catalogue::builtin().expect("built-in catalogue"),
        )
    }

    fn with(text: &str, catalogue: Catalogue) -> Self {
        let mut text = text.to_owned();
        if let Ok(baud) = std::env::var("E5CC_BAUD") {
            text = text.replace("baud = 9600", &format!("baud = {baud}"));
        }
        let bus = resolve("bench-heater.toml", &text, &catalogue).expect("bus file");
        let igh = IghBackend::open(0, &bus, &catalogue).expect("open the bus");
        let description = describe(&bus);
        let signals = bus.signals.iter().map(|s| s.name.to_string());
        let signals = signals
            .filter(|name| name.starts_with("e5cc."))
            .map(|name| (name.clone(), description.signal(&name).expect("signal")))
            .collect();
        Rig {
            snap: Snapshot::for_description(&description),
            task: CyclicTask::new(igh, &bus, 100.0),
            signals,
            next: Instant::now(),
        }
    }

    fn step(&mut self) {
        self.command(None);
    }

    fn command(&mut self, command: Option<Command>) {
        self.task.step(
            command.into_iter().map(Request::from),
            CycleStats::default(),
            &mut self.snap,
            &mut vc_api::Discard,
        );
        self.next += CYCLE;
        sleep(self.next.saturating_duration_since(Instant::now()));
    }

    fn id(&self, name: &str) -> SignalId {
        let found = self.signals.iter().find(|(n, _)| n == name);
        found.expect(name).1
    }

    fn print(&self) {
        for (name, id) in &self.signals {
            let n = id.index();
            let valid = if self.snap.valid[n] {
                ""
            } else {
                "  NOT VALID"
            };
            println!("  {name:28} {:>8}{valid}", self.snap.eng[n]);
        }
        println!("  {:?}", self.snap.instruments[0]);
        println!("  {:?}", self.snap.ports[0]);
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        for _ in 0..3 {
            self.task
                .shutdown_step(CycleStats::default(), &mut self.snap);
            sleep(CYCLE);
        }
    }
}

#[test]
#[ignore = "needs the bench hardware"]
fn the_e5cc_answers_and_stays_stopped() {
    let mut rig = Rig::open();
    let give_up = Instant::now() + Duration::from_secs(20);
    while rig.snap.instruments[0].link != InstrumentLink::Answering {
        if Instant::now() > give_up {
            rig.print();
            panic!("no answer from the E5CC");
        }
        rig.step();
    }
    // Every read has come round.
    for _ in 0..600 {
        rig.step();
    }
    let pv = rig.id("e5cc.pv").index();
    let before = rig.snap.instruments[0];
    let mut rounds = Vec::new();
    for cycle in 0..2000 {
        rig.step();
        let ms = rig.snap.instruments[0].round.as_nanos() / 1_000_000;
        if rounds.last() != Some(&ms) {
            rounds.push(ms);
        }
        if cycle % 500 == 0 {
            println!("pv {} °C, valid {}", rig.snap.eng[pv], rig.snap.valid[pv]);
        }
    }
    let polls = rig.snap.instruments[0].polls - before.polls;
    println!("{polls} requests in 20 s; between temperatures, ms: {rounds:?}");
    rig.print();
    assert!(rig.snap.valid[pv], "the temperature is not valid");
    assert!(rig.snap.is_on(rig.id("e5cc.status.stopped")), "not stopped");
    assert_eq!(rig.snap.eng[rig.id("e5cc.decimal_point").index()], 1.0);
    let s = rig.snap.instruments[0];
    assert_eq!((s.timeouts, s.crc_errors, s.malformed), (0, 0, 0));
    assert_eq!(s.exceptions, [0; 5]);
}

/// Nothing is written: the instrument file here has no output and no set-up.
#[test]
#[ignore = "needs the bench hardware"]
fn the_settings_of_the_e5cc() {
    let mut file = "name = \"E5CC-SETTINGS\"\nprotocol = [\"modbus-rtu\"]\n".to_owned();
    for (_, register) in SETTINGS {
        writeln!(
            file,
            "[[read]]\nregister = {register}\ncount = 1\nevery_ms = 10000"
        )
        .unwrap();
    }
    for (name, register) in SETTINGS {
        writeln!(
            file,
            "[signal.{name}]\nregister = {register}\ntype = \"i16\""
        )
        .unwrap();
    }
    let mut catalogue = Catalogue::builtin().expect("built-in catalogue");
    catalogue
        .add_str("settings.toml", &file)
        .expect("instrument file");
    let (slaves, _) = BENCH_HEATER_CONFIG.split_once("[[instrument]]").unwrap();
    let bus = format!(
        "{slaves}[[instrument]]\nname = \"e5cc\"\nport = \"com\"\naddress = 1\n\
         type = \"E5CC-SETTINGS\"\n"
    );
    let mut rig = Rig::with(&bus, catalogue);
    for _ in 0..1200 {
        rig.step();
    }
    for (name, register) in SETTINGS {
        let n = rig.id(&format!("e5cc.{name}")).index();
        let valid = if rig.snap.valid[n] { "" } else { "  NOT READ" };
        println!("  {register:04x} {name:22} {:>6}{valid}", rig.snap.raw[n]);
    }
    let high = rig.snap.raw[rig.id("e5cc.status_high").index()];
    println!(
        "  RAM write mode {}, stopped {}, writing on {}",
        high >> 4 & 1,
        high >> 8 & 1,
        high >> 9 & 1
    );
    println!("  {:?}", rig.snap.instruments[0]);
    assert_eq!(rig.snap.instruments[0].link, InstrumentLink::Answering);
}

/// The set point is written with the controller stopped, which it must stay
/// throughout. One above the highest set point on the E5CC is refused by it.
#[test]
#[ignore = "needs the bench hardware"]
fn a_set_point_is_taken_and_one_too_high_is_refused() {
    let mut rig = Rig::open();
    let id = |rig: &Rig, name: &str| rig.id(&format!("e5cc.{name}"));
    let (sp, seen) = (id(&rig, "sp"), id(&rig, "internal_sp").index());
    let (stopped, mv) = (id(&rig, "status.stopped"), id(&rig, "mv").index());
    let give_up = Instant::now() + Duration::from_secs(20);
    while !(rig.snap.is_on(stopped) && rig.snap.valid[seen]) {
        assert!(Instant::now() < give_up, "no answer, or not stopped");
        rig.step();
    }
    let mut wrong = None;
    for (value, expected) in [(30.0, 30.0), (45.5, 45.5), (61.0, 45.5), (0.0, 0.0)] {
        let refused = |rig: &Rig| rig.snap.instruments[0].exceptions.iter().sum::<u32>();
        let before = refused(&rig);
        rig.command(Some(Command::SetAnalog { signal: sp, value }));
        for _ in 0..200 {
            rig.step();
            assert!(rig.snap.is_on(stopped), "it left STOP");
            assert_eq!(rig.snap.eng[mv], 0.0, "it has an output");
        }
        let (now, refusals) = (rig.snap.eng[seen], refused(&rig) - before);
        println!("set {value} °C: the E5CC has {now} °C, {refusals} refused");
        // Go on to 0.0 whatever comes: it is what is left behind.
        if (now - expected).abs() > 0.05 || (refusals > 0) != (value > 60.0) {
            wrong.get_or_insert((value, now, refusals));
        }
    }
    rig.print();
    assert_eq!(wrong, None);
}
