//! A Geneva indexer in the cyclic task on a simulated one (Goal 21 step
//! 21.5): its moves, each fault of the plant beside what the device says of
//! it, and the interlocks to it and from it.

#![allow(clippy::unwrap_used)] // test helpers

use vc_api::{
    Command, CycleStats, DeviceCommand as C, DeviceId, DeviceStatus, OutputMode, Reading, Request,
    SignalId, Snapshot,
};
use vc_config::{Catalogue, GENEVA_BUS, GENEVA_DEVICES, ResolvedBus, resolve, resolve_devices};
use vc_device::{GenevaFault as F, GenevaState as S, GenevaStatus, TwoPositionState};
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;
use vc_sim::{Fault, FaultKind, PartKind, PlantDescription, SimBackend, Target};

const CRUCIBLE: DeviceId = DeviceId(0);
const LIFT: DeviceId = DeviceId(1);
const MOTOR: &str = "do.ch1";
const INDEX: &str = "di.ch1";

struct Rig {
    task: CyclicTask<SimBackend>,
    snap: Snapshot,
    bus: ResolvedBus,
    plant: PlantDescription,
}

impl Rig {
    fn new(more: &str) -> Self {
        let text = format!("{GENEVA_BUS}\n[[sim.link]]\nfrom = \"do.ch8\"\nto = \"di.ch8\"\n");
        Self::on(&text, &format!("{GENEVA_DEVICES}{more}"))
    }

    fn on(bus: &str, devices: &str) -> Self {
        let bus = resolve("bus.toml", bus, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
        let sim = SimBackend::new(&bus, true);
        let plant = sim.describe(&bus);
        let mut r = Rig {
            snap: Snapshot::for_description(&describe_with_devices(&bus, &devices)),
            task: CyclicTask::with_devices(sim, &bus, &devices, 100.0),
            bus,
            plant,
        };
        r.run(0.3);
        r
    }

    fn step(&mut self, command: Option<Command>) {
        self.task.step(
            command.into_iter().map(Request::from),
            CycleStats::default(),
            &mut self.snap,
            &mut vc_api::Discard,
        );
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * 100.0) as u32 {
            self.step(None);
        }
    }

    fn send(&mut self, device: DeviceId, command: C) {
        self.step(Some(Command::Device { device, command }));
    }

    fn output(&mut self, name: &str, on: bool) {
        let signal = SignalId(u16::try_from(self.bus.signal(name).unwrap()).unwrap());
        let mode = OutputMode::Manual { on };
        self.step(Some(Command::SetDigital { signal, mode }));
        self.run(0.1);
    }

    fn status(&self) -> GenevaStatus {
        match self.snap.devices[0] {
            DeviceStatus::GenevaIndexer(s) => s,
            other => panic!("not an indexer: {other:?}"),
        }
    }

    /// Until it no longer moves, for at most 20 s.
    fn go(&mut self, pocket: f32) -> GenevaStatus {
        self.send(CRUCIBLE, C::GoTo(pocket));
        for _ in 0..2000 {
            if self.status().state != S::Moving {
                return self.status();
            }
            self.step(None);
        }
        panic!("still moving: {:?}", self.status());
    }

    fn fault(&mut self, name: &str, kind: FaultKind) {
        let fault = Fault::on(self.bus.signal(name).unwrap(), kind, None);
        self.task.backend_mut().set_fault(fault).unwrap();
    }

    fn truly(&self) -> f64 {
        let mut plant = self.plant.snapshot();
        self.task.backend().plant(&mut plant);
        plant.values[self.plant.value(PartKind::Geneva, MOTOR, "pocket").unwrap()]
    }

    fn motor_on(&self) -> bool {
        self.task
            .backend()
            .bus_output(self.bus.signal(MOTOR).unwrap())
            != 0
    }

    fn failed(&self, fault: F) {
        let s = self.status();
        assert_eq!((s.state, s.fault), (S::Fault, Some(fault)));
        assert!(!self.motor_on());
        assert!(self.snap.devices[0].is_alarm());
    }
}

