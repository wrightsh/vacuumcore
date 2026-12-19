//! What the application remembers between runs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use vc_panel::PressureDisplay;

/// The per-user configuration directory for VacuumCore.
pub fn config_dir() -> Option<PathBuf> {
    vc_host::config_dir()
}

/// The settings file in the configuration directory.
pub fn default_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("operator.json"))
}

/// Where the application keeps its files. `None`: it does not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Storage {
    pub settings: Option<PathBuf>,
    pub themes: Option<PathBuf>,
}

impl Storage {
    /// The rows of the Files table that are this application's own: its
    /// themes and this file (D159).
    pub fn rows(&self) -> Vec<vc_host::Row> {
        vec![
            vc_host::Row::own("Themes", self.themes.clone(), vc_host::Kind::Folder, false),
            vc_host::Row::own(
                "This screen's own settings",
                self.settings.clone(),
                vc_host::Kind::File,
                true,
            ),
        ]
    }

    /// The per-user locations.
    pub fn per_user() -> Self {
        Storage {
            settings: default_path(),
            themes: config_dir().map(|d| d.join("themes")),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// The id of the theme last chosen.
    pub theme: Option<String>,
    /// How pressures are shown.
    pub pressure: PressureDisplay,
    /// What an MFC's icon on the canvas shows.
    pub mfc_reading: MfcReading,
    /// The Manual canvas draws icons and readings without device names.
    pub hide_device_names: bool,
    /// Where the recipe files are (Goal 9) for a start with no tool, as
    /// in 0.13; `None` for the default. `--recipes` comes first.
    pub recipes_dir: Option<PathBuf>,
    /// The recipe folder chosen for each tool, by its name (Goal 15,
    /// D158). The 0.13 `recipes_dir` applies to no tool.
    pub tool_recipes: BTreeMap<String, PathBuf>,
}

/// What an MFC's icon on the canvas shows. The tray always shows both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MfcReading {
    #[default]
    FlowAndSetpoint,
    FlowOnly,
}

impl MfcReading {
    pub const ALL: [MfcReading; 2] = [MfcReading::FlowAndSetpoint, MfcReading::FlowOnly];

    pub fn label(self) -> &'static str {
        match self {
            MfcReading::FlowAndSetpoint => "Flow and setpoint",
            MfcReading::FlowOnly => "Flow only",
        }
    }

    fn key(self) -> &'static str {
        match self {
            MfcReading::FlowAndSetpoint => "flow-setpoint",
            MfcReading::FlowOnly => "flow",
        }
    }

    fn from_key(key: &str) -> Option<MfcReading> {
        Self::ALL.into_iter().find(|r| r.key() == key)
    }
}

impl Settings {
    /// The recipe folder chosen for `tool` (`None`: a start with no
    /// tool), or `None` for the default.
    pub fn recipes_dir_for(&self, tool: Option<&str>) -> Option<&Path> {
        match tool {
            Some(name) => self.tool_recipes.get(name).map(PathBuf::as_path),
            None => self.recipes_dir.as_deref(),
        }
    }

    /// Choose the recipe folder for `tool`; `None` goes back to the
    /// default.
    pub fn set_recipes_dir(&mut self, tool: Option<&str>, dir: Option<PathBuf>) {
        match (tool, dir) {
            (Some(name), Some(dir)) => {
                self.tool_recipes.insert(name.to_owned(), dir);
            }
            (Some(name), None) => {
                self.tool_recipes.remove(name);
            }
            (None, dir) => self.recipes_dir = dir,
        }
    }

    /// Read `path`. A missing or unreadable file gives the defaults: the
    /// application never fails to start because of its settings.
    pub fn load(path: &Path) -> Settings {
        let root = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
        let text = |key: &str| root.as_ref()?.get(key)?.as_str().map(str::to_owned);
        Settings {
            theme: text("theme"),
            // An unknown choice falls back to the default, like a bad file.
            pressure: text("pressure")
                .and_then(|k| PressureDisplay::from_key(&k))
                .unwrap_or_default(),
            mfc_reading: text("mfc_reading")
                .and_then(|k| MfcReading::from_key(&k))
                .unwrap_or_default(),
            hide_device_names: root
                .as_ref()
                .and_then(|r| r.get("hide_device_names")?.as_bool())
                .unwrap_or(false),
            recipes_dir: text("recipes_dir")
                .filter(|d| !d.trim().is_empty())
                .map(PathBuf::from),
            tool_recipes: root
                .as_ref()
                .and_then(|r| r.get("tools")?.as_object().cloned())
                .map(|tools| {
                    tools
                        .into_iter()
                        .filter_map(|(name, t)| {
                            let dir = t.get("recipes_dir")?.as_str()?;
                            (!dir.trim().is_empty()).then(|| (name, PathBuf::from(dir)))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::json!({
            "theme": self.theme,
            "pressure": self.pressure.key(),
            "mfc_reading": self.mfc_reading.key(),
            "hide_device_names": self.hide_device_names,
            "recipes_dir": self.recipes_dir,
            "tools": self
                .tool_recipes
                .iter()
                .map(|(name, dir)| (name.clone(), serde_json::json!({ "recipes_dir": dir })))
                .collect::<serde_json::Map<_, _>>(),
        });
        std::fs::write(path, format!("{text:#}\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_bad_files_give_defaults() {
        let dir = std::env::temp_dir().join(format!("vc-operator-settings-{}", std::process::id()));
        let path = dir.join("nested").join("operator.json");
        assert_eq!(Settings::load(&path), Settings::default());
        let settings = Settings {
            theme: Some("light".into()),
            pressure: PressureDisplay::Scientific(vc_device::PressureUnit::Mbar),
            mfc_reading: MfcReading::FlowOnly,
            hide_device_names: true,
            recipes_dir: Some("/srv/recipes".into()),
            tool_recipes: BTreeMap::from([("rie".to_owned(), PathBuf::from("/srv/rie"))]),
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_recipe_folder_is_kept_per_tool() {
        let mut s = Settings {
            recipes_dir: Some("/old".into()),
            ..Settings::default()
        };
        // The 0.13 setting applies to no tool.
        assert_eq!(s.recipes_dir_for(Some("rie")), None);
        assert_eq!(s.recipes_dir_for(None), Some(Path::new("/old")));
        s.set_recipes_dir(Some("rie"), Some("/srv/rie".into()));
        s.set_recipes_dir(Some("test-two-systems"), Some("/srv/two".into()));
        assert_eq!(s.recipes_dir_for(Some("rie")), Some(Path::new("/srv/rie")));
        assert_eq!(
            s.recipes_dir_for(Some("test-two-systems")),
            Some(Path::new("/srv/two"))
        );
        s.set_recipes_dir(Some("rie"), None);
        assert_eq!(s.recipes_dir_for(Some("rie")), None);
        assert_eq!(s.recipes_dir_for(None), Some(Path::new("/old")));
    }
}
