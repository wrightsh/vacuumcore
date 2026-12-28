//! The evaporator's three device kinds on the bench (Goal 21 step 21.9): a
//! cryo pump, a Geneva indexer, and a rotation drive, each on its own bench
//! set-up in `tools/bench/`. There is none of them there: the test plays
//! their sensors through the bench's wires, as each bus file says.
//!
//! On the simulator, with the same wires in place of its models, each runs
//! with every `cargo test`. On the real bus they are ignored by default; run
//! them on the target, one after the other:
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_evaporator \
//!     -- --ignored --test-threads 1 --nocapture
//! ```
//!
//! No wire is new: `relay.ch1` to `ch4` to `di.ch5` to `ch8`, `do.ch1` to
//! `di.ch1`, and `ao.ch1` to `ai.ch1`, with a meter on `ao.ch1`. Each step
//! prints what the LEDs and the meter should show, and the bus losses since
//! the bus settled, so a loss names its step.
//!
//! Each device file's interlock is on, with an `on_lost`, and its longest
//! times are shortened.

#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{
    Command, CommandResult, CycleStats, DeviceCommand, DeviceId, DeviceStatus, OutputMode,
    RejectReason, Request, SignalId, Snapshot,
};
use vc_config::{
    BENCH_CRYO_CONFIG, BENCH_CRYO_DEVICES, BENCH_DRIVE_CONFIG, BENCH_DRIVE_DEVICES,
    BENCH_GENEVA_CONFIG, BENCH_GENEVA_DEVICES, Catalogue, Curve, ResolvedBus, ResolvedDevices,
    resolve, resolve_devices,
};
use vc_device::{
    CryoFault, CryoState, CryoStatus, DriveFault, DriveState, DriveStatus, GenevaFault,
    GenevaState, GenevaStatus,
};
use vc_io::{IoBackend, describe_with_devices};
use vc_rt::CyclicTask;

const CYCLE: Duration = Duration::from_millis(10);
const DEVICE: DeviceId = DeviceId(0);
const INTERLOCKED: CommandResult = CommandResult::Rejected(RejectReason::Interlocked);

/// The bench's wires, for the simulator: they take the place of a bus file's
/// own models.
const WIRES: [(&str, &str); 6] = [
    ("do.ch1", "di.ch1"),
    ("relay.ch1", "di.ch5"),
    ("relay.ch2", "di.ch6"),
    ("relay.ch3", "di.ch7"),
    ("relay.ch4", "di.ch8"),
    ("AO", "ai.ch1.value"),
];

/// A set-up: its files, `ao.ch1`'s name in its bus file, and what is changed
/// in its device file for the test.
struct SetUp {
    bus: &'static str,
    devices: &'static str,
    ao: &'static str,
    on_lost: &'static str,
    shorter: &'static [(&'static str, &'static str)],
}

const CRYO: SetUp = SetUp {
    bus: BENCH_CRYO_CONFIG,
    devices: BENCH_CRYO_DEVICES,
    ao: "ao.ch1.value",
    on_lost: "cryo.stop",
    shorter: &[("cooldown_timeout_ms = 90000", "cooldown_timeout_ms = 5000")],
};

const GENEVA: SetUp = SetUp {
    bus: BENCH_GENEVA_CONFIG,
    devices: BENCH_GENEVA_DEVICES,
    ao: "ao.ch1.value",
    on_lost: "geneva.stop",
    shorter: &[("step_timeout_ms = 30000", "step_timeout_ms = 3000")],
};

const DRIVE: SetUp = SetUp {
    bus: BENCH_DRIVE_CONFIG,
    devices: BENCH_DRIVE_DEVICES,
    ao: "ao.speed",
    on_lost: "drive.stop",
    shorter: &[("start_timeout_ms = 20000", "start_timeout_ms = 12000")],
};

