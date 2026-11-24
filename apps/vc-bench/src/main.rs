//! VacuumCore bench and diagnostic panel.
//!
//! Hosts the cyclic task in-process and talks to it only through the
//! `vc-api` command queue and snapshot (decision D2). The bus comes from a
//! bus file and the terminal catalogue; the panel is generated from it.

#![forbid(unsafe_code)]

mod app;
mod args;
mod devices;

use anyhow::{Context, Result, anyhow, bail};
use std::time::Duration;
use vc_api::local;
use vc_config::{BENCH_CONFIG, Catalogue, ResolvedBus, ResolvedDevices};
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

    let catalogue = load_catalogue(&args)?;
    if args.scan {
        print!("{}", scan(&catalogue)?);
        return Ok(());
    }
    let bus = load_bus(&args, &catalogue)?;
    let devices = load_devices(&args, &bus)?;
    let (backend, backend_label) = open_backend(&args, &bus, &catalogue)?;
    let mut config = RunnerConfig::for_bus(&bus);
    if args.rt {
        config.rt = RtConfig {
            priority: Some(args.rt_priority),
            ..RtConfig::target(args.rt_cpu)
        };
    }
    let cycle_rate_hz = 1.0 / config.period.as_secs_f64();
    let (client, core) = local::link(
        vc_io::describe_with_devices(&bus, &devices),
        COMMAND_CAPACITY,
    );
    let runner = vc_rt::spawn_with_devices(backend, &bus, &devices, core, config)
        .context("starting the cyclic thread")?;
    exit_on_signal(runner.stopper())?;
    for warning in &runner.rt_status().warnings {
        eprintln!("warning: {warning}");
    }
    let backend_label = format!("{backend_label}, {}", runner.rt_status());
    let app = BenchApp::new(client, Some(runner), backend_label, cycle_rate_hz);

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

/// The built-in catalogue plus every `--catalog` directory.
fn load_catalogue(args: &Args) -> Result<Catalogue> {
    let mut catalogue = Catalogue::builtin()?;
    for dir in &args.catalogs {
        catalogue.add_dir(dir)?;
    }
    Ok(catalogue)
}

/// The bus file resolved against the catalogue.
fn load_bus(args: &Args, catalogue: &Catalogue) -> Result<ResolvedBus> {
    let bus = match &args.config {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading {}", path.display()))?;
            vc_config::resolve(&path.display().to_string(), &text, catalogue)?
        }
        None => vc_config::resolve("configs/bench.toml (built in)", BENCH_CONFIG, catalogue)?,
    };
    Ok(bus)
}

/// The device file resolved against the bus; no devices without one.
fn load_devices(args: &Args, bus: &ResolvedBus) -> Result<ResolvedDevices> {
    match &args.devices {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading {}", path.display()))?;
            Ok(vc_config::resolve_devices(
                &path.display().to_string(),
                &text,
                bus,
            )?)
        }
        None => Ok(ResolvedDevices::default()),
    }
}

fn open_backend(
    args: &Args,
    bus: &ResolvedBus,
    catalogue: &Catalogue,
) -> Result<(Box<dyn IoBackend + Send>, String)> {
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
        Backend::Igh => open_igh(bus, catalogue),
    }
}

#[cfg(feature = "igh")]
fn open_igh(
    bus: &ResolvedBus,
    catalogue: &Catalogue,
) -> Result<(Box<dyn IoBackend + Send>, String)> {
    let igh =
        vc_ethercat::IghBackend::open(0, bus, catalogue).context("opening the EtherCAT bus")?;
    println!("EtherCAT: {} slaves match the bus file", bus.slaves.len());
    Ok((Box::new(igh), "EtherCAT".to_owned()))
}

#[cfg(not(feature = "igh"))]
fn open_igh(
    _bus: &ResolvedBus,
    _catalogue: &Catalogue,
) -> Result<(Box<dyn IoBackend + Send>, String)> {
    bail!("this build has no EtherCAT support; rebuild with `--features igh`")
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
    bail!("--scan needs EtherCAT support; rebuild with `--features igh`")
}
