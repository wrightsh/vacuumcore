//! Pause and step (Goal 22 step 22.7, D220): a run with pauses in it is the
//! run without them, cycle for cycle.

#![allow(clippy::unwrap_used)] // test helpers

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, RunStatus};
use vc_api::{BusState, Command, local};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, resolve, resolve_behaviors,
    resolve_devices,
};
use vc_device::BusTime;
use vc_io::{IoBackend, PaceHandle, describe_tool, pace};
use vc_rt::{RunnerConfig, spawn_paced};
use vc_sim::SimBackend;

/// The process image of each cycle, inputs and outputs, in order.
type Cycles = Arc<Mutex<Vec<Vec<i32>>>>;

/// The simulator, with every cycle's image kept.
struct Kept {
    sim: SimBackend,
    cycles: Cycles,
}

impl IoBackend for Kept {
    fn receive(&mut self) {
        self.sim.receive();
    }
    fn read_inputs(&self, image: &mut [i32]) {
        self.sim.read_inputs(image);
    }
    fn write_outputs(&mut self, image: &[i32]) {
        self.cycles.lock().unwrap().push(image.to_vec());
        self.sim.write_outputs(image);
    }
    fn send(&mut self) {
        self.sim.send();
    }
    fn bus_state(&self) -> BusState {
        self.sim.bus_state()
    }
    fn bus_time(&self) -> BusTime {
        self.sim.bus_time()
    }
}

/// 60 s of bus time.
const CYCLES: usize = 6000;

/// The demo's `pump_down`, started in the first cycle, for [`CYCLES`]: a
/// cycle of 10 ms of bus time every 0.1 ms. `disturb` gets the hand on its
/// pace, and leaves it running.
fn pump_down(disturb: impl FnOnce(&PaceHandle, &Cycles)) -> Vec<Vec<i32>> {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let sources = DEMO_BEHAVIORS.map(|(owner, text)| BehaviorSource {
        owner,
        file: owner,
        text,
    });
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let system = description.systems.iter().position(|s| s.name == "chamber");
    let system: u16 = system.unwrap().try_into().unwrap();
    let mut owners = description.owners.iter();
    let owner = owners.find(|o| o.name == "chamber").unwrap();
    let mut of_it = owner.behaviors.iter();
    let behavior = of_it.position(|b| b.name == "pump_down").unwrap();
    let (mut client, core) = local::link(description, 16);
    // On the queue before the first cycle.
    let mode = Mode::Behavior;
    client.send(Command::System { system, mode }).unwrap();
    client
        .send(Command::Behavior {
            owner: Owner::System(system),
            behavior: BehaviorId(behavior.try_into().unwrap()),
            action: BehaviorAction::Start,
            recipe: None,
        })
        .unwrap();
    let cycles = Cycles::default();
    let backend = Kept {
        sim: SimBackend::new(&bus, true),
        cycles: Arc::clone(&cycles),
    };
    let config = RunnerConfig {
        period: Duration::from_micros(100),
        ..RunnerConfig::default()
    };
    let (hand, pace) = pace();
    let runner = spawn_paced(
        backend,
        &bus,
        &devices,
        &behaviors,
        core,
        config,
        Some(pace),
    );
    let runner = runner.unwrap();
    disturb(&hand, &cycles);
    until(|| cycles.lock().unwrap().len() >= CYCLES);
    let ran = client
        .latest()
        .owners
        .iter()
        .any(|o| matches!(o.run, RunStatus::Running | RunStatus::Succeeded));
    assert!(ran, "pump_down did not run");
    runner.stop().unwrap();
    let mut all = std::mem::take(&mut *cycles.lock().unwrap());
    all.truncate(CYCLES);
    all
}

fn until(done: impl Fn() -> bool) {
    let give_up = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < give_up, "timed out");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_run_with_pauses_and_steps_is_the_same_as_one_without() {
    let straight = pump_down(|_, _| {});
    let mut stood = 0;
    let disturbed = pump_down(|hand, cycles| {
        let count = || cycles.lock().unwrap().len();
        for step in [1, 10, 100, 1, 37] {
            hand.pause();
            until(|| hand.stands_still());
            let at = count();
            thread::sleep(Duration::from_millis(5));
            assert_eq!(count(), at, "a cycle ran while it was paused");
            assert!(hand.step(step));
            until(|| hand.left() == 0);
            let to = at + usize::try_from(step).unwrap();
            until(|| count() == to);
            thread::sleep(Duration::from_millis(5));
            assert_eq!(count(), to);
            if to < CYCLES {
                stood += 1;
            }
            hand.resume();
            thread::sleep(Duration::from_millis(10));
        }
    });
    assert!(stood > 1, "it was over before it was paused");
    for (n, (a, b)) in straight.iter().zip(&disturbed).enumerate() {
        assert_eq!(a, b, "cycle {n}");
    }
    // And it was a run with something in it.
    let changes = straight.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(changes > 1000, "{changes}");
}
