//! A system's settings as its behavior file declares them (Goal 13,
//! D141), in the Behaviors tab: listed under its behaviors, and declared
//! anew in a window at the level of a behavior save. What a setting's
//! value is, is the Settings window's (step 13.10); what a setting is
//! belongs to the tool's definition, so it is changed here.

use eframe::egui::{self, Button, ComboBox, RichText, TextEdit, Ui};
use vc_config::{ResolvedSetting, SettingDef};
use vc_gateway::{DraftProblem, Library};
use vc_theme::Theme;

/// The most settings of one system.
const MAX: usize = vc_api::behavior::MAX_SETTINGS;

/// One setting as typed: numbers stay text until they read as one.
#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    name: String,
    title: String,
    /// `float` or `time`.
    kind: String,
    unit: String,
    min: String,
    max: String,
    default: String,
}

impl Row {
    fn of(def: &SettingDef) -> Self {
        let number = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
        Row {
            name: def.name.clone(),
            title: def.title.clone().unwrap_or_default(),
            kind: def.kind.clone(),
            unit: def.unit.clone().unwrap_or_default(),
            min: number(def.min),
            max: number(def.max),
            default: number(def.default),
        }
    }

    /// As written in the file, or which number does not read as one.
    fn def(&self) -> Result<SettingDef, String> {
        let text = |t: &str| {
            let t = t.trim();
            (!t.is_empty()).then(|| t.to_owned())
        };
        let number = |what: &str, t: &str| match t.trim() {
            "" => Ok(None),
            t => t.parse::<f64>().map(Some).map_err(|_| {
                let name = if self.name.is_empty() {
                    "a setting"
                } else {
                    &self.name
                };
                format!("{name}: the {what} `{t}` is not a number")
            }),
        };
        Ok(SettingDef {
            name: self.name.trim().to_owned(),
            title: text(&self.title),
            kind: self.kind.clone(),
            unit: if self.kind == "time" {
                None
            } else {
                text(&self.unit)
            },
            min: number("min", &self.min)?,
            max: number("max", &self.max)?,
            default: number("default", &self.default)?,
        })
    }
}

/// The settings being declared anew, in their window.
#[derive(Debug)]
pub struct SettingDecls {
    /// The system's name.
    pub owner: String,
    rows: Vec<Row>,
    opened: Vec<Row>,
    /// The rows last checked, and what the check said.
    checked: Option<(Vec<Row>, Result<(), String>)>,
}

/// What the window asks for.
pub enum Done {
    Save(Vec<SettingDef>),
    Cancel,
}

impl SettingDecls {
    /// The settings of `owner` as saved.
    pub fn open(owner: &str, settings: &[ResolvedSetting]) -> Self {
        let rows: Vec<Row> = settings.iter().map(|s| Row::of(&s.def)).collect();
        SettingDecls {
            owner: owner.to_owned(),
            opened: rows.clone(),
            rows,
            checked: None,
        }
    }

    /// The declaration as written, or what is wrong with it: a number
    /// that does not read, or the owner's file with it not loading.
    fn problem(&mut self, library: Option<&Library>) -> Result<Vec<SettingDef>, String> {
        let defs: Vec<SettingDef> = self.rows.iter().map(Row::def).collect::<Result<_, _>>()?;
        if self.checked.as_ref().map(|c| &c.0) != Some(&self.rows) {
            let result = match library {
                Some(library) => {
                    let mut file = library
                        .behaviors()
                        .owner(&self.owner)
                        .map(|o| o.file())
                        .unwrap_or_default();
                    file.settings = defs.clone();
                    library
                        .check(&self.owner, &file)
                        .map_err(|p: DraftProblem| p.text)
                }
                None => Err("behaviors cannot be changed here".to_owned()),
            };
            self.checked = Some((self.rows.clone(), result));
        }
        match &self.checked {
            Some((_, Err(e))) => Err(e.clone()),
            _ => Ok(defs),
        }
    }

