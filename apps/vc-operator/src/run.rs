//! The Run tab in run mode (Goal 10, D107 to D111): the saved run screen
//! drawn on the grid, without its dots, its objects live. A button starts its behavior
//! through `run.start`, and while that behavior runs it is its Stop
//! (`run.stop`). A recipe's asked values are given in a table on the
//! object or in a window at the start (D111). Edit mode comes with steps
//! 10.7 and 10.8.

use std::collections::HashMap;

use eframe::egui::{
    self, Align2, Button, FontId, Label, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo,
};
use vc_api::IoDescription;
use vc_api::behavior::{BehaviorAction, BehaviorDescription, BehaviorId, Mode, Owner, RunStatus};
use vc_config::{
    Asked, AskedPlace, ButtonDef, Cell, ObjectKind, ObjectType, RunObject, RunScreen, VariableRow,
};
use vc_gateway::{EditError, Gateway, Session};
use vc_panel::PressureDisplay;
use vc_theme::Theme;

use crate::asked::{AskedValues, Prompt, count_text};
use crate::behaviors::{recipe_target, run_color, run_summary};
use crate::canvas::{Grid, paint_dots};
use crate::run_draft::{Corner, RunDraft};
use crate::run_edit::{Choices, default_size, new_kind};

/// What a press on the Run tab asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum RunAsk {
    Start {
        owner: Owner,
        behavior: BehaviorId,
        recipe: Option<String>,
        /// The asked values a person typed (D111).
        given: Vec<Asked>,
    },
    /// Abort or Retry the behavior running or held (Goal 11).
    Act {
        owner: Owner,
        behavior: BehaviorId,
        action: BehaviorAction,
    },
    /// Save the draft as the run screen (D113).
    Save(RunScreen),
}

/// What run mode keeps between frames.
#[derive(Default)]
pub struct Run {
    /// Each recipe selector's choice, by its place in the screen and its
    /// behavior. Kept until the application closes, never saved (D108).
    pub(crate) chosen: HashMap<(usize, String), String>,
    /// A start waiting for its "Start …?" (D108): the start and the
    /// button's text.
    pub(crate) confirming: Option<(RunAsk, String)>,
    /// The values in view in each recipe object's table, by its place in
    /// the screen: kept for the next run until the recipe is saved again,
    /// another is chosen, or the application closes (D111).
    pub(crate) values: HashMap<usize, AskedValues>,
    /// A start waiting in its asked-values window (D111).
    pub(crate) prompt: Option<(RunAsk, Prompt)>,
    /// Edit mode's draft (D113), while one is open.
    pub(crate) draft: Option<RunDraft>,
    /// Discard asks first when the draft has changes.
    pub(crate) discarding: bool,
    /// Where the pointer was pressed for the drag going on: egui forgets
    /// it on the frame the button is let go, when the drop is applied.
    pub(crate) drag_from: Option<egui::Pos2>,
    /// Why the last change in edit mode was not applied, or why a save
    /// was refused.
    pub(crate) note: Option<String>,
    /// The type the ribbon has armed: the next click on the canvas places
    /// one (D113).
    pub(crate) armed: Option<ObjectType>,
    /// A ribbon entry was dragged and let go this frame: placed where it
    /// was let go, if on the canvas.
    pub(crate) dropping: bool,
    /// Preview: the canvas as run mode will show it, the draft kept.
    pub(crate) preview: bool,
    /// A table with rows waiting for "Remove it?" (D113).
    pub(crate) removing: Option<usize>,
    /// While a drag goes on: the object and where it would land, for the
    /// panel's numbers (D113).
    pub(crate) live: Option<(usize, Cell, Cell)>,
    /// One cell's side on the canvas last drawn, for the panel's notes.
    pub(crate) cell: f32,
}

/// A behavior the run screen names, found in the tool.
struct Found<'a> {
    owner: Owner,
    /// Its owner's place in the description and the snapshot.
    o: usize,
    id: BehaviorId,
    behavior: &'a BehaviorDescription,
}

fn find<'a>(description: &'a IoDescription, name: &str) -> Option<Found<'a>> {
    let (owner, behavior) = name.split_once('.')?;
    let o = description.owners.iter().position(|x| x.name == owner)?;
    let described = &description.owners[o];
    let n = described
        .behaviors
        .iter()
        .position(|b| b.name == behavior)?;
    Some(Found {
        owner: described.owner,
        o,
        id: BehaviorId(u8::try_from(n).ok()?),
        behavior: &described.behaviors[n],
    })
}

/// The tool, or a system's title: `Tool`, `Chamber`.
fn owner_title(description: &IoDescription, o: usize) -> String {
    let Some(owner) = description.owners.get(o) else {
        return String::new();
    };
    match owner.owner {
        Owner::Tool => "Tool".to_owned(),
        Owner::System(n) => description
            .systems
            .get(usize::from(n))
            .map(|s| {
                if s.title.is_empty() {
                    &s.name
                } else {
                    &s.title
                }
            })
            .unwrap_or(&owner.name)
            .clone(),
    }
}

fn behavior_title(b: &BehaviorDescription) -> &str {
    b.title.as_deref().unwrap_or(&b.name)
}

impl Run {
    /// A draft is open: the tab reads "Run (editing)" (D113).
    pub fn editing(&self) -> bool {
        self.draft.is_some()
    }

    /// The draft, for the tests.
    #[cfg(test)]
    pub fn draft(&self) -> Option<&RunDraft> {
        self.draft.as_ref()
    }

    /// The gateway's answer to [`RunAsk::Save`]: the draft closes once it
    /// is saved, and stays open with the reason if not.
    pub fn saved(&mut self, result: Result<(), EditError>) {
        match result {
            Ok(()) => self.close(),
            Err(e) => self.note = Some(format!("not saved: {e}")),
        }
    }