impl SetUp {
    /// The device file with its interlock on, and the shorter times.
    fn devices(&self, bus: &ResolvedBus) -> ResolvedDevices {
        let mut text = String::new();
        for line in self.devices.lines() {
            let on = [
                "[[device.interlock]]",
                "commands = ",
                "require = ",
                "reason = ",
            ];
            let bare = line.strip_prefix("# ").unwrap_or(line);
            let line = if on.iter().any(|k| bare.starts_with(k)) {
                bare
            } else {
                line
            };
            text += line;
            text += "\n";
        }
        text += &format!("on_lost = \"{}\"\n", self.on_lost);
        for (from, to) in self.shorter {
            assert!(text.contains(from), "{from}");
            text = text.replace(from, to);
        }
        let devices = resolve_devices("devices.toml", &text, bus).expect("devices");
        assert_eq!(devices.devices[0].interlocks.len(), 1);
        devices
    }

    /// The bus file as it is, or with the bench's wires in place of its
    /// models.
    fn bus(&self, wires: bool) -> ResolvedBus {
        let mut text = self.bus.to_owned();
        if wires {
            text.truncate(text.find("# Simulator only").expect("a simulator part"));
            for (from, to) in WIRES {
                let from = if from == "AO" { self.ao } else { from };
                text += &format!("[[sim.link]]\nfrom = \"{from}\"\nto = \"{to}\"\n");
            }
        }
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        resolve("bus.toml", &text, &catalogue).expect("bus file")
    }
}

struct Rig<B: IoBackend> {
    bus: ResolvedBus,
    task: CyclicTask<B>,
    snap: Snapshot,
    /// On the real bus each cycle waits for its place on a 10 ms grid;
    /// the simulator's bus time counts cycles and needs no waiting.
    real: bool,
    next: Instant,
    /// Bus losses once the bus had settled.
    baseline: u64,
}

impl<B: IoBackend> Rig<B> {
    fn new(set_up: &SetUp, bus: ResolvedBus, backend: B, real: bool) -> Self {
        let devices = set_up.devices(&bus);
        let description = describe_with_devices(&bus, &devices);
        let mut rig = Rig {
            task: CyclicTask::with_devices(backend, &bus, &devices, 100.0),
            snap: Snapshot::for_description(&description),
            bus,
            real,
            next: Instant::now(),
            baseline: 0,
        };
        // Operational and quiet: see the note in `bench_valve`.
        let give_up = Instant::now() + Duration::from_secs(15);
        let (mut quiet, mut losses) = (0, 0);
        while quiet < 100 {
            assert!(Instant::now() < give_up, "the bus never settled");
            rig.step(&[]);
            if rig.snap.bus.is_operational() && rig.snap.bus_losses == losses {
                quiet += 1;
            } else {
                quiet = 0;
                losses = rig.snap.bus_losses;
            }
        }
        rig.baseline = rig.snap.bus_losses;
        rig
    }

    fn id(&self, name: &str) -> SignalId {
        SignalId(u16::try_from(self.bus.signal(name).expect(name)).unwrap())
    }

    /// One cycle; what became of each command.
    fn step(&mut self, commands: &[Command]) -> Vec<CommandResult> {
        let mut outcomes = Vec::new();
        self.task.step(
            commands.iter().copied().map(Request::from),
            CycleStats::default(),
            &mut self.snap,
            &mut outcomes,
        );
        if self.real {
            self.next += CYCLE;
            sleep(self.next.saturating_duration_since(Instant::now()));
        }
        outcomes.iter().map(|o| o.result).collect()
    }

    fn ms(&mut self, ms: u32) {
        for _ in 0..ms / 10 {
            self.step(&[]);
        }
    }

    /// Set an output that no device owns, such as a relay wired to an input.
    fn play(&mut self, name: &str, on: bool) {
        let signal = self.id(name);
        let mode = OutputMode::Manual { on };
        self.step(&[Command::SetDigital { signal, mode }]);
    }

    fn send(&mut self, command: DeviceCommand) -> CommandResult {
        let device = DEVICE;
        self.step(&[Command::Device { device, command }])[0]
    }

