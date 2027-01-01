//! The Omega CN16DPT on the EL6021's line (Goal 24): read and never written
//! (step 24.2), and by `it_takes_a_set_point_run_and_stop` written with no heat
//! (step 24.6). Ignored by default; run on the target, with the heater's
//! switch off:
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_cnpt \
//!     the_settings -- --ignored --nocapture
//! ```
//!
//! and `the_reads_of_the_catalogue` or `who_answers` in place of `the_settings`, the second to look for its address.
//! `CNPT_ADDRESS` names another address than 1. `CNPT_BAUD` and `CNPT_FRAME`
//! name another line than 9600 8E1; the terminal must have been set to it.
//!
//! But for that one, the instrument files made here have no output and no set-up,
//! so nothing is written to the controller. The passwords of its menus are not read.

#![cfg(feature = "igh")]
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::fmt::Write as _;
use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{Command, CycleStats, InstrumentLink, OutputMode, Request, SignalId, Snapshot};
use vc_config::{BENCH_HEATER_CONFIG, BENCH_OMEGA_CONFIG, Catalogue, ResolvedBus, resolve};
use vc_ethercat::IghBackend;
use vc_io::describe;
use vc_rt::CyclicTask;

const CYCLE: Duration = Duration::from_millis(10);
/// Quiet after an answer, in ms, that keeps one read after another under 10
/// requests a second.
const SLOW: u32 = 60;
/// The type VacuumCore uses.
const CNPT: &str = include_str!("../../../catalog/omega/cnpt.toml");

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// One register.
    Word,
    /// A whole number over two, the upper half first.
    Long,
    Float,
}
use Kind::{Float as F, Long as L, Word as W};

