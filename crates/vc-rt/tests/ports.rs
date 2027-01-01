//! Serial ports in the cyclic task, on the simulator (Goal 17 step 17.7): an
//! EL6021 with instruments behind it. A cycle is 10 ms.

#![allow(clippy::unwrap_used)] // test helpers

use assert_no_alloc::{AllocDisabler, assert_no_alloc, violation_count};
use vc_api::behavior::EventKind;
use vc_api::{
    BusState, Command, CycleStats, InstrumentLink, InstrumentStatus, OutputMode, RejectReason,
    Request, SignalId, Snapshot, local,
};
use vc_config::{Catalogue, ResolvedBus, resolve};
use vc_io::{BusTime, IoBackend, describe};
use vc_rt::CyclicTask;
use vc_sim::{Fault, FaultKind, SimBackend};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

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
param = { decimals = 1 }

[[instrument]]
name = "tc_lid"
port = "com"
address = 2
type = "E5CC"
param = { decimals = 0 }

[[sim.heater]]
instrument = "tc_chuck"
enable = "do.ch6"
ambient_c = 22.0
max_c = 400.0
time_constant_s = 60.0
"#;

/// A second line, with an instrument at an address that the first line has
/// too.
const SECOND_PORT: &str = r#"
[[slave]]
position = 3
type = "EL6021"
name = "com2"

[slave.port]
protocol = "modbus-rtu"
baud = 9600
frame = "8E1"

[[instrument]]
name = "tc_wall"
port = "com2"
address = 1
type = "E5CC"
param = { decimals = 1 }
"#;

/// An instrument that keeps running when the program stops, as a chiller
/// does (D178). It is made up: it is no real one's registers.
const COOLER: &str = r#"
name = "COOLER"
protocol = ["modbus-rtu"]

[[read]]
register = 0x0010
count = 3
every_ms = 100

[signal.running]
register = 0x0010
bit = 0

[signal.setting]
register = 0x0011
type = "i16"
scale = { raw = [0, 1000], eng = [0.0, 100.0], unit = "°C" }
fault = ["failed"]

[signal.failed]
register = 0x0012
bit = 0

[signal.run]
direction = "output"
register = 0x0010
on = 1
off = 0
at_start = "adopt"
readback = "running"

[signal.sp]
direction = "output"
register = 0x0011
type = "i16"
scale = { raw = [0, 1000], eng = [0.0, 100.0], unit = "°C" }
at_start = "adopt"
readback = "setting"
"#;

const COOLER_BUS: &str = r#"
[[slave]]
position = 0
type = "EL6021"
name = "com"

[slave.port]
protocol = "modbus-rtu"
baud = 9600
frame = "8E1"

[[instrument]]
name = "ch"
port = "com"
address = 1
type = "COOLER"
"#;

/// The simulator, with process data that can be cut.
struct Line {
    sim: SimBackend,
    cut: bool,
}

impl IoBackend for Line {
    fn receive(&mut self) {
        self.sim.receive();
    }
    fn read_inputs(&self, image: &mut [i32]) {
        self.sim.read_inputs(image);
    }
    fn write_outputs(&mut self, image: &[i32]) {
        self.sim.write_outputs(image);
    }
    fn send(&mut self) {
        if !self.cut {
            self.sim.send();
        }
    }
    fn bus_state(&self) -> BusState {
        BusState {
            wkc_ok: !self.cut,
            ..self.sim.bus_state()
        }
    }
    fn bus_time(&self) -> BusTime {
        self.sim.bus_time()
    }
}

struct Rig {
    bus: ResolvedBus,
    task: CyclicTask<Line>,
    client: local::ClientEnd,
    core: local::CoreEnd,
    events: Vec<EventKind>,
}

impl Rig {
    fn new() -> Self {
        Self::with_bus(BUS)
    }

    /// On the bus file `text`, which may have a [`COOLER`].
    fn with_bus(text: &str) -> Self {
        let mut catalogue = Catalogue::builtin().unwrap();
        catalogue.add_str("cooler.toml", COOLER).unwrap();
        Self::resolved(resolve("bus.toml", text, &catalogue).unwrap())
    }

