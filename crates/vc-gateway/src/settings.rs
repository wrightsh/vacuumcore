//! The systems' settings as saved (Goal 13, D141, D142): `settings.json`
//! beside the behaviors directory, and what the cyclic task reads.
//!
//! Only the gateway writes the file, whole, through a temporary file. A
//! setting nobody has saved is not written, so it follows its default.

use std::path::{Path, PathBuf};

use vc_api::behavior::{Owner, SettingsEntry, SettingsTable};
use vc_config::{OwnerBehaviors, ResolvedBehaviors, SettingKind, SettingValues, SystemValues};

/// One setting a save changed, for its log entry: its value before and
/// after, each `None` where it had its default.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingChange {
    pub name: String,
    pub old: f64,
    pub new: f64,
    pub old_default: bool,
    pub new_default: bool,
    /// The setting's unit; `s` for a time.
    pub unit: Option<String>,
}

impl SettingChange {
    /// `volume 20 l (default) → 48.5 l`.
    pub fn text(&self) -> String {
        let side = |v: f64, default: bool| {
            let mut text = match &self.unit {
                Some(unit) => format!("{v} {unit}"),
                None => v.to_string(),
            };
            if default {
                text.push_str(" (default)");
            }
            text
        };
        format!(
            "{} {} → {}",
            self.name,
            side(self.old, self.old_default),
            side(self.new, self.new_default)
        )
    }
}

/// `settings.json` and the values in it.
#[derive(Clone, Debug)]
pub struct SettingsFile {
    path: PathBuf,
    values: SettingValues,
}

impl SettingsFile {
    /// The file at `path`, checked against the systems' declarations in
    /// `behaviors`. A missing file gives every default; anything wrong in
    /// one that is there is an error, which stops startup (D141).
    pub fn load(
        path: impl Into<PathBuf>,
        behaviors: &ResolvedBehaviors,
    ) -> Result<Self, vc_config::Error> {
        let path = path.into();
        let values = match std::fs::read_to_string(&path) {
            Ok(text) => vc_config::parse_settings(&text, &path.display().to_string(), behaviors)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                SettingValues::defaults(behaviors)
            }
            Err(source) => {
                return Err(vc_config::Error::Io {
                    path: path.display().to_string(),
                    source,
                });
            }
        };
        Ok(SettingsFile { path, values })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Every system's values, as saved or by default.
    pub fn values(&self) -> &SettingValues {
        &self.values
    }

    /// System `name`'s values.
    pub fn system(&self, name: &str) -> Option<&SystemValues> {
        self.values.system(name)
    }

    /// What the task reads for every system that has settings.
    pub fn entries(&self, behaviors: &ResolvedBehaviors) -> Vec<SettingsEntry> {
        behaviors
            .owners
            .iter()
            .filter_map(|o| entry(o, self.values.system(&o.name)?))
            .collect()
    }

    /// The values for `behaviors` after the systems' declarations have
    /// changed to these: each saved value kept by name, a setting that is
    /// new at its default. A saved value outside its setting's new limits
    /// is refused, with the system, the name, and the value, since nothing
    /// is clamped (D99). Also whether a saved value was left behind, so
    /// the file must be written again.
    pub(crate) fn redeclared(
        &self,
        old: &ResolvedBehaviors,
        new: &ResolvedBehaviors,
    ) -> Result<(SettingValues, bool), String> {
        let mut out = SettingValues::defaults(new);
        let mut dropped = false;
        for o in &old.owners {
            let Some(saved) = self.values.system(&o.name) else {
                continue;
            };
            let mut into = out.systems.iter_mut().find(|s| s.system == o.name);
            let owner = new.owner(&o.name);
            for ((def, value), was_saved) in o.settings.iter().zip(&saved.values).zip(&saved.saved)
            {
                if !*was_saved {
                    continue;
                }
                let found = owner.and_then(|n| {
                    let i = n.settings.iter().position(|s| s.name == def.name)?;
                    Some((i, &n.settings[i]))
                });
                let (Some((i, setting)), Some(into)) = (found, into.as_deref_mut()) else {
                    dropped = true;
                    continue;
                };
                let (lo, hi) = setting.limits;
                if !(lo..=hi).contains(value) {
                    let unit = setting.unit().map(|u| format!(" {u}")).unwrap_or_default();
                    return Err(format!(
                        "system `{}`, setting `{}` is saved as {value}{unit}, outside its new \
                         limits, {lo} to {hi}{unit}; change it on the Settings screen first",
                        o.name, def.name
                    ));
                }
                into.values[i] = *value;
                into.saved[i] = true;
            }
        }
        Ok((out, dropped))
    }

    /// Write `values` whole, through a temporary file, and keep them.
    pub(crate) fn write(
        &mut self,
        values: SettingValues,
        behaviors: &ResolvedBehaviors,
    ) -> Result<(), String> {
        let temporary = self.path.with_extension("json.tmp");
        let said = |what: &str, path: &Path, e: std::io::Error| {
            format!("could not {what} {}: {e}", path.display())
        };
        if let Some(dir) = self.path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| said("create", dir, e))?;
        }
        std::fs::write(&temporary, values.to_json(behaviors))
            .map_err(|e| said("write", &temporary, e))?;
        std::fs::rename(&temporary, &self.path).map_err(|e| said("write", &self.path, e))?;
        self.values = values;
        Ok(())
    }

    /// The values as they are, with the file not touched: for a change of
    /// declarations that left no saved value behind.
    pub(crate) fn keep(&mut self, values: SettingValues) {
        self.values = values;
    }
}

/// The task's entry for `owner`, a system, from `values`: a `time` in
/// milliseconds.
pub(crate) fn entry(owner: &OwnerBehaviors, values: &SystemValues) -> Option<SettingsEntry> {
    let Owner::System(system) = owner.owner else {
        return None;
    };
    let numbers: Vec<f64> = owner
        .settings
        .iter()
        .zip(&values.values)
        .map(|(s, v)| match s.kind {
            SettingKind::Time => v * 1000.0,
            SettingKind::Float { .. } => *v,
        })
        .collect();
    Some(SettingsEntry {
        system,
        table: SettingsTable::new(&numbers)?,
    })
}

/// What a save from `old` to `new` changes in `owner`'s settings, in
/// declaration order.
pub(crate) fn changes(
    owner: &OwnerBehaviors,
    old: &SystemValues,
    new: &SystemValues,
) -> Vec<SettingChange> {
    owner
        .settings
        .iter()
        .enumerate()
        .filter(|(n, _)| old.values[*n] != new.values[*n] || old.saved[*n] != new.saved[*n])
        .map(|(n, s)| SettingChange {
            name: s.name.clone(),
            old: old.values[n],
            new: new.values[n],
            old_default: !old.saved[n],
            new_default: !new.saved[n],
            unit: s.unit().map(str::to_owned),
        })
        .collect()
}
