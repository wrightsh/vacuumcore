//! Instrument files, and ports and instruments in a bus file (Goal 17 step
//! 17.6).

use vc_config::{
    Catalogue, Direction, InstrumentRef, InstrumentType, RawType, ResolvedBus, SignalKind, resolve,
    resolve_devices,
};
use vc_device::BusDuration;
use vc_serial::rtu::{Function, Value};

const E5CC: &str = include_str!("../../../catalog/omron/e5cc.toml");

const BUS: &str = r#"
[[slave]]
position = 0
type = "EK1100"

[[slave]]
position = 1
type = "EL6021"
name = "com"

[slave.port]
protocol = "modbus-rtu"
baud = 9600
frame = "8E1"

[[slave]]
position = 2
type = "EL2008"
name = "do"

[[instrument]]
name = "tc_chuck"
port = "com"
address = 1
type = "E5CC"

[instrument.param]
decimals = 1

[[instrument]]
name = "tc_lid"
port = "com"
address = 2
type = "E5CC"
stale_ms = 2000

[instrument.param]
decimals = 0
"#;

fn catalogue() -> Catalogue {
    Catalogue::builtin().expect("built-in catalogue")
}

fn bus() -> ResolvedBus {
    resolve("bus.toml", BUS, &catalogue()).expect("the bus file resolves")
}

fn index(bus: &ResolvedBus, name: &str) -> usize {
    bus.signal(name)
        .unwrap_or_else(|| panic!("no signal `{name}`"))
}

/// What is wrong with the bus file after `from` is made `to`.
fn problem(from: &str, to: &str) -> String {
    assert!(BUS.contains(from), "{from}");
    let text = BUS.replacen(from, to, 1);
    let e = resolve("bus.toml", &text, &catalogue()).expect_err(to);
    let e = e.to_string();
    let problem = e.strip_prefix("bus file bus.toml: ");
    problem.expect("names the file").to_owned()
}

/// What is wrong with the E5CC's file after `from` is made `to`.
fn file_problem(from: &str, to: &str) -> String {
    assert!(E5CC.contains(from), "{from}");
    let text = E5CC.replacen(from, to, 1);
    let e = InstrumentType::parse("e.toml", &text).expect_err(to);
    let e = e.to_string();
    let problem = e.strip_prefix("catalogue file e.toml: ");
    problem.expect("names the file").to_owned()
}

#[test]
fn the_e5cc_is_built_in() {
    let catalogue = catalogue();
    let t = catalogue.instrument("E5CC").expect("built in");
    assert!(catalogue.get("E5CC").is_none(), "it is not a terminal");
    let setup: Vec<_> = t.setup.iter().map(|w| (w.register, w.value)).collect();
    assert_eq!(setup, [(0, 0x0001), (0, 0x0401)]);
    let reads: Vec<_> = t.reads.iter().map(|r| (r.register, r.count)).collect();
    assert_eq!(reads, [(0x2000, 5), (0x2407, 1), (0x2410, 1)]);
    assert!(
        t.reads
            .iter()
            .all(|r| r.function == Function::HoldingRegisters)
    );
    assert_eq!(t.reads[0].every, BusDuration::from_millis(100));
    assert_eq!(t.params.iter().collect::<Vec<_>>(), ["decimals"]);
}