    /// The tab: its top line, then the saved run screen with its objects
    /// live, or in edit mode the draft. Returns a start, a stop, or a
    /// save the person asked for.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
        pressure: PressureDisplay,
    ) -> Option<RunAsk> {
        let Some(file) = gateway.run_screen() else {
            ui.label("This tool has no run screen.");
            return None;
        };
        // In edit mode the ribbon is the app's bar across the tab, over
        // the panel too (D113); otherwise the tab's own top line.
        let mut asked = None;
        if !self.ribbon_shown() {
            self.top_line(ui, gateway, session, theme, file.screen());
        }
        let screen = match &self.draft {
            Some(draft) => draft.screen().clone(),
            None => {
                if let Some(problem) = file.problem() {
                    ui.label(
                        RichText::new(format!(
                            "The run screen {} is refused: {problem}",
                            file.path().display()
                        ))
                        .color(theme.color.error.text),
                    );
                    return asked;
                }
                match file.screen() {
                    Some(screen) => screen.clone(),
                    None => {
                        ui.label("The run screen is empty.");
                        return asked;
                    }
                }
            }
        };
        // Edit mode's canvas, unless the draft is being previewed as run
        // mode will show it (D113); either way nothing starts.
        let held = self.draft.is_some();
        let editing = held && !self.preview;
        let marks = gateway.run_screen_marks(&screen);
        let mark = |n: usize| {
            marks
                .iter()
                .find(|m| m.object == n)
                .map(|m| m.text.as_str())
        };
        let mut draw = |ui: &mut Ui, rect: Rect| {
            let canvas = ui.allocate_rect(rect, Sense::hover());
            canvas.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, "Run canvas"));
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, theme.radius.m, theme.color.viewport.background);
            let grid = Grid::fit(rect, screen.grid, theme.size.run_cell);
            // Dots for placing objects, in edit mode only (D107).
            if editing {
                paint_dots(&painter, grid, screen.grid, theme);
            }
            for (n, object) in screen.objects.iter().enumerate() {
                let place = Place {
                    rect: grid.rect(object.at, object.size).shrink(theme.space.xs),
                    cell: grid.cell,
                    inset: theme.space.xs,
                };
                let ctx = Ctx {
                    gateway,
                    session,
                    theme,
                    pressure,
                    mark: mark(n),
                    n,
                };
                let pressed = self.object(ui, &ctx, place, n, object);
                // In edit mode nothing starts or stops (D113).
                if !held && pressed.is_some() {
                    asked = pressed;
                }
            }
            self.cell = grid.cell;
            if editing {
                self.edit_canvas(ui, rect, grid, theme, &screen, gateway);
            }
        };
        // Text is the theme's and does not shrink: below the smallest
        // cell the canvas scrolls (D107).
        let space = ui.available_rect_before_wrap();
        if Grid::fit(space, screen.grid, 0.0).cell >= theme.size.run_cell {
            draw(ui, space);
        } else {
            ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                let size = Grid::needs(screen.grid, theme.size.run_cell);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                draw(ui, rect);
            });
        }
        if held {
            if editing {
                self.keys(ui);
            }
            self.remove_window(ui.ctx());
            return asked.or_else(|| self.discard(ui.ctx()));
        }
        if let Some(a) = asked {
            return Some(a);
        }
        if let Some(a) = self.confirm(ui.ctx()) {
            return Some(a);
        }
        self.prompt(ui.ctx(), gateway, theme)
    }

    /// The tab's top line. In run mode, Edit only, greyed with the level
    /// it needs. In edit mode, the ribbon; in Preview, a way back.
    fn top_line(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
        saved: Option<&RunScreen>,
    ) {
        ui.horizontal(|ui| {
            ui.set_min_height(theme.size.control_height);
            let Some(draft) = self.draft.as_mut() else {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can = gateway.check_run_screen_save(session);
                    let edit = ui
                        .add_enabled(can.is_ok(), Button::new("Edit"))
                        .on_disabled_hover_text(
                            can.err().map(|d| d.to_string()).unwrap_or_default(),
                        );
                    if edit.clicked() {
                        self.draft = Some(RunDraft::open(saved.cloned().unwrap_or_default()));
                        self.note = None;
                    }
                });
                return;
            };
            if self.preview {
                ui.label(RichText::new("Preview: the run screen as it will be").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("End preview").clicked() {
                        self.preview = false;
                    }
                });
                return;
            }
            let _ = draft;
        });
    }

    /// The ribbon (D113): one row of actions in three groups in a fixed
    /// order. Add, a type per entry; Edit, on the draft and the
    /// selection; and at the right end Draft, with the problems, Preview,
    /// Discard, and Save. Nothing is hidden: what cannot be used now is
    /// greyed with the reason. Each entry is an icon and a word, the word
    /// its accessible name.
    pub fn ribbon(&mut self, ui: &mut Ui, gateway: &Gateway, theme: &Theme) -> Option<RunAsk> {
        use crate::icons::RibbonIcon as I;
        let choices = Choices::of(gateway.description());
        let mut asked = None;
        let adds: Vec<(ObjectType, Result<ObjectKind, String>)> = ObjectType::ALL
            .into_iter()
            .map(|t| (t, new_kind(t, &choices, gateway)))
            .collect();
        // Add: in one row while the whole ribbon fits, else one "Add" menu
        // (D113). The ribbon never wraps or scrolls.
        let font = egui::TextStyle::Button.resolve(ui.style());
        let spacing = ui.spacing();
        let pad = spacing.button_padding.x * 2.0 + spacing.item_spacing.x * 2.0 + theme.size.icon;
        let width = |text: &str| {
            ui.ctx().fonts_mut(|f| {
                f.layout_no_wrap(text.to_owned(), font.clone(), theme.color.text.primary)
                    .size()
                    .x
            }) + pad
        };
        let add_width: f32 = ObjectType::ALL
            .into_iter()
            .map(|t| width(t.title_cap()))
            .sum();
        let rest: f32 = [
            "Undo",
            "Redo",
            "Duplicate",
            "Delete",
            "9 problems",
            "Preview",
            "Discard",
            "Save",
        ]
        .into_iter()
        .map(width)
        .sum();
        let in_row = ui.available_width() >= add_width + rest;
        if in_row {
            for (t, kind) in &adds {
                let why = kind.as_ref().err().cloned().unwrap_or_default();
                let response = ribbon_entry(
                    ui,
                    theme,
                    type_icon(*t),
                    t.title_cap(),
                    self.armed == Some(*t),
                    kind.is_ok(),
                    &why,
                    true,
                );
                if response.clicked() {
                    self.armed = if self.armed == Some(*t) {
                        None
                    } else {
                        Some(*t)
                    };
                }
                if response.drag_started() {
                    self.armed = Some(*t);
                }
                if response.drag_stopped() {
                    self.dropping = true;
                }
            }
        } else {
            ui.menu_button("Add", |ui| {
                for (t, kind) in &adds {
                    let why = kind.as_ref().err().cloned().unwrap_or_default();
                    let response = ribbon_entry(
                        ui,
                        theme,
                        type_icon(*t),
                        t.title_cap(),
                        self.armed == Some(*t),
                        kind.is_ok(),
                        &why,
                        false,
                    );
                    if response.clicked() {
                        self.armed = if self.armed == Some(*t) {
                            None
                        } else {
                            Some(*t)
                        };
                        ui.close();
                    }
                }
            });
        }
        ui.separator();
        let draft = self.draft.as_mut()?;
        let selected = draft.selected();
        let none = "nothing is selected";
        let entry = |ui: &mut Ui, icon: I, word: &str, enabled: bool, why: &str| {
            ribbon_entry(ui, theme, icon, word, false, enabled, why, false)
        };
        if entry(ui, I::Undo, "Undo", draft.can_undo(), "nothing to undo").clicked() {
            draft.undo();
        }
        if entry(ui, I::Redo, "Redo", draft.can_redo(), "nothing to redo").clicked() {
            draft.redo();
        }
        if entry(ui, I::Duplicate, "Duplicate", selected.is_some(), none).clicked()
            && let Some(n) = selected
            && let Err(p) = draft.duplicate(n)
        {
            self.note = Some(format!("not copied: {p}"));
        }
        let delete = entry(ui, I::Delete, "Delete", selected.is_some(), none).clicked();
        if let Some(note) = &self.note {
            ui.add(egui::Label::new(RichText::new(note).color(theme.color.error.text)).truncate());
        }
        let draft = self.draft.as_mut()?;
        let problems = gateway.run_screen_problems(draft.screen());
        let mut discard = false;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let why = problems.first().map(ToString::to_string);
            if entry(
                ui,
                I::Save,
                "Save",
                why.is_none(),
                why.as_deref().unwrap_or_default(),
            )
            .clicked()
            {
                asked = Some(RunAsk::Save(draft.screen().clone()));
            }
            discard = entry(ui, I::Discard, "Discard", true, "").clicked();
            if entry(ui, I::Preview, "Preview", true, "").clicked() {
                self.preview = true;
                self.armed = None;
            }
            match problems.len() {
                0 => {
                    ui.label(RichText::new("No problems").color(theme.color.text.secondary));
                }
                n => {
                    let list = problems
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("\n");
                    let text = if n == 1 {
                        "1 problem".to_owned()
                    } else {
                        format!("{n} problems")
                    };
                    ui.label(RichText::new(text).color(theme.color.error.text))
                        .on_hover_text(list);
                }
            }
        });
        if delete && let Some(n) = selected {
            self.delete(n);
        }
        // Discard asks first when there is something to lose.
        if discard {
            if self.draft.as_ref().is_some_and(RunDraft::changed) {
                self.discarding = true;
            } else {
                self.close();
            }
        }
        asked
    }

    /// The ribbon is drawn: a draft is open, and not in Preview.
    pub fn ribbon_shown(&self) -> bool {
        self.draft.is_some() && !self.preview
    }

    /// Close the draft and everything of edit mode.
    pub(crate) fn close(&mut self) {
        self.draft = None;
        self.note = None;
        self.armed = None;
        self.preview = false;
        self.removing = None;
        self.live = None;
    }

    /// Remove object `n`: at once, or for a table with rows after "Remove
    /// it?" (D113). Undo brings it back either way.
    pub(crate) fn delete(&mut self, n: usize) {
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        let table = matches!(
            draft.screen().objects.get(n).map(|o| &o.kind),
            Some(ObjectKind::Variables { rows }) if !rows.is_empty()
        );
        if table {
            self.removing = Some(n);
        } else if let Err(p) = draft.delete(n) {
            self.note = Some(p);
        }
    }

    /// "Remove the table?" for a table with rows.
    fn remove_window(&mut self, ctx: &egui::Context) {
        let Some(n) = self.removing else {
            return;
        };
        let rows = match self.draft.as_ref().and_then(|d| d.screen().objects.get(n)) {
            Some(RunObject {
                kind: ObjectKind::Variables { rows },
                ..
            }) => rows.len(),
            _ => {
                self.removing = None;
                return;
            }
        };
        egui::Window::new("Remove table")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let s = if rows == 1 { "" } else { "s" };
                ui.label(format!("Remove the variable table and its {rows} row{s}?"));
                ui.horizontal(|ui| {
                    if ui.button("Remove").clicked() {
                        if let Some(draft) = self.draft.as_mut()
                            && let Err(p) = draft.delete(n)
                        {
                            self.note = Some(p);
                        }
                        self.removing = None;
                    }
                    if ui.button("Keep").clicked() {
                        self.removing = None;
                    }
                });
            });
    }

    /// "Discard the changes?" when the draft has any (D113).
    fn discard(&mut self, ctx: &egui::Context) -> Option<RunAsk> {
        if !self.discarding {
            return None;
        }
        egui::Window::new("Discard changes")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("Discard the changes to the run screen?");
                ui.horizontal(|ui| {
                    if ui.button("Discard changes").clicked() {
                        self.close();
                        self.discarding = false;
                    }
                    if ui.button("Keep editing").clicked() {
                        self.discarding = false;
                    }
                });
            });
        None
    }

    /// Edit mode on the canvas (D113): a click selects, a drag moves by
    /// whole cells, a corner anchor resizes with the opposite corner
    /// staying. While dragging, an outline shows where the object will
    /// land, in the problem colour where it may not; letting go there
    /// puts it back.
    fn edit_canvas(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        grid: Grid,
        theme: &Theme,
        screen: &RunScreen,
        gateway: &Gateway,
    ) {
        let armed = self.armed;
        let dropping = std::mem::take(&mut self.dropping);
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        let mut note = None;
        let mut live = None;
        let background = ui.interact(rect, ui.scope_id().with("edit canvas"), Sense::click());
        if background.clicked() && armed.is_none() {
            draft.select(None);
        }
        let (press, pointer, hover) = ui.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.pointer.latest_pos(),
            )
        });
        // Where a drag would land, and whether it may.
        let mut outline: Option<(Rect, bool)> = None;
        // An armed type: an outline of its new object follows the pointer,
        // and a click on the canvas, or letting go of the entry dragged
        // there, places it (D113). Then the ribbon disarms and the new
        // object is selected.
        let mut placed_click = false;
        if let Some(t) = armed
            && let Ok(kind) = new_kind(t, &Choices::of(gateway.description()), gateway)
        {
            let min = kind.minimum();
            let want = default_size(t);
            let size = [want[0].max(min[0]), want[1].max(min[1])];
            let at = hover.filter(|p| rect.contains(*p)).map(|p| {
                let d = (p - grid.origin) / grid.cell;
                [d.x.floor().max(0.0) as u16, d.y.floor().max(0.0) as u16]
            });
            if let Some(at) = at {
                let problem = screen.place_problem(None, &kind, at, size);
                outline = Some((grid.rect(at, size), problem.is_none()));
                let clicked = ui.input(|i| i.pointer.primary_clicked());
                if clicked || dropping {
                    placed_click = true;
                    match draft.add(RunObject { at, size, kind }) {
                        Ok(_) => self.armed = None,
                        Err(p) => note = Some(format!("not placed: {p}")),
                    }
                }
            } else if dropping {
                // Let go off the canvas: nothing placed.
                self.armed = None;
            }
        }
        for (n, object) in screen.objects.iter().enumerate() {
            let r = grid.rect(object.at, object.size);
            let response = ui.interact(
                r,
                ui.scope_id().with(("edit object", n)),
                Sense::click_and_drag(),
            );
            let label = format!("object {} ({})", n + 1, object.kind.object_type().title());
            response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
            if armed.is_some() || placed_click {
                continue;
            }
            if response.clicked() || response.drag_started() {
                draft.select(Some(n));
            }
            if response.drag_started() {
                self.drag_from = press;
            }
            if !(response.dragged() || response.drag_stopped()) {
                continue;
            }
            let (Some(p0), Some(p)) = (self.drag_from.or(press), pointer) else {
                continue;
            };
            if response.drag_stopped() {
                self.drag_from = None;
            }
            let d = (p - p0) / grid.cell;
            let at = [
                i32::from(object.at[0]) + d.x.round() as i32,
                i32::from(object.at[1]) + d.y.round() as i32,
            ];
            let at = (u16::try_from(at[0]).ok(), u16::try_from(at[1]).ok());
            let problem = match at {
                (Some(x), Some(y)) => draft.place_problem(n, [x, y], object.size),
                _ => Some(format!(
                    "outside the grid of {} × {} cells",
                    screen.grid[0], screen.grid[1]
                )),
            };
            let shown = match at {
                (Some(x), Some(y)) => grid.rect([x, y], object.size),
                _ => r.translate(egui::vec2(d.x.round(), d.y.round()) * grid.cell),
            };
            if response.drag_stopped() {
                match (at, &problem) {
                    (_, Some(p)) => note = Some(format!("not moved: {p}")),
                    ((Some(x), Some(y)), None) => {
                        if let Err(p) = draft.place(n, [x, y], object.size) {
                            note = Some(format!("not moved: {p}"));
                        }
                    }
                    _ => {}
                }
            } else {
                outline = Some((shown, problem.is_none()));
                if let (Some(x), Some(y)) = at {
                    live = Some((n, [x, y], object.size));
                }
            }
        }
        // The selected object: its outline and its four anchors.
        if let Some(n) = draft.selected()
            && let Some(object) = screen.objects.get(n)
        {
            let r = grid.rect(object.at, object.size);
            ui.painter().rect_stroke(
                r,
                theme.radius.s,
                Stroke::new(theme.size.focus_width, theme.color.selection.border),
                StrokeKind::Outside,
            );
            for (k, corner) in Corner::ALL.into_iter().enumerate() {
                let [x, y] = corner.of(object.at, object.size);
                let center = grid.origin + egui::vec2(x as f32, y as f32) * grid.cell;
                let anchor = Rect::from_center_size(center, Vec2::splat(theme.size.run_anchor));
                let response =
                    ui.interact(anchor, ui.scope_id().with(("anchor", n, k)), Sense::drag());
                let label = format!("{corner:?} anchor");
                response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
                ui.painter()
                    .rect_filled(anchor, theme.radius.s, theme.color.selection.border);
                if !(response.dragged() || response.drag_stopped()) {
                    continue;
                }
                let Some(p) = pointer else {
                    continue;
                };
                let to = grid.nearest(p);
                let landing = draft.resized(n, corner, to);
                let problem = match landing {
                    Some((at, size)) => draft.place_problem(n, at, size),
                    None => {
                        let min = object.kind.minimum();
                        Some(format!(
                            "smaller than a {}'s {} × {} cells",
                            object.kind.object_type().title(),
                            min[0],
                            min[1]
                        ))
                    }
                };
                if response.drag_stopped() {
                    match (landing, problem) {
                        (_, Some(p)) => note = Some(format!("not resized: {p}")),
                        (Some((at, size)), None) => {
                            if let Err(p) = draft.place(n, at, size) {
                                note = Some(format!("not resized: {p}"));
                            }
                        }
                        (None, None) => {}
                    }
                } else if let Some((at, size)) = landing {
                    outline = Some((grid.rect(at, size), problem.is_none()));
                    live = Some((n, at, size));
                }
            }
        }
        // A selected selector with its values beside its list: the divider
        // between them, dragged to a grid line (D111).
        if let Some(n) = draft.selected()
            && let Some(object) = screen.objects.get(n)
            && let ObjectKind::RecipeSelect {
                button,
                asked: AskedPlace::Table,
                list,
            } = &object.kind
        {
            let r = grid.rect(object.at, object.size);
            let x = match list {
                Some(l) => grid.at([object.at[0] + l, object.at[1]]).x,
                None => r.center().x,
            };
            let handle = Rect::from_center_size(
                egui::pos2(x, r.center().y),
                egui::vec2(theme.size.run_anchor, r.height()),
            );
            let response = ui
                .interact(handle, ui.scope_id().with(("divider", n)), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, "Divider"));
            if response.hovered() || response.dragged() {
                ui.painter().line_segment(
                    [egui::pos2(x, r.top()), egui::pos2(x, r.bottom())],
                    Stroke::new(theme.size.focus_width, theme.color.selection.border),
                );
            }
            if (response.dragged() || response.drag_stopped())
                && let Some(p) = pointer
            {
                let to = grid.nearest(p)[0] - i32::from(object.at[0]);
                let wanted = u16::try_from(to).ok().map(|l| ObjectKind::RecipeSelect {
                    button: button.clone(),
                    asked: AskedPlace::Table,
                    list: Some(l),
                });
                let problem = match &wanted {
                    Some(ObjectKind::RecipeSelect { list: Some(l), .. })
                        if *l < vc_config::LIST_MIN =>
                    {
                        Some(format!(
                            "the list is at least {} cells wide",
                            vc_config::LIST_MIN
                        ))
                    }
                    Some(kind) => screen.place_problem(Some(n), kind, object.at, object.size),
                    None => Some(format!(
                        "the list is at least {} cells wide",
                        vc_config::LIST_MIN
                    )),
                };
                let at_x = grid.origin.x + (f32::from(object.at[0]) + to as f32) * grid.cell;
                if response.drag_stopped() {
                    match (wanted, problem) {
                        (_, Some(p)) => note = Some(format!("not changed: {p}")),
                        (Some(kind), None) => {
                            if let Err(p) = draft.set_kind(n, kind) {
                                note = Some(format!("not changed: {p}"));
                            }
                        }
                        (None, None) => {}
                    }
                } else {
                    let color = if problem.is_none() {
                        theme.color.selection.border
                    } else {
                        theme.color.error.border
                    };
                    ui.painter().line_segment(
                        [egui::pos2(at_x, r.top()), egui::pos2(at_x, r.bottom())],
                        Stroke::new(theme.size.focus_width, color),
                    );
                }
            }
        }
        if let Some((r, fits)) = outline {
            let color = if fits {
                theme.color.selection.border
            } else {
                theme.color.error.border
            };
            ui.painter().rect_stroke(
                r,
                theme.radius.s,
                Stroke::new(theme.size.focus_width, color),
                StrokeKind::Inside,
            );
        }
        if note.is_some() {
            self.note = note;
        }
        self.live = live;
    }

    /// Edit mode's keys (D113), unless a field has the keyboard: Esc
    /// clears the selection, the arrows move it a cell, Shift and the
    /// arrows grow or shrink it from the bottom right, Delete removes it,
    /// Ctrl+D copies it, Ctrl+Z and Ctrl+Y undo and redo.
    fn keys(&mut self, ui: &mut Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        use egui::{Key, Modifiers};
        let pressed = |ui: &mut Ui, m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        if pressed(ui, Modifiers::COMMAND, Key::Z) {
            draft.undo();
        }
        if pressed(ui, Modifiers::COMMAND, Key::Y)
            || pressed(ui, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
        {
            draft.redo();
        }
        if pressed(ui, Modifiers::NONE, Key::Escape) {
            if self.armed.is_some() {
                self.armed = None;
            } else {
                draft.select(None);
            }
        }
        let Some(n) = draft.selected() else {
            return;
        };
        let mut result = Ok(());
        for (key, dx, dy) in [
            (Key::ArrowLeft, -1, 0),
            (Key::ArrowRight, 1, 0),
            (Key::ArrowUp, 0, -1),
            (Key::ArrowDown, 0, 1),
        ] {
            if pressed(ui, Modifiers::SHIFT, key) {
                result = draft
                    .grow(n, dx, dy)
                    .map_err(|p| format!("not resized: {p}"));
            } else if pressed(ui, Modifiers::NONE, key) {
                result = draft
                    .nudge(n, dx, dy)
                    .map_err(|p| format!("not moved: {p}"));
            }
        }
        let delete = pressed(ui, Modifiers::NONE, Key::Delete)
            || pressed(ui, Modifiers::NONE, Key::Backspace);
        if pressed(ui, Modifiers::COMMAND, Key::D) {
            result = draft
                .duplicate(n)
                .map(|_| ())
                .map_err(|p| format!("not copied: {p}"));
        }
        match result {
            Ok(()) => {}
            Err(note) => self.note = Some(note),
        }
        if delete {
            self.delete(n);
        }
    }

    /// The asked-values window of a start (D111). Start sends what was
    /// typed in it; Cancel starts nothing.
    fn prompt(&mut self, ctx: &egui::Context, gateway: &Gateway, theme: &Theme) -> Option<RunAsk> {
        let (_, prompt) = self.prompt.as_mut()?;
        match prompt.show(ctx, gateway, theme)? {
            true => {
                let (mut ask, prompt) = self.prompt.take()?;
                if let RunAsk::Start { given, .. } = &mut ask {
                    *given = prompt.values.given();
                }
                Some(ask)
            }
            false => {
                self.prompt = None;
                None
            }
        }
    }

    /// What follows a press: an abort or a retry through "Abort …?" or
    /// "Retry …?" if the button has one; a start through its window, when
    /// its asked values are given in one and it has any; otherwise with
    /// the values of its table, through "Start …?" if the button has one.
    fn pressed(
        &mut self,
        gateway: &Gateway,
        def: &ButtonDef,
        place: Option<AskedPlace>,
        values: Option<&AskedValues>,
        (mut ask, text): (RunAsk, String),
    ) -> Option<RunAsk> {
        if let RunAsk::Act { action, .. } = &ask {
            let asks = match action {
                BehaviorAction::Abort => def.confirm_abort,
                BehaviorAction::Retry => def.confirm_retry,
                _ => false,
            };
            if asks {
                self.confirming = Some((ask, text));
                return None;
            }
            return Some(ask);
        }
        let RunAsk::Start { recipe, given, .. } = &mut ask else {
            return Some(ask);
        };
        match (place, recipe.as_deref()) {
            (Some(AskedPlace::Prompt), Some(recipe)) => {
                if let Some(values) = AskedValues::of(gateway, recipe)
                    && !values.rows.is_empty()
                {
                    let title = format!("Start {text}");
                    self.prompt = Some((ask, Prompt { title, values }));
                    return None;
                }
            }
            (Some(AskedPlace::Table), Some(_)) => {
                *given = values.map(AskedValues::given).unwrap_or_default();
            }
            _ => {}
        }
        if def.confirm {
            self.confirming = Some((ask, text));
            return None;
        }
        Some(ask)
    }

    /// The "Start …?" window of a button with `confirm` (D108), or
    /// "Abort …?" and "Retry …?" with `confirm_abort` and
    /// `confirm_retry` (Goal 11).
    fn confirm(&mut self, ctx: &egui::Context) -> Option<RunAsk> {
        let (ask, text) = self.confirming.as_ref()?;
        let verb = match ask {
            RunAsk::Act {
                action: BehaviorAction::Abort,
                ..
            } => "Abort",
            RunAsk::Act {
                action: BehaviorAction::Retry,
                ..
            } => "Retry",
            _ => "Start",
        };
        let question = format!("{verb} {text}?");
        let mut answer = None;
        egui::Window::new(verb)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(question);
                ui.horizontal(|ui| {
                    if ui.button(verb).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            Some(true) => self.confirming.take().map(|(a, _)| a),
            Some(false) => {
                self.confirming = None;
                None
            }
            None => None,
        }
    }

    fn object(
        &mut self,
        ui: &mut Ui,
        ctx: &Ctx<'_>,
        place: Place,
        n: usize,
        object: &RunObject,
    ) -> Option<RunAsk> {
        let gateway = ctx.gateway;
        let asked = object.kind.asked();
        let layout = Layout::of(object, place, ctx);
        let (def, recipe, face_top) = match &object.kind {
            ObjectKind::Button(b) => {
                let pressed = self.button(ui, ctx, layout.button, b, Face::Plain, None)?;
                return self.pressed(gateway, b, None, None, pressed);
            }
            ObjectKind::Variables { rows } => {
                variables(ui, ctx, place, rows);
                return None;
            }
            ObjectKind::Status { owner } => {
                status(ui, ctx, place, owner);
                return None;
            }
            ObjectKind::RecipeButton { button, recipe, .. } => {
                (button, Some(recipe.clone()), layout.button)
            }
            ObjectKind::RecipeSelect { button, .. } => {
                if layout.framed {
                    frame(
                        ui,
                        ctx,
                        place.rect,
                        &format!("Recipe selector {}", button.behavior),
                    );
                }
                let list = layout.list.unwrap_or(layout.button);
                let chosen = self.select(ui, ctx, list, n, button);
                (button, chosen, layout.button)
            }
        };
        // The values in view, while the object has a table.
        let values = match (asked, &recipe) {
            (Some(AskedPlace::Table), Some(r)) => {
                AskedValues::keep(self.values.remove(&n), gateway, r)
            }
            _ => None,
        };
        let problems = values
            .as_ref()
            .map(|v| v.problems(gateway))
            .unwrap_or_default();
        let face = match &object.kind {
            ObjectKind::RecipeButton { recipe, .. } => {
                Face::Recipe(recipe.as_str(), recipe_title(gateway, recipe))
            }
            _ => Face::Chosen(recipe.as_deref().map(|r| (r, recipe_title(gateway, r)))),
        };
        let why = problems.first().map(ToString::to_string);
        let pressed = self.button(ui, ctx, face_top, def, face, why);
        if let Some(table) = layout.table {
            let mut values = values;
            self.asked_table(
                ui,
                ctx,
                table,
                !layout.framed,
                n,
                def,
                recipe.is_some(),
                values.as_mut(),
                &problems,
            );
            let ask = pressed.and_then(|p| self.pressed(gateway, def, asked, values.as_ref(), p));
            if let Some(v) = values {
                self.values.insert(n, v);
            }
            return ask;
        }
        self.pressed(gateway, def, asked, None, pressed?)
    }

    /// A recipe object's table of asked values (D111): how many there
    /// are, then a row each. While its behavior runs on that recipe, the
    /// table is locked and shows what the run was started with.
    #[allow(clippy::too_many_arguments)]
    fn asked_table(
        &mut self,
        ui: &mut Ui,
        ctx: &Ctx<'_>,
        rect: Rect,
        framed: bool,
        n: usize,
        def: &ButtonDef,
        chosen: bool,
        values: Option<&mut AskedValues>,
        problems: &[vc_config::RecipeProblem],
    ) {
        let theme = ctx.theme;
        let gateway = ctx.gateway;
        // In a frame of its own, or inside its object's.
        let (color, inner) = if framed {
            let color = frame(ui, ctx, rect, &format!("Asked values {}", def.behavior));
            (color, rect.shrink(theme.space.s))
        } else {
            let color = match ctx.mark {
                Some(_) => theme.color.text.disabled,
                None => theme.color.text.primary,
            };
            (color, rect)
        };
        let heading = Rect::from_min_size(
            inner.min,
            Vec2::new(inner.width(), ctx.theme.size.control_height),
        );
        let Some(values) = values else {
            let text = if chosen {
                "This recipe cannot be read."
            } else {
                "Choose a recipe to see its asked values."
            };
            text_in(
                ui,
                heading,
                RichText::new(text).color(theme.color.text.secondary),
            );
            return;
        };
        if values.rows.is_empty() {
            text_in(
                ui,
                heading,
                RichText::new("No values are asked at run.").color(theme.color.text.secondary),
            );
            return;
        }
        bold_in(ui, theme, heading, &count_text(values.rows.len()), color);
        // Locked on what the run was started with, while it runs.
        let ran = find(gateway.description(), &def.behavior).and_then(|f| {
            let s = gateway.snapshot().owners.get(f.o)?;
            let running = s.run.is_active() && s.behavior == Some(f.id);
            let run = gateway.running_recipe(f.o).filter(|_| running)?;
            (run.name == values.recipe).then_some(run.asked.as_slice())
        });
        let mut rows = inner;
        rows.set_top(heading.bottom());
        let id = ui.make_persistent_id(("run asked values", n));
        ui.scope_builder(UiBuilder::new().max_rect(rows), |ui| {
            ui.set_clip_rect(rows.intersect(ui.clip_rect()));
            crate::asked::table(ui, theme, id, values, problems, ran);
        });
    }

    /// One of the three buttons. While its behavior runs it is that
    /// behavior's Abort (D110, Goal 11), greyed with why for one that
    /// cannot be interrupted; while it is held, Retry above Abort; while
    /// its `on_abort` runs, a greyed Aborting. Otherwise its start, greyed
    /// with why not.
    fn button(
        &mut self,
        ui: &mut Ui,
        ctx: &Ctx<'_>,
        rect: Rect,
        def: &ButtonDef,
        face: Face<'_>,
        asked: Option<String>,
    ) -> Option<(RunAsk, String)> {
        let gateway = ctx.gateway;
        let description = gateway.description();
        let found = find(description, &def.behavior);
        let text = def.text.clone().unwrap_or_else(|| match &found {
            Some(f) => behavior_title(f.behavior).to_owned(),
            None => def.behavior.clone(),
        });
        let status = found
            .as_ref()
            .and_then(|f| gateway.snapshot().owners.get(f.o).copied());
        // Its own behavior's run, while it is running, held, or aborting.
        let own = match (&found, status) {
            (Some(f), Some(s)) if s.run.is_active() && s.behavior == Some(f.id) => Some(s.run),
            _ => None,
        };
        // A tool button whose run has a system behavior it started held:
        // the button answers that hold, Retry above an Abort of that
        // behavior alone, so the tool's tree goes on (Goal 11 step 11.13).
        let child = match (&found, own) {
            (Some(f), Some(RunStatus::Running)) if f.owner == Owner::Tool => held_child(gateway),
            _ => None,
        };
        let recipe = match &face {
            Face::Plain => None,
            Face::Recipe(name, _) | Face::Chosen(Some((name, _))) => Some(*name),
            Face::Chosen(None) => None,
        };
        let theme = ctx.theme;
        let act = |action: BehaviorAction, verb: &str| {
            let f = found.as_ref()?;
            let check = gateway.check_run_act(ctx.session, f.owner, f.id, action);
            let ask = RunAsk::Act {
                owner: f.owner,
                behavior: f.id,
                action,
            };
            Some(Part {
                label: format!("{verb} {text}"),
                ask: Some(ask),
                why: check.err().map(|d| d.to_string()),
            })
        };
        let faces: Vec<Part> = match (&found, own) {
            _ if child.is_some() => {
                let c = child.as_ref()?;
                [BehaviorAction::Retry, BehaviorAction::Abort]
                    .into_iter()
                    .map(|action| Part {
                        label: format!("{} {}", verb(action), c.title),
                        ask: Some(RunAsk::Act {
                            owner: c.owner,
                            behavior: c.behavior,
                            action,
                        }),
                        why: gateway
                            .check_run_act(ctx.session, c.owner, c.behavior, action)
                            .err()
                            .map(|d| d.to_string()),
                    })
                    .collect()
            }
            (None, _) => vec![Part {
                label: text.clone(),
                ask: None,
                why: ctx.mark.map(str::to_owned),
            }],
            (Some(_), Some(RunStatus::Held)) => [
                act(BehaviorAction::Retry, "Retry"),
                act(BehaviorAction::Abort, "Abort"),
            ]
            .into_iter()
            .flatten()
            .collect(),
            (Some(_), Some(RunStatus::Aborting)) => vec![Part {
                label: format!("Aborting {text}"),
                ask: None,
                why: Some("its on_abort is bringing it to rest".to_owned()),
            }],
            (Some(_), Some(_)) => act(BehaviorAction::Abort, "Abort").into_iter().collect(),
            (Some(f), None) => {
                let busy = status.filter(|s| s.run.is_active()).and_then(|s| {
                    let other = description.owners[f.o]
                        .behaviors
                        .get(usize::from(s.behavior?.0))?;
                    Some(format!(
                        "{} is running {}",
                        owner_title(description, f.o),
                        behavior_title(other)
                    ))
                });
                let why = match (ctx.mark, &face, busy) {
                    (Some(mark), _, _) => Some(mark.to_owned()),
                    (_, Face::Chosen(None), _) => Some("choose a recipe".to_owned()),
                    (_, _, Some(busy)) => Some(busy),
                    // A value in its table is out of range (D111).
                    _ if asked.is_some() => asked,
                    _ => gateway
                        .check_run_start(ctx.session, f.owner, f.id, recipe)
                        .err()
                        .map(|d| d.to_string()),
                };
                let ask = RunAsk::Start {
                    owner: f.owner,
                    behavior: f.id,
                    recipe: recipe.map(str::to_owned),
                    given: Vec::new(),
                };
                vec![Part {
                    label: text.clone(),
                    ask: Some(ask),
                    why,
                }]
            }
        };
        // While held: why, the retries left, and the time counted, on
        // hover (Goal 11); the status line says it too.
        let held = match &child {
            Some(c) => c.detail.clone(),
            None => (own == Some(RunStatus::Held))
                .then(|| {
                    let f = found.as_ref()?;
                    vc_gateway::log::run_detail(description, f.behavior, status.as_ref()?)
                })
                .flatten(),
        };
        let sub = match (&face, faces.len()) {
            (_, 2..) => None,
            (Face::Plain, _) => None,
            (Face::Recipe(_, title) | Face::Chosen(Some((_, title))), _) => Some(title.as_str()),
            (Face::Chosen(None), _) => Some("choose a recipe"),
        };
        // Stacked, each its share of the height (Goal 11: a button is
        // at least two cells tall).
        let share = rect.height() / faces.len().max(1) as f32;
        let gap = if faces.len() > 1 { theme.space.xs } else { 0.0 };
        let mut pressed = None;
        for (k, f) in faces.into_iter().enumerate() {
            let mut part = rect;
            part.set_top(rect.top() + share * k as f32);
            part.set_height(share - gap);
            let font = if k > 0 || gap > 0.0 {
                theme.font.body
            } else {
                theme.font.heading
            };
            let button = Button::new(RichText::new(&f.label).size(font))
                .min_size(part.size())
                .truncate();
            // Centred: a button lines its text up by the layout around it.
            let centred = egui::Layout::centered_and_justified(egui::Direction::TopDown);
            ui.scope_builder(UiBuilder::new().max_rect(part).layout(centred), |ui| {
                // A button that can be pressed is in the accent colour; one
                // greyed with why stays a plain control (Goal 14).
                if f.why.is_none() {
                    let accent = &theme.color.accent;
                    let widgets = &mut ui.visuals_mut().widgets;
                    for (w, fill) in [
                        (&mut widgets.inactive, accent.default),
                        (&mut widgets.hovered, accent.hovered),
                        (&mut widgets.active, accent.pressed),
                    ] {
                        w.weak_bg_fill = fill;
                        w.bg_fill = fill;
                        w.fg_stroke.color = theme.color.text.on_accent;
                    }
                }
                let mut response = ui
                    .add_enabled(f.why.is_none(), button)
                    .on_disabled_hover_text(f.why.clone().unwrap_or_default());
                if let Some(held) = &held {
                    response = response.on_hover_text(held);
                }
                if response.clicked() {
                    pressed = f.ask.clone();
                }
            });
        }
        if let Some(sub) = sub {
            let at = rect.center_bottom() - Vec2::Y * theme.space.xs;
            ui.painter().text(
                at,
                Align2::CENTER_BOTTOM,
                sub,
                FontId::proportional(theme.font.small),
                theme.color.text.secondary,
            );
        }
        // A held system behavior's Abort or Retry asks about that one.
        let subject = child.map_or(text, |c| c.title);
        pressed.map(|a| (a, subject))
    }

    /// A recipe selector: its button on the left, the list of its
    /// behavior's recipes on the right (D108). Nothing is chosen until a
    /// person chooses; while the behavior runs, the list is locked on the
    /// recipe running.
    fn select(
        &mut self,
        ui: &mut Ui,
        ctx: &Ctx<'_>,
        right: Rect,
        n: usize,
        def: &ButtonDef,
    ) -> Option<String> {
        let gateway = ctx.gateway;
        let description = gateway.description();
        let key = (n, def.behavior.clone());
        let found = find(description, &def.behavior);
        let running = found.as_ref().and_then(|f| {
            let s = gateway.snapshot().owners.get(f.o)?;
            (s.run.is_active() && s.behavior == Some(f.id))
                .then(|| gateway.running_recipe(f.o).map(|r| r.name.clone()))
                .flatten()
        });
        let target = found.as_ref().and_then(|f| {
            let owner = description.owners.get(f.o)?;
            recipe_target(description, owner, f.behavior)
        });
        let files: Vec<&vc_gateway::RecipeFile> = match (gateway.recipes(), &target) {
            (Some(r), Some(t)) => r.for_behavior(t).collect(),
            _ => Vec::new(),
        };
        let shown = running.clone().or_else(|| self.chosen.get(&key).cloned());
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            ui.add_enabled_ui(running.is_none() && ctx.mark.is_none(), |ui| {
                egui::ComboBox::from_id_salt(("run recipe list", n))
                    .width(right.width())
                    .truncate()
                    .selected_text(shown.clone().unwrap_or_else(|| "choose a recipe".into()))
                    .show_ui(ui, |ui| {
                        if files.is_empty() {
                            ui.label("No recipes for this behavior.");
                        }
                        for file in &files {
                            let picked = shown.as_deref() == Some(file.name.as_str());
                            let response = ui.add_enabled(
                                file.is_valid(),
                                Button::selectable(picked, &file.name),
                            );
                            let response = response.on_disabled_hover_text(file.problem());
                            if response.clicked() {
                                self.chosen.insert(key.clone(), file.name.clone());
                            }
                        }
                    });
            });
        });
        // Only a recipe it lists: one deleted since is chosen no more.
        shown.filter(|name| files.iter().any(|f| f.name == *name))
    }
}

