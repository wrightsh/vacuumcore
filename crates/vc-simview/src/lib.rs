//! The simulator window (Goal 22, D217 to D219): the simulated plant as it
//! is, beside what the tool reads of it, and what is not simulated.
//!
//! It is for a person who does not know the project, and shows the plant and
//! not the tool. It is given the simulator's handle, names and readings to
//! read only, and nothing else: no gateway and no session, so it cannot
//! command the tool even by mistake. What it shows is a model for testing
//! sequencing and equipment protection, not the hardware.

#![forbid(unsafe_code)]

mod faults;
mod gas;
mod pace;
mod plan;
mod symbols;
mod view;
mod words;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Color32, FontId, Pos2, Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo,
};
use vc_sim::{
    Fault, FaultKind, Layer, NOT_MODELLED, PaceHandle, Part, PartKind, PlantDescription,
    PlantSnapshot, Seat, SettingOf, SimHandle, Target, TimedFault,
};
use vc_theme::Theme;

use faults::Fields;
use plan::{Flow, Mark, Place, Plan};
use view::View;

/// A signal's name and whose it is. The simulator knows no devices (D188), so
/// the application looks them up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub signal: String,
    /// The device that has it, with its system: `chamber.v_rough`.
    pub device: Option<String>,
    /// That device's system, by its place among the systems' titles.
    pub system: Option<usize>,
    /// A bit that an analog terminal sends beside its values. There are many,
    /// and nobody looks for one by name.
    pub status_bit: bool,
}

/// What the tool reads from an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// As the tool's own screens show it: `3.0e-5 Torr`, `on`.
    pub text: String,
    pub raw: i32,
}

/// Something that was done to the simulator, for the application to log. The
/// window has no log of its own, and no way to one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Did {
    /// `at_start`, `set`, `cleared`, `cleared_all`, `power_cycle`,
    /// `refused`: that many were sent and found no slot; `paused`, `resumed`,
    /// or `stepped`: by that many cycles; `replay`: that many had run.
    pub event: &'static str,
    /// As `--sim-fault` takes it: a signal, an instrument, `bus`, `plant`.
    /// For `replay` the cell.
    pub target: Option<String>,
    pub device: Option<String>,
    pub fault: Option<&'static str>,
    pub value: Option<f64>,
    pub after_s: Option<f64>,
    pub count: Option<u64>,
    /// The first cycle it can act in; for `paused` the last one before it.
    pub cycle: Option<u64>,
    /// What else has to be said of it.
    pub note: Option<&'static str>,
}

/// What the tool reads from a signal, by its place on the bus.
pub type Readings<'a> = &'a dyn Fn(usize) -> Reading;

/// A tile's width and height, for its symbol's.
const TILE_WIDTH: f32 = 4.4;
const TILE_HEIGHT: f32 = 2.2;
/// How much wider than high the space between two tiles is.
const ACROSS: f32 = 2.2;
/// How far a line reaches under what it joins, as a share of the space
/// between two tiles.
const UNDER: f32 = 0.5;
/// The most lines under a tile's names; the panel on the right has them all.
const LINES: usize = 5;
/// The letter in a fault's mark, as a share of the mark.
const LETTER: f32 = 0.85;
/// The words for the two values that are put side by side: how a part is in
/// the simulated plant, and what the tool's sensors say of it.
const ACTUAL: &str = "actual";
const READS: &str = "tool reads";
/// The tab of what no system has.
const OTHER: &str = "Other parts";
/// The window's size at the start, for the panel's width.
const WINDOW: Vec2 = Vec2::new(PANELS_WIDE, PANELS_HIGH);
const PANELS_WIDE: f32 = 4.4;
const PANELS_HIGH: f32 = 2.7;

/// What the panel on the right shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Selected {
    /// By its place in the description.
    Part(usize),
    /// An input that is no part's.
    Input(usize),
    /// A foreline, or the pump behind it.
    Mark(Mark),
    /// The bus, or the air.
    Whole(Target),
}

/// One tab: a system's chambers with everything on them, and its other parts.
#[derive(Debug)]
struct Tab {
    title: String,
    plan: Plan,
    view: View,
}

/// The tabs of `plant`, one for each system that has a part, in the order of
/// `systems`. A chamber is in its gauge's system, and what belongs to it is
/// drawn there whoever's device it is, so a part is on one tab only.
fn tabs(plant: &PlantDescription, names: &[Name], systems: &[String]) -> Vec<Tab> {
    let system = |signal: usize| names.get(signal).and_then(|n| n.system);
    let of = |n: usize| {
        let part = &plant.parts[plan::root(plant, n)];
        let own = match part.target {
            Target::Signal(signal) => system(signal),
            _ => None,
        };
        // An instrument is no signal: it goes with what it follows.
        let signals = part.follows.iter().chain(&part.writes);
        own.or_else(|| signals.into_iter().find_map(|(_, s)| system(*s)))
    };
    let owners: Vec<Option<usize>> = (0..plant.parts.len()).map(of).collect();
    let all = systems.iter().enumerate();
    all.map(|(n, title)| (Some(n), title.as_str()))
        .chain([(None, OTHER)])
        .filter(|(system, _)| owners.contains(system))
        .map(|(system, title)| {
            let shown: Vec<bool> = owners.iter().map(|o| *o == system).collect();
            Tab {
                title: title.to_owned(),
                plan: Plan::new(plant, &shown),
                view: View::FIT,
            }
        })
        .collect()
}

