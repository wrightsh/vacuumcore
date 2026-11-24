//! VacuumCore operator application.
//!
//! Hosts the cyclic task in-process and talks to it only through the
//! `vc-api` command queue and snapshot (D2, D28), like `vc-bench`. It is
//! drawn entirely from a theme: code names tokens, never colours or sizes.

#![forbid(unsafe_code)]

mod app;
mod settings;
mod themes;

use anyhow::{Context, Result, anyhow};
use vc_api::local;
use vc_host::{COMMON_USAGE, CommonArgs};

use crate::app::OperatorApp;

/// Commands in flight between the application and the cyclic task.
const COMMAND_CAPACITY: usize = 64;

const USAGE: &str = "usage: vc-operator [options]\n\n  --theme <name>        start in this theme (light or dark) instead of the\n                        saved choice\n";

fn usage() -> String {
    format!("{USAGE}{COMMON_USAGE}")
}

fn main() -> Result<()> {
    let args = CommonArgs::parse(std::env::args().skip(1), &[("--theme", true)], &usage())?;
    if args.help {
        println!("{}", usage());
        return Ok(());
    }
    let requested_theme = args.extra("--theme").and_then(|v| v.clone());

    // Until the demo tool (step 4.5) the default is the bench with its valve.
    let tool = vc_host::load_tool(
        &args,
        Some((
            "configs/bench-devices.toml (built in)",
            vc_config::BENCH_DEVICES,
        )),
    )?;
    let (backend, backend_label) = vc_host::open_backend(&args, &tool.bus, &tool.catalogue)?;
    let config = vc_host::runner_config(&args, &tool.bus);
    let cycle_rate_hz = 1.0 / config.period.as_secs_f64();
    let (client, core) = local::link(
        vc_io::describe_with_devices(&tool.bus, &tool.devices),
        COMMAND_CAPACITY,
    );
    let runner = vc_rt::spawn_with_devices(backend, &tool.bus, &tool.devices, core, config)
        .context("starting the cyclic thread")?;
    vc_host::exit_on_signal(runner.stopper())?;
    for warning in &runner.rt_status().warnings {
        eprintln!("warning: {warning}");
    }
    let backend_label = format!("{backend_label}, {}", runner.rt_status());
    let app = OperatorApp::new(
        client,
        Some(runner),
        tool.name,
        backend_label,
        cycle_rate_hz,
        settings::default_path(),
        requested_theme.as_deref(),
    );

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("VacuumCore")
            .with_inner_size([1100.0, 760.0]),
        ..Default::default()
    };
    // The app (and with it the runner) is dropped when the window closes,
    // which runs the shutdown cycles with all outputs at their safe values.
    eframe::run_native("VacuumCore", options, Box::new(|_cc| Ok(Box::new(app))))
        .map_err(|e| anyhow!("application failed: {e}"))
}
