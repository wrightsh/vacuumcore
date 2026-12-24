//! Interlock trips (Goal 8 step 8.8). The same steps run on the simulator
//! with every `cargo test`, and on the real bus when asked, with the bench
//! wiring as it is (the `ao.ch2` to `ai.ch2` loopback wire, and `relay.ch4`
//! to `di.ch8`):
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_trips \
//!     -- --ignored --test-threads 1 --nocapture
//! ```
//!
//! `tools/bench/interlocks/devices.toml`: the gate valve on `do.ch5` (an
//! LED) closes by itself with the gauge (`ao.ch2` playing `ai.ch2`) above
//! 0.1 mbar, 5 V, unless the arm switch (`relay.ch4` playing `di.ch8`) is
//! off.

#![allow(clippy::unwrap_used)] // test helpers

use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{
    Command, CommandResult, CycleStats, DeviceCommand, DeviceId, DeviceStatus, InterlockAction,
    OutputMode, RejectReason, Request, SignalId, Snapshot,
};
use vc_config::{
    BENCH_CONFIG, BENCH_INTERLOCK_DEVICES, Catalogue, ResolvedBus, resolve, resolve_devices,
};
use vc_device::{ValveFault, ValveState};
use vc_io::{IoBackend, describe_with_devices};
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

const CYCLE: Duration = Duration::from_millis(10);
const GAUGE: DeviceId = DeviceId(2);
const GATE: DeviceId = DeviceId(3);
const APPLIED: CommandResult = CommandResult::Applied;
const INTERLOCKED: CommandResult = CommandResult::Rejected(RejectReason::Interlocked);

struct Rig<B: IoBackend> {
    bus: ResolvedBus,
    task: CyclicTask<B>,
    snap: Snapshot,
    /// On the real bus: steps are on a 10 ms grid, and pause to be seen.
    real: bool,
    next: Instant,
    seq: u32,
    /// Bus losses when the test settled; any more name the step they
    /// happened in.
    losses: u64,
}

fn bench() -> ResolvedBus {
    resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap()
}

impl<B: IoBackend> Rig<B> {
    /// The bench file, with `more` after the gate valve's `on_lost`.
    fn new(backend: B, bus: ResolvedBus, more: &str, real: bool) -> Self {
        let line = "on_lost = \"valve.close\"";
        assert_eq!(BENCH_INTERLOCK_DEVICES.matches(line).count(), 1);
        let text = BENCH_INTERLOCK_DEVICES.replace(line, &format!("{more}{line}"));
        let devices = resolve_devices("devices.toml", &text, &bus).unwrap();
        let description = describe_with_devices(&bus, &devices);
        assert_eq!(description.devices[GAUGE.index()].name, "chamber.g1");
        assert_eq!(description.devices[GATE.index()].name, "chamber.v_gate");
        let mut r = Rig {
            task: CyclicTask::with_devices(backend, &bus, &devices, 100.0),
            snap: Snapshot::for_description(&description),
            bus,
            real,
            next: Instant::now(),
            seq: 0,
            losses: 0,
        };
        // Operational and quiet for 100 cycles (see bench_valve.rs), with
        // the arm home and the chamber at 0.01 mbar (4 V).
        let give_up = Instant::now() + Duration::from_secs(15);
        let (mut quiet, mut losses) = (0, 0);
        while quiet < 100 {
            assert!(Instant::now() < give_up, "the bus never settled");
            r.arm(true);
            r.volts(4.0);
            if r.snap.bus.is_operational() && r.snap.bus_losses == losses {
                quiet += 1;
            } else {
                quiet = 0;
                losses = r.snap.bus_losses;
            }
        }
        r.losses = r.snap.bus_losses;
        // The bus can drop while it starts, which faults every valve, one
        // with no switches too (D70). Only that is reset, and it is said.
        for device in [DeviceId(0), DeviceId(1), GATE] {
            let DeviceStatus::Valve(v) = r.snap.devices[device.index()] else {
                panic!("not a valve");
            };
            if v.state == ValveState::Fault {
                println!(
                    "{device:?} {:?} after {} startup bus losses: Reset",
                    v.fault, r.losses
                );
                assert!(r.losses > 0, "a fault with no bus loss");
                assert_eq!(v.fault, Some(ValveFault::IoInvalid));
                let command = DeviceCommand::Reset;
                let got = r.step(&[Command::Device { device, command }]);
                assert_eq!(got, [CommandResult::Applied]);
            }
        }
        r.run(100);
        assert_eq!(
            r.gate(),
            ValveState::Closed,
            "{:?}, losses {} then {}",
            r.snap.devices[GATE.index()],
            r.losses,
            r.snap.bus_losses
        );
        assert_eq!(r.marks(), (0, 0, 0));
        r
    }

