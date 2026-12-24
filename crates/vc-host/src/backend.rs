use anyhow::{Result, bail};
use vc_config::{Catalogue, ResolvedBus};
use vc_io::IoBackend;
use vc_sim::SimBackend;

use crate::{Backend, CommonArgs};

/// The backend the arguments ask for, and a label for the status bar.
pub fn open_backend(
    args: &CommonArgs,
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
                if bus.signals[signal].instrument.is_some() || bus.port_of(signal).is_some() {
                    bail!("--sim-force: `{name}` comes from a serial port; use --sim-instrument");
                }
                sim.force_input(signal, Some(*raw));
            }
            for (name, fault) in &args.sim_gas {
                let found = bus
                    .signal(name)
                    .is_some_and(|signal| sim.set_gas_fault(signal, *fault));
                if !found {
                    bail!("--sim-gas: `{name}` is not the flow of a simulated gas line");
                }
            }
            for (name, fault) in &args.sim_instrument {
                let found = bus.instruments().position(|i| i.name == *name);
                if !found.is_some_and(|n| sim.set_instrument_fault(n, *fault)) {
                    bail!("--sim-instrument: there is no instrument `{name}` on this bus");
                }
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
    use anyhow::Context;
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
