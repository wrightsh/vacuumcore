//! Command-line options both applications take.

use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};
use vc_config::SimFault;
use vc_sim::FaultKind;

pub const COMMON_USAGE: &str = "\
  --tool <name|folder>  the tool: a built-in tool by name (simulator only:
                        rie, evaporator, test-two-systems) or a tool
                        folder with a tool.toml (default: rie on the simulator, and
                        /etc/vacuumcore/tool on the real bus if it exists,
                        unless --config or --devices is given); the flags
                        below come first, file by file
  --config <file>       bus file (default: the built-in bench description)
  --devices <file>      device file: the devices on the bus
  --catalog <dir>       extra terminal catalogue files (*.toml); may repeat
  --behaviors <dir>     behavior files, one <owner>.json per system and
                        tool.json (default: /var/lib/vacuumcore/behaviors
                        on the real bus, else in your configuration directory)
  --recipes <dir>       recipe files, one <name>.json per recipe (default:
                        /var/lib/vacuumcore/recipes on the real bus, else in
                        your configuration directory)
  --run-screen <file>   the run screen (default: run.json beside the
                        behaviors directory)
  --access <file>       access levels (default: /etc/vacuumcore/access.toml
                        on the real bus if it exists, else built-in levels)
  --users <file>        password file (default: /var/lib/vacuumcore/users.toml
                        on the real bus, else in your configuration directory)
  --log-dir <dir>       command log directory (default: /var/log/vacuumcore
                        on the real bus, else in your data directory)
  --runs-dir <dir>      process data, one file per run (default:
                        /var/lib/vacuumcore/runs on the real bus, else in
                        your data directory)
  --where               print every file and folder this start would read
                        or write, where it came from, and its state, and
                        exit: no bus is opened
  --set-password <level>
                        set the password of operator, process, service,
                        engineer, or admin from the terminal, and exit
  --sim-window          simulator only: open the simulator window at the start,
                        which its button in the status bar does too
  --sim-list            print what the simulator models of this tool, and the
                        faults each part can have, and exit
  --backend sim         simulated I/O (default)
  --backend igh         EtherCAT through the IgH master (Linux, `igh` feature)
  --no-loopback         simulator only: ignore the bus file's sim links and
                        actuators
  --sim-fault <target>:<fault>[=<value>][@<seconds>]
                        simulator only: a fault of --sim-list, from the start
                        or that long after the first cycle, e.g.
                        ai.ch1.value:leak=5@40; may repeat
  --sim-force <signal>=<raw>
                        simulator only: hold an input at a raw value that its
                        type can carry, e.g. tc.ch3.error=1; may repeat
  --sim-gas <flow>:<fault>=<value>
                        simulator only: a gas line's fault, by its MFC
                        readback: delivers_pct (the share of the readback
                        that enters) or passing_sccm (gas that enters
                        whatever the MFC and valve do), e.g.
                        ai_mfc.ar_flow:delivers_pct=95; may repeat
  --sim-instrument <name>:<fault>
                        simulator only: a serial instrument's fault: silent,
                        bad_crc, input_error, exception=<code>, or
                        late_ms=<ms>, e.g. tc_chuck:silent; may repeat, the
                        last one for an instrument counts
  --rt                  run the cyclic thread real-time: SCHED_FIFO, pinned
                        to one CPU, memory locked (target machine only)
  --rt-cpu <n>          CPU for --rt (default 3, the isolated core)
  --rt-priority <n>     SCHED_FIFO priority for --rt, 1-99 (default 80)
  -h, --help            this text";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Sim,
    Igh,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommonArgs {
    /// `--tool`: a built-in tool's name or a tool folder (Goal 15).
    pub tool: Option<String>,
    pub config: Option<PathBuf>,
    pub devices: Option<PathBuf>,
    pub catalogs: Vec<PathBuf>,
    /// `--behaviors`: the directory of behavior files.
    pub behaviors: Option<PathBuf>,
    /// `--recipes`: the directory of recipe files (Goal 9).
    pub recipes: Option<PathBuf>,
    /// `--run-screen`: the run screen file (Goal 10).
    pub run_screen: Option<PathBuf>,
    /// `--access`: the access file.
    pub access: Option<PathBuf>,
    /// `--users`: the password file.
    pub users: Option<PathBuf>,
    /// `--log-dir`: the command log's directory.
    pub log_dir: Option<PathBuf>,
    /// `--runs-dir`: the process data's directory (Goal 12).
    pub runs_dir: Option<PathBuf>,
    /// `--where`: print the Files table and exit (Goal 15, D159).
    pub where_: bool,
    /// `--sim-list`: print what the simulator models, then exit.
    pub sim_list: bool,
    /// `--sim-window`: open the simulator window at the start (Goal 22).
    pub sim_window: bool,
    /// `--set-password`: the level whose password to set, then exit.
    pub set_password: Option<String>,
    pub backend: Backend,
    pub loopback: bool,
    /// `--sim-fault`: faults for the simulator, by name (Goal 18).
    pub sim_fault: Vec<SimFault>,
    /// (signal name, raw value) pairs for the simulator.
    pub sim_force: Vec<(String, i32)>,
    /// (MFC readback signal, fault, value) for the simulator (Goal 13).
    pub sim_gas: Vec<(String, FaultKind, f64)>,
    /// (instrument, fault, value) for the simulator (Goal 17).
    pub sim_instrument: Vec<(String, FaultKind, Option<f64>)>,
    pub rt: bool,
    pub rt_cpu: usize,
    pub rt_priority: u8,
    pub help: bool,
    /// The options only the calling application knows, as `(flag, value)`,
    /// in the order given.
    pub extra: Vec<(String, Option<String>)>,
}

