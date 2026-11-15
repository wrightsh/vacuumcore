//! Command-line options.

use anyhow::{Result, bail};

pub const USAGE: &str = "\
usage: vc-bench [--backend sim|igh] [--no-loopback]

  --backend sim   simulated I/O (default)
  --backend igh   EtherCAT through the IgH master (Linux, `igh` feature)
  --no-loopback   simulator only: inputs do not follow outputs";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Sim,
    Igh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Args {
    pub backend: Backend,
    pub loopback: bool,
    pub help: bool,
}

impl Args {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut parsed = Args {
            backend: Backend::Sim,
            loopback: true,
            help: false,
        };
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--backend" => {
                    parsed.backend = match args.next().as_deref() {
                        Some("sim") => Backend::Sim,
                        Some("igh") => Backend::Igh,
                        Some(other) => bail!("unknown backend `{other}`\n\n{USAGE}"),
                        None => bail!("--backend needs a value\n\n{USAGE}"),
                    }
                }
                "--no-loopback" => parsed.loopback = false,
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
    fn defaults_to_sim_with_loopback() {
        let a = parse(&[]).unwrap();
        assert_eq!((a.backend, a.loopback, a.help), (Backend::Sim, true, false));
    }

    #[test]
    fn options() {
        let a = parse(&["--backend", "igh", "--no-loopback"]).unwrap();
        assert_eq!((a.backend, a.loopback), (Backend::Igh, false));
        assert!(parse(&["--help"]).unwrap().help);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse(&["--backend"]).is_err());
        assert!(parse(&["--backend", "usb"]).is_err());
        assert!(parse(&["--fast"]).is_err());
    }
}