#[test]
fn registers_are_signals_after_the_terminals() {
    let bus = bus();
    assert!(bus.warnings.is_empty());
    let first = index(&bus, "tc_chuck.stale.1");
    assert_eq!(first, bus.slaves[2].signals.end);
    assert!(
        bus.signals[..first].iter().all(|s| s.instrument.is_none()),
        "a terminal's signals stay as they were"
    );
    let port = &bus.ports[0];
    assert_eq!(bus.slaves[port.slave].name, "com");
    let names: Vec<_> = bus.instruments().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["tc_chuck", "tc_lid"]);
    for (n, i) in port.instruments.iter().enumerate() {
        for signal in &bus.signals[i.signals.clone()] {
            assert!(signal.name.starts_with(&format!("{}.", i.name)));
            let from = InstrumentRef {
                port: 0,
                instrument: n,
            };
            assert_eq!((signal.slave, signal.instrument), (1, Some(from)));
        }
    }
    assert_eq!(port.instruments[1].signals.end, bus.signals.len());

    let kinds = |name: &str| {
        let s = &bus.signals[index(&bus, name)];
        (s.direction, s.kind(), s.raw_type)
    };
    let (i, o) = (Direction::Input, Direction::Output);
    let (digital, analog) = (SignalKind::Digital, SignalKind::Analog);
    assert_eq!(kinds("tc_chuck.pv"), (i, analog, RawType::I16));
    assert_eq!(kinds("tc_chuck.sp"), (o, analog, RawType::I16));
    assert_eq!(kinds("tc_chuck.run"), (o, digital, RawType::Bool));
    assert_eq!(
        kinds("tc_chuck.status.stopped"),
        (i, digital, RawType::Bool)
    );
}

#[test]
fn an_input_is_in_fault_while_its_read_is_stale() {
    let bus = bus();
    let faults = |name: &str| -> Vec<&str> {
        let faults = &bus.signals[index(&bus, name)].fault;
        faults
            .iter()
            .map(|f| bus.signals[*f].name.as_str())
            .collect()
    };
    assert_eq!(
        faults("tc_lid.pv"),
        [
            "tc_lid.stale.1",
            "tc_lid.status.input_error",
            "tc_lid.status.ad_error"
        ]
    );
    assert_eq!(faults("tc_lid.status.stopped"), ["tc_lid.stale.2"]);
    assert_eq!(faults("tc_lid.stale.1"), Vec::<&str>::new());
    assert_eq!(faults("tc_lid.sp"), Vec::<&str>::new());
}

#[test]
fn decimals_give_the_scale() {
    let bus = bus();
    let scale = |name: &str| bus.signals[index(&bus, name)].scale.clone().expect(name);
    let pv = scale("tc_chuck.pv");
    assert_eq!((pv.to_eng(800), pv.unit.as_str()), (80.0, "°C"));
    assert_eq!(pv.to_eng(-205), -20.5);
    assert_eq!(scale("tc_lid.pv").to_eng(80), 80.0);

    // An output reaches both ends of its type, below zero too.
    let sp = scale("tc_chuck.sp");
    for (eng, raw) in [(80.0, 800), (0.0, 0), (-20.5, -205), (249.9, 2499)] {
        assert_eq!(sp.to_raw(eng), raw, "{eng}");
        assert!((sp.to_eng(raw) - eng).abs() < 1e-3, "{eng}");
    }
    assert_eq!(sp.to_raw(1e9), 32767);
    assert_eq!(scale("tc_lid.sp").to_raw(-7.0), -7);
}

#[test]
fn slots_and_words() {
    let bus = bus();
    let i = &bus.ports[0].instruments[0];
    // PV -20.5, input error and alarm 1, 80.0, 12.3 A, 55.0 %.
    let values = [(-205i16) as u16, 1 << 6 | 1 << 12, 800, 123, 550];
    let slot = |name: &str| {
        let signal = index(&bus, name);
        let link = i.inputs.iter().find(|l| l.signal == signal).expect(name);
        assert_eq!(link.read, 0);
        link.slot(&values)
    };
    assert_eq!(slot("tc_chuck.pv"), -205);
    assert_eq!(slot("tc_chuck.internal_sp"), 800);
    assert_eq!(slot("tc_chuck.heater_current"), 123);
    assert_eq!(slot("tc_chuck.status.input_error"), 1);
    assert_eq!(slot("tc_chuck.status.alarm_1"), 1);
    assert_eq!(slot("tc_chuck.status.alarm_2"), 0);
    assert_eq!(slot("tc_chuck.status.ad_error"), 0);
    // An unsigned register does not go negative; a missing one is 0.
    let current = index(&bus, "tc_chuck.heater_current");
    let link = i.inputs.iter().find(|l| l.signal == current).expect("link");
    assert_eq!(link.slot(&[0, 0, 0, 0xffff]), 65535);
    assert_eq!(link.slot(&[]), 0);

    let word = |name: &str, slot| {
        let signal = index(&bus, name);
        let link = i.outputs.iter().find(|l| l.signal == signal).expect(name);
        (link.register, link.word(slot))
    };
    assert_eq!(word("tc_chuck.run", 1), (0, 0x0100));
    assert_eq!(word("tc_chuck.run", 0), (0, 0x0101));
    assert_eq!(word("tc_chuck.sp", 800), (0x2103, 800));
    assert_eq!(word("tc_chuck.sp", -205), (0x2103, 0xff33));
}

