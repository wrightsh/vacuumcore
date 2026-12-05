//! The Recipe tab (Goal 9 step 9.7): the recipes, grouped under the
//! behavior each is for, and one recipe as two tables, its run parameters
//! and its steps. Open to everyone; a save needs `recipe.save` and a
//! delete `recipe.delete` (D61, D101).
//!
//! A recipe's limits are process correctness, not a safety function: the
//! devices and their interlocks still check every command.

use std::collections::HashMap;

use eframe::egui::{self, Align, Button, ComboBox, Layout, RichText, TextEdit, Ui, Vec2};
use vc_api::behavior::{Owner, RunStatus};
use vc_api::registry::{RECIPE_DELETE, RECIPE_SAVE};
use vc_config::{
    ParamKind, ParamScope, RecipeCell, RecipeDef, RecipeProblem, ResolvedParam, ResolvedShape,
    recipe_behavior, valid_recipe_name,
};
use vc_gateway::{Denial, EditError, Gateway, RecipeEdit, RecipeFile, Session};
use vc_theme::Theme;

use crate::editor::unique_name;
use crate::recipe_editor::{
    self, Notice, Place, RecipeDraft, add_step, cell_at, cell_text, copy_step, move_step,
    new_recipe, remove_step, set_ask, set_value,
};

/// A question asked before something that cannot be undone, or that needs
/// a name.
#[derive(Clone, Debug, PartialEq)]
enum Confirm {
    /// Drop a draft that has changes.
    Discard,
    Delete(String),
    Rename {
        from: String,
        to: String,
    },
    /// A new recipe: for which behavior, under which name.
    New {
        behavior: String,
        name: String,
    },
}

/// The Recipe tab.
#[derive(Debug, Default)]
pub struct Recipes {
    /// The recipe showing, by name.
    selected: Option<String>,
    /// The recipe being edited, if any. One at a time (D85).
    draft: Option<RecipeDraft>,
    /// The draft's problems, and the change they were found for.
    checked: Option<(u64, Vec<RecipeProblem>)>,
    confirm: Option<Confirm>,
    /// What the last save, rename, or delete did.
    message: Option<Result<String, String>>,
}

/// What a person asked of a cell, a step, or the draft, while it was
/// drawn; made on the draft afterwards, each one an undoable edit.
enum Change {
    Value(Place, RecipeCell),
    StepName(usize, String),
    Title(Option<String>),
    Note(Option<String>),
    Select(Place),
}

/// What a recipe looks like on screen: as written or as drafted, fitted
/// to its shape, with every problem by cell.
struct Shown<'a> {
    def: &'a RecipeDef,
    shape: &'a ResolvedShape,
    notice: &'a Notice,
    /// By the step's place (`None` for a run parameter) and parameter.
    cells: HashMap<(Option<usize>, String), String>,
    /// Problems not of one cell.
    general: Vec<String>,
    /// The step being run, when a run uses this recipe as saved.
    running: Option<usize>,
    selected: Option<&'a Place>,
}

impl Recipes {
    /// A draft is open.
    pub fn editing(&self) -> bool {
        self.draft.is_some()
    }

    /// The draft differs from the recipe as opened.
    #[cfg(test)]
    pub fn draft_changed(&self) -> bool {
        self.draft.as_ref().is_some_and(RecipeDraft::changed)
    }

    /// The draft's recipe, as edited so far.
    #[cfg(test)]
    pub fn draft_content(&self) -> Option<&RecipeDef> {
        self.draft.as_ref().map(RecipeDraft::content)
    }

    /// The gateway's answer to the last edit asked for.
    pub fn edited(&mut self, result: Result<(), EditError>, what: &str) {
        match result {
            Ok(()) => {
                if let Some(draft) = self.draft.take() {
                    self.selected = Some(draft.name);
                }
                self.checked = None;
                self.message = Some(Ok(what.to_owned()));
            }
            Err(e) => self.message = Some(Err(e.to_string())),
        }
    }