/// A ribbon entry's icon for a type.
fn type_icon(t: ObjectType) -> crate::icons::RibbonIcon {
    use crate::icons::RibbonIcon as I;
    match t {
        ObjectType::Button => I::Button,
        ObjectType::RecipeButton => I::RecipeButton,
        ObjectType::RecipeSelect => I::RecipeSelect,
        ObjectType::Variables => I::Variables,
        ObjectType::Status => I::Status,
    }
}

/// A ribbon entry (D113): a painted icon and a word, the word its
/// accessible name; greyed with `why` when it cannot be used now.
/// `selected` for an armed type; `drag` lets an Add entry be dragged
/// onto the canvas.
#[allow(clippy::too_many_arguments)]
fn ribbon_entry(
    ui: &mut Ui,
    theme: &Theme,
    icon: crate::icons::RibbonIcon,
    word: &str,
    selected: bool,
    enabled: bool,
    why: &str,
    drag: bool,
) -> egui::Response {
    let salt = egui::IdSalt::new(("ribbon icon", word));
    let mut button = Button::new((egui::Atom::custom(salt, Vec2::splat(theme.size.icon)), word))
        .selected(selected);
    if drag {
        button = button.sense(Sense::click_and_drag());
    }
    let shown = ui.add_enabled_ui(enabled, |ui| button.atom_ui(ui)).inner;
    let color = if enabled {
        theme.color.control.text
    } else {
        theme.color.text.disabled
    };
    if let Some(r) = shown.rect(salt) {
        crate::icons::paint_ribbon_icon(ui.painter(), r, icon, color, theme);
    }
    shown.response.on_disabled_hover_text(why)
}