    fn resolved(bus: ResolvedBus) -> Self {
        let (client, mut core) = local::link(describe(&bus), 64);
        let sim = SimBackend::new(&bus, true);
        let mut task = CyclicTask::new(Line { sim, cut: false }, &bus, 100.0);
        task.set_events(core.take_events().unwrap());
        Self {
            bus,
            task,
            client,
            core,
            events: Vec::new(),
        }
    }

    /// Every cycle of every test is checked for allocation.
    fn run(&mut self, cycles: u32) {
        for _ in 0..cycles {
            let before = violation_count();
            assert_no_alloc(|| {
                self.core.exchange(|requests, snapshot, mut outcomes| {
                    self.task
                        .step(requests, CycleStats::default(), snapshot, &mut outcomes);
                });
            });
            assert_eq!(violation_count(), before, "the cyclic path allocated");
            self.events.extend(self.client.events().map(|e| e.kind));
        }
    }

    fn snap(&mut self) -> &Snapshot {
        self.client.latest()
    }

    fn id(&self, name: &str) -> SignalId {
        SignalId(u16::try_from(self.bus.signal(name).expect(name)).unwrap())
    }

    fn eng(&mut self, name: &str) -> f32 {
        let n = self.id(name).index();
        self.snap().eng[n]
    }

    fn on(&mut self, name: &str) -> bool {
        let id = self.id(name);
        self.snap().is_on(id)
    }

    fn valid(&mut self, name: &str) -> bool {
        let n = self.id(name).index();
        self.snap().valid[n]
    }

    fn status(&mut self, instrument: usize) -> InstrumentStatus {
        self.snap().instruments[instrument]
    }

    fn set(&mut self, name: &str, value: f32) {
        let signal = self.id(name);
        self.client
            .send(Command::SetAnalog { signal, value })
            .unwrap();
    }

    fn switch(&mut self, name: &str, on: bool) {
        let mode = OutputMode::Manual { on };
        let signal = self.id(name);
        self.client
            .send(Command::SetDigital { signal, mode })
            .unwrap();
    }

    fn fault(&mut self, instrument: usize, (kind, value): (FaultKind, Option<f64>)) {
        let sim = &mut self.task.backend_mut().sim;
        let fault = Fault::on_instrument(instrument, kind, value);
        sim.set_fault(fault).unwrap();
    }

    fn clear_faults(&mut self) {
        self.task.backend_mut().sim.clear_faults();
    }

    /// `(instrument, lost)` of each event since the last call.
    fn changes(&mut self) -> Vec<(u16, bool)> {
        let events = std::mem::take(&mut self.events).into_iter();
        let change = |e| match e {
            EventKind::InstrumentLost { instrument, .. } => Some((instrument, true)),
            EventKind::InstrumentBack { instrument, .. } => Some((instrument, false)),
            _ => None,
        };
        events.filter_map(change).collect()
    }
}

const SILENT: (FaultKind, Option<f64>) = (FaultKind::Silent, None);

#[test]
fn registers_are_signals() {
    let mut r = Rig::new();
    r.run(1);
    // Nothing has been heard yet: stale, and nobody takes the 0 for a
    // temperature.
    assert!(r.on("tc_chuck.stale.1"));
    assert!(!r.valid("tc_chuck.pv"));
    assert!(r.valid("tc_chuck.stale.1"));
    assert_eq!(r.status(0).link, InstrumentLink::Starting);

    r.run(400);
    for tc in ["tc_chuck", "tc_lid"] {
        for signal in ["pv", "mv", "status.writing_on", "decimal_point"] {
            assert!(r.valid(&format!("{tc}.{signal}")), "{tc}.{signal}");
        }
        for signal in ["status.writing_on", "status.ram_mode", "status.stopped"] {
            assert!(r.on(&format!("{tc}.{signal}")), "{tc}.{signal}");
        }
        assert_eq!(r.eng(&format!("{tc}.pv")), 22.0);
    }
    // The file's `decimals` and the instrument's own agree.
    assert_eq!(r.eng("tc_chuck.decimal_point"), 1.0);
    assert_eq!(r.eng("tc_lid.decimal_point"), 0.0);
    for n in 0..2 {
        let s = r.status(n);
        assert_eq!(s.link, InstrumentLink::Answering);
        assert_eq!((s.timeouts, s.crc_errors, s.malformed), (0, 0, 0));
        assert_eq!(s.exceptions, [0; 5]);
    }
    let port = r.snap().ports[0];
    assert_eq!((port.inits, port.timeouts, port.bad_length), (1, 0, 0));
    // A clean start is not news.
    assert_eq!(r.changes(), []);
}