    /// The right panel: the recipes under the behavior each is for, with
    /// New, Copy, Rename, and Delete.
    pub fn panel(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
    ) -> Option<RecipeEdit> {
        let mut asked = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("Recipes");
            if let Some(message) = &self.message {
                let (text, color) = match message {
                    Ok(t) => (t.as_str(), theme.color.success.text),
                    Err(t) => (t.as_str(), theme.color.error.text),
                };
                ui.label(RichText::new(text).color(color));
            }
            ui.add_space(theme.space.s);
            let (Some(library), Some(recipes)) = (gateway.library(), gateway.recipes()) else {
                ui.label("There is no recipe directory here.");
                return;
            };
            let behaviors = recipe_behaviors(library.behaviors());
            if behaviors.is_empty() {
                ui.label("No behavior of this tool takes a recipe.");
            }
            let running = running_names(gateway);
            let editing = self.draft.is_some();
            // One line per recipe: its name, its title, and a mark when it
            // is invalid (the reason on hover, and in full when opened) or
            // running.
            let mut row = |ui: &mut Ui, file: &RecipeFile| {
                let selected = self.selected.as_deref() == Some(file.name.as_str());
                ui.horizontal(|ui| {
                    let button = Button::selectable(selected, &file.name);
                    if ui
                        .add_enabled(!editing || selected, button)
                        .on_disabled_hover_text("Save or discard the draft first")
                        .clicked()
                    {
                        self.selected = Some(file.name.clone());
                    }
                    if let Some(title) = file.def.as_ref().and_then(|d| d.title.as_deref()) {
                        ui.label(RichText::new(title).color(theme.color.text.secondary));
                    }
                    if !file.is_valid() {
                        ui.label(RichText::new("invalid").color(theme.color.recipe.marked))
                            .on_hover_text(file.problem());
                    }
                    if running.contains(&file.name.as_str()) {
                        ui.label(RichText::new("running").color(theme.color.behavior.running));
                    }
                });
            };
            for (behavior, _) in &behaviors {
                ui.label(RichText::new(behavior.as_str()).strong());
                let mut any = false;
                for file in recipes.for_behavior(behavior) {
                    row(ui, file);
                    any = true;
                }
                if !any {
                    ui.label(RichText::new("No recipes yet.").color(theme.color.text.secondary));
                }
                ui.add_space(theme.space.s);
            }
            // A file that does not read, or is for no behavior that takes
            // a recipe: listed, so it can be seen and deleted.
            let others: Vec<&RecipeFile> = recipes
                .recipes()
                .iter()
                .filter(|f| {
                    !f.behavior()
                        .is_some_and(|b| behaviors.iter().any(|(n, _)| n == b))
                })
                .collect();
            if !others.is_empty() {
                ui.label(RichText::new("For no behavior here").strong());
                for file in others {
                    row(ui, file);
                }
                ui.add_space(theme.space.s);
            }
            ui.add_space(theme.space.s);
            asked = self.list_buttons(ui, gateway, session, &behaviors);
        });
        if let Some(edit) = self.confirm_window(ui.ctx(), gateway, theme) {
            asked = Some(edit);
        }
        asked
    }

    /// New, Copy, Rename, and Delete, each greyed with what it needs.
    fn list_buttons(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        behaviors: &[(String, &ResolvedShape)],
    ) -> Option<RecipeEdit> {
        let recipes = gateway.recipes()?;
        let taken: Vec<&str> = recipes.recipes().iter().map(|f| f.name.as_str()).collect();
        let selected = self
            .selected
            .as_deref()
            .and_then(|n| recipes.get(n))
            .cloned();
        let draft = |r: Result<(), Denial>| match r {
            Ok(()) if self.draft.is_some() => Err("Save or discard the draft first".to_owned()),
            other => other.map_err(|d| d.to_string()),
        };
        let save = draft(gateway.check_recipe_edit(session, RECIPE_SAVE));
        let delete = draft(gateway.check_recipe_edit(session, RECIPE_DELETE));
        let both = save.clone().and(delete.clone());
        let button = |ui: &mut Ui, label: &str, can: &Result<(), String>| {
            ui.add_enabled(can.is_ok(), Button::new(label))
                .on_disabled_hover_text(can.clone().err().unwrap_or_default())
                .clicked()
        };
        ui.horizontal_wrapped(|ui| {
            let new = if behaviors.is_empty() {
                Err("No behavior of this tool takes a recipe".to_owned())
            } else {
                save.clone()
            };
            if button(ui, "New", &new) {
                self.confirm = Some(Confirm::New {
                    behavior: behaviors[0].0.clone(),
                    name: unique_name("new_recipe", &taken),
                });
            }
            let Some(file) = &selected else {
                return;
            };
            let copy = match (&file.def, &save) {
                (None, _) => Err("The file does not read; there is nothing to copy".to_owned()),
                (_, can) => can.clone(),
            };
            if button(ui, "Copy", &copy)
                && let (Some(def), Some(shape)) = (&file.def, shape_of(gateway, file))
            {
                let name = unique_name(&format!("{}_copy", file.name), &taken);
                self.open_draft(RecipeDraft::open(&name, None, def, shape));
            }
            if button(ui, "Rename", &both) {
                self.confirm = Some(Confirm::Rename {
                    from: file.name.clone(),
                    to: file.name.clone(),
                });
            }
            if button(ui, "Delete", &delete) {
                self.confirm = Some(Confirm::Delete(file.name.clone()));
            }
        });
        None
    }

    fn open_draft(&mut self, draft: RecipeDraft) {
        self.selected = Some(draft.name.clone());
        self.draft = Some(draft);
        self.checked = None;
        self.message = None;
    }

    /// The question before New, Discard, Delete, or Rename; the edit it
    /// asks for once answered.
    fn confirm_window(
        &mut self,
        ctx: &egui::Context,
        gateway: &Gateway,
        theme: &Theme,
    ) -> Option<RecipeEdit> {
        let mut confirm = self.confirm.clone()?;
        let taken = |name: &str| gateway.recipes().is_some_and(|r| r.get(name).is_some());
        let name_problem = |name: &str| {
            if !valid_recipe_name(name) {
                Some("A recipe's name is lower-case letters, digits, and `_`".to_owned())
            } else if taken(name) {
                Some(format!("There is already a recipe `{name}`"))
            } else {
                None
            }
        };
        let title = match &confirm {
            Confirm::Discard => "Discard the changes?".to_owned(),
            Confirm::Delete(name) => format!("Delete {name}?"),
            Confirm::Rename { from, .. } => format!("Rename {from}"),
            Confirm::New { .. } => "New recipe".to_owned(),
        };
        let behaviors = gateway
            .library()
            .map(|l| recipe_behaviors(l.behaviors()))
            .unwrap_or_default();
        let mut answer: Option<bool> = None;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let mut problem = None;
                let yes = match &mut confirm {
                    Confirm::Discard => {
                        ui.label("The draft's changes are lost.");
                        "Discard changes"
                    }
                    Confirm::Delete(_) => {
                        ui.label("Its file is deleted. A delete cannot be undone.");
                        "Delete recipe"
                    }
                    Confirm::Rename { to, .. } => {
                        let label = ui.label("New name");
                        ui.text_edit_singleline(to).labelled_by(label.id);
                        problem = name_problem(to.trim());
                        "Rename recipe"
                    }
                    Confirm::New { behavior, name } => {
                        let label = ui.label("For");
                        ComboBox::from_id_salt("new recipe for")
                            .selected_text(behavior.as_str())
                            .show_ui(ui, |ui| {
                                for (b, _) in &behaviors {
                                    ui.selectable_value(behavior, b.clone(), b.as_str());
                                }
                            })
                            .response
                            .labelled_by(label.id);
                        let label = ui.label("Name");
                        ui.text_edit_singleline(name).labelled_by(label.id);
                        problem = name_problem(name.trim());
                        "Make recipe"
                    }
                };
                if let Some(problem) = &problem {
                    ui.label(RichText::new(problem).color(theme.color.error.text));
                }
                ui.add_space(theme.space.s);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(problem.is_none(), Button::new(yes))
                        .clicked()
                    {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            None => {
                self.confirm = Some(confirm);
                None
            }
            Some(false) => {
                self.confirm = None;
                None
            }
            Some(true) => {
                self.confirm = None;
                match confirm {
                    Confirm::Discard => {
                        self.draft = None;
                        self.checked = None;
                        None
                    }
                    Confirm::Delete(name) => {
                        self.selected = None;
                        Some(RecipeEdit::Delete { name })
                    }
                    Confirm::Rename { from, to } => {
                        let to = to.trim().to_owned();
                        self.selected = Some(to.clone());
                        Some(RecipeEdit::Rename { from, to })
                    }
                    Confirm::New { behavior, name } => {
                        let shape = behaviors.iter().find(|(b, _)| *b == behavior)?.1;
                        let def = new_recipe(&behavior, shape);
                        self.open_draft(RecipeDraft::open(name.trim(), None, &def, shape));
                        None
                    }
                }
            }
        }
    }

    /// The recipe showing, or the draft: its header and its two tables.
    pub fn canvas(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
    ) -> Option<RecipeEdit> {
        // The list says why there are none.
        let (Some(_), Some(recipes)) = (gateway.library(), gateway.recipes()) else {
            return None;
        };
        if self.draft.is_some() {
            return self.draft_canvas(ui, gateway, session, theme);
        }
        let Some(file) = self.selected.as_deref().and_then(|n| recipes.get(n)) else {
            self.selected = None;
            ui.label("Choose a recipe on the right, or make one with New.");
            return None;
        };
        let def_title = file.def.as_ref().and_then(|d| d.title.clone());
        let mut edit = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(def_title.as_deref().unwrap_or(&file.name)).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can = match (&file.def, shape_of(gateway, file)) {
                    (None, _) => Err("The file does not read; delete it, or fix it by hand".into()),
                    (_, None) => Err("Its behavior takes no recipe here".into()),
                    _ => gateway
                        .check_recipe_edit(session, RECIPE_SAVE)
                        .map_err(|d| d.to_string()),
                };
                if ui
                    .add_enabled(can.is_ok(), Button::new("Edit"))
                    .on_disabled_hover_text(can.err().unwrap_or_default())
                    .clicked()
                {
                    edit = true;
                }
            });
        });
        let (Some(def), Some(shape)) = (&file.def, shape_of(gateway, file)) else {
            ui.label(format!("Recipe {}", file.name));
            ui.label(RichText::new(file.problem()).color(theme.color.recipe.marked));
            return None;
        };
        if edit {
            let draft = RecipeDraft::open(&file.name, Some(file.name.clone()), def, shape);
            self.open_draft(draft);
            return None;
        }
        let (fitted, notice) = recipe_editor::fit(def, shape);
        let problems = RecipeFileCheck::of(&fitted, gateway);
        let run = run_state(gateway, file);
        header_lines(ui, theme, &file.name, def, run.as_ref());
        let shown = Shown {
            def: &fitted,
            shape,
            notice: &notice,
            cells: problems.cells,
            general: problems.general,
            running: run.as_ref().and_then(|r| r.step),
            selected: None,
        };
        tables(ui, theme, &shown, None);
        None
    }

    /// The draft's header, with Save, Discard, Undo, and Redo, and its
    /// tables, editable.
    fn draft_canvas(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
    ) -> Option<RecipeEdit> {
        let draft = self.draft.as_ref()?;
        let shape = gateway
            .library()
            .and_then(|l| recipe_behavior(l.behaviors(), &draft.content().behavior))
            .map(|(_, _, s)| s)?;
        // Checked by the code a save uses, once per change.
        if self.checked.as_ref().map(|c| c.0) != Some(draft.generation) {
            let problems = match vc_gateway::RecipeLibrary::check(
                draft.content(),
                gateway.library()?.behaviors(),
            ) {
                Ok(_) => Vec::new(),
                Err(p) => p,
            };
            self.checked = Some((draft.generation, problems));
        }
        let problems = self
            .checked
            .as_ref()
            .map(|c| c.1.clone())
            .unwrap_or_default();
        let draft = self.draft.as_mut()?;
        let name = draft.name.clone();
        let mut asked = None;
        let mut discard = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Editing {name}")).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(draft.can_redo(), Button::new("Redo"))
                    .clicked()
                {
                    draft.redo();
                }
                if ui
                    .add_enabled(draft.can_undo(), Button::new("Undo"))
                    .clicked()
                {
                    draft.undo();
                }
                if ui.button("Discard").clicked() {
                    discard = true;
                }
                let taken = draft.original.is_none()
                    && gateway.recipes().is_some_and(|r| r.get(&name).is_some());
                let level = gateway.check_recipe_edit(session, RECIPE_SAVE);
                let why = if let Some(p) = problems.first() {
                    Some(p.to_string())
                } else if let Err(d) = level {
                    Some(d.to_string())
                } else if taken {
                    Some(format!("There is already a recipe `{name}`"))
                } else if !draft.changed() {
                    Some("Nothing has changed".to_owned())
                } else {
                    None
                };
                if ui
                    .add_enabled(why.is_none(), Button::new("Save"))
                    .on_disabled_hover_text(why.unwrap_or_default())
                    .clicked()
                {
                    asked = Some(RecipeEdit::Save {
                        name: name.clone(),
                        recipe: Box::new(draft.content().clone()),
                    });
                }
            });
        });
        if discard {
            if draft.changed() {
                self.confirm = Some(Confirm::Discard);
            } else {
                self.draft = None;
                self.checked = None;
            }
            return asked;
        }
        let draft = self.draft.as_ref()?;
        let mut changes = Vec::new();
        ui.label(format!("For {}", draft.content().behavior));
        egui::Grid::new("recipe fields")
            .num_columns(2)
            .spacing(Vec2::splat(theme.space.s))
            .show(ui, |ui| {
                for (label, value, wrap) in [
                    ("Title", &draft.content().title, Change::Title as fn(_) -> _),
                    ("Note", &draft.content().note, Change::Note as fn(_) -> _),
                ] {
                    let shown = ui.label(label);
                    let mut text = value.clone().unwrap_or_default();
                    let response = ui
                        .add(
                            TextEdit::singleline(&mut text)
                                .desired_width(theme.size.recipe_label * 3.0),
                        )
                        .labelled_by(shown.id);
                    if response.changed() {
                        changes.push(wrap((!text.trim().is_empty()).then_some(text)));
                    }
                    ui.end_row();
                }
            });
        ui.add_space(theme.space.s);
        step_buttons(ui, theme, shape, self.draft.as_mut()?);
        let draft = self.draft.as_ref()?;
        let mut cells = HashMap::new();
        let mut general = Vec::new();
        for p in &problems {
            match (&p.step, &p.param) {
                (_, Some(param)) => {
                    let step = p.step.as_ref().map(|(n, _)| n.saturating_sub(1));
                    cells.insert((step, param.clone()), p.text.clone());
                }
                _ => general.push(p.to_string()),
            }
        }
        let shown = Shown {
            def: draft.content(),
            shape,
            notice: &draft.notice,
            cells,
            general,
            running: None,
            selected: draft.selected.as_ref(),
        };
        tables(ui, theme, &shown, Some(&mut changes));
        let draft = self.draft.as_mut()?;
        for change in changes {
            match change {
                Change::Value(place, value) => draft.edit(|d| set_value(d, &place, value)),
                Change::StepName(n, name) => draft.edit(|d| {
                    if let Some(step) = d.steps.get_mut(n) {
                        step.name = name;
                    }
                }),
                Change::Title(t) => draft.edit(|d| d.title = t),
                Change::Note(t) => draft.edit(|d| d.note = t),
                Change::Select(place) => draft.selected = Some(place),
            }
        }
        asked
    }
}

