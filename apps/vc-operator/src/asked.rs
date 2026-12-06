//! Asked values (Goal 10, D100, D111): the cells of a recipe marked "ask at
//! run", given by the person who starts the run, in a table on a run
//! screen object or in a window at the start. The same table serves both,
//! and the Behaviors tab's start.
//!
//! A value is typed and applied on Enter, put back on Esc (D105), and
//! checked as a start checks it (`Gateway::check_asked`); the gateway
//! checks it again with the start. Only values a person typed are sent:
//! the rest run with their default, and the log says which was which.

use eframe::egui::{self, Align2, Button, ComboBox, Label, RichText, ScrollArea, Ui, Vec2};
use vc_config::{Asked, ParamKind, RecipeCell, RecipeProblem, ResolvedParam, recipe_behavior};
use vc_gateway::{AskedRun, Gateway};
use vc_theme::Theme;

use crate::recipe_editor::cell_text;
use crate::recipes::{number_cell, range_text};

/// The characters an asked value's field shows.
const VALUE_CHARS: f32 = 6.0;

/// A number field's width: six characters of body text, an etch time
/// or a flow, not a sentence.
pub fn value_width(ui: &Ui) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let digit = ui.ctx().fonts_mut(|f| f.glyph_width(&font, '0'));
    digit * VALUE_CHARS
}

/// One asked cell of a recipe.
#[derive(Clone, Debug, PartialEq)]
pub struct AskedRow {
    /// The step (from 1) and its name, for a step parameter.
    pub step: Option<(usize, String)>,
    pub param: ResolvedParam,
    /// What the recipe gives it.
    pub default: RecipeCell,
    /// What will run: the default until a person types another.
    pub value: RecipeCell,
    /// A person has applied a value here.
    pub typed: bool,
}

/// A recipe's asked cells and the values in view.
#[derive(Clone, Debug, PartialEq)]
pub struct AskedValues {
    pub recipe: String,
    /// The recipe file's hash when these were read: a value typed is kept
    /// until the recipe is saved again (D111).
    pub hash: String,
    pub rows: Vec<AskedRow>,
}

impl AskedValues {
    /// The asked cells of recipe `recipe` as saved, each at its default.
    /// `None` for a recipe that is gone or does not parse, or whose
    /// behavior has no shape.
    pub fn of(gateway: &Gateway, recipe: &str) -> Option<Self> {
        let file = gateway.recipes()?.get(recipe)?;
        let def = file.def.as_ref()?;
        let behaviors = gateway.library()?.behaviors();
        let (_, _, shape) = recipe_behavior(behaviors, &def.behavior)?;
        let mut rows = Vec::new();
        let cells = def
            .run
            .iter()
            .map(|c| (None, c))
            .chain(def.steps.iter().enumerate().flat_map(|(n, s)| {
                s.cells
                    .iter()
                    .map(move |c| (Some((n + 1, s.name.clone())), c))
            }));
        for (step, (param, cell)) in cells {
            if let (RecipeCell::Ask(default), Some(p)) = (cell, shape.param(param)) {
                rows.push(AskedRow {
                    step,
                    param: p.clone(),
                    default: (**default).clone(),
                    value: (**default).clone(),
                    typed: false,
                });
            }
        }
        Some(AskedValues {
            recipe: recipe.to_owned(),
            hash: file.hash.clone(),
            rows,
        })
    }

    /// The values a person typed, for the start.
    pub fn given(&self) -> Vec<Asked> {
        self.rows
            .iter()
            .filter(|r| r.typed)
            .map(|r| Asked {
                step: r.step.as_ref().map(|(n, _)| *n),
                param: r.param.name.clone(),
                value: r.value.clone(),
            })
            .collect()
    }

    /// What the gateway would refuse in these values now.
    pub fn problems(&self, gateway: &Gateway) -> Vec<RecipeProblem> {
        gateway
            .check_asked(&self.recipe, &self.given())
            .err()
            .unwrap_or_default()
    }

    /// Kept, `kept`, while it is of the same recipe as saved now;
    /// otherwise read again with every value at its default (D111).
    pub fn keep(kept: Option<Self>, gateway: &Gateway, recipe: &str) -> Option<Self> {
        let hash = gateway.recipes()?.get(recipe)?.hash.clone();
        match kept {
            Some(k) if k.recipe == recipe && k.hash == hash => Some(k),
            _ => Self::of(gateway, recipe),
        }
    }
}

/// "3 asked values".
pub fn count_text(n: usize) -> String {
    match n {
        1 => "1 asked value".to_owned(),
        n => format!("{n} asked values"),
    }
}

/// The problem of row `row`, if the check found one there.
fn problem_of<'a>(row: &AskedRow, problems: &'a [RecipeProblem]) -> Option<&'a RecipeProblem> {
    let step = row.step.as_ref().map(|(n, _)| *n);
    problems.iter().find(|p| {
        p.step.as_ref().map(|(n, _)| *n) == step && p.param.as_ref() == Some(&row.param.name)
    })
}