    fn applied(&mut self, command: DeviceCommand) {
        assert_eq!(self.send(command), CommandResult::Applied, "{command:?}");
    }

    /// An output as last written.
    fn on(&self, name: &str) -> bool {
        self.snap.is_on(self.id(name))
    }

    fn volts(&self) -> f32 {
        self.snap.eng[self.id("ai.ch1.value").index()]
    }

    fn status(&self) -> DeviceStatus {
        self.snap.devices[0]
    }

    /// Step until `done`, at most `limit_ms` of bus time; how long it took.
    fn until(&mut self, limit_ms: u32, what: &str, done: impl Fn(&Self) -> bool) -> u32 {
        for n in 0..=limit_ms / 10 {
            if done(self) {
                return n * 10;
            }
            self.step(&[]);
        }
        panic!("{what}: not in {limit_ms} ms: {:?}", self.status());
    }

    /// Say what has passed, and what a person should see.
    fn passed(&self, what: &str) {
        let losses = self.snap.bus_losses - self.baseline;
        println!("  {what} [bus losses {losses}]");
        assert_eq!(losses, 0, "the bus was lost by `{what}`");
    }

    /// The same, held for 3 s on the real bus for the meter and the LEDs.
    fn look(&mut self, what: &str) {
        println!("LOOK: {what}");
        if self.real {
            self.ms(3000);
        }
        self.passed("seen");
    }
}

/// Every output to its safe value at the end, also of a test that failed.
impl<B: IoBackend> Drop for Rig<B> {
    fn drop(&mut self) {
        for _ in 0..3 {
            let stats = CycleStats::default();
            self.task.shutdown_step(stats, &mut self.snap);
            if self.real {
                sleep(CYCLE);
            }
        }
    }
}

// The cryo pump: do.ch4 is its compressor, ao.ch1 its sensor's voltage, and
// relay.ch2 the contact that says it runs. relay.ch4 is the interlock.

fn pump<B: IoBackend>(rig: &Rig<B>) -> CryoStatus {
    match rig.status() {
        DeviceStatus::CryoPump(p) => p,
        other => panic!("not a cryo pump: {other:?}"),
    }
}

/// Play the voltage that the sensor has at `kelvin`, and let it settle.
fn kelvin<B: IoBackend>(rig: &mut Rig<B>, curve: &Curve, kelvin: f32) {
    volts(rig, curve.volts(kelvin));
}

fn volts<B: IoBackend>(rig: &mut Rig<B>, value: f32) {
    let signal = rig.id("ao.ch1.value");
    rig.step(&[Command::SetAnalog { signal, value }]);
    rig.ms(100);
}

