//! The Behaviors tab (Goal 7): one subtab per owner, the tool first, each
//! with its behaviors drawn as trees and their statuses live.
//!
//! A behavior is sequencing for equipment protection and process
//! correctness. It is not a safety function.

use eframe::egui::{
    self, Align, Align2, Button, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo,
};
use vc_api::behavior::{
    BehaviorAction, BehaviorDescription, BehaviorId, Condition, Leaf, Mode, Owner,
    OwnerDescription, OwnerStatus, RunStatus, Tree,
};
use vc_api::interlock::pressure_holds;
use vc_api::{Command, DeviceStatus, IoDescription, Snapshot};
use vc_bt::{Kind, NodeId, NodeStatus};
use vc_device::BusTime;
use vc_gateway::{Gateway, Session};
use vc_theme::Theme;

/// How far a canvas zooms out and in.
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 2.0;
/// A line of text, as a share of its font size.
const LINE: f32 = 1.35;
/// The status mark, as a share of the small font.
const MARK: f32 = 0.9;

/// Where a canvas is looking.
#[derive(Clone, Copy, Debug)]
struct View {
    /// From the canvas's top left to the layout's origin, in points.
    offset: Vec2,
    zoom: f32,
    /// Fit the tree to the canvas at the next frame.
    fit: bool,
}

impl Default for View {
    fn default() -> Self {
        View {
            offset: Vec2::ZERO,
            zoom: 1.0,
            fit: true,
        }
    }
}

/// What is showing, per owner.
#[derive(Clone, Debug, Default)]
struct Shown {
    behavior: usize,
    node: Option<u16>,
    view: View,
    /// The behavior last seen starting, and when, to show a new start.
    seen: Option<(BehaviorId, BusTime)>,
}

/// The Behaviors tab.
#[derive(Debug, Default)]
pub struct Behaviors {
    /// The owner showing: its place in the description's owners.
    owner: usize,
    shown: Vec<Shown>,
}

/// What a click on the tab asks for.
pub type Asked = Option<Command>;

impl Behaviors {
    /// The right panel: the mode switch and state, the list of behaviors,
    /// and the selected node. Draw it before [`canvas`](Self::canvas).
    pub fn panel(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
    ) -> Asked {
        let description = gateway.description();
        let snapshot = gateway.snapshot();
        self.follow(description, snapshot);
        let owner = description.owners.get(self.owner)?;
        let status = snapshot.owners.get(self.owner).copied().unwrap_or_default();
        let mut asked = None;
        ui.heading(owner_title(description, owner));
        if let Owner::System(system) = owner.owner {
            asked = mode_switch(ui, gateway, session, system, status.mode);
        }
        let state = status
            .state
            .and_then(|s| owner.states.get(usize::from(s.0)))
            .map_or("unknown", String::as_str);
        ui.label(format!("State: {state}"));
        ui.add_space(theme.space.m);

        ui.label(RichText::new("Behaviors").strong());
        let shown = self.shown_mut();
        if owner.behaviors.is_empty() {
            ui.label(RichText::new("None in its behavior file.").color(theme.color.text.secondary));
        }
        for (n, behavior) in owner.behaviors.iter().enumerate() {
            let run = run_of(&status, n);
            if list_row(ui, theme, &behavior.name, run, shown.behavior == n) && shown.behavior != n
            {
                shown.behavior = n;
                shown.node = None;
                shown.view.fit = true;
            }
        }
        ui.add_space(theme.space.m);

        let shown = self.shown.get(self.owner).cloned().unwrap_or_default();
        if let (Some(behavior), Some(node)) = (owner.behaviors.get(shown.behavior), shown.node) {
            let live = live(gateway, &status, self.owner, shown.behavior);
            node_panel(
                ui,
                description,
                snapshot,
                theme,
                behavior,
                node,
                &status,
                live,
            );
        }
        asked
    }

