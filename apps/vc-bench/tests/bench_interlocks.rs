//! Software interlocks on the real bus (Goal 6 step 6.8). Ignored by
//! default; run on the target with the bench wiring as it is (the
//! `ao.ch2` to `ai.ch2` loopback wire, and `relay.ch4` to `di.ch8`):
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_interlocks \
//!     -- --ignored --test-threads 1 --nocapture
//! ```
//!
//! `configs/bench-interlock-devices.toml`: the oxygen valve on `do.ch2`
//! and the hydrogen valve on `do.ch3` block each other; the gate valve on
//! `do.ch5` opens only with the gauge (`ao.ch2` playing `ai.ch2`) below
//! 0.1 mbar and closes only with the arm switch (`relay.ch4` playing
//! `di.ch8`) on. Every output is an LED.

#![cfg(feature = "igh")]
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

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
use vc_ethercat::IghBackend;
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;

const CYCLE: Duration = Duration::from_millis(10);
const O2: DeviceId = DeviceId(0);
const H2: DeviceId = DeviceId(1);
const GATE: DeviceId = DeviceId(3);
const INTERLOCKED: CommandResult = CommandResult::Rejected(RejectReason::Interlocked);

struct Rig {
    bus: ResolvedBus,
    task: CyclicTask<IghBackend>,
    snap: Snapshot,
    next: Instant,
    seq: u32,
    /// Bus losses when the test settled; any more name the step they
    /// happened in.
    losses: u64,
}

impl Rig {
    fn open() -> Self {
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).expect("bench file");
        let devices = resolve_devices(
            "bench-interlock-devices.toml",
            BENCH_INTERLOCK_DEVICES,
            &bus,
        )
        .expect("devices");
        let names: Vec<_> = devices.devices.iter().map(|d| d.full_name()).collect();
        assert_eq!(
            names,
            ["gasbox.v_o2", "gasbox.v_h2", "chamber.g1", "chamber.v_gate"]
        );
        let igh = IghBackend::open(0, &bus, &catalogue).expect("open the bus");
        let description = describe_with_devices(&bus, &devices);
        let mut rig = Rig {
            task: CyclicTask::with_devices(igh, &bus, &devices, 100.0),
            snap: Snapshot::for_description(&description),
            next: Instant::now(),
            bus,
            seq: 0,
            losses: 0,
        };
        // Operational and quiet for 100 cycles (see bench_valve.rs), with
        // the arm home and the chamber at 0.01 mbar (4 V).
        let give_up = Instant::now() + Duration::from_secs(15);
        let mut quiet = 0;
        let mut losses = 0;
        while quiet < 100 {
            assert!(Instant::now() < give_up, "the bus never settled");
            rig.set_digital("relay.ch4", true);
            rig.set_volts(4.0);
            if rig.snap.bus.is_operational() && rig.snap.bus_losses == losses {
                quiet += 1;
            } else {
                quiet = 0;
                losses = rig.snap.bus_losses;
            }
        }
        rig.losses = rig.snap.bus_losses;
        // The bus can drop while it starts, which faults every valve, one
        // with no switches too (D70). Only that is reset, and it is said.
        for device in [O2, H2, GATE] {
            let DeviceStatus::Valve(v) = rig.snap.devices[device.index()] else {
                panic!("not a valve");
            };
            if v.state == ValveState::Fault {
                println!(
                    "{device:?} {:?} after {} startup bus losses: Reset",
                    v.fault, rig.losses
                );
                assert!(rig.losses > 0, "a fault with no bus loss");
                assert_eq!(v.fault, Some(ValveFault::IoInvalid));
                let command = DeviceCommand::Reset;
                let got = rig.step(&[Command::Device { device, command }]);
                assert_eq!(got, [CommandResult::Applied]);
            }
        }
        rig.run(100);
        for d in [O2, H2, GATE] {
            assert_eq!(rig.valve(d), ValveState::Closed);
        }
        assert!(
            rig.snap.interlocks.iter().all(|i| i.unmet == 0),
            "{:?}",
            rig.snap.interlocks
        );
        rig
    }

    fn id(&self, name: &str) -> SignalId {
        SignalId(u16::try_from(self.bus.signal(name).expect("signal")).unwrap())
    }

    /// One cycle on an absolute 10 ms grid with `commands`; their results.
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
        self.task.step(
            requests,
            CycleStats::default(),
            &mut self.snap,
            &mut outcomes,
        );
        self.next += CYCLE;
        sleep(self.next.saturating_duration_since(Instant::now()));
        (first..=self.seq)
            .map(|seq| {
                outcomes
                    .iter()
                    .find(|o| o.seq == seq)
                    .expect("an outcome")
                    .result
            })
            .collect()
    }

    fn run(&mut self, cycles: u32) {
        for _ in 0..cycles {
            self.step(&[]);
        }
    }

    fn set_digital(&mut self, name: &str, on: bool) {
        let signal = self.id(name);
        self.step(&[Command::SetDigital {
            signal,
            mode: OutputMode::Manual { on },
        }]);
    }

    /// The gauge's voltage, then time for the loopback and the filter.
    fn set_volts(&mut self, value: f32) {
        let signal = self.id("ao.ch2.value");
        self.step(&[Command::SetAnalog { signal, value }]);
    }

    fn device(&mut self, device: DeviceId, command: DeviceCommand) -> CommandResult {
        self.step(&[Command::Device { device, command }])[0]
    }

    fn latch(&mut self, device: DeviceId, action: InterlockAction) -> CommandResult {
        self.step(&[Command::Interlock { device, action }])[0]
    }

    fn valve(&self, device: DeviceId) -> ValveState {
        match self.snap.devices[device.index()] {
            DeviceStatus::Valve(v) => v.state,
            other => panic!("not a valve: {other:?}"),
        }
    }

    fn settle(&mut self, device: DeviceId, state: ValveState) {
        let give_up = Instant::now() + Duration::from_secs(5);
        while self.valve(device) != state {
            assert!(
                Instant::now() < give_up,
                "{device:?} is {:?}",
                self.valve(device)
            );
            self.step(&[]);
        }
    }

    /// Print what the LEDs should show, and check no bus loss so far.
    fn report(&self, step: &str, leds: &str) {
        println!("{step}: LEDs {leds}");
        assert_eq!(self.snap.bus_losses, self.losses, "bus lost during: {step}");
    }
}

