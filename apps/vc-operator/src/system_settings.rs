//! The Settings window's "System settings" (Goal 13, D141, D142): for
//! each system that declares settings, a table of title, value, unit,
//! range, and default, with Save. Everyone may read it (D61); Save takes
//! `settings.save`'s level, Engineer unless `access.toml` says otherwise,
//! and is refused while a behavior of the system runs.
//!
//! A value field left empty is the setting's default, and the table says
//! "default" beside it. A value is checked as it is typed: nothing is
//! clamped, and Save waits for every field to be a number in range.

use std::collections::HashMap;

use eframe::egui::{self, Button, Grid, RichText, TextEdit, Ui};
use vc_config::ResolvedSetting;
use vc_gateway::{Gateway, Session};
use vc_theme::Theme;

/// What is typed for one system.
#[derive(Clone, Debug, Default)]
struct Draft {
    /// What was in force when typing began: while nothing is typed, a
    /// save made elsewhere shows.
    base: Vec<String>,
    /// One per setting, in declaration order; empty for the default.
    texts: Vec<String>,
}

/// The category's state: the drafts by system, and what the last save
/// did.
#[derive(Debug, Default)]
pub struct SystemSettings {
    drafts: HashMap<String, Draft>,
    /// By system: the message, and whether it is a problem.
    messages: HashMap<String, (String, bool)>,
}

/// A number as the table writes it: `0.05`, `20`, `1e-5`.
pub fn number_text(v: f64) -> String {
    let plain = v.to_string();
    if v != 0.0 && (v.abs() < 1e-3 || v.abs() >= 1e6) {
        let short = format!("{v:e}");
        if short.len() < plain.len() {
            return short;
        }
    }
    plain
}

/// A value with its unit, `0.05 Torr`, or alone.
fn with_unit(v: f64, unit: Option<&str>) -> String {
    match unit {
        Some(unit) => format!("{} {unit}", number_text(v)),
        None => number_text(v),
    }
}

/// What `text` asks of `setting`: `None` for its default, or the value;
/// or why it cannot be saved.
fn parse(setting: &ResolvedSetting, text: &str) -> Result<Option<f64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let v: f64 = text
        .parse()
        .ok()
        .filter(|v: &f64| v.is_finite())
        .ok_or_else(|| format!("`{text}` is not a number"))?;
    let (lo, hi) = setting.limits;
    if !(lo..=hi).contains(&v) {
        return Err(format!(
            "outside {} to {}",
            number_text(lo),
            with_unit(hi, setting.unit())
        ));
    }
    Ok(Some(v))
}

impl SystemSettings {
    /// The category: a section for each system that has settings.
    pub fn show(&mut self, ui: &mut Ui, gateway: &mut Gateway, session: &Session, theme: &Theme) {
        let Some(behaviors) = gateway.library().map(|l| l.behaviors().clone()) else {
            ui.label("System settings cannot be read here.");
            return;
        };
        if gateway.settings().is_none() {
            ui.label("System settings cannot be read here.");
            return;
        }
        let systems: Vec<_> = behaviors
            .owners
            .iter()
            .filter(|o| !o.settings.is_empty())
            .collect();
        if systems.is_empty() {
            ui.label("No system declares settings.");
            return;
        }
        ui.weak(
            "Values the behaviors of a system read, kept in settings.json. \
             An empty value is the default.",
        );
        for owner in systems {
            ui.add_space(theme.space.s);
            self.system(ui, gateway, session, theme, owner);
        }
    }

