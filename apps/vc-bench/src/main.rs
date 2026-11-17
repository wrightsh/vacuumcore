//! VacuumCore bench and diagnostic panel (Goal 1).
//!
//! Hosts the cyclic task in-process and talks to it only through the
//! `vc-api` command queue and snapshot (decision D2).

#![forbid(unsafe_code)]

mod app;
mod args;

use anyhow::{Context, Result, anyhow};
use vc_api::goal1::local;
use vc_io::goal1::{IoBackend, SimBackend, SimConfig};
use vc_rt::RunnerConfig;

use crate::app::BenchApp;
use crate::args::{Args, Backend, USAGE};

/// Commands in flight between the panel and the cyclic task.
const COMMAND_CAPACITY: usize = 64;

fn main() -> Result<()> {
    let args = Args::parse(std::env::args().skip(1))?;
    if args.help {
        println!("{USAGE}");
        return Ok(());
    }

    let (backend, backend_label) = open_backend(args)?;
    let config = RunnerConfig::default();
    let cycle_rate_hz = 1.0 / config.period.as_secs_f64();
    let (client, core) = local::link(COMMAND_CAPACITY);
    let runner =
        vc_rt::goal1::spawn(backend, core, config).context("starting the cyclic thread")?;
    let app = BenchApp::new(client, Some(runner), backend_label, cycle_rate_hz);

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("VacuumCore bench")
            .with_inner_size([620.0, 460.0]),
        ..Default::default()
    };
    // The app (and with it the runner) is dropped when the window closes,
    // which runs the shutdown cycles with all outputs off.
    eframe::run_native(
        "VacuumCore bench",
        options,
        Box::new(|_cc| Ok(Box::new(app))),
    )
    .map_err(|e| anyhow!("panel failed: {e}"))
}

fn open_backend(args: Args) -> Result<(Box<dyn IoBackend + Send>, String)> {
    match args.backend {
        Backend::Sim => {
            let sim = SimBackend::new(SimConfig {
                loopback: args.loopback,
                ..SimConfig::default()
            });
            let label = if args.loopback {
                "sim (loopback)"
            } else {
                "sim"
            };
            Ok((Box::new(sim), label.to_owned()))
        }
        Backend::Igh => open_igh(),
    }
}

#[cfg(feature = "igh")]
fn open_igh() -> Result<(Box<dyn IoBackend + Send>, String)> {
    let bus = vc_ethercat::IghBackend::open(0).context("opening the EtherCAT bus")?;
    let layout = bus.layout();
    println!(
        "EtherCAT: EL1008 at position {}, EL2008 at position {}",
        layout.el1008, layout.el2008
    );
    for slave in &layout.unknown {
        eprintln!(
            "warning: unknown slave at position {} (vendor {:#010x}, product {:#010x}) \
             is left unconfigured and will not reach OP",
            slave.position, slave.vendor_id, slave.product_code
        );
    }
    Ok((Box::new(bus), "EtherCAT".to_owned()))
}

#[cfg(not(feature = "igh"))]
fn open_igh() -> Result<(Box<dyn IoBackend + Send>, String)> {
    anyhow::bail!("this build has no EtherCAT support; rebuild with `--features igh`")
}