/// The step buttons and the selected cell's Ask, above the tables.
fn step_buttons(ui: &mut Ui, theme: &Theme, shape: &ResolvedShape, draft: &mut RecipeDraft) {
    let steps = draft.content().steps.len();
    let max = usize::from(shape.max_steps);
    let step = draft.selected_step();
    let choose = "Choose a step first: click a value in its column";
    ui.horizontal_wrapped(|ui| {
        let full = (steps >= max).then(|| format!("A recipe for it has at most {max} steps"));
        if ui
            .add_enabled(full.is_none(), Button::new("Add step"))
            .on_disabled_hover_text(full.clone().unwrap_or_default())
            .clicked()
        {
            let n = draft.edit(|d| add_step(d, shape));
            select_step(draft, n);
        }
        let can = |ok: bool, why: &str| match step {
            None => Err(choose.to_owned()),
            Some(_) if !ok => Err(why.to_owned()),
            Some(n) => Ok(n),
        };
        let copy = match &full {
            Some(why) => Err(why.clone()),
            None => can(true, ""),
        };
        let remove = can(steps > 1, "A recipe keeps at least one step");
        let left = can(step.is_some_and(|n| n > 0), "It is the first step");
        let right = can(step.is_some_and(|n| n + 1 < steps), "It is the last step");
        let add = |ui: &mut Ui, label: &str, can: &Result<usize, String>| {
            ui.add_enabled(can.is_ok(), Button::new(label))
                .on_disabled_hover_text(can.clone().err().unwrap_or_default())
                .clicked()
        };
        if add(ui, "Copy step", &copy)
            && let Ok(n) = copy
            && let Some(to) = draft.edit(|d| copy_step(d, n))
        {
            select_step(draft, to);
        }
        if add(ui, "Remove step", &remove)
            && let Ok(n) = remove
        {
            draft.edit(|d| remove_step(d, n));
            draft.selected = None;
        }
        if add(ui, "Move left", &left)
            && let Ok(n) = left
            && let Some(to) = draft.edit(|d| move_step(d, n, -1))
        {
            select_step(draft, to);
        }
        if add(ui, "Move right", &right)
            && let Ok(n) = right
            && let Some(to) = draft.edit(|d| move_step(d, n, 1))
        {
            select_step(draft, to);
        }
        ui.separator();
        // Ask at run, for the selected cell (D100).
        let place = draft
            .selected
            .clone()
            .filter(|p| cell_at(draft.content(), p).is_some());
        let mut ask = place
            .as_ref()
            .and_then(|p| cell_at(draft.content(), p))
            .is_some_and(RecipeCell::is_ask);
        let response = ui
            .add_enabled(place.is_some(), egui::Checkbox::new(&mut ask, "Ask at run"))
            .on_disabled_hover_text("Choose a value first")
            .on_hover_text(
                "Asked for when a run starts; until the Run tab asks, it runs with this value",
            );
        if response.changed()
            && let Some(place) = place
        {
            draft.edit(|d| set_ask(d, &place, ask));
        }
    });
    ui.add_space(theme.space.s);
}