    /// The subtabs, the behavior's header with Start and Stop, and its tree.
    pub fn canvas(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
    ) -> Asked {
        let description = gateway.description();
        let snapshot = gateway.snapshot();
        if description.owners.is_empty() {
            ui.label("This tool has no behaviors.");
            return None;
        }
        self.subtabs(ui, description, snapshot, theme);
        ui.add_space(theme.space.s);
        let owner = description.owners.get(self.owner)?;
        let status = snapshot.owners.get(self.owner).copied().unwrap_or_default();
        let index = self.shown_mut().behavior;
        let Some(behavior) = owner.behaviors.get(index) else {
            ui.label(format!(
                "{} has no behaviors yet.",
                owner_title(description, owner)
            ));
            return None;
        };
        let live = live(gateway, &status, self.owner, index);
        let id = BehaviorId(u8::try_from(index).unwrap_or(u8::MAX));
        let mut asked = None;
        ui.horizontal(|ui| {
            let title = behavior.title.as_deref().unwrap_or(&behavior.name);
            ui.label(RichText::new(title).strong());
            let run = if live { status.run } else { RunStatus::Idle };
            let mut text = run_text(run).to_owned();
            if run == RunStatus::Running {
                let elapsed = snapshot.now.since(status.started).as_secs_f32();
                text.push_str(&format!(" {elapsed:.1} s"));
            }
            ui.label(RichText::new(text).color(run_color(run, theme)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Fit").clicked() {
                    self.shown_mut().view.fit = true;
                }
                for (label, action) in [
                    ("Stop", BehaviorAction::Stop),
                    ("Start", BehaviorAction::Start),
                ] {
                    let command = Command::Behavior {
                        owner: owner.owner,
                        behavior: id,
                        action,
                    };
                    let check = gateway.check(session, Some(vc_gateway::Tab::Behaviors), &command);
                    let response = ui
                        .add_enabled(check.is_ok(), Button::new(label))
                        .on_disabled_hover_text(
                            check.err().map(|d| d.to_string()).unwrap_or_default(),
                        );
                    if response.clicked() {
                        asked = Some(command);
                    }
                }
            });
        });
        ui.add_space(theme.space.s);
        let statuses = live.then_some(&status);
        self.tree(ui, description, theme, behavior, statuses);
        asked
    }

    /// The owners' subtabs, each with a mark while it runs a behavior and
    /// after one failed.
    fn subtabs(
        &mut self,
        ui: &mut Ui,
        description: &IoDescription,
        snapshot: &Snapshot,
        theme: &Theme,
    ) {
        ui.horizontal(|ui| {
            for (n, owner) in description.owners.iter().enumerate() {
                let title = owner_title(description, owner);
                if ui
                    .add(Button::selectable(self.owner == n, &title))
                    .clicked()
                {
                    self.owner = n;
                }
                let run = snapshot.owners.get(n).map_or(RunStatus::Idle, |s| s.run);
                let mark = match run {
                    RunStatus::Running => Some((NodeStatus::Running, "running")),
                    RunStatus::Failed => Some((NodeStatus::Failure, "failed")),
                    _ => None,
                };
                if let Some((status, word)) = mark {
                    let size = Vec2::splat(theme.font.small);
                    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
                    let label = format!("{title} {word}");
                    response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &label));
                    paint_mark(
                        ui.painter(),
                        rect.center(),
                        rect.width() / 2.0,
                        status,
                        theme,
                        1.0,
                    );
                }
            }
        });
    }

    /// The tree, laid out, with pan, zoom, and selection.
    fn tree(
        &mut self,
        ui: &mut Ui,
        description: &IoDescription,
        theme: &Theme,
        behavior: &BehaviorDescription,
        statuses: Option<&OwnerStatus>,
    ) {
        let rect = ui.available_rect_before_wrap();
        let canvas = ui.allocate_rect(rect, Sense::click_and_drag());
        let label = format!("{} tree", behavior.name);
        canvas.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &label));
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, theme.radius.m, theme.color.viewport.background);

        // The boxes at a zoom of 1, measured with the theme's fonts.
        let contents: Vec<NodeText> = (0..behavior.tree.len())
            .map(|n| node_text(description, behavior, n))
            .collect();
        let heights: Vec<f32> = contents.iter().map(|c| c.height(theme)).collect();
        let boxes = layout(
            &behavior.tree,
            &heights,
            theme.size.behavior_node,
            theme.size.behavior_gap,
        );
        let bounds = boxes.iter().fold(Rect::NOTHING, |b, r| b.union(*r));

        let shown = self.shown_mut();
        let view = &mut shown.view;
        if view.fit && bounds.is_positive() {
            let margin = theme.size.behavior_gap;
            let room = rect.shrink(margin).size();
            view.zoom = (room.x / bounds.width())
                .min(room.y / bounds.height())
                .clamp(MIN_ZOOM, 1.0);
            let drawn = bounds.size() * view.zoom;
            view.offset = Vec2::new((rect.width() - drawn.x) / 2.0, margin)
                - bounds.min.to_vec2() * view.zoom;
            view.fit = false;
        }
        if canvas.dragged() {
            view.offset += canvas.drag_delta();
        }
        if canvas.hovered() {
            let zoom = ui.input(|i| i.zoom_delta());
            if zoom != 1.0 {
                let pointer = ui.input(|i| i.pointer.hover_pos()).unwrap_or(rect.center());
                let at = pointer - rect.min;
                let new = (view.zoom * zoom).clamp(MIN_ZOOM, MAX_ZOOM);
                // Keep the point under the pointer where it is.
                view.offset = at - (at - view.offset) * (new / view.zoom);
                view.zoom = new;
            }
        }
        let (offset, zoom) = (view.offset, view.zoom);
        let to_screen = |r: Rect| {
            Rect::from_min_size(rect.min + offset + r.min.to_vec2() * zoom, r.size() * zoom)
        };

        // Links first, under the boxes.
        let link = Stroke::new(theme.size.border_width, theme.color.behavior.link);
        for (n, parent) in boxes.iter().enumerate() {
            let parent = to_screen(*parent);
            let children: Vec<NodeId> = behavior.tree.children(node_id(n)).collect();
            for child in children {
                let Some(child) = boxes.get(child.index()) else {
                    continue;
                };
                let child = to_screen(*child);
                let middle = (parent.bottom() + child.top()) / 2.0;
                let points = vec![
                    parent.center_bottom(),
                    Pos2::new(parent.center().x, middle),
                    Pos2::new(child.center().x, middle),
                    child.center_top(),
                ];
                painter.add(egui::Shape::line(points, link));
            }
        }

        let mut selected = shown.node;
        if canvas.clicked() {
            selected = None;
        }
        for (n, (place, text)) in boxes.iter().zip(&contents).enumerate() {
            let screen = to_screen(*place);
            let status = statuses.map_or(NodeStatus::Idle, |s| {
                s.nodes.get(n).copied().unwrap_or_default()
            });
            let response = ui.interact(
                screen.intersect(rect),
                ui.scope_id().with(("behavior node", n)),
                Sense::click(),
            );
            let accessible = format!("{} {} {}", text.title, text.kind, status_word(status));
            response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &accessible));
            if response.clicked() {
                selected = u16::try_from(n).ok();
            }
            let is_selected = selected == u16::try_from(n).ok();
            paint_node(
                &painter,
                screen,
                text,
                status,
                is_selected,
                response.hovered(),
                theme,
                zoom,
            );
        }
        shown.node = selected;
    }

    /// When an owner starts a behavior, show it.
    fn follow(&mut self, description: &IoDescription, snapshot: &Snapshot) {
        self.shown
            .resize_with(description.owners.len(), Shown::default);
        if self.owner >= description.owners.len() {
            self.owner = 0;
        }
        for (shown, status) in self.shown.iter_mut().zip(snapshot.owners.iter()) {
            let Some(behavior) = status.behavior else {
                continue;
            };
            let now = Some((behavior, status.started));
            if status.run == RunStatus::Running && shown.seen != now {
                if shown.behavior != usize::from(behavior.0) {
                    shown.behavior = usize::from(behavior.0);
                    shown.node = None;
                    shown.view.fit = true;
                }
                shown.seen = now;
            }
        }
    }

    fn shown_mut(&mut self) -> &mut Shown {
        if self.shown.len() <= self.owner {
            self.shown.resize_with(self.owner + 1, Shown::default);
        }
        &mut self.shown[self.owner]
    }
}

