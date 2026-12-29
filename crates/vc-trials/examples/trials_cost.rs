//! How many trials the two built-in tools have, and how long they take (step
//! 23.3). The count is exact; the time is of a sample spread evenly over all
//! of them, for as many seconds as are given (else 15 for the demo tool, and
//! 35 for the evaporator, whose runs differ more in length). Run it in release:
//!
//! ```text
//! cargo run --release -p vc-trials --example trials_cost -- [threads] [seconds]
//! ```
//!
//! Where each behavior starts from, and the one value of each fault that
//! takes one, are written here until a tool has its `trials.toml`.

use std::collections::BTreeMap;
use std::error::Error;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, DEMO_RECIPES,
    EVAPORATOR_BEHAVIORS, EVAPORATOR_BUS, EVAPORATOR_DEVICES, check_recipe, parse_recipe, resolve,
    resolve_behaviors, resolve_devices,
};
use vc_sim::Fault;
use vc_trials::{Bench, Case, Reference, Rig, shared};

type Runs = &'static [(&'static [&'static str], &'static str, Option<&'static str>)];

const DEMO: Runs = &[
    (&[], "chamber.pump_down", None),
    (&["chamber.pump_down"], "chamber.vent", None),
    (&["chamber.pump_down"], "chamber.argon_oxygen", None),
    (
        &["chamber.pump_down", "chamber.argon_oxygen"],
        "chamber.gas_off",
        None,
    ),
    (&["chamber.pump_down"], "chamber.process", Some("descum")),
    (&["chamber.pump_down"], "chamber.leak_check", None),
    (
        &["chamber.pump_down"],
        "chamber.flow_check_ar",
        Some("ar_points"),
    ),
    (
        &["chamber.pump_down"],
        "chamber.flow_check_o2",
        Some("o2_points"),
    ),
    (&[], "loadlock.pump_down", None),
    (&["loadlock.pump_down"], "loadlock.vent", None),
    (&[], "tool.prepare", None),
    (&["tool.prepare"], "tool.shut_down", None),
    (&[], "tool.run_recipe", Some("descum")),
];

const EVAPORATOR: Runs = &[
    (&[], "chamber.cool_down", None),
    (&["chamber.cool_down"], "chamber.pump_down", None),
    (
        &["chamber.cool_down", "chamber.pump_down"],
        "chamber.vent",
        None,
    ),
    (&[], "chamber.park_dome", None),
    (&["chamber.cool_down"], "chamber.regenerate", None),
];

/// One value for each fault that takes one.
fn value(kind: &str) -> Option<f64> {
    Some(match kind {
        "slow" | "leak" => 5.0,
        "leaks_by" | "max_sccm" | "leaks_sccm" | "passing_sccm" => 10.0,
        "delivers_pct" | "matched_pct" => 80.0,
        "reflected_pct" => 30.0,
        "strikes_at" => 0.03,
        "offset_v" => 0.5,
        "saturated" => 0.1,
        "heat_load" => 20.0,
        // Of an analog input, which is tried only where a file asks.
        _ => return None,
    })
}

struct Tried {
    name: String,
    case: Case,
    reference: Reference,
    copies: Vec<Mutex<Rig>>,
    faults: Vec<Fault>,
    /// Cycles from the tool's start to the behavior's.
    before: u64,
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let threads: usize = args.next().map_or(Ok(4), |a| a.parse())?;
    let given: Option<u64> = args.next().map(|a| a.parse()).transpose()?;
    let demo = (DEMO_BUS, DEMO_DEVICES, &DEMO_BEHAVIORS[..], DEMO);
    let evaporator = (
        EVAPORATOR_BUS,
        EVAPORATOR_DEVICES,
        &EVAPORATOR_BEHAVIORS[..],
        EVAPORATOR,
    );
    for (tool, files, own) in [("rie", demo, 15), ("evaporator", evaporator, 35)] {
        let seconds = Duration::from_secs(given.unwrap_or(own));
        measure(tool, files, seconds, threads)?;
    }
    Ok(())
}

fn measure(
    tool: &str,
    (bus, devices, files, runs): (&str, &str, &[(&str, &str)], Runs),
    budget: Duration,
    threads: usize,
) -> Result<(), Box<dyn Error>> {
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
    let bench = Bench::new(bus, devices, behaviors, Vec::new());
    let faults = bench.faults();
    println!("{tool}: {} faults in the table", faults.len());

    let started = Instant::now();
    let mut all = Vec::new();
    for (from, run, recipe) in runs {
        let recipe = match recipe {
            None => None,
            Some(name) => {
                let mut texts = DEMO_RECIPES.iter();
                let (_, text) = texts.find(|(n, _)| n == name).ok_or("no such recipe")?;
                let def = parse_recipe(text).map_err(|e| e.to_string())?;
                Some(check_recipe(&def, &bench.behaviors).map_err(|e| format!("{e:?}"))?)
            }
        };
        let from: Result<Vec<_>, _> = from.iter().map(|b| bench.start(b, None)).collect();
        let case = Case {
            from: from?,
            run: bench.start(run, recipe)?,
        };
        let (reference, copies) = bench.reference(&case, |_| ())?;
        let before = copies[0].snapshot.cycle;
        let mut tried = Vec::new();
        for fault in faults
            .iter()
            .filter(|f| f.left_out.is_none() && bench.meets(case.run.owner, f))
        {
            match fault.own_values(&bench) {
                Some(values) => tried.extend(values.iter().map(|v| fault.at(*v))),
                None => tried.extend(value(fault.row.kind.name()).map(|v| fault.at(Some(v)))),
            }
        }
        println!(
            "  {run:<24} {:>6.1} s, allowed {:>7.0} s; {:>3} points x {:>3} faults = {:>6} trials",
            bench.seconds(reference.cycles),
            bench.seconds(reference.allowed),
            reference.points.len(),
            tried.len(),
            reference.points.len() * tried.len(),
        );
        all.push(Tried {
            name: (*run).to_owned(),
            case,
            reference,
            copies: copies.into_iter().map(Mutex::new).collect(),
            faults: tried,
            before,
        });
    }
    let references = started.elapsed().as_secs_f64();
    let mut jobs = Vec::new();
    for (t, tried) in all.iter().enumerate() {
        for point in 0..tried.reference.points.len() {
            jobs.extend((0..tried.faults.len()).map(|fault| (t, point, fault)));
        }
    }

    // Spread over all of them: a step that shares no factor with their count.
    let stride = (jobs.len() * 618 / 1000..).find(|s| gcd(*s, jobs.len()) == 1);
    let stride = stride.unwrap_or(1);
    let started = Instant::now();
    let (stepped, skipped) = (AtomicU64::new(0), AtomicU64::new(0));
    let sample = shared(jobs.len(), threads, |n| {
        if started.elapsed() > budget {
            return None;
        }
        let (t, p, f) = jobs[n * stride % jobs.len()];
        let tried = &all[t];
        let point = &tried.reference.points[p];
        let start = Instant::now();
        let mut rig = {
            let rig = tried.copies[p].lock().unwrap_or_else(|e| e.into_inner());
            rig.copy(&bench)
        };
        let mut cycles = 0;
        let fault = [tried.faults[f]];
        let end = bench.trial(
            &tried.case,
            (&tried.reference, point),
            &mut rig,
            &fault,
            |_| {
                cycles += 1;
            },
        );
        stepped.fetch_add(cycles, Ordering::Relaxed);
        skipped.fetch_add(tried.before + point.cycle.unsigned_abs(), Ordering::Relaxed);
        let how = end.map(|e| e.how).map_err(|e| e.to_string());
        Some((t, start.elapsed().as_secs_f64(), how))
    });
    let wall = started.elapsed().as_secs_f64();
    let done: Vec<_> = sample.into_iter().flatten().collect();
    let count = done.len() as f64;
    let mean = done.iter().map(|(_, s, _)| s).sum::<f64>() / count;
    let spread = done.iter().map(|(_, s, _)| (s - mean).powi(2)).sum::<f64>() / count;
    let error = (spread / count).sqrt();
    let total = jobs.len() as f64;
    let (stepped, skipped) = (stepped.into_inner() as f64, skipped.into_inner() as f64);
    println!(
        "  {} trials; the references and copies took {references:.1} s\n  \
         {} of them in {wall:.0} s on {threads} threads: {:.1} ms each, {:.0} s of the tool's \
         time, {:.2} µs a cycle",
        jobs.len(),
        done.len(),
        mean * 1000.0,
        bench.seconds((stepped / count) as u64),
        mean * 1e6 * count / stepped,
    );
    println!(
        "  so all of them: {:.0} s of computing (± {:.0}), {:.1} minutes on {threads} threads; \
         without copies {:.1} times that",
        mean * total,
        2.0 * error * total,
        wall / count * total / 60.0,
        (stepped + skipped) / stepped,
    );
    let mut by: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
    for (t, s, _) in &done {
        let entry = by.entry(&all[*t].name).or_default();
        entry.0 += s;
        entry.1 += 1.0;
    }
    let share = mean * count;
    for (name, (s, n)) in by {
        println!(
            "    {name:<24} {:>3.0} % of the time, {:>5.1} ms each",
            s / share * 100.0,
            s / n * 1000.0
        );
    }
    let mut ends: BTreeMap<String, usize> = BTreeMap::new();
    for (_, _, how) in &done {
        *ends.entry(format!("{how:?}")).or_default() += 1;
    }
    println!("  ended: {ends:?}\n");
    Ok(())
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}