/// Where a selector's list column ends and its asked values begin, on
/// the grid line `list` cells from its left; `None` for one split half
/// and half, or with no values beside its list.
fn divider(object: &RunObject, place: Place) -> Option<f32> {
    match object.kind {
        ObjectKind::RecipeSelect {
            asked: AskedPlace::Table,
            list: Some(list),
            ..
        } => Some(place.rect.left() - place.inset + f32::from(list) * place.cell),
        _ => None,
    }
}

/// Where the parts of a button object go.
struct Layout {
    button: Rect,
    /// A selector's list.
    list: Option<Rect>,
    /// The asked values on the object.
    table: Option<Rect>,
    /// The parts share one frame, and the table has none of its own.
    framed: bool,
}

impl Layout {
    fn of(object: &RunObject, place: Place, ctx: &Ctx<'_>) -> Self {
        let theme = ctx.theme;
        let rect = place.rect;
        let gap = theme.space.s;
        let select = matches!(object.kind, ObjectKind::RecipeSelect { .. });
        match (select, object.kind.asked()) {
            // A selector: one frame, its list at the top left and its
            // button under it filling the rest of the height, both as wide
            // as the selector, or with its asked values on the object half
            // of it, the values in the other half (D108, D111). Laid out
            // from its own size only.
            (true, asked) => {
                let table = asked == Some(AskedPlace::Table);
                let inner = rect.shrink(gap);
                let left = match (table, divider(object, place)) {
                    (true, Some(x)) => x - gap / 2.0 - inner.left(),
                    (true, None) => (inner.width() - gap) / 2.0,
                    (false, _) => inner.width(),
                }
                .max(0.0);
                let list_height = theme.size.control_height.min(inner.height());
                let list = Rect::from_min_size(inner.min, Vec2::new(left, list_height));
                let top = list.bottom() + gap;
                let button = Rect::from_min_max(
                    egui::pos2(inner.left(), top.min(inner.bottom())),
                    egui::pos2(inner.left() + left, inner.bottom()),
                );
                let mut values = inner;
                values.set_left(inner.left() + left + gap);
                Layout {
                    button,
                    list: Some(list),
                    table: table.then_some(values),
                    framed: true,
                }
            }
            // A recipe button's values under it: two rows and more.
            (false, Some(AskedPlace::Table)) => {
                let rows = f32::from(object.size[1].saturating_sub(2).max(1));
                let mut button = rect;
                button.set_height((rows * place.cell - theme.space.xs * 2.0).max(place.cell / 2.0));
                let mut table = rect;
                table.set_top(button.bottom() + theme.space.xs);
                Layout {
                    button,
                    list: None,
                    table: Some(table),
                    framed: false,
                }
            }
            _ => Layout {
                button: rect,
                list: None,
                table: None,
                framed: false,
            },
        }
    }
}