/// The Manual / Behavior switch for system `system` (D75), each side
/// enabled by the gateway's check, with its reason on hover.
pub fn mode_switch(
    ui: &mut Ui,
    gateway: &Gateway,
    session: &Session,
    system: u16,
    mode: Mode,
) -> Asked {
    let mut asked = None;
    ui.horizontal(|ui| {
        for (label, side) in [
            ("Manual mode", Mode::Manual),
            ("Behavior mode", Mode::Behavior),
        ] {
            let command = Command::System { system, mode: side };
            let on = mode == side;
            let check = if on {
                Ok(())
            } else {
                gateway.check(session, Some(vc_gateway::Tab::Behaviors), &command)
            };
            let response = ui
                .add_enabled(check.is_ok(), Button::selectable(on, label))
                .on_disabled_hover_text(check.err().map(|d| d.to_string()).unwrap_or_default());
            if response.clicked() && !on {
                asked = Some(command);
            }
        }
    });
    asked
}

/// The statuses in the snapshot are of behavior `index` as drawn.
fn live(gateway: &Gateway, status: &OwnerStatus, owner: usize, index: usize) -> bool {
    status.behavior.map(|b| usize::from(b.0)) == Some(index) && gateway.statuses_current(owner)
}

/// How behavior `n` of an owner stands: the owner's run status if it is
/// the one running or last run, otherwise idle.
fn run_of(status: &OwnerStatus, n: usize) -> RunStatus {
    match status.behavior {
        Some(b) if usize::from(b.0) == n => status.run,
        _ => RunStatus::Idle,
    }
}

