use anyhow::{Context, Result, bail};
use vc_config::{Catalogue, ResolvedBus};
use vc_io::IoBackend;
use vc_sim::{Fault, FaultKind, SimBackend};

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
                let fault = Fault::on(signal, FaultKind::Force, Some(f64::from(*raw)));
                sim.set_fault(fault)
                    .with_context(|| format!("--sim-force: `{name}`"))?;
            }
            for (name, kind, value) in &args.sim_gas {
                let line = bus.signal(name).filter(|signal| {
                    let mut lines = bus.sim_chambers.iter().flat_map(|c| &c.gas);
                    args.loopback && lines.any(|g| g.flow == *signal)
                });
                let Some(signal) = line else {
                    bail!("--sim-gas: `{name}` is not the flow of a simulated gas line");
                };
                sim.set_fault(Fault::on(signal, *kind, Some(*value)))
                    .with_context(|| format!("--sim-gas: `{name}`"))?;
            }
            for (n, (name, kind, value)) in args.sim_instrument.iter().enumerate() {
                let Some(instrument) = bus.instruments().position(|i| i.name == *name) else {
                    bail!("--sim-instrument: there is no instrument `{name}` on this bus");
                };
                // The last one for an instrument counts, as the usage says.
                if args.sim_instrument[n + 1..].iter().any(|l| l.0 == *name) {
                    continue;
                }
                sim.set_fault(Fault::on_instrument(instrument, *kind, *value))
                    .with_context(|| format!("--sim-instrument: `{name}`"))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    const HEATER: &str = include_str!("../../../tools/bench/heater/bus.toml");

    /// Open `bus` on the simulator with `flags`: 5 s of cycles, then what
    /// `signal` reads, or why it does not open.
    fn reads(bus: &str, flags: &[&str], signal: &str) -> Result<i32, String> {
        let catalogue = Catalogue::builtin().unwrap();
        let bus = vc_config::resolve("bus.toml", bus, &catalogue).unwrap();
        let flags = flags.iter().map(|f| (*f).to_owned());
        let args = CommonArgs::parse(flags, &[], "usage").unwrap();
        let (mut backend, _) =
            open_backend(&args, &bus, &catalogue).map_err(|e| format!("{e:#}"))?;
        let mut image = vec![0; bus.signals.len()];
        for _ in 0..500 {
            backend.receive();
            backend.read_inputs(&mut image);
        }
        Ok(image[bus.signal(signal).unwrap()])
    }

    #[test]
    fn the_sim_flags_set_their_faults_or_say_why_not() {
        let demo = vc_config::DEMO_BUS;
        let force = |v: &str| reads(demo, &["--sim-force", v], "di.ch7");
        assert_eq!(force("di.ch7=1"), Ok(1));
        assert_eq!(
            force("di.ch7=2").unwrap_err(),
            "--sim-force: `di.ch7`: `force` must be 0 to 1"
        );
        assert!(force("do.ch1=1").unwrap_err().contains("not an input"));

        // 1,000 sccm for 5 s is 70 Torr more than atmosphere: 9 V and up.
        let gas = |v: &str| reads(demo, &["--sim-gas", v], "ai.ch1.value");
        let healthy = reads(demo, &[], "ai.ch1.value").unwrap();
        assert!(gas("ai_mfc.ar_flow:passing_sccm=1000").unwrap() > healthy);
        assert!(
            gas("ai.ch1.value:delivers_pct=5")
                .unwrap_err()
                .contains("not the flow of a simulated gas line")
        );
        assert_eq!(
            gas("ai_mfc.ar_flow:delivers_pct=2000").unwrap_err(),
            "--sim-gas: `ai_mfc.ar_flow`: `delivers_pct` must be 0 to 1000 %"
        );

        let e5cc = |flags: &[&str]| reads(HEATER, flags, "e5cc.pv");
        let flag = "--sim-instrument";
        assert!(e5cc(&[flag, "e5cd:silent"]).unwrap_err().contains("e5cd"));
        assert!(
            e5cc(&[flag, "e5cc:exception=300"])
                .unwrap_err()
                .contains("1 to 255")
        );
        // Only the last one for an instrument counts, so this is not read.
        assert!(e5cc(&[flag, "e5cc:exception=300", flag, "e5cc:silent"]).is_ok());
    }
}
