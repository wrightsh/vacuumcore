//! The edit panel on the right of the Run tab in edit mode (Goal 10,
//! D113). Always there and of a fixed width while editing, it shows one
//! thing: the selected object, or with nothing selected the screen's own
//! settings. For every type the same order: the type's name, its
//! problems, its content (what only this type has), its Placement, and
//! Delete. Placement is the same code for every type, so a new type
//! writes only its content.
//!
//! The panel and the canvas are one draft: a typed number moves the
//! object, a drag changes the numbers as it moves. Typed values apply on
//! Enter and are put back on Esc or on clicking away; a list or a tick
//! box applies at once. Nothing is clamped: a value that is not allowed
//! is refused with the reason.

use eframe::egui::{self, Button, ComboBox, Label, RichText, ScrollArea, TextEdit, Ui};
use vc_config::{AskedPlace, ButtonDef, Cell, LIST_MIN, ObjectKind, RunObject, VariableRow};
use vc_gateway::Gateway;
use vc_theme::Theme;

use crate::asked::{AskedValues, value_width};
use crate::recipes::number_cell;
use crate::run::Run;
use crate::run_draft::RunDraft;
use crate::run_edit::{BehaviorChoice, Choices, recipes_for};

/// What the panel asks of the tab after drawing.
#[derive(Default)]
struct Out {
    note: Option<String>,
    delete: Option<usize>,
}

impl Run {
    /// The panel is drawn: a draft is open, and not in Preview.
    pub fn panel_shown(&self) -> bool {
        self.draft.is_some() && !self.preview
    }

    /// The panel's contents.
    pub fn panel(&mut self, ui: &mut Ui, gateway: &Gateway, theme: &Theme) {
        let choices = Choices::of(gateway.description());
        let live = self.live;
        let cell = self.cell;
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        let mut out = Out::default();
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| match draft.selected() {
                None => screen_settings(ui, theme, draft, cell, &mut out),
                Some(n) => {
                    let live = live.filter(|(m, _, _)| *m == n);
                    object_panel(ui, gateway, theme, &choices, draft, n, live, cell, &mut out);
                }
            });
        if out.note.is_some() {
            self.note = out.note;
        }
        if let Some(n) = out.delete {
            self.delete(n);
        }
    }
}

pub(crate) fn heading(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(RichText::new(text).size(theme.font.heading).strong());
    ui.add_space(theme.space.s);
}

pub(crate) fn section(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.add_space(theme.space.m);
    ui.label(RichText::new(text).strong());
}

pub(crate) fn problem(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.add(Label::new(RichText::new(text).color(theme.color.error.text)).wrap());
}

/// A whole number of cells typed in a field: applied on Enter (D113).
pub(crate) fn cells_field(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    id: egui::Id,
    value: u16,
    apply: impl FnOnce(u16),
    note: &mut Option<String>,
) {
    ui.label(label);
    let mut typed = None;
    let width = value_width(ui);
    let response = number_cell(ui, theme, id, f64::from(value), width, |v| typed = Some(v));
    response.accessible_name(label);
    if let Some(v) = typed {
        if v.fract() == 0.0 && (0.0..=f64::from(u16::MAX)).contains(&v) {
            apply(v as u16);
        } else {
            *note = Some(format!("{label}: a whole number of cells"));
        }
    }
    ui.end_row();
}

/// A line of text typed in a field: applied on Enter, put back on Esc or
/// on clicking away (D105, D113). Empty, it shows `hint` in the
/// secondary colour, as a default is shown (D113).
pub(crate) fn text_field(
    ui: &mut Ui,
    id: egui::Id,
    label: &str,
    current: &str,
    hint: &str,
) -> Option<String> {
    let typed = id.with("typed");
    let mut text = ui
        .data(|d| d.get_temp::<String>(typed))
        .unwrap_or_else(|| current.to_owned());
    let response = ui.add(
        TextEdit::singleline(&mut text)
            .id(id)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    );
    let response = response.accessible_name(label);
    if response.changed() {
        ui.data_mut(|d| d.insert_temp(typed, text.clone()));
    }
    let mut applied = None;
    if response.lost_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) && text != current {
            applied = Some(text.trim().to_owned());
        }
        ui.data_mut(|d| d.remove::<String>(typed));
    }
    applied
}

