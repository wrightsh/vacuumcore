//! Runs the cyclic task on the simulated bench bus with no panel and
//! prints cycle statistics, to measure timing on a machine.
//!
//! ```text
//! cargo run --release -p vc-rt --example soak -- --seconds 3600 --rt --cpu 3
//! ```
//!
//! Without `--rt` it runs as an ordinary thread. Exits with status 1 if
//! there was an overrun or the latency limit (`--max-latency-us`) was
//! exceeded.

use std::error::Error;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use vc_api::{Command, CycleStats, OutputMode, local};
use vc_config::{BENCH_CONFIG, Catalogue, resolve};
use vc_io::describe;
use vc_rt::{RtConfig, RunnerConfig};
use vc_sim::SimBackend;

const USAGE: &str = "usage: soak [--seconds N] [--rt] [--cpu N] [--priority N] \
                     [--period-ms N] [--max-latency-us N]";

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let (mut seconds, mut rt, mut cpu, mut priority) = (10u64, false, 3usize, None);
    let (mut period_ms, mut max_latency_us) = (None, None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value\n{USAGE}"));
        match arg.as_str() {
            "--seconds" => seconds = value()?.parse()?,
            "--rt" => rt = true,
            "--cpu" => cpu = value()?.parse()?,
            "--priority" => priority = Some(value()?.parse()?),
            "--period-ms" => period_ms = Some(value()?.parse()?),
            "--max-latency-us" => max_latency_us = Some(value()?.parse::<u64>()?),
            _ => return Err(format!("unknown option `{arg}`\n{USAGE}").into()),
        }
    }

    let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin()?)?;
    let mut config = RunnerConfig::for_bus(&bus);
    if let Some(ms) = period_ms {
        config.period = Duration::from_millis(ms);
    }
    if rt {
        config.rt = RtConfig::target(cpu);
        if priority.is_some() {
            config.rt.priority = priority;
        }
    }
    let (mut client, core) = local::link(describe(&bus), 64);
    let runner = vc_rt::spawn(SimBackend::new(&bus, true), &bus, core, config)?;
    println!("period {:?}, {}", config.period, runner.rt_status());
    for warning in &runner.rt_status().warnings {
        println!("warning: {warning}");
    }

    // Give the loop something to do: one output toggling as fast as it can.
    if let Some(signal) = client.description().signal("do.ch1") {
        let mode = OutputMode::Toggle {
            half_period_cycles: 1,
        };
        client.send(Command::SetDigital { signal, mode })?;
    }

    let start = Instant::now();
    let mut next_report = Duration::from_secs(10);
    while start.elapsed() < Duration::from_secs(seconds) {
        std::thread::sleep(Duration::from_millis(200));
        if start.elapsed() >= next_report {
            let latest = client.latest();
            report(&latest.timing, latest.cycle);
            next_report += Duration::from_secs(10);
        }
    }
    let latest = client.latest();
    let (timing, cycle) = (latest.timing, latest.cycle);
    runner.stop().map_err(|_| "the cyclic thread panicked")?;
    println!("final:");
    report(&timing, cycle);

    let too_late = max_latency_us.is_some_and(|limit| timing.latency_max_ns / 1000 > limit);
    if timing.overruns > 0 || too_late {
        println!("FAILED");
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}

fn report(t: &CycleStats, cycle: u64) {
    println!(
        "cycle {cycle}: period min {} / mean {} / max {} µs, max latency {} µs, overruns {}",
        t.period_min_ns / 1000,
        t.period_mean_ns / 1000,
        t.period_max_ns / 1000,
        t.latency_max_ns / 1000,
        t.overruns
    );
    println!("  {}", t.spread());
}