/// Its state and its settings, by their addresses in Omega's manual M5458,
/// section 3.1.
const SETTINGS: &[(&str, u16, Kind)] = &[
    ("device_id", 0x0200, L),
    ("version", 0x0202, L),
    ("system_status", 0x0204, L),
    ("hardware_version", 0x0208, L),
    ("temperature", 0x0210, F),
    ("digital_input", 0x021e, W),
    ("set_point_1_now", 0x0220, F),
    ("set_point_2_now", 0x0222, F),
    ("control_set_point", 0x0224, F),
    ("peak", 0x0226, F),
    ("valley", 0x0228, F),
    ("pid_output", 0x022a, F),
    ("input_valid", 0x022c, W),
    ("alarm_state", 0x022d, W),
    ("ramp_soak_state", 0x022e, W),
    ("output_1_state", 0x0230, W),
    ("output_2_state", 0x0231, W),
    ("output_3_state", 0x0232, W),
    ("run_mode", 0x0240, W),
    ("decimal_position", 0x0248, W),
    ("units", 0x0249, W),
    ("normal_color", 0x024a, W),
    ("brightness", 0x024b, W),
    ("display_rounding", 0x024e, F),
    ("calibration_type", 0x0250, W),
    ("ice_point_offset", 0x0258, F),
    ("cal_1_point_offset", 0x025a, F),
    ("cal_2_point_offset", 0x025c, F),
    ("cal_2_point_gain", 0x025e, F),
    ("ramp_soak_mode", 0x0260, W),
    ("ramp_soak_profile", 0x0261, W),
    ("input_sensor", 0x0282, W),
    ("thermocouple_type", 0x0283, W),
    ("tare_mode", 0x028d, W),
    ("filter", 0x028f, W),
    ("adaptive_tuning", 0x02a0, W),
    ("pid_action", 0x02a1, W),
    ("autotune_timeout_ms", 0x02a2, L),
    ("pid_p", 0x02a4, F),
    ("pid_i", 0x02a6, F),
    ("pid_d", 0x02a8, F),
    ("output_low_limit", 0x02aa, F),
    ("output_high_limit", 0x02ac, F),
    ("pid_max_rate", 0x02ae, F),
    ("no_run_at_power_on", 0x02c0, W),
    ("no_run_from_oper", 0x02c1, W),
    ("set_point_low_limit", 0x02c2, F),
    ("set_point_high_limit", 0x02c4, F),
    ("loop_break_enable", 0x02c6, W),
    ("loop_break_time_ms", 0x02c8, L),
    ("open_circuit_enable", 0x02ca, W),
    ("init_password_on", 0x02d0, W),
    ("program_password_on", 0x02d4, W),
    ("set_point_1_mode", 0x02e0, W),
    ("set_point_1_stored", 0x02e2, F),
    ("set_point_2_mode", 0x02e8, W),
    ("set_point_2_stored", 0x02ea, F),
    ("set_point_2_deviation", 0x02ec, F),
    ("remote_sp_range", 0x03d0, W),
    ("remote_sp_enable", 0x03d2, W),
    ("output_1_hardware", 0x0400, W),
    ("output_1_mode", 0x0401, W),
    ("output_1_on_off_action", 0x0402, W),
    ("output_1_set_point", 0x0403, W),
    ("output_1_cycle", 0x0404, F),
    ("output_1_deadband", 0x0406, F),
    ("output_1_range", 0x0408, W),
    ("output_1_retran_read_1", 0x040a, F),
    ("output_1_retran_out_1", 0x040c, F),
    ("output_1_retran_read_2", 0x040e, F),
    ("output_1_retran_out_2", 0x0410, F),
    ("output_2_hardware", 0x0420, W),
    ("output_2_mode", 0x0421, W),
    ("output_2_on_off_action", 0x0422, W),
    ("output_2_set_point", 0x0423, W),
    ("output_2_cycle", 0x0424, F),
    ("output_2_deadband", 0x0426, F),
    ("output_2_range", 0x0428, W),
    ("output_2_retran_read_1", 0x042a, F),
    ("output_2_retran_out_1", 0x042c, F),
    ("output_2_retran_read_2", 0x042e, F),
    ("output_2_retran_out_2", 0x0430, F),
    ("output_3_hardware", 0x0440, W),
    ("output_3_mode", 0x0441, W),
    ("alarm_1_state", 0x0500, W),
    ("alarm_1_type", 0x0501, W),
    ("alarm_1_mode", 0x0502, W),
    ("alarm_1_color", 0x0503, W),
    ("alarm_1_high_high", 0x0504, W),
    ("alarm_1_latch", 0x0505, W),
    ("alarm_1_contact", 0x0506, W),
    ("alarm_1_at_power_on", 0x0507, W),
    ("alarm_1_low", 0x0508, F),
    ("alarm_1_high", 0x050a, F),
    ("alarm_1_dev_low", 0x050c, F),
    ("alarm_1_dev_high", 0x050e, F),
    ("alarm_1_hh_offset", 0x0510, F),
    ("alarm_1_on_delay", 0x0512, F),
    ("alarm_1_off_delay", 0x0514, F),
    ("alarm_2_state", 0x0520, W),
    ("alarm_2_type", 0x0521, W),
    ("alarm_2_mode", 0x0522, W),
    ("alarm_2_color", 0x0523, W),
    ("alarm_2_high_high", 0x0524, W),
    ("alarm_2_latch", 0x0525, W),
    ("alarm_2_contact", 0x0526, W),
    ("alarm_2_at_power_on", 0x0527, W),
    ("alarm_2_low", 0x0528, F),
    ("alarm_2_high", 0x052a, F),
    ("alarm_2_dev_low", 0x052c, F),
    ("alarm_2_dev_high", 0x052e, F),
    ("alarm_2_hh_offset", 0x0530, F),
    ("alarm_2_on_delay", 0x0532, F),
    ("alarm_2_off_delay", 0x0534, F),
    ("excitation", 0x05c0, W),
    ("annunciator_1", 0x05e1, W),
    ("annunciator_2", 0x05e5, W),
    ("serial_protocol", 0x0640, W),
    ("serial_address", 0x064d, W),
    ("serial_modbus_mode", 0x064e, W),
    ("serial_232_485", 0x0650, W),
    ("serial_baud", 0x0651, W),
    ("serial_parity", 0x0652, W),
    ("serial_data_bits", 0x0653, W),
    ("serial_stop_bits", 0x0654, W),
];

