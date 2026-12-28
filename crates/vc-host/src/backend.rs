use anyhow::{Context, Result, bail};
use vc_config::{Catalogue, ResolvedBus};
use vc_io::{IoBackend, Pace, PaceHandle};
use vc_sim::{Fault, FaultKind, SimHandle, TimedFault};

use crate::{Backend, CommonArgs};

/// What [`open_backend`] opens.
pub struct Opened {
    pub backend: Box<dyn IoBackend + Send>,
    /// For the status bar.
    pub label: String,
    /// The way into the simulator, when that is the backend. On the real bus
    /// there is none, so no fault can be set there.
    pub sim: Option<SimHandle>,
    /// For the cyclic loop, and for a person: with the simulator only, so the
    /// real bus cannot be paused (D220).
    pub pace: Option<(PaceHandle, Pace)>,
    /// The simulator's faults that are in force from the first cycle, whichever
    /// flag or file they came from.
    pub faults_at_start: Vec<Fault>,
    /// The simulator's faults that have a time, in the order they were given:
    /// none is in a snapshot until it comes due.
    pub faults_to_come: Vec<TimedFault>,
}

/// The backend the arguments ask for.
pub fn open_backend(args: &CommonArgs, bus: &ResolvedBus, catalogue: &Catalogue) -> Result<Opened> {
    match args.backend {
        Backend::Sim => {
            let (handle, mut sim) = vc_sim::link(bus, args.loopback);
            // The bus file's, but not without what it models; then the
            // command line's, which can give one of them another value.
            let mut faults = if args.loopback {
                bus.sim_faults.clone()
            } else {
                vec![]
            };
            faults.extend(args.sim_fault.iter().cloned());
            let faults_to_come = sim
                .set_named(bus, &faults)
                .context("--sim-fault, or [[sim.fault]] in the bus file")?;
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
            let mut plant = handle.description().snapshot();
            sim.plant(&mut plant);
            let label = if args.loopback {
                "sim (loopback)"
            } else {
                "sim"
            };
            Ok(Opened {
                backend: Box::new(sim),
                label: label.to_owned(),
                sim: Some(handle),
                pace: Some(vc_io::pace()),
                faults_at_start: plant.faults.iter().flatten().map(|f| f.fault).collect(),
                faults_to_come,
            })
        }
        Backend::Igh => {
            let (backend, label) = open_igh(bus, catalogue)?;
            Ok(Opened {
                backend,
                label,
                sim: None,
                pace: None,
                faults_at_start: Vec::new(),
                faults_to_come: Vec::new(),
            })
        }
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
        let opened = open_backend(&args, &bus, &catalogue).map_err(|e| format!("{e:#}"))?;
        let mut backend = opened.backend;
        let mut image = vec![0; bus.signals.len()];
        for _ in 0..500 {
            backend.receive();
            backend.read_inputs(&mut image);
        }
        // A flag's fault is in force from the first cycle, and in the
        // handle's snapshot.
        let mut sim = opened.sim.unwrap();
        let faults = sim.plant().faults.iter().flatten();
        if args.sim_fault.is_empty() && bus.sim_faults.is_empty() {
            assert!(faults.clone().all(|f| f.since == 0));
            assert_eq!(
                faults.count(),
                usize::from(!args.sim_force.is_empty())
                    + args.sim_gas.len()
                    + usize::from(!args.sim_instrument.is_empty())
            );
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

    #[test]
    fn faults_come_from_the_flag_and_from_the_bus_file() {
        let demo = vc_config::DEMO_BUS;
        let gauge = |bus: &str, flags: &[&str]| reads(bus, flags, "ai.ch1.value");
        let healthy = gauge(demo, &[]).unwrap();
        let flag = |v: &str| gauge(demo, &["--sim-fault", v]);
        assert_eq!(flag("ai.ch1.value:dead"), Ok(0));
        // 5 s are run: this one's time comes, and that one's does not.
        assert_eq!(flag("ai.ch1.value:dead@4"), Ok(0));
        assert_eq!(flag("ai.ch1.value:dead@6"), Ok(healthy));
        let bus = vc_config::resolve("bus.toml", demo, &Catalogue::builtin().unwrap()).unwrap();
        let flags = [
            "--sim-fault",
            "ai.ch1.value:dead@6",
            "--sim-fault",
            "bus:lost",
        ];
        let args = CommonArgs::parse(flags.map(str::to_owned), &[], "usage").unwrap();
        let opened = open_backend(&args, &bus, &Catalogue::builtin().unwrap()).unwrap();
        let gauge_dead = Fault::on(bus.signal("ai.ch1.value").unwrap(), FaultKind::Dead, None);
        let lost = Fault {
            target: vc_sim::Target::Bus,
            kind: FaultKind::Lost,
            value: None,
        };
        assert_eq!(opened.faults_at_start, [lost]);
        assert_eq!(
            opened.faults_to_come,
            [TimedFault {
                after_ms: 6000,
                fault: gauge_dead
            }]
        );
        let why = flag("ai.ch1.value:asleep").unwrap_err();
        assert!(why.starts_with("--sim-fault, or [[sim.fault]] in the bus file: "));
        assert!(why.contains("has no fault `asleep`; it has "), "{why}");

        let with = |fault: &str| format!("{demo}\n[[sim.fault]]\n{fault}");
        let force = with("target = \"ai.ch1.value\"\nfault = \"force\"\nvalue = 100\n");
        assert_eq!(gauge(&force, &[]), Ok(100));
        // The command line comes after the file.
        assert_eq!(
            gauge(&force, &["--sim-fault", "ai.ch1.value:force=7"]),
            Ok(7)
        );
        assert_eq!(gauge(&force, &["--sim-force", "ai.ch1.value=8"]), Ok(8));
        // With nothing modelled the file's are left out.
        assert_eq!(gauge(&force, &["--no-loopback"]), Ok(0));
        let wrong = with("target = \"v_rough\"\nfault = \"stuck\"\n");
        assert!(
            gauge(&wrong, &[])
                .unwrap_err()
                .contains("`v_rough` is nothing")
        );
    }
}