    /// The window. `None` while it stays open.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        theme: &Theme,
        library: Option<&Library>,
        message: Option<&str>,
    ) -> Option<Done> {
        let mut done = None;
        let mut open = true;
        let problem = self.problem(library);
        egui::Window::new(format!("Settings of {}", self.owner))
            .collapsible(false)
            .resizable(true)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.weak(
                    "What each setting is: its value is set in Settings, System settings. \
                     A saved value is kept by name; a renamed setting starts at its default.",
                );
                ui.add_space(theme.space.s);
                self.grid(ui, theme);
                ui.add_space(theme.space.s);
                if ui
                    .add_enabled(self.rows.len() < MAX, Button::new("Add a setting"))
                    .on_disabled_hover_text(format!("At most {MAX}"))
                    .clicked()
                {
                    let taken: Vec<&str> = self.rows.iter().map(|r| r.name.as_str()).collect();
                    let name = crate::editor::unique_name("setting", &taken);
                    self.rows.push(Row {
                        name,
                        kind: "float".to_owned(),
                        min: "0".to_owned(),
                        max: "1".to_owned(),
                        default: "0".to_owned(),
                        ..Row::default()
                    });
                }
                if let Err(e) = &problem {
                    ui.label(RichText::new(e).color(theme.color.error.text));
                }
                if let Some(m) = message {
                    ui.label(RichText::new(m).color(theme.color.error.text));
                }
                ui.horizontal(|ui| {
                    let changed = self.rows != self.opened;
                    let save = ui.add_enabled(changed && problem.is_ok(), Button::new("Save"));
                    if save.clicked()
                        && let Ok(defs) = &problem
                    {
                        done = Some(Done::Save(defs.clone()));
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(Done::Cancel);
                    }
                });
            });
        if !open {
            done = Some(Done::Cancel);
        }
        done
    }

    fn grid(&mut self, ui: &mut Ui, theme: &Theme) {
        if self.rows.is_empty() {
            ui.label(RichText::new("None declared.").color(theme.color.text.secondary));
            return;
        }
        let last = self.rows.len() - 1;
        let mut change: Option<(usize, Option<usize>)> = None;
        egui::Grid::new("setting declarations grid")
            .striped(true)
            .num_columns(8)
            .show(ui, |ui| {
                for head in ["Name", "Title", "Type", "Unit", "Min", "Max", "Default", ""] {
                    ui.label(RichText::new(head).strong());
                }
                ui.end_row();
                for (n, row) in self.rows.iter_mut().enumerate() {
                    let who = if row.name.is_empty() {
                        format!("setting {}", n + 1)
                    } else {
                        row.name.clone()
                    };
                    let field = |ui: &mut Ui, text: &mut String, what: &str, width: f32| {
                        // A grid's cell gives a field only the room its column had
                        // last frame; a minimum size makes the column grow.
                        ui.add(
                            TextEdit::singleline(text)
                                .desired_width(width)
                                .min_size(egui::vec2(width, 0.0)),
                        )
                        .widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::TextInput,
                                true,
                                format!("{what} of {who}"),
                            )
                        });
                    };
                    let wide = theme.size.field * 1.25;
                    let narrow = theme.size.field * 0.85;
                    field(ui, &mut row.name, "Name", wide);
                    field(ui, &mut row.title, "Title", wide);
                    ComboBox::from_id_salt(("setting type", n))
                        .selected_text(&row.kind)
                        .show_ui(ui, |ui| {
                            for kind in ["float", "time"] {
                                ui.selectable_value(&mut row.kind, kind.to_owned(), kind);
                            }
                        })
                        .response
                        .widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::ComboBox,
                                true,
                                format!("Type of {who}"),
                            )
                        });
                    if row.kind == "time" {
                        // A time is in seconds and has no unit.
                        ui.label("s");
                    } else {
                        field(ui, &mut row.unit, "Unit", narrow);
                    }
                    field(ui, &mut row.min, "Min", narrow);
                    field(ui, &mut row.max, "Max", narrow);
                    field(ui, &mut row.default, "Default", narrow);
                    ui.horizontal(|ui| {
                        let named = |what: &str| format!("{what} {who}");
                        if small(ui, "Up", &named("Move up"), n > 0) {
                            change = Some((n, Some(n - 1)));
                        }
                        if small(ui, "Down", &named("Move down"), n < last) {
                            change = Some((n, Some(n + 1)));
                        }
                        if small(ui, "Remove", &named("Remove"), true) {
                            change = Some((n, None));
                        }
                    });
                    ui.end_row();
                }
            });
        match change {
            Some((n, Some(to))) => self.rows.swap(n, to),
            Some((n, None)) => {
                self.rows.remove(n);
            }
            None => {}
        }
    }
}

/// A small button with a name of its own for the screen reader.
fn small(ui: &mut Ui, text: &str, name: &str, enabled: bool) -> bool {
    let response = ui.add_enabled(enabled, Button::new(text));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    response.clicked()
}

/// One line for a declared setting: `Crossover pressure: 0.01 to 1 Torr,
/// default 0.05`.
pub fn line(s: &ResolvedSetting) -> String {
    let unit = s.unit().map_or(String::new(), |u| format!(" {u}"));
    let (lo, hi) = s.limits;
    format!(
        "{}: {lo} to {hi}{unit}, default {}{unit}",
        s.label(),
        s.default
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // test helpers

    use super::*;

    #[test]
    fn a_row_reads_back_as_written_and_names_a_number_that_does_not_read() {
        let def = SettingDef {
            name: "leak_time".to_owned(),
            title: Some("Leak-up time".to_owned()),
            kind: "time".to_owned(),
            unit: None,
            min: Some(0.1),
            max: Some(600.0),
            default: Some(10.0),
        };
        assert_eq!(Row::of(&def).def().unwrap(), def);
        let mut row = Row::of(&def);
        row.unit = "s".to_owned();
        assert_eq!(row.def().unwrap().unit, None, "a time has no unit");
        row.max = "6OO".to_owned();
        assert_eq!(
            row.def().unwrap_err(),
            "leak_time: the max `6OO` is not a number"
        );
        row.max = String::new();
        assert_eq!(row.def().unwrap().max, None);
    }
}