#[test]
fn a_heater_heats_only_through_its_contactor() {
    let mut r = Rig::new();
    r.set("tc_chuck.sp", 80.0);
    r.switch("tc_chuck.run", true);
    r.run(1000);
    assert_eq!(r.eng("tc_chuck.internal_sp"), 80.0);
    assert!(!r.on("tc_chuck.status.stopped"));
    // It asks for power and gets none.
    assert!(r.on("tc_chuck.status.output_on"));
    assert_eq!(r.eng("tc_chuck.pv"), 22.0);

    r.switch("do.ch6", true);
    r.run(6000);
    let pv = r.eng("tc_chuck.pv");
    assert!((79.5..=80.5).contains(&pv), "{pv}");

    // Stopped over the line, it cools though the contactor is closed.
    r.switch("tc_chuck.run", false);
    r.run(3000);
    assert!(r.on("tc_chuck.status.stopped"));
    assert_eq!(r.eng("tc_chuck.mv"), 0.0);
    let cooler = r.eng("tc_chuck.pv");
    assert!(cooler < 65.0, "{cooler}");
    // The other instrument on the line had none of it.
    assert_eq!(r.eng("tc_lid.pv"), 22.0);
}

#[test]
fn a_silent_instrument_is_stale_and_lost_then_back() {
    let mut r = Rig::new();
    r.set("tc_chuck.sp", 80.0);
    r.switch("tc_chuck.run", true);
    r.run(400);
    r.fault(0, SILENT);
    let mut cycles = 0;
    while r.valid("tc_chuck.pv") {
        r.run(1);
        cycles += 1;
        assert!(cycles < 130, "still valid after {cycles} cycles");
    }
    assert!(cycles > 80, "stale after {cycles} cycles");
    r.run(100);
    assert_eq!(r.changes(), [(0, true)]);
    assert_eq!(r.status(0).link, InstrumentLink::Lost);
    // Its neighbour goes on.
    for _ in 0..500 {
        r.run(1);
        assert!(r.valid("tc_lid.pv"));
    }
    assert_eq!(r.status(1).link, InstrumentLink::Answering);

    // It lost its power: it gets its set-up and its outputs again.
    r.task.backend_mut().sim.power_cycle_instrument(0);
    r.clear_faults();
    r.run(400);
    assert_eq!(r.changes(), [(0, false)]);
    assert!(r.valid("tc_chuck.pv"));
    assert_eq!(r.eng("tc_chuck.internal_sp"), 80.0);
    assert!(r.on("tc_chuck.status.ram_mode"));
    assert!(!r.on("tc_chuck.status.stopped"));
}

/// Too short to be lost: the write it then refuses gives it away.
#[test]
fn a_brief_power_cut_is_made_good() {
    let mut r = Rig::new();
    r.set("tc_chuck.sp", 80.0);
    r.switch("tc_chuck.run", true);
    r.run(400);
    r.task.backend_mut().sim.power_cycle_instrument(0);
    r.run(1500);
    assert_eq!(r.changes(), []);
    assert_eq!(r.eng("tc_chuck.internal_sp"), 80.0);
    assert!(r.on("tc_chuck.status.ram_mode"));
    assert!(!r.on("tc_chuck.status.stopped"));
    assert!(r.status(0).exceptions[3] >= 1);
}

#[test]
fn bad_answers_are_counted_and_nothing_is_taken_from_them() {
    let of = |fault, r: &mut Rig| {
        r.run(400);
        r.fault(0, fault);
        r.run(300);
        assert!(!r.valid("tc_chuck.pv"));
        assert!(r.valid("tc_lid.pv"));
        r.status(0)
    };
    let mut r = Rig::new();
    let bad_crc = (FaultKind::BadCrc, None);
    let s = of(bad_crc, &mut r);
    assert!(s.crc_errors >= 2 && s.link == InstrumentLink::Lost, "{s:?}");

    // One that refuses is there, and its values are stale all the same.
    let mut r = Rig::new();
    let refuses = (FaultKind::Exception, Some(2.0));
    let s = of(refuses, &mut r);
    assert!(s.exceptions[1] >= 2, "{s:?}");
    assert_eq!(s.link, InstrumentLink::Answering);
    assert_eq!(r.changes(), []);
}

