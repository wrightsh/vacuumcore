//! What the simulator costs (Goal 18): its own time in a cycle, and how
//! many times real time the cyclic task runs with it when nothing paces it,
//! on the demo tool or the evaporator (Goal 21), with a handle on it as in
//! the applications. Run it in release, on a quiet machine:
//!
//! ```text
//! cargo run --release -p vc-rt --example sim_cost -- [simulated minutes] [evaporator]
//! ```

use std::error::Error;
use std::time::Instant;

use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner};
use vc_api::{Command, CommandResult, CycleStats, Request, Snapshot};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, EVAPORATOR_BEHAVIORS,
    EVAPORATOR_BUS, EVAPORATOR_DEVICES, resolve, resolve_behaviors, resolve_devices,
};
use vc_io::{IoBackend, describe_tool};
use vc_rt::CyclicTask;

/// Each measurement is made this many times.
const ROUNDS: usize = 5;

fn main() -> Result<(), Box<dyn Error>> {
    let minutes: u32 = std::env::args().nth(1).map_or(Ok(60), |a| a.parse())?;
    // Its files, and the behavior that runs: one that leaves outputs on.
    let (tool, bus, devices, files, (system, behavior)) = match std::env::args().nth(2).as_deref() {
        None => (
            "demo tool",
            DEMO_BUS,
            DEMO_DEVICES,
            &DEMO_BEHAVIORS[..],
            ("chamber", "pump_down"),
        ),
        Some("evaporator") => (
            "evaporator",
            EVAPORATOR_BUS,
            EVAPORATOR_DEVICES,
            &EVAPORATOR_BEHAVIORS[..],
            ("chamber", "cool_down"),
        ),
        Some(other) => return Err(format!("no tool `{other}` here").into()),
    };
    let bus = resolve("bus.toml", bus, &Catalogue::builtin()?)?;
    let devices = resolve_devices("devices.toml", devices, &bus)?;
    let sources: Vec<BehaviorSource<'_>> = files
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: "behaviors.json",
            text,
        })
        .collect();
    let behaviors = resolve_behaviors(&sources, &devices, &bus)?;
    let description = describe_tool(&bus, &devices, &behaviors);
    let rate = 1000.0 / f64::from(bus.cycle_ms);
    let cycles = minutes.max(1) * 60_000 / bus.cycle_ms;

    let systems = &description.systems;
    let chamber = systems.iter().position(|s| s.name == system);
    let chamber = u16::try_from(chamber.ok_or("no such system")?)?;
    let owner = description.owners.iter().find(|o| o.name == system);
    let pump_down = owner
        .and_then(|o| o.behaviors.iter().position(|b| b.name == behavior))
        .ok_or("no such behavior")?;
    let commands = [
        Command::System {
            system: chamber,
            mode: Mode::Behavior,
        },
        Command::Behavior {
            owner: Owner::System(chamber),
            behavior: BehaviorId(u8::try_from(pump_down)?),
            action: BehaviorAction::Start,
            recipe: None,
        },
    ];

    println!(
        "The {tool}: {} signals, {} devices, a {} ms cycle; {minutes} simulated minutes, \
         {ROUNDS} times",
        bus.signals.len(),
        devices.devices.len(),
        bus.cycle_ms
    );
    let mut outputs = vec![0; bus.signals.len()];
    let mut times = Vec::new();
    for _ in 0..ROUNDS {
        let (_handle, sim) = vc_sim::link(&bus, true);
        let mut task = CyclicTask::with_behaviors(sim, &bus, &devices, &behaviors, rate);
        let mut snapshot = Snapshot::for_description(&description);
        let mut outcomes = Vec::new();
        for (seq, command) in (1..).zip(commands) {
            let request = Request::new(seq, command);
            let stats = CycleStats::default();
            task.step([request], stats, &mut snapshot, &mut outcomes);
        }
        if outcomes.iter().any(|o| o.result != CommandResult::Applied) {
            return Err(format!("{behavior} did not start: {outcomes:?}").into());
        }
        let start = Instant::now();
        for _ in 0..cycles {
            task.step([], CycleStats::default(), &mut snapshot, &mut outcomes);
        }
        times.push(start.elapsed().as_secs_f64());
        for (signal, raw) in outputs.iter_mut().enumerate() {
            *raw = task.backend_mut().bus_output(signal);
        }
    }
    if outputs.iter().all(|raw| *raw == 0) {
        return Err("it left nothing on".into());
    }
    report(
        &format!("The cyclic task with it, through {behavior}"),
        times,
        cycles,
        rate,
    );

    // With the outputs it left.
    let mut times = Vec::new();
    for _ in 0..ROUNDS {
        let (_handle, mut sim) = vc_sim::link(&bus, true);
        let mut image = outputs.clone();
        let start = Instant::now();
        for _ in 0..cycles {
            sim.receive();
            sim.read_inputs(&mut image);
            sim.write_outputs(&image);
            sim.send();
            std::hint::black_box(&mut image);
        }
        times.push(start.elapsed().as_secs_f64());
    }
    report("The simulator alone", times, cycles, rate);
    Ok(())
}

/// The median of the rounds, and the slowest.
fn report(what: &str, mut seconds: Vec<f64>, cycles: u32, rate: f64) {
    seconds.sort_by(f64::total_cmp);
    let cycle_us = |s: f64| s * 1e6 / f64::from(cycles);
    let (median, slowest) = (seconds[seconds.len() / 2], seconds[seconds.len() - 1]);
    println!(
        "  {what}: {:.2} µs a cycle (slowest round {:.2}), {:.0} times real time",
        cycle_us(median),
        cycle_us(slowest),
        f64::from(cycles) / rate / median
    );
}
