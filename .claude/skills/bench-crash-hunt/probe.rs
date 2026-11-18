//! Startup probe for the bench-crash-hunt skill. NOT part of the build:
//! copy it to `apps/vc-bench/examples/startup_probe.rs` to use it, and
//! delete that copy when done (never commit it).
//!
//! Starts the cyclic task on the real bus with the RT settings vc-bench
//! uses, with no GUI, runs for two seconds, stops cleanly, and prints one
//! line. It sends no commands, so every output stays at its safe value.
//!
//! Build and run:
//!
//! ```text
//! cargo build --release -p vc-bench --features igh --example startup_probe
//! target/release/examples/startup_probe
//! ```

use std::time::Duration;

use vc_api::local;
use vc_config::{BENCH_CONFIG, Catalogue, resolve};
use vc_rt::{RtConfig, RunnerConfig};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let catalogue = Catalogue::builtin()?;
    let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue)?;
    let igh = vc_ethercat::IghBackend::open(0, &bus, &catalogue)?;
    let mut config = RunnerConfig::for_bus(&bus);
    config.rt = RtConfig::target(3);
    let (mut client, core) = local::link(vc_io::describe(&bus), 64);
    // Boxed as in vc-bench, so the same code path runs.
    let backend: Box<dyn vc_io::IoBackend + Send> = Box::new(igh);
    let runner = vc_rt::spawn(backend, &bus, core, config)?;
    std::thread::sleep(Duration::from_secs(2));
    let s = client.latest().clone();
    runner.stop().map_err(|_| "cyclic thread panicked")?;
    println!(
        "ok cycle {} op {} latency {} us",
        s.cycle,
        s.bus.is_operational(),
        s.timing.latency_max_ns / 1000
    );
    Ok(())
}
