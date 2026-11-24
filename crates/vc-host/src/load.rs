use anyhow::{Context, Result};
use vc_config::{Catalogue, ResolvedBus, ResolvedDevices};

use crate::CommonArgs;

/// The built-in catalogue plus every `--catalog` directory.
pub fn load_catalogue(args: &CommonArgs) -> Result<Catalogue> {
    let mut catalogue = Catalogue::builtin()?;
    for dir in &args.catalogs {
        catalogue.add_dir(dir)?;
    }
    Ok(catalogue)
}

/// Everything the configuration files describe.
pub struct Tool {
    pub catalogue: Catalogue,
    pub bus: ResolvedBus,
    pub devices: ResolvedDevices,
    /// What the files are called, for the status bar and messages.
    pub name: String,
}

/// Load the bus file and the device file named by `args`. With no
/// `--config` the built-in bench description is used; with no `--devices`
/// the device file `default_devices` (a name and its text), or none.
pub fn load_tool(args: &CommonArgs, default_devices: Option<(&str, &str)>) -> Result<Tool> {
    let catalogue = load_catalogue(args)?;
    let (bus, bus_name) = match &args.config {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading {}", path.display()))?;
            let name = path.display().to_string();
            (vc_config::resolve(&name, &text, &catalogue)?, name)
        }
        None => (
            vc_config::resolve(
                "configs/bench.toml (built in)",
                vc_config::BENCH_CONFIG,
                &catalogue,
            )?,
            "bench".to_owned(),
        ),
    };
    let devices = match (&args.devices, default_devices) {
        (Some(path), _) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading {}", path.display()))?;
            vc_config::resolve_devices(&path.display().to_string(), &text, &bus)?
        }
        (None, Some((name, text))) if args.config.is_none() => {
            vc_config::resolve_devices(name, text, &bus)?
        }
        (None, _) => ResolvedDevices::default(),
    };
    Ok(Tool {
        catalogue,
        bus,
        devices,
        name: bus_name,
    })
}
