//! The Manual tab's edit mode (Goal 14, D154): the layout editor. Edit
//! is on the tab's top line at `layout.save`; the ribbon is the shared
//! one (D152), with Add (Rectangle, Text, and a Device menu of the
//! system's devices with no place), Edit (Undo, Redo, Duplicate, Delete,
//! Rotate), and Draft. On the canvas a click selects and never commands,
//! a drag moves by whole cells, and a rectangle's corner anchor resizes
//! it. Icons and readings stay live. While dragging an outline shows
//! where the thing will land, in the problem colour where it may not;
//! letting go there puts it back. Nothing is nudged (D113).

use eframe::egui::{self, Align2, Pos2, Rect, RichText, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};
use vc_config::Cell;
use vc_gateway::{EditError, Gateway, Session};
use vc_theme::Theme;

use crate::layout_draft::{Drawn, Item, LayoutDraft, NEW_RECT, New, next_vertex};
use crate::manual::{CanvasView, Hit, Manual};
use crate::ribbon;
use crate::run_draft::Corner;

/// What edit mode keeps between frames.
pub(crate) struct LayoutEdit {
    pub draft: LayoutDraft,
    /// What the ribbon has armed: the next click on the canvas places it.
    pub armed: Option<New>,
    /// Preview: the canvas as the Manual tab will draw it, the draft kept.
    pub preview: bool,
    /// Why the last change was not applied, or why a save was refused.
    pub note: Option<String>,
    /// Discard asks first when the draft has changes.
    pub discarding: bool,
    /// Where the pointer was pressed for the drag going on: egui forgets
    /// it on the frame the button is let go, when the drop is applied.
    pub drag_from: Option<Pos2>,
    /// The vertices of a line being drawn, while Line is armed.
    pub drawing: Vec<Cell>,
    /// The selected vertex: line `n`'s vertex `k`, while that line is
    /// selected.
    pub vertex: Option<(usize, usize)>,
}

impl LayoutEdit {
    /// The selected vertex, if its line is the selection.
    fn vertex(&self, s: usize) -> Option<(usize, usize)> {
        let (n, k) = self.vertex?;
        let points = self.draft.points(s, n)?;
        (self.draft.selected(s) == Some(Item::Shape(n)) && k < points.len()).then_some((n, k))
    }

    /// End the line being drawn: added and selected if it has two
    /// vertices; Line is disarmed either way.
    fn finish_line(&mut self, s: usize) -> Option<String> {
        let points = std::mem::take(&mut self.drawing);
        self.armed = None;
        if points.is_empty() {
            return None;
        }
        self.draft
            .add_line(s, points)
            .err()
            .map(|p| format!("not drawn: {p}"))
    }
}

