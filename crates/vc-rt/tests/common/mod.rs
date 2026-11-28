//! Shared by the per-kind tests: the interlock check for one device kind
//! (Goal 6; the add-device skill, section 6).

#![allow(dead_code, clippy::unwrap_used)] // each test file uses part of it

use vc_api::{
    Command, CommandResult, CycleStats, DeviceCommand, DeviceId, RejectReason, Request, Snapshot,
};
use vc_config::{Catalogue, resolve, resolve_devices};
use vc_io::{SimBackend, describe_with_devices};
use vc_rt::CyclicTask;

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