/// An answer that comes after the timeout never stands for a later one.
#[test]
fn a_late_answer_is_not_taken_for_another() {
    let mut r = Rig::new();
    r.run(400);
    let late = (FaultKind::LateMs, Some(300.0));
    r.fault(0, late);
    r.run(600);
    assert_eq!(r.eng("tc_lid.pv"), 22.0);
    r.clear_faults();
    r.run(400);
    assert!(r.valid("tc_chuck.pv") && r.valid("tc_lid.pv"));
    assert_eq!(r.eng("tc_chuck.pv"), 22.0);
}

#[test]
fn an_open_sensor_makes_the_temperature_invalid() {
    let mut r = Rig::new();
    let open = (FaultKind::InputError, None);
    r.fault(0, open);
    r.run(400);
    assert!(r.on("tc_chuck.status.input_error"));
    assert!(!r.valid("tc_chuck.pv"));
    assert!(r.valid("tc_chuck.mv"));
}

#[test]
fn a_lost_bus_starts_the_port_again() {
    let mut r = Rig::new();
    r.set("tc_chuck.sp", 80.0);
    r.switch("tc_chuck.run", true);
    r.run(400);
    assert!(!r.on("tc_chuck.status.stopped"));
    r.task.backend_mut().cut = true;
    r.run(50);
    assert!(!r.valid("tc_chuck.pv"));
    assert!(r.on("tc_chuck.stale.1"));

    r.task.backend_mut().cut = false;
    r.run(1);
    assert!(!r.valid("tc_chuck.pv"), "from before the loss");
    r.run(400);
    assert!(r.valid("tc_chuck.pv"));
    assert_eq!(r.snap().ports[0].inits, 2);
    // Every output went to its safe value with the bus, and an instrument
    // that kept running is told so.
    assert!(r.on("tc_chuck.status.stopped"));
    assert_eq!(r.eng("tc_chuck.internal_sp"), 0.0);
    // The bus was lost, not the instruments.
    assert_eq!(r.changes(), []);
}

/// One or two lost frames are not a lost bus, and the port goes on.
#[test]
fn a_dropped_frame_does_no_harm() {
    let mut r = Rig::new();
    r.run(300);
    for _ in 0..40 {
        r.task.backend_mut().cut = true;
        r.run(1);
        r.task.backend_mut().cut = false;
        r.run(23);
    }
    assert!(r.valid("tc_chuck.pv") && r.valid("tc_lid.pv"));
    assert_eq!(r.snap().ports[0].inits, 1);
    assert_eq!(r.changes(), []);
}

#[test]
fn nobody_else_writes_the_ports_outputs() {
    let mut r = Rig::new();
    let (ctrl, byte) = (r.id("com.ctrl"), r.id("com.out.0"));
    for (seq, signal) in [(1, ctrl), (2, byte)] {
        let command = Command::SetAnalog { signal, value: 1.0 };
        r.client.send(Request::new(seq, command)).unwrap();
    }
    r.run(1);
    let results: Vec<_> = r.client.outcomes().map(|o| o.result).collect();
    let refused = vc_api::CommandResult::Rejected(RejectReason::OwnedByPort);
    assert_eq!(results, [refused, refused]);
    let d = r.client.description();
    assert!(d.signals[ctrl.index()].port && d.signals[byte.index()].port);
    assert!(!d.signals[r.id("tc_chuck.sp").index()].port);
    assert_eq!(d.instruments[1].name, "tc_lid");
    assert_eq!(d.slaves[d.ports[0].slave].name, "com");
}

/// All off sends stop. The line takes its time, so it is not relied on.
#[test]
fn all_off_tells_the_instruments_to_stop() {
    let mut r = Rig::new();
    for tc in ["tc_chuck", "tc_lid"] {
        r.switch(&format!("{tc}.run"), true);
    }
    r.run(500);
    assert!(!r.on("tc_lid.status.stopped"));
    r.client.send(Command::AllOff).unwrap();
    r.run(300);
    assert!(r.on("tc_chuck.status.stopped") && r.on("tc_lid.status.stopped"));
}