fn run_the_cryo_pump<B: IoBackend>(rig: &mut Rig<B>) {
    let curves = &rig.bus.curves;
    let curve = curves.iter().find(|c| c.name == "DT-500DRC-E1");
    let curve = curve.expect("its curve").clone();
    let fault = |rig: &Rig<B>, want: CryoFault| {
        let p = pump(rig);
        assert_eq!((p.state, p.fault), (CryoState::Fault, Some(want)));
    };

    println!("Cryo pump: do.ch4 is the compressor, the meter its sensor");
    kelvin(rig, &curve, 290.0);
    assert_eq!(pump(rig).state, CryoState::Off);
    rig.look("0.41 V on the meter: 290 K; do.ch4 off");
    // Where it matters the curve is steep: 80 mV/K.
    for at in [10.0, 15.0, 20.0] {
        kelvin(rig, &curve, at);
        let read = pump(rig).temperature.expect("a temperature");
        println!("  {at} K, {:.3} V: reads {read:.2} K", curve.volts(at));
        assert!((read - at).abs() < 1.0, "{at} K reads {read} K");
    }
    kelvin(rig, &curve, 290.0);

    // The interlock, with relay.ch4 off and then on.
    assert_eq!(rig.send(DeviceCommand::Start), INTERLOCKED);
    rig.play("relay.ch4", true);
    rig.ms(100);
    rig.passed("Start is refused until di.ch8 is on");

    rig.applied(DeviceCommand::Start);
    rig.play("relay.ch2", true);
    rig.ms(1000);
    assert_eq!(pump(rig).state, CryoState::Cooling);
    assert!(rig.on("do.ch4"));
    kelvin(rig, &curve, 12.0);
    assert_eq!(pump(rig).state, CryoState::Cold);
    rig.look("2.02 V on the meter: 12 K, cold; do.ch4 on");

    // Warm for less than its 3 s, and then for longer. The compressor runs on.
    kelvin(rig, &curve, 40.0);
    rig.ms(1500);
    assert_eq!(pump(rig).state, CryoState::Cold);
    kelvin(rig, &curve, 12.0);
    rig.ms(500);
    kelvin(rig, &curve, 40.0);
    rig.until(4000, "warm", |r| pump(r).state == CryoState::Fault);
    fault(rig, CryoFault::Warm);
    rig.look("do.ch4 still on: a warm pump is a fault, and its compressor runs on");
    kelvin(rig, &curve, 12.0);
    rig.applied(DeviceCommand::Reset);
    rig.ms(50);
    assert_eq!(pump(rig).state, CryoState::Cold);
    assert!(rig.on("do.ch4"));
    rig.passed("Reset leaves the compressor on, and it is cold again");

    rig.play("relay.ch2", false);
    let after = rig.until(1000, "compressor lost", |r| {
        pump(r).state == CryoState::Fault
    });
    fault(rig, CryoFault::CompressorLost);
    println!("  compressor lost {after} ms after its contact opened");
    assert!((480..=600).contains(&after), "{after} ms");
    rig.play("relay.ch2", true);
    rig.ms(100);
    rig.applied(DeviceCommand::Reset);
    rig.ms(50);

    volts(rig, 0.0);
    fault(rig, CryoFault::IoInvalid);
    assert_eq!(pump(rig).temperature, None);
    rig.passed("0 V, as from a wire that is off, is no temperature");
    kelvin(rig, &curve, 12.0);
    rig.applied(DeviceCommand::Reset);
    rig.ms(50);
    assert_eq!(pump(rig).state, CryoState::Cold);

    // The interlock lost: its trip stops the compressor.
    rig.play("relay.ch4", false);
    rig.until(200, "the trip", |r| pump(r).state == CryoState::Off);
    assert!(!rig.on("do.ch4"));
    rig.look("do.ch4 off: the interlock was lost");
    rig.play("relay.ch4", true);
    rig.ms(100);

    kelvin(rig, &curve, 290.0);
    rig.applied(DeviceCommand::Start);
    let after = rig.until(6000, "the cool-down time-out", |r| {
        pump(r).state == CryoState::Fault
    });
    fault(rig, CryoFault::CooldownTimeout);
    println!("  not cold in 5 s: time-out after {after} ms");
    assert!((4950..=5050).contains(&after), "{after} ms");
    assert!(rig.on("do.ch4"));

    rig.step(&[Command::AllOff]);
    rig.ms(50);
    assert!(!rig.on("do.ch4") && !rig.on("relay.ch2"));
    rig.look("All off: do.ch4 off, every relay open, 0 V");
}

// The Geneva indexer: do.ch4 is its motor and do.ch5 its direction, relay.ch1
// its index, and relays 2 to 4 its pocket sensors. do.ch1 is the interlock.

fn crucible<B: IoBackend>(rig: &Rig<B>) -> GenevaStatus {
    match rig.status() {
        DeviceStatus::GenevaIndexer(g) => g,
        other => panic!("not an indexer: {other:?}"),
    }
}