    fn step(&mut self, commands: &[Command]) -> Vec<CommandResult> {
        let first = self.seq + 1;
        let requests: Vec<Request> = commands
            .iter()
            .map(|c| {
                self.seq += 1;
                Request::new(self.seq, *c)
            })
            .collect();
        let mut outcomes = Vec::new();
        let stats = CycleStats::default();
        self.task
            .step(requests, stats, &mut self.snap, &mut outcomes);
        if self.real {
            self.next += CYCLE;
            sleep(self.next.saturating_duration_since(Instant::now()));
        }
        (first..=self.seq)
            .map(|seq| outcomes.iter().find(|o| o.seq == seq).unwrap().result)
            .collect()
    }

    fn run(&mut self, cycles: u32) {
        for _ in 0..cycles {
            self.step(&[]);
        }
    }

    fn signal(&self, name: &str) -> SignalId {
        SignalId(u16::try_from(self.bus.signal(name).unwrap()).unwrap())
    }

    /// The robot arm's home switch.
    fn arm(&mut self, home: bool) {
        let signal = self.signal("relay.ch4");
        let mode = OutputMode::Manual { on: home };
        self.step(&[Command::SetDigital { signal, mode }]);
    }

    /// The gauge's voltage: 5 V is 0.1 mbar.
    fn volts(&mut self, value: f32) {
        let signal = self.signal("ao.ch2.value");
        self.step(&[Command::SetAnalog { signal, value }]);
    }

    fn device(&mut self, command: DeviceCommand) -> CommandResult {
        let device = GATE;
        self.step(&[Command::Device { device, command }])[0]
    }

    fn latch(&mut self, action: InterlockAction) -> CommandResult {
        let device = GATE;
        self.step(&[Command::Interlock { device, action }])[0]
    }

    fn gate(&self) -> ValveState {
        match self.snap.devices[GATE.index()] {
            DeviceStatus::Valve(v) => v.state,
            other => panic!("not a valve: {other:?}"),
        }
    }

    /// The gate valve's unmet, tripped, and held bits.
    fn marks(&self) -> (u16, u16, u16) {
        let s = self.snap.interlocks[GATE.index()];
        (s.unmet, s.tripped, s.held)
    }

    fn led(&self) -> bool {
        self.snap.raw[self.bus.signal("do.ch5").unwrap()] != 0
    }

    fn settle(&mut self, state: ValveState) {
        for _ in 0..500 {
            if self.gate() == state {
                return;
            }
            self.step(&[]);
        }
        panic!("the gate valve is {:?}, not {state:?}", self.gate());
    }

    fn open(&mut self) {
        assert_eq!(self.device(DeviceCommand::Open), APPLIED);
        self.settle(ValveState::Open);
    }

    /// Say what the LED should show, hold it there for a person to see,
    /// and check the output and that no bus loss happened.
    fn report(&mut self, step: &str, on: bool) {
        println!("{step}: do.ch5 LED {}", if on { "ON" } else { "off" });
        if self.real {
            self.run(150);
        }
        assert_eq!(self.led(), on, "{step}");
        assert_eq!(self.snap.bus_losses, self.losses, "bus lost during: {step}");
    }
}