/// The window, whether it is open or not.
#[derive(Debug)]
pub struct SimView {
    handle: SimHandle,
    names: Vec<Name>,
    cycle_ms: u32,
    tabs: Vec<Tab>,
    /// The tab that is shown.
    tab: usize,
    /// The plant after the latest cycle, as of this frame.
    now: PlantSnapshot,
    open: bool,
    selected: Option<Selected>,
    /// The faults that were given with a time.
    to_come: Vec<TimedFault>,
    /// What is typed at each fault.
    fields: Fields,
    /// Why the last command was not sent.
    notice: Option<String>,
    /// How many of the snapshot's refused faults have been answered.
    refused_seen: u32,
    /// And how many have been reported.
    refused_told: u32,
    done: Vec<Did>,
    /// Pause and step, when the application's loop can.
    pace: Option<PaceHandle>,
    /// It was paused, and the last cycle before that is not known yet.
    pause_to_tell: bool,
    /// There was input in the window since that was last asked.
    used: bool,
    /// What to bring into sight.
    look_at: Option<Selected>,
}

impl SimView {
    /// A window on the simulator that `handle` is of. `names` has one for
    /// each signal of the bus, in its order, and `systems` the title of each
    /// of the tool's systems.
    pub fn new(handle: SimHandle, names: Vec<Name>, systems: Vec<String>, cycle_ms: u32) -> Self {
        let tabs = tabs(handle.description(), &names, &systems);
        let now = handle.description().snapshot();
        SimView {
            handle,
            names,
            cycle_ms,
            tabs,
            tab: 0,
            now,
            open: false,
            selected: None,
            to_come: Vec::new(),
            fields: Fields::default(),
            notice: None,
            refused_seen: 0,
            refused_told: 0,
            done: Vec::new(),
            pace: None,
            pause_to_tell: false,
            used: false,
            look_at: None,
        }
    }

    /// The faults of the command line and the bus file: those in force from
    /// the first cycle, and those that have a time, which are shown until they
    /// come due and not edited. Call it once, before the first frame.
    pub fn started_with(&mut self, faults: &[Fault], to_come: Vec<TimedFault>) {
        for fault in faults {
            let did = self.did("at_start", fault);
            self.done.push(Did { cycle: None, ..did });
        }
        for timed in &to_come {
            let did = self.did("at_start", &timed.fault);
            self.done.push(Did {
                cycle: None,
                after_s: Some(timed.after_ms as f64 / 1000.0),
                ..did
            });
        }
        self.to_come = to_come;
    }

    /// The simulator starts in the middle of the trial `cell`: `cycles` have
    /// run, with the trial's own commands, and `to_come` are its faults. Call
    /// it once, in place of [`SimView::started_with`].
    pub fn replays(&mut self, cell: String, cycles: u64, to_come: Vec<TimedFault>) {
        self.done.push(Did {
            event: "replay",
            target: Some(cell),
            count: Some(cycles),
            cycle: Some(cycles),
            // They are in no other line of the log.
            note: Some("run by the trials' own code, its commands not through the gateway"),
            ..Did::default()
        });
        self.to_come = to_come;
    }

    /// The hand on the cyclic loop's pace.
    pub fn set_pace(&mut self, pace: Option<PaceHandle>) {
        self.pace = pace;
    }

    /// What was done since the last call, for the application to log.
    pub fn take_done(&mut self) -> Vec<Did> {
        std::mem::take(&mut self.done)
    }

    /// Take the plant as it is now. Once a frame, with the window open or not.
    pub fn refresh(&mut self) {
        // First whether it stands still: the plant read after that is then the
        // last cycle's.
        let still = self.pace.as_ref().is_some_and(PaceHandle::stands_still);
        self.now = self.handle.plant().clone();
        if self.pause_to_tell && still {
            self.tell_pause();
        }
        let refused = self.now.refused.saturating_sub(self.refused_told);
        if refused > 0 {
            // It was sent and logged as set, and is not: there was no slot.
            self.refused_told = self.now.refused;
            self.done.push(Did {
                event: "refused",
                count: Some(refused.into()),
                cycle: Some(self.now.cycle),
                ..Did::default()
            });
        }
    }

    /// How many faults were in force at the last [`SimView::refresh`], for the
    /// application to say so with this window shut too.
    pub fn faults_in_force(&self) -> usize {
        self.in_force().count()
    }

    /// Whether anyone has moved or typed in the window since the last call:
    /// they are at the station, and its idle logout does not see this window.
    pub fn take_used(&mut self) -> bool {
        std::mem::take(&mut self.used)
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }

    /// Draw the window if it is open: one of its own, or inside the first
    /// where the window system gives only one.
    pub fn show(&mut self, ctx: &egui::Context, theme: &Theme, readings: Readings<'_>) {
        if !self.open {
            return;
        }
        let builder = egui::ViewportBuilder::default()
            .with_title("Simulator — the plant, not the tool")
            .with_inner_size(WINDOW * theme.size.sim_panel_width);
        let id = egui::ViewportId::from_hash_of("simulator");
        let closed = ctx.show_viewport_immediate(id, builder, |ui, _| {
            self.contents(ui, theme, readings);
            ui.input(|i| i.viewport().close_requested())
        });
        if closed {
            self.open = false;
        }
    }

    /// What is in the window.
    pub fn contents(&mut self, ui: &mut Ui, theme: &Theme, readings: Readings<'_>) {
        // The application may be drawn in another style, or in none.
        let style = vc_theme::style(ui.style(), theme);
        ui.set_style(style);
        self.refresh();
        self.used |=
            ui.input(|i| !i.events.is_empty() || i.pointer.is_moving() || i.pointer.any_down());
        let typing = ui.ctx().egui_wants_keyboard_input() || egui::Popup::is_any_open(ui.ctx());
        if !typing && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.selected = None;
        }
        if !typing && self.pace.is_some() && ui.input(|i| i.key_pressed(egui::Key::Space)) {
            self.pause_or_resume();
        }
        egui::Panel::top("sim bar").show(ui, |ui| self.bar(ui, theme));
        egui::Panel::top("sim tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(theme.size.control_height);
                for (n, tab) in self.tabs.iter().enumerate() {
                    ui.selectable_value(&mut self.tab, n, &tab.title);
                }
            });
        });
        egui::Panel::right("sim panel")
            .resizable(false)
            .exact_size(theme.size.sim_panel_width)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.side(ui, theme, readings));
            });
        egui::Panel::bottom("sim faults").show(ui, |ui| self.list(ui, theme));
        egui::CentralPanel::default().show(ui, |ui| self.picture(ui, theme, readings));
    }

    fn bar(&mut self, ui: &mut Ui, theme: &Theme) {
        ui.horizontal(|ui| {
            ui.set_min_height(theme.size.control_height);
            ui.label(RichText::new("Simulator").strong());
            ui.colored_label(
                theme.color.text.secondary,
                "a model of the plant, not the tool and not its hardware",
            );
            ui.separator();
            let ms = self.now.cycle.saturating_mul(self.cycle_ms.into());
            ui.label(format!("Bus time {:.2} s", ms as f64 / 1000.0));
            self.pace_controls(ui, theme);
            ui.separator();
            if let Some(tab) = self.tabs.get_mut(self.tab) {
                let full = !tab.view.fit && tab.view.zoom == 1.0;
                if ui.selectable_label(full, "Full size").clicked() {
                    tab.view = View::FULL_SIZE;
                }
                if ui.selectable_label(tab.view.fit, "Fit").clicked() {
                    tab.view = View::FIT;
                }
                ui.colored_label(theme.color.text.secondary, "Drag to move, scroll to zoom");
            }
            // What acts on the whole tool, each a part that can be clicked.
            let whole = &self.handle.description().whole;
            for (target, word) in [(Target::Bus, "Bus"), (Target::Plant, "Air")] {
                if !whole.iter().any(|(t, _)| *t == target) {
                    continue;
                }
                ui.separator();
                let fault = self.in_force().find(|f| f.fault.target == target);
                let text = match fault {
                    Some(f) => RichText::new(format!("{word}: {}", f.fault.kind.name()))
                        .color(theme.color.error.text),
                    None => RichText::new(format!("{word}: all right")),
                };
                let this = Selected::Whole(target);
                if ui
                    .selectable_label(self.selected == Some(this), text)
                    .clicked()
                {
                    self.selected = Some(this);
                }
            }
        });
    }

    /// A signal as a person names it: its device, or else itself.
    fn name(&self, signal: usize) -> &str {
        let Some(name) = self.names.get(signal) else {
            return "";
        };
        name.device.as_deref().unwrap_or(&name.signal)
    }

    /// A part as a person names it. A chamber is its gauge's system.
    fn part_name<'a>(&'a self, part: &'a Part) -> &'a str {
        let Target::Signal(signal) = part.target else {
            return &part.name;
        };
        let name = self.name(signal);
        match (part.kind, name.split_once('.')) {
            (PartKind::Chamber, Some((system, _))) if self.has_device(signal) => system,
            _ => name,
        }
    }

    fn signal_name(&self, signal: usize) -> &str {
        self.names.get(signal).map_or("", |n| &n.signal)
    }

    fn has_device(&self, signal: usize) -> bool {
        self.names.get(signal).is_some_and(|n| n.device.is_some())
    }

    /// What the tool reads of a part, one text for each input it writes.
    fn reads(&self, part: &Part, readings: Readings<'_>) -> Vec<String> {
        let one = |(role, signal): &(&str, usize)| {
            let text = readings(*signal).text;
            match *role {
                "reads" => text,
                role => format!("{role} {text}"),
            }
        };
        part.writes.iter().map(one).collect()
    }

    /// The picture, on a canvas that is dragged and zoomed.
    fn picture(&mut self, ui: &mut Ui, theme: &Theme, readings: Readings<'_>) {
        let look_at = self.look_at.take();
        let Some(tab) = self.tabs.get_mut(self.tab) else {
            ui.label("The simulator models nothing of this tool.");
            return;
        };
        let gap = theme.space.xl + theme.space.m;
        // Room for what a line carries to be written on it.
        let gap = Vec2::new(gap * ACROSS, gap);
        let tile = Vec2::new(TILE_WIDTH, TILE_HEIGHT) * theme.size.sim_part;
        let pitch = tile + gap;
        let whole = Vec2::from(tab.plan.size) * pitch;
        let room = ui.available_rect_before_wrap();
        // The tiles lie on it and take the clicks, and it takes every drag.
        let canvas = ui.allocate_rect(room, Sense::click_and_drag());
        tab.view.follow(ui, &canvas, whole, theme.size.sim_part);
        let tiles = tab.plan.tiles.iter();
        let tiles = tiles.map(|t| (Selected::Part(t.part), t.at, t.columns));
        let marks = tab.plan.marks.iter();
        let marks = marks.map(|(m, at)| (Selected::Mark(*m), *at, 1.0));
        let mut all = tiles.chain(marks);
        if let Some((_, at, columns)) = all.find(|(what, ..)| Some(*what) == look_at) {
            let at = Vec2::from(at) * pitch;
            let size = pitch * Vec2::new(columns, 1.0);
            let part = Rect::from_min_size(at.to_pos2(), size);
            tab.view.show(part, room.size());
        }
        let View { offset, zoom, .. } = tab.view;
        let scale = Scale {
            origin: room.min + offset,
            pitch: pitch * zoom,
            gap: gap * zoom,
            zoom,
        };
        let plan = tab.plan.clone();
        if canvas.clicked() {
            self.selected = None;
        }
        ui.scope(|ui| {
            ui.shrink_clip_rect(room);
            self.paint(ui, &plan, scale, theme, readings);
        });
    }

    fn paint(
        &mut self,
        ui: &mut Ui,
        plan: &Plan,
        scale: Scale,
        theme: &Theme,
        readings: Readings<'_>,
    ) {
        let view = &theme.color.viewport;
        let painter = ui.painter().clone();
        for pipe in &plan.pipes {
            let colour = if self.carries(pipe.flow) {
                theme.color.sim.flow
            } else {
                view.line
            };
            let (a, b) = (scale.at(pipe.from), scale.at(pipe.to));
            let under = (b - a).normalized() * scale.gap * UNDER;
            let width = theme.size.focus_width * 2.0 * scale.zoom;
            painter.line_segment([a - under, b + under], Stroke::new(width, colour));
        }
        for frame in &plan.frames {
            let size = Vec2::from(frame.size) * scale.pitch;
            let rect = Rect::from_min_size(scale.at(frame.at), size);
            painter.rect(
                rect.shrink2(scale.gap / 4.0),
                theme.radius.l,
                theme.color.panel.sunken,
                Stroke::new(theme.size.focus_width, theme.color.border.strong),
                StrokeKind::Inside,
            );
        }
        for (title, at) in &plan.headings {
            painter.text(
                scale.at(*at) + scale.gap / 2.0,
                egui::Align2::LEFT_TOP,
                title,
                FontId::proportional(theme.font.body * scale.zoom),
                view.label,
            );
        }
        for pipe in &plan.pipes {
            if let Flow::Gas(path) = pipe.flow {
                self.arrow(ui, scale, pipe, path, theme);
            }
        }
        for label in &plan.labels {
            self.flow_label(ui, scale, label, theme);
        }
        let mut clicked = None;
        for (mark, at) in &plan.marks {
            if self.mark(ui, scale, *mark, *at, theme) {
                clicked = Some(Selected::Mark(*mark));
            }
        }
        for tile in &plan.tiles {
            let size = scale.pitch * Vec2::new(tile.columns, 1.0);
            let rect = Rect::from_min_size(scale.at(tile.at), size).shrink2(scale.gap / 2.0);
            if self.tile(ui, scale, tile.part, rect, theme, readings) {
                clicked = Some(Selected::Part(tile.part));
            }
        }
        if clicked.is_some() {
            self.selected = clicked;
        }
    }

    fn carries(&self, flow: Flow) -> bool {
        match flow {
            Flow::Above0(n) => {
                let part = &self.handle.description().parts[n];
                self.now
                    .values
                    .get(part.values.start)
                    .is_some_and(|v| *v > 0.0)
            }
            Flow::Gas(n) => self.path_flows(n) != 0.0,
        }
    }

    /// The pump behind the foreline of the chamber that is part `n`: it runs
    /// unless a fault has stopped it.
    fn pump_runs(&self, n: usize) -> bool {
        let target = self.handle.description().parts[n].target;
        let mut faults = self.now.faults.iter().flatten();
        !faults.any(|f| f.fault.target == target && f.fault.kind == vc_sim::FaultKind::PumpOff)
    }

    /// A foreline, or the pump behind it. True when it was clicked.
    fn mark(&self, ui: &mut Ui, scale: Scale, mark: Mark, at: Place, theme: &Theme) -> bool {
        let rect = Rect::from_min_size(scale.at(at), scale.pitch).shrink2(scale.gap / 2.0);
        let (n, title) = (mark.chamber(), mark.title());
        let truth = self.mark_truth(mark);
        let chamber = self.part_name(&self.handle.description().parts[n]);
        let id = ui.scope_id().with(("mark", title, n));
        let response = ui.interact(rect, id, Sense::click());
        let chosen = self.selected == Some(Selected::Mark(mark));
        let mut label = format!("{chamber} {title}: {ACTUAL} {truth}");
        let mut inside = rect.shrink(theme.space.m * scale.zoom);
        let part = &self.handle.description().parts[n];
        let faults = self.on_part(part).into_iter().map(|(_, row)| row);
        let faults: Vec<_> = faults.filter(|row| mark.has(row.kind)).collect();
        for row in &faults {
            label += &format!("; faults: {}", row.title);
        }
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, &label));
        if let Mark::RoughingPump(_) = mark {
            // No part of its own, and nothing it reads or is told by the tool.
            ui.painter().rect(
                rect,
                theme.radius.m,
                theme.color.panel.background,
                Stroke::new(theme.size.border_width, theme.color.border.strong),
                StrokeKind::Inside,
            );
        }
        if chosen || response.hovered() {
            let (width, colour) = if chosen {
                (theme.size.focus_width, theme.color.viewport.device.selected)
            } else {
                (theme.size.border_width, theme.color.border.strong)
            };
            let stroke = Stroke::new(width, colour);
            ui.painter()
                .rect_stroke(rect, theme.radius.m, stroke, StrokeKind::Inside);
        }
        let layers: Vec<Layer> = faults.iter().map(|row| row.layer).collect();
        let side = theme.size.interlock_badge * scale.zoom;
        inside = badges(ui, inside, side, &layers, theme);
        let mut text = Text::new(theme, scale.zoom);
        text.line(title, theme.font.body, theme.color.viewport.label);
        text.pair(ACTUAL, &truth, theme.font.value, theme.color.sim.truth);
        text.paint(ui, inside);
        response.clicked()
    }

    /// How a foreline, or the pump behind it, really is.
    fn mark_truth(&self, mark: Mark) -> String {
        let part = &self.handle.description().parts[mark.chamber()];
        match mark {
            Mark::Foreline(_) => words::value(part, &self.now, "foreline").unwrap_or_default(),
            Mark::RoughingPump(n) if self.pump_runs(n) => "runs".to_owned(),
            Mark::RoughingPump(_) => "stopped".to_owned(),
        }
    }

    /// One part: its symbol, its names, how it is, and what is read of it.
    /// True when it was clicked.
    fn tile(
        &self,
        ui: &mut Ui,
        scale: Scale,
        n: usize,
        rect: Rect,
        theme: &Theme,
        readings: Readings<'_>,
    ) -> bool {
        let plant = self.handle.description();
        let part = &plant.parts[n];
        let name = self.part_name(part);
        let mut truth = words::truth(plant, &self.now, n);
        if part.kind == PartKind::Chamber {
            // Its foreline is drawn by itself.
            truth.retain(|t| !t.starts_with("foreline"));
        }
        let reads = self.reads(part, readings);
        let response = ui.interact(rect, ui.scope_id().with(("part", n)), Sense::click());
        let mut label = format!("{name}, {}", words::kind(part.kind));
        if !truth.is_empty() {
            label += &format!(": {ACTUAL} {}", truth.join(", "));
        }
        if !reads.is_empty() {
            label += &format!("; {READS} {}", reads.join(", "));
        }
        let chosen = self.selected == Some(Selected::Part(n));
        let mut faults = self.on_part(part);
        // That one is marked at the pump.
        faults.retain(|(_, row)| row.kind != FaultKind::PumpOff);
        if !faults.is_empty() {
            let titles: Vec<&str> = faults.iter().map(|(_, row)| row.title).collect();
            label += &format!("; faults: {}", titles.join(", "));
        }
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, chosen, &label));
        self.outline(ui, &response, rect, chosen, part.kind, theme);

        let pad = theme.space.s * scale.zoom;
        let inside = rect.shrink(pad);
        let mut head = Text::new(theme, scale.zoom);
        head.line(name, theme.font.body, theme.color.viewport.label);
        let chamber = part.kind == PartKind::Chamber;
        if !chamber {
            // An MFC and its gas line are one device, so the kind is said.
            let what = format!("{}, {}", words::kind(part.kind), part.name);
            head.line(&what, theme.font.small, theme.color.text.secondary);
        }
        // What it does wrong is marked at its name, and what is read wrong at
        // the reading.
        let (wrong, misread): (Vec<_>, Vec<_>) = faults
            .iter()
            .map(|(_, row)| row.layer)
            .partition(|layer| *layer != Layer::Sensing);
        let side = theme.size.interlock_badge * scale.zoom;
        let below = head.paint(ui, badges(ui, inside, side, &wrong, theme));
        let below = below.with_max_x(inside.right());
        let mut text = Text::new(theme, scale.zoom);
        let size = if chamber {
            theme.font.value
        } else {
            theme.font.small
        };
        for (k, line) in truth.iter().enumerate() {
            let word = if k == 0 { ACTUAL } else { "" };
            text.pair(word, line, size, theme.color.sim.truth);
        }
        let mut read = Text::new(theme, scale.zoom);
        if !reads.is_empty() {
            let reads = reads.join(", ");
            read.pair(READS, &reads, size, theme.color.sim.reading);
            read.at_most(LINES.saturating_sub(truth.len()).max(1));
        } else if has_no_sensor(part) {
            read.line("no sensor", size, theme.color.sim.reading);
        }
        if chamber {
            text.paint(ui, below);
            return response.clicked();
        }
        // Its symbol on the left, and what is said of it beside that.
        let symbol = theme.size.sim_part * scale.zoom;
        let at = below.min + Vec2::splat(symbol / 2.0);
        let size = symbol - 2.0 * pad;
        let share = words::share(part, &self.now);
        symbols::paint(ui.painter(), at, size, part.kind, share, theme);
        let rest = text.paint(ui, below.with_min_x(rect.left() + symbol + 2.0 * pad));
        read.paint(ui, badges(ui, rest, side, &misread, theme));
        response.clicked()
    }

    fn outline(
        &self,
        ui: &Ui,
        response: &Response,
        rect: Rect,
        chosen: bool,
        kind: PartKind,
        theme: &Theme,
    ) {
        // A chamber has its frame already.
        let quiet = kind == PartKind::Chamber;
        let stroke = if chosen {
            let selected = theme.color.viewport.device.selected;
            Stroke::new(theme.size.focus_width, selected)
        } else if response.hovered() {
            Stroke::new(theme.size.border_width, theme.color.border.strong)
        } else if quiet {
            Stroke::NONE
        } else {
            Stroke::new(theme.size.border_width, theme.color.border.default)
        };
        if !quiet {
            let fill = theme.color.panel.raised;
            ui.painter().rect_filled(rect, theme.radius.m, fill);
        }
        ui.painter()
            .rect_stroke(rect, theme.radius.m, stroke, StrokeKind::Inside);
    }

    /// The panel on the right: the part that is selected, and what is not
    /// simulated.
    fn side(&mut self, ui: &mut Ui, theme: &Theme, readings: Readings<'_>) {
        ui.add_space(theme.space.s);
        match self.selected {
            Some(Selected::Part(n)) => {
                self.details(ui, n, theme, readings);
                self.part_faults(ui, n, theme);
            }
            Some(Selected::Mark(mark)) => {
                self.mark_details(ui, mark, theme, readings);
                self.mark_faults(ui, mark, theme);
            }
            Some(Selected::Input(signal)) => self.input(ui, signal, theme, readings),
            Some(Selected::Whole(target)) => self.whole(ui, target, theme),
            None => {
                ui.label(
                    "Click a part to see how it actually is in the simulated plant, and \
                     what the tool reads of it, and to make something go wrong with it.",
                );
            }
        }
        ui.separator();
        egui::CollapsingHeader::new("Not simulated")
            .default_open(true)
            .show(ui, |ui| self.not_simulated(ui, theme));
    }

    fn details(&self, ui: &mut Ui, n: usize, theme: &Theme, readings: Readings<'_>) {
        let plant = self.handle.description();
        let part = &plant.parts[n];
        ui.heading(self.part_name(part));
        ui.colored_label(
            theme.color.text.secondary,
            format!("{}, {}", words::kind(part.kind), part.name),
        );
        if part.settings.is_empty() {
            ui.label(&part.details);
        }
        for (role, signal) in &part.follows {
            // Its own name says it already.
            if part.follows.len() == 1 && part.target == Target::Signal(*signal) {
                continue;
            }
            ui.colored_label(
                theme.color.text.secondary,
                format!("{role} {}", self.name(*signal)),
            );
        }
        actual(ui, &words::truth(plant, &self.now, n), theme);
        self.gas(ui, Selected::Part(n), theme);
        if !part.writes.is_empty() {
            ui.add_space(theme.space.s);
            ui.strong("The tool reads");
            for (role, signal) in &part.writes {
                let Reading { text, raw } = readings(*signal);
                let role = if *role == "reads" { "" } else { role };
                let text = format!("{role} {text} (raw {raw})");
                ui.colored_label(theme.color.sim.reading, text.trim_start());
            }
        } else if has_no_sensor(part) {
            ui.add_space(theme.space.s);
            ui.colored_label(
                theme.color.sim.reading,
                "No sensor: the tool cannot tell how it is.",
            );
        }
        settings(ui, part, SettingOf::Itself, theme);
    }

    /// A foreline, or the pump behind it, as a part is told.
    fn mark_details(&self, ui: &mut Ui, mark: Mark, theme: &Theme, readings: Readings<'_>) {
        let (n, plant) = (mark.chamber(), self.handle.description());
        let part = &plant.parts[n];
        ui.heading(format!("{} {}", self.part_name(part), mark.title()));
        let quiet = theme.color.text.secondary;
        let (what, of) = match mark {
            Mark::Foreline(_) => (
                "The line from the chamber's pumps to the roughing pump",
                SettingOf::Foreline,
            ),
            Mark::RoughingPump(_) => (
                "It always runs, but for a fault: the tool does not control it",
                SettingOf::RoughingPump,
            ),
        };
        ui.add(egui::Label::new(RichText::new(what).color(quiet)).wrap());
        actual(ui, &[self.mark_truth(mark)], theme);
        self.gas(ui, Selected::Mark(mark), theme);
        if let Mark::Foreline(_) = mark {
            ui.add_space(theme.space.s);
            ui.strong("The tool reads");
            let gauges = plan::seated(plant, n, Seat::ForelineGauge);
            let inputs: Vec<usize> = gauges
                .flat_map(|g| plant.parts[g].writes.iter().map(|w| w.1))
                .collect();
            for signal in &inputs {
                let Reading { text, raw } = readings(*signal);
                let text = format!("{} {text} (raw {raw})", self.name(*signal));
                ui.colored_label(theme.color.sim.reading, text);
            }
            if inputs.is_empty() {
                let text = "No gauge: the tool cannot tell its pressure.";
                ui.colored_label(theme.color.sim.reading, text);
            }
        }
        settings(ui, part, of, theme);
    }

    fn not_simulated(&mut self, ui: &mut Ui, theme: &Theme) {
        let colour = theme.color.sim.not_modelled;
        for line in NOT_MODELLED {
            ui.horizontal_top(|ui| {
                ui.colored_label(colour, "•");
                ui.add(egui::Label::new(RichText::new(*line).color(colour)).wrap());
            });
        }
        let plant = self.handle.description();
        let mut clicked = None;
        if !plant.fixed_inputs.is_empty() {
            ui.add_space(theme.space.m);
            ui.strong("Inputs that nothing writes");
            ui.colored_label(colour, "Click one to force it.");
            let status = |n: usize| self.names.get(n).is_some_and(|n| n.status_bit);
            let fixed = plant.fixed_inputs.iter().copied();
            let (bits, inputs): (Vec<_>, Vec<_>) =
                fixed.partition(|(signal, raw)| *raw == 0 && status(*signal));
            clicked = self.inputs(ui, &inputs, theme);
            if !bits.is_empty() {
                let title = format!("{} status bits of the analog terminals", bits.len());
                let header = egui::CollapsingHeader::new(title);
                let shown = header.show(ui, |ui| self.inputs(ui, &bits, theme));
                clicked = clicked.or(shown.body_returned.flatten());
            }
        }
        if !plant.unused_outputs.is_empty() {
            ui.add_space(theme.space.m);
            ui.strong("Outputs that nothing follows");
            for signal in &plant.unused_outputs {
                ui.colored_label(colour, self.both_names(*signal));
            }
        }
        if let Some(signal) = clicked {
            self.selected = Some(Selected::Input(signal));
        }
    }

    /// Inputs that nothing writes, with what each keeps, a line each; the one
    /// that was clicked.
    fn inputs(&self, ui: &mut Ui, inputs: &[(usize, i32)], theme: &Theme) -> Option<usize> {
        let mut clicked = None;
        for (signal, raw) in inputs {
            let name = self.both_names(*signal);
            let target = Target::Signal(*signal);
            let forced = self.in_force().find(|f| f.fault.target == target);
            let text = match forced.and_then(|f| f.fault.value) {
                Some(v) => {
                    RichText::new(format!("{name}, forced to {v}")).color(theme.color.sim.sensing)
                }
                None => RichText::new(format!("{name}, always {raw}"))
                    .color(theme.color.sim.not_modelled),
            };
            let chosen = self.selected == Some(Selected::Input(*signal));
            if ui.selectable_label(chosen, text).clicked() {
                clicked = Some(*signal);
            }
        }
        clicked
    }

    /// `do_h2.ch1 (chamber.v_h2)`, or the signal alone.
    fn both_names(&self, signal: usize) -> String {
        match self.names.get(signal) {
            Some(Name {
                signal,
                device: Some(device),
                ..
            }) => format!("{signal} ({device})"),
            Some(name) => name.signal.clone(),
            None => String::new(),
        }
    }
}