#[test]
fn a_port_knows_its_terminal_and_makes_its_master() {
    let bus = bus();
    let port = &bus.ports[0];
    let name = |n: usize| bus.signals[n].name.as_str();
    assert_eq!(
        (name(port.control), name(port.status)),
        ("com.ctrl", "com.status")
    );
    assert_eq!((port.output.len(), port.input.len()), (22, 22));
    assert_eq!(
        (name(port.output[21]), name(port.input[0])),
        ("com.out.21", "com.in.0")
    );
    assert_eq!(port.timing, vc_serial::Timing::default());
    assert_eq!(port.instruments[0].stale_ms, 1000);
    assert_eq!(port.instruments[1].stale_ms, 2000);
    port.master().expect("it can be polled");
    assert!(bus.port_of(port.control).is_some());
    assert!(bus.port_of(index(&bus, "tc_chuck.pv")).is_none());

    // The stored settings are compared, and nothing would write them.
    assert!(bus.slaves[1].sdos.is_empty());
    assert_eq!((port.baud.value, port.frame.value), (6, 4));
    assert_eq!(port.baud.problem(6), None);
    assert_eq!(
        port.frame.problem(3).as_deref(),
        Some("its stored frame is 8N1, and the bus file asks for 8E1")
    );
    assert_eq!(
        port.baud.problem(99).as_deref(),
        Some("its stored baud is the unknown value 99, and the bus file asks for 9600")
    );
    let duplex = port.duplex.as_ref().expect("the EL6021 has it");
    assert_eq!(duplex.problem(1), None);
    assert_eq!(
        duplex.problem(0).as_deref(),
        Some("its stored duplex is full, and Modbus RTU needs half")
    );
    assert_eq!(port.stored().count(), 3);
}

#[test]
fn a_bad_port_or_instrument_is_refused_by_name() {
    for (from, to, expected) in [
        (
            "modbus-rtu",
            "modbus-ascii",
            "slave `com` (position 1), port: `protocol`: `modbus-ascii` is not known; `modbus-rtu` is",
        ),
        (
            "baud = 9600",
            "baud = 9601",
            "slave `com` (position 1), port: `baud`: EL6021 does not offer 9601; it has 2400, 4800, 9600, 19200, 38400, 57600, 115200",
        ),
        (
            "8E1",
            "7E1",
            "slave `com` (position 1), port: `frame`: modbus-rtu needs 8 data bits, not 7E1",
        ),
        (
            "frame = \"8E1\"",
            "frame = \"8E1\"\ntimeout_ms = 0",
            "slave `com` (position 1), port: `timeout_ms` must be at least 1",
        ),
        (
            "name = \"tc_lid\"",
            "name = \"tc_chuck\"",
            "instrument `tc_chuck`: the name is used by another instrument",
        ),
        (
            "name = \"tc_lid\"",
            "name = \"do\"",
            "instrument `do`: the name is used by a slave",
        ),
        (
            "name = \"tc_lid\"",
            "name = \"tc.lid\"",
            "instrument `tc.lid`: an instrument name must be non-empty and contain no `.`",
        ),
        (
            "address = 2",
            "address = 1",
            "instrument `tc_lid`: address 1 on port `com` is used by `tc_chuck`",
        ),
        (
            "address = 2",
            "address = 0",
            "instrument `tc_lid`: `address` must be 1 to 247",
        ),
        (
            "port = \"com\"",
            "port = \"con\"",
            "instrument `tc_chuck`: `port`: there is no slave `con`",
        ),
        (
            "port = \"com\"",
            "port = \"do\"",
            "instrument `tc_chuck`: `port`: slave `do` has no [slave.port]",
        ),
        (
            "type = \"E5CC\"",
            "type = \"E5CX\"",
            "instrument `tc_chuck`: type `E5CX` is not in the catalogue",
        ),
        (
            "type = \"E5CC\"",
            "type = \"EL2008\"",
            "instrument `tc_chuck`: `EL2008` is a terminal, for a [[slave]]",
        ),
        (
            "type = \"EL2008\"",
            "type = \"E5CC\"",
            "slave at position 2: type `E5CC` is an instrument, for an [[instrument]]",
        ),
        (
            "decimals = 1",
            "",
            "instrument `tc_chuck`: E5CC needs `decimals` in [instrument.param]: the decimal places of its values",
        ),
        (
            "decimals = 1",
            "decimals = 5",
            "instrument `tc_chuck`, param `decimals`: must be a whole number, 0 to 4",
        ),
        (
            "decimals = 1",
            "decimals = 1\nplaces = 1",
            "instrument `tc_chuck`: `places` is not a parameter of E5CC",
        ),
        (
            "stale_ms = 2000",
            "stale_ms = 0",
            "instrument `tc_lid`: `stale_ms` must be at least 1",
        ),
    ] {
        assert_eq!(problem(from, to), expected);
    }
    let not_a_port =
        "name = \"do\"\n\n[slave.port]\nprotocol = \"modbus-rtu\"\nbaud = 9600\nframe = \"8E1\"";
    assert_eq!(
        problem("name = \"do\"", not_a_port),
        "slave `do` (position 2): EL2008 is not a serial port"
    );
    assert!(problem("address = 2", "adress = 2").contains("unknown field `adress`"));
}