struct Rig {
    bus: ResolvedBus,
    task: CyclicTask<IghBackend>,
    snap: Snapshot,
    next: Instant,
}

impl Rig {
    /// The bench's bus with instruments of the type in `file` at `addresses`.
    /// with `gap_ms` of quiet after each answer.
    fn open(file: &str, addresses: &[u8], gap_ms: u32) -> Self {
        let mut catalogue = Catalogue::builtin().expect("built-in catalogue");
        catalogue.add_str("cnpt.toml", file).expect("instrument");
        let (slaves, _) = BENCH_HEATER_CONFIG.split_once("[[instrument]]").unwrap();
        let var = |name: &str, default: &str| std::env::var(name).unwrap_or(default.to_owned());
        let mut text = slaves
            .replace(
                "baud = 9600",
                &format!("baud = {}", var("CNPT_BAUD", "9600")),
            )
            .replace(
                "frame = \"8E1\"",
                &format!(
                    "gap_ms = {gap_ms}\nframe = \"{}\"",
                    var("CNPT_FRAME", "8E1")
                ),
            );
        for a in addresses {
            write!(
                text,
                "[[instrument]]\nname = \"a{a}\"\nport = \"com\"\naddress = {a}\ntype = \"CNPT-READ\"\n"
            )
            .unwrap();
        }
        Self::on(&text, &catalogue)
    }