    fn system(
        &mut self,
        ui: &mut Ui,
        gateway: &mut Gateway,
        session: &Session,
        theme: &Theme,
        owner: &vc_config::OwnerBehaviors,
    ) {
        let name = owner.name.as_str();
        let Some(saved) = gateway.settings().and_then(|f| f.system(name)).cloned() else {
            return;
        };
        let title = gateway
            .description()
            .systems
            .iter()
            .find(|s| s.name == name)
            .map_or(name.to_owned(), |s| s.title.clone());
        ui.label(RichText::new(title).strong());

        // What is in force, as the fields show it.
        let in_force: Vec<String> = saved
            .values
            .iter()
            .zip(&saved.saved)
            .map(|(v, saved)| {
                if *saved {
                    number_text(*v)
                } else {
                    String::new()
                }
            })
            .collect();
        let draft = self.drafts.entry(name.to_owned()).or_default();
        if draft.texts == draft.base || draft.texts.len() != in_force.len() {
            draft.base.clone_from(&in_force);
            draft.texts.clone_from(&in_force);
        }
        let allowed = gateway.check_settings_save(session, name);
        let editable = !matches!(allowed, Err(vc_gateway::Denial::Level(_)));

        let mut parsed = Vec::with_capacity(owner.settings.len());
        Grid::new(("system settings", name))
            .striped(true)
            .num_columns(5)
            .show(ui, |ui| {
                for head in ["Setting", "Value", "", "Range", "Default"] {
                    ui.label(RichText::new(head).weak());
                }
                ui.end_row();
                for (n, setting) in owner.settings.iter().enumerate() {
                    let label = ui.label(setting.label());
                    let text = &mut draft.texts[n];
                    if editable {
                        let field = TextEdit::singleline(text)
                            .hint_text(number_text(setting.default))
                            .desired_width(theme.size.field)
                            // A grid's cell gives a field only its column's
                            // last width; a minimum size makes it grow.
                            .min_size(egui::vec2(theme.size.field, 0.0));
                        ui.add(field)
                            .labelled_by(label.id)
                            .on_hover_text(format!("`{}` in settings.json", setting.name));
                    } else {
                        let shown = if text.is_empty() {
                            number_text(setting.default)
                        } else {
                            text.clone()
                        };
                        ui.label(shown).labelled_by(label.id);
                    }
                    let result = parse(setting, text);
                    ui.horizontal(|ui| {
                        if let Some(unit) = setting.unit() {
                            ui.label(unit);
                        }
                        match &result {
                            Ok(None) => {
                                ui.weak("default");
                            }
                            Ok(Some(_)) => {}
                            Err(problem) => {
                                ui.colored_label(theme.color.error.text, problem);
                            }
                        }
                    });
                    let (lo, hi) = setting.limits;
                    ui.label(format!(
                        "{} to {}",
                        number_text(lo),
                        with_unit(hi, setting.unit())
                    ));
                    ui.label(with_unit(setting.default, setting.unit()));
                    ui.end_row();
                    parsed.push(result);
                }
            });

        let changed = draft.texts != in_force;
        let valid: Option<Vec<Option<f64>>> = parsed.into_iter().map(Result::ok).collect();
        let mut save = None;
        let mut revert = false;
        ui.horizontal_wrapped(|ui| {
            let can = allowed.is_ok() && changed && valid.is_some();
            let response = ui.add_enabled(can, Button::new("Save"));
            if response.clicked() {
                save = valid.clone();
            }
            if ui.add_enabled(changed, Button::new("Revert")).clicked() {
                revert = true;
            }
            match &allowed {
                Err(vc_gateway::Denial::Level(level)) => {
                    ui.weak(format!("Saving needs {}.", level.label().to_lowercase()));
                }
                Err(denial) => {
                    ui.colored_label(theme.color.warning.text, format!("Not now: {denial}."));
                }
                Ok(()) => {}
            }
        });
        if revert {
            draft.base.clone_from(&in_force);
            draft.texts = in_force;
            self.messages.remove(name);
        } else if let Some(values) = save {
            let result =
                gateway.save_settings(session, Some(vc_gateway::Tab::Settings), name, &values);
            let message = match result {
                Ok(()) => {
                    self.drafts.remove(name);
                    ("Saved; the next run reads them.".to_owned(), false)
                }
                Err(e) => (format!("Not saved: {e}"), true),
            };
            self.messages.insert(name.to_owned(), message);
        }
        if let Some((text, problem)) = self.messages.get(name) {
            let color = if *problem {
                theme.color.error.text
            } else {
                theme.color.success.text
            };
            ui.colored_label(color, text);
        }
    }

    /// Forget what is typed: the values saved elsewhere show next time.
    pub fn forget(&mut self) {
        self.drafts.clear();
        self.messages.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_written_short() {
        assert_eq!(number_text(0.05), "0.05");
        assert_eq!(number_text(20.0), "20");
        assert_eq!(number_text(5e-5), "5e-5");
        assert_eq!(number_text(1.2e-2), "0.012");
        assert_eq!(number_text(-5.0), "-5");
        assert_eq!(number_text(0.0), "0");
    }
}
