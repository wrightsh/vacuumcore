//! What the application remembers between runs.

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
    /// Where the recipe files are (Goal 9); `None` for the default.
    /// `--recipes` comes first.
    pub recipes_dir: Option<PathBuf>,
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
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        let _ = std::fs::remove_dir_all(dir);
    }
}
