//! VacuumCore bench and diagnostic panel.
//!
//! Hosts the cyclic task in-process and talks to it only through the
//! `vc-api` command queue and snapshot (decision D2). The bus comes from a
//! bus file and the terminal catalogue; the panel is generated from it.

#![forbid(unsafe_code)]

mod app;

use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use vc_api::local;
use vc_config::Catalogue;
use vc_gateway::Gateway;
use vc_host::{COMMON_USAGE, CommonArgs, Homes, Locations, Start};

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
    // `--tool`, or on the real bus /etc/vacuumcore/tool if it exists;
    // otherwise the bench panel starts with no devices unless a file is
    // named, as in 0.13. Every location, once (D159).
    let chosen = vc_host::choose_tool(&args, false)?;
    let start = Start {
        tool: chosen.as_ref(),
        ..Start::default()
    };
    let locations = Locations::resolve(&args, &start, &Homes::here())?;
    if vc_host::where_command(&args, &locations, &[]) {
        return Ok(());
    }
    // Files of 0.13 that this tool has no own copy of yet: named, never
    // moved or read (D158). The Files section names them all.
    for left in locations.notes_from_0_13() {
        eprintln!("note: {left}");
    }
    if vc_host::set_password_command(&args, &locations)? {
        return Ok(());
    }
    let tool = vc_host::load_tool(&locations)?;
    if vc_host::sim_list_command(&args, &tool) {
        return Ok(());
    }
    // A bad behavior file stops startup, like a bad device file.
    let behaviors = vc_host::load_behaviors(&locations, &tool)?;
    // Before the cyclic thread starts: a bad value stops startup (D141).
    let system_settings = vc_host::settings(&locations, &behaviors)?;
    // `sim` is the way into the simulator, and goes to its window. On the
    // real bus there is none (D191, D217).
    let vc_host::Opened {
        backend,
        label: backend_label,
        sim,
        pace,
        faults_at_start,
        faults_to_come,
    } = vc_host::open_backend(&args, &tool.bus, &tool.catalogue)?;
    let (hand, pace) = pace.unzip();
    let sim_view = sim.map(|handle| {
        let names = vc_host::signal_names(&tool.bus, &tool.devices);
        let names = names.into_iter().map(|n| vc_simview::Name {
            signal: n.signal,
            device: n.device,
            system: n.system,
            status_bit: n.status_bit,
        });
        let systems = tool
            .devices
            .systems
            .iter()
            .map(|s| s.title.clone())
            .collect();
        let mut view =
            vc_simview::SimView::new(handle, names.collect(), systems, tool.bus.cycle_ms);
        view.started_with(&faults_at_start, faults_to_come);
        view.set_open(args.sim_window);
        view.set_pace(hand);
        view
    });
    let config = vc_host::runner_config(&args, &tool.bus);
    let cycle_rate_hz = 1.0 / config.period.as_secs_f64();
    let description = vc_io::describe_tool(&tool.bus, &tool.devices, &behaviors);
    let policy = vc_host::load_policy(&args, &locations, &description)?;
    let recorder = vc_host::start_recorder(&locations, &policy)?;
    let (client, core) = local::link(description, COMMAND_CAPACITY);
    let runner = vc_rt::spawn_paced(
        backend,
        &tool.bus,
        &tool.devices,
        &behaviors,
        core,
        config,
        pace,
    )
    .context("starting the cyclic thread")?;
    let signal_exit = vc_host::exit_on_signal(runner.stopper())?;
    for warning in &runner.rt_status().warnings {
        eprintln!("warning: {warning}");
    }
    let backend_label = format!("{backend_label}, {}", runner.rt_status());
    let mut gateway = Gateway::new(client, policy, "vc-bench", cycle_rate_hz);
    gateway.set_log(vc_host::start_log(&locations)?);
    gateway.set_recorder(recorder);
    gateway.set_library(vc_host::library(&locations, &tool, &behaviors)?);
    gateway.set_settings(system_settings);
    let users = Arc::new(vc_host::users(&locations));
    let mut app = BenchApp::new(gateway, users, Some(runner), backend_label, cycle_rate_hz);
    app.set_sim_view(sim_view)?;

    let title = match &locations.tool {
        Some(t) => format!("VacuumCore bench — {}", t.folder.def.title),
        None => "VacuumCore bench".to_owned(),
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([880.0, 860.0]),
        ..Default::default()
    };
    // The app (and with it the runner) is dropped when the window closes,
    // which runs the shutdown cycles with all outputs at their safe values.
    // A signal closes the window the same way, after switching the outputs
    // off; `finish` then exits with the signal's status.
    // If the window does not answer, as with the screen locked, the signal
    // thread ends the command log itself (D227).
    signal_exit.set_closer(app.closer());
    let on_signal = signal_exit.clone();
    let result = eframe::run_native(
        "VacuumCore bench",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            on_signal.on_signal_close(move || {
                // This one by name: from another thread "the current window"
                // may be the simulator's, which would close alone.
                let main = eframe::egui::ViewportId::ROOT;
                ctx.send_viewport_cmd_to(main, eframe::egui::ViewportCommand::Close);
                ctx.request_repaint_of(main);
            });
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow!("panel failed: {e}"));
    signal_exit.finish(result)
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