/// Goal 17 step 17.13: the timeouts of a lost instrument leave its
/// neighbour as much of the line as it had, and another port does not see
/// them.
#[test]
fn a_lost_instrument_does_not_slow_the_others() {
    let mut r = Rig::with_bus(&format!("{BUS}{SECOND_PORT}"));
    r.run(400);
    let names = r.client.description().instruments.clone();
    let names: Vec<_> = names.iter().map(|i| (i.name.as_str(), i.port)).collect();
    assert_eq!(names, [("tc_chuck", 0), ("tc_lid", 0), ("tc_wall", 1)]);

    // The same bus with nothing lost, to compare with. Both are exact.
    let mut well = Rig::with_bus(&format!("{BUS}{SECOND_PORT}"));
    well.run(400);
    r.fault(0, SILENT);
    for r in [&mut r, &mut well] {
        for _ in 0..2300 {
            r.run(1);
            assert!(r.valid("tc_lid.pv") && r.valid("tc_wall.pv"));
        }
    }
    assert_eq!(r.changes(), [(0, true)]);
    assert_eq!(well.changes(), []);
    let (lid, lid_well) = (r.status(1).polls, well.status(1).polls);
    assert!(
        lid >= lid_well,
        "{lid} requests, {lid_well} with nothing lost"
    );
    assert_eq!(r.status(2), well.status(2));
}

/// Two ports, each with an instrument at address 1.
#[test]
fn each_port_has_its_own_line() {
    let mut r = Rig::with_bus(&format!("{BUS}{SECOND_PORT}"));
    r.set("tc_chuck.sp", 80.0);
    r.set("tc_wall.sp", 45.0);
    r.switch("tc_wall.run", true);
    r.run(500);
    assert_eq!(r.eng("tc_chuck.internal_sp"), 80.0);
    assert_eq!(r.eng("tc_wall.internal_sp"), 45.0);
    assert!(r.on("tc_chuck.status.stopped") && !r.on("tc_wall.status.stopped"));
    assert_eq!(r.snap().ports.len(), 2);
    assert_eq!(r.snap().ports[1].inits, 1);
    // The third instrument is the second port's first.
    r.fault(2, SILENT);
    r.run(300);
    assert_eq!(r.changes(), [(2, true)]);
    assert!(r.valid("tc_chuck.pv") && !r.valid("tc_wall.pv"));
}

/// A cooler that was left running at 18 °C.
fn cooler() -> Rig {
    let mut r = Rig::with_bus(COOLER_BUS);
    r.leave(1, 180);
    r
}

impl Rig {
    /// Set the cooler's registers from its own panel.
    fn leave(&mut self, running: u16, setting: u16) {
        let sim = &mut self.task.backend_mut().sim;
        assert!(sim.set_instrument_register(0, 0x10, running));
        assert!(sim.set_instrument_register(0, 0x11, setting));
    }

    /// Run, and check in each cycle that what the cooler says has not
    /// changed once it is known.
    fn run_undisturbed(&mut self, cycles: u32) {
        for _ in 0..cycles {
            self.run(1);
            if self.valid("ch.running") {
                assert!(self.on("ch.running"));
                assert_eq!(self.eng("ch.setting"), 18.0);
            }
        }
        assert!(self.valid("ch.running"));
    }
}

/// `at_start = "adopt"` (D178): the outputs take the values the instrument
/// has, and are commanded from there.
#[test]
fn an_adopted_output_starts_from_what_the_instrument_has() {
    let mut r = cooler();
    r.run(1);
    assert!(!r.on("ch.run"));
    // Past a refresh, which sends what was adopted.
    r.run_undisturbed(800);
    assert!(r.on("ch.run"));
    assert_eq!(r.eng("ch.sp"), 18.0);

    r.set("ch.sp", 21.0);
    r.run(100);
    assert_eq!(r.eng("ch.setting"), 21.0);
    assert!(r.on("ch.running"));
    // All off is a command, and is sent as to any other output.
    r.client.send(Command::AllOff).unwrap();
    r.run(100);
    assert!(!r.on("ch.running") && !r.on("ch.run"));
}

#[test]
fn a_command_before_the_first_answer_is_not_taken_back() {
    let mut r = cooler();
    r.run(1);
    r.switch("ch.run", false);
    r.run(300);
    assert!(r.valid("ch.running"));
    assert!(!r.on("ch.running") && !r.on("ch.run"));
    // The other output had no command.
    assert_eq!(r.eng("ch.sp"), 18.0);
}

