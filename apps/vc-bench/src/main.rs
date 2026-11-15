//! Bench and diagnostic panel. The egui panel arrives in Goal 1 step 1.5;
//! until then this runs the cyclic task on the simulator for two seconds,
//! toggling output 0 at 5 Hz with loopback, and prints what it sees.

#![forbid(unsafe_code)]

use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use vc_api::{Command, local, toggle};
use vc_io::{SimBackend, SimConfig};
use vc_rt::RunnerConfig;

fn main() -> Result<()> {
    let config = RunnerConfig::default();
    let rate_hz = 1.0 / config.period.as_secs_f64();
    let (mut client, core) = local::link(64);
    let sim = SimBackend::new(SimConfig {
        loopback: true,
        ..SimConfig::default()
    });
    let runner = vc_rt::spawn(sim, core, config).context("starting the cyclic thread")?;

    let setting = toggle::setting(5.0, rate_hz);
    client
        .send(Command::SetOutputMode {
            channel: 0,
            mode: setting.mode(),
        })
        .map_err(|e| anyhow!("{e}"))?;
    println!(
        "sim backend, {rate_hz} Hz cycle; output 0 toggling at {:.2} Hz",
        setting.actual_hz
    );

    for _ in 0..20 {
        thread::sleep(Duration::from_millis(100));
        let s = client.latest();
        println!(
            "cycle {:>4}  out {:08b}  in {:08b}  max latency {:>6} µs  overruns {}",
            s.cycle,
            s.outputs,
            s.inputs,
            s.timing.latency_max_ns / 1000,
            s.timing.overruns
        );
    }

    runner
        .stop()
        .map_err(|_| anyhow!("cyclic thread panicked"))?;
    println!("stopped; outputs {:08b}", client.latest().outputs);
    Ok(())
}
