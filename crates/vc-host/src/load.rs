use anyhow::{Context, Result};
use vc_config::{Catalogue, ResolvedBus, ResolvedDevices};

use crate::{CommonArgs, Location, Locations, Place};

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

/// Load the bus file and the device file where [`Locations`] has them:
/// files named by flags, or texts compiled in.
pub fn load_tool(args: &CommonArgs, locations: &Locations) -> Result<Tool> {
    let catalogue = load_catalogue(args)?;
    let (bus_name, bus_text) = read(&locations.bus)?;
    let bus = vc_config::resolve(&bus_name, &bus_text, &catalogue)?;
    let devices = match &locations.devices.place {
        Place::Nothing => ResolvedDevices::default(),
        _ => {
            let (name, text) = read(&locations.devices)?;
            vc_config::resolve_devices(&name, &text, &bus)?
        }
    };
    // What the status bar calls the tool: a built-in tool's name, or the
    // bus file's path, as in 0.13.
    let name = match (locations.built_in, &locations.bus.place) {
        (Some(tool), _) => tool.to_owned(),
        (None, Place::Path(path)) => path.display().to_string(),
        (None, _) => "bench".to_owned(),
    };
    Ok(Tool {
        catalogue,
        bus,
        devices,
        name,
    })
}

/// A location's name for messages, and its text.
fn read(location: &Location) -> Result<(String, String)> {
    match &location.place {
        Place::Path(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading {}", path.display()))?;
            Ok((path.display().to_string(), text))
        }
        Place::BuiltIn { name, text } => Ok((name.clone(), (*text).to_owned())),
        Place::Nothing => anyhow::bail!("no file"),
    }
}