#[test]
fn a_port_with_nobody_on_it_is_a_warning() {
    let (text, _) = BUS.split_once("[[instrument]]").expect("instruments");
    let bus = resolve("bus.toml", text, &catalogue()).expect("allowed");
    assert_eq!(bus.warnings, ["port `com` has no [[instrument]]"]);
}

#[test]
fn a_model_cannot_play_what_the_port_fills_in() {
    for (signal, raw) in [("tc_chuck.pv", 1), ("com.in.0", 1), ("com.status", 0)] {
        let text = format!("{BUS}\n[[sim.input]]\nsignal = \"{signal}\"\nraw = {raw}\n");
        let e = resolve("bus.toml", &text, &catalogue()).expect_err(signal);
        assert_eq!(
            e.to_string(),
            format!(
                "bus file bus.toml: [sim]: `{signal}` comes from port `com` and cannot have \
                 another source"
            )
        );
    }
}

#[test]
fn a_device_takes_a_register_like_any_signal_and_not_the_ports_own() {
    let bus = bus();
    let gauge = |input: &str| {
        let text = format!(
            "[[system]]\nname = \"s\"\ntitle = \"S\"\n\n[[device]]\nname = \"g\"\nsystem = \"s\"\n\
             type = \"gauge\"\ninput = \"{input}\"\nunit = \"C\"\nconversion = \"linear\"\n"
        );
        resolve_devices("d.toml", &text, &bus).map_err(|e| e.to_string())
    };
    let e = gauge("com.in.0").expect_err("the port's own");
    assert!(e.contains("`com.in.0` belongs to its serial port"), "{e}");
    // Whatever else a gauge wants, the register itself is taken.
    if let Err(e) = gauge("tc_chuck.pv") {
        assert!(!e.contains("tc_chuck.pv"), "{e}");
    }
}