#[test]
fn it_goes_to_each_pocket_and_its_readings_say_which() {
    let mut r = Rig::new("");
    assert_eq!(
        (r.status().state, r.status().pocket),
        (S::AtPosition, Some(1))
    );
    for to in [4u8, 2, 6, 1, 5, 3, 3] {
        let s = r.go(f32::from(to));
        assert_eq!((s.state, s.pocket), (S::AtPosition, Some(to)));
        r.run(1.0);
        assert_eq!(r.truly(), f64::from(to), "the crucible is there");
        let device = &r.snap.devices[0];
        assert_eq!(device.reading(Reading::Pocket), Some(f32::from(to)));
        assert_eq!(device.reading(Reading::Setpoint), Some(f32::from(to)));
        assert!(!r.motor_on());
    }
    assert_eq!(r.snap.rejected_commands, 0);
    // What it cannot go to, and a second Go in a move.
    for v in [0.0, 7.0, 2.5, f32::NAN] {
        let before = r.snap.rejected_commands;
        r.send(CRUCIBLE, C::GoTo(v));
        assert_eq!(r.snap.rejected_commands, before + 1, "{v}");
    }
    r.send(CRUCIBLE, C::GoTo(1.0));
    let before = r.snap.rejected_commands;
    r.send(CRUCIBLE, C::GoTo(5.0));
    assert_eq!(r.snap.rejected_commands, before + 1);
    assert_eq!(r.status().wanted, Some(1));
}

#[test]
fn a_crucible_whose_numbers_go_down_forward() {
    let down = "forward_counts = \"down\"\n";
    let bus = format!("{GENEVA_BUS}{down}");
    let mut r = Rig::on(&bus, &format!("{GENEVA_DEVICES}{down}"));
    for to in [6u8, 3, 1] {
        assert_eq!(r.go(f32::from(to)).pocket, Some(to));
        assert_eq!(r.truly(), f64::from(to));
    }
    // A device file that has it the other way round is seen at once.
    let mut r = Rig::on(&bus, GENEVA_DEVICES);
    r.go(2.0);
    r.failed(F::WrongPosition);
}

/// Every fault of the plant, and what the device says of it on the way from
/// pocket 1 to pocket 3.
#[test]
fn what_the_device_says_of_each_fault() {
    for (name, kind, to, want) in [
        (MOTOR, FaultKind::MotorDead, 3.0, F::MoveTimeout),
        (MOTOR, FaultKind::NoReverse, 5.0, F::WrongPosition),
        (INDEX, FaultKind::Frozen, 3.0, F::MoveTimeout),
        // The lowest bit: pocket 3 is 011 and reads as 2.
        ("di.ch2", FaultKind::Dead, 3.0, F::WrongPosition),
        // The middle bit: pocket 2 is 010 and reads as nothing.
        ("di.ch3", FaultKind::Dead, 3.0, F::NoPosition),
        // It stays at the 1 of pocket 1, and pocket 2 reads as 3.
        ("di.ch2", FaultKind::Frozen, 3.0, F::WrongPosition),
    ] {
        let mut r = Rig::new("");
        r.fault(name, kind);
        r.step(None);
        // A dead sensor may be seen at rest already; not in these.
        if r.status().state == S::AtPosition && kind != FaultKind::Dead {
            r.go(to);
        } else {
            r.send(CRUCIBLE, C::GoTo(to));
            for _ in 0..1000 {
                r.step(None);
            }
        }
        let s = r.status();
        assert_eq!(
            (s.state, s.fault),
            (S::Fault, Some(want)),
            "{name} {kind:?}"
        );
        assert!(!r.motor_on(), "{name} {kind:?}");
    }
}

/// A sensor that dies at rest is a pocket that is lost, and a dead index
/// between two pockets is a move that does not end.
#[test]
fn sensors_that_die_at_rest_and_in_a_move() {
    let mut r = Rig::new("");
    r.run(2.0);
    r.fault(INDEX, FaultKind::Dead);
    r.run(0.2);
    r.failed(F::PositionLost);

    let mut r = Rig::new("");
    r.send(CRUCIBLE, C::GoTo(2.0));
    r.run(0.3);
    r.fault(INDEX, FaultKind::Dead);
    r.run(3.0);
    r.failed(F::MoveTimeout);
}

/// A welded relay: the device says so, and cannot stop it.
#[test]
fn a_motor_that_does_not_stop_overran() {
    let mut r = Rig::new("");
    r.send(CRUCIBLE, C::GoTo(2.0));
    r.run(0.3);
    r.fault(MOTOR, FaultKind::RunsOn);
    r.run(1.2);
    r.failed(F::Overran);
    let before = r.truly();
    r.run(2.0);
    assert_ne!(r.truly(), before, "it turns on");
    r.task.backend_mut().clear_faults();
    r.run(0.1);
    r.send(CRUCIBLE, C::Reset);
    r.run(0.1);
    // Between pockets or in one: Go finds out.
    let s = r.go(4.0);
    assert_eq!((s.state, s.pocket), (S::AtPosition, Some(4)));
    assert_eq!(r.truly(), 4.0);
}