fn select_step(draft: &mut RecipeDraft, n: usize) {
    draft.selected = Some(Place {
        step: Some(n),
        param: String::new(),
    });
}

/// A recipe file's problems, by cell, against the behaviors as saved.
struct RecipeFileCheck {
    cells: HashMap<(Option<usize>, String), String>,
    general: Vec<String>,
}

impl RecipeFileCheck {
    fn of(def: &RecipeDef, gateway: &Gateway) -> Self {
        let mut out = RecipeFileCheck {
            cells: HashMap::new(),
            general: Vec::new(),
        };
        let Some(library) = gateway.library() else {
            return out;
        };
        if let Err(problems) = vc_gateway::RecipeLibrary::check(def, library.behaviors()) {
            for p in problems {
                match &p.param {
                    Some(param) => {
                        let step = p.step.as_ref().map(|(n, _)| n.saturating_sub(1));
                        out.cells.insert((step, param.clone()), p.text.clone());
                    }
                    None => out.general.push(p.to_string()),
                }
            }
        }
        out
    }
}

/// Whether a run uses a recipe now.
struct RunState {
    /// The system's name.
    system: String,
    /// The step being run, when the run is of the recipe as saved.
    step: Option<usize>,
    steps: u8,
    /// The run started on an earlier version of the file.
    earlier: bool,
}