impl CommonArgs {
    /// Parse `args`. `extras` lists the application's own options: each
    /// `(flag, takes_value)` is collected into [`CommonArgs::extra`].
    /// `usage` is appended to errors.
    pub fn parse(
        args: impl IntoIterator<Item = String>,
        extras: &[(&str, bool)],
        usage: &str,
    ) -> Result<Self> {
        let mut parsed = CommonArgs {
            tool: None,
            config: None,
            devices: None,
            catalogs: Vec::new(),
            behaviors: None,
            recipes: None,
            run_screen: None,
            access: None,
            users: None,
            log_dir: None,
            runs_dir: None,
            set_password: None,
            where_: false,
            sim_list: false,
            sim_window: false,
            backend: Backend::Sim,
            loopback: true,
            sim_fault: Vec::new(),
            sim_force: Vec::new(),
            sim_gas: Vec::new(),
            sim_instrument: Vec::new(),
            rt: false,
            rt_cpu: 3,
            rt_priority: vc_rt::RtConfig::TARGET_PRIORITY,
            help: false,
            extra: Vec::new(),
        };
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let mut value = || match args.next() {
                Some(v) => Ok(v),
                None => bail!("{arg} needs a value\n\n{usage}"),
            };
            match arg.as_str() {
                "--tool" => parsed.tool = Some(value()?),
                "--config" => parsed.config = Some(value()?.into()),
                "--devices" => parsed.devices = Some(value()?.into()),
                "--catalog" => parsed.catalogs.push(value()?.into()),
                "--behaviors" => parsed.behaviors = Some(value()?.into()),
                "--recipes" => parsed.recipes = Some(value()?.into()),
                "--run-screen" => parsed.run_screen = Some(value()?.into()),
                "--access" => parsed.access = Some(value()?.into()),
                "--users" => parsed.users = Some(value()?.into()),
                "--log-dir" => parsed.log_dir = Some(value()?.into()),
                "--runs-dir" => parsed.runs_dir = Some(value()?.into()),
                "--set-password" => parsed.set_password = Some(value()?),
                "--where" => parsed.where_ = true,
                "--sim-list" => parsed.sim_list = true,
                "--sim-window" => parsed.sim_window = true,
                "--backend" => {
                    parsed.backend = match value()?.as_str() {
                        "sim" => Backend::Sim,
                        "igh" => Backend::Igh,
                        other => bail!("unknown backend `{other}`\n\n{usage}"),
                    }
                }
                "--no-loopback" => parsed.loopback = false,
                "--sim-fault" => {
                    let fault = SimFault::parse(&value()?);
                    let fault = fault.map_err(|why| anyhow!("--sim-fault: {why}\n\n{usage}"))?;
                    parsed.sim_fault.push(fault);
                }
                "--sim-force" => {
                    let v = value()?;
                    let Some((signal, raw)) = v.split_once('=') else {
                        bail!("--sim-force expects <signal>=<raw>, got `{v}`\n\n{usage}");
                    };
                    let raw = raw.parse().with_context(|| {
                        format!("--sim-force {v}: `{raw}` is not a whole number")
                    })?;
                    parsed.sim_force.push((signal.to_owned(), raw));
                }
                "--sim-gas" => {
                    let v = value()?;
                    let Some((signal, fault)) = v.split_once(':') else {
                        bail!("--sim-gas expects <flow>:<fault>=<value>, got `{v}`\n\n{usage}");
                    };
                    let Some((key, number)) = fault.split_once('=') else {
                        bail!("--sim-gas expects <flow>:<fault>=<value>, got `{v}`\n\n{usage}");
                    };
                    let number: f64 = number
                        .parse()
                        .ok()
                        .filter(|n: &f64| n.is_finite() && *n >= 0.0)
                        .with_context(|| {
                            format!("--sim-gas {v}: `{number}` is not a number of 0 or more")
                        })?;
                    let fault = match key {
                        "delivers_pct" => FaultKind::DeliversPct,
                        "passing_sccm" => FaultKind::PassingSccm,
                        other => bail!(
                            "--sim-gas {v}: `{other}` is not a fault; \
                             delivers_pct or passing_sccm\n\n{usage}"
                        ),
                    };
                    parsed.sim_gas.push((signal.to_owned(), fault, number));
                }
                "--sim-instrument" => {
                    let v = value()?;
                    let Some((name, fault)) = v.split_once(':') else {
                        bail!("--sim-instrument expects <name>:<fault>, got `{v}`\n\n{usage}");
                    };
                    let (fault, number) = match fault.split_once('=') {
                        Some((fault, number)) => (fault, Some(number)),
                        None => (fault, None),
                    };
                    let wrong = || format!("--sim-instrument {v}: not a fault\n\n{usage}");
                    let (kind, number) = match (fault, number) {
                        ("silent", None) => (FaultKind::Silent, None),
                        ("bad_crc", None) => (FaultKind::BadCrc, None),
                        ("input_error", None) => (FaultKind::InputError, None),
                        ("exception", Some(n)) => (FaultKind::Exception, Some(n)),
                        ("late_ms", Some(n)) => (FaultKind::LateMs, Some(n)),
                        _ => bail!(wrong()),
                    };
                    let number = number.map(|n| n.parse().with_context(wrong)).transpose()?;
                    parsed.sim_instrument.push((name.to_owned(), kind, number));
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
                "-h" | "--help" => parsed.help = true,
                other => match extras.iter().find(|(flag, _)| *flag == other) {
                    Some((flag, true)) => parsed.extra.push(((*flag).to_owned(), Some(value()?))),
                    Some((flag, false)) => parsed.extra.push(((*flag).to_owned(), None)),
                    None => bail!("unknown option `{other}`\n\n{usage}"),
                },
            }
        }
        if parsed.sim_window && parsed.backend == Backend::Igh {
            bail!("--sim-window: there is no simulator with --backend igh\n\n{usage}");
        }
        Ok(parsed)
    }