#[test]
fn a_bad_instrument_file_says_what_is_wrong() {
    let pv = "[signal.pv]\nregister = 0x2000\ntype = \"i16\"";
    let run = "on = 0x0100\noff = 0x0101";
    for (from, to, expected) in [
        ("[\"modbus-rtu\"]", "[]", "`protocol` lists none"),
        (
            "[\"modbus-rtu\"]",
            "[\"compoway-f\"]",
            "`protocol`: `compoway-f` is not known; `modbus-rtu` is",
        ),
        (
            "count = 5",
            "count = 30",
            "read at 0x2000: `count` must be 1 to 29",
        ),
        (
            "every_ms = 100\n",
            "every_ms = 0\n",
            "read at 0x2000: `every_ms` must be at least 1",
        ),
        (
            "register = 0x2003",
            "register = 0x2005",
            "signal `heater_current`: no [[read]] has register 0x2005",
        ),
        (
            "bit = 2",
            "bit = 16",
            "signal `status.ad_error`: `bit` must be 0 to 15",
        ),
        (
            "bit = 2",
            "",
            "signal `status.ad_error`: needs a `type` of `i16`, `u16`, or `f32`, or a `bit`, or `equals`",
        ),
        (
            "[signal.pv]",
            "[signal.stale]",
            "signal `stale`: the name is VacuumCore's own, for a read with no recent answer",
        ),
        (
            pv,
            "[signal.pv]\nregister = 0x2000\ntype = \"i32\"",
            "signal `pv`: needs a `type` of `i16`, `u16`, or `f32`, or a `bit`, or `equals`",
        ),
        (
            pv,
            &format!("{pv}\nrefresh_ms = 5"),
            "signal `pv`: `refresh_ms` applies to outputs only",
        ),
        (
            "\"status.input_error\", ",
            "\"status.x\", ",
            "signal `pv`: fault `status.x` is not a signal of this instrument",
        ),
        (
            "\"status.input_error\", ",
            "\"mv\", ",
            "signal `pv`: fault `mv` must be a one-bit input",
        ),
        (
            "{ decimals = \"decimals\", unit",
            "{ decimals = \"decimals\", raw = [0, 1], unit",
            "signal `internal_sp`: scale: needs `raw` and `eng`, or `decimals` alone",
        ),
        (
            run,
            "on = 0x0100",
            "signal `run`: a one-bit output needs both `on` and `off`, and no number",
        ),
        (
            run,
            "on = 1\noff = 1",
            "signal `run`: `on` and `off` are the same",
        ),
        (
            run,
            "",
            "signal `run`: needs a `type` of `i16`, `u16`, or `f32`, or `on` and `off`",
        ),
        (
            run,
            &format!("{run}\nbit = 1"),
            "signal `run`: `bit` applies to inputs only",
        ),
    ] {
        let found = file_problem(from, to);
        if to.starts_with("{ decimals") {
            // The first such scale in the file is PV's.
            assert_eq!(found, expected.replace("internal_sp", "pv"));
        } else {
            assert_eq!(found, expected);
        }
    }
    assert!(file_problem("count = 5", "cuont = 5").contains("unknown field `cuont`"));
}

#[test]
fn coils_and_input_registers_are_kept_apart_from_holding_ones() {
    let text = r#"
name = "X"
protocol = ["modbus-rtu"]
[[read]]
register = 0
count = 4
every_ms = 100
[[read]]
function = "input"
register = 0
count = 4
every_ms = 100
[[read]]
function = "coils"
register = 0
count = 4
every_ms = 100
[signal.a]
register = 1
type = "u16"
[signal.b]
register = 1
function = "input"
type = "u16"
[signal.c]
register = 1
function = "coils"
"#;
    let t = InstrumentType::parse("x.toml", text).expect("it parses");
    let reads: Vec<_> = t
        .signals
        .iter()
        .map(|s| match s.register {
            vc_config::Register::Input { read, index, .. } => (read, index),
            vc_config::Register::Output { .. } => panic!("an output"),
        })
        .collect();
    assert_eq!(reads, [(0, 1), (1, 1), (2, 1)]);
    assert_eq!(t.signals[2].raw_type, RawType::Bool);
}