/// One button of an object: its words, what it asks, and why it cannot.
struct Part {
    label: String,
    ask: Option<RunAsk>,
    why: Option<String>,
}

/// A system behavior that a `run` node of the tool started and that is
/// Held, which the tool's button answers (Goal 11 step 11.13).
struct HeldChild {
    owner: Owner,
    behavior: BehaviorId,
    title: String,
    /// Why it is held, the retries left, and the time counted.
    detail: Option<String>,
}

fn held_child(gateway: &Gateway) -> Option<HeldChild> {
    let description = gateway.description();
    description.owners.iter().enumerate().find_map(|(n, o)| {
        let s = gateway.snapshot().owners.get(n)?;
        if o.owner == Owner::Tool || !s.from_tool || s.run != RunStatus::Held {
            return None;
        }
        let behavior = s.behavior?;
        let b = o.behaviors.get(usize::from(behavior.0))?;
        Some(HeldChild {
            owner: o.owner,
            behavior,
            title: behavior_title(b).to_owned(),
            detail: vc_gateway::log::run_detail(description, b, s),
        })
    })
}

fn verb(action: BehaviorAction) -> &'static str {
    match action {
        BehaviorAction::Retry => "Retry",
        BehaviorAction::Abort => "Abort",
        BehaviorAction::Halt => "Halt",
        _ => "Start",
    }
}