fn trips<B: IoBackend>(mut r: Rig<B>) {
    r.report("start", false);
    r.open();
    r.report("open at 0.01 mbar", true);

    // 10 mbar. The gauge is before the valve in the file, so the valve
    // acts in the cycle the gauge reads it.
    r.volts(7.0);
    let mut crossed = None;
    let mut acted = None;
    for _ in 0..100 {
        if let DeviceStatus::Gauge(g) = r.snap.devices[GAUGE.index()]
            && g.pressure.is_none_or(|p| p >= 0.1)
        {
            crossed = crossed.or(Some(r.snap.cycle));
        }
        if !r.led() {
            acted = acted.or(Some(r.snap.cycle));
        }
        r.step(&[]);
    }
    let (crossed, acted) = (crossed.unwrap(), acted.unwrap());
    println!("the reading crossed in cycle {crossed}, the output went off in {acted}");
    assert!((crossed..=crossed + 2).contains(&acted));
    r.settle(ValveState::Closed);
    assert_eq!(r.marks(), (0b01, 0b01, 0));
    r.report("10 mbar: tripped", false);
    assert_eq!(r.device(DeviceCommand::Open), INTERLOCKED);
    r.report("Open refused at 10 mbar", false);

    r.volts(4.0);
    r.run(50);
    assert_eq!(r.marks(), (0, 0b01, 0));
    r.report("0.01 mbar again: stays closed", false);
    r.open();
    assert_eq!(r.marks(), (0, 0, 0));
    r.report("opened again", true);

    // The override suspends it, and its release trips.
    assert_eq!(r.latch(InterlockAction::Override), APPLIED);
    r.volts(7.0);
    r.run(50);
    assert_eq!(r.gate(), ValveState::Open);
    r.report("10 mbar with the override on", true);
    assert_eq!(r.latch(InterlockAction::Release), APPLIED);
    r.settle(ValveState::Closed);
    assert_eq!(r.marks().1, 0b01);
    r.report("override released: tripped", false);

    // Held while the arm is out, and let through when it is home.
    r.volts(4.0);
    r.run(50);
    r.open();
    r.arm(false);
    r.run(50);
    r.volts(7.0);
    r.run(50);
    assert_eq!(r.marks(), (0b11, 0, 0b01));
    r.report("10 mbar with the arm out: held", true);
    r.arm(true);
    r.settle(ValveState::Closed);
    assert_eq!(r.marks(), (0b01, 0b01, 0));
    r.report("arm home: tripped", false);

    // All off with a trip held. It also switches off ao.ch2 and relay.ch4,
    // which play the gauge and the arm.
    r.volts(4.0);
    r.run(50);
    r.open();
    r.arm(false);
    r.run(50);
    r.volts(7.0);
    r.run(50);
    assert_eq!(r.marks().2, 0b01);
    r.step(&[Command::AllOff]);
    assert!(!r.led(), "off in the cycle of All off");
    r.settle(ValveState::Closed);
    r.report("All off with a trip held", false);
    r.report("end", false);
}

fn delay<B: IoBackend>(mut r: Rig<B>) {
    r.open();
    // Above 0.1 mbar for 200 ms, against a delay of 500 ms.
    r.volts(7.0);
    r.run(20);
    r.volts(4.0);
    r.run(100);
    assert_eq!((r.gate(), r.marks().1), (ValveState::Open, 0));
    r.report("a 200 ms rise with a 500 ms delay: stays open", true);
    // For a second.
    r.volts(7.0);
    r.run(100);
    assert_eq!(r.marks().1, 0b01);
    r.settle(ValveState::Closed);
    r.report("a 1 s rise: tripped", false);
}

const DELAY: &str = "on_lost_delay_ms = 500\n";

#[test]
fn trips_on_the_simulator() {
    let bus = bench();
    trips(Rig::new(SimBackend::new(&bus, true), bus, "", false));
}

#[test]
fn a_delay_on_the_simulator() {
    let bus = bench();
    delay(Rig::new(SimBackend::new(&bus, true), bus, DELAY, false));
}

#[cfg(feature = "igh")]
fn igh(more: &str) -> Rig<vc_ethercat::IghBackend> {
    let bus = bench();
    let catalogue = Catalogue::builtin().unwrap();
    let backend = vc_ethercat::IghBackend::open(0, &bus, &catalogue).unwrap();
    Rig::new(backend, bus, more, true)
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench on the real bus"]
fn trips_on_the_bench() {
    trips(igh(""));
}

#[cfg(feature = "igh")]
#[test]
#[ignore = "needs the bench on the real bus"]
fn a_delay_on_the_bench() {
    delay(igh(DELAY));
}