/// `at_start = "adopt"` (Goal 17 step 17.13).
#[test]
fn an_output_can_start_from_what_the_instrument_has() {
    let adopts = "\nat_start = \"adopt\"\nreadback = \"internal_sp\"";
    let sp = "register = 0x2103";
    let mut catalogue = catalogue();
    let text = E5CC.replacen(sp, &format!("{sp}{adopts}"), 1);
    catalogue.add_str("mine.toml", &text).expect("it parses");
    let bus = resolve("bus.toml", BUS, &catalogue).expect("resolves");
    let (sp_slot, run) = (index(&bus, "tc_lid.sp"), index(&bus, "tc_lid.run"));
    assert!(bus.adopts(sp_slot) && !bus.adopts(run));
    let lid = &bus.ports[0].instruments[1];
    let link = lid.outputs.iter().find(|o| o.signal == sp_slot).unwrap();
    assert_eq!(link.readback, Some(index(&bus, "tc_lid.internal_sp")));
    // No kind of device starts in its instrument's state yet.
    let device = "[[device]]\nname = \"tc\"\ntype = \"temperature_controller\"\n\
                  setpoint = \"tc_lid.sp\"\ntemperature = \"tc_lid.pv\"\n\
                  run_output = \"tc_lid.run\"\nmin = 20.0\nmax = 150.0\ntolerance = 2.0\n\
                  settle_ms = 10000\nsettle_timeout_ms = 1800000\ndeviation_ms = 30000\n";
    let e = resolve_devices("devices.toml", device, &bus).expect_err("refused");
    let e = e.to_string();
    assert!(e.contains("`tc_lid.sp` is adopted at the start"), "{e}");

    let needs = "`at_start = \"adopt\"` and `readback` need each other";
    for (keys, expected) in [
        ("at_start = \"adopt\"", needs.to_owned()),
        ("readback = \"pv\"", needs.to_owned()),
        ("at_start = \"send\"\nreadback = \"pv\"", needs.to_owned()),
        (
            "at_start = \"adopt\"\nreadback = \"x\"",
            "`readback`: `x` is not a signal of this instrument".to_owned(),
        ),
        (
            "at_start = \"adopt\"\nreadback = \"run\"",
            "`readback`: `run` must be an input".to_owned(),
        ),
        (
            "at_start = \"adopt\"\nreadback = \"mv\"",
            "`readback`: `mv` must have the type and the scale of this signal".to_owned(),
        ),
    ] {
        let found = file_problem(sp, &format!("{sp}\n{keys}"));
        assert_eq!(found, format!("signal `sp`: {expected}"));
    }
    let input = file_problem(
        "register = 0x2002",
        "register = 0x2002\nat_start = \"send\"",
    );
    assert_eq!(
        input,
        "signal `internal_sp`: `at_start` applies to outputs only"
    );
}

#[test]
fn a_users_instrument_file_replaces_the_built_in_one() {
    let mut catalogue = catalogue();
    let mine = E5CC.replace("every_ms = 100\n", "every_ms = 500\n");
    catalogue.add_str("mine.toml", &mine).expect("added");
    let t = catalogue.instrument("E5CC").expect("there");
    assert_eq!(t.reads[0].every, BusDuration::from_millis(500));
}

#[test]
fn a_simulated_heater() {
    let heater = |instrument: &str, enable: &str, max: f32| {
        let text = format!(
            "{BUS}\n[[sim.heater]]\ninstrument = \"{instrument}\"\nenable = \"{enable}\"\n\
             ambient_c = 22.0\nmax_c = {max:?}\ntime_constant_s = 60.0\n"
        );
        resolve("bus.toml", &text, &catalogue())
    };
    let bus = heater("tc_lid", "do.ch6", 400.0).expect("a heater");
    let h = bus.sim_heaters[0];
    let place = InstrumentRef {
        port: 0,
        instrument: 1,
    };
    assert_eq!(h.instrument, place);
    assert_eq!(bus.signals[h.enable].name, "do.ch6");
    for (instrument, enable, max, problem) in [
        ("tc", "do.ch6", 400.0, "there is no such instrument"),
        ("tc_lid", "do.ch9", 400.0, "there is no signal `do.ch9`"),
        ("tc_lid", "tc_lid.pv", 400.0, "must be a digital output"),
        ("tc_lid", "do.ch6", 20.0, "`max_c` must be more than"),
    ] {
        let err = heater(instrument, enable, max).expect_err(problem);
        assert!(err.to_string().contains(problem), "{err}");
    }
}

