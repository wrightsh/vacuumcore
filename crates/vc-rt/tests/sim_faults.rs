//! The simulator's faults of a whole tool, through the cyclic task on the
//! demo tool (Goal 18): what the task sees of them, and what the plant does.

#![allow(clippy::unwrap_used)] // test helpers

use vc_api::{
    Command, CycleStats, DeviceCommand, DeviceId, DeviceStatus, IoDescription, Request, Snapshot,
};
use vc_config::{Catalogue, DEMO_BUS, DEMO_DEVICES, ResolvedBus, resolve, resolve_devices};
use vc_device::ValveState;
use vc_io::describe_with_devices;
use vc_rt::{BUS_LOSS_CYCLES, CyclicTask};
use vc_sim::{Fault, FaultKind, SimBackend, Target};

struct Rig {
    task: CyclicTask<SimBackend>,
    snap: Snapshot,
    description: IoDescription,
    bus: ResolvedBus,
}

impl Rig {
    fn new() -> Self {
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
        let description = describe_with_devices(&bus, &devices);
        let sim = SimBackend::new(&bus, true);
        Self {
            task: CyclicTask::with_devices(sim, &bus, &devices, 100.0),
            snap: Snapshot::for_description(&description),
            description,
            bus,
        }
    }

    fn cycles(&mut self, n: u32) {
        for _ in 0..n {
            let stats = CycleStats::default();
            self.task.step([], stats, &mut self.snap, &mut Vec::new());
        }
    }

    fn device(&self, name: &str) -> usize {
        let mut all = self.description.devices.iter();
        all.position(|d| d.name == name).unwrap()
    }

    fn send(&mut self, name: &str, command: DeviceCommand) {
        let device = DeviceId(self.device(name) as u16);
        let request = Request::new(1, Command::Device { device, command });
        let stats = CycleStats::default();
        let mut outcomes = Vec::new();
        self.task
            .step([request], stats, &mut self.snap, &mut outcomes);
        assert_eq!(outcomes[0].result, vc_api::CommandResult::Applied);
    }

    fn valve(&self, name: &str) -> ValveState {
        match self.snap.devices[self.device(name)] {
            DeviceStatus::Valve(v) => v.state,
            ref other => panic!("{other:?}"),
        }
    }

    fn set(&mut self, target: Target, kind: FaultKind) {
        let value = None;
        let fault = Fault {
            target,
            kind,
            value,
        };
        self.task.backend_mut().set_fault(fault).unwrap();
    }

    fn output(&mut self, name: &str) -> i32 {
        let signal = self.bus.signal(name).unwrap();
        self.task.backend_mut().bus_output(signal)
    }
}

/// The roughing valve open and the bus lost: the task calls it lost after
/// its three cycles, the terminals switch off by themselves, and nothing
/// comes back with the bus.
#[test]
fn a_lost_bus_faults_the_valve_and_nothing_comes_back_on() {
    let mut r = Rig::new();
    // The foreline valve has no switches: it is taken as closed, which the
    // roughing valve's interlock needs, after 250 ms.
    r.cycles(50);
    r.send("chamber.v_rough", DeviceCommand::Open);
    r.cycles(100);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Open);
    r.set(Target::Bus, FaultKind::Lost);
    r.cycles(BUS_LOSS_CYCLES);
    assert_eq!(r.snap.bus_losses, 1);
    assert!(!r.snap.bus.link_up);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Fault);
    // The task's off cannot reach the terminal; its watchdog can.
    assert_eq!(r.output("do.ch1"), 1);
    r.cycles(10);
    assert_eq!(r.output("do.ch1"), 0);
    r.cycles(200);
    let sim = r.task.backend_mut();
    sim.clear_fault(Target::Bus, FaultKind::Lost).unwrap();
    r.cycles(200);
    assert!(r.snap.bus.is_operational());
    assert_eq!((r.snap.bus_losses, r.output("do.ch1")), (1, 0));
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Fault);
    r.send("chamber.v_rough", DeviceCommand::Reset);
    r.cycles(1);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Closed);
}

/// Air lost with the roughing valve open: the valve leaves its open switch
/// with its output on, and the device faults.
#[test]
fn lost_air_faults_an_open_valve() {
    let mut r = Rig::new();
    // The foreline valve has no switches: it is taken as closed, which the
    // roughing valve's interlock needs, after 250 ms.
    r.cycles(50);
    r.send("chamber.v_rough", DeviceCommand::Open);
    r.cycles(100);
    r.set(Target::Plant, FaultKind::AirLost);
    r.cycles(100);
    assert_eq!(r.valve("chamber.v_rough"), ValveState::Fault);
    assert_eq!(r.snap.bus_losses, 0);
}

/// A fault set and cleared from another thread, through the handle, while
/// the task runs at its own pace (Goal 18 step 18.7).
#[test]
fn a_handle_reaches_the_simulator_while_the_task_runs() {
    use std::time::{Duration, Instant};
    use vc_api::local;
    use vc_rt::RunnerConfig;
    use vc_sim::{PartKind, SimCommand};

    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let (mut sim, backend) = vc_sim::link(&bus, true);
    let (mut client, core) = local::link(vc_io::describe(&bus), 16);
    let config = RunnerConfig {
        period: Duration::from_millis(1),
        ..RunnerConfig::default()
    };
    let runner = vc_rt::spawn(backend, &bus, core, config).unwrap();
    let chamber = sim.description();
    let pressure = chamber.value(PartKind::Chamber, "ai_ll.ch1.value", "pressure");
    let pressure = pressure.unwrap();
    let gauge = Target::Signal(bus.signal("ai_ll.ch1.value").unwrap());
    let until = |what: &str, done: &mut dyn FnMut() -> bool| {
        let give_up = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < give_up, "{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    };

    let leak = Fault {
        target: gauge,
        kind: FaultKind::Leak,
        value: Some(1000.0),
    };
    sim.send(SimCommand::Set(leak)).unwrap();
    until("the leak", &mut || sim.plant().values[pressure] > 800.0);
    assert_eq!(sim.plant().faults.iter().flatten().count(), 1);
    sim.send(SimCommand::Clear(gauge, FaultKind::Leak)).unwrap();
    until("clear", &mut || {
        sim.plant().faults.iter().flatten().count() == 0
    });

    let lost = Fault {
        target: Target::Bus,
        kind: FaultKind::Lost,
        value: None,
    };
    sim.send(SimCommand::Set(lost)).unwrap();
    until("the loss", &mut || client.latest().bus_losses == 1);
    // The plant is seen all the same.
    let cycle = sim.plant().cycle;
    until("a cycle", &mut || sim.plant().cycle > cycle);
    sim.send(SimCommand::ClearAll).unwrap();
    until("the bus", &mut || client.latest().bus.is_operational());
    drop(runner);
}