/// A recipe's title, or its name.
fn recipe_title(gateway: &Gateway, recipe: &str) -> String {
    gateway
        .recipes()
        .and_then(|r| r.get(recipe))
        .and_then(|f| f.def.as_ref()?.title.clone())
        .unwrap_or_else(|| recipe.to_owned())
}

/// What a button shows under its text.
enum Face<'a> {
    /// A behavior button: nothing.
    Plain,
    /// A recipe button: its recipe's name and title.
    Recipe(&'a str, String),
    /// A recipe selector: the recipe chosen, if one is.
    Chosen(Option<(&'a str, String)>),
}

/// Where an object is drawn.
#[derive(Clone, Copy)]
struct Place {
    rect: Rect,
    /// One cell, in points.
    cell: f32,
    /// How far `rect` is drawn inside the object's cells.
    inset: f32,
}

/// What every object is drawn with.
struct Ctx<'a> {
    gateway: &'a Gateway,
    session: &'a Session,
    theme: &'a Theme,
    pressure: PressureDisplay,
    /// The object's mark, if its names do not match the tool (D107).
    mark: Option<&'a str>,
    /// Its place in the screen's list.
    n: usize,
}

/// The frame of a table or a status line, and the colour of its text:
/// greyed for a marked object, which says why on hover.
fn frame(ui: &mut Ui, ctx: &Ctx<'_>, rect: Rect, label: &str) -> egui::Color32 {
    let theme = ctx.theme;
    let painter = ui.painter();
    painter.rect_filled(rect, theme.radius.s, theme.color.panel.raised);
    painter.rect_stroke(
        rect,
        theme.radius.s,
        Stroke::new(theme.size.border_width, theme.color.border.default),
        StrokeKind::Inside,
    );
    let response = ui.interact(
        rect,
        ui.scope_id().with(("run object", ctx.n)),
        Sense::hover(),
    );
    let described = match ctx.mark {
        Some(mark) => format!("{label} ({mark})"),
        None => label.to_owned(),
    };
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Group, true, &described));
    match ctx.mark {
        Some(mark) => {
            response.on_hover_text(mark);
            theme.color.text.disabled
        }
        None => theme.color.text.primary,
    }
}