#[test]
fn stop_all_off_a_lost_bus_and_the_end_stop_the_motor() {
    let moving = || {
        let mut r = Rig::new("");
        r.run(1.0);
        r.send(CRUCIBLE, C::GoTo(3.0));
        r.run(0.5);
        assert!(r.motor_on());
        r
    };
    let mut r = moving();
    r.send(CRUCIBLE, C::Stop);
    assert!(!r.motor_on());
    r.run(0.5);
    assert_eq!(r.status().state, S::Unknown);
    assert_eq!(r.go(3.0).pocket, Some(3));

    let mut r = moving();
    r.step(Some(Command::AllOff));
    assert!(!r.motor_on());
    r.run(0.5);
    assert_eq!((r.status().state, r.status().fault), (S::Unknown, None));
    assert_eq!(r.go(1.0).pocket, Some(1));

    let mut r = moving();
    let lost = Fault {
        target: Target::Bus,
        kind: FaultKind::Lost,
        value: None,
    };
    r.task.backend_mut().set_fault(lost).unwrap();
    r.run(0.5);
    let s = r.status();
    assert_eq!((s.fault, s.run), (Some(F::IoInvalid), false));
    r.task.backend_mut().clear_faults();
    r.run(2.0);
    assert!(!r.motor_on(), "it does not go on by itself");
    r.send(CRUCIBLE, C::Reset);
    r.run(0.2);
    assert_eq!(r.go(2.0).pocket, Some(2));

    let mut r = moving();
    r.task.shutdown_step(CycleStats::default(), &mut r.snap);
    assert!(!r.motor_on(), "shutdown");
}

/// `geneva.go` is blocked, and a move is stopped when the condition is lost
/// in it. `geneva.stop` always goes through.
#[test]
fn its_interlock_blocks_go_and_stops_a_move() {
    let mut r = Rig::new(
        "\n[[device.interlock]]\ncommands = [\"geneva.go\"]\n\
         require = [{ signal = \"di.ch8\", on = true }]\non_lost = \"geneva.stop\"\n",
    );
    r.send(CRUCIBLE, C::GoTo(3.0));
    r.run(0.5);
    assert_eq!(r.status().pocket, Some(1), "blocked");
    assert!(!r.motor_on());
    r.send(CRUCIBLE, C::Stop);
    r.output("do.ch8", true);
    r.send(CRUCIBLE, C::GoTo(3.0));
    r.run(0.5);
    assert_eq!(r.status().state, S::Moving);
    r.output("do.ch8", false);
    assert!(!r.motor_on());
    assert_eq!((r.status().state, r.status().fault), (S::Unknown, None));
    r.output("do.ch8", true);
    r.run(1.0);
    assert_eq!(r.status().state, S::Unknown, "it does not go on by itself");
}

/// Another device's interlock on pocket 3 is met there, at rest, only.
#[test]
fn a_condition_on_a_pocket_is_met_only_at_rest_in_it() {
    let mut r = Rig::new(
        "\n[[device]]\nname = \"lift\"\ntype = \"two_position\"\noutput = \"do.ch3\"\n\
         actuated_travel_ms = 50\nrest_travel_ms = 50\non_fault = \"off\"\n\
         [[device.interlock]]\nrequire = [{ device = \"crucible\", position = 3 }]\n\
         on_lost = \"two_position.return\"\n",
    );
    let lift = |r: &Rig| match r.snap.devices[1] {
        DeviceStatus::TwoPosition(s) => s.state,
        other => panic!("not a lift: {other:?}"),
    };
    let tried = |r: &mut Rig| {
        r.send(LIFT, C::Actuate);
        r.run(0.2);
        lift(r)
    };
    for pocket in [2.0, 4.0] {
        r.go(pocket);
        assert_eq!(tried(&mut r), TwoPositionState::Rest, "pocket {pocket}");
    }
    r.go(3.0);
    assert_eq!(tried(&mut r), TwoPositionState::Actuated);
    // It leaves, and the lift goes back.
    r.send(CRUCIBLE, C::GoTo(4.0));
    r.run(0.2);
    assert_eq!(r.status().state, S::Moving);
    assert_eq!(lift(&r), TwoPositionState::Rest);
}
