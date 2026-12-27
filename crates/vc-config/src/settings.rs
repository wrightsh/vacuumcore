//! `settings.json` (Goal 13, D141): the values of every system's
//! settings, one file beside the behaviors directory, written only by the
//! gateway.
//!
//! ```json
//! { "chamber": { "volume": 48.5, "base_pressure": 5e-5 } }
//! ```
//!
//! A setting the file does not give has its default. A value outside its
//! limits, a system or a setting that is not declared, or anything that
//! is not a number stops startup with the system and the name: nothing is
//! clamped or filled in silently (D99). A `time` is in seconds.

use serde_json::{Map, Value};

use crate::{Error, ResolvedBehaviors};

/// The values of one system's settings, in the order they are declared.
#[derive(Clone, Debug, PartialEq)]
pub struct SystemValues {
    /// The system's name.
    pub system: String,
    /// One per declared setting: the file's value, or the default.
    pub values: Vec<f64>,
    /// One per declared setting: whether the file gives it. `false` is
    /// shown as "default".
    pub saved: Vec<bool>,
}

/// Every system's setting values: one entry for each system that
/// declares settings, in the device file's order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingValues {
    pub systems: Vec<SystemValues>,
}

impl SettingValues {
    /// Every setting at its default, as with no `settings.json`.
    pub fn defaults(behaviors: &ResolvedBehaviors) -> Self {
        SettingValues {
            systems: behaviors
                .owners
                .iter()
                .filter(|o| !o.settings.is_empty())
                .map(|o| SystemValues {
                    system: o.name.clone(),
                    values: o.settings.iter().map(|s| s.default).collect(),
                    saved: vec![false; o.settings.len()],
                })
                .collect(),
        }
    }

    pub fn system(&self, name: &str) -> Option<&SystemValues> {
        self.systems.iter().find(|s| s.system == name)
    }

    /// The file as the gateway writes it: each system with a saved value,
    /// and only its saved values, with names from `behaviors`. A default
    /// is never written, so a changed default reaches a setting nobody
    /// has saved.
    pub fn to_json(&self, behaviors: &ResolvedBehaviors) -> String {
        let mut root = Map::new();
        for s in &self.systems {
            let Some(owner) = behaviors.owner(&s.system) else {
                continue;
            };
            let mut values = Map::new();
            for ((def, value), saved) in owner.settings.iter().zip(&s.values).zip(&s.saved) {
                if *saved && let Some(n) = serde_json::Number::from_f64(*value) {
                    values.insert(def.name.clone(), Value::Number(n));
                }
            }
            if !values.is_empty() {
                root.insert(s.system.clone(), Value::Object(values));
            }
        }
        // A map of numbers: it cannot fail.
        let mut text = serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default();
        text.push('\n');
        text
    }
}

/// Read `settings.json` (named `file` in messages) against the systems'
/// declared settings in `behaviors`.
pub fn parse_settings(
    text: &str,
    file: &str,
    behaviors: &ResolvedBehaviors,
) -> Result<SettingValues, Error> {
    let err = |problem: String| Error::Settings {
        file: file.to_owned(),
        problem,
    };
    let value: Value =
        serde_json::from_str(text).map_err(|e| err(format!("not valid JSON: {e}")))?;
    let Value::Object(root) = value else {
        return Err(err(
            "must be an object of systems, `{ \"chamber\": { … } }`".to_owned(),
        ));
    };
    let mut out = SettingValues::defaults(behaviors);
    for (system, values) in &root {
        let Some(owner) = behaviors.owner(system).filter(|o| !o.settings.is_empty()) else {
            return Err(err(format!(
                "there is no system `{system}` with settings; {}",
                systems_text(behaviors)
            )));
        };
        let Value::Object(values) = values else {
            return Err(err(format!(
                "system `{system}`: must be an object of settings, `{{ \"name\": value }}`"
            )));
        };
        let Some(into) = out.systems.iter_mut().find(|s| s.system == *system) else {
            continue;
        };
        for (name, value) in values {
            let Some(n) = owner.settings.iter().position(|s| s.name == *name) else {
                return Err(err(format!(
                    "system `{system}`: there is no setting `{name}`"
                )));
            };
            let setting = &owner.settings[n];
            let Some(v) = value.as_f64().filter(|v| v.is_finite()) else {
                return Err(err(format!(
                    "system `{system}`, setting `{name}`: must be a number"
                )));
            };
            let (lo, hi) = setting.limits;
            if !(lo..=hi).contains(&v) {
                let range = match setting.unit() {
                    Some(unit) => format!("{lo} to {hi} {unit}"),
                    None => format!("{lo} to {hi}"),
                };
                return Err(err(format!(
                    "system `{system}`, setting `{name}`: {v} is outside the limits, {range}"
                )));
            }
            if setting.is_whole() && v.fract() != 0.0 {
                return Err(err(format!(
                    "system `{system}`, setting `{name}`: {v} is not a whole number"
                )));
            }
            into.values[n] = v;
            into.saved[n] = true;
        }
    }
    Ok(out)
}

/// `systems with settings: chamber, loadlock`.
fn systems_text(behaviors: &ResolvedBehaviors) -> String {
    let names: Vec<&str> = behaviors
        .owners
        .iter()
        .filter(|o| !o.settings.is_empty())
        .map(|o| o.name.as_str())
        .collect();
    if names.is_empty() {
        "no system declares any".to_owned()
    } else {
        format!("systems with settings: {}", names.join(", "))
    }
}