/// Text in `rect`, cut with "…" and given in full on hover.
fn text_in(ui: &mut Ui, rect: Rect, text: RichText) {
    ui.put(rect, Label::new(text).truncate());
}

/// A heading in `rect`, drawn bold: egui has no bold face, so the text
/// is drawn twice, a border's width apart.
fn bold_in(ui: &mut Ui, theme: &Theme, rect: Rect, text: &str, color: egui::Color32) {
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        let label = Label::new(RichText::new(text).color(color)).truncate();
        let (at, galley, response) = label.layout_in_ui(ui);
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, text));
        let painter = ui.painter();
        painter.galley(at, galley.clone(), color);
        painter.galley(at + Vec2::X * theme.size.border_width, galley, color);
    });
}

/// A variable table: Name, Setpoint, Readback, a row of cells each
/// (D112). Read only.
fn variables(ui: &mut Ui, ctx: &Ctx<'_>, place: Place, rows: &[VariableRow]) {
    let rect = place.rect;
    let color = frame(ui, ctx, rect, "Variables");
    let theme = ctx.theme;
    let description = ctx.gateway.description();
    let snapshot = ctx.gateway.snapshot();
    let pad = theme.space.s;
    let column = (rect.width() - pad * 2.0) / 3.0;
    let line = |row: usize, col: usize| {
        let row = f32::from(u16::try_from(row).unwrap_or(u16::MAX));
        let col = f32::from(u16::try_from(col).unwrap_or(u16::MAX));
        Rect::from_min_size(
            rect.min + Vec2::new(pad + col * column, row * place.cell),
            Vec2::new(column, place.cell),
        )
    };
    for (c, heading) in ["Name", "Setpoint", "Readback"].into_iter().enumerate() {
        bold_in(ui, theme, line(0, c), heading, color);
    }
    let value = |name: &Option<String>| -> String {
        let Some(name) = name else {
            return "—".to_owned();
        };
        let Some((device, reading)) = description.variable(name) else {
            return "—".to_owned();
        };
        match (
            snapshot.devices.get(device.index()),
            description.devices.get(device.index()),
        ) {
            (Some(status), Some(d)) => {
                vc_panel::reading_text(status, reading, &d.unit, ctx.pressure)
            }
            _ => "—".to_owned(),
        }
    };
    for (r, row) in rows.iter().enumerate() {
        // Every other row on the stripe, across the whole object.
        if r % 2 == 1 {
            let band = line(r + 1, 0);
            // Inside the frame's border, which is drawn inside `rect`.
            let inside = rect.shrink(theme.size.border_width);
            let band = Rect::from_x_y_ranges(inside.x_range(), band.y_range()).intersect(inside);
            ui.painter()
                .rect_filled(band, theme.radius.none, theme.color.table.stripe);
        }
        text_in(ui, line(r + 1, 0), RichText::new(&row.name).color(color));
        text_in(
            ui,
            line(r + 1, 1),
            RichText::new(value(&row.setpoint)).color(color),
        );
        text_in(
            ui,
            line(r + 1, 2),
            RichText::new(value(&row.readback)).color(color),
        );
    }
    // The border again, over a striped last row's corners.
    ui.painter().rect_stroke(
        rect,
        theme.radius.s,
        Stroke::new(theme.size.border_width, theme.color.border.default),
        StrokeKind::Inside,
    );
}