/// How something really is, under its heading.
fn actual(ui: &mut Ui, truth: &[String], theme: &Theme) {
    if truth.is_empty() {
        return;
    }
    ui.add_space(theme.space.s);
    ui.strong("Actual, in the simulated plant");
    for line in truth {
        ui.colored_label(theme.color.sim.truth, line);
    }
}

/// The numbers the bus file gives `of` of `part`, to fold away.
fn settings(ui: &mut Ui, part: &Part, of: SettingOf, theme: &Theme) {
    let these = part.settings.iter().filter(|s| s.of == of);
    let these: Vec<_> = these.collect();
    if these.is_empty() {
        return;
    }
    ui.add_space(theme.space.s);
    egui::CollapsingHeader::new("Parameters, from the bus file")
        .default_open(true)
        .show(ui, |ui| {
            for setting in these {
                ui.label(format!("• {}: {}", setting.name, setting.text));
            }
        });
}

/// The marks of `layers` at the top right of `rect`; what is left of it.
fn badges(ui: &Ui, rect: Rect, side: f32, layers: &[Layer], theme: &Theme) -> Rect {
    let mut right = rect.right();
    for layer in layers {
        let corner = Pos2::new(right - side, rect.top());
        let at = Rect::from_min_size(corner, Vec2::splat(side));
        badge(ui, at, *layer, theme);
        right = at.left() - theme.space.xs;
    }
    rect.with_max_x(right)
}