/// The pocket sensors at `code`, set between two indexes as they change on a
/// real one, so that no relay is still moving when the index comes on.
fn code<B: IoBackend>(rig: &mut Rig<B>, code: u8) {
    for (bit, relay) in ["relay.ch2", "relay.ch3", "relay.ch4"].iter().enumerate() {
        rig.play(relay, code >> bit & 1 != 0);
    }
    rig.ms(200);
}

/// One turn of the motor, ending at an index with `at` on the sensors.
fn turn<B: IoBackend>(rig: &mut Rig<B>, at: u8) {
    rig.play("relay.ch1", false);
    rig.ms(200);
    code(rig, at);
    rig.play("relay.ch1", true);
}

fn at_rest_in<B: IoBackend>(rig: &mut Rig<B>, pocket: u8) {
    rig.until(500, "at rest", |r| {
        crucible(r).state == GenevaState::AtPosition
    });
    assert_eq!(crucible(rig).pocket, Some(pocket));
    assert!(!rig.on("do.ch4") && !rig.on("do.ch5"));
}

/// Go to `to`, which has to begin by turning the motor on.
fn go<B: IoBackend>(rig: &mut Rig<B>, to: u8) {
    rig.applied(DeviceCommand::GoTo(f32::from(to)));
    rig.until(1500, "the motor on", |r| r.on("do.ch4"));
}

fn run_the_geneva_indexer<B: IoBackend>(rig: &mut Rig<B>) {
    let failed = |rig: &mut Rig<B>, limit_ms: u32, want: GenevaFault| {
        let after = rig.until(limit_ms, "a fault", |r| {
            crucible(r).state == GenevaState::Fault
        });
        assert_eq!(crucible(rig).fault, Some(want));
        assert!(!rig.on("do.ch4"));
        rig.passed(&format!("{want:?} after {after} ms, and the motor is off"));
    };

    println!("Geneva indexer: do.ch4 is the motor, do.ch5 the direction");
    assert_eq!(crucible(rig).state, GenevaState::Unknown);
    code(rig, 1);
    rig.play("relay.ch1", true);
    at_rest_in(rig, 1);
    rig.passed("the index comes on: at pocket 1");

    assert_eq!(rig.send(DeviceCommand::GoTo(3.0)), INTERLOCKED);
    rig.play("do.ch1", true);
    rig.ms(100);
    rig.passed("Go is refused until di.ch1 is on");
    for bad in [0.0, 2.5, 7.0] {
        assert_ne!(rig.send(DeviceCommand::GoTo(bad)), CommandResult::Applied);
    }
    rig.passed("pockets 0, 2.5, and 7 are refused");

    // Forward by two pockets: the motor runs on past the first.
    go(rig, 3);
    assert!(!rig.on("do.ch5"));
    turn(rig, 2);
    rig.ms(100);
    assert!(rig.on("do.ch4"), "past pocket 2");
    turn(rig, 3);
    let after = rig.until(200, "the motor off", |r| !r.on("do.ch4"));
    at_rest_in(rig, 3);
    println!("  1 to 3, forward: the motor off {after} ms after the index relay was set");
    rig.look("do.ch4 and do.ch5 off, relays 1, 2, and 3 closed: pocket 3");

    // Back is shorter: the direction first, and the motor 0.5 s later.
    rig.applied(DeviceCommand::GoTo(1.0));
    rig.until(700, "the direction on", |r| r.on("do.ch5"));
    assert!(!rig.on("do.ch4"), "the motor waits for the direction");
    let after = rig.until(700, "the motor on", |r| r.on("do.ch4"));
    println!("  3 to 1, backward: the motor on {after} ms after the direction");
    assert!((480..=520).contains(&after), "{after} ms");
    turn(rig, 2);
    turn(rig, 1);
    rig.until(200, "the motor off", |r| !r.on("do.ch4"));
    rig.until(1500, "the direction off", |r| !r.on("do.ch5"));
    at_rest_in(rig, 1);
    rig.passed("at pocket 1, the direction off again");

    // Stopped between pockets, and on from there.
    go(rig, 2);
    rig.play("relay.ch1", false);
    rig.ms(200);
    rig.applied(DeviceCommand::Stop);
    rig.ms(100);
    assert!(!rig.on("do.ch4"));
    assert_eq!(crucible(rig).state, GenevaState::Unknown);
    go(rig, 2);
    turn(rig, 2);
    at_rest_in(rig, 2);
    rig.passed("stopped between two pockets, and then to pocket 2");

    // The interlock lost in a move: its trip stops the motor.
    go(rig, 3);
    rig.play("do.ch1", false);
    rig.until(200, "the trip", |r| !r.on("do.ch4"));
    rig.play("do.ch1", true);
    at_rest_in(rig, 2);
    rig.passed("the motor stops when di.ch1 is lost");

    go(rig, 3);
    failed(rig, 3500, GenevaFault::MoveTimeout);
    rig.applied(DeviceCommand::Reset);
    at_rest_in(rig, 2);

    go(rig, 3);
    turn(rig, 5);
    failed(rig, 200, GenevaFault::WrongPosition);
    rig.applied(DeviceCommand::Reset);
    at_rest_in(rig, 5);

    // Seven, all three on, is no pocket's code.
    go(rig, 6);
    turn(rig, 7);
    failed(rig, 200, GenevaFault::NoPosition);
    code(rig, 5);
    rig.applied(DeviceCommand::Reset);
    at_rest_in(rig, 5);

    // The motor is off at pocket 6, and the index goes off again.
    go(rig, 6);
    turn(rig, 6);
    at_rest_in(rig, 6);
    rig.play("relay.ch1", false);
    failed(rig, 500, GenevaFault::Overran);
    rig.play("relay.ch1", true);
    rig.ms(100);
    rig.applied(DeviceCommand::Reset);
    at_rest_in(rig, 6);

    // And long after, it is lost.
    rig.ms(3500);
    rig.play("relay.ch1", false);
    failed(rig, 500, GenevaFault::PositionLost);
    rig.play("relay.ch1", true);
    rig.ms(100);
    rig.applied(DeviceCommand::Reset);
    at_rest_in(rig, 6);

    go(rig, 1);
    rig.step(&[Command::AllOff]);
    rig.ms(50);
    assert!(!rig.on("do.ch4") && !rig.on("do.ch5") && !rig.on("relay.ch1"));
    rig.look("All off in a move: do.ch4 and do.ch5 off, every relay open");
}