    fn on(text: &str, catalogue: &Catalogue) -> Self {
        let bus = resolve("bench-cnpt.toml", text, catalogue).expect("bus file");
        let igh = IghBackend::open(0, &bus, catalogue).expect("open the bus");
        Rig {
            snap: Snapshot::for_description(&describe(&bus)),
            task: CyclicTask::new(igh, &bus, 100.0),
            bus,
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

    fn word(&self, name: &str) -> Option<u16> {
        let n = self.bus.signals.iter().position(|s| s.name == name);
        let n = n.expect("signal");
        self.snap.valid[n].then_some(self.snap.raw[n] as u16)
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

/// An instrument file that reads each of `items` once, by itself.
fn read_once(items: &[(&str, u16, Kind)]) -> String {
    let mut file = "name = \"CNPT-READ\"\nprotocol = [\"modbus-rtu\"]\n".to_owned();
    for (_, register, kind) in items {
        let count = if *kind == W { 1 } else { 2 };
        writeln!(
            file,
            "[[read]]\nregister = {register}\ncount = {count}\nevery_ms = 600000"
        )
        .unwrap();
    }
    for (name, register, kind) in items {
        writeln!(
            file,
            "[signal.{name}]\nregister = {register}\ntype = \"u16\""
        )
        .unwrap();
        if *kind != W {
            let low = register + 1;
            writeln!(
                file,
                "[signal.{name}_low]\nregister = {low}\ntype = \"u16\""
            )
            .unwrap();
        }
    }
    file
}

#[test]
#[ignore = "needs the bench hardware"]
fn who_answers() {
    let addresses: Vec<u8> = (1..=32).collect();
    let mut rig = Rig::open(&read_once(&SETTINGS[..1]), &addresses, SLOW);
    for _ in 0..2500 {
        rig.step();
    }
    let mut found = 0;
    for (a, s) in addresses.iter().zip(rig.snap.instruments.iter()) {
        let heard = s.crc_errors + s.malformed + s.exceptions.iter().sum::<u32>();
        if s.link == InstrumentLink::Answering || heard > 0 {
            println!("address {a}: {s:?}");
            found += 1;
        }
    }
    println!("requests to address 1: {:?}", rig.snap.instruments[0]);
    println!("{:?}", rig.snap.ports[0]);
    assert!(found > 0, "nobody answers at 1 to 32");
}

#[test]
#[ignore = "needs the bench hardware"]
fn the_settings() {
    let address = std::env::var("CNPT_ADDRESS").map_or(1, |a| a.parse().expect("address"));
    let mut rig = Rig::open(&read_once(SETTINGS), &[address], SLOW);
    // Two seconds for the bus, then up to 0.2 s for each.
    for _ in 0..200 + SETTINGS.len() * 20 {
        rig.step();
        let read = |s: usize| rig.snap.valid[s];
        if rig.bus.ports[0].instruments[0]
            .inputs
            .iter()
            .all(|i| read(i.signal))
        {
            break;
        }
        let s = &rig.snap.instruments[0];
        if s.polls > 8 && s.link != InstrumentLink::Answering {
            println!("  {s:?}\n  {:?}", rig.snap.ports[0]);
            panic!("no answer at address {address}");
        }
    }
    for (name, register, kind) in SETTINGS {
        let high = rig.word(&format!("a{address}.{name}"));
        let value = if *kind == W {
            high.map(|v| v.to_string())
        } else {
            let low = rig.word(&format!("a{address}.{name}_low"));
            high.zip(low).map(|(h, l)| {
                let bits = u32::from(h) << 16 | u32::from(l);
                match kind {
                    F => format!("{} ({bits:#010x})", f32::from_bits(bits)),
                    _ => format!("{bits} ({bits:#010x})"),
                }
            })
        };
        let value = value.unwrap_or("NOT READ".into());
        println!("  {register:04x} {name:24} {value}");
    }
    println!("  {:?}", rig.snap.instruments[0]);
    println!("  {:?}", rig.snap.ports[0]);
    assert_eq!(rig.snap.instruments[0].link, InstrumentLink::Answering);
}

/// `catalog/omega/cnpt.toml` with its outputs cut out, for 20 s, at the pace
/// it asks for.
#[test]
#[ignore = "needs the bench hardware"]
fn the_reads_of_the_catalogue() {
    let (reads, outputs) = CNPT
        .split_once("[signal.sp]")
        .expect("its outputs come last");
    assert!(!reads.contains("direction") && outputs.contains("direction"));
    let file = reads.replace("name = \"CNPT\"", "name = \"CNPT-READ\"");
    let mut rig = Rig::open(&file, &[1], 5);
    let signal = |rig: &Rig, name: &str| {
        let name = format!("a1.{name}");
        rig.bus
            .signals
            .iter()
            .position(|s| s.name == name)
            .expect("signal")
    };
    let start = Instant::now();
    while rig.snap.instruments[0].link != InstrumentLink::Answering {
        assert!(start.elapsed() < Duration::from_secs(10), "no answer");
        rig.step();
    }
    for _ in 0..200 {
        rig.step();
    }
    let before = rig.snap.instruments[0];
    let stale = [1, 2, 3, 4].map(|n| signal(&rig, &format!("stale.{n}")));
    let (mut rounds, mut late) = (Vec::new(), 0);
    for _ in 0..2000 {
        rig.step();
        rounds.push(rig.snap.instruments[0].round.as_nanos() / 1_000_000);
        late += u32::from(stale.iter().any(|n| rig.snap.raw[*n] != 0));
    }
    let after = rig.snap.instruments[0];
    println!(
        "{} requests in 20 s; between temperatures {} to {} ms; {late} cycles with a stale read",
        after.polls - before.polls,
        rounds.iter().min().unwrap(),
        rounds.iter().max().unwrap()
    );
    for (n, s) in rig.bus.signals.iter().enumerate() {
        if s.name.starts_with("a1.") {
            println!(
                "  {:26} {:>9} valid {}",
                s.name, rig.snap.eng[n], rig.snap.valid[n]
            );
        }
    }
    println!("  {after:?}");
    assert_eq!(late, 0);
    assert_eq!(
        (after.timeouts, after.crc_errors, after.malformed),
        (0, 0, 0)
    );
    assert_eq!(after.exceptions, [0; 5]);
    assert!(rig.snap.valid[signal(&rig, "pv")]);
}

/// The Omega as VacuumCore uses it, with no device. The contactor's output is
/// never switched on here, so the heater has no power, whatever the Omega does.
struct Told {
    rig: Rig,
    /// Dropped without a word to the Omega, as after a `kill -9`.
    leaving: bool,
}

impl Told {
    fn open() -> Self {
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        Self::on_the(Rig::on(BENCH_OMEGA_CONFIG, &catalogue))
    }

    /// With set point 1 (`0x0220`) as one more output, `shown`, read back as
    /// `set_point_1`, and the stored one read as `stored`.
    fn open_with_set_point_1() -> Self {
        let file = include_str!("../../../catalog/omega/cnpt.toml");
        let mut text = file.to_owned();
        for (was, is) in [
            ("name = \"CNPT\"", "name = \"SHOWN\""),
            // No more than 10 requests a second.
            ("every_ms = 250", "every_ms = 500"),
            (
                "register = 0x0224\ncount = 10",
                "register = 0x0220\ncount = 14",
            ),
            (
                "[signal.pv]",
                "[[read]]\nregister = 0x02e2\ncount = 2\nevery_ms = 1000\n\n[signal.pv]",
            ),
        ] {
            assert_eq!(text.matches(was).count(), 1, "{was}");
            text = text.replace(was, is);
        }
        for (name, register, more) in [
            ("set_point_1", "0x0220", ""),
            ("stored", "0x02e2", ""),
            (
                "shown",
                "0x0220",
                "direction = \"output\"\nrefresh_ms = 5000\n",
            ),
        ] {
            text += &format!(
                "\n[signal.{name}]\n{more}register = {register}\ntype = \"f32\"\n\
                 scale = {{ step = 0.01, unit = \"°C\" }}\n"
            );
        }
        let mut catalogue = Catalogue::builtin().expect("built-in catalogue");
        catalogue.add_str("shown.toml", &text).expect("the file");
        let (real, _) = BENCH_OMEGA_CONFIG
            .split_once("# Simulator only.")
            .expect("its simulator's part");
        let bus = real.replace("type = \"CNPT\"", "type = \"SHOWN\"");
        assert_ne!(bus, real);
        Self::on_the(Rig::on(&bus, &catalogue))
    }

    fn on_the(rig: Rig) -> Self {
        let mut told = Told {
            rig,
            leaving: false,
        };
        let ready = told.until(20.0, |t| t.on("status.stopped") && t.valid("internal_sp"));
        assert!(ready, "no answer, or not stopped");
        told
    }

    fn signal(&self, name: &str) -> usize {
        let name = format!("cnpt.{name}");
        let mut all = self.rig.bus.signals.iter();
        all.position(|s| s.name == name).expect("signal")
    }

    fn id(&self, name: &str) -> SignalId {
        SignalId(u16::try_from(self.signal(name)).unwrap())
    }

    fn valid(&self, name: &str) -> bool {
        self.rig.snap.valid[self.signal(name)]
    }

    fn eng(&self, name: &str) -> f32 {
        self.rig.snap.eng[self.signal(name)]
    }

    /// On, and lately so.
    fn on(&self, name: &str) -> bool {
        self.valid(name) && self.rig.snap.raw[self.signal(name)] != 0
    }

    fn set(&mut self, value: f32) {
        self.write("sp", value);
    }

    fn write(&mut self, name: &str, value: f32) {
        let signal = self.id(name);
        self.rig.command(Some(Command::SetAnalog { signal, value }));
    }

    fn run(&mut self, on: bool) {
        let signal = self.id("run");
        let mode = OutputMode::Manual { on };
        self.rig.command(Some(Command::SetDigital { signal, mode }));
    }

    fn step(&mut self) {
        self.rig.step();
        let contactor = self.rig.bus.signal("do.ch6").expect("contactor");
        assert_eq!(self.rig.snap.raw[contactor], 0, "the contactor is on");
    }

    fn wait(&mut self, seconds: f32) {
        for _ in 0..(seconds * 100.0) as u32 {
            self.step();
        }
    }

    fn until(&mut self, seconds: f32, done: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..(seconds * 100.0) as u32 {
            if done(self) {
                return true;
            }
            self.step();
        }
        done(self)
    }

    fn set_points(&self) -> String {
        format!("its PID uses {:.2}", self.eng("internal_sp"))
    }

    fn refused(&self) -> u32 {
        self.rig.snap.instruments[0].exceptions.iter().sum()
    }
}

impl Drop for Told {
    /// Also after a panic.
    fn drop(&mut self) {
        if self.leaving {
            return;
        }
        self.run(false);
        // What was read before the stop does not count.
        for _ in 0..150 {
            self.rig.step();
        }
        if self.on("status.stopped") {
            println!("the Omega is stopped");
        } else {
            println!("THE OMEGA DOES NOT SAY IT IS STOPPED: keep the heater's switch off");
        }
    }
}

/// Set points, run, and stop, with the heater's switch off and its contactor
/// open. The output is looked at while it runs: with the temperature standing
/// still under the set point it must climb with the PID's integral, and a drop
/// every 5 s would be the refresh of "run" starting the PID over.
#[test]
#[ignore = "needs the bench hardware, with the heater's switch off"]
fn it_takes_a_set_point_run_and_stop() {
    let mut omega = Told::open();
    println!(
        "{:.2} °C, run mode {}",
        omega.eng("pv"),
        omega.eng("run_mode")
    );
    for value in [30.0, 45.5] {
        omega.set(value);
        let taken = omega.until(3.0, |o| (o.eng("internal_sp") - value).abs() < 0.01);
        println!("set {value}: {}", omega.set_points());
        assert!(taken);
    }
    let before = omega.refused();
    omega.set(61.0);
    omega.wait(3.0);
    println!(
        "set 61, above its limit of 60: {}, {} refused",
        omega.set_points(),
        omega.refused() - before
    );
    assert!(!omega.on("status.alarm_1"), "alarm 1 is on");

    let aim = omega.eng("pv") + 1.0;
    omega.set(aim);
    omega.wait(2.0);
    omega.run(true);
    assert!(omega.until(3.0, |o| o.on("status.running")), "not running");
    // It must control to what it was told, and not to its stored set point.
    let follows = omega.until(3.0, |o| (o.eng("internal_sp") - aim).abs() < 0.02);
    println!("running, told {aim:.2}: {}", omega.set_points());
    assert!(follows, "it does not run at the set point it was given");
    let mut last = 0.0;
    let mut drops = 0;
    for half in 0..44 {
        omega.wait(0.5);
        let (mv, pv) = (omega.eng("mv"), omega.eng("pv"));
        println!("  {:4.1} s  {pv:6.2} °C  {mv:5.2} %", f64::from(half) / 2.0);
        assert!(mv <= 5.05, "more than its limit");
        drops += u32::from(mv < last - 0.3);
        last = mv;
    }
    println!("the output dropped {drops} times");

    omega.run(false);
    let asked = Instant::now();
    assert!(omega.until(3.0, |o| o.on("status.stopped") && o.eng("mv") == 0.0));
    println!("stopped, 0 % read back after {:.2?}", asked.elapsed());

    // Left in run, as by a VacuumCore that was killed.
    omega.run(true);
    assert!(omega.until(3.0, |o| o.on("status.running")), "not running");
    omega.leaving = true;
    drop(omega);
    let again = Instant::now();
    let omega = Told::open();
    println!("told to stop {:.1?} after the next start", again.elapsed());
    let s = omega.rig.snap.instruments[0];
    println!("{s:?}");
    assert_eq!((s.timeouts, s.crc_errors, s.malformed), (0, 0, 0));
}

/// What its output is with the temperature standing still at, and under, its
/// distance from the set point: P alone would give nothing at or above it.
/// With the heater's switch off and its contactor open.
#[test]
#[ignore = "needs the bench hardware, with the heater's switch off"]
fn what_its_output_is_made_of() {
    let mut omega = Told::open();
    let pv = omega.eng("pv");
    println!("{pv:.2} °C");
    // The first twice: again at the end, after a stop.
    for (n, below) in [0.0, 2.0, 4.0, 6.0, 0.0].into_iter().enumerate() {
        if n == 4 {
            omega.run(false);
            assert!(omega.until(3.0, |o| o.on("status.stopped")));
            println!("stopped, and started again");
        }
        omega.set(pv - below);
        let used = omega.until(3.0, |o| (o.eng("internal_sp") - pv + below).abs() < 0.02);
        assert!(used, "{}", omega.set_points());
        omega.run(true);
        // It gives nothing for its first 7 s or so.
        omega.wait(if n % 4 == 0 { 14.0 } else { 6.0 });
        let (mut mv, mut error) = (0.0, 0.0);
        for _ in 0..8 {
            omega.wait(0.5);
            mv += omega.eng("mv") / 8.0;
            error += (omega.eng("internal_sp") - omega.eng("pv")) / 8.0;
        }
        println!("set point {error:+.2} °C from the temperature: {mv:.2} %");
        assert!(mv <= 5.05, "more than its limit");
    }
}

/// Which of its set points its display shows: a person reads it. The two that
/// can be written get different numbers, and neither is the stored one. It showed
/// the stored one throughout (2026-12-31).
fn two_set_points(run: bool) {
    let mut omega = Told::open_with_set_point_1();
    assert!(omega.until(5.0, |o| o.valid("stored") && o.valid("set_point_1")));
    // Set point 1 is 0 by now: an output is written at the start.
    let stored = omega.eng("stored");
    for (control, shown) in [(30.0, 33.0), (31.0, 36.0)] {
        omega.set(control);
        omega.write("shown", shown);
        omega.run(run);
        println!("\n>>> READ THE DISPLAY'S LOWER LINE: {shown:.1}, {control:.1}, or {stored:.1}?");
        omega.wait(3.0);
        // Through refreshes of both.
        for _ in 0..4 {
            omega.wait(4.0);
            println!(
                "  its PID uses {:.1}, set point 1 is {:.1}, stored {:.1}, run mode {}, {:.1} %",
                omega.eng("internal_sp"),
                omega.eng("set_point_1"),
                omega.eng("stored"),
                omega.eng("run_mode"),
                omega.eng("mv")
            );
            assert_eq!(omega.on("status.running"), run);
            assert!((omega.eng("internal_sp") - control).abs() < 0.02);
            assert!((omega.eng("set_point_1") - shown).abs() < 0.02);
            assert!((omega.eng("stored") - stored).abs() < 0.02, "STORED");
        }
    }
    omega.run(false);
    // As after its power-up.
    omega.write("shown", stored);
    assert!(omega.until(3.0, |o| (o.eng("set_point_1") - stored).abs() < 0.02));
    assert_eq!(omega.refused(), 0);
}

#[test]
#[ignore = "needs the bench hardware"]
fn two_set_points_stopped() {
    two_set_points(false);
}

#[test]
#[ignore = "needs the bench hardware, with the heater's switch off, and a person at the display"]
fn two_set_points_running() {
    two_set_points(true);
}