/// The mark of a fault in force: its layer's letter, in its colour.
fn badge(ui: &Ui, rect: Rect, layer: Layer, theme: &Theme) {
    let colour = faults::colour(layer, theme);
    let (letter, _) = faults::layer(layer);
    let painter = ui.painter();
    let stroke = Stroke::new(theme.size.border_width, colour);
    let fill = theme.color.panel.raised;
    painter.rect(rect, theme.radius.s, fill, stroke, StrokeKind::Inside);
    let font = FontId::proportional(rect.height() * LETTER);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        letter,
        font,
        colour,
    );
}

/// Moved by an output, and nothing tells the tool where it is.
fn has_no_sensor(part: &Part) -> bool {
    let moved = matches!(
        part.kind,
        PartKind::Valve | PartKind::Contactor | PartKind::Actuator
    );
    moved && part.writes.is_empty()
}

/// Tiles to points on the screen.
#[derive(Clone, Copy, Debug)]
struct Scale {
    origin: Pos2,
    /// From one tile to the next.
    pitch: Vec2,
    /// The space between two.
    gap: Vec2,
    zoom: f32,
}

impl Scale {
    fn at(self, place: Place) -> Pos2 {
        self.origin + Vec2::from(place) * self.pitch
    }
}

/// Lines of text in a tile, each cut off where the tile ends.
struct Text<'a> {
    theme: &'a Theme,
    zoom: f32,
    lines: Vec<LayoutJob>,
}