// The rotation drive: ao.ch1 is its speed, 60 turns a minute at 10 V, and
// relay.ch2 the sensor that is on once a turn. relay.ch4 is the interlock.

fn dome<B: IoBackend>(rig: &Rig<B>) -> DriveStatus {
    match rig.status() {
        DeviceStatus::RotationDrive(d) => d,
        other => panic!("not a drive: {other:?}"),
    }
}

/// The sensor on for 100 ms, and then off for the rest of a second.
fn pulse<B: IoBackend>(rig: &mut Rig<B>) {
    rig.play("relay.ch2", true);
    rig.ms(90);
    rig.play("relay.ch2", false);
    rig.ms(890);
}

/// What the wire from ao.ch1 brings back, within 50 mV.
fn meter<B: IoBackend>(rig: &mut Rig<B>, want: f32) {
    rig.ms(100);
    let volts = rig.volts();
    assert!((volts - want).abs() < 0.05, "{volts} V, not {want}");
}

fn run_the_rotation_drive<B: IoBackend>(rig: &mut Rig<B>) {
    let state = |want: DriveState| move |r: &Rig<B>| dome(r).state == want;
    let rest = |rig: &mut Rig<B>, want: DriveState| {
        rig.until(3500, "standing still", state(want));
        meter(rig, 0.0);
    };

    println!("Rotation drive: the meter is its speed, 10 V for 60 turns a minute");
    rest(rig, DriveState::Stopped);
    assert_eq!(rig.send(DeviceCommand::StartAt(30.0)), INTERLOCKED);
    assert_eq!(rig.send(DeviceCommand::Park), INTERLOCKED);
    rig.play("relay.ch4", true);
    rig.ms(100);
    rig.passed("Start and Park are refused until di.ch8 is on");
    for bad in [0.0, 5.0, 61.0] {
        assert_ne!(
            rig.send(DeviceCommand::StartAt(bad)),
            CommandResult::Applied
        );
    }
    rig.passed("0, 5, and 61 turns a minute are refused");

    rig.applied(DeviceCommand::StartAt(30.0));
    assert_eq!(dome(rig).state, DriveState::Starting);
    pulse(rig);
    assert_eq!(dome(rig).state, DriveState::Running);
    println!("LOOK: 5.00 V on the meter, and relay 2 clicking once a second");
    for _ in 0..4 {
        pulse(rig);
    }
    meter(rig, 5.0);
    let measured = dome(rig).measured.expect("a measured speed");
    println!("  a pulse a second: measured {measured:.1} turns a minute");
    rig.passed("running");

    // The pulses stop: a turn may take 3 s at this speed.
    rig.until(4000, "stalled", state(DriveState::Fault));
    assert_eq!(dome(rig).fault, Some(DriveFault::Stalled));
    meter(rig, 0.0);
    rig.look("0 V: with no pulse it is stalled, and stopped");
    rig.applied(DeviceCommand::Reset);
    rest(rig, DriveState::Stopped);

    rig.applied(DeviceCommand::StartAt(60.0));
    meter(rig, 10.0);
    let after = rig.until(12500, "a start time-out", state(DriveState::Fault));
    assert_eq!(dome(rig).fault, Some(DriveFault::StartTimeout));
    println!("  no first pulse: time-out after {} ms", after + 100);
    meter(rig, 0.0);
    rig.applied(DeviceCommand::Reset);
    rest(rig, DriveState::Stopped);

    // From rest it parks at the first pulse.
    rig.applied(DeviceCommand::Park);
    meter(rig, 1.25);
    rig.look("1.25 V: parking, 7.5 turns a minute");
    rig.play("relay.ch2", true);
    let after = rig.until(200, "the speed at zero", |r| dome(r).speed == 0.0);
    println!("  the speed at zero {after} ms after the sensor relay was set");
    rig.play("relay.ch2", false);
    rest(rig, DriveState::Parked);
    rig.passed("parked at the first pulse");

    // From turning, at the second.
    rig.applied(DeviceCommand::StartAt(30.0));
    pulse(rig);
    pulse(rig);
    rig.applied(DeviceCommand::Park);
    pulse(rig);
    assert_eq!(dome(rig).state, DriveState::Parking);
    pulse(rig);
    rest(rig, DriveState::Parked);
    rig.passed("parked at the second pulse when it was turning");

    // One pulse at rest is nothing; a second one says that it turns.
    pulse(rig);
    assert_eq!(dome(rig).state, DriveState::Parked);
    pulse(rig);
    assert_eq!(dome(rig).fault, Some(DriveFault::TurnsWhenStopped));
    rig.passed("two pulses at rest: it turns when it is stopped");
    rig.applied(DeviceCommand::Reset);
    rest(rig, DriveState::Stopped);

    // The interlock lost: its trip stops the drive.
    rig.applied(DeviceCommand::StartAt(30.0));
    pulse(rig);
    rig.play("relay.ch4", false);
    rig.until(200, "the trip", |r| dome(r).speed == 0.0);
    rest(rig, DriveState::Stopped);
    rig.passed("the speed goes to zero when di.ch8 is lost");
    rig.play("relay.ch4", true);
    rig.ms(100);

    rig.applied(DeviceCommand::StartAt(30.0));
    pulse(rig);
    rig.step(&[Command::AllOff]);
    meter(rig, 0.0);
    rig.look("All off: 0 V, every relay open");
}

