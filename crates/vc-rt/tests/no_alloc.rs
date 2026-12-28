//! The cyclic path does not touch the heap: a full exchange through the
//! link, with commands, on the bench bus.

mod common;

use assert_no_alloc::{AllocDisabler, assert_no_alloc, violation_count};
use vc_api::{Command, CycleStats, OutputMode, local};
use vc_config::{BENCH_CONFIG, Catalogue, resolve};
use vc_io::describe;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn a_cycle_does_not_allocate() {
    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).unwrap();
    let (mut client, mut core) = local::link(describe(&bus), 64);
    let mut task = CyclicTask::new(SimBackend::new(&bus, true), &bus, 100.0);
    let digital = client.description().signal("relay.ch1").unwrap();
    let analog = client.description().signal("ao.ch1.value").unwrap();

    let before = violation_count();
    for cycle in 0..500u32 {
        // The client side is allowed to allocate; it is not in the loop.
        let commands = [
            Command::SetDigital {
                signal: digital,
                mode: OutputMode::Toggle {
                    half_period_cycles: cycle % 7,
                },
            },
            Command::SetAnalog {
                signal: analog,
                value: cycle as f32 / 50.0,
            },
            Command::AllOff,
        ];
        client.send(commands[cycle as usize % 3]).unwrap();

        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                if cycle == 499 {
                    task.shutdown_step(CycleStats::default(), snapshot);
                } else {
                    task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
                }
            });
        });
        assert_eq!(client.latest().cycle, u64::from(cycle));
        // The shutdown cycle's All off is the task's own; the request sent
        // for that cycle is ignored and has no outcome.
        let outcomes = client.outcomes().count();
        assert_eq!(outcomes, usize::from(cycle != 499), "cycle {cycle}");
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
    assert_eq!(client.latest().outcomes_lost, 0);

    // The check itself works: an allocation inside the region is counted.
    assert_no_alloc(|| drop(std::hint::black_box(Box::new(1u8))));
    assert!(violation_count() > before);
}

/// Every simulator fault set and cleared in a running cycle (Goal 18), on
/// the demo tool, on the bench heater with its instrument, and on a chamber
/// with a cryo pump, on an indexer, and on the evaporator, which has two
/// chambers with these.
#[test]
fn a_simulator_fault_does_not_allocate() {
    use vc_io::IoBackend;
    use vc_sim::{Fault, FaultValue, SimCommand, Target};

    let heater = include_str!("../../../tools/bench/heater/bus.toml");
    for text in [
        vc_config::DEMO_BUS,
        heater,
        vc_config::CRYO_CHAMBER_BUS,
        vc_config::GENEVA_BUS,
        vc_config::BENCH_DRIVE_CONFIG,
        vc_config::EVAPORATOR_BUS,
    ] {
        let bus = resolve("bus.toml", text, &Catalogue::builtin().unwrap()).unwrap();
        let mut sim = SimBackend::new(&bus, true);
        let instruments = (0..bus.instruments().count()).map(Target::Instrument);
        let targets = (0..bus.signals.len()).map(Target::Signal);
        let faults: Vec<Fault> = targets
            .chain(instruments)
            .chain([Target::Bus, Target::Plant])
            .flat_map(|target| sim.faults_of(target).map(move |row| (target, row)))
            .map(|(target, row)| Fault {
                target,
                kind: row.kind,
                value: match row.value {
                    FaultValue::None => None,
                    FaultValue::Number { min, .. } => Some(min),
                    FaultValue::Raw => Some(1.0),
                },
            })
            .collect();
        assert!(faults.len() > 10, "{}", faults.len());
        let mut plant = sim.describe(&bus).snapshot();
        let (hand, mut pace) = vc_io::pace();
        let before = violation_count();
        assert_no_alloc(|| {
            for fault in &faults {
                // As the paced loop asks at each deadline (D220).
                hand.pause();
                assert!(!pace.take() && hand.step(1));
                assert!(pace.take() && !pace.take());
                hand.resume();
                assert!(pace.take());
                assert!(sim.set_fault(*fault).is_ok());
                sim.receive();
                sim.plant(&mut plant);
                sim.send();
                assert!(sim.clear_fault(fault.target, fault.kind).is_ok());
                sim.receive();
                sim.send();
                // Refused: no other target has it.
                let nowhere = Target::Signal(usize::MAX);
                assert!(sim.clear_fault(nowhere, fault.kind).is_err());
            }
            sim.clear_faults();
        });
        assert_eq!(violation_count(), before, "a fault allocated");

        // The same through a handle: taking a command, whatever it is, and
        // publishing the plant.
        let (mut handle, mut sim) = vc_sim::link(&bus, true);
        for fault in &faults {
            handle.send(SimCommand::Set(*fault)).unwrap();
            handle
                .send(SimCommand::Clear(fault.target, fault.kind))
                .unwrap();
            handle.send(SimCommand::Set(*fault)).unwrap();
            if bus.instruments().count() > 0 {
                handle.send(SimCommand::PowerCycle(0)).unwrap();
            }
            handle.send(SimCommand::ClearAll).unwrap();
            assert_no_alloc(|| {
                sim.receive();
                sim.send();
            });
            assert_eq!(handle.plant().refused, 0);
        }
        assert_eq!(violation_count(), before, "a command allocated");
    }
}

/// The same, with the bench valve in the cycle: commands, timeouts, a held
/// input, reset, and "all off".
#[test]
fn a_cycle_with_devices_does_not_allocate() {
    use vc_api::{DeviceCommand, DeviceId};
    use vc_config::{BENCH_DEVICES, resolve_devices};
    use vc_io::describe_with_devices;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).unwrap();
    let devices = resolve_devices(
        "bench-devices.toml",
        &common::with_bench_interlock(BENCH_DEVICES),
        &bus,
    )
    .unwrap();
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let held = bus.signal("di.ch2").unwrap();

    let before = violation_count();
    let interlock_input = bus.signal("di.ch8").unwrap();
    for cycle in 0..800u32 {
        // Its bench interlock (Goal 6): met, except for a stretch that
        // blocks one of the commands below.
        let met = !(440..460).contains(&cycle);
        task.backend_mut()
            .force_input(interlock_input, Some(i32::from(met)));
        // Hold the open switch off for a while to run into a timeout.
        if cycle == 300 {
            task.backend_mut().force_input(held, Some(0));
        }
        if cycle == 600 {
            task.backend_mut().force_input(held, None);
        }
        let command = match cycle % 150 {
            0 => Some(DeviceCommand::Open),
            50 => Some(DeviceCommand::Close),
            100 => Some(DeviceCommand::Reset),
            _ => None,
        };
        if let Some(command) = command {
            client
                .send(Command::Device {
                    device: DeviceId(0),
                    command,
                })
                .unwrap();
        }
        if cycle % 220 == 219 {
            client.send(Command::AllOff).unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                if cycle == 799 {
                    task.shutdown_step(CycleStats::default(), snapshot);
                } else {
                    task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
                }
            });
        });
        assert_eq!(client.latest().devices.len(), 1);
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
}