impl Manual {
    /// A draft of the layout is open: the tab reads "Manual (editing)".
    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }

    /// The draft, for the tests.
    #[cfg(test)]
    pub fn draft(&self) -> Option<&LayoutDraft> {
        self.edit.as_ref().map(|e| &e.draft)
    }

    /// The ribbon is drawn: a draft is open, and not in Preview.
    pub fn ribbon_shown(&self) -> bool {
        self.edit.as_ref().is_some_and(|e| !e.preview)
    }

    /// The gateway's answer to a save: the draft closes once it is saved,
    /// and stays open with the reason if not.
    pub fn saved(&mut self, result: Result<(), EditError>) {
        match result {
            Ok(()) => self.edit = None,
            Err(e) => {
                if let Some(edit) = self.edit.as_mut() {
                    edit.note = Some(format!("not saved: {e}"));
                }
            }
        }
    }

    /// The right end of the subtabs' line: Edit, greyed with the level it
    /// needs; in Preview, a way back.
    pub(crate) fn top_line(&mut self, ui: &mut Ui, gateway: &Gateway, session: &Session) {
        ui.with_layout(
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| match self.edit.as_mut() {
                None => {
                    let can = gateway.check_layout_save(session);
                    let edit = ui
                        .add_enabled(can.is_ok(), egui::Button::new("Edit"))
                        .on_disabled_hover_text(
                            can.err().map(|d| d.to_string()).unwrap_or_default(),
                        );
                    if edit.clicked()
                        && let Some(file) = gateway.layout()
                    {
                        self.edit = Some(LayoutEdit {
                            draft: LayoutDraft::open(file.def(), file.layout(), file.devices()),
                            armed: None,
                            preview: false,
                            note: None,
                            discarding: false,
                            drag_from: None,
                            drawing: Vec::new(),
                            vertex: None,
                        });
                    }
                }
                Some(edit) if edit.preview => {
                    if ui.button("End preview").clicked() {
                        edit.preview = false;
                    }
                    ui.label(RichText::new("Preview: the layout as it will be").strong());
                }
                Some(_) => {}
            },
        );
    }

    /// The ribbon (D152, D154). Returns the layout to save when Save is
    /// pressed.
    pub fn ribbon(&mut self, ui: &mut Ui, theme: &Theme) -> Option<vc_config::LayoutDef> {
        use crate::icons::RibbonIcon as I;
        let s = self.system;
        let edit = self.edit.as_mut()?;
        let adds = [
            ribbon::AddEntry {
                kind: New::Line,
                icon: I::Line,
                word: "Line".to_owned(),
                why: None,
            },
            ribbon::AddEntry {
                kind: New::Rect,
                icon: I::Rectangle,
                word: "Rectangle".to_owned(),
                why: None,
            },
            ribbon::AddEntry {
                kind: New::Text,
                icon: I::Text,
                word: "Text".to_owned(),
                why: None,
            },
        ];
        let preview = ribbon::View {
            icon: I::Preview,
            word: "Preview",
        };
        let add_width = ribbon::width(ui, theme, adds.iter().map(|e| e.word.as_str()));
        let rest = ribbon::width(
            ui,
            theme,
            ["Device", "Undo", "Redo", "Duplicate", "Delete", "Rotate"]
                .into_iter()
                .chain(ribbon::draft_words(preview.word)),
        );
        if ui.available_width() >= add_width + rest {
            ribbon::add_row(ui, theme, &adds, &mut edit.armed, false);
        } else {
            ribbon::add_menu(ui, theme, "Add", &adds, &mut edit.armed);
        }
        // The system's devices with no place; one is placed with a click
        // on the canvas, as a shape is.
        let unplaced = edit.draft.unplaced(s);
        let names: Vec<(usize, String)> = unplaced
            .iter()
            .map(|k| (*k, edit.draft.devices().devices[*k].name.clone()))
            .collect();
        let armed = &mut edit.armed;
        ribbon::menu(
            ui,
            theme,
            I::Device,
            "Device",
            false,
            matches!(armed, Some(New::Device(_))),
            !names.is_empty(),
            "every device is placed",
            |ui| {
                for (k, name) in &names {
                    let chosen = *armed == Some(New::Device(*k));
                    let response =
                        ribbon::entry(ui, theme, I::Device, name, chosen, true, "", false);
                    if response.clicked() {
                        ribbon::toggle(armed, New::Device(*k));
                        ui.close();
                    }
                }
            },
        );
        ui.separator();

        let vertex = edit.vertex(s);
        let draft = &mut edit.draft;
        let selected = draft.selected(s);
        let none = "nothing is selected";
        let entry = |ui: &mut Ui, icon: I, word: &str, enabled: bool, why: &str| {
            ribbon::entry(ui, theme, icon, word, false, enabled, why, false)
        };
        let mut note = None;
        if entry(ui, I::Undo, "Undo", draft.can_undo(), "nothing to undo").clicked() {
            draft.undo();
        }
        if entry(ui, I::Redo, "Redo", draft.can_redo(), "nothing to redo").clicked() {
            draft.redo();
        }
        let (copy, copy_why) = match selected {
            None => (false, none),
            Some(Item::Device(_)) => (false, "a device has one place"),
            Some(Item::Shape(_)) => (true, ""),
        };
        if entry(ui, I::Duplicate, "Duplicate", copy, copy_why).clicked()
            && let Some(Item::Shape(n)) = selected
            && let Err(p) = draft.duplicate(s, n)
        {
            note = Some(format!("not copied: {p}"));
        }
        // A selected vertex goes first; a line left with one goes too.
        if entry(ui, I::Delete, "Delete", selected.is_some(), none).clicked() {
            let result = match (vertex, selected) {
                (Some((n, k)), _) => draft.delete_vertex(s, n, k),
                (None, Some(item)) => draft.delete(s, item),
                (None, None) => Ok(()),
            };
            if let Err(p) = result {
                note = Some(format!("not deleted: {p}"));
            }
            if vertex.is_some() {
                edit.vertex = None;
            }
        }
        let (turn, turn_why) = match selected {
            None => (false, none),
            Some(Item::Shape(_)) => (false, "only a device turns"),
            Some(Item::Device(_)) => (true, ""),
        };
        if entry(ui, I::Rotate, "Rotate", turn, turn_why).clicked()
            && let Some(Item::Device(n)) = selected
            && let Err(p) = draft.rotate(s, n)
        {
            note = Some(format!("not turned: {p}"));
        }
        if note.is_some() {
            edit.note = note;
        }
        if let Some(note) = &edit.note {
            ui.add(egui::Label::new(RichText::new(note).color(theme.color.error.text)).truncate());
        }
        // A device with no place is a warning beside the problems: it does
        // not stop a save, as it does not stop startup.
        let unplaced = edit.draft.unplaced_count();
        let problems: Vec<String> = edit
            .draft
            .problems()
            .iter()
            .map(ToString::to_string)
            .collect();
        let mut asked = None;
        let pressed = ribbon::draft_group(
            ui,
            theme,
            &problems,
            preview,
            problems.first().map(String::as_str),
        );
        if unplaced > 0 {
            let s = if unplaced == 1 { "" } else { "s" };
            ui.label(
                RichText::new(format!("{unplaced} device{s} not placed"))
                    .color(theme.color.text.secondary),
            );
        }
        if pressed.save {
            asked = Some(edit.draft.def().clone());
        }
        if pressed.view {
            edit.preview = true;
            edit.armed = None;
        }
        // Discard asks first when there is something to lose.
        if pressed.discard {
            if edit.draft.changed() {
                edit.discarding = true;
            } else {
                self.edit = None;
            }
        }
        asked
    }

    /// "Discard the changes?" when the draft has any.
    pub(crate) fn discard_window(&mut self, ctx: &egui::Context) {
        if !self.edit.as_ref().is_some_and(|e| e.discarding) {
            return;
        }
        let mut close = false;
        egui::Window::new("Discard changes")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("Discard the changes to the layout?");
                ui.horizontal(|ui| {
                    if ui.button("Discard changes").clicked() {
                        close = true;
                    }
                    if ui.button("Keep editing").clicked()
                        && let Some(edit) = self.edit.as_mut()
                    {
                        edit.discarding = false;
                    }
                });
            });
        if close {
            self.edit = None;
        }
    }

    /// Edit mode on the canvas: placing what is armed, selecting, moving,
    /// and a selected rectangle's corners.
    pub(crate) fn edit_canvas(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        view: &CanvasView<'_>,
        drawn: &Drawn,
        shapes: &[Hit],
        icons: &[Hit],
    ) {
        let s = self.system;
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        let grid = view.grid;
        let (press, pointer, hover) = ui.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.pointer.latest_pos(),
            )
        });
        let mut note = None;
        // Where a drag or the armed thing would land, and whether it may.
        let mut outline: Option<(Rect, bool)> = None;
        let clicked_anything =
            view.background.clicked() || shapes.iter().chain(icons).any(|h| h.response.clicked());
        if edit.armed != Some(New::Line) {
            edit.drawing.clear();
        }
        if edit.armed == Some(New::Line) {
            note = draw_line(ui, theme, view, edit, s, hover, clicked_anything);
        } else if let Some(new) = edit.armed {
            // An outline of the new thing follows the pointer; a click on
            // the canvas puts it there, then the ribbon disarms and the new
            // thing is selected.
            let at = hover.filter(|p| view.rect.contains(*p)).and_then(|p| {
                let [x, y] = grid.nearest(p);
                Some([u16::try_from(x).ok()?, u16::try_from(y).ok()?])
            });
            if let Some(at) = at {
                let problem = edit.draft.new_problem(s, new, at);
                let r = match new {
                    New::Line => Rect::NOTHING,
                    New::Rect => grid.rect(at, NEW_RECT),
                    New::Text => Rect::from_min_size(
                        grid.at(at) - Vec2::Y * grid.cell / 2.0,
                        Vec2::new(grid.cell * 3.0, grid.cell),
                    ),
                    New::Device(_) => Rect::from_center_size(
                        grid.at(at),
                        Vec2::splat(theme.size.device_icon * view.scale),
                    ),
                };
                outline = Some((r, problem.is_none()));
                if clicked_anything {
                    match edit.draft.add(s, new, at) {
                        Ok(_) => edit.armed = None,
                        Err(p) => note = Some(format!("not placed: {p}")),
                    }
                }
            }
        } else {
            if view.background.clicked() {
                edit.draft.select(s, None);
                edit.vertex = None;
            }
            let things = shapes
                .iter()
                .map(|h| (Item::Shape(drawn.shapes[h.n]), h))
                .chain(icons.iter().map(|h| (Item::Device(drawn.places[h.n]), h)));
            for (item, hit) in things {
                let response = &hit.response;
                if response.clicked() || response.drag_started() {
                    edit.draft.select(s, Some(item));
                    edit.vertex = None;
                }
                if response.drag_started() {
                    edit.drag_from = press;
                }
                if !(response.dragged() || response.drag_stopped()) {
                    continue;
                }
                let (Some(p0), Some(p)) = (edit.drag_from.or(press), pointer) else {
                    continue;
                };
                let d = (p - p0) / grid.cell;
                let (dx, dy) = (d.x.round() as i32, d.y.round() as i32);
                let problem = edit.draft.move_problem(s, item, dx, dy);
                if response.drag_stopped() {
                    edit.drag_from = None;
                    if (dx, dy) != (0, 0) {
                        if let Some(p) = problem {
                            note = Some(format!("not moved: {p}"));
                        } else if let Err(p) = edit.draft.move_by(s, item, dx, dy) {
                            note = Some(format!("not moved: {p}"));
                        }
                    }
                } else {
                    let shown = hit
                        .bounds
                        .translate(Vec2::new(dx as f32, dy as f32) * grid.cell);
                    outline = Some((shown, problem.is_none()));
                }
            }
        }

        // The selected shape's outline; a rectangle's four anchors.
        let selected = edit.draft.selected(s);
        if let Some(Item::Shape(n)) = selected
            && let Some(hit) = shapes.iter().find(|h| drawn.shapes[h.n] == n)
        {
            ui.painter().rect_stroke(
                hit.bounds.expand(theme.space.xs),
                theme.radius.s,
                Stroke::new(theme.size.focus_width, theme.color.selection.border),
                StrokeKind::Outside,
            );
        }
        let rect_corners = match selected {
            Some(Item::Shape(n)) => edit
                .draft
                .system(s)
                .and_then(|l| l.shapes.get(n))
                .filter(|shape| shape.kind == "rect")
                .and_then(|shape| Some((n, shape.from?, shape.to?))),
            _ => None,
        };
        if let Some((n, from, to)) = rect_corners
            && edit.armed.is_none()
        {
            let size = [to[0].saturating_sub(from[0]), to[1].saturating_sub(from[1])];
            for (k, corner) in Corner::ALL.into_iter().enumerate() {
                let [x, y] = corner.of(from, size);
                let center = grid.origin + egui::vec2(x as f32, y as f32) * grid.cell;
                let anchor = Rect::from_center_size(center, Vec2::splat(theme.size.layout_handle));
                let response = ui.interact(
                    anchor,
                    ui.scope_id().with(("layout anchor", n, k)),
                    egui::Sense::drag(),
                );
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
                let landing = edit.draft.resized(s, n, corner, grid.nearest(p));
                let problem = match landing {
                    Some((a, b)) => edit.draft.rect_problem(s, n, a, b),
                    None => Some("a rectangle needs its corners apart".to_owned()),
                };
                if response.drag_stopped() {
                    match (landing, problem) {
                        (_, Some(p)) => note = Some(format!("not resized: {p}")),
                        (Some((a, b)), None) => {
                            if let Err(p) = edit.draft.set_rect(s, n, a, b) {
                                note = Some(format!("not resized: {p}"));
                            }
                        }
                        (None, None) => {}
                    }
                } else if let Some((a, b)) = landing {
                    outline = Some((
                        Rect::from_two_pos(grid.at(a), grid.at(b)),
                        problem.is_none(),
                    ));
                }
            }
        }
        if let Some(Item::Shape(n)) = selected
            && edit.armed.is_none()
            && let Some(points) = edit.draft.points(s, n).map(<[_]>::to_vec)
            && let Some(problem) = vertex_handles(ui, theme, view, edit, s, n, &points, pointer)
        {
            note = Some(problem);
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
            edit.note = note;
        }
    }

    /// Edit mode's keys, unless a field has the keyboard or a menu is
    /// open: Esc disarms, else clears the selection; the arrows move it a
    /// cell; R turns a device; Delete removes; Ctrl+D copies a shape;
    /// Ctrl+Z and Ctrl+Y undo and redo.
    pub(crate) fn keys(&mut self, ui: &mut Ui) {
        if ui.ctx().egui_wants_keyboard_input() || egui::Popup::is_any_open(ui.ctx()) {
            return;
        }
        let s = self.system;
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        use egui::{Key, Modifiers};
        let pressed = |ui: &mut Ui, m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        // While a line is drawn: Enter ends it, Backspace takes the last
        // vertex back, Esc drops it.
        if edit.armed == Some(New::Line) && !edit.drawing.is_empty() {
            if pressed(ui, Modifiers::NONE, Key::Enter) {
                edit.note = edit.finish_line(s);
            }
            if pressed(ui, Modifiers::NONE, Key::Backspace) {
                edit.drawing.pop();
            }
            if pressed(ui, Modifiers::NONE, Key::Escape) {
                edit.drawing.clear();
                edit.armed = None;
            }
            return;
        }
        let vertex = edit.vertex(s);
        let draft = &mut edit.draft;
        if pressed(ui, Modifiers::COMMAND, Key::Z) {
            draft.undo();
        }
        if pressed(ui, Modifiers::COMMAND, Key::Y)
            || pressed(ui, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
        {
            draft.redo();
        }
        if pressed(ui, Modifiers::NONE, Key::Escape) {
            if edit.armed.is_some() {
                edit.armed = None;
            } else {
                draft.select(s, None);
            }
        }
        let Some(item) = draft.selected(s) else {
            return;
        };
        let mut result = Ok(());
        for (key, dx, dy) in [
            (Key::ArrowLeft, -1, 0),
            (Key::ArrowRight, 1, 0),
            (Key::ArrowUp, 0, -1),
            (Key::ArrowDown, 0, 1),
        ] {
            if pressed(ui, Modifiers::NONE, key) {
                result = draft
                    .move_by(s, item, dx, dy)
                    .map_err(|p| format!("not moved: {p}"));
            }
        }
        if pressed(ui, Modifiers::NONE, Key::R)
            && let Item::Device(n) = item
        {
            result = draft.rotate(s, n).map_err(|p| format!("not turned: {p}"));
        }
        if pressed(ui, Modifiers::COMMAND, Key::D)
            && let Item::Shape(n) = item
        {
            result = draft
                .duplicate(s, n)
                .map(|_| ())
                .map_err(|p| format!("not copied: {p}"));
        }
        if pressed(ui, Modifiers::NONE, Key::Delete) || pressed(ui, Modifiers::NONE, Key::Backspace)
        {
            result = match vertex {
                Some((n, k)) => draft.delete_vertex(s, n, k),
                None => draft.delete(s, item),
            }
            .map_err(|p| format!("not deleted: {p}"));
            if vertex.is_some() {
                edit.vertex = None;
            }
        }
        if let Err(note) = result {
            edit.note = Some(note);
        }
    }
}