/// A status line (D108): the owner, its state, a system's mode, and what
/// it runs as the Manual tab draws it. On a second row of cells, if it
/// has one, the run goes under the state.
fn status(ui: &mut Ui, ctx: &Ctx<'_>, place: Place, owner: &str) {
    let rect = place.rect;
    let gateway = ctx.gateway;
    let description = gateway.description();
    let o = description.owners.iter().position(|x| x.name == owner);
    let title = o.map_or_else(|| owner.to_owned(), |o| owner_title(description, o));
    let color = frame(ui, ctx, rect, &format!("Status {owner}"));
    let pad = ctx.theme.space.s;
    let inner = rect.shrink2(Vec2::X * pad);
    let (Some(o), None) = (o, ctx.mark) else {
        text_in(ui, inner, RichText::new(title).color(color));
        return;
    };
    let Some(status) = gateway.snapshot().owners.get(o) else {
        return;
    };
    let state = status
        .state
        .and_then(|s| description.owners[o].states.get(usize::from(s.0)))
        .map_or("unknown", String::as_str);
    let mut head = format!("{title}: {state}");
    if let Owner::System(_) = description.owners[o].owner {
        head.push_str(match status.mode {
            Mode::Manual => " · Manual",
            Mode::Behavior => " · Behavior",
        });
    }
    let run = run_summary(gateway, o);
    let two_rows = rect.height() >= place.cell * 1.5;
    let row = |n: f32| {
        Rect::from_min_size(
            inner.min + Vec2::Y * (n * place.cell),
            Vec2::new(inner.width(), place.cell.min(inner.height())),
        )
    };
    match run {
        Some(run) if two_rows => {
            text_in(ui, row(0.0), RichText::new(head).strong().color(color));
            let text = format!("{}: {}", run.title, run.text);
            text_in(
                ui,
                row(1.0),
                RichText::new(text).color(run_color(run.run, ctx.theme)),
            );
        }
        Some(run) => {
            let mut job = egui::text::LayoutJob::default();
            let font = egui::TextStyle::Body.resolve(ui.style());
            job.append(&head, 0.0, egui::TextFormat::simple(font.clone(), color));
            job.append(
                &format!(" · {}: {}", run.title, run.text),
                0.0,
                egui::TextFormat::simple(font, run_color(run.run, ctx.theme)),
            );
            ui.put(row(0.0), Label::new(job).truncate());
        }
        None => text_in(ui, row(0.0), RichText::new(head).strong().color(color)),
    }
}
