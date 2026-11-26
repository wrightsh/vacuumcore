//! VacuumCore bench and diagnostic panel.
//!
//! Hosts the cyclic task in-process and talks to it only through the
//! `vc-api` command queue and snapshot (decision D2). The bus comes from a
//! bus file and the terminal catalogue; the panel is generated from it.

#![forbid(unsafe_code)]

mod app;

use anyhow::{Context, Result, anyhow};
use vc_api::Level;
use vc_api::local;
use vc_config::Catalogue;
use vc_gateway::{Gateway, Session};
use vc_host::{COMMON_USAGE, CommonArgs};

use crate::app::BenchApp;

/// Commands in flight between the panel and the cyclic task.
const COMMAND_CAPACITY: usize = 64;

const USAGE: &str = "usage: vc-bench [options]\n\n  --scan                print a bus file for the EtherCAT bus as found, and\n                        exit (Linux, `igh` feature)\n";

fn usage() -> String {
    format!("{USAGE}{COMMON_USAGE}")
}

fn main() -> Result<()> {
    let args = CommonArgs::parse(std::env::args().skip(1), &[("--scan", false)], &usage())?;
    if args.help {
        println!("{}", usage());
        return Ok(());
    }

    if args.extra("--scan").is_some() {
        let catalogue = vc_host::load_catalogue(&args)?;
        print!("{}", scan(&catalogue)?);
        return Ok(());
    }
    // The bench panel starts with no devices unless a file is named.
    let tool = vc_host::load_tool(&args, None, None)?;
    let (backend, backend_label) = vc_host::open_backend(&args, &tool.bus, &tool.catalogue)?;
    let config = vc_host::runner_config(&args, &tool.bus);
    let cycle_rate_hz = 1.0 / config.period.as_secs_f64();
    let description = vc_io::describe_with_devices(&tool.bus, &tool.devices);
    let policy = vc_host::load_policy(&args, &description)?;
    let (client, core) = local::link(description, COMMAND_CAPACITY);
    let runner = vc_rt::spawn_with_devices(backend, &tool.bus, &tool.devices, core, config)
        .context("starting the cyclic thread")?;
    vc_host::exit_on_signal(runner.stopper())?;
    for warning in &runner.rt_status().warnings {
        eprintln!("warning: {warning}");
    }
    let backend_label = format!("{backend_label}, {}", runner.rt_status());
    // Until step 5.6 takes the level from the OS user's groups, a
    // Maintenance dev session, on either backend.
    let gateway = Gateway::new(client, policy, "vc-bench", cycle_rate_hz);
    let session = Session::dev_for_os_user(Level::Maintenance);
    let app = BenchApp::new(gateway, session, Some(runner), backend_label, cycle_rate_hz);

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("VacuumCore bench")
            .with_inner_size([880.0, 860.0]),
        ..Default::default()
    };
    // The app (and with it the runner) is dropped when the window closes,
    // which runs the shutdown cycles with all outputs at their safe values.
    eframe::run_native(
        "VacuumCore bench",
        options,
        Box::new(|_cc| Ok(Box::new(app))),
    )
    .map_err(|e| anyhow!("panel failed: {e}"))
}

/// A starter bus file for the slaves on the EtherCAT bus.
#[cfg(feature = "igh")]
fn scan(catalogue: &Catalogue) -> Result<String> {
    let master = vc_ethercat::Master::request(0).context("opening the EtherCAT master")?;
    let slaves = master.slaves().context("reading the slaves")?;
    Ok(vc_ethercat::starter_file(&slaves, catalogue))
}

#[cfg(not(feature = "igh"))]
fn scan(_catalogue: &Catalogue) -> Result<String> {
    anyhow::bail!("--scan needs EtherCAT support; rebuild with `--features igh`")
}
