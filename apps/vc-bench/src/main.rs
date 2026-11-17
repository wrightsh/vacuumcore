//! VacuumCore bench and diagnostic panel.
//!
//! Hosts the cyclic task in-process and talks to it only through the
//! `vc-api` command queue and snapshot (decision D2). The bus comes from a
//! bus file and the terminal catalogue; the panel is generated from it.

#![forbid(unsafe_code)]

mod app;
mod args;
#[cfg(any(feature = "igh", test))]
mod goal1_igh;

use anyhow::{Context, Result, anyhow, bail};
use std::time::Duration;
use vc_api::local;
use vc_config::{BENCH_CONFIG, Catalogue, ResolvedBus};
use vc_io::{IoBackend, SimBackend};

use vc_rt::{RtConfig, RunnerConfig, Stopper};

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

    let bus = load_bus(&args)?;
    let (backend, backend_label) = open_backend(&args, &bus)?;
    let mut config = RunnerConfig::for_bus(&bus);
    if args.rt {
        config.rt = RtConfig {
            priority: Some(args.rt_priority),
            ..RtConfig::target(args.rt_cpu)
        };
    }
    let cycle_rate_hz = 1.0 / config.period.as_secs_f64();
    let (client, core) = local::link(vc_io::describe(&bus), COMMAND_CAPACITY);
    let runner = vc_rt::spawn(backend, &bus, core, config).context("starting the cyclic thread")?;
    exit_on_signal(runner.stopper())?;
    for warning in &runner.rt_status().warnings {
        eprintln!("warning: {warning}");
    }
    let backend_label = format!("{backend_label}, {}", runner.rt_status());
    let app = BenchApp::new(client, Some(runner), backend_label, cycle_rate_hz);

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("VacuumCore bench")
            .with_inner_size([760.0, 860.0]),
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

/// On SIGINT (Ctrl-C), SIGTERM, SIGHUP, or SIGQUIT: run the shutdown
/// cycles so the last frames carry safe outputs, then exit. Without this
/// the process would die with outputs as they were, and only the terminal
/// watchdog would switch them off. SIGKILL cannot be caught; that case is
/// the watchdog's.
fn exit_on_signal(stopper: Stopper) -> Result<()> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};

    let mut signals = signal_hook::iterator::Signals::new([SIGINT, SIGTERM, SIGHUP, SIGQUIT])
        .context("installing signal handlers")?;
    std::thread::Builder::new()
        .name("vc-signals".into())
        .spawn(move || {
            if let Some(number) = signals.forever().next() {
                let signal = signal_hook::low_level::signal_name(number).unwrap_or("signal");
                if stopper.stop_and_wait(Duration::from_secs(1)) {
                    eprintln!("signal {signal}: outputs switched off, exiting");
                } else {
                    eprintln!(
                        "signal {signal}: the cyclic thread did not stop within 1 s; exiting, \
                         the terminal watchdog switches the outputs off"
                    );
                }
                std::process::exit(128 + number);
            }
        })
        .context("starting the signal thread")?;
    Ok(())
}

/// The catalogue (built-in plus `--catalog`) and the bus file resolved
/// against it.
fn load_bus(args: &Args) -> Result<ResolvedBus> {
    let mut catalogue = Catalogue::builtin()?;
    for dir in &args.catalogs {
        catalogue.add_dir(dir)?;
    }
    let bus = match &args.config {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading {}", path.display()))?;
            vc_config::resolve(&path.display().to_string(), &text, &catalogue)?
        }
        None => vc_config::resolve("configs/bench.toml (built in)", BENCH_CONFIG, &catalogue)?,
    };
    Ok(bus)
}

fn open_backend(args: &Args, bus: &ResolvedBus) -> Result<(Box<dyn IoBackend + Send>, String)> {
    match args.backend {
        Backend::Sim => {
            let mut sim = SimBackend::new(bus, args.loopback);
            for (name, raw) in &args.sim_force {
                let signal = bus
                    .signal(name)
                    .filter(|n| bus.signals[*n].direction == vc_config::Direction::Input);
                let Some(signal) = signal else {
                    bail!("--sim-force: `{name}` is not an input on this bus");
                };
                sim.force_input(signal, Some(*raw));
            }
            let label = if args.loopback {
                "sim (loopback)"
            } else {
                "sim"
            };
            Ok((Box::new(sim), label.to_owned()))
        }
        Backend::Igh => open_igh(bus),
    }
}

#[cfg(feature = "igh")]
fn open_igh(bus: &ResolvedBus) -> Result<(Box<dyn IoBackend + Send>, String)> {
    let igh = vc_ethercat::IghBackend::open(0).context("opening the EtherCAT bus")?;
    let layout = igh.layout();
    println!(
        "EtherCAT: EL1008 at position {}, EL2008 at position {}",
        layout.el1008, layout.el2008
    );
    eprintln!(
        "note: until Goal 2 step 2.5 the IgH backend exchanges the EL2008 and EL1008 only; \
         other terminals stay unconfigured and their signals are shown as invalid"
    );
    let adapter = goal1_igh::Goal1Adapter::new(igh, bus)?;
    Ok((
        Box::new(adapter),
        "EtherCAT (EL2008 and EL1008 only)".to_owned(),
    ))
}

#[cfg(not(feature = "igh"))]
fn open_igh(_bus: &ResolvedBus) -> Result<(Box<dyn IoBackend + Send>, String)> {
    bail!("this build has no EtherCAT support; rebuild with `--features igh`")
}
