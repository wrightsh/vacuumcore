//! Command-line options.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};

pub const USAGE: &str = "\
usage: vc-bench [options]

  --config <file>       bus file (default: the built-in bench description)
  --devices <file>      device file: the devices on the bus (default: none)
  --catalog <dir>       extra terminal catalogue files (*.toml); may repeat
  --backend sim         simulated I/O (default)
  --backend igh         EtherCAT through the IgH master (Linux, `igh` feature)
  --scan                print a bus file for the EtherCAT bus as found, and
                        exit (Linux, `igh` feature)
  --no-loopback         simulator only: ignore the bus file's sim links and
                        actuators
  --sim-force <signal>=<raw>
                        simulator only: hold an input at a raw value, e.g.
                        tc.ch3.error=1; may repeat
  --rt                  run the cyclic thread real-time: SCHED_FIFO, pinned
                        to one CPU, memory locked (target machine only)
  --rt-cpu <n>          CPU for --rt (default 3, the isolated core)
  --rt-priority <n>     SCHED_FIFO priority for --rt, 1-99 (default 80)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Sim,
    Igh,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Args {
    pub config: Option<PathBuf>,
    pub devices: Option<PathBuf>,
    pub catalogs: Vec<PathBuf>,
    pub backend: Backend,
    pub loopback: bool,
    /// (signal name, raw value) pairs for the simulator.
    pub sim_force: Vec<(String, i32)>,
    pub rt: bool,
    pub rt_cpu: usize,
    pub rt_priority: u8,
    pub scan: bool,
    pub help: bool,
}

impl Args {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut parsed = Args {
            config: None,
            devices: None,
            catalogs: Vec::new(),
            backend: Backend::Sim,
            loopback: true,
            sim_force: Vec::new(),
            rt: false,
            rt_cpu: 3,
            rt_priority: vc_rt::RtConfig::TARGET_PRIORITY,
            scan: false,
            help: false,
        };
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let mut value = || match args.next() {
                Some(v) => Ok(v),
                None => bail!("{arg} needs a value\n\n{USAGE}"),
            };
            match arg.as_str() {
                "--config" => parsed.config = Some(value()?.into()),
                "--devices" => parsed.devices = Some(value()?.into()),
                "--catalog" => parsed.catalogs.push(value()?.into()),
                "--backend" => {
                    parsed.backend = match value()?.as_str() {
                        "sim" => Backend::Sim,
                        "igh" => Backend::Igh,
                        other => bail!("unknown backend `{other}`\n\n{USAGE}"),
                    }
                }
                "--no-loopback" => parsed.loopback = false,
                "--sim-force" => {
                    let v = value()?;
                    let Some((signal, raw)) = v.split_once('=') else {
                        bail!("--sim-force expects <signal>=<raw>, got `{v}`\n\n{USAGE}");
                    };
                    let raw = raw.parse().with_context(|| {
                        format!("--sim-force {v}: `{raw}` is not a whole number")
                    })?;
                    parsed.sim_force.push((signal.to_owned(), raw));
                }
                "--rt" => parsed.rt = true,
                "--rt-cpu" => {
                    let v = value()?;
                    parsed.rt_cpu = v
                        .parse()
                        .with_context(|| format!("--rt-cpu: `{v}` is not a CPU number"))?;
                }
                "--rt-priority" => {
                    let v = value()?;
                    parsed.rt_priority = match v.parse() {
                        Ok(p @ 1..=99) => p,
                        _ => bail!("--rt-priority: `{v}` is not a priority from 1 to 99"),
                    };
                }
                "--scan" => parsed.scan = true,
                "-h" | "--help" => parsed.help = true,
                other => bail!("unknown option `{other}`\n\n{USAGE}"),
            }
        }
        Ok(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args> {
        Args::parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn defaults_to_the_built_in_bench_on_the_simulator() {
        let a = parse(&[]).unwrap();
        assert_eq!((a.backend, a.loopback, a.help), (Backend::Sim, true, false));
        assert_eq!((a.config, a.devices), (None, None));
        assert!(a.catalogs.is_empty() && a.sim_force.is_empty());
        assert_eq!((a.rt, a.rt_cpu, a.rt_priority), (false, 3, 80));
        assert!(!a.scan);
    }

    #[test]
    fn options() {
        let a = parse(&[
            "--backend",
            "igh",
            "--no-loopback",
            "--config",
            "my.toml",
            "--devices",
            "d.toml",
            "--catalog",
            "a",
            "--catalog",
            "b",
            "--sim-force",
            "tc.ch3.error=1",
            "--sim-force",
            "x=-5",
        ])
        .unwrap();
        assert_eq!((a.backend, a.loopback), (Backend::Igh, false));
        assert_eq!(a.config, Some("my.toml".into()));
        assert_eq!(a.devices, Some("d.toml".into()));
        assert_eq!(a.catalogs, [PathBuf::from("a"), PathBuf::from("b")]);
        assert_eq!(
            a.sim_force,
            [("tc.ch3.error".to_owned(), 1), ("x".to_owned(), -5)]
        );
        assert!(parse(&["--help"]).unwrap().help);
        assert!(parse(&["--scan"]).unwrap().scan);
        let a = parse(&["--rt", "--rt-cpu", "2", "--rt-priority", "60"]).unwrap();
        assert_eq!((a.rt, a.rt_cpu, a.rt_priority), (true, 2, 60));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(&["--backend"]).is_err());
        assert!(parse(&["--backend", "usb"]).is_err());
        assert!(parse(&["--config"]).is_err());
        assert!(parse(&["--devices"]).is_err());
        assert!(parse(&["--sim-force", "nope"]).is_err());
        assert!(parse(&["--sim-force", "a=b"]).is_err());
        assert!(parse(&["--rt-cpu", "x"]).is_err());
        assert!(parse(&["--rt-priority", "0"]).is_err());
        assert!(parse(&["--rt-priority", "100"]).is_err());
        assert!(parse(&["--fast"]).is_err());
    }
}