    /// The value of the application's own option `flag`, if it was given
    /// (the last time, when repeated).
    pub fn extra(&self, flag: &str) -> Option<&Option<String>> {
        self.extra
            .iter()
            .rev()
            .find(|(f, _)| f == flag)
            .map(|(_, v)| v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTRAS: &[(&str, bool)] = &[("--scan", false), ("--theme", true)];

    fn parse(args: &[&str]) -> Result<CommonArgs> {
        CommonArgs::parse(args.iter().map(|s| s.to_string()), EXTRAS, "usage")
    }

    #[test]
    fn defaults_to_the_built_in_bench_on_the_simulator() {
        let a = parse(&[]).unwrap();
        assert_eq!((a.backend, a.loopback, a.help), (Backend::Sim, true, false));
        assert_eq!((a.config, a.devices), (None, None));
        assert!(a.catalogs.is_empty() && a.sim_force.is_empty() && a.extra.is_empty());
        assert_eq!((a.rt, a.rt_cpu, a.rt_priority), (false, 3, 80));
    }

    #[test]
    fn faults_of_simulated_instruments() {
        let a = parse(&[
            "--sim-instrument",
            "tc_chuck:silent",
            "--sim-instrument",
            "tc_lid:exception=4",
        ])
        .unwrap();
        let expected = [
            ("tc_chuck", FaultKind::Silent, None),
            ("tc_lid", FaultKind::Exception, Some(4.0)),
        ];
        assert_eq!(
            a.sim_instrument,
            expected.map(|(n, f, v)| (n.to_owned(), f, v))
        );
    }

    #[test]
    fn options() {
        let a = parse(&[
            "--tool",
            "rie",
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
            "--behaviors",
            "trees",
            "--recipes",
            "etches",
            "--run-screen",
            "screen.json",
            "--runs-dir",
            "process",
            "--sim-force",
            "tc.ch3.error=1",
            "--sim-force",
            "x=-5",
            "--sim-gas",
            "ai_mfc.ar_flow:delivers_pct=95",
            "--sim-gas",
            "ai_mfc.o2_flow:passing_sccm=0.5",
        ])
        .unwrap();
        assert_eq!((a.backend, a.loopback), (Backend::Igh, false));
        assert_eq!(a.tool.as_deref(), Some("rie"));
        assert_eq!(a.config, Some("my.toml".into()));
        assert_eq!(a.devices, Some("d.toml".into()));
        assert_eq!(a.catalogs, [PathBuf::from("a"), PathBuf::from("b")]);
        assert_eq!(a.behaviors, Some("trees".into()));
        assert_eq!(a.runs_dir, Some("process".into()));
        assert_eq!(a.recipes, Some("etches".into()));
        assert_eq!(a.run_screen, Some("screen.json".into()));
        assert_eq!(
            a.sim_force,
            [("tc.ch3.error".to_owned(), 1), ("x".to_owned(), -5)]
        );
        assert_eq!(
            a.sim_gas,
            [
                ("ai_mfc.ar_flow".to_owned(), FaultKind::DeliversPct, 95.0),
                ("ai_mfc.o2_flow".to_owned(), FaultKind::PassingSccm, 0.5)
            ]
        );
        assert!(parse(&["--help"]).unwrap().help);
        assert!(parse(&["--where"]).unwrap().where_);
        assert!(parse(&["--sim-list"]).unwrap().sim_list);
        assert!(parse(&["--sim-window"]).unwrap().sim_window);
        for args in [
            ["--sim-window", "--backend", "igh"],
            ["--backend", "igh", "--sim-window"],
        ] {
            let e = parse(&args).unwrap_err().to_string();
            assert!(e.starts_with("--sim-window: there is no simulator"), "{e}");
        }
        let a = parse(&["--rt", "--rt-cpu", "2", "--rt-priority", "60"]).unwrap();
        assert_eq!((a.rt, a.rt_cpu, a.rt_priority), (true, 2, 60));
    }

    #[test]
    fn the_applications_own_options_are_collected() {
        let a = parse(&["--scan", "--theme", "dark", "--theme", "light"]).unwrap();
        assert_eq!(a.extra("--scan"), Some(&None));
        assert_eq!(a.extra("--theme"), Some(&Some("light".to_owned())));
        assert_eq!(a.extra("--other"), None);
        assert!(parse(&["--theme"]).is_err());
        let plain = CommonArgs::parse(["--scan".to_owned()], &[], "usage");
        assert!(plain.is_err(), "an option the application does not take");
    }

    #[test]
    fn rejects_bad_input() {
        for bad in [
            &["--backend"][..],
            &["--backend", "usb"],
            &["--tool"],
            &["--config"],
            &["--devices"],
            &["--behaviors"],
            &["--recipes"],
            &["--run-screen"],
            &["--sim-force", "nope"],
            &["--sim-fault", "nope"],
            &["--sim-fault", "a:leak=x"],
            &["--sim-force", "a=b"],
            &["--sim-gas", "ai_mfc.ar_flow"],
            &["--sim-instrument", "tc_chuck"],
            &["--sim-instrument", "tc_chuck:asleep"],
            &["--sim-instrument", "tc_chuck:late_ms"],
            &["--sim-gas", "ai_mfc.ar_flow:delivers_pct"],
            &["--sim-gas", "ai_mfc.ar_flow:delivers_pct=x"],
            &["--sim-gas", "ai_mfc.ar_flow:delivers_pct=-1"],
            &["--sim-gas", "ai_mfc.ar_flow:leaks=1"],
            &["--rt-cpu", "x"],
            &["--rt-priority", "0"],
            &["--rt-priority", "100"],
            &["--fast"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