/// `Tool`, or the system's title.
fn owner_title(description: &IoDescription, owner: &OwnerDescription) -> String {
    match owner.owner {
        Owner::Tool => "Tool".to_owned(),
        Owner::System(n) => description
            .systems
            .get(usize::from(n))
            .map_or_else(|| owner.name.clone(), |s| s.title.clone()),
    }
}

fn run_text(run: RunStatus) -> &'static str {
    match run {
        RunStatus::Idle => "Idle",
        RunStatus::Running => "Running",
        RunStatus::Succeeded => "Succeeded",
        RunStatus::Failed => "Failed",
        RunStatus::Stopped => "Stopped",
    }
}

fn run_color(run: RunStatus, theme: &Theme) -> egui::Color32 {
    let b = &theme.color.behavior;
    match run {
        RunStatus::Idle | RunStatus::Stopped => b.idle,
        RunStatus::Running => b.running,
        RunStatus::Succeeded => b.succeeded,
        RunStatus::Failed => b.failed,
    }
}

fn status_word(status: NodeStatus) -> &'static str {
    match status {
        NodeStatus::Idle => "idle",
        NodeStatus::Running => "running",
        NodeStatus::Success => "success",
        NodeStatus::Failure => "failure",
    }
}

fn status_color(status: NodeStatus, theme: &Theme) -> egui::Color32 {
    let b = &theme.color.behavior;
    match status {
        NodeStatus::Idle => b.idle,
        NodeStatus::Running => b.running,
        NodeStatus::Success => b.succeeded,
        NodeStatus::Failure => b.failed,
    }
}

/// One row of the list: the name, and the run status by mark and word.
/// Its accessible label is `<name> <run status>`.
fn list_row(ui: &mut Ui, theme: &Theme, name: &str, run: RunStatus, selected: bool) -> bool {
    let height = theme.size.control_height;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let label = format!("{name} {}", run_text(run));
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, selected, &label));
    let painter = ui.painter();
    let visuals = &theme.color;
    if selected {
        painter.rect_filled(rect, theme.radius.s, visuals.selection.background);
    } else if response.hovered() {
        painter.rect_filled(rect, theme.radius.s, visuals.control.hovered);
    }
    let text = if selected {
        visuals.selection.text
    } else {
        visuals.text.primary
    };
    painter.text(
        rect.left_center() + Vec2::X * theme.space.m,
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(theme.font.body),
        text,
    );
    let word = painter.text(
        rect.right_center() - Vec2::X * theme.space.m,
        Align2::RIGHT_CENTER,
        run_text(run),
        FontId::proportional(theme.font.small),
        run_color(run, theme),
    );
    let mark = match run {
        RunStatus::Running => Some(NodeStatus::Running),
        RunStatus::Succeeded => Some(NodeStatus::Success),
        RunStatus::Failed => Some(NodeStatus::Failure),
        RunStatus::Idle | RunStatus::Stopped => None,
    };
    if let Some(mark) = mark {
        let radius = theme.font.small * MARK / 2.0;
        let at = word.left_center() - Vec2::X * (radius + theme.space.s);
        paint_mark(painter, at, radius, mark, theme, 1.0);
    }
    response.clicked()
}

/// What a node's box says.
#[derive(Clone, Debug, PartialEq)]
struct NodeText {
    /// The kind as a behavior file writes it: `wait_until`.
    kind: &'static str,
    /// The kind as a person reads it: `Wait until`.
    kind_label: &'static str,
    title: String,
    /// What it does, a line each: its commands, conditions, or target.
    lines: Vec<String>,
}