fn on_the_simulator(set_up: &SetUp) -> Rig<vc_sim::SimBackend> {
    let bus = set_up.bus(true);
    let sim = vc_sim::SimBackend::new(&bus, true);
    Rig::new(set_up, bus, sim, false)
}

#[test]
fn the_cryo_pumps_script_runs_on_the_simulator() {
    run_the_cryo_pump(&mut on_the_simulator(&CRYO));
}

#[test]
fn the_geneva_indexers_script_runs_on_the_simulator() {
    run_the_geneva_indexer(&mut on_the_simulator(&GENEVA));
}

#[test]
fn the_rotation_drives_script_runs_on_the_simulator() {
    run_the_rotation_drive(&mut on_the_simulator(&DRIVE));
}

/// The timing run's set-up, `tools/bench/evaporator`, as the checklist in
/// docs/target-setup.md has it: the three keep their outputs on for longer
/// than the half hour, with nobody playing their sensors.
#[test]
fn the_three_together_keep_their_outputs_on() {
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let bus = include_str!("../../../tools/bench/evaporator/bus.toml");
    let bus = resolve("bus.toml", bus, &catalogue).expect("bus file");
    let devices = include_str!("../../../tools/bench/evaporator/devices.toml");
    let devices = resolve_devices("devices.toml", devices, &bus).expect("devices");
    let mut snap = Snapshot::for_description(&describe_with_devices(&bus, &devices));
    let sim = vc_sim::SimBackend::new(&bus, true);
    let mut task = CyclicTask::with_devices(sim, &bus, &devices, 100.0);
    let mut run = |snap: &mut Snapshot, seconds: u32, commands: &[Command]| {
        let mut outcomes = Vec::new();
        let first = commands.iter().copied().map(Request::from);
        task.step(first, CycleStats::default(), snap, &mut outcomes);
        for _ in 0..seconds * 100 {
            task.step([], CycleStats::default(), snap, &mut outcomes);
        }
        for o in &outcomes {
            assert_eq!(o.result, CommandResult::Applied);
        }
    };
    let id = |name: &str| SignalId(u16::try_from(bus.signal(name).expect(name)).unwrap());
    let value = Command::SetAnalog {
        signal: id("ao.ch1.value"),
        value: 0.405,
    };
    run(&mut snap, 4, &[value]);
    let to = |n: u16, command| Command::Device {
        device: DeviceId(n),
        command,
    };
    let starts = [
        to(0, DeviceCommand::Start),
        to(1, DeviceCommand::GoTo(2.0)),
        to(2, DeviceCommand::StartAt(30.0)),
    ];
    run(&mut snap, 1, &starts);
    let on = |snap: &Snapshot| {
        assert!(snap.is_on(id("do.ch6")) && snap.is_on(id("do.ch4")));
        assert_eq!(snap.eng[id("ao.speed").index()].round(), 30.0);
    };
    on(&snap);
    run(&mut snap, 40 * 60, &[]);
    on(&snap);
}

#[cfg(feature = "igh")]
mod real {
    use super::*;
    use vc_ethercat::IghBackend;

    fn on_the_bench(set_up: &SetUp) -> Rig<IghBackend> {
        let bus = set_up.bus(false);
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        let igh = IghBackend::open(0, &bus, &catalogue).expect("open the bus");
        Rig::new(set_up, bus, igh, true)
    }

    #[test]
    #[ignore = "needs the bench hardware"]
    fn the_cryo_pump_on_the_real_bus() {
        run_the_cryo_pump(&mut on_the_bench(&CRYO));
    }

    #[test]
    #[ignore = "needs the bench hardware"]
    fn the_geneva_indexer_on_the_real_bus() {
        run_the_geneva_indexer(&mut on_the_bench(&GENEVA));
    }

    #[test]
    #[ignore = "needs the bench hardware"]
    fn the_rotation_drive_on_the_real_bus() {
        run_the_rotation_drive(&mut on_the_bench(&DRIVE));
    }
}