/// A gauge in the cycle, through every state.
#[test]
fn a_cycle_with_a_gauge_does_not_allocate() {
    use vc_config::{BENCH_GAUGE_DEVICES, resolve_devices};
    use vc_io::describe_with_devices;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).unwrap();
    let devices = resolve_devices("gauge.toml", BENCH_GAUGE_DEVICES, &bus).unwrap();
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let out = client.description().signal("ao.ch2.value").unwrap();

    let before = violation_count();
    for cycle in 0..300u32 {
        let value = (cycle % 11) as f32;
        client
            .send(Command::SetAnalog { signal: out, value })
            .unwrap();
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
}

/// An MFC in the cycle: setpoints, a fault, Reset, and "All off".
#[test]
fn a_cycle_with_an_mfc_does_not_allocate() {
    use vc_api::{DeviceCommand, DeviceId};
    use vc_config::{BENCH_MFC_CONFIG, BENCH_MFC_DEVICES, resolve_devices};
    use vc_io::describe_with_devices;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bench-mfc.toml", BENCH_MFC_CONFIG, &catalogue).unwrap();
    let devices = resolve_devices(
        "mfc.toml",
        &common::with_bench_interlock(BENCH_MFC_DEVICES),
        &bus,
    )
    .unwrap();
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);

    let before = violation_count();
    let interlock_input = bus.signal("di.ch8").unwrap();
    for cycle in 0..600u32 {
        // Its bench interlock (Goal 6): met, except for a stretch that
        // blocks one of the commands below.
        let met = !(440..460).contains(&cycle);
        task.backend_mut()
            .force_input(interlock_input, Some(i32::from(met)));
        let command = match cycle % 150 {
            0 => Some(DeviceCommand::SetFlow((cycle % 7) as f32 * 50.0)),
            75 => Some(DeviceCommand::Reset),
            100 => Some(DeviceCommand::SetFlow(f32::NAN)),
            _ => None,
        };
        if let Some(command) = command {
            client
                .send(Command::Device {
                    device: DeviceId(0),
                    command,
                })
                .unwrap();
        }
        if cycle == 500 {
            client.send(Command::AllOff).unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
}

/// A turbo pump in the cycle: start, speed, a fault, Reset, and rundown.
#[test]
fn a_cycle_with_a_turbo_pump_does_not_allocate() {
    use vc_api::{DeviceCommand, DeviceId, OutputMode};
    use vc_config::{BENCH_TURBO_DEVICES, resolve_devices};
    use vc_io::describe_with_devices;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).unwrap();
    let devices = resolve_devices(
        "turbo.toml",
        &common::with_bench_interlock(BENCH_TURBO_DEVICES),
        &bus,
    )
    .unwrap();
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let at_speed = client.description().signal("relay.ch2").unwrap();

    let before = violation_count();
    let interlock_input = bus.signal("di.ch8").unwrap();
    for cycle in 0..800u32 {
        // Its bench interlock (Goal 6): met, except for a stretch that
        // blocks one of the commands below.
        let met = !(395..410).contains(&cycle);
        task.backend_mut()
            .force_input(interlock_input, Some(i32::from(met)));
        let device = |command| Command::Device {
            device: DeviceId(0),
            command,
        };
        let command = match cycle % 200 {
            0 => Some(device(DeviceCommand::Start)),
            20 => Some(Command::SetDigital {
                signal: at_speed,
                mode: OutputMode::Manual { on: true },
            }),
            60 => Some(Command::SetDigital {
                signal: at_speed,
                mode: OutputMode::Manual { on: false },
            }),
            100 => Some(device(DeviceCommand::Reset)),
            _ => None,
        };
        if let Some(command) = command {
            client.send(command).unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
}

/// A rotation drive in the cycle: a start, new speeds, one it refuses,
/// parking, a stall, Reset, and Stop.
#[test]
fn a_cycle_with_a_rotation_drive_does_not_allocate() {
    use vc_api::{DeviceCommand as C, DeviceId, DeviceStatus};
    use vc_config::{BENCH_DRIVE_CONFIG, BENCH_DRIVE_DEVICES, resolve_devices};
    use vc_device::DriveState as S;
    use vc_io::describe_with_devices;
    use vc_sim::{Fault, FaultKind};

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bus.toml", BENCH_DRIVE_CONFIG, &catalogue).unwrap();
    let text = common::with_bench_interlock(BENCH_DRIVE_DEVICES);
    let text = text.replace(", on = true", ", on = false");
    let devices = resolve_devices("devices.toml", &text, &bus).unwrap();
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let speed = bus.signal("ao.speed").unwrap();

    let before = violation_count();
    let mut seen = Vec::with_capacity(12_000);
    for cycle in 0..12_000u32 {
        let command = match cycle {
            400 => Some(C::StartAt(60.0)),
            1500 => Some(C::StartAt(20.0)),
            2000 => Some(C::StartAt(0.0)),
            3000 => Some(C::Park),
            7000 => Some(C::StartAt(60.0)),
            9500 => Some(C::Reset),
            10_000 => Some(C::StartAt(30.0)),
            11_000 => Some(C::Stop),
            _ => None,
        };
        if cycle == 9000 {
            let fault = Fault::on(speed, FaultKind::Stalled, None);
            task.backend_mut().set_fault(fault).unwrap();
        }
        if cycle == 9500 {
            task.backend_mut().clear_faults();
        }
        if let Some(command) = command {
            let device = DeviceId(0);
            client.send(Command::Device { device, command }).unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
        if let DeviceStatus::RotationDrive(s) = client.latest().devices[0] {
            seen.push(s.state);
        }
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
    for state in [S::Running, S::Parked, S::Fault, S::Stopped] {
        assert!(seen.contains(&state), "{state:?} was reached");
    }
}

/// An indexer in the cycle: moves both ways, a pocket it does not have, a
/// stop, a fault of the plant, and Reset, with a condition on a pocket.
#[test]
fn a_cycle_with_an_indexer_does_not_allocate() {
    use vc_api::{DeviceCommand, DeviceId, DeviceStatus};
    use vc_config::{GENEVA_BUS, GENEVA_DEVICES, resolve_devices};
    use vc_io::describe_with_devices;
    use vc_sim::{Fault, FaultKind};

    let bus = resolve("bus.toml", GENEVA_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let text = format!(
        "{GENEVA_DEVICES}\n[[device]]\nname = \"lift\"\ntype = \"two_position\"\n\
         output = \"do.ch3\"\nactuated_travel_ms = 50\nrest_travel_ms = 50\non_fault = \"off\"\n\
         [[device.interlock]]\nrequire = [{{ device = \"crucible\", position = 3 }}]\n\
         on_lost = \"two_position.return\"\n"
    );
    let devices = resolve_devices("devices.toml", &text, &bus).unwrap();
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let motor = bus.signal("do.ch1").unwrap();

    let before = violation_count();
    let (mut moved, mut stopped, mut faulted) = (0u32, 0u32, 0u32);
    for cycle in 0..3000u32 {
        let command = match cycle % 1000 {
            50 => Some(DeviceCommand::GoTo(3.0)),
            400 => Some(DeviceCommand::GoTo(2.0)),
            600 => Some(DeviceCommand::GoTo(7.0)),
            610 => Some(DeviceCommand::GoTo(4.0)),
            640 => Some(DeviceCommand::Stop),
            700 => Some(DeviceCommand::GoTo(1.0)),
            990 => Some(DeviceCommand::Reset),
            _ => None,
        };
        if cycle % 1000 == 720 {
            let fault = Fault::on(motor, FaultKind::MotorDead, None);
            let _ = task.backend_mut().set_fault(fault);
        }
        if cycle % 1000 == 980 {
            task.backend_mut().clear_faults();
        }
        if let Some(command) = command {
            client
                .send(Command::Device {
                    device: DeviceId(0),
                    command,
                })
                .unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
        if let DeviceStatus::GenevaIndexer(s) = client.latest().devices[0] {
            moved += u32::from(s.pocket == Some(3));
            stopped += u32::from(s.state == vc_device::GenevaState::Unknown);
            faulted += u32::from(s.fault.is_some());
        }
    }
    assert!(
        moved > 0 && stopped > 0 && faulted > 0,
        "{moved} {stopped} {faulted}"
    );
    assert_eq!(violation_count(), before, "the cyclic path allocated");
}

/// A cryo pump in the cycle: cooling, cold through its sensor's curve, too
/// warm, a volt off the curve, Reset, and Stop.
#[test]
fn a_cycle_with_a_cryo_pump_does_not_allocate() {
    use vc_api::{DeviceCommand, DeviceId, DeviceStatus};
    use vc_config::resolve_devices;
    use vc_device::CryoFault;
    use vc_io::describe_with_devices;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).unwrap();
    let devices = resolve_devices(
        "cryo.toml",
        &common::with_bench_interlock(&common::cryo()),
        &bus,
    )
    .unwrap();
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let input = |name: &str| bus.signal(name).unwrap();
    let (volts, contact, met) = (input("ai.ch1.value"), input("di.ch6"), input("di.ch8"));

    let before = violation_count();
    let mut seen = Vec::with_capacity(1000);
    for cycle in 0..1000u32 {
        // 290 K, 15 K, 30 K, and off the curve; the interlock is lost for a
        // stretch that blocks a Start.
        let raw = match cycle % 500 {
            0..100 => 1325,
            100..200 => 6026,
            200..300 => 3631,
            300..350 => 6026,
            _ => 0,
        };
        let backend = task.backend_mut();
        backend.force_input(volts, Some(raw));
        backend.force_input(contact, Some(1));
        backend.force_input(met, Some(i32::from(!(495..505).contains(&cycle))));
        let command = match cycle % 500 {
            0 | 10 => Some(DeviceCommand::Start),
            280 | 400 => Some(DeviceCommand::Reset),
            450 => Some(DeviceCommand::Stop),
            _ => None,
        };
        if let Some(command) = command {
            client
                .send(Command::Device {
                    device: DeviceId(0),
                    command,
                })
                .unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
        if let DeviceStatus::CryoPump(p) = client.latest().devices[0] {
            seen.push(p.fault);
        }
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
    for fault in [CryoFault::Warm, CryoFault::IoInvalid] {
        assert!(seen.contains(&Some(fault)), "{fault:?} was reached");
    }
}

/// An RF generator in the cycle: setpoints, RF on and off, a fault, Reset.
#[test]
fn a_cycle_with_an_rf_generator_does_not_allocate() {
    use vc_api::{DeviceCommand, DeviceId, OutputMode};
    use vc_config::{BENCH_RF_CONFIG, BENCH_RF_DEVICES, resolve_devices};
    use vc_io::describe_with_devices;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bench-rf.toml", BENCH_RF_CONFIG, &catalogue).unwrap();
    let devices = resolve_devices(
        "rf.toml",
        &common::with_bench_interlock(BENCH_RF_DEVICES),
        &bus,
    )
    .unwrap();
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let relay = |n: u8| {
        client
            .description()
            .signal(&format!("relay.ch{n}"))
            .unwrap()
    };
    let (status, ac) = (relay(1), relay(2));

    let before = violation_count();
    let interlock_input = bus.signal("di.ch1").unwrap();
    for cycle in 0..800u32 {
        // Its bench interlock (Goal 6): met, except for a stretch that
        // blocks one of the commands below.
        let met = !(395..410).contains(&cycle);
        task.backend_mut()
            .force_input(interlock_input, Some(i32::from(met)));
        let device = |command| Command::Device {
            device: DeviceId(0),
            command,
        };
        let set = |signal, on| Command::SetDigital {
            signal,
            mode: OutputMode::Manual { on },
        };
        let command = match cycle % 200 {
            0 => Some(set(ac, true)),
            1 => Some(device(DeviceCommand::SetPower((cycle % 9) as f32 * 100.0))),
            2 => Some(device(DeviceCommand::RfOn)),
            10 => Some(set(status, true)),
            60 => Some(set(status, false)),
            120 => Some(device(DeviceCommand::Reset)),
            150 => Some(device(DeviceCommand::RfOff)),
            _ => None,
        };
        if let Some(command) = command {
            client.send(command).unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
}

/// The demo tool's interlocks in the cycle: blocked and applied commands
/// on the oxygen, hydrogen, and gate valves, the gauge and the arm input
/// changing, and "All off" (Goal 6).
#[test]
fn a_cycle_with_interlocks_does_not_allocate() {
    use vc_api::{DeviceCommand, DeviceId};
    use vc_config::{DEMO_BUS, DEMO_DEVICES, resolve_devices};
    use vc_io::describe_with_devices;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bus.toml", DEMO_BUS, &catalogue).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    assert!(devices.devices.iter().any(|d| !d.interlocks.is_empty()));
    let description = describe_with_devices(&bus, &devices);
    let id = |name: &str| {
        let n = description.devices.iter().position(|d| d.name == name);
        DeviceId(u16::try_from(n.unwrap()).unwrap())
    };
    let (gate, o2, h2) = (id("chamber.v_gate"), id("chamber.v_o2"), id("chamber.v_h2"));
    let (mut client, mut core) = local::link(description.clone(), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let gauge = bus.signal("ai.ch1.value").unwrap();
    let arm = bus.signal("di_rf.arm_home").unwrap();

    let before = violation_count();
    let mut interlocked = 0;
    for cycle in 0..900u32 {
        match cycle {
            300 => task.backend_mut().force_input(gauge, Some(22937)), // 10 Torr
            450 => task.backend_mut().force_input(gauge, None),
            500 => task.backend_mut().force_input(arm, Some(0)),
            650 => task.backend_mut().force_input(arm, None),
            _ => {}
        }
        let commands: &[(DeviceId, DeviceCommand)] = match cycle % 100 {
            40 => &[(o2, DeviceCommand::Open), (h2, DeviceCommand::Open)],
            50 => &[(gate, DeviceCommand::Open)],
            70 => &[(o2, DeviceCommand::Close), (h2, DeviceCommand::Close)],
            80 => &[(h2, DeviceCommand::Open), (gate, DeviceCommand::Close)],
            90 => &[(h2, DeviceCommand::Close)],
            _ => &[],
        };
        for (device, command) in commands {
            client
                .send(Command::Device {
                    device: *device,
                    command: *command,
                })
                .unwrap();
        }
        if cycle == 850 {
            client.send(Command::AllOff).unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
        interlocked += client
            .outcomes()
            .filter(|o| {
                o.result == vc_api::CommandResult::Rejected(vc_api::RejectReason::Interlocked)
            })
            .count();
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
    assert!(
        interlocked > 5,
        "the interlocks were exercised: {interlocked}"
    );
}

/// The demo tool's systems running their behaviors (Goal 7): a behavior
/// through its `command` nodes, conditions, and states; one that fails on
/// an interlock; a stop; the mode switched both ways; "All off"; the
/// tool's own behaviors through their `run` nodes, one to its end and one
/// stopped; every event reported on the ring; and a tree swapped in, with
/// a swap refused.
#[test]
fn a_cycle_with_behaviors_does_not_allocate() {
    use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, RunStatus};
    use vc_api::{DeviceCommand, DeviceId};
    // On the two-system fixture (the demo tool before Goal 9, D102): the
    // schedule runs the chamber and the gas box at once.
    use vc_config::{
        BehaviorSource, DEMO_BUS, TWO_SYSTEM_BEHAVIORS, TWO_SYSTEM_DEVICES, resolve_devices,
    };
    use vc_io::describe_tool;

    let catalogue = Catalogue::builtin().unwrap();
    // A roughing pump ten times the demo's, so a pump down takes about
    // 10 s and the schedule below stays short; the timing is not what
    // this test is about.
    let fast = DEMO_BUS
        .replace("pump_speed = 8.0", "pump_speed = 80.0")
        .replace("conductance = 40.0", "conductance = 400.0");
    let bus = resolve("bus.toml", &fast, &catalogue).unwrap();
    let devices = resolve_devices("devices.toml", TWO_SYSTEM_DEVICES, &bus).unwrap();
    let sources: Vec<BehaviorSource<'_>> = TWO_SYSTEM_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: owner,
            text,
        })
        .collect();
    let behaviors = vc_config::resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let h2 = description
        .devices
        .iter()
        .position(|d| d.name == "gasbox.v_h2");
    let h2 = DeviceId(u16::try_from(h2.unwrap()).unwrap());
    let (mut client, mut core) = local::link(description, 64);
    let mut task = CyclicTask::with_behaviors(
        SimBackend::new(&bus, true),
        &bus,
        &devices,
        &behaviors,
        100.0,
    );
    task.set_events(core.take_events().unwrap());
    // Loads are made here and freed here, outside the cycle: gas_off
    // (the gas box's second behavior) replaced by a copy of itself.
    let gas_off = &behaviors.owners[2].behaviors[1];
    let replacement = |version| {
        Box::new(vc_api::behavior::Load {
            version,
            entries: vec![vc_api::behavior::LoadEntry {
                owner: Owner::System(1),
                slot: BehaviorId(1),
                behavior: Some(Box::new(vc_api::behavior::Behavior {
                    tree: gas_off.tree.clone(),
                    ignore_device_faults: false,
                    interruptible: true,
                    recipe: None,
                    passes: None,
                    log: None,
                })),
            }],
            states: Vec::new(),
            result: None,
            recipes: Vec::new(),
            // The gas box's settings are copied in (Goal 13).
            settings: vec![vc_api::behavior::SettingsEntry {
                system: 1,
                table: vc_api::behavior::SettingsTable::new(&[1.0, 2.0, 3.0]).unwrap(),
            }],
        })
    };
    let (mut swapped, mut refused, mut events) = (0, 0, 0);
    // Systems 0 and 1 are the chamber and the gas box; each has two
    // behaviors.
    let mode = |system, mode| Command::System { system, mode };
    let run = |system, behavior, action| Command::Behavior {
        owner: Owner::System(system),
        behavior: BehaviorId(behavior),
        action,
        recipe: None,
    };
    let tool = |behavior, action| Command::Behavior {
        owner: Owner::Tool,
        behavior: BehaviorId(behavior),
        action,
        recipe: None,
    };
    use BehaviorAction::{Halt, Start};

    let before = violation_count();
    let (mut succeeded, mut failed, mut stopped) = (0, 0, 0);
    let mut last = [RunStatus::Idle; 3];
    for cycle in 0..6500u32 {
        let commands: &[Command] = match cycle {
            50 => &[mode(0, Mode::Behavior), mode(1, Mode::Behavior)],
            // Pump down, and the gases on and off again.
            // The gases go off and stay off until the gate is open: gas
            // into the shut chamber would hold it above the gate valve's
            // 0.1 Torr (D89).
            60 => &[run(0, 0, Start), run(1, 1, Start)],
            1150 => &[run(1, 0, Start)],
            1365 => &[run(1, 1, Start)],
            // Stopped part way.
            1500 => &[run(1, 0, Start)],
            1520 => &[run(1, 0, Halt)],
            1600 => &[run(1, 1, Start)],
            // Hydrogen opened by hand, so the oxygen valve's interlock
            // fails the behavior.
            2000 => &[mode(1, Mode::Manual)],
            2010 => &[Command::Device {
                device: h2,
                command: DeviceCommand::Open,
            }],
            2100 => &[mode(1, Mode::Behavior)],
            2110 => &[run(1, 0, Start)],
            // Vent takes some seconds; all off ends it part way.
            3450 => &[run(0, 1, Start)],
            3500 => &[Command::AllOff],
            // The tool prepares: pump down, then the gases.
            3600 => &[mode(0, Mode::Behavior), mode(1, Mode::Behavior)],
            3610 => &[tool(0, Start)],
            // It shuts down as far as the vent, and is stopped there with
            // the chamber's behavior.
            5500 => &[tool(1, Start)],
            6000 => &[tool(1, Halt)],
            6400 => &[Command::AllOff],
            _ => &[],
        };
        for command in commands {
            client.send(*command).unwrap();
        }
        // Idle at 1400; gas_off is running at 1610.
        if cycle == 1400 || cycle == 1610 {
            client.send_load(replacement(cycle)).unwrap();
        }
        assert_no_alloc(|| {
            core.loads(|load| task.load(load));
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
        for load in client.loaded() {
            match load.result {
                Some(Ok(())) => swapped += 1,
                _ => refused += 1,
            }
        }
        events += client.events().count();
        let snapshot = client.latest();
        assert_eq!(snapshot.events_lost, 0);
        for (n, was) in last.iter_mut().enumerate() {
            let now = snapshot.owners[n].run;
            if now != *was {
                match now {
                    RunStatus::Succeeded => succeeded += 1,
                    RunStatus::Failed => failed += 1,
                    RunStatus::Halted => stopped += 1,
                    _ => {}
                }
            }
            *was = now;
        }
        for outcome in client.outcomes() {
            assert_eq!(
                outcome.result,
                vc_api::CommandResult::Applied,
                "cycle {cycle}"
            );
        }
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
    assert_eq!((swapped, refused), (1, 1), "one load taken, one refused");
    assert!(events >= 50, "events were reported: {events}");
    assert!(succeeded >= 7, "behaviors ran to their end: {succeeded}");
    assert_eq!(failed, 1, "one failed on the interlock");
    assert_eq!(
        stopped, 4,
        "one by Stop, one by All off, the tool's and the chamber's with it"
    );
    assert!(
        client.latest().owners[1..]
            .iter()
            .all(|o| o.mode == Mode::Manual)
    );
}

/// The bench valve with a trip (Goal 8): its interlock is lost while it is
/// open, with and without a delay running, and with the event ring
/// attached.
#[test]
fn a_cycle_with_a_trip_does_not_allocate() {
    use vc_api::{DeviceCommand, DeviceId};
    use vc_config::{BENCH_DEVICES, resolve_devices};
    use vc_io::describe_with_devices;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).unwrap();
    let text = common::with_bench_interlock(BENCH_DEVICES)
        + "on_lost = \"valve.close\"\non_lost_delay_ms = 30\n";
    let devices = resolve_devices("bench-devices.toml", &text, &bus).unwrap();
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    task.set_events(core.take_events().unwrap());
    let interlock_input = bus.signal("di.ch8").unwrap();

    let before = violation_count();
    let mut tripped = 0;
    for cycle in 0..800u32 {
        // Lost for the second half of every 100 cycles; once for less
        // than the delay.
        let met = cycle % 100 < 50 && cycle != 20;
        task.backend_mut()
            .force_input(interlock_input, Some(i32::from(met)));
        let command = match cycle % 100 {
            5 => Some(DeviceCommand::Open),
            // In the cycles around the trip, to be displaced.
            49..=53 => Some(DeviceCommand::Reset),
            _ => None,
        };
        if let Some(command) = command {
            client
                .send(Command::Device {
                    device: DeviceId(0),
                    command,
                })
                .unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
        if cycle % 100 == 99 {
            tripped += u32::from(client.latest().interlocks[0].tripped);
        }
        client.outcomes().count();
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
    assert_eq!(tripped, 8, "it tripped in every stretch");
    assert_eq!(client.events().count(), 8, "and reported each");
}

/// Abort, hold, and retry on the two-system fixture (Goal 11 step 11.7):
/// a fault held, refused and taken retries with their Reset, a trip held
/// and its retry refused until the pressure is back, `on_abort` run after
/// an abort, the file's `on_abort` after a hold, a refused abort, and a
/// halt; with the event ring attached.
#[test]
fn a_cycle_that_aborts_holds_and_retries_does_not_allocate() {
    use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, RunStatus};
    use vc_config::{
        BehaviorSource, DEMO_BUS, TWO_SYSTEM_BEHAVIORS, TWO_SYSTEM_DEVICES, resolve_devices,
    };
    use vc_io::describe_tool;

    // Behaviors 0 to 3: open_and_wait, held_wait, held_gate, fixed.
    const CHAMBER: &str = r#"{
      "states": ["holding", "aborted"],
      "on_abort": { "kind": "command",
        "commands": [ { "device": "v_rough", "command": "valve.close", "until": "closed" } ] },
      "behaviors": [
        { "name": "open_and_wait",
          "log": { "period_ms": 10, "held_period_ms": 20, "entries": [ { "variable": "g_chamber.pressure" }, { "variable": "rf.forward" } ] },
          "root": { "kind": "sequence", "children": [
            { "kind": "command",
              "commands": [ { "device": "v_rough", "command": "valve.open", "until": "open" } ] },
            { "kind": "wait", "ms": 600000 } ] },
          "on_abort": { "kind": "all", "children": [
            { "kind": "command",
              "commands": [ { "device": "v_rough", "command": "valve.close", "until": "closed" } ] },
            { "kind": "set_state", "state": "aborted" } ] } },
        { "name": "held_wait",
          "log": { "period_ms": 10, "held_period_ms": 20, "entries": [ { "variable": "g_chamber.pressure" }, { "variable": "rf.forward" } ] },
          "root": { "kind": "hold", "max_retries": 1,
            "child": { "kind": "wait", "ms": 600000, "grace_ms": 5000,
              "while": [ { "device": "v_fore", "state": "closed" } ] },
            "on_hold": { "kind": "all", "children": [
              { "kind": "command",
                "commands": [ { "device": "v_rough", "command": "valve.close", "until": "closed" } ] },
              { "kind": "set_state", "state": "holding" } ] } } },
        { "name": "held_gate",
          "log": { "period_ms": 10, "held_period_ms": 20, "entries": [ { "variable": "g_chamber.pressure" }, { "variable": "rf.forward" } ] },
          "root": { "kind": "hold", "max_retries": 3,
            "child": { "kind": "sequence", "children": [
              { "kind": "command",
                "commands": [ { "device": "v_gate", "command": "valve.open", "until": "open" } ] },
              { "kind": "wait", "ms": 600000 } ] },
            "on_hold": { "kind": "set_state", "state": "holding" } } },
        { "name": "fixed", "interruptible": false,
          "log": { "period_ms": 10, "held_period_ms": 20, "entries": [ { "variable": "g_chamber.pressure" }, { "variable": "rf.forward" } ] }, "root": { "kind": "wait", "ms": 600000 } }
      ]
    }"#;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bus.toml", DEMO_BUS, &catalogue).unwrap();
    let devices = resolve_devices("devices.toml", TWO_SYSTEM_DEVICES, &bus).unwrap();
    let sources = [
        BehaviorSource {
            owner: "chamber",
            file: "chamber.json",
            text: CHAMBER,
        },
        BehaviorSource {
            owner: "gasbox",
            file: "gasbox.json",
            text: TWO_SYSTEM_BEHAVIORS[2].1,
        },
        // The tool's abort (step 11.8): the chamber's on_abort, then its
        // own.
        BehaviorSource {
            owner: "tool",
            file: "tool.json",
            text: r#"{ "states": ["aborted"], "behaviors": [ { "name": "process",
              "root": { "kind": "run", "system": "chamber", "behavior": "open_and_wait" },
              "on_abort": { "kind": "set_state", "state": "aborted" } } ] }"#,
        },
    ];
    let behaviors = vc_config::resolve_behaviors(&sources, &devices, &bus).unwrap();
    let (mut client, mut core) = local::link(describe_tool(&bus, &devices, &behaviors), 64);
    let mut task = CyclicTask::with_behaviors(
        SimBackend::new(&bus, true),
        &bus,
        &devices,
        &behaviors,
        100.0,
    );
    task.set_events(core.take_events().unwrap());
    task.set_rows(core.take_rows().unwrap());
    let closed_switch = bus.signal("di.ch2").unwrap();
    let gauge = bus.signal("ai.ch1.value").unwrap();
    // 1 mTorr and 10 Torr (1 V per decade, 6 V at 1 Torr).
    let (low, high) = (Some(9830), Some(22937));
    let act = |behavior, action| Command::Behavior {
        owner: Owner::System(0),
        behavior: BehaviorId(behavior),
        action,
        recipe: None,
    };
    use BehaviorAction::{Abort, Halt, Retry, Start};

    let mut row_seen = [false; 3];
    let before = violation_count();
    let mut seen = [0u32; 3];
    let mut last = RunStatus::Idle;
    let mut refused = 0;
    let mut tool_aborted = false;
    for cycle in 0..2900u32 {
        // Inputs are forced outside the measured step.
        match cycle {
            100 | 400 => task.backend_mut().force_input(closed_switch, Some(0)),
            200 | 450 => task.backend_mut().force_input(closed_switch, None),
            1300 | 1700 => task.backend_mut().force_input(gauge, low),
            1500 | 2000 => task.backend_mut().force_input(gauge, high),
            _ => {}
        }
        let commands: &[Command] = match cycle {
            10 => &[Command::System {
                system: 0,
                mode: Mode::Behavior,
            }],
            // Each Abort, Retry, and Halt names the behavior it acts on
            // (Goal 11 step 11.13).
            // A fault held and retried; the valve faults again and no
            // retry is left.
            60 => &[act(1, Start)],
            210 => &[act(1, Retry)],
            500 => &[act(1, Retry)],
            // The file's on_abort, after a hold.
            510 => &[act(1, Abort)],
            // The valve is still in Fault: reset by hand in Manual.
            900 => &[Command::System {
                system: 0,
                mode: Mode::Manual,
            }],
            910 => &[Command::Device {
                device: vc_api::DeviceId(0),
                command: vc_api::DeviceCommand::Reset,
            }],
            950 => &[Command::System {
                system: 0,
                mode: Mode::Behavior,
            }],
            // Its own on_abort, after an abort.
            1010 => &[act(0, Start)],
            1100 => &[act(0, Abort)],
            // Cannot be interrupted, then halted.
            1200 => &[act(3, Start)],
            1210 => &[act(3, Abort)],
            1220 => &[act(3, Halt)],
            // A trip held, its retry refused until the pressure is back.
            1310 => &[act(2, Start)],
            1600 => &[act(2, Retry)],
            1710 => &[act(2, Retry)],
            2300 => &[act(2, Halt)],
            2310 => &[Command::Behavior {
                owner: Owner::Tool,
                behavior: BehaviorId(0),
                action: Start,
                recipe: None,
            }],
            2500 => &[Command::Behavior {
                owner: Owner::Tool,
                behavior: BehaviorId(0),
                action: Abort,
                recipe: None,
            }],
            _ => &[],
        };
        for command in commands {
            client.send(*command).unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
        client.events().count();
        for row in client.rows() {
            row_seen[row.status.code() as usize] = true;
        }
        refused += client
            .outcomes()
            .filter(|o| o.result != vc_api::CommandResult::Applied)
            .count();
        let snapshot = client.latest();
        assert_eq!(snapshot.events_lost, 0);
        assert_eq!(snapshot.rows_lost, 0);
        tool_aborted |= snapshot.owners[0].run == RunStatus::Aborted;
        let now = snapshot.owners[1].run;
        if now != last {
            match now {
                RunStatus::Held => seen[0] += 1,
                RunStatus::Aborting => seen[1] += 1,
                RunStatus::Aborted => seen[2] += 1,
                _ => {}
            }
            last = now;
        }
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
    assert_eq!(row_seen, [true; 3], "rows Running, Held, and Aborting");
    assert_eq!(
        seen,
        [4, 3, 3],
        "held four times, aborted twice and once with the tool"
    );
    assert!(tool_aborted, "the tool aborted after the chamber");
    assert_eq!(
        refused, 3,
        "a retry with none left, an abort, and a retry on a lost trip"
    );
}

/// A recipe behavior on the demo chamber (Goal 9 step 9.4): its table
/// loaded into the slot, a whole run through its steps reading values, a
/// second table refused during the run and taken after it, and a second
/// run started by a tool behavior that passes the recipe on (9.6).
#[test]
fn a_cycle_running_a_recipe_does_not_allocate() {
    use vc_api::behavior::{
        BehaviorAction, BehaviorId, Load, Mode, Owner, RecipeEntry, RecipeKey, RecipeTable,
        RunStatus,
    };
    use vc_config::{BehaviorSource, DEMO_BUS, DEMO_DEVICES, resolve_devices};
    use vc_io::describe_tool;

    const CHAMBER: &str = r#"{ "states": ["processing", "done"], "behaviors": [
      { "name": "process",
        "log": { "period_ms": 10, "held_period_ms": 10, "entries": [
          { "variable": "g_chamber.pressure" }, { "variable": "g_fore.pressure" },
          { "variable": "mfc_ar.setpoint" }, { "variable": "mfc_ar.flow" },
          { "variable": "mfc_o2.setpoint" }, { "variable": "mfc_o2.flow" },
          { "variable": "rf.setpoint" }, { "variable": "rf.forward" },
          { "variable": "rf.reflected" }, { "variable": "apc.setpoint" },
          { "variable": "apc.pressure" }, { "variable": "apc.position" } ] },
        "recipe": {
          "run": [ { "name": "rf_mode", "type": "choice",
                     "options": [ { "name": "forward" }, { "name": "load" } ],
                     "default": "forward" } ],
          "step": [
            { "name": "time", "type": "time", "min": 0.1, "max": 60, "default": 1 },
            { "name": "ar_flow", "type": "float", "min": 5, "max": 150, "default": 50 },
            { "name": "rf_power", "type": "float", "min": 10, "max": 600, "default": 100 } ] },
        "root": { "kind": "sequence", "children": [
          { "kind": "set_state", "state": "processing" },
          { "kind": "selector", "children": [
            { "kind": "check", "conditions": [ { "param": "rf_mode", "is": "forward" } ] },
            { "kind": "success" } ] },
          { "kind": "steps", "children": [ { "kind": "sequence", "children": [
            { "kind": "command", "timeout_ms": 10000, "commands": [
              { "device": "mfc_ar", "command": "mfc.set_flow",
                "value": { "param": "ar_flow" }, "until": "controlling" },
              { "device": "rf", "command": "rf.set_power",
                "value": { "param": "rf_power" } } ] },
            { "kind": "wait", "ms": { "param": "time" } } ] } ] },
          { "kind": "command", "commands": [
            { "device": "mfc_ar", "command": "mfc.set_flow", "value": 0, "until": "idle" } ] },
          { "kind": "set_state", "state": "done" } ] } } ] }"#;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bus.toml", DEMO_BUS, &catalogue).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    const TOOL: &str = r#"{ "states": ["done"], "behaviors": [
      { "name": "run_recipe", "root": { "kind": "sequence", "children": [
        { "kind": "run", "system": "chamber", "behavior": "process" },
        { "kind": "set_state", "state": "done" } ] } } ] }"#;
    let sources = [
        BehaviorSource {
            owner: "chamber",
            file: "chamber.json",
            text: CHAMBER,
        },
        BehaviorSource {
            owner: "tool",
            file: "tool.json",
            text: TOOL,
        },
    ];
    let behaviors = vc_config::resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let chamber = description
        .systems
        .iter()
        .position(|s| s.name == "chamber")
        .unwrap() as u16;
    let device = |name: &str| {
        let n = description.devices.iter().position(|d| d.name == name);
        vc_api::DeviceId(u16::try_from(n.unwrap()).unwrap())
    };
    // The turbo at speed and the gate valve open before the runs, so the
    // trips on the gases hold (Goal 11 step 11.4).
    let pump = [
        (device("chamber.tmp"), vc_api::DeviceCommand::Start),
        (device("chamber.v_gate"), vc_api::DeviceCommand::Open),
    ];
    let (mut client, mut core) = local::link(description, 64);
    let mut sim = SimBackend::new(&bus, true);
    for (name, raw) in vc_config::DEMO_PUMPED {
        sim.force_input(bus.signal(name).unwrap(), Some(raw));
    }
    let mut task = CyclicTask::with_behaviors(sim, &bus, &devices, &behaviors, 100.0);
    task.set_events(core.take_events().unwrap());
    // Process data: a row of 12 entries every cycle of each run (Goal 12).
    task.set_rows(core.take_rows().unwrap());
    for cycle in 0..200 {
        // After the first readings, which the gate valve's interlock needs.
        if cycle == 10 {
            for (device, command) in pump {
                client.send(Command::Device { device, command }).unwrap();
            }
        }
        core.exchange(|requests, snapshot, mut outcomes| {
            task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
        });
    }
    for outcome in client.outcomes() {
        assert_eq!(outcome.result, vc_api::CommandResult::Applied);
    }
    // Tables and loads are made here and freed here, outside the cycle.
    let load = |key: u32| {
        let table = RecipeTable::new(
            RecipeKey(key),
            BehaviorId(0),
            &[0.0],
            &[
                vec![200.0, 50.0, 100.0],
                vec![300.0, 100.0, 200.0],
                vec![100.0, 20.0, 50.0],
            ],
        );
        Box::new(Load {
            version: key,
            entries: Vec::new(),
            states: Vec::new(),
            recipes: vec![RecipeEntry {
                system: chamber,
                table,
            }],
            settings: Vec::new(),
            result: None,
        })
    };
    let start = |owner: Owner, key: u32| Command::Behavior {
        owner,
        behavior: BehaviorId(0),
        action: BehaviorAction::Start,
        recipe: Some(RecipeKey(key)),
    };
    client.send_load(load(1)).unwrap();

    let before = violation_count();
    let (mut taken, mut refused, mut steps, mut runs, mut rows) = (0, 0, 0, 0, 0);
    let mut numbers = Vec::new();
    let mut last = RunStatus::Idle;
    for cycle in 0..1500u32 {
        let commands: &[Command] = match cycle {
            10 => &[Command::System {
                system: chamber,
                mode: Mode::Behavior,
            }],
            20 => &[start(Owner::System(chamber), 1)],
            800 => &[start(Owner::Tool, 2)],
            _ => &[],
        };
        for command in commands {
            client.send(*command).unwrap();
        }
        // During the first run: refused. After it: taken.
        if cycle == 100 || cycle == 700 {
            client.send_load(load(2)).unwrap();
        }
        assert_no_alloc(|| {
            core.loads(|load| task.load(load));
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
        for load in client.loaded() {
            match load.result {
                Some(Ok(())) => taken += 1,
                _ => refused += 1,
            }
        }
        for row in client.rows() {
            assert_eq!(row.values().len(), 12);
            rows += 1;
            if numbers.last() != Some(&row.run) {
                numbers.push(row.run);
            }
        }
        steps += client
            .events()
            .filter(|e| matches!(e.kind, vc_api::behavior::EventKind::Step { .. }))
            .count();
        let owner = client.latest().owners[usize::from(chamber) + 1];
        if owner.run != last && owner.run == RunStatus::Succeeded {
            runs += 1;
        }
        last = owner.run;
        for outcome in client.outcomes() {
            assert_eq!(
                outcome.result,
                vc_api::CommandResult::Applied,
                "cycle {cycle}"
            );
        }
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
    assert_eq!(
        (taken, refused),
        (2, 1),
        "loaded, refused in the run, then taken"
    );
    assert_eq!(runs, 2, "both runs went through all their steps");
    assert_eq!(steps, 6, "three steps a run, each reported once");
    assert_eq!(numbers, [1, 2], "both runs recorded");
    // Each run lasts at least its three steps' 600 ms: 60 cycles.
    assert!(rows > 2 * 60, "{rows} rows");
    assert_eq!(client.latest().rows_lost, 0);
}

/// A throttle valve in the cycle (Goal 11, D124), on the demo chamber:
/// open, close, a set point and zero, a deviation, a travel timeout, both
/// limit switches, Reset, and All off.
#[test]
fn a_cycle_with_a_throttle_valve_does_not_allocate() {
    use vc_api::{DeviceCommand, DeviceId};
    use vc_config::{DEMO_BUS, DEMO_DEVICES, resolve_devices};
    use vc_io::describe_with_devices;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bus.toml", DEMO_BUS, &catalogue).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let apc = devices
        .devices
        .iter()
        .position(|d| d.full_name() == "chamber.apc")
        .unwrap();
    let device = DeviceId(apc as u16);
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let pressure = bus.signal("ai_apc.pressure").unwrap();
    let open = bus.signal("di_rf.apc_open").unwrap();
    let closed = bus.signal("di_rf.apc_closed").unwrap();

    let before = violation_count();
    for cycle in 0..2400u32 {
        let command = match cycle {
            0 => Some(DeviceCommand::Open),
            200 => Some(DeviceCommand::Close),
            400 => Some(DeviceCommand::SetPressure(500.0)),
            // A deviation: the transducer held far from it.
            700 => {
                task.backend_mut().force_input(pressure, Some(0));
                None
            }
            1000 => {
                task.backend_mut().force_input(pressure, None);
                Some(DeviceCommand::Reset)
            }
            // A travel timeout: the open switch never comes.
            1010 => {
                task.backend_mut().force_input(open, Some(0));
                Some(DeviceCommand::SetPressure(0.0))
            }
            1400 => {
                task.backend_mut().force_input(open, None);
                Some(DeviceCommand::Reset)
            }
            // Both switches at once.
            1410 => {
                task.backend_mut().force_input(closed, Some(1));
                Some(DeviceCommand::Open)
            }
            1600 => {
                task.backend_mut().force_input(closed, None);
                Some(DeviceCommand::Reset)
            }
            1700 => Some(DeviceCommand::SetPressure(f32::NAN)),
            1800 => Some(DeviceCommand::Close),
            _ => None,
        };
        if let Some(command) = command {
            client.send(Command::Device { device, command }).unwrap();
        }
        if cycle == 1900 {
            client.send(Command::AllOff).unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
}

/// An RF match in the cycle (Goal 19): held, moved, let go, every fault,
/// a refused value, Reset, and All off.
#[test]
fn a_cycle_with_an_rf_match_does_not_allocate() {
    use vc_api::{DeviceCommand as C, DeviceId, DeviceStatus};
    use vc_config::{BENCH_MATCH_CONFIG, BENCH_MATCH_DEVICES, resolve_devices};
    use vc_device::RfMatchFault as F;
    use vc_io::describe_with_devices;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bench-match.toml", BENCH_MATCH_CONFIG, &catalogue).unwrap();
    let devices = resolve_devices("match.toml", BENCH_MATCH_DEVICES, &bus).unwrap();
    let device = DeviceId(0);
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let load = bus.signal("ai.load").unwrap();
    let failed = bus.signal("di.ch2").unwrap();
    let error = bus.signal("ai.ch1.error").unwrap();

    let mut faults = Vec::with_capacity(4);
    let before = violation_count();
    for cycle in 0..1600u32 {
        let (force, command) = match cycle {
            0 => (None, Some(C::MatchHold)),
            50 => (None, Some(C::SetLoad(70.0))),
            100 => (None, Some(C::SetTune(f32::NAN))),
            // It leaves its place.
            150 => (Some((load, Some(0))), None),
            // It does not arrive.
            300 => (None, Some(C::Reset)),
            310 => (None, Some(C::MatchHold)),
            900 => (Some((load, None)), Some(C::Reset)),
            910 => (Some((failed, Some(1))), None),
            1000 => (Some((failed, None)), Some(C::Reset)),
            1010 => (None, Some(C::MatchHold)),
            1050 => (Some((error, Some(1))), None),
            1100 => (Some((error, None)), Some(C::Reset)),
            1110 => (None, Some(C::MatchHold)),
            1200 => (None, Some(C::MatchAuto)),
            1300 => (None, Some(C::MatchHold)),
            _ => (None, None),
        };
        if let Some((signal, raw)) = force {
            task.backend_mut().force_input(signal, raw);
        }
        if let Some(command) = command {
            client.send(Command::Device { device, command }).unwrap();
        }
        if cycle == 1400 {
            client.send(Command::AllOff).unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
        if let DeviceStatus::RfMatch(s) = client.latest().devices[0]
            && let Some(fault) = s.fault
            && faults.last() != Some(&fault)
        {
            faults.push(fault);
        }
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
    let every = [
        F::PositionLost,
        F::MoveTimeout,
        F::MatchFailed,
        F::IoInvalid,
    ];
    assert_eq!(faults, every);
}

/// The bench throttle valve with its bench interlock (Goal 6): apc.open
/// blocked for a stretch, then let through.
#[test]
fn a_cycle_with_an_interlocked_throttle_valve_does_not_allocate() {
    use vc_api::{DeviceCommand, DeviceId};
    use vc_config::{BENCH_APC_CONFIG, BENCH_APC_DEVICES, resolve_devices};
    use vc_io::describe_with_devices;

    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bench-apc.toml", BENCH_APC_CONFIG, &catalogue).unwrap();
    let devices = resolve_devices(
        "bench-apc-devices.toml",
        &common::with_bench_interlock(BENCH_APC_DEVICES),
        &bus,
    )
    .unwrap();
    let (mut client, mut core) = local::link(describe_with_devices(&bus, &devices), 64);
    let mut task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let interlock_input = bus.signal("di.ch8").unwrap();
    let open_switch = bus.signal("di.ch2").unwrap();

    let before = violation_count();
    for cycle in 0..400u32 {
        let met = !(100..150).contains(&cycle);
        task.backend_mut()
            .force_input(interlock_input, Some(i32::from(met)));
        task.backend_mut()
            .force_input(open_switch, Some(i32::from(cycle % 100 > 60)));
        let command = match cycle % 50 {
            0 => Some(DeviceCommand::Open),
            20 => Some(DeviceCommand::SetPressure(250.0)),
            40 => Some(DeviceCommand::Close),
            _ => None,
        };
        if let Some(command) = command {
            client
                .send(Command::Device {
                    device: DeviceId(0),
                    command,
                })
                .unwrap();
        }
        if cycle == 350 {
            client.send(Command::AllOff).unwrap();
        }
        assert_no_alloc(|| {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        });
    }
    assert_eq!(violation_count(), before, "the cyclic path allocated");
}