impl NodeText {
    /// The box's height at a zoom of 1.
    fn height(&self, theme: &Theme) -> f32 {
        let small = theme.font.small * LINE;
        let kind = if self.shows_kind() { small } else { 0.0 };
        theme.space.m * 2.0 + kind + theme.font.body * LINE + small * self.lines.len() as f32
    }

    /// A made title that only repeats the kind leaves the kind out.
    fn shows_kind(&self) -> bool {
        self.title != self.kind_label
    }
}

fn node_id(n: usize) -> NodeId {
    NodeId(u16::try_from(n).unwrap_or(u16::MAX))
}

/// The text of node `n` of `behavior`.
fn node_text(description: &IoDescription, behavior: &BehaviorDescription, n: usize) -> NodeText {
    let tree = &behavior.tree;
    let id = node_id(n);
    let title = behavior.nodes.get(n).cloned().unwrap_or_default();
    let Some(node) = tree.node(id) else {
        return NodeText {
            kind: "",
            kind_label: "",
            title,
            lines: Vec::new(),
        };
    };
    let conditions = |tree: &Tree| -> Vec<String> {
        tree.conditions(id)
            .iter()
            .map(|c| condition_text(description, c))
            .collect()
    };
    let (kind, kind_label, lines) = match node.kind {
        Kind::Sequence => ("sequence", "Sequence", Vec::new()),
        Kind::Selector => ("selector", "Selector", Vec::new()),
        Kind::Parallel => ("parallel", "Parallel", Vec::new()),
        Kind::Repeat { .. } => ("repeat", "Repeat", Vec::new()),
        Kind::Invert => ("invert", "Invert", Vec::new()),
        Kind::Success => ("success", "Success", Vec::new()),
        Kind::Failure => ("failure", "Failure", Vec::new()),
        Kind::Wait(_) => ("wait", "Wait", Vec::new()),
        Kind::Check { .. } => ("check", "Check", conditions(tree)),
        Kind::WaitUntil { timeout, .. } => {
            let mut lines = conditions(tree);
            if let Some(t) = timeout {
                lines.push(format!("up to {} s", seconds(t.as_secs_f32())));
            }
            ("wait_until", "Wait until", lines)
        }
        Kind::Leaf(Leaf::SetState(_)) => ("set_state", "Set state", Vec::new()),
        Kind::Leaf(ref leaf @ Leaf::Command { timeout, .. }) => {
            let mut lines: Vec<String> = leaf
                .commands()
                .map(|c| {
                    let device = description.devices.get(c.device.index());
                    let name = device.map_or("?", |d| short(&d.name));
                    let id = device
                        .and_then(|d| vc_api::registry::device_command_id(d.kind, c.command))
                        .map_or("?", |id| id.as_str());
                    let value = c
                        .command
                        .value()
                        .map(|v| format!(" {v} {}", device.map_or("", |d| d.unit.as_str())))
                        .unwrap_or_default();
                    let until = c
                        .until
                        .map(|u| format!(" until {}", u.name()))
                        .unwrap_or_default();
                    format!("{name} {id}{}{until}", value.trim_end())
                })
                .collect();
            if let Some(t) = timeout {
                lines.push(format!("up to {} s", seconds(t.as_secs_f32())));
            }
            ("command", "Command", lines)
        }
        Kind::Leaf(Leaf::Run { system, behavior }) => {
            let target = description
                .owner(Owner::System(system))
                .map(|(_, o)| {
                    let b = o.behaviors.get(usize::from(behavior.0));
                    format!("{}.{}", o.name, b.map_or("?", |b| b.name.as_str()))
                })
                .unwrap_or_default();
            ("run", "Run", vec![target])
        }
    };
    NodeText {
        kind,
        kind_label,
        title,
        lines,
    }
}

