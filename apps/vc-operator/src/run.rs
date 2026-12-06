//! The Run tab in run mode (Goal 10, D107 to D111): the saved run screen
//! drawn on the grid, without its dots, its objects live. A button starts its behavior
//! through `run.start`, and while that behavior runs it is its Stop
//! (`run.stop`). Edit mode comes with steps 10.7 and 10.8; asked values
//! on the object and in a window with step 10.6.

use std::collections::HashMap;

use eframe::egui::{
    self, Align2, Button, FontId, Label, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo,
};
use vc_api::IoDescription;
use vc_api::behavior::{BehaviorDescription, BehaviorId, Mode, Owner, RunStatus};
use vc_config::{AskedPlace, ButtonDef, ObjectKind, RunObject, VariableRow};
use vc_gateway::{Gateway, Session};
use vc_panel::PressureDisplay;
use vc_theme::Theme;

use crate::behaviors::{recipe_target, run_color, run_summary};
use crate::canvas::Grid;

/// What a press on the Run tab asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum RunAsk {
    Start {
        owner: Owner,
        behavior: BehaviorId,
        recipe: Option<String>,
    },
    Stop {
        owner: Owner,
        behavior: BehaviorId,
    },
}

/// What run mode keeps between frames.
#[derive(Default)]
pub struct Run {
    /// Each recipe selector's choice, by its place in the screen and its
    /// behavior. Kept until the application closes, never saved (D108).
    chosen: HashMap<(usize, String), String>,
    /// A start waiting for its "Start …?" (D108): the start and the
    /// button's text.
    confirming: Option<(RunAsk, String)>,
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
    /// The tab in run mode. Returns a start or a stop the person asked
    /// for, after its "Start …?" if the button has one.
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
        if let Some(problem) = file.problem() {
            ui.label(
                RichText::new(format!(
                    "The run screen {} is refused: {problem}",
                    file.path().display()
                ))
                .color(theme.color.error.text),
            );
            return None;
        }
        let Some(screen) = file.screen() else {
            ui.label("The run screen is empty.");
            return None;
        };
        let marks = gateway.run_screen_marks(screen);
        let mark = |n: usize| {
            marks
                .iter()
                .find(|m| m.object == n)
                .map(|m| m.text.as_str())
        };
        let mut asked = None;
        let mut draw = |ui: &mut Ui, rect: Rect| {
            let canvas = ui.allocate_rect(rect, Sense::hover());
            canvas.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, "Run canvas"));
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, theme.radius.m, theme.color.viewport.background);
            let grid = Grid::fit(rect, screen.grid, theme.size.run_cell);
            // No dots in run mode: they are for placing objects (D107).
            for (n, object) in screen.objects.iter().enumerate() {
                let place = Place {
                    rect: grid.rect(object.at, object.size).shrink(theme.space.xs),
                    cell: grid.cell,
                };
                let ctx = Ctx {
                    gateway,
                    session,
                    theme,
                    pressure,
                    mark: mark(n),
                    n,
                };
                if let Some(a) = self.object(ui, &ctx, place, n, object) {
                    asked = Some(a);
                }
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
        if let Some(a) = asked {
            return Some(a);
        }
        self.confirm(ui.ctx())
    }

    /// The "Start …?" window of a button with `confirm` (D108).
    fn confirm(&mut self, ctx: &egui::Context) -> Option<RunAsk> {
        let (_, text) = self.confirming.as_ref()?;
        let question = format!("Start {text}?");
        let mut answer = None;
        egui::Window::new("Start")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(question);
                ui.horizontal(|ui| {
                    if ui.button("Start").clicked() {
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
        // A recipe type with its asked values on the object keeps its
        // bottom two rows and more for the table (step 10.6).
        let top = match object.kind.asked() {
            Some(AskedPlace::Table) => {
                let rows = f32::from(object.size[1].saturating_sub(2).max(1));
                let mut r = place.rect;
                r.set_height((rows * place.cell - ctx.theme.space.xs * 2.0).max(place.cell / 2.0));
                r
            }
            _ => place.rect,
        };
        match &object.kind {
            ObjectKind::Button(b) => self.button(ui, ctx, top, b, Face::Plain),
            ObjectKind::RecipeButton { button, recipe, .. } => {
                let title = ctx
                    .gateway
                    .recipes()
                    .and_then(|r| r.get(recipe))
                    .and_then(|f| f.def.as_ref()?.title.clone())
                    .unwrap_or_else(|| recipe.clone());
                self.button(ui, ctx, top, button, Face::Recipe(recipe, title))
            }
            ObjectKind::RecipeSelect { button, .. } => self.select(ui, ctx, top, n, button),
            ObjectKind::Variables { rows } => {
                variables(ui, ctx, place, rows);
                None
            }
            ObjectKind::Status { owner } => {
                status(ui, ctx, place, owner);
                None
            }
        }
    }

    /// One of the three buttons. While its behavior runs it is that
    /// behavior's Stop (D110); otherwise its start, greyed with why not.
    fn button(
        &mut self,
        ui: &mut Ui,
        ctx: &Ctx<'_>,
        rect: Rect,
        def: &ButtonDef,
        face: Face<'_>,
    ) -> Option<RunAsk> {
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
        let running = match (&found, status) {
            (Some(f), Some(s)) => s.run == RunStatus::Running && s.behavior == Some(f.id),
            _ => false,
        };
        let recipe = match &face {
            Face::Plain => None,
            Face::Recipe(name, _) | Face::Chosen(Some((name, _))) => Some(*name),
            Face::Chosen(None) => None,
        };
        let (label, ask, why) = match &found {
            None => (text.clone(), None, ctx.mark.map(str::to_owned)),
            Some(f) if running => {
                let check = gateway.check_run_stop(ctx.session, f.owner, f.id);
                let ask = RunAsk::Stop {
                    owner: f.owner,
                    behavior: f.id,
                };
                (
                    format!("Stop {text}"),
                    Some(ask),
                    check.err().map(|d| d.to_string()),
                )
            }
            Some(f) => {
                let busy = status
                    .filter(|s| s.run == RunStatus::Running)
                    .and_then(|s| {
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
                    _ => gateway
                        .check_run_start(ctx.session, f.owner, f.id, recipe)
                        .err()
                        .map(|d| d.to_string()),
                };
                let ask = RunAsk::Start {
                    owner: f.owner,
                    behavior: f.id,
                    recipe: recipe.map(str::to_owned),
                };
                (text.clone(), Some(ask), why)
            }
        };
        let theme = ctx.theme;
        let sub = match &face {
            Face::Plain => None,
            Face::Recipe(_, title) | Face::Chosen(Some((_, title))) => Some(title.as_str()),
            Face::Chosen(None) => Some("choose a recipe"),
        };
        let button = Button::new(RichText::new(&label).size(theme.font.heading))
            .min_size(rect.size())
            .truncate();
        let mut clicked = false;
        // Centred: a button lines its text up by the layout around it.
        let centred = egui::Layout::centered_and_justified(egui::Direction::TopDown);
        ui.scope_builder(UiBuilder::new().max_rect(rect).layout(centred), |ui| {
            let response = ui
                .add_enabled(why.is_none(), button)
                .on_disabled_hover_text(why.clone().unwrap_or_default());
            clicked = response.clicked();
        });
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
        let ask = ask.filter(|_| clicked)?;
        if def.confirm && matches!(ask, RunAsk::Start { .. }) {
            self.confirming = Some((ask, text));
            return None;
        }
        Some(ask)
    }

    /// A recipe selector: its button on the left, the list of its
    /// behavior's recipes on the right (D108). Nothing is chosen until a
    /// person chooses; while the behavior runs, the list is locked on the
    /// recipe running.
    fn select(
        &mut self,
        ui: &mut Ui,
        ctx: &Ctx<'_>,
        rect: Rect,
        n: usize,
        def: &ButtonDef,
    ) -> Option<RunAsk> {
        let gateway = ctx.gateway;
        let description = gateway.description();
        let key = (n, def.behavior.clone());
        let found = find(description, &def.behavior);
        let running = found.as_ref().and_then(|f| {
            let s = gateway.snapshot().owners.get(f.o)?;
            (s.run == RunStatus::Running && s.behavior == Some(f.id))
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
        let gap = ctx.theme.space.s;
        let half = (rect.width() - gap) / 2.0;
        let left = Rect::from_min_size(rect.min, Vec2::new(half, rect.height()));
        let right = Rect::from_min_size(
            rect.min + Vec2::X * (half + gap),
            Vec2::new(half, ctx.theme.size.control_height.min(rect.height())),
        );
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
        let chosen = shown.as_deref().and_then(|name| {
            let file = files.iter().find(|f| f.name == name)?;
            let title = file
                .def
                .as_ref()
                .and_then(|d| d.title.clone())
                .unwrap_or_else(|| file.name.clone());
            Some((name, title))
        });
        self.button(ui, ctx, left, def, Face::Chosen(chosen))
    }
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