/// The table: a row per asked cell, with its step, its parameter, its
/// value, and its range, or the problem with its value in place of the
/// range. `locked`, while the run it started is going, shows what the run
/// was started with and takes no typing. The scroll bar is always drawn
/// when rows do not fit (D111). `id` keeps two tables' fields apart.
pub fn table(
    ui: &mut Ui,
    theme: &Theme,
    id: egui::Id,
    values: &mut AskedValues,
    problems: &[RecipeProblem],
    locked: Option<&[AskedRun]>,
) {
    let width = ui.available_width();
    let column = (width / 4.0).max(theme.size.control_height);
    ScrollArea::vertical()
        .id_salt(id.with("scroll"))
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .show(ui, |ui| {
            for (n, row) in values.rows.iter_mut().enumerate() {
                let label = match &row.step {
                    Some((s, _)) => format!("{}, step {s}", row.param.label()),
                    None => row.param.label().to_owned(),
                };
                ui.horizontal(|ui| {
                    let step = row.step.as_ref().map_or("Run", |(_, name)| name.as_str());
                    ui.add_sized(
                        Vec2::new(column, theme.size.control_height),
                        Label::new(RichText::new(step).color(theme.color.text.secondary))
                            .truncate(),
                    );
                    ui.add_sized(
                        Vec2::new(column, theme.size.control_height),
                        Label::new(row.param.label()).truncate(),
                    );
                    let ran = locked.and_then(|ran| {
                        ran.iter().find(|r| {
                            r.asked.step == row.step.as_ref().map(|(s, _)| *s)
                                && r.asked.param == row.param.name
                        })
                    });
                    match (locked, ran) {
                        (Some(_), ran) => {
                            let value = ran.map_or(&row.value, |r| &r.asked.value);
                            ui.add_sized(
                                Vec2::new(column, theme.size.control_height),
                                Label::new(cell_text(&row.param, value)),
                            )
                            .on_hover_text(format!("{label}: what the run was started with"));
                        }
                        (None, _) => value_field(ui, theme, id.with(n), &label, row),
                    }
                    match problem_of(row, problems) {
                        Some(problem) => {
                            ui.add(
                                Label::new(
                                    RichText::new(&problem.text).color(theme.color.recipe.marked),
                                )
                                .truncate(),
                            );
                        }
                        None => {
                            ui.add(
                                Label::new(
                                    RichText::new(range_text(&row.param))
                                        .color(theme.color.text.secondary),
                                )
                                .truncate(),
                            );
                        }
                    }
                });
            }
        });
}

/// A row's value: a number typed and applied on Enter (D105), or a list
/// for a choice.
fn value_field(ui: &mut Ui, theme: &Theme, id: egui::Id, label: &str, row: &mut AskedRow) {
    match (&row.param.kind, row.value.clone()) {
        (ParamKind::Choice { options }, current) => {
            let current = match current {
                RecipeCell::Name(n) => n,
                _ => String::new(),
            };
            let title = |o: &(String, Option<String>)| o.1.clone().unwrap_or(o.0.clone());
            let shown = options
                .iter()
                .find(|o| o.0 == current)
                .map_or(current.clone(), title);
            let mut picked = None;
            let response = ComboBox::from_id_salt(id.with("list"))
                .width(theme.size.recipe_cell)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for o in options {
                        if ui.selectable_label(o.0 == current, title(o)).clicked() {
                            picked = Some(o.0.clone());
                        }
                    }
                })
                .response;
            response.accessible_name(label).on_hover_text(label);
            if let Some(name) = picked {
                row.value = RecipeCell::Name(name);
                row.typed = true;
            }
        }
        (_, current) => {
            let before = match current {
                RecipeCell::Number(v) => v,
                _ => row.param.default,
            };
            let id = id.with("number");
            let mut applied = None;
            let width = value_width(ui);
            let response = number_cell(ui, theme, id, before, width, |v| applied = Some(v));
            response.accessible_name(label).on_hover_text(label);
            if let Some(v) = applied {
                row.value = RecipeCell::Number(v);
                row.typed = true;
            }
        }
    }
}

/// The window a start opens when its values are asked in a window
/// (D111): the table, Start greyed with the first problem, and Cancel.
pub struct Prompt {
    /// "Start Run a recipe".
    pub title: String,
    pub values: AskedValues,
}

impl Prompt {
    /// `Some(true)` for Start, `Some(false)` for Cancel.
    pub fn show(&mut self, ctx: &egui::Context, gateway: &Gateway, theme: &Theme) -> Option<bool> {
        let mut answer = None;
        let problems = self.values.problems(gateway);
        egui::Window::new(&self.title)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!(
                    "{}: {}",
                    self.values.recipe,
                    count_text(self.values.rows.len())
                ));
                ui.add_space(theme.space.s);
                ui.set_min_width(theme.size.recipe_label * 4.0);
                let id = ui.make_persistent_id("asked prompt");
                table(ui, theme, id, &mut self.values, &problems, None);
                ui.add_space(theme.space.s);
                ui.horizontal(|ui| {
                    let why = problems.first().map(ToString::to_string);
                    if ui
                        .add_enabled(why.is_none(), Button::new("Start"))
                        .on_disabled_hover_text(why.unwrap_or_default())
                        .clicked()
                    {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
        answer
    }
}