/// Its outputs went to 0 with the bus. It was not told, and is asked again.
#[test]
fn a_lost_bus_leaves_an_adopted_instrument_as_it_is() {
    let mut r = cooler();
    r.run_undisturbed(300);
    r.task.backend_mut().cut = true;
    r.run(50);
    assert!(!r.on("ch.run"));
    r.task.backend_mut().cut = false;
    r.run_undisturbed(300);
    assert!(r.on("ch.run"));
    assert_eq!(r.eng("ch.sp"), 18.0);
}

/// A value the instrument itself calls bad is not adopted.
#[test]
fn a_doubtful_readback_is_waited_for() {
    let mut r = cooler();
    let failed = |r: &mut Rig, on| {
        let sim = &mut r.task.backend_mut().sim;
        assert!(sim.set_instrument_register(0, 0x12, on));
    };
    failed(&mut r, 1);
    r.run(300);
    assert!(r.on("ch.run"));
    assert_eq!(r.eng("ch.sp"), 0.0);
    failed(&mut r, 0);
    r.run(100);
    assert_eq!(r.eng("ch.sp"), 18.0);
}

/// The program's own All off on the way out does not stop it, while it
/// stops an instrument whose outputs are sent.
#[test]
fn an_adopted_instrument_runs_on_when_the_program_ends() {
    let mut r = Rig::with_bus(&format!(
        "{COOLER_BUS}\n[[instrument]]\nname = \"tc\"\nport = \"com\"\naddress = 2\n\
         type = \"E5CC\"\nparam = {{ decimals = 1 }}\n"
    ));
    r.leave(1, 180);
    r.switch("tc.run", true);
    r.run(400);
    assert!(r.on("ch.run") && !r.on("tc.status.stopped"));
    // Many more shutdown cycles than there are, for the line to carry them.
    for _ in 0..800 {
        r.core.exchange(|_, snapshot, _| {
            r.task.shutdown_step(CycleStats::default(), snapshot);
        });
    }
    assert!(r.valid("ch.running") && r.on("ch.running"));
    assert_eq!(r.eng("ch.setting"), 18.0);
    assert!(r.on("tc.status.stopped"));
}

/// `count` E5CCs on one line.
fn full_line(count: u32, stale_ms: u32) -> Rig {
    let mut text = "[[slave]]\nposition = 0\ntype = \"EL6021\"\nname = \"com\"\nport = { \
                    protocol = \"modbus-rtu\", baud = 9600, frame = \"8E1\" }\n"
        .to_owned();
    for n in 1..=count {
        text.push_str(&format!(
            "[[instrument]]\nname = \"tc{n}\"\nport = \"com\"\naddress = {n}\ntype = \
             \"E5CC\"\nstale_ms = {stale_ms}\nparam = {{ decimals = 1 }}\n"
        ));
    }
    Rig::with_bus(&text)
}

/// How many E5CCs a line at 9600 baud carries with nothing stale, neither
/// the temperature nor what is read less often: three with the limit as it
/// comes, and four with one of 2 s (Goal 17 step 17.13).
#[test]
fn three_instruments_fit_on_a_line_and_four_with_a_longer_limit() {
    for (count, stale_ms, longest_ms) in [(2, 1000, 700), (3, 1000, 700), (4, 2000, 1200)] {
        let mut r = full_line(count, stale_ms);
        r.run(1500);
        for _ in 0..6000 {
            r.run(1);
            let s = r.snap();
            assert!(s.valid.iter().all(|v| *v), "{count} at {}", s.cycle);
            for i in &s.instruments {
                let ms = i.round.as_nanos() / 1_000_000;
                assert!(ms <= longest_ms, "{count}: {ms} ms");
            }
        }
    }
}

/// An instrument with 32-bit floating point values and a run mode, as an
/// Omega CN16DPT has them (Goal 24 step 24.3). It is made up, and its
/// registers only keep what they are given.
const FLOATS: &str = r#"
name = "FLOATS"
protocol = ["modbus-rtu"]

[[read]]
register = 0x0210
count = 2
every_ms = 200

[[read]]
register = 0x0220
count = 4
every_ms = 200

[signal.pv]
register = 0x0210
type = "f32"
scale = { step = 0.01, unit = "°C" }
fault = ["invalid"]