/// With nothing selected: the screen's grid (D113).
fn screen_settings(ui: &mut Ui, theme: &Theme, draft: &mut RunDraft, cell: f32, out: &mut Out) {
    heading(ui, theme, "Run screen");
    ui.label(RichText::new("Select an object to change it.").color(theme.color.text.secondary));
    section(ui, theme, "Grid");
    let grid = draft.screen().grid;
    let id = ui.make_persistent_id("run screen grid");
    let mut wanted = None;
    egui::Grid::new(id).num_columns(2).show(ui, |ui| {
        cells_field(
            ui,
            theme,
            "Columns",
            id.with("columns"),
            grid[0],
            |v| wanted = Some([v, grid[1]]),
            &mut out.note,
        );
        cells_field(
            ui,
            theme,
            "Rows",
            id.with("rows"),
            grid[1],
            |v| wanted = Some([grid[0], v]),
            &mut out.note,
        );
    });
    if let Some(grid) = wanted
        && let Err(p) = draft.set_grid(grid)
    {
        out.note = Some(format!("not changed: {p}"));
    }
    // Text does not shrink: below its smallest cell the canvas scrolls.
    if cell <= theme.size.run_cell + 0.5 {
        ui.add_space(theme.space.s);
        ui.add(
            Label::new(
                RichText::new(
                    "At this window size the canvas scrolls: its cells are at their smallest.",
                )
                .color(theme.color.text.secondary),
            )
            .wrap(),
        );
    }
}

/// The selected object: its type, problems, content, Placement, Delete.
#[allow(clippy::too_many_arguments)]
fn object_panel(
    ui: &mut Ui,
    gateway: &Gateway,
    theme: &Theme,
    choices: &Choices,
    draft: &mut RunDraft,
    n: usize,
    live: Option<(usize, Cell, Cell)>,
    cell: f32,
    out: &mut Out,
) {
    let Some(object) = draft.screen().objects.get(n).cloned() else {
        return;
    };
    let t = object.kind.object_type();
    heading(ui, theme, t.title_cap());
    // Problems first (D113): what a save refuses, what is marked, and what
    // the panel can see that the canvas hides.
    let screen = draft.screen();
    for p in gateway.run_screen_problems(screen) {
        if p.object.map(|(m, _)| m) == Some(n) {
            problem(ui, theme, &p.text);
        }
    }
    for m in gateway.run_screen_marks(screen) {
        if m.object == n && !m.refuses_save {
            problem(ui, theme, &m.text);
        }
    }
    for note in hidden(ui, gateway, theme, choices, &object, cell) {
        problem(ui, theme, &note);
    }
    let id = ui.make_persistent_id(("run panel", n));
    let kind = match &object.kind {
        ObjectKind::Button(_)
        | ObjectKind::RecipeButton { .. }
        | ObjectKind::RecipeSelect { .. } => button_content(
            ui,
            gateway,
            theme,
            choices,
            id,
            &object.kind,
            object.size,
            out,
        ),
        ObjectKind::Variables { rows } => rows_content(ui, theme, choices, id, rows, out),
        ObjectKind::Status { owner } => owner_content(ui, theme, choices, id, owner),
    };
    if let Some(kind) = kind
        && let Err(p) = draft.set_kind(n, kind)
    {
        out.note = Some(format!("not changed: {p}"));
    }
    // Placement: the same for every type. While a drag goes on, its numbers.
    section(ui, theme, "Placement");
    let (at, size) = live.map_or((object.at, object.size), |(_, at, size)| (at, size));
    let mut wanted = None;
    egui::Grid::new(id.with("placement"))
        .num_columns(2)
        .show(ui, |ui| {
            cells_field(
                ui,
                theme,
                "X",
                id.with("x"),
                at[0],
                |v| wanted = Some(([v, at[1]], size)),
                &mut out.note,
            );
            cells_field(
                ui,
                theme,
                "Y",
                id.with("y"),
                at[1],
                |v| wanted = Some(([at[0], v], size)),
                &mut out.note,
            );
            cells_field(
                ui,
                theme,
                "Width",
                id.with("w"),
                size[0],
                |v| wanted = Some((at, [v, size[1]])),
                &mut out.note,
            );
            cells_field(
                ui,
                theme,
                "Height",
                id.with("h"),
                size[1],
                |v| wanted = Some((at, [size[0], v])),
                &mut out.note,
            );
        });
    if let Some((at, size)) = wanted
        && let Err(p) = draft.place(n, at, size)
    {
        out.note = Some(format!("not changed: {p}"));
    }
    ui.add_space(theme.space.m);
    if ui.button("Delete object").clicked() {
        out.delete = Some(n);
    }
}

