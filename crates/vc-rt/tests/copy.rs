//! A copy of the task runs as its original, cycle for cycle, and the two do
//! not touch each other (Goal 23, D224).

#![allow(clippy::unwrap_used)] // test helpers

use vc_api::behavior::{BehaviorAction, BehaviorEvent, BehaviorId, Mode, Owner};
use vc_api::local::{self, Feed};
use vc_api::process_data::Row;
use vc_api::{Command, CycleStats, IoDescription, Request, Snapshot};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, EVAPORATOR_BEHAVIORS,
    EVAPORATOR_BUS, EVAPORATOR_DEVICES, ResolvedBus, SimFault, resolve, resolve_behaviors,
    resolve_devices,
};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::{PlantSnapshot, SimBackend};

struct Run {
    task: CyclicTask<SimBackend>,
    feed: Feed,
    snapshot: Snapshot,
    plant: PlantSnapshot,
}

/// What one cycle left: snapshots and rows are compared as text, since
/// a value may be NaN.
struct Seen {
    snapshot: String,
    plant: PlantSnapshot,
    events: Vec<BehaviorEvent>,
    rows: Vec<Row>,
}

fn rings(task: &mut CyclicTask<SimBackend>, description: &IoDescription) -> Feed {
    let (mut client, mut core) = local::link(description.clone(), 4);
    task.set_events(core.take_events().unwrap());
    task.set_rows(core.take_rows().unwrap());
    client.take_feed().unwrap()
}

impl Run {
    fn step(&mut self, commands: &[Command]) {
        let requests: Vec<Request> = commands.iter().map(|c| Request::new(1, *c)).collect();
        let stats = CycleStats::default();
        let mut outcomes = Vec::new();
        self.task
            .step(requests, stats, &mut self.snapshot, &mut outcomes);
        self.task.backend().plant(&mut self.plant);
    }

    fn seen(&mut self) -> Seen {
        Seen {
            snapshot: format!("{:?}", self.snapshot),
            plant: self.plant.clone(),
            events: self.feed.events().collect(),
            rows: self.feed.rows().collect(),
        }
    }

    fn copy(&self, description: &IoDescription) -> Self {
        let mut task = self.task.copy();
        Run {
            feed: rings(&mut task, description),
            task,
            snapshot: self.snapshot.clone(),
            plant: self.plant.clone(),
        }
    }
}

/// The texts are long: only where they part is printed.
fn same(a: &str, b: &str, second: u32) {
    let differ = a.bytes().zip(b.bytes()).position(|(a, b)| a != b);
    if let Some(n) = differ {
        let near = |t: &str| t.get(n.saturating_sub(80)..n + 80).unwrap_or(t).to_owned();
        panic!("at {second} s:\n  {}\n  {}", near(a), near(b));
    }
    assert_eq!(a.len(), b.len());
}

/// `behavior` of the first system, with a copy taken at each of `at` seconds
/// and run beside it to the end.
fn copies_run_as_the_original(
    (bus, devices, files): (&str, &str, &[(&str, &str)]),
    behavior: &str,
    fault: &str,
    (at, seconds): (&[u32], u32),
) {
    let bus: ResolvedBus = resolve("bus.toml", bus, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
    let sources: Vec<BehaviorSource<'_>> = files
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: "behaviors.json",
            text,
        })
        .collect();
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let sim = SimBackend::new(&bus, true);
    let plant = sim.describe(&bus).snapshot();
    let mut task = CyclicTask::with_behaviors(sim, &bus, &devices, &behaviors, 100.0);
    let mut original = Run {
        feed: rings(&mut task, &description),
        task,
        snapshot: Snapshot::for_description(&description),
        plant,
    };
    original.step(&[]);
    let system = 0;
    let mode = Mode::Behavior;
    original.step(&[Command::System { system, mode }]);
    let id = behaviors.owner("chamber").unwrap().behavior(behavior);
    original.step(&[Command::Behavior {
        owner: Owner::System(system),
        behavior: BehaviorId(id.unwrap().0),
        action: BehaviorAction::Start,
        recipe: None,
    }]);
    original.seen();

    let mut copies: Vec<Run> = Vec::new();
    let (mut events, mut rows) = (0, 0);
    let half = (at[at.len() - 1] + seconds) / 2;
    for second in 0..seconds {
        if at.contains(&second) {
            copies.push(original.copy(&description));
        }
        if second == half {
            // One of them goes its own way, and the others are not moved.
            let fault = SimFault::parse(fault).unwrap();
            let mut broken = original.copy(&description);
            let sim = broken.task.backend_mut();
            sim.set_named(&bus, &[fault]).unwrap();
            for _ in 0..500 {
                broken.step(&[]);
            }
            assert_ne!(broken.plant.values, original.plant.values);
        }
        for _ in 0..100 {
            original.step(&[]);
            let expected = original.seen();
            events += expected.events.len();
            rows += expected.rows.len();
            for copy in &mut copies {
                copy.step(&[]);
                let seen = copy.seen();
                same(&seen.snapshot, &expected.snapshot, second);
                assert!(seen.plant == expected.plant, "at {second} s");
                assert_eq!(seen.events, expected.events, "at {second} s");
                let text = |rows: &[Row]| format!("{rows:?}");
                same(&text(&seen.rows), &text(&expected.rows), second);
            }
        }
    }
    // It was not equal for want of anything to compare.
    assert!(events > 5 && rows > 50, "{events} events, {rows} rows");
    assert_eq!(original.snapshot.events_lost, 0);
}

#[test]
fn a_copy_of_the_demo_runs_as_it_does() {
    copies_run_as_the_original(
        (DEMO_BUS, DEMO_DEVICES, &DEMO_BEHAVIORS),
        "pump_down",
        "ai.ch1.value:leak=5",
        (&[0, 15], 40),
    );
}

#[test]
fn a_copy_of_the_evaporator_runs_as_it_does() {
    copies_run_as_the_original(
        (EVAPORATOR_BUS, EVAPORATOR_DEVICES, &EVAPORATOR_BEHAVIORS),
        "cool_down",
        "do_108.cryo_compressor:compressor_off",
        (&[0, 5], 75),
    );
}