/// `chamber.v_rough` is `v_rough` within its system.
fn short(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// `0.5`, `60`.
fn seconds(s: f32) -> String {
    let text = format!("{s:.1}");
    text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
}

fn condition_text(description: &IoDescription, condition: &Condition) -> String {
    let device = |d: vc_api::DeviceId| description.devices.get(d.index());
    match *condition {
        Condition::State { device: d, state } => {
            format!(
                "{} {}",
                device(d).map_or("?", |d| short(&d.name)),
                state.name()
            )
        }
        Condition::Pressure {
            device: d,
            above,
            below,
        } => {
            let info = device(d);
            let name = info.map_or("?", |d| short(&d.name));
            let unit = info.map_or("", |d| d.unit.as_str());
            match (above, below) {
                (Some(a), Some(b)) => format!("{name} between {a} and {b} {unit}"),
                (Some(a), None) => format!("{name} above {a} {unit}"),
                (None, Some(b)) => format!("{name} below {b} {unit}"),
                (None, None) => name.to_owned(),
            }
        }
        Condition::Signal { signal, on } => {
            let name = description
                .signals
                .get(signal.index())
                .map_or("?", |s| s.name.as_str());
            format!("{name} {}", if on { "on" } else { "off" })
        }
        Condition::SystemState { system, state } => {
            match description.owner(Owner::System(system)) {
                Some((_, o)) => {
                    let state = o
                        .states
                        .get(usize::from(state.0))
                        .map_or("?", String::as_str);
                    format!("{} is {state}", o.name)
                }
                None => "?".to_owned(),
            }
        }
    }
}

/// Whether `condition` holds as of `snapshot`, by the rules the cyclic
/// task uses (D65).
fn condition_holds(
    description: &IoDescription,
    snapshot: &Snapshot,
    condition: &Condition,
) -> bool {
    match *condition {
        Condition::State { device, state } => snapshot
            .devices
            .get(device.index())
            .is_some_and(|s| state.holds(s)),
        Condition::Pressure {
            device,
            above,
            below,
        } => match snapshot.devices.get(device.index()) {
            Some(DeviceStatus::Gauge(g)) => pressure_holds(g, above, below),
            _ => false,
        },
        Condition::Signal { signal, on } => {
            let n = signal.index();
            snapshot.valid.get(n) == Some(&true) && snapshot.raw.get(n).map(|r| *r != 0) == Some(on)
        }
        Condition::SystemState { system, state } => description
            .owner(Owner::System(system))
            .and_then(|(n, _)| snapshot.owners.get(n))
            .is_some_and(|s| s.state == Some(state)),
    }
}

/// The tree laid out at a zoom of 1: the root at the top, each node's
/// children left to right in their order, a row per depth as tall as its
/// tallest box. Each leaf has a column of its own and each parent is
/// centred over its children, so no two boxes overlap. Rect `n` is node
/// `n`'s. Nothing about positions is saved.
pub fn layout(tree: &Tree, heights: &[f32], width: f32, gap: f32) -> Vec<Rect> {
    let n = tree.len();
    let mut depth = vec![0usize; n];
    let mut x = vec![0.0f32; n];
    let mut next = 0.0f32;
    // Nodes are stored depth first, a parent before its children, so one
    // pass sets depths and a pass backwards sets each parent from its
    // children; leaves take columns in order on the way.
    for id in 0..n {
        let below = depth[id] + 1;
        for child in tree.children(node_id(id)) {
            if let Some(d) = depth.get_mut(child.index()) {
                *d = below;
            }
        }
    }
    for (id, x) in x.iter_mut().enumerate() {
        if tree.children(node_id(id)).next().is_none() {
            *x = next;
            next += width + gap;
        }
    }
    for id in (0..n).rev() {
        let children: Vec<NodeId> = tree.children(node_id(id)).collect();
        if let (Some(first), Some(last)) = (children.first(), children.last()) {
            x[id] = (x[first.index()] + x[last.index()]) / 2.0;
        }
    }
    let rows = depth.iter().max().map_or(0, |d| d + 1);
    let mut row_height = vec![0.0f32; rows];
    for id in 0..n {
        let h = heights.get(id).copied().unwrap_or(0.0);
        row_height[depth[id]] = row_height[depth[id]].max(h);
    }
    let mut row_top = vec![0.0f32; rows];
    for r in 1..rows {
        row_top[r] = row_top[r - 1] + row_height[r - 1] + gap;
    }
    (0..n)
        .map(|id| {
            let h = heights.get(id).copied().unwrap_or(0.0);
            Rect::from_min_size(Pos2::new(x[id], row_top[depth[id]]), Vec2::new(width, h))
        })
        .collect()
}

/// A status by shape as well as colour: a ring for idle, a dot for
/// running, a tick for success, a cross for failure.
fn paint_mark(
    painter: &egui::Painter,
    at: Pos2,
    radius: f32,
    status: NodeStatus,
    theme: &Theme,
    zoom: f32,
) {
    let color = status_color(status, theme);
    let stroke = Stroke::new(theme.size.focus_width * zoom.max(MIN_ZOOM * 2.0), color);
    match status {
        NodeStatus::Idle => {
            painter.circle_stroke(
                at,
                radius * 0.8,
                Stroke::new(theme.size.border_width, color),
            );
        }
        NodeStatus::Running => {
            painter.circle_filled(at, radius, color);
        }
        NodeStatus::Success => {
            let points = vec![
                at + Vec2::new(-radius, 0.0),
                at + Vec2::new(-radius * 0.3, radius * 0.7),
                at + Vec2::new(radius, -radius * 0.7),
            ];
            painter.add(egui::Shape::line(points, stroke));
        }
        NodeStatus::Failure => {
            let d = radius * 0.8;
            painter.line_segment([at + Vec2::new(-d, -d), at + Vec2::new(d, d)], stroke);
            painter.line_segment([at + Vec2::new(-d, d), at + Vec2::new(d, -d)], stroke);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_node(
    painter: &egui::Painter,
    rect: Rect,
    text: &NodeText,
    status: NodeStatus,
    selected: bool,
    hovered: bool,
    theme: &Theme,
    zoom: f32,
) {
    let c = &theme.color;
    painter.rect_filled(rect, theme.radius.m * zoom, c.panel.raised);
    let (width, color) = match (selected, status) {
        (true, _) => (theme.size.focus_width, c.selection.border),
        (false, NodeStatus::Idle) if hovered => (theme.size.border_width, c.border.focus),
        (false, NodeStatus::Idle) => (theme.size.border_width, c.border.strong),
        (false, status) => (theme.size.focus_width, status_color(status, theme)),
    };
    painter.rect_stroke(
        rect,
        theme.radius.m * zoom,
        Stroke::new(width, color),
        StrokeKind::Inside,
    );

    let pad = theme.space.m * zoom;
    let small = FontId::proportional(theme.font.small * zoom);
    let body = FontId::proportional(theme.font.body * zoom);
    let radius = theme.font.small * MARK * zoom / 2.0;
    paint_mark(
        painter,
        rect.right_top() + Vec2::new(-pad - radius, pad + radius),
        radius,
        status,
        theme,
        zoom,
    );
    let mut y = rect.top() + pad;
    let left = rect.left() + pad;
    let clip = painter.with_clip_rect(rect.shrink(pad / 2.0));
    if text.shows_kind() {
        clip.text(
            Pos2::new(left, y),
            Align2::LEFT_TOP,
            text.kind_label,
            small.clone(),
            c.text.secondary,
        );
        y += theme.font.small * LINE * zoom;
    }
    clip.text(
        Pos2::new(left, y),
        Align2::LEFT_TOP,
        &text.title,
        body,
        c.text.primary,
    );
    y += theme.font.body * LINE * zoom;
    for line in &text.lines {
        clip.text(
            Pos2::new(left, y),
            Align2::LEFT_TOP,
            line,
            small.clone(),
            c.text.secondary,
        );
        y += theme.font.small * LINE * zoom;
    }
}

/// What the selected node is doing, or why it failed.
#[allow(clippy::too_many_arguments)]
fn node_panel(
    ui: &mut Ui,
    description: &IoDescription,
    snapshot: &Snapshot,
    theme: &Theme,
    behavior: &BehaviorDescription,
    node: u16,
    status: &OwnerStatus,
    live: bool,
) {
    let n = usize::from(node);
    let tree = &behavior.tree;
    let Some(info) = tree.node(NodeId(node)) else {
        return;
    };
    let text = node_text(description, behavior, n);
    let state = if live {
        status.nodes.get(n).copied().unwrap_or_default()
    } else {
        NodeStatus::Idle
    };
    ui.label(RichText::new("Node").strong());
    ui.label(RichText::new(&text.title).strong());
    ui.label(format!("{} · {}", text.kind_label, status_word(state)));

    // Elapsed, against its timeout if it has one.
    let limit = match info.kind {
        Kind::Wait(d) => Some(d),
        Kind::WaitUntil { timeout, .. } => timeout,
        Kind::Leaf(Leaf::Command { timeout, .. }) => timeout,
        _ => None,
    };
    if state == NodeStatus::Running {
        let started = status.node_started.get(n).copied().unwrap_or_default();
        let elapsed = snapshot.now.since(started).as_secs_f32();
        let text = match limit {
            Some(l) => format!("{elapsed:.1} / {:.1} s", l.as_secs_f32()),
            None => format!("{elapsed:.1} s"),
        };
        ui.label(text);
    }

    let met = |holds: bool| if holds { "met" } else { "not met" };
    for condition in tree.conditions(NodeId(node)) {
        let holds = condition_holds(description, snapshot, condition);
        ui.label(format!(
            "{}: {}",
            condition_text(description, condition),
            met(holds)
        ));
    }
    if let Kind::Leaf(ref leaf @ Leaf::Command { .. }) = info.kind {
        for (c, line) in leaf.commands().zip(&text.lines) {
            let reached = match c.until {
                Some(until) => snapshot
                    .devices
                    .get(c.device.index())
                    .is_some_and(|s| until.holds(s)),
                None => true,
            };
            let word = if c.until.is_none() {
                "sent"
            } else if reached {
                "reached"
            } else {
                "not yet"
            };
            ui.label(format!("{line}: {word}"));
        }
    }
    if let Kind::Leaf(Leaf::Run { system, .. }) = info.kind
        && let Some((o, owner)) = description.owner(Owner::System(system))
    {
        let run = snapshot.owners.get(o).map_or(RunStatus::Idle, |s| s.run);
        ui.label(format!("{}: {}", owner.name, run_text(run)));
    }
    if live
        && status.run == RunStatus::Failed
        && let Some(failure) = status.failure
        && failure.node == node
    {
        let why = vc_gateway::log::failure_text(description, failure.reason);
        ui.label(RichText::new(format!("Failed: {why}")).color(theme.color.behavior.failed));
    }
    if live
        && status.run == RunStatus::Stopped
        && n == 0
        && let Some(cause) = status.stopped_by
    {
        ui.label(format!("Stopped: {}", cause.text()));
    }
}

#[cfg(test)]
mod tests {
    use vc_bt::Spec;

    use super::*;

    fn leaf() -> Spec<Leaf, Condition> {
        Spec::Success
    }

    #[test]
    fn the_root_is_on_top_and_children_go_left_to_right_without_overlap() {
        // sequence(success, selector(success, success, success), success)
        let tree = Tree::build(Spec::Sequence(vec![
            leaf(),
            Spec::Selector(vec![leaf(), leaf(), leaf()]),
            leaf(),
        ]))
        .unwrap();
        let heights = vec![40.0; tree.len()];
        let boxes = layout(&tree, &heights, 100.0, 20.0);
        assert_eq!(boxes.len(), tree.len());
        // The root is above everything, and centred over its children.
        let root = boxes[0];
        assert!(boxes[1..].iter().all(|b| b.top() > root.bottom()));
        let children: Vec<Rect> = tree.children(NodeId(0)).map(|c| boxes[c.index()]).collect();
        assert_eq!(children.len(), 3);
        assert!(children.windows(2).all(|w| w[0].right() < w[1].left()));
        let span = (children[0].center().x + children[2].center().x) / 2.0;
        assert!((root.center().x - span).abs() < 0.01);
        // The selector's three children are a row further down.
        let selector = tree.children(NodeId(0)).nth(1).unwrap();
        for grandchild in tree.children(selector) {
            assert!(boxes[grandchild.index()].top() > boxes[selector.index()].bottom());
        }
        // No two boxes overlap.
        for (a, ra) in boxes.iter().enumerate() {
            for rb in &boxes[a + 1..] {
                assert!(!ra.intersects(*rb), "{ra:?} {rb:?}");
            }
        }
    }

    #[test]
    fn a_row_is_as_tall_as_its_tallest_box() {
        let tree = Tree::build(Spec::Sequence(vec![leaf(), leaf()])).unwrap();
        let boxes = layout(&tree, &[30.0, 50.0, 80.0], 100.0, 10.0);
        assert_eq!(boxes[1].top(), boxes[2].top());
        assert_eq!(boxes[1].top(), 40.0);
        assert_eq!(boxes[2].height(), 80.0);
        // One node alone is at the origin.
        let one = Tree::build(leaf()).unwrap();
        assert_eq!(layout(&one, &[30.0], 100.0, 10.0)[0].min, Pos2::ZERO);
    }
}