/// The run using `file`, if one is.
fn run_state(gateway: &Gateway, file: &RecipeFile) -> Option<RunState> {
    let (system, _, _) = recipe_behavior(gateway.library()?.behaviors(), file.behavior()?)?;
    let (o, owner) = gateway.description().owner(Owner::System(system))?;
    let status = gateway.snapshot().owners.get(o)?;
    let run = gateway.running_recipe(o)?;
    // Running on a recipe now: a behavior that takes none, such as a
    // pump-down a tool started, leaves the last recipe with the system.
    if status.run != RunStatus::Running || status.recipe.is_none() || run.name != file.name {
        return None;
    }
    let earlier = run.hash != file.hash;
    Some(RunState {
        system: owner.name.clone(),
        step: status.step.map(usize::from).filter(|_| !earlier),
        steps: status.steps,
        earlier,
    })
}

/// The names of the recipes being run now.
fn running_names(gateway: &Gateway) -> Vec<&str> {
    let snapshot = gateway.snapshot();
    (0..snapshot.owners.len())
        .filter(|&o| {
            let status = &snapshot.owners[o];
            status.run == RunStatus::Running && status.recipe.is_some()
        })
        .filter_map(|o| gateway.running_recipe(o).map(|r| r.name.as_str()))
        .collect()
}