#[test]
#[ignore = "needs the bench on the real bus"]
fn interlocks_on_the_bench() {
    let mut r = Rig::open();
    r.report("start", "do.ch2, do.ch3, do.ch5 off");

    // Both Opens in one cycle: oxygen steps first and opens; hydrogen sees
    // it no longer closed and is refused.
    let got = r.step(&[
        Command::Device {
            device: H2,
            command: DeviceCommand::Open,
        },
        Command::Device {
            device: O2,
            command: DeviceCommand::Open,
        },
    ]);
    assert_eq!(got, [INTERLOCKED, CommandResult::Applied]);
    r.settle(O2, ValveState::Open);
    r.run(30);
    assert_eq!(r.valve(H2), ValveState::Closed);
    r.report("two Opens in one cycle", "do.ch2 on, do.ch3 off");

    assert_eq!(r.device(H2, DeviceCommand::Open), INTERLOCKED);
    assert_eq!(r.device(O2, DeviceCommand::Close), CommandResult::Applied);
    r.settle(O2, ValveState::Closed);
    assert_eq!(r.device(H2, DeviceCommand::Open), CommandResult::Applied);
    r.settle(H2, ValveState::Open);
    assert_eq!(r.device(O2, DeviceCommand::Open), INTERLOCKED);
    r.report("hydrogen open, oxygen refused", "do.ch2 off, do.ch3 on");

    // The override lets oxygen open with hydrogen open; All off ends it.
    assert_eq!(
        r.latch(O2, InterlockAction::Override),
        CommandResult::Applied
    );
    assert!(r.snap.interlocks[O2.index()].overridden);
    assert_eq!(r.device(O2, DeviceCommand::Open), CommandResult::Applied);
    r.settle(O2, ValveState::Open);
    r.report("oxygen overridden and open", "do.ch2 on, do.ch3 on");
    r.step(&[Command::AllOff]);
    r.settle(O2, ValveState::Closed);
    r.settle(H2, ValveState::Closed);
    assert!(
        !r.snap.interlocks[O2.index()].overridden,
        "All off releases"
    );
    r.report("All off", "do.ch2 off, do.ch3 off");

    // All off also switched off relay.ch4, which plays the arm switch: on
    // the bench the "arm" is an output, so play it home again.
    assert_eq!(r.snap.interlocks[GATE.index()].unmet, 0b10);
    r.set_digital("relay.ch4", true);
    r.run(20);
    assert_eq!(r.snap.interlocks[GATE.index()].unmet, 0);

    // The gate valve: not above 0.1 mbar (7 V is 10 mbar, 5.5 V about
    // 0.3 mbar); at 0.01 mbar it opens.
    for volts in [7.0, 5.5] {
        r.set_volts(volts);
        r.run(20);
        assert_eq!(r.snap.interlocks[GATE.index()].unmet, 0b01, "{volts} V");
        assert_eq!(
            r.device(GATE, DeviceCommand::Open),
            INTERLOCKED,
            "{volts} V"
        );
    }
    r.set_volts(4.0);
    r.run(20);
    assert_eq!(r.device(GATE, DeviceCommand::Open), CommandResult::Applied);
    r.settle(GATE, ValveState::Open);
    r.report("gate open below 0.1 mbar", "do.ch5 on");

    // The arm out: Close is refused, and the override does not help.
    r.set_digital("relay.ch4", false);
    r.run(20);
    assert_eq!(r.snap.interlocks[GATE.index()].unmet, 0b10);
    assert_eq!(r.device(GATE, DeviceCommand::Close), INTERLOCKED);
    assert_eq!(
        r.latch(GATE, InterlockAction::Override),
        CommandResult::Applied
    );
    assert_eq!(r.device(GATE, DeviceCommand::Close), INTERLOCKED);
    r.run(20);
    assert_eq!(r.valve(GATE), ValveState::Open);
    r.report("arm out: gate stays open", "do.ch5 on");

    // All off still closes it (D68).
    r.step(&[Command::AllOff]);
    r.settle(GATE, ValveState::Closed);
    r.report("All off with the arm out", "do.ch5 off");

    r.set_digital("relay.ch4", true);
    r.run(20);
    assert!(
        r.snap
            .interlocks
            .iter()
            .all(|i| i.unmet == 0 && !i.overridden)
    );
    r.report("end", "all off");
}