/// A grid point on the screen; it may be off the grid.
fn screen(view: &CanvasView<'_>, p: [i32; 2]) -> Pos2 {
    view.grid.origin + Vec2::new(p[0] as f32, p[1] as f32) * view.grid.cell
}

fn cell_point(c: Cell) -> [i32; 2] {
    [i32::from(c[0]), i32::from(c[1])]
}

/// With Line armed: each click puts a vertex where the outline shows it,
/// the segment held horizontal or vertical unless Shift (or Alt) is held
/// (D163); a double
/// click ends the line (D154). Returns why a vertex was not put down.
fn draw_line(
    ui: &mut Ui,
    theme: &Theme,
    view: &CanvasView<'_>,
    edit: &mut LayoutEdit,
    s: usize,
    hover: Option<Pos2>,
    clicked: bool,
) -> Option<String> {
    let grid = view.grid;
    let stroke = |color| Stroke::new(theme.size.focus_width, color);
    let mut placed: Vec<Pos2> = edit
        .drawing
        .iter()
        .map(|c| screen(view, cell_point(*c)))
        .collect();
    let mut note = None;
    if let Some(p) = hover.filter(|p| view.rect.contains(*p)) {
        // Shift, or Alt where the window manager lets it through: many
        // take Alt and a click to move the window (D163).
        let free = ui.input(|i| i.modifiers.shift || i.modifiers.alt);
        let d = (p - grid.origin) / grid.cell;
        let next = next_vertex(edit.drawing.last().copied(), [d.x, d.y], free);
        let problem = edit.draft.point_problem(s, next);
        let color = if problem.is_none() {
            theme.color.selection.border
        } else {
            theme.color.error.border
        };
        let to = screen(view, next);
        if let Some(last) = placed.last() {
            ui.painter().line_segment([*last, to], stroke(color));
        }
        ui.painter()
            .circle_stroke(to, theme.size.layout_handle / 2.0, stroke(color));
        if clicked {
            match problem {
                Some(p) => note = Some(format!("not placed: {p}")),
                None => {
                    let cell = [next[0] as u16, next[1] as u16];
                    if edit.drawing.last() != Some(&cell) {
                        edit.drawing.push(cell);
                        placed.push(to);
                    }
                }
            }
        }
        let double = ui.input(|i| {
            i.pointer
                .button_double_clicked(egui::PointerButton::Primary)
        });
        if double && note.is_none() {
            note = edit.finish_line(s);
        }
    }
    if placed.len() > 1 {
        ui.painter().add(egui::Shape::line(
            placed.clone(),
            stroke(theme.color.selection.border),
        ));
    }
    for p in &placed {
        ui.painter().circle_filled(
            *p,
            theme.size.layout_handle / 4.0,
            theme.color.selection.border,
        );
    }
    note
}

