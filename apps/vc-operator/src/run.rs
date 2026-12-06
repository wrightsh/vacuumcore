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
use vc_api::behavior::{BehaviorDescription, BehaviorId, Mode, Owner, RunStatus};
use vc_config::{Asked, AskedPlace, ButtonDef, ObjectKind, RunObject, VariableRow};
use vc_gateway::{Gateway, Session};
use vc_panel::PressureDisplay;
use vc_theme::Theme;

use crate::asked::{AskedValues, Prompt, count_text};
use crate::behaviors::{recipe_target, run_color, run_summary};
use crate::canvas::Grid;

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
    /// The values in view in each recipe object's table, by its place in
    /// the screen: kept for the next run until the recipe is saved again,
    /// another is chosen, or the application closes (D111).
    values: HashMap<usize, AskedValues>,
    /// A start waiting in its asked-values window (D111).
    prompt: Option<(RunAsk, Prompt)>,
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
        let button_cells = button_cells(&screen.objects);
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
                    button_cells,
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
        if let Some(a) = self.confirm(ui.ctx()) {
            return Some(a);
        }
        self.prompt(ui.ctx(), gateway, theme)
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

    /// What follows a press: a stop as it is; a start through its
    /// window, when its asked values are given in one and it has any;
    /// otherwise with the values of its table, through "Start …?" if the
    /// button has one.
    fn pressed(
        &mut self,
        gateway: &Gateway,
        def: &ButtonDef,
        place: Option<AskedPlace>,
        values: Option<&AskedValues>,
        (mut ask, text): (RunAsk, String),
    ) -> Option<RunAsk> {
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
            let running = s.run == RunStatus::Running && s.behavior == Some(f.id);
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
    /// behavior's Stop (D110); otherwise its start, greyed with why not.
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
        ask.filter(|_| clicked).map(|a| (a, text))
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

/// The size of most of the screen's behavior and recipe buttons, in
/// cells; 8 × 3 with none.
fn button_cells(objects: &[RunObject]) -> [u16; 2] {
    let mut counts: Vec<([u16; 2], usize)> = Vec::new();
    for o in objects {
        let plain = matches!(o.kind, ObjectKind::Button(_))
            || matches!(
                o.kind,
                ObjectKind::RecipeButton {
                    asked: AskedPlace::Prompt,
                    ..
                }
            );
        if plain {
            match counts.iter_mut().find(|(size, _)| *size == o.size) {
                Some((_, n)) => *n += 1,
                None => counts.push((o.size, 1)),
            }
        }
    }
    counts
        .into_iter()
        .max_by_key(|(size, n)| (*n, *size))
        .map_or([8, 3], |(size, _)| size)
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
            // The list at the top left and the button under it, each as
            // wide as the screen's buttons and the button as tall, and the
            // values to the right in the rest; one frame round the three
            // (D111).
            (true, Some(AskedPlace::Table)) => {
                let inner = rect.shrink(gap);
                let [w, h] = ctx
                    .button_cells
                    .map(|c| f32::from(c) * place.cell - theme.space.xs * 2.0);
                // At most half, so the values keep room.
                let left = w.min((inner.width() - gap) / 2.0).max(0.0);
                let list_height = theme.size.control_height.min(inner.height());
                let list = Rect::from_min_size(inner.min, Vec2::new(left, list_height));
                let top = list.bottom() + gap;
                let height = h.min(inner.bottom() - top).max(0.0);
                let button =
                    Rect::from_min_size(egui::pos2(inner.left(), top), Vec2::new(left, height));
                let mut table = inner;
                table.set_left(inner.left() + left + gap);
                Layout {
                    button,
                    list: Some(list),
                    table: Some(table),
                    framed: true,
                }
            }
            // The button, and the list beside it.
            (true, _) => {
                let half = (rect.width() - gap) / 2.0;
                Layout {
                    button: Rect::from_min_size(rect.min, Vec2::new(half, rect.height())),
                    list: Some(Rect::from_min_size(
                        rect.min + Vec2::X * (half + gap),
                        Vec2::new(half, theme.size.control_height.min(rect.height())),
                    )),
                    table: None,
                    framed: false,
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
}

/// What every object is drawn with.
struct Ctx<'a> {
    gateway: &'a Gateway,
    session: &'a Session,
    theme: &'a Theme,
    pressure: PressureDisplay,
    /// The object's mark, if its names do not match the tool (D107).
    mark: Option<&'a str>,
    /// The size, in cells, of the screen's buttons: a selector with its
    /// asked values beside it gives its list and button the same width,
    /// and its button the same height.
    button_cells: [u16; 2],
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