/// The header of a recipe as saved: its name, its behavior, its note, and
/// the run using it.
fn header_lines(ui: &mut Ui, theme: &Theme, name: &str, def: &RecipeDef, run: Option<&RunState>) {
    ui.label(format!("Recipe {name}, for {}", def.behavior));
    if let Some(note) = &def.note {
        ui.label(RichText::new(note).color(theme.color.text.secondary));
    }
    if let Some(run) = run {
        let text = if run.earlier {
            format!("{} is running an earlier version", run.system)
        } else {
            match run.step {
                Some(n) => format!("Running in {}: step {} of {}", run.system, n + 1, run.steps),
                None => format!("Running in {}", run.system),
            }
        };
        ui.label(RichText::new(text).color(theme.color.behavior.running));
    }
    ui.add_space(theme.space.s);
}

/// The notice, the problems that are no cell's, and the two tables. With
/// `changes`, the cells are fields and what is asked goes there.
fn tables(ui: &mut Ui, theme: &Theme, shown: &Shown<'_>, mut changes: Option<&mut Vec<Change>>) {
    if !shown.notice.is_empty() {
        egui::Frame::new()
            .fill(theme.color.warning.background)
            .stroke(egui::Stroke::new(
                theme.size.border_width,
                theme.color.warning.border,
            ))
            .inner_margin(theme.space.s)
            .corner_radius(theme.radius.s)
            .show(ui, |ui| {
                let heading = "The behavior changed since this recipe was saved:";
                ui.label(
                    RichText::new(heading)
                        .color(theme.color.warning.text)
                        .strong(),
                );
                for line in &shown.notice.lines {
                    ui.label(RichText::new(line).color(theme.color.warning.text));
                }
                let save = "It cannot be started until it is saved again.";
                ui.label(RichText::new(save).color(theme.color.warning.text));
            });
        ui.add_space(theme.space.s);
    }
    for problem in &shown.general {
        ui.label(RichText::new(problem).color(theme.color.recipe.marked));
    }
    egui::ScrollArea::both().show(ui, |ui| {
        let run: Vec<&ResolvedParam> = shown.shape.run().collect();
        if !run.is_empty() {
            ui.label(RichText::new("Run parameters").strong());
            egui::Grid::new("recipe run")
                .num_columns(3)
                .spacing(Vec2::splat(theme.space.s))
                .striped(true)
                .show(ui, |ui| {
                    for p in &run {
                        param_label(ui, theme, p, shown.notice);
                        let place = Place {
                            step: None,
                            param: p.name.clone(),
                        };
                        cell(ui, theme, shown, p, &place, false, changes.as_deref_mut());
                        range_label(ui, theme, p);
                        ui.end_row();
                    }
                    for (name, _) in shown
                        .notice
                        .removed
                        .iter()
                        .filter(|(_, s)| *s == ParamScope::Run)
                    {
                        removed_row(ui, theme, name, 1);
                    }
                });
            ui.add_space(theme.space.m);
        }
        ui.label(RichText::new("Steps").strong());
        egui::Grid::new("recipe steps")
            .num_columns(2 + shown.def.steps.len())
            .spacing(Vec2::splat(theme.space.s))
            .striped(true)
            .show(ui, |ui| {
                ui.label("");
                ui.label(RichText::new("Range").color(theme.color.text.secondary));
                for (n, step) in shown.def.steps.iter().enumerate() {
                    step_heading(ui, theme, shown, n, &step.name, changes.as_deref_mut());
                }
                ui.end_row();
                for p in shown.shape.step() {
                    param_label(ui, theme, p, shown.notice);
                    range_label(ui, theme, p);
                    for n in 0..shown.def.steps.len() {
                        let place = Place {
                            step: Some(n),
                            param: p.name.clone(),
                        };
                        let running = shown.running == Some(n);
                        cell(ui, theme, shown, p, &place, running, changes.as_deref_mut());
                    }
                    ui.end_row();
                }
                for (name, _) in shown
                    .notice
                    .removed
                    .iter()
                    .filter(|(_, s)| *s == ParamScope::Step)
                {
                    removed_row(ui, theme, name, 1 + shown.def.steps.len());
                }
            });
    });
}

/// A parameter's title, marked when the shape added it since the save.
fn param_label(ui: &mut Ui, theme: &Theme, p: &ResolvedParam, notice: &Notice) {
    let added = notice.added.contains(&p.name);
    let mut text = RichText::new(p.label());
    if added {
        text = text.color(theme.color.recipe.marked);
    }
    let response = ui.add_sized(
        Vec2::new(theme.size.recipe_label, theme.size.control_height),
        egui::Label::new(text),
    );
    if added {
        response.on_hover_text("New in the behavior: filled with the default");
    }
}

/// A row the shape no longer has: struck through, gone at the save.
fn removed_row(ui: &mut Ui, theme: &Theme, name: &str, blanks: usize) {
    ui.label(
        RichText::new(name)
            .strikethrough()
            .color(theme.color.text.secondary),
    )
    .on_hover_text("No longer part of this behavior: removed at the save");
    ui.label(RichText::new("removed at the save").color(theme.color.text.secondary));
    for _ in 1..blanks {
        ui.label("");
    }
    ui.end_row();
}