/// 32-bit floating point registers, and a register that is a number for a
/// state, as an Omega CN16DPT has them (Goal 24 step 24.3). Made up.
const FLOATS: &str = r#"
name = "FLOATS"
protocol = ["modbus-rtu"]

[[read]]
register = 0x0210
count = 2
every_ms = 200

[[read]]
register = 0x022c
count = 21
every_ms = 400

[signal.pv]
register = 0x0210
type = "f32"
scale = { step = 0.01, unit = "°C" }
fault = ["invalid", "failed"]

[signal.invalid]
register = 0x022c
equals = 0

[signal.failed]
register = 0x0240
equals = 10

[signal.sp]
direction = "output"
register = 0x0220
type = "f32"
scale = { step = 0.01, unit = "°C" }
"#;

fn floats_bus(file: &str) -> ResolvedBus {
    let mut catalogue = catalogue();
    catalogue.add_str("floats.toml", file).expect("it parses");
    let (slaves, _) = BUS.split_once("[[instrument]]").expect("instruments");
    let text = format!(
        "{slaves}[[instrument]]\nname = \"x\"\nport = \"com\"\naddress = 1\ntype = \"FLOATS\"\n"
    );
    resolve("bus.toml", &text, &catalogue).expect("resolves")
}

#[test]
fn a_float_is_held_in_steps() {
    let bus = floats_bus(FLOATS);
    let i = &bus.ports[0].instruments[0];
    let (pv, sp) = (index(&bus, "x.pv"), index(&bus, "x.sp"));
    let words = |v: f32| [(v.to_bits() >> 16) as u16, v.to_bits() as u16];
    let link = i.inputs.iter().find(|l| l.signal == pv).expect("pv");
    let scale = |n: usize| bus.signals[n].scale.clone().expect("scale");
    for (value, slot) in [
        (24.287766, 2429),
        (-20.5, -2050),
        (0.0, 0),
        (1372.0, 137_200),
    ] {
        assert_eq!(link.slot(&words(value)), slot, "{value}");
        assert!((scale(pv).to_eng(slot) - value).abs() < 0.006, "{value}");
    }
    assert_eq!(bus.signals[pv].kind(), SignalKind::Analog);
    // Half an answer is not a value.
    assert_eq!(link.slot(&words(24.0)[..1]), 0);

    // Every tenth of a degree goes out as itself.
    let out = i.outputs.iter().find(|l| l.signal == sp).expect("sp");
    for tenth in -2000..=20_000 {
        let value = tenth as f32 / 10.0;
        let expected = Value::Pair(words(value));
        assert_eq!(out.value(scale(sp).to_raw(value)), expected, "{value}");
    }
    assert_eq!(scale(sp).eng_range(), (-10_000.0, 10_000.0));
    assert_eq!(
        out.value(scale(sp).to_raw(f32::INFINITY)),
        Value::Pair(words(10_000.0))
    );
    bus.ports[0].master().expect("it can be polled");
}

#[test]
fn a_number_can_be_a_state() {
    let bus = floats_bus(FLOATS);
    let i = &bus.ports[0].instruments[0];
    let slot = |name: &str, at: usize, word: u16| {
        let signal = index(&bus, name);
        let link = i.inputs.iter().find(|l| l.signal == signal).expect(name);
        let mut values = [7; 21];
        values[at] = word;
        link.slot(&values)
    };
    assert_eq!((slot("x.invalid", 0, 0), slot("x.invalid", 0, 1)), (1, 0));
    // The whole number, not a bit of it.
    let failed = [2, 8, 10, 11].map(|n| slot("x.failed", 20, n));
    assert_eq!(failed, [0, 0, 1, 0]);
}

