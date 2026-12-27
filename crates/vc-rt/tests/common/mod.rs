//! Shared by the per-kind tests: the interlock check for one device kind
//! (Goal 6; the add-device skill, section 6).

#![allow(dead_code, clippy::unwrap_used)] // each test file uses part of it

use vc_api::{
    Command, CommandResult, CycleStats, DeviceCommand, DeviceId, RejectReason, Request, Snapshot,
};
use vc_config::{Catalogue, resolve, resolve_devices};
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

/// `text` with its commented "interlock to try on the bench" uncommented.
pub fn with_bench_interlock(text: &str) -> String {
    let keys = [
        "# [[device.interlock]]",
        "# commands = ",
        "# require = ",
        "# reason = ",
    ];
    let mut found = 0;
    let out: Vec<&str> = text
        .lines()
        .map(|line| {
            if keys.iter().any(|k| line.starts_with(k)) {
                found += 1;
                &line[2..]
            } else {
                line
            }
        })
        .collect();
    assert_eq!(found, keys.len(), "the file has the commented interlock");
    out.join("\n") + "\n"
}

/// The only device of `devices_text` on `bus_text`, interlocked on digital
/// input `signal`: `blocked` is refused while the input is off and not once
/// it is on; `safe` (the device's move towards its safe state) is never
/// refused by the interlock.
pub fn interlock_blocks_and_releases(
    bus_text: &str,
    devices_text: &str,
    signal: &str,
    blocked: DeviceCommand,
    safe: DeviceCommand,
) {
    let bus = resolve("bus.toml", bus_text, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", devices_text, &bus).unwrap();
    assert_eq!(devices.devices.len(), 1);
    assert_eq!(devices.devices[0].interlocks.len(), 1);
    let description = describe_with_devices(&bus, &devices);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let mut snap = Snapshot::for_description(&description);
    let input = bus.signal(signal).unwrap();
    let mut seq = 0;
    let mut send = |task: &mut CyclicTask<SimBackend>, snap: &mut Snapshot, c: DeviceCommand| {
        seq += 1;
        let mut outcomes = Vec::new();
        let request = Request::new(
            seq,
            Command::Device {
                device: DeviceId(0),
                command: c,
            },
        );
        task.step([request], CycleStats::default(), snap, &mut outcomes);
        outcomes.iter().find(|o| o.seq == seq).unwrap().result
    };
    let steps = |task: &mut CyclicTask<SimBackend>, snap: &mut Snapshot, n: u32| {
        for _ in 0..n {
            task.step([], CycleStats::default(), snap, &mut vc_api::Discard);
        }
    };
    const INTERLOCKED: CommandResult = CommandResult::Rejected(RejectReason::Interlocked);

    task.backend_mut().force_input(input, Some(0));
    steps(&mut task, &mut snap, 5);
    assert_eq!(snap.interlocks[0].unmet, 1);
    assert_eq!(
        send(&mut task, &mut snap, blocked),
        INTERLOCKED,
        "{blocked:?}"
    );
    assert_ne!(send(&mut task, &mut snap, safe), INTERLOCKED, "{safe:?}");

    task.backend_mut().force_input(input, Some(1));
    steps(&mut task, &mut snap, 5);
    assert_eq!(snap.interlocks[0].unmet, 0);
    assert_ne!(
        send(&mut task, &mut snap, blocked),
        INTERLOCKED,
        "{blocked:?}"
    );
}

/// The only device of `devices_text` on `bus_text`, whose one interlock
/// on digital input `signal` has `on_lost` (Goal 8; the add-device skill,
/// section 6): after `prepare` and `away`, the command the trip undoes,
/// losing the input sends `on_lost`; `away` is refused while the input is
/// off; nothing moves back when it returns; and the next command the
/// device takes ends the tripped mark.
pub fn trip_sends_on_lost(
    bus_text: &str,
    devices_text: &str,
    signal: &str,
    prepare: &[DeviceCommand],
    away: DeviceCommand,
) {
    let bus = resolve("bus.toml", bus_text, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", devices_text, &bus).unwrap();
    assert_eq!(devices.devices.len(), 1);
    assert_eq!(devices.devices[0].interlocks.len(), 1);
    let on_lost = devices.devices[0].interlocks[0].on_lost.unwrap();
    let trip = devices.devices[0].kind().trip(on_lost).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let mut snap = Snapshot::for_description(&description);
    let input = bus.signal(signal).unwrap();
    let mut seq = 0;
    let mut send = |task: &mut CyclicTask<SimBackend>, snap: &mut Snapshot, c: DeviceCommand| {
        seq += 1;
        let mut outcomes = Vec::new();
        let request = Request::new(
            seq,
            Command::Device {
                device: DeviceId(0),
                command: c,
            },
        );
        task.step([request], CycleStats::default(), snap, &mut outcomes);
        outcomes.iter().find(|o| o.seq == seq).unwrap().result
    };
    let steps = |task: &mut CyclicTask<SimBackend>, snap: &mut Snapshot, n: u32| {
        for _ in 0..n {
            task.step([], CycleStats::default(), snap, &mut vc_api::Discard);
        }
    };
    const INTERLOCKED: CommandResult = CommandResult::Rejected(RejectReason::Interlocked);

    // At rest with the input off: lost, and nothing to send.
    task.backend_mut().force_input(input, Some(0));
    steps(&mut task, &mut snap, 5);
    assert_eq!(snap.interlocks[0].unmet, 1);
    assert_eq!(snap.interlocks[0].tripped, 0);
    assert!(trip.done(&snap.devices[0]), "{:?}", snap.devices[0]);

    task.backend_mut().force_input(input, Some(1));
    steps(&mut task, &mut snap, 3);
    for command in prepare {
        assert_eq!(send(&mut task, &mut snap, *command), CommandResult::Applied);
    }
    assert_eq!(send(&mut task, &mut snap, away), CommandResult::Applied);
    steps(&mut task, &mut snap, 3);
    assert!(!trip.done(&snap.devices[0]), "{:?}", snap.devices[0]);
    assert!(!snap.devices[0].is_fault(), "{:?}", snap.devices[0]);

    task.backend_mut().force_input(input, Some(0));
    steps(&mut task, &mut snap, 3);
    assert_eq!(snap.interlocks[0].tripped, 1, "{on_lost:?} was sent");
    assert_eq!(snap.interlocks[0].held, 0);
    assert!(trip.done(&snap.devices[0]), "{:?}", snap.devices[0]);
    assert!(!snap.devices[0].is_fault(), "{:?}", snap.devices[0]);
    assert_eq!(send(&mut task, &mut snap, away), INTERLOCKED, "{away:?}");
    assert_eq!(snap.interlocks[0].tripped, 1, "a refused command leaves it");

    // The input returns: nothing moves back by itself.
    task.backend_mut().force_input(input, Some(1));
    steps(&mut task, &mut snap, 5);
    assert_eq!(snap.interlocks[0].unmet, 0);
    assert!(trip.done(&snap.devices[0]), "{:?}", snap.devices[0]);
    assert_eq!(snap.interlocks[0].tripped, 1);
    assert_eq!(send(&mut task, &mut snap, away), CommandResult::Applied);
    assert_eq!(snap.interlocks[0].tripped, 0, "the next command ends it");
}

/// A cryo pump on the bench (Goal 21), its sensor's volts on `ai.ch1` and
/// its compressor's contact on `di.ch6`, with short times.
pub const CRYO: &str = r#"[[device]]
name = "cryo"
type = "cryo_pump"
compressor = "do.ch4"
temperature = "ai.ch1.value"
curve = "DT-500DRC-E1"
running_input = "di.ch6"
cold_below_k = 20.0
warm_above_k = 25.0
cooldown_timeout_ms = 5000
warm_ms = 500
on_fault = "hold"

# [[device.interlock]]
# commands = ["cryo.start"]
# require = [{ signal = "di.ch8", on = true }]
# reason = "the bench input is on"
"#;

/// The bench with the sensor at 15 K instead of the loopback wire.
pub fn cold_bench() -> String {
    let wire = "from = \"ao.ch1.value\"\nto = \"ai.ch1.value\"";
    let bus = vc_config::BENCH_CONFIG;
    assert!(bus.contains(wire));
    // 1.839 V of 10 V.
    let sensor = "signal = \"ai.ch1.value\"\nraw = 6026";
    bus.replace(
        &format!("[[sim.link]]\n{wire}"),
        &format!("[[sim.input]]\n{sensor}"),
    )
}