/// A step's column heading: its number and name, the name a field in a
/// draft; "running" while a run is in it.
fn step_heading(
    ui: &mut Ui,
    theme: &Theme,
    shown: &Shown<'_>,
    n: usize,
    name: &str,
    changes: Option<&mut Vec<Change>>,
) {
    let selected = shown.selected.is_some_and(|p| p.step == Some(n));
    // As wide as the cells below it, and centred over them.
    let frame = egui::Frame::new().inner_margin(theme.space.xs);
    frame.show(ui, |ui| {
        ui.set_width(theme.size.recipe_cell);
        ui.vertical_centered(|ui| step_heading_lines(ui, theme, shown, n, name, selected, changes));
    });
}

fn step_heading_lines(
    ui: &mut Ui,
    theme: &Theme,
    shown: &Shown<'_>,
    n: usize,
    name: &str,
    selected: bool,
    changes: Option<&mut Vec<Change>>,
) {
    {
        let mut number = RichText::new(format!("Step {}", n + 1)).strong();
        if selected {
            number = number.color(theme.color.selection.border);
        }
        ui.label(number);
        match changes {
            Some(changes) => {
                let mut text = name.to_owned();
                let response = ui.add(
                    TextEdit::singleline(&mut text)
                        .desired_width(theme.size.recipe_cell)
                        .align(egui::Align2::CENTER_CENTER)
                        .hint_text("Name"),
                );
                let response = response.accessible_name(format!("Step {} name", n + 1));
                if response.gained_focus() {
                    changes.push(Change::Select(Place {
                        step: Some(n),
                        param: String::new(),
                    }));
                }
                if response.changed() && !text.trim().is_empty() {
                    changes.push(Change::StepName(n, text));
                }
            }
            None => {
                ui.label(name);
            }
        }
        if shown.running == Some(n) {
            ui.label(RichText::new("running").color(theme.color.behavior.running));
        }
    }
}

/// One value: a label, or in a draft a field by type. Marked with the
/// reason when it is outside its range or not allowed, and when it is a
/// default the person has not yet saved; "ask" beside it when asked for
/// at the start of a run.
fn cell(
    ui: &mut Ui,
    theme: &Theme,
    shown: &Shown<'_>,
    p: &ResolvedParam,
    place: &Place,
    running: bool,
    changes: Option<&mut Vec<Change>>,
) {
    let Some(value) = cell_at(shown.def, place) else {
        ui.label("");
        return;
    };
    let problem = shown.cells.get(&(place.step, place.param.clone()));
    let added = shown.notice.added.contains(&p.name);
    let selected = shown.selected == Some(place);
    let mut frame = egui::Frame::new();
    if running {
        frame = frame.fill(theme.color.recipe.running);
    }
    let frame = frame
        .stroke(match (problem.is_some() || added, selected) {
            (true, _) => egui::Stroke::new(theme.size.focus_width, theme.color.recipe.marked),
            (false, true) => {
                egui::Stroke::new(theme.size.border_width, theme.color.selection.border)
            }
            _ => egui::Stroke::NONE,
        })
        .inner_margin(theme.space.xs)
        .corner_radius(theme.radius.s);
    frame.show(ui, |ui| {
        ui.set_width(theme.size.recipe_cell);
        ui.vertical_centered(|ui| {
            let width = theme.size.recipe_cell;
            let response = match changes {
                None => {
                    let mut text = RichText::new(cell_text(p, value));
                    if problem.is_some() || added {
                        text = text.color(theme.color.recipe.marked);
                    }
                    ui.add_sized(
                        Vec2::new(width, theme.size.control_height),
                        egui::Label::new(text),
                    )
                }
                Some(changes) => field(ui, theme, p, place, value, changes),
            };
            match (problem, added) {
                (Some(text), _) => {
                    response.on_hover_text(text.as_str());
                }
                (None, true) => {
                    response.on_hover_text("New in the behavior: filled with the default");
                }
                _ => {}
            }
            if value.is_ask() {
                ui.label(RichText::new("ask").color(theme.color.recipe.ask).small())
                    .on_hover_text(
                        "Asked for when a run starts; runs with this value until the Run tab asks",
                    );
            }
        });
        if let Some(text) = problem {
            ui.label(RichText::new(text).color(theme.color.recipe.marked).small());
        }
    });
}