impl<'a> Text<'a> {
    fn new(theme: &'a Theme, zoom: f32) -> Self {
        Text {
            theme,
            zoom,
            lines: Vec::new(),
        }
    }

    fn format(&self, size: f32, colour: Color32) -> TextFormat {
        TextFormat::simple(FontId::proportional(size * self.zoom), colour)
    }

    fn line(&mut self, text: &str, size: f32, colour: Color32) {
        let mut job = LayoutJob::single_section(text.to_owned(), self.format(size, colour));
        job.wrap = TextWrapping::truncate_at_width(f32::INFINITY);
        self.lines.push(job);
    }

    /// `word`, small, and what it says.
    fn pair(&mut self, word: &str, text: &str, size: f32, colour: Color32) {
        let mut job = LayoutJob::default();
        if !word.is_empty() {
            let quiet = self.format(self.theme.font.small, self.theme.color.text.secondary);
            job.append(&format!("{word}:"), 0.0, quiet);
        }
        let space = if word.is_empty() {
            0.0
        } else {
            self.theme.space.s * self.zoom
        };
        job.append(text, space, self.format(size, colour));
        self.lines.push(job);
    }

    /// Cut the last pair off after so many lines.
    fn at_most(&mut self, lines: usize) {
        if let Some(job) = self.lines.last_mut() {
            job.wrap.max_rows = lines;
        }
    }

    /// Paint the lines from the top of `rect`; what is left of it.
    fn paint(self, ui: &Ui, rect: Rect) -> Rect {
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let mut y = rect.top();
        for mut job in self.lines {
            job.wrap.max_width = rect.width();
            let galley = painter.layout_job(job);
            let height = galley.size().y;
            // Each section has its own colour; this is for one that has none.
            let colour = self.theme.color.text.primary;
            painter.galley(Pos2::new(rect.left(), y), galley, colour);
            y += height;
        }
        rect.with_min_y(y.min(rect.bottom()))
    }
}

#[cfg(test)]
mod tests;