/// What the canvas cuts or hides of `object`, for the panel to say
/// (D107, D111): a button's text cut with "…", and a recipe button's
/// asked values that do not all show at once.
fn hidden(
    ui: &Ui,
    gateway: &Gateway,
    theme: &Theme,
    choices: &Choices,
    object: &RunObject,
    cell: f32,
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(b) = object.kind.button() {
        let text = b
            .text
            .clone()
            .unwrap_or_else(|| default_text(choices, &b.behavior));
        let font = egui::FontId::proportional(theme.font.heading);
        let wide = ui.ctx().fonts_mut(|f| {
            f.layout_no_wrap(text, font, theme.color.text.primary)
                .size()
                .x
        });
        let pad = ui.spacing().button_padding.x * 2.0 + theme.space.xs * 2.0;
        let room = match object.kind {
            // Beside its asked values its button is half the object.
            ObjectKind::RecipeSelect {
                asked: AskedPlace::Table,
                ..
            } => f32::from(object.size[0]) * cell / 2.0,
            _ => f32::from(object.size[0]) * cell,
        };
        if cell > 0.0 && wide + pad > room {
            let needs = ((wide + pad) / cell).ceil();
            out.push(format!(
                "The text is cut with \"…\": it needs about {needs} cells across."
            ));
        }
    }
    if let ObjectKind::RecipeButton {
        recipe,
        asked: AskedPlace::Table,
        ..
    } = &object.kind
        && let Some(values) = AskedValues::of(gateway, recipe)
        && values.rows.len() > 1
    {
        out.push(format!(
            "{} asked values: one shows at a time on this button, the rest scroll.",
            values.rows.len()
        ));
    }
    out
}

/// A button's text when the Admin has typed none: its behavior's title.
fn default_text(choices: &Choices, behavior: &str) -> String {
    choices.behavior(behavior).map_or_else(
        || behavior.to_owned(),
        |b| {
            b.title
                .split_once(": ")
                .map_or(b.title.clone(), |(_, t)| t.to_owned())
        },
    )
}