[signal.sp_now]
register = 0x0220
type = "f32"
scale = { step = 0.01, unit = "°C" }

[signal.invalid]
register = 0x0222
equals = 0

[signal.stopped]
register = 0x0223
equals = 8

[signal.sp]
direction = "output"
register = 0x0220
type = "f32"
scale = { step = 0.01, unit = "°C" }

[signal.run]
direction = "output"
register = 0x0223
on = 6
off = 8
"#;

/// The same to a tenth of a step: a scale rounds as an `f32` does.
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn floats() -> Rig {
    let mut catalogue = Catalogue::builtin().unwrap();
    catalogue.add_str("floats.toml", FLOATS).unwrap();
    let text = COOLER_BUS
        .replace("COOLER", "FLOATS")
        .replace("\"ch\"", "\"x\"");
    let mut r = Rig::resolved(resolve("bus.toml", &text, &catalogue).unwrap());
    r.temperature(24.29);
    r.register(0x0222, 1);
    r
}

impl Rig {
    fn register(&mut self, register: u16, value: u16) {
        let sim = &mut self.task.backend_mut().sim;
        assert!(sim.set_instrument_register(0, register, value));
    }

    fn temperature(&mut self, value: f32) {
        let bits = value.to_bits();
        self.register(0x0210, (bits >> 16) as u16);
        self.register(0x0211, bits as u16);
    }
}

#[test]
fn floats_go_both_ways() {
    let mut r = floats();
    r.run(1);
    assert!(!r.valid("x.pv"));
    r.run(300);
    assert!(r.valid("x.pv"));
    assert!(near(r.eng("x.pv"), 24.29));
    // It is told to stop at the start, and set to 0.
    assert!(r.on("x.stopped"));
    assert_eq!(r.eng("x.sp_now"), 0.0);

    for value in [30.0, 45.55, -12.3] {
        r.set("x.sp", value);
        r.run(100);
        assert!(near(r.eng("x.sp_now"), value), "{value}");
    }
    r.switch("x.run", true);
    r.run(100);
    assert!(!r.on("x.stopped"));
    r.temperature(-3.5);
    r.run(100);
    assert!(near(r.eng("x.pv"), -3.5));
    let s = r.status(0);
    assert_eq!((s.timeouts, s.crc_errors, s.malformed), (0, 0, 0));
    assert_eq!(s.exceptions, [0; 5]);
}

#[test]
fn a_float_that_is_no_number_is_never_shown() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30] {
        let mut r = floats();
        r.run(300);
        r.temperature(bad);
        for _ in 0..200 {
            r.run(1);
            // The last good one until it is stale, and never the bad one.
            assert!(!r.valid("x.pv") || near(r.eng("x.pv"), 24.29), "{bad}");
        }
        assert!(r.on("x.stale.1") && !r.valid("x.pv"), "{bad}");
        // The instrument answers, and its other read is as good as before.
        assert!(r.valid("x.sp_now"));
        let s = r.status(0);
        assert_eq!(s.link, InstrumentLink::Answering);
        assert!(s.malformed > 2, "{s:?}");
        r.temperature(25.0);
        r.run(100);
        assert!(r.valid("x.pv"));
        assert!(near(r.eng("x.pv"), 25.0));
    }
}

#[test]
fn a_state_that_says_invalid_is_a_fault() {
    let mut r = floats();
    r.run(300);
    r.register(0x0222, 0);
    r.run(60);
    assert!(r.on("x.invalid") && !r.valid("x.pv"));
    assert!(!r.on("x.stale.1"), "the read itself is good");
    r.register(0x0222, 1);
    r.run(60);
    assert!(r.valid("x.pv"));
}

/// Bad answers: a write that was not heard is sent again whole.
#[test]
fn a_float_is_written_whole_or_not_at_all() {
    let mut r = floats();
    r.run(300);
    r.set("x.sp", 30.0);
    r.run(100);
    r.fault(0, SILENT);
    r.set("x.sp", 61.25);
    r.run(300);
    r.clear_faults();
    for _ in 0..400 {
        r.run(1);
        let now = r.eng("x.sp_now");
        // 0 and 30 share no half with 61.25: a mix would be neither.
        assert!([0.0, 30.0, 61.25].iter().any(|v| near(now, *v)), "{now}");
    }
    assert!(near(r.eng("x.sp_now"), 61.25));
}
