use anyhow::{Context, Result};
use vc_config::{Catalogue, ResolvedBus, ResolvedDevices};

use crate::{CommonArgs, Location, Locations, Place, Source};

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
pub fn load_tool(locations: &Locations) -> Result<Tool> {
    let mut catalogue = Catalogue::builtin()?;
    for dir in &locations.catalogs {
        catalogue.add_dir(dir)?;
    }
    let (bus_name, bus_text) = read(locations, &locations.bus, "bus")?;
    let bus = vc_config::resolve(&bus_name, &bus_text, &catalogue)?;
    for warning in &bus.warnings {
        eprintln!("warning: {bus_name}: {warning}");
    }
    let devices = match &locations.devices.place {
        Place::Nothing => ResolvedDevices::default(),
        _ => {
            let (name, text) = read(locations, &locations.devices, "devices")?;
            vc_config::resolve_devices(&name, &text, &bus)?
        }
    };
    // What the window and the status bar call the tool: its title, or
    // the bus file's path, as in 0.13.
    let name = match (&locations.tool, &locations.bus.place) {
        (Some(tool), _) => tool.folder.def.title.clone(),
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

/// A location's name for messages, and its text. A file the tool
/// folder names that cannot be read names `tool.toml` and its `key`.
fn read(locations: &Locations, location: &Location, key: &str) -> Result<(String, String)> {
    match &location.place {
        Place::Path(path) => {
            let text = std::fs::read_to_string(path).with_context(|| {
                match (&locations.tool, location.from) {
                    (Some(tool), Source::ToolFolder) => format!(
                        "reading {}, the {key} file of tool `{}` ({}: `{key}`)",
                        path.display(),
                        tool.folder.def.name,
                        tool.folder.path(vc_config::TOOL_FILE).display()
                    ),
                    _ => format!("reading {}", path.display()),
                }
            })?;
            Ok((path.display().to_string(), text))
        }
        Place::BuiltIn { name, text } => Ok((name.clone(), (*text).to_owned())),
        Place::Nothing => anyhow::bail!("no file"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::{Homes, Start, choose_tool};

    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let path = entry.unwrap().path();
            let dest = to.join(path.file_name().unwrap());
            if path.is_dir() {
                copy_dir(&path, &dest);
            } else {
                std::fs::copy(&path, &dest).unwrap();
            }
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vc-load-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn load(dir: &Path) -> Result<Tool> {
        let args = CommonArgs::parse(
            ["--tool".to_owned(), dir.display().to_string()],
            &[],
            "usage",
        )?;
        let chosen = choose_tool(&args, true)?;
        let start = Start {
            tool: chosen.as_ref(),
            ..Start::default()
        };
        let homes = Homes {
            config: Some(dir.join("config")),
            data: Some(dir.join("data")),
            target_access: false,
        };
        load_tool(&Locations::resolve(&args, &start, &homes)?)
    }

    #[test]
    fn a_copied_tool_folder_runs_from_disk() {
        let dir = temp("copy");
        copy_dir(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/rie"),
            &dir,
        );
        let tool = load(&dir).unwrap();
        assert_eq!(tool.name, "RIE (demo)");
        assert_eq!(tool.devices.systems[0].title, "Chamber");
        // A change to its device file is there at the next start.
        let devices = dir.join("devices.toml");
        let text = std::fs::read_to_string(&devices).unwrap();
        std::fs::write(
            &devices,
            text.replacen("title = \"Chamber\"", "title = \"Main chamber\"", 1),
        )
        .unwrap();
        let tool = load(&dir).unwrap();
        assert_eq!(tool.devices.systems[0].title, "Main chamber");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_bus_file_names_the_tool_file_and_the_key() {
        let dir = temp("nobus");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("tool.toml"),
            "format = 1\nname = \"nobus\"\ntitle = \"No bus\"\nbus = \"gone.toml\"\n",
        )
        .unwrap();
        let e = format!("{:#}", load(&dir).err().unwrap());
        assert!(
            e.contains("gone.toml") && e.contains("tool.toml: `bus`"),
            "{e}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
