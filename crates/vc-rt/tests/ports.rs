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
use vc_io::{BusTime, InstrumentFault, IoBackend, SimBackend, describe};
use vc_rt::CyclicTask;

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
        let bus = resolve("bus.toml", BUS, &Catalogue::builtin().unwrap()).unwrap();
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

    fn fault(&mut self, instrument: usize, fault: InstrumentFault) {
        let sim = &mut self.task.backend_mut().sim;
        assert!(sim.set_instrument_fault(instrument, fault));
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

const SILENT: InstrumentFault = InstrumentFault {
    silent: true,
    bad_crc: false,
    exception: None,
    late_ms: 0,
    input_error: false,
};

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
    r.fault(0, InstrumentFault::default());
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
    let bad_crc = InstrumentFault {
        bad_crc: true,
        ..InstrumentFault::default()
    };
    let s = of(bad_crc, &mut r);
    assert!(s.crc_errors >= 2 && s.link == InstrumentLink::Lost, "{s:?}");

    // One that refuses is there, and its values are stale all the same.
    let mut r = Rig::new();
    let refuses = InstrumentFault {
        exception: Some(2),
        ..InstrumentFault::default()
    };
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
    let late = InstrumentFault {
        late_ms: 300,
        ..InstrumentFault::default()
    };
    r.fault(0, late);
    r.run(600);
    assert_eq!(r.eng("tc_lid.pv"), 22.0);
    r.fault(0, InstrumentFault::default());
    r.run(400);
    assert!(r.valid("tc_chuck.pv") && r.valid("tc_lid.pv"));
    assert_eq!(r.eng("tc_chuck.pv"), 22.0);
}

#[test]
fn an_open_sensor_makes_the_temperature_invalid() {
    let mut r = Rig::new();
    let open = InstrumentFault {
        input_error: true,
        ..InstrumentFault::default()
    };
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