/// The three buttons' content: the behavior, a recipe button's recipe,
/// the text, the "Start …?", and where asked values are given. The
/// changed settings, if any.
#[allow(clippy::too_many_arguments)]
fn button_content(
    ui: &mut Ui,
    gateway: &Gateway,
    theme: &Theme,
    choices: &Choices,
    id: egui::Id,
    kind: &ObjectKind,
    size: Cell,
    out: &mut Out,
) -> Option<ObjectKind> {
    let t = kind.object_type();
    let def = kind.button()?;
    let mut changed: Option<ObjectKind> = None;
    let target = |b: &str| choices.behavior(b).and_then(|c| c.target.clone());
    // The behavior: only those that suit the type (D113).
    section(ui, theme, "Behavior");
    let current = choices
        .behavior(&def.behavior)
        .map_or_else(|| format!("{} (gone)", def.behavior), |b| b.title.clone());
    let mut picked: Option<&BehaviorChoice> = None;
    ComboBox::from_id_salt(id.with("behavior"))
        .width(ui.available_width())
        .truncate()
        .selected_text(current)
        .show_ui(ui, |ui| {
            for b in choices.behaviors_for(t) {
                if ui
                    .selectable_label(b.name == def.behavior, &b.title)
                    .clicked()
                {
                    picked = Some(b);
                }
            }
        });
    let with_button = |kind: &ObjectKind, button: ButtonDef| -> ObjectKind {
        match kind.clone() {
            ObjectKind::Button(_) => ObjectKind::Button(button),
            ObjectKind::RecipeButton { recipe, asked, .. } => ObjectKind::RecipeButton {
                button,
                recipe,
                asked,
            },
            ObjectKind::RecipeSelect { asked, list, .. } => ObjectKind::RecipeSelect {
                button,
                asked,
                list,
            },
            other => other,
        }
    };
    if let Some(b) = picked.filter(|b| b.name != def.behavior) {
        let button = ButtonDef {
            behavior: b.name.clone(),
            ..def.clone()
        };
        let mut new = with_button(kind, button);
        // A recipe button's recipe follows the behavior: kept if it is for
        // the new one too, else the first valid one written for it.
        if let ObjectKind::RecipeButton { recipe, .. } = &mut new
            && target(&def.behavior) != b.target
            && let Some(file) = b
                .target
                .as_deref()
                .and_then(|t| recipes_for(gateway, t).into_iter().find(|f| f.is_valid()))
        {
            *recipe = file.name.clone();
        }
        changed = Some(new);
    }
    let kind = changed.clone().unwrap_or_else(|| kind.clone());
    let def = kind.button()?.clone();
    // A recipe button's recipe: those written for its behavior, an
    // invalid one greyed with its problem, never left out (D113).
    if let ObjectKind::RecipeButton {
        recipe,
        asked,
        button,
    } = &kind
    {
        section(ui, theme, "Recipe");
        let files = target(&button.behavior)
            .map(|t| {
                recipes_for(gateway, &t)
                    .into_iter()
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut chosen = None;
        ComboBox::from_id_salt(id.with("recipe"))
            .width(ui.available_width())
            .truncate()
            .selected_text(recipe.as_str())
            .show_ui(ui, |ui| {
                if files.is_empty() {
                    ui.label("No recipes for this behavior.");
                }
                for f in &files {
                    let r = ui
                        .add_enabled(f.is_valid(), Button::selectable(f.name == *recipe, &f.name))
                        .on_disabled_hover_text(f.problem());
                    if r.clicked() {
                        chosen = Some(f.name.clone());
                    }
                }
            });
        if let Some(name) = chosen.filter(|c| c != recipe) {
            changed = Some(ObjectKind::RecipeButton {
                button: button.clone(),
                recipe: name,
                asked: *asked,
            });
        }
    }
    let kind = changed.clone().unwrap_or(kind);
    // The text: the behavior's title shown as a default (D113).
    section(ui, theme, "Text");
    let hint = default_text(choices, &def.behavior);
    if let Some(text) = text_field(
        ui,
        id.with("text"),
        "Text",
        def.text.as_deref().unwrap_or(""),
        &hint,
    ) {
        let button = ButtonDef {
            text: (!text.is_empty()).then_some(text),
            ..def.clone()
        };
        changed = Some(with_button(&kind, button));
    }
    let kind = changed.clone().unwrap_or(kind);
    let def = kind.button()?.clone();
    // Each of Start, Abort, and Retry asks first on its own (Goal 11).
    let mut flags = [def.confirm, def.confirm_abort, def.confirm_retry];
    let labels = [
        "Ask \"Start …?\" first",
        "Ask \"Abort …?\" first",
        "Ask \"Retry …?\" first",
    ];
    let mut flipped = false;
    for (flag, label) in flags.iter_mut().zip(labels) {
        flipped |= ui.checkbox(flag, label).changed();
    }
    if flipped {
        let [confirm, confirm_abort, confirm_retry] = flags;
        changed = Some(with_button(
            &kind,
            ButtonDef {
                confirm,
                confirm_abort,
                confirm_retry,
                ..def.clone()
            },
        ));
    }
    let kind = changed.clone().unwrap_or(kind);
    // Where asked values are given (D111). On the object needs room: the
    // object grows if the cells are free, else nothing changes.
    if let Some(asked) = kind.asked() {
        section(ui, theme, "Asked values");
        let mut now = asked;
        ui.radio_value(&mut now, AskedPlace::Prompt, "In a window");
        ui.radio_value(&mut now, AskedPlace::Table, "On the object");
        if now != asked {
            changed = Some(match kind.clone() {
                ObjectKind::RecipeButton { button, recipe, .. } => ObjectKind::RecipeButton {
                    button,
                    recipe,
                    asked: now,
                },
                // The split goes with the values on the object.
                ObjectKind::RecipeSelect { button, .. } => ObjectKind::RecipeSelect {
                    button,
                    asked: now,
                    list: None,
                },
                other => other,
            });
        }
    }
    // Beside its values, the width of a selector's list and button: typed
    // here or set by dragging the divider on the canvas (D111).
    let kind = changed.clone().unwrap_or(kind);
    if let ObjectKind::RecipeSelect {
        button,
        asked: AskedPlace::Table,
        list,
    } = &kind
    {
        let shown = list.unwrap_or(size[0] / 2);
        let mut typed = None;
        ui.horizontal(|ui| {
            ui.label("List width");
            let width = value_width(ui);
            number_cell(ui, theme, id.with("list"), f64::from(shown), width, |v| {
                typed = Some(v)
            })
            .accessible_name("List width");
            ui.label(RichText::new("cells").color(theme.color.text.secondary));
        });
        if let Some(v) = typed {
            let cells = (v.fract() == 0.0 && v >= 0.0).then_some(v as u16);
            match cells {
                Some(l) if l >= LIST_MIN => {
                    changed = Some(ObjectKind::RecipeSelect {
                        button: button.clone(),
                        asked: AskedPlace::Table,
                        list: Some(l),
                    });
                }
                _ => {
                    out.note = Some(format!(
                        "not changed: the list is at least {LIST_MIN} cells wide, in whole cells"
                    ));
                }
            }
        }
    }
    changed
}

/// A variable table's rows (D112, D113): each its name and two lists, with
/// Add row, Remove, Move up, and Move down.
fn rows_content(
    ui: &mut Ui,
    theme: &Theme,
    choices: &Choices,
    id: egui::Id,
    rows: &[VariableRow],
    out: &mut Out,
) -> Option<ObjectKind> {
    let mut rows = rows.to_vec();
    let mut changed = false;
    let mut remove = None;
    let mut swap = None;
    let count = rows.len();
    let reading_list = |ui: &mut Ui,
                        salt: (usize, &str),
                        label: &str,
                        current: &Option<String>,
                        setpoint: bool| {
        let shown = match current {
            None => "none".to_owned(),
            Some(name) => choices
                .reading(name)
                .map_or_else(|| format!("{name} (gone)"), |r| r.title.clone()),
        };
        let mut picked: Option<Option<String>> = None;
        ui.label(label);
        let response = ComboBox::from_id_salt(id.with(salt))
            .width(ui.available_width())
            .truncate()
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if ui.selectable_label(current.is_none(), "none").clicked() {
                    picked = Some(None);
                }
                for r in choices.readings_for(setpoint) {
                    if ui
                        .selectable_label(current.as_deref() == Some(r.name.as_str()), &r.title)
                        .clicked()
                    {
                        picked = Some(Some(r.name.clone()));
                    }
                }
            })
            .response;
        response.accessible_name(format!("{label}, row {}", salt.0 + 1));
        picked
    };
    section(ui, theme, "Rows");
    for (r, row) in rows.iter_mut().enumerate() {
        ui.add_space(theme.space.s);
        ui.label(RichText::new(format!("Row {}", r + 1)).color(theme.color.text.secondary));
        let label = format!("Name, row {}", r + 1);
        if let Some(name) = text_field(ui, id.with(("name", r)), &label, &row.name, "Name") {
            row.name = name;
            changed = true;
        }
        for (setpoint, key, label) in [
            (true, "setpoint", "Setpoint"),
            (false, "readback", "Readback"),
        ] {
            let current = if setpoint {
                row.setpoint.clone()
            } else {
                row.readback.clone()
            };
            if let Some(picked) = reading_list(ui, (r, key), label, &current, setpoint) {
                let other = if setpoint {
                    &row.readback
                } else {
                    &row.setpoint
                };
                if picked.is_none() && other.is_none() {
                    out.note =
                        Some("not changed: a row shows a setpoint, a readback, or both".into());
                    continue;
                }
                // Picking a reading for a row with no name fills it in.
                if row.name.trim().is_empty()
                    && let Some(r) = picked.as_deref().and_then(|p| choices.reading(p))
                {
                    row.name = r.short.clone();
                }
                if setpoint {
                    row.setpoint = picked;
                } else {
                    row.readback = picked;
                }
                changed = true;
            }
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(r > 0, Button::new("Move up")).clicked() {
                swap = Some((r - 1, r));
            }
            if ui
                .add_enabled(r + 1 < count, Button::new("Move down"))
                .clicked()
            {
                swap = Some((r, r + 1));
            }
            if ui
                .add_enabled(count > 1, Button::new("Remove"))
                .on_disabled_hover_text("a table has at least one row")
                .clicked()
            {
                remove = Some(r);
            }
        });
    }
    if let Some((a, b)) = swap {
        rows.swap(a, b);
        changed = true;
    }
    if let Some(r) = remove {
        rows.remove(r);
        changed = true;
    }
    ui.add_space(theme.space.s);
    if ui.button("Add row").clicked() {
        if let Some(r) = choices.readings_for(false).first() {
            rows.push(VariableRow {
                name: r.short.clone(),
                setpoint: None,
                readback: Some(r.name.clone()),
            });
            changed = true;
        }
    }
    changed.then_some(ObjectKind::Variables { rows })
}

/// A status line's owner: the tool or a system (D108).
fn owner_content(
    ui: &mut Ui,
    theme: &Theme,
    choices: &Choices,
    id: egui::Id,
    owner: &str,
) -> Option<ObjectKind> {
    section(ui, theme, "Shows");
    let current = choices
        .owners
        .iter()
        .find(|(n, _)| n == owner)
        .map_or_else(|| format!("{owner} (gone)"), |(_, t)| t.clone());
    let mut picked = None;
    ComboBox::from_id_salt(id.with("owner"))
        .width(ui.available_width())
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (name, title) in &choices.owners {
                if ui.selectable_label(name == owner, title).clicked() {
                    picked = Some(name.clone());
                }
            }
        });
    picked
        .filter(|p| p != owner)
        .map(|owner| ObjectKind::Status { owner })
}