/// A fault bit in another read counts only while that read is recent.
#[test]
fn a_stale_fault_bit_is_a_fault() {
    let bus = floats_bus(FLOATS);
    let faults = |bus: &ResolvedBus, name: &str| -> Vec<String> {
        let faults = &bus.signals[index(bus, name)].fault;
        faults
            .iter()
            .map(|n| bus.signals[*n].name.clone())
            .collect()
    };
    assert_eq!(
        faults(&bus, "x.pv"),
        ["x.stale.1", "x.stale.2", "x.invalid", "x.failed"]
    );
    assert_eq!(faults(&bus, "x.invalid"), ["x.stale.2"]);
    // The E5CC's are in the read they speak for.
    assert_eq!(
        faults(&self::bus(), "tc_lid.pv"),
        [
            "tc_lid.stale.1",
            "tc_lid.status.input_error",
            "tc_lid.status.ad_error"
        ]
    );
}

#[test]
fn a_bad_float_or_state_says_what_is_wrong() {
    let pv = "register = 0x0210\ntype = \"f32\"\nscale = { step = 0.01, unit = \"°C\" }";
    let state = "register = 0x022c\nequals = 0";
    let sp = "register = 0x0220\ntype = \"f32\"";
    let scaled = |scale: &str| format!("register = 0x0210\ntype = \"f32\"\n{scale}");
    let alone = "`equals` is for a whole register, with no `bit` or `type`";
    let step = "scale: `step` must be 0.000001 to 1000000";
    let needs = "an `f32` needs a `scale` with `step` and no other number";
    for (from, to, expected) in [
        (
            pv,
            pv.replace("0x0210", "0x0211"),
            "signal `pv`: an `f32` needs the next register in the same [[read]]".to_owned(),
        ),
        (pv, scaled(""), format!("signal `pv`: {needs}")),
        (
            pv,
            scaled("scale = { raw = [0, 1], eng = [0.0, 1.0] }"),
            format!("signal `pv`: {needs}"),
        ),
        (
            pv,
            scaled("scale = { step = 0.0 }"),
            format!("signal `pv`: {step}"),
        ),
        (
            pv,
            scaled("scale = { step = -1.0 }"),
            format!("signal `pv`: {step}"),
        ),
        (
            pv,
            scaled("scale = { step = nan }"),
            format!("signal `pv`: {step}"),
        ),
        (
            pv,
            pv.replace("f32", "i16"),
            "signal `pv`: scale: `step` is for an `f32` only".to_owned(),
        ),
        (
            state,
            format!("{state}\nbit = 1"),
            format!("signal `invalid`: {alone}"),
        ),
        (
            state,
            format!("{state}\ntype = \"u16\""),
            format!("signal `invalid`: {alone}"),
        ),
        (
            sp,
            format!("{sp}\nequals = 1"),
            "signal `sp`: `equals` applies to inputs only".to_owned(),
        ),
        (
            sp,
            sp.replace("0x0220", "0xffff"),
            "signal `sp`: an `f32` goes past register 0xffff".to_owned(),
        ),
    ] {
        assert!(FLOATS.contains(from), "{from}");
        let text = FLOATS.replacen(from, &to, 1);
        let e = InstrumentType::parse("x.toml", &text)
            .expect_err(&to)
            .to_string();
        assert!(e.ends_with(&expected), "{to}\n{e}");
    }
}

/// The Omega's file writes its set point and its run mode, and none of the
/// registers its manual marks non-volatile (Goal 24).
#[test]
fn the_omega_is_told_its_set_point_and_to_run_and_nothing_else() {
    let catalogue = catalogue();
    let omega = catalogue.instrument("CNPT").expect("in the catalogue");
    assert!(omega.setup.is_empty() && omega.params.is_empty());
    let writes = omega.signals.iter().filter_map(|s| match s.register {
        vc_config::Register::Output { register, .. } => Some((s.name.as_str(), register)),
        vc_config::Register::Input { .. } => None,
    });
    assert_eq!(
        writes.collect::<Vec<_>>(),
        [("run", 0x0240), ("sp", 0x0224)]
    );
    // Its manual: 23 registers a read, 10 requests a second.
    assert!(omega.reads.iter().all(|r| r.count <= 23));
    let rate: f64 = omega
        .reads
        .iter()
        .map(|r| 1e9 / r.every.as_nanos() as f64)
        .sum();
    assert!(rate < 9.5, "{rate}");
}