/// The guide: a line across the canvas through `to` on each axis it is
/// level with one of `neighbours`. Nothing pulls a vertex there.
fn guides(ui: &Ui, theme: &Theme, view: &CanvasView<'_>, to: [i32; 2], neighbours: &[[i32; 2]]) {
    let at = screen(view, to);
    let stroke = Stroke::new(theme.size.border_width, theme.color.viewport.guide);
    let r = view.rect;
    if neighbours.iter().any(|q| q[0] == to[0]) {
        ui.painter().line_segment(
            [Pos2::new(at.x, r.top()), Pos2::new(at.x, r.bottom())],
            stroke,
        );
    }
    if neighbours.iter().any(|q| q[1] == to[1]) {
        ui.painter().line_segment(
            [Pos2::new(r.left(), at.y), Pos2::new(r.right(), at.y)],
            stroke,
        );
    }
}

/// A selected line's handles: one on each vertex, dragged to a grid point
/// or clicked to select it, and a smaller one at the middle of each
/// segment, dragged to make a vertex. Returns why a drag was put back.
#[allow(clippy::too_many_arguments)]
fn vertex_handles(
    ui: &mut Ui,
    theme: &Theme,
    view: &CanvasView<'_>,
    edit: &mut LayoutEdit,
    s: usize,
    n: usize,
    points: &[Cell],
    pointer: Option<Pos2>,
) -> Option<String> {
    let at: Vec<[i32; 2]> = points.iter().map(|c| cell_point(*c)).collect();
    let size = theme.size.layout_handle;
    let border = theme.color.selection.border;
    let mut note = None;
    // The line as it would be, and whether it may.
    let mut shown: Option<(Vec<[i32; 2]>, bool)> = None;
    let selected = edit.vertex(s).map(|(_, k)| k);
    for k in 1..at.len() {
        let mid = screen(view, at[k - 1]) + (screen(view, at[k]) - screen(view, at[k - 1])) / 2.0;
        let handle = Rect::from_center_size(mid, Vec2::splat(size / 2.0));
        let response = ui.interact(
            handle.expand(size / 4.0),
            ui.scope_id().with(("layout middle", n, k)),
            egui::Sense::drag(),
        );
        let label = format!("Middle {k}");
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
        ui.painter().rect_filled(handle, theme.radius.s, border);
        if !(response.dragged() || response.drag_stopped()) {
            continue;
        }
        let Some(p) = pointer else {
            continue;
        };
        let to = view.grid.nearest(p);
        let problem = edit.draft.insert_problem(s, n, k, to);
        if response.drag_stopped() {
            match problem {
                Some(p) => note = Some(format!("not added: {p}")),
                None => match edit.draft.insert_vertex(s, n, k, to) {
                    Ok(()) => edit.vertex = Some((n, k)),
                    Err(p) => note = Some(format!("not added: {p}")),
                },
            }
        } else {
            let mut line = at.clone();
            line.insert(k, to);
            guides(ui, theme, view, to, &[at[k - 1], at[k]]);
            shown = Some((line, problem.is_none()));
        }
    }
    for (k, point) in at.iter().enumerate() {
        let center = screen(view, *point);
        let handle = Rect::from_center_size(center, Vec2::splat(size));
        let response = ui.interact(
            handle,
            ui.scope_id().with(("layout vertex", n, k)),
            egui::Sense::click_and_drag(),
        );
        let label = format!("Point {}", k + 1);
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
        ui.painter()
            .rect_filled(handle.shrink(size / 4.0), theme.radius.s, border);
        if selected == Some(k) {
            ui.painter().rect_stroke(
                handle,
                theme.radius.s,
                Stroke::new(theme.size.focus_width, border),
                StrokeKind::Outside,
            );
        }
        if response.clicked() || response.drag_started() {
            edit.vertex = Some((n, k));
        }
        if !(response.dragged() || response.drag_stopped()) {
            continue;
        }
        let Some(p) = pointer else {
            continue;
        };
        let to = view.grid.nearest(p);
        let problem = edit.draft.vertex_problem(s, n, k, to);
        if response.drag_stopped() {
            if to != *point {
                match problem {
                    Some(p) => note = Some(format!("not moved: {p}")),
                    None => {
                        if let Err(p) = edit.draft.move_vertex(s, n, k, to) {
                            note = Some(format!("not moved: {p}"));
                        }
                    }
                }
            }
        } else {
            let neighbours: Vec<[i32; 2]> = [k.checked_sub(1), Some(k + 1)]
                .into_iter()
                .flatten()
                .filter_map(|j| at.get(j).copied())
                .collect();
            guides(ui, theme, view, to, &neighbours);
            let mut line = at.clone();
            line[k] = to;
            shown = Some((line, problem.is_none()));
        }
    }
    if let Some((line, fits)) = shown {
        let color = if fits {
            border
        } else {
            theme.color.error.border
        };
        let line: Vec<Pos2> = line.iter().map(|p| screen(view, *p)).collect();
        ui.painter().add(egui::Shape::line(
            line,
            Stroke::new(theme.size.focus_width, color),
        ));
    }
    note
}