/// A draft's field for one cell: a number applied on Enter and put back on
/// Esc (D85), a time in seconds, or a list for a choice.
fn field(
    ui: &mut Ui,
    theme: &Theme,
    p: &ResolvedParam,
    place: &Place,
    value: &RecipeCell,
    changes: &mut Vec<Change>,
) -> egui::Response {
    let id = (place.step, place.param.as_str());
    let label = match place.step {
        Some(n) => format!("{}, step {}", p.label(), n + 1),
        None => p.label().to_owned(),
    };
    match (&p.kind, value.value()) {
        (ParamKind::Choice { options }, current) => {
            let current = match current {
                RecipeCell::Name(n) => n.clone(),
                _ => String::new(),
            };
            let title = |o: &(String, Option<String>)| o.1.clone().unwrap_or(o.0.clone());
            let shown = options
                .iter()
                .find(|o| o.0 == current)
                .map_or(current.clone(), title);
            let mut picked = None;
            let response = ComboBox::from_id_salt(("recipe cell", id))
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
            let response = response.accessible_name(&label).on_hover_text(&label);
            if response.clicked() {
                changes.push(Change::Select(place.clone()));
            }
            if let Some(name) = picked.filter(|n| *n != current) {
                changes.push(Change::Value(place.clone(), RecipeCell::Name(name)));
            }
            response
        }
        (_, current) => {
            let before = match current {
                RecipeCell::Number(v) => *v,
                _ => p.default,
            };
            let cell_id = ui.make_persistent_id(("recipe cell", id));
            let response = number_cell(ui, theme, cell_id, before, |v| {
                changes.push(Change::Value(place.clone(), RecipeCell::Number(v)));
            });
            let response = response.accessible_name(&label).on_hover_text(&label);
            if response.gained_focus() || response.clicked() {
                changes.push(Change::Select(place.clone()));
            }
            response
        }
    }
}

/// A number typed into a text field, as a spreadsheet takes it: a click
/// selects the value, Enter applies what was typed, and Esc or clicking
/// away puts back the value it had (D85). No dragging. A value reads as
/// the file writes it: 0.5, 100, 0.00005. Text that is not a number stays
/// in the field, marked, until it is fixed or put back.
fn number_cell(
    ui: &mut Ui,
    theme: &Theme,
    id: egui::Id,
    value: f64,
    mut apply: impl FnMut(f64),
) -> egui::Response {
    let typed = id.with("typed");
    let bad = id.with("bad");
    let mut text = ui
        .data(|d| d.get_temp::<String>(typed))
        .unwrap_or_else(|| format!("{value}"));
    let response = ui.add(
        TextEdit::singleline(&mut text)
            .id(id)
            .desired_width(theme.size.recipe_cell)
            .align(egui::Align2::CENTER_CENTER),
    );
    if response.gained_focus() {
        // Typing replaces the value.
        if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
            let all = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(text.chars().count()),
            );
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), id);
        }
    }
    if response.changed() {
        ui.data_mut(|d| d.insert_temp(typed, text.clone()));
    }
    if response.lost_focus() {
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        match text.trim().parse::<f64>() {
            Ok(v) if enter => {
                if v != value {
                    apply(v);
                }
                ui.data_mut(|d| {
                    d.remove::<String>(typed);
                    d.remove::<bool>(bad);
                });
            }
            Err(_) if enter => {
                ui.data_mut(|d| d.insert_temp(bad, true));
                response.request_focus();
            }
            _ => ui.data_mut(|d| {
                d.remove::<String>(typed);
                d.remove::<bool>(bad);
            }),
        }
    }
    if ui.data(|d| d.get_temp::<bool>(bad)).unwrap_or(false) {
        ui.label(
            RichText::new("not a number")
                .color(theme.color.recipe.marked)
                .small(),
        );
    }
    response
}

/// What a value must be within, with its unit, in the secondary colour:
/// a guide beside the values, not one of them.
fn range_label(ui: &mut Ui, theme: &Theme, p: &ResolvedParam) {
    ui.label(RichText::new(range_text(p)).color(theme.color.text.secondary));
}

/// What a value must be within: the effective range of a float (D96),
/// the limits of a time, the options of a choice.
fn range_text(p: &ResolvedParam) -> String {
    match &p.kind {
        ParamKind::Choice { options } => options
            .iter()
            .map(|(o, t)| t.clone().unwrap_or(o.clone()))
            .collect::<Vec<_>>()
            .join(", "),
        ParamKind::Float { unit } => p.range.map_or(String::new(), |(lo, hi)| {
            let unit = unit.as_deref().map_or(String::new(), |u| format!(" {u}"));
            format!("{lo} to {hi}{unit}")
        }),
        ParamKind::Time => p
            .limits
            .map_or(String::new(), |(lo, hi)| format!("{lo} to {hi} s")),
    }
}

/// Every behavior that takes a recipe, as `<system>.<behavior>`, with its
/// shape.
fn recipe_behaviors(behaviors: &vc_config::ResolvedBehaviors) -> Vec<(String, &ResolvedShape)> {
    behaviors
        .owners
        .iter()
        .filter(|o| matches!(o.owner, Owner::System(_)))
        .flat_map(|o| {
            o.behaviors
                .iter()
                .filter_map(move |b| Some((format!("{}.{}", o.name, b.name), b.recipe.as_ref()?)))
        })
        .collect()
}

/// The shape of the behavior `file` is for, if it takes a recipe.
fn shape_of<'a>(gateway: &'a Gateway, file: &RecipeFile) -> Option<&'a ResolvedShape> {
    let behaviors = gateway.library()?.behaviors();
    recipe_behavior(behaviors, file.behavior()?).map(|(_, _, s)| s)
}

/// How many recipes are invalid, for the tab's title.
pub fn invalid_count(gateway: &Gateway) -> usize {
    gateway
        .recipes()
        .map_or(0, |r| r.recipes().iter().filter(|f| !f.is_valid()).count())
}
