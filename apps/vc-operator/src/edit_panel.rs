//! The Behaviors tab's right panel while a draft is open (Goal 7 step
//! 7.9): the owner's states, the behavior's own fields, the selected
//! node's fields, and the palette. Devices, commands, states, systems, and
//! behaviors are picked from lists of what exists, so most mistakes cannot
//! be typed.

use eframe::egui::{self, Checkbox, ComboBox, DragValue, RichText, TextEdit, Ui};
use vc_api::{DeviceCommand, DeviceKind, Direction, IoDescription, SignalKind};
use vc_config::{
    BehaviorDef, ClaimDef, CommandDef, ConditionDef, DefaultDef, NodeDef, NodePath, Number,
};
use vc_theme::Theme;

mod result_fields;

use crate::editor::{
    self, Content, Draft, claim_lines, in_handler, kind_label, new_on_abort, node_at_mut,
    state_users,
};

/// What can be picked, for one owner.
pub struct Choices {
    pub tool: bool,
    /// The owner's own devices, by short name: what a command can name.
    own: Vec<Device>,
    /// Every device a condition can name: the owner's by short name, the
    /// others' by full name.
    readable: Vec<Device>,
    /// Digital inputs, by name.
    signals: Vec<String>,
    /// Systems with behaviors: name, states, behaviors.
    systems: Vec<(String, Vec<String>, Vec<String>)>,
    /// The owner's settings as saved (Goal 13, D141): what a number
    /// can read in place of one written.
    settings: Vec<Param>,
}

#[derive(Clone)]
struct Device {
    name: String,
    kind: DeviceKind,
    commands: Vec<DeviceCommand>,
    unit: String,
    /// What its value command takes: an indexer's pockets.
    range: Option<(f32, f32)>,
}

impl Choices {
    /// For owner `owner` of `description`.
    pub fn new(description: &IoDescription, owner: usize) -> Self {
        let described = description.owners.get(owner);
        let tool = described.is_some_and(|o| o.owner == vc_api::behavior::Owner::Tool);
        let own_name = described.map(|o| o.name.clone()).unwrap_or_default();
        let device = |d: &vc_api::DeviceDescription, name: String| Device {
            name,
            kind: d.kind,
            commands: d.commands.clone(),
            unit: d.unit.clone(),
            range: d.range,
        };
        let own: Vec<Device> = description
            .devices
            .iter()
            .filter_map(|d| {
                let (system, short) = d.name.split_once('.')?;
                (system == own_name).then(|| device(d, short.to_owned()))
            })
            .collect();
        let readable = description
            .devices
            .iter()
            .filter(|d| !d.kind.condition_states().is_empty() || d.kind == DeviceKind::Gauge)
            .map(|d| match d.name.split_once('.') {
                Some((system, short)) if system == own_name => device(d, short.to_owned()),
                _ => device(d, d.name.clone()),
            })
            .collect();
        let signals = description
            .signals
            .iter()
            .filter(|s| s.direction == Direction::Input && s.kind == SignalKind::Digital)
            .map(|s| s.name.clone())
            .collect();
        let systems = description
            .owners
            .iter()
            .filter(|o| o.owner != vc_api::behavior::Owner::Tool)
            .map(|o| {
                let behaviors = o.behaviors.iter().map(|b| b.name.clone()).collect();
                (o.name.clone(), o.states.clone(), behaviors)
            })
            .collect();
        Choices {
            tool,
            own,
            readable,
            signals,
            systems,
            settings: Vec::new(),
        }
    }

    /// With the owner's settings as saved, which numbers can read.
    pub fn with_settings(mut self, settings: &[vc_config::ResolvedSetting]) -> Self {
        self.settings = settings
            .iter()
            .map(|s| Param {
                name: s.name.clone(),
                label: s.label().to_owned(),
                kind: s.def.kind.clone(),
                options: Vec::new(),
                setting: true,
            })
            .collect();
        self
    }

    fn readable(&self, name: &str) -> Option<&Device> {
        self.readable.iter().find(|d| d.name == name)
    }

    fn own(&self, name: &str) -> Option<&Device> {
        self.own.iter().find(|d| d.name == name)
    }
}

/// One parameter of the draft's recipe shape (Goal 9), as a field offers
/// it.
#[derive(Clone, Debug)]
struct Param {
    name: String,
    label: String,
    /// `float`, `time`, or `choice`.
    kind: String,
    /// A choice's options: name, then what is shown.
    options: Vec<(String, String)>,
    /// A setting of the system (Goal 13), not a recipe parameter.
    setting: bool,
}

impl Param {
    /// What a list shows for it.
    fn shown(&self) -> String {
        if self.setting {
            format!("setting {}", self.label)
        } else {
            self.label.clone()
        }
    }
}

/// The draft's recipe parameters, the run's first, then the system's
/// settings.
fn params_of(behavior: &BehaviorDef, choices: &Choices) -> Vec<Param> {
    let mut out = recipe_params(behavior);
    out.extend(choices.settings.iter().cloned());
    out
}

fn recipe_params(behavior: &BehaviorDef) -> Vec<Param> {
    let Some(shape) = &behavior.recipe else {
        return Vec::new();
    };
    shape
        .run
        .iter()
        .chain(&shape.step)
        .map(|p| Param {
            name: p.name.clone(),
            label: p.title.clone().unwrap_or_else(|| p.name.clone()),
            kind: p.kind.clone(),
            options: p
                .options
                .iter()
                .flatten()
                .map(|o| {
                    (
                        o.name.clone(),
                        o.title.clone().unwrap_or_else(|| o.name.clone()),
                    )
                })
                .collect(),
            setting: false,
        })
        .collect()
}

fn of_kind(params: &[Param], kind: &str) -> Vec<Param> {
    params.iter().filter(|p| p.kind == kind).cloned().collect()
}

/// The other behaviors that can name the draft owner's states: the
/// owner's saved ones but the draft's own, and the tool's.
pub struct Others<'a> {
    pub owner: &'a [BehaviorDef],
    pub tool: &'a [BehaviorDef],
    /// What the owner's states mean (Goal 23), as saved: shown, and edited
    /// in the file.
    pub definitions: &'a [(String, ClaimDef)],
}

/// A sub-tree cut or copied, and whose it is: it is pasted only within
/// that owner.
pub type Clipboard = Option<(String, NodeDef)>;

/// The draft's panel. It shows one thing (D153): the selected node's
/// kind and fields; or with nothing selected the behavior's own fields
/// and the owner's states. Every structural edit is on the ribbon
/// ([`crate::behavior_ribbon`]). Returns nothing: every change is made on
/// the draft.
pub fn show(
    ui: &mut Ui,
    theme: &Theme,
    draft: &mut Draft,
    choices: &Choices,
    others: &Others<'_>,
    state_text: &mut String,
    state_picked: &mut Option<String>,
) {
    if let Some(path) = draft.selected_path() {
        node_fields(ui, theme, draft, choices, &path);
    } else {
        behavior_fields(ui, theme, draft, choices);
        ui.separator();
        states(ui, theme, draft, others, state_text, state_picked);
    }
}

/// The owner's states: add one, and rename or delete one no behavior
/// names.
fn states(
    ui: &mut Ui,
    theme: &Theme,
    draft: &mut Draft,
    others: &Others<'_>,
    text: &mut String,
    picked: &mut Option<String>,
) {
    ui.label(RichText::new("States").strong());
    let states = draft.content().states.clone();
    if states.is_empty() {
        ui.label(RichText::new("None declared.").color(theme.color.text.secondary));
    } else {
        ui.label(states.join(", "));
    }
    if !others.definitions.is_empty() {
        let count = others.definitions.len();
        claims(
            ui,
            "definitions",
            &format!("What they mean: {count} said"),
            |ui| {
                for (state, claim) in others.definitions {
                    ui.label(RichText::new(state).strong());
                    for line in claim_lines(claim) {
                        ui.weak(line);
                    }
                }
            },
        );
    }
    if picked.as_ref().is_some_and(|p| !states.contains(p)) {
        *picked = None;
    }
    ComboBox::from_label("State to change")
        .selected_text(picked.clone().unwrap_or_else(|| "—".to_owned()))
        .show_ui(ui, |ui| {
            for s in &states {
                ui.selectable_value(picked, Some(s.clone()), s);
            }
        });
    let label = ui.label("State name");
    ui.add(TextEdit::singleline(text).desired_width(f32::INFINITY))
        .labelled_by(label.id);
    let name = text.trim().to_owned();
    // Who names the picked state, in the draft and in the saved files.
    let users = picked.as_ref().map(|state| {
        let mut owner: Vec<&BehaviorDef> = others.owner.iter().collect();
        owner.push(&draft.content().behavior);
        let mut users = state_users(
            &draft.owner_name,
            state,
            &owner,
            &others.tool.iter().collect::<Vec<_>>(),
        );
        // It is approved with its name: a rename is made in the file.
        if others.definitions.iter().any(|(s, _)| s == state) {
            users.push("its definition in the file".to_owned());
        }
        users
    });
    let named = users.as_ref().filter(|u| !u.is_empty());
    let named_text = named.map(|u| format!("Named by {}", u.join(", ")));
    ui.horizontal(|ui| {
        let can_add = !name.is_empty() && !states.contains(&name);
        if ui
            .add_enabled(can_add, egui::Button::new("Add state"))
            .clicked()
        {
            draft.edit(|c| c.states.push(name.clone()));
            text.clear();
        }
        let can_rename = picked.is_some() && named.is_none() && can_add;
        let rename = ui
            .add_enabled(can_rename, egui::Button::new("Rename state"))
            .on_disabled_hover_text(named_text.clone().unwrap_or_default());
        if rename.clicked()
            && let Some(old) = picked.clone()
        {
            draft.edit(|c| {
                if let Some(s) = c.states.iter_mut().find(|s| **s == old) {
                    *s = name.clone();
                }
            });
            *picked = Some(name.clone());
            text.clear();
        }
        let can_delete = picked.is_some() && named.is_none();
        let delete = ui
            .add_enabled(can_delete, egui::Button::new("Delete state"))
            .on_disabled_hover_text(named_text.unwrap_or_default());
        if delete.clicked()
            && let Some(old) = picked.take()
        {
            draft.edit(|c| c.states.retain(|s| *s != old));
        }
    });
}

/// What is written for the trials (Goal 23, D222), closed at first: it is
/// kept through a save, and edited in the file.
fn claims(ui: &mut Ui, id: &str, summary: &str, body: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(summary).strong())
        .id_salt(id)
        .default_open(false)
        .show(ui, |ui| {
            ui.weak("For the trials alone. Edited in the behavior file.");
            body(ui);
        });
}

/// The behavior's name (only before its first save), title, and for a
/// system what a device fault does.
fn behavior_fields(ui: &mut Ui, theme: &Theme, draft: &mut Draft, choices: &Choices) {
    ui.label(RichText::new("Behavior").strong());
    let new = draft.original.is_none();
    draft.edit(|c| {
        let label = ui.label("Name");
        ui.add_enabled(
            new,
            TextEdit::singleline(&mut c.behavior.name).desired_width(f32::INFINITY),
        )
        .labelled_by(label.id);
        title_field(ui, "Behavior title", &mut c.behavior.title);
        if !choices.tool {
            let mut ignore = c.behavior.on_device_fault.as_deref() == Some("ignore");
            if ui
                .add(Checkbox::new(&mut ignore, "Run on through device faults"))
                .changed()
            {
                c.behavior.on_device_fault = ignore.then(|| "ignore".to_owned());
            }
        }
        // Written only when it cannot be (Goal 11, D122).
        let mut can = c.behavior.interruptible != Some(false);
        if ui
            .add(Checkbox::new(&mut can, "Can be interrupted"))
            .on_hover_text("Off: nobody can abort it, and the tool's abort waits for it to end")
            .changed()
        {
            c.behavior.interruptible = (!can).then_some(false);
        }
    });
    // Its own `on_abort`, drawn under the root tree (Goal 11). Delete on
    // its top node takes it away.
    if draft.content().behavior.on_abort.is_some() {
        ui.weak("Its on_abort is drawn under the tree. Delete its top node to remove it.");
    } else if ui
        .button("Add on_abort")
        .on_hover_text("What it does to come to rest when it is aborted or fails")
        .clicked()
    {
        draft.edit(|c| c.behavior.on_abort = Some(new_on_abort()));
        draft.select_path(&vc_config::NodePath::on_abort());
    }
    shape(ui, &draft.content().behavior);
    if !choices.tool {
        log_shape(ui, theme, draft, choices);
        result_fields::results(ui, draft, choices);
    }
    if let Some(rest) = &draft.content().behavior.rest {
        claims(ui, "rest", "What it leaves when it fails", |ui| {
            for line in claim_lines(rest) {
                ui.label(line);
            }
        });
    }
}

/// The behavior's log shape (Goal 12, D133): the sample period, the
/// period while Held, and the readings recorded, each with a title. Only
/// a system's behavior has one: a log records its own system's devices.
/// What is wrong with it is the draft's problem, shown above.
/// Closed at first, under a heading that says how many readings it has,
/// so a long one does not push the node's fields down.
fn log_shape(ui: &mut Ui, theme: &Theme, draft: &mut Draft, choices: &Choices) {
    ui.add_space(ui.spacing().item_spacing.y);
    let summary = match &draft.content().behavior.log {
        None => "Log shape: none".to_owned(),
        Some(l) if l.entries.len() == 1 => "Log shape: 1 reading".to_owned(),
        Some(l) => format!("Log shape: {} readings", l.entries.len()),
    };
    egui::CollapsingHeader::new(RichText::new(summary).strong())
        .id_salt("log shape")
        .default_open(false)
        .show(ui, |ui| log_shape_body(ui, theme, draft, choices));
}

fn log_shape_body(ui: &mut Ui, theme: &Theme, draft: &mut Draft, choices: &Choices) {
    let Some(log) = draft.content().behavior.log.clone() else {
        ui.weak("Nothing is recorded while it runs.");
        if ui.button("Add a log shape").clicked() {
            draft.edit(|c| c.behavior.log = Some(vc_config::LogDef::default()));
        }
        return;
    };
    ui.weak("Recorded from its start to its end, as a run's process data.");
    let mut period = log.period_ms;
    ms_field(
        ui,
        theme,
        "Sample period, ms",
        vc_api::behavior::LOG_PERIOD_MS,
        &mut period,
    );
    let mut held = log.held_period_ms;
    ms_field(
        ui,
        theme,
        "Period while Held, ms",
        vc_api::behavior::LOG_HELD_PERIOD_MS,
        &mut held,
    );
    if (period, held) != (log.period_ms, log.held_period_ms) {
        draft.edit(|c| {
            if let Some(l) = &mut c.behavior.log {
                l.period_ms = period;
                l.held_period_ms = held;
            }
        });
    }

    // The readings of the system's devices, as a log entry names them.
    let readings: Vec<(String, String)> = choices
        .own
        .iter()
        .flat_map(|d| {
            d.kind.readings().iter().map(|r| {
                (
                    format!("{}.{}", d.name, r.name()),
                    format!("{} {}", d.name, r.title()),
                )
            })
        })
        .collect();
    let max = vc_api::behavior::MAX_LOG_ENTRIES;
    ui.label(format!("Readings, {} of at most {max}", log.entries.len()));
    let last = log.entries.len().saturating_sub(1);
    let mut change: Option<LogChange> = None;
    for (n, entry) in log.entries.iter().enumerate() {
        let made = readings
            .iter()
            .find(|(name, _)| *name == entry.variable)
            .map_or_else(|| entry.variable.clone(), |(_, title)| title.clone());
        ui.horizontal_wrapped(|ui| {
            ui.label(&entry.variable);
            let mut text = entry.title.clone().unwrap_or_default();
            let edited = ui.add(
                TextEdit::singleline(&mut text)
                    .hint_text(&made)
                    .desired_width(theme.size.field * 1.5),
            );
            edited.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::TextInput,
                    true,
                    format!("Title of {}", entry.variable),
                )
            });
            if edited.changed() {
                change = Some(LogChange::Title(n, text));
            }
            let named = |what: &str| format!("{what} {}", entry.variable);
            if button(ui, "Up", &named("Move up"), n > 0) {
                change = Some(LogChange::Swap(n - 1, n));
            }
            if button(ui, "Down", &named("Move down"), n < last) {
                change = Some(LogChange::Swap(n, n + 1));
            }
            if button(ui, "Remove", &named("Remove"), true) {
                change = Some(LogChange::Remove(n));
            }
        });
    }
    let left: Vec<&(String, String)> = readings
        .iter()
        .filter(|(name, _)| !log.entries.iter().any(|e| e.variable == *name))
        .collect();
    ui.add_enabled_ui(!left.is_empty() && log.entries.len() < max, |ui| {
        ComboBox::from_label("Reading to add")
            .selected_text("Add…")
            .show_ui(ui, |ui| {
                for (name, title) in &left {
                    if ui
                        .selectable_label(false, format!("{name}  ({title})"))
                        .clicked()
                    {
                        change = Some(LogChange::Add(name.clone()));
                    }
                }
            });
    });
    // The readings of every device it commands that are not in yet: the
    // devices its recipe sets among them (D133). A gauge or reflected
    // power belongs to no command, and is added by hand.
    let commanded = commanded_devices(&draft.content().behavior);
    let helped: Vec<String> = left
        .iter()
        .filter(|(name, _)| {
            name.rsplit_once('.')
                .is_some_and(|(device, _)| commanded.iter().any(|c| c == device))
        })
        .map(|(name, _)| name.clone())
        .collect();
    let room = max.saturating_sub(log.entries.len());
    if ui
        .add_enabled(
            !helped.is_empty() && room > 0,
            egui::Button::new("Add the readings of the devices it commands"),
        )
        .clicked()
    {
        change = Some(LogChange::AddAll(helped.into_iter().take(room).collect()));
    }
    if ui.button("Remove the log shape").clicked() {
        change = Some(LogChange::Drop);
    }
    if let Some(change) = change {
        draft.edit(|c| {
            if matches!(change, LogChange::Drop) {
                c.behavior.log = None;
                return;
            }
            let Some(l) = &mut c.behavior.log else {
                return;
            };
            match change {
                LogChange::Title(n, text) => {
                    if let Some(e) = l.entries.get_mut(n) {
                        // Empty is no title: the made one is used.
                        e.title = (!text.trim().is_empty()).then_some(text);
                    }
                }
                LogChange::Swap(a, b) => l.entries.swap(a, b),
                LogChange::Remove(n) => {
                    l.entries.remove(n);
                }
                LogChange::Add(variable) => l.entries.push(vc_config::LogEntryDef {
                    variable,
                    title: None,
                }),
                LogChange::AddAll(variables) => {
                    l.entries.extend(variables.into_iter().map(|variable| {
                        vc_config::LogEntryDef {
                            variable,
                            title: None,
                        }
                    }));
                }
                LogChange::Drop => {}
            }
        });
    }
}

/// A change to the log shape asked for on screen.
enum LogChange {
    Title(usize, String),
    Swap(usize, usize),
    Remove(usize),
    Add(String),
    AddAll(Vec<String>),
    Drop,
}

/// The devices `behavior`'s commands name, in its root tree and its
/// `on_abort`.
fn commanded_devices(behavior: &BehaviorDef) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in editor::paths(behavior) {
        let Some(node) = editor::node_at(behavior, &path) else {
            continue;
        };
        for c in node.commands.iter().flatten() {
            if let Some(d) = &c.device
                && !out.contains(d)
            {
                out.push(d.clone());
            }
        }
    }
    out
}

/// A small button with a name of its own for the screen reader.
fn button(ui: &mut Ui, text: &str, name: &str, enabled: bool) -> bool {
    let response = ui.add_enabled(enabled, egui::Button::new(text));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    response.clicked()
}

/// A period in ms, empty for its default. The text is kept as typed
/// while it is not a whole number, and said to be wrong.
fn ms_field(ui: &mut Ui, theme: &Theme, label: &str, default: u64, value: &mut Option<u64>) {
    let id = ui.scope_id().with(("log period", label));
    // The text typed, with the value it was typed for: a value changed
    // elsewhere (undo) is shown afresh.
    let shown = value.map(|v| v.to_string()).unwrap_or_default();
    let mut text = ui
        .data(|d| d.get_temp::<(Option<u64>, String)>(id))
        .filter(|(v, _)| v == value)
        .map_or(shown, |(_, t)| t);
    ui.horizontal(|ui| {
        let shown = ui.label(label);
        let response = ui
            .add(
                TextEdit::singleline(&mut text)
                    .hint_text(default.to_string())
                    .desired_width(theme.size.field),
            )
            .labelled_by(shown.id);
        if response.changed() {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                *value = None;
            } else if let Ok(v) = trimmed.parse::<u64>() {
                *value = Some(v);
            }
        }
    });
    let typed = text.trim();
    if !typed.is_empty() && typed.parse::<u64>().is_err() {
        ui.colored_label(theme.color.error.text, "Write a whole number of ms.");
    }
    ui.data_mut(|d| d.insert_temp(id, (*value, text)));
}

/// The behavior's recipe shape, read only (Goal 9): it is set in the
/// behavior file and kept through a save.
fn shape(ui: &mut Ui, behavior: &BehaviorDef) {
    let Some(shape) = &behavior.recipe else {
        return;
    };
    ui.add_space(ui.spacing().item_spacing.y);
    ui.label(RichText::new("Recipe shape").strong());
    ui.weak("Set in the behavior file; kept through a save.");
    let line = |p: &vc_config::ShapeParamDef| {
        let label = p.title.clone().unwrap_or_else(|| p.name.clone());
        let unit = p.unit.as_deref().map_or(String::new(), |u| format!(" {u}"));
        let what = match p.kind.as_str() {
            "float" => match (p.min, p.max) {
                (Some(lo), Some(hi)) => format!("number, {lo} to {hi}{unit}"),
                _ => "number".to_owned(),
            },
            "time" => match (p.min, p.max) {
                (Some(lo), Some(hi)) => format!("time, {lo} to {hi} s"),
                _ => "time".to_owned(),
            },
            "choice" => {
                let options: Vec<String> = p
                    .options
                    .iter()
                    .flatten()
                    .map(|o| o.title.clone().unwrap_or_else(|| o.name.clone()))
                    .collect();
                format!("one of {}", options.join(", "))
            }
            other => other.to_owned(),
        };
        let default = match &p.default {
            Some(DefaultDef::Number(v)) => format!(", default {v}"),
            Some(DefaultDef::Name(n)) => format!(", default {n}"),
            None => String::new(),
        };
        format!("{label}: {what}{default}")
    };
    if !shape.run.is_empty() {
        ui.label("For the run:");
        for p in &shape.run {
            ui.label(format!("  {}", line(p)));
        }
    }
    if !shape.step.is_empty() {
        let max = shape
            .max_steps
            .unwrap_or(vc_api::behavior::MAX_STEPS as u64);
        ui.label(format!("For each step, up to {max} steps:"));
        for p in &shape.step {
            ui.label(format!("  {}", line(p)));
        }
    }
}

/// A title: empty means none, and a made one is shown.
fn title_field(ui: &mut Ui, label: &str, title: &mut Option<String>) {
    let mut text = title.clone().unwrap_or_default();
    let shown = ui.label(label);
    let response = ui
        .add(TextEdit::singleline(&mut text).desired_width(f32::INFINITY))
        .labelled_by(shown.id);
    if response.changed() {
        *title = (!text.trim().is_empty()).then_some(text);
    }
}

/// A wait's window (Goal 13, D143): a name for the rows it covers, which
/// a result reads. Empty means none.
fn window_field(ui: &mut Ui, window: &mut Option<String>) {
    let mut text = window.clone().unwrap_or_default();
    let shown = ui.label("Window");
    let response = ui
        .add(
            TextEdit::singleline(&mut text)
                .hint_text("none")
                .desired_width(f32::INFINITY),
        )
        .labelled_by(shown.id)
        .on_hover_text("Names the rows this wait covers, for a result to read");
    if response.changed() {
        let trimmed = text.trim();
        *window = (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }
}

/// A new node names what exists, where the palette can tell, so it can
/// be saved as it is: a `run` its first system behavior, a `command` the
/// first device that takes one, a `check` or `wait_until` a first
/// condition.
pub(crate) fn fill_defaults(node: &mut NodeDef, choices: &Choices) {
    match node.kind.as_str() {
        "run" => {
            if let Some((system, _, behaviors)) = choices.systems.iter().find(|s| !s.2.is_empty()) {
                node.system = Some(system.clone());
                node.behavior = behaviors.first().cloned();
            }
        }
        "command" => {
            if let Some(d) = choices.own.iter().find(|d| !d.commands.is_empty()) {
                let mut c = CommandDef::default();
                set_command_device(&mut c, d);
                node.commands = Some(vec![c]);
            }
        }
        "check" | "wait_until" => {
            if let Some(c) = first_condition(choices) {
                node.conditions = Some(vec![c]);
            }
        }
        _ => {}
    }
}

/// A condition on the first thing the owner can read.
fn first_condition(choices: &Choices) -> Option<ConditionDef> {
    if choices.tool {
        let (system, states, _) = choices.systems.first()?;
        return Some(ConditionDef {
            system: Some(system.clone()),
            state: states.first().cloned(),
            ..ConditionDef::default()
        });
    }
    let d = choices.readable.first()?;
    let mut c = ConditionDef::default();
    set_device(&mut c, d);
    Some(c)
}

/// The selected node's fields, by its kind.
fn node_fields(ui: &mut Ui, theme: &Theme, draft: &mut Draft, choices: &Choices, path: &NodePath) {
    let states = draft.content().states.clone();
    let params = params_of(&draft.content().behavior, choices);
    let times = of_kind(&params, "time");
    let handler = in_handler(path);
    draft.edit(|c: &mut Content| {
        let Some(node) = node_at_mut(&mut c.behavior, path) else {
            return;
        };
        ui.label(RichText::new(format!("{} node", kind_label(&node.kind))).strong());
        title_field(ui, "Node title", &mut node.title);
        match node.kind.as_str() {
            "repeat" => {
                let mut forever = node.forever == Some(true);
                if ui.add(Checkbox::new(&mut forever, "Forever")).changed() {
                    node.forever = forever.then_some(true);
                    node.times = (!forever).then_some(2);
                }
                if let Some(times) = node.times.as_mut() {
                    ui.horizontal(|ui| {
                        ui.label("Times");
                        number_field(ui, times, |d| d.range(1..=u32::MAX as u64));
                    });
                }
            }
            "wait" => {
                let ms = node.ms.get_or_insert(Number::Value(1000));
                ui.horizontal(|ui| {
                    let label = ui.label("Milliseconds");
                    number_or_param(ui, "Wait from", ms, &times, 1000, |d| {
                        d.range(0..=u32::MAX as u64)
                    })
                    .labelled_by(label.id);
                });
                counting(ui, theme, node, choices, &params);
                // Not in `on_abort` or `on_hold`, which record no window
                // (D143).
                if !handler && !choices.tool {
                    window_field(ui, &mut node.window);
                }
            }
            "hold" => {
                let max = node.max_retries.get_or_insert(1);
                ui.horizontal(|ui| {
                    let label = ui.label("Retries");
                    number_field(ui, max, |d| d.range(0..=u64::from(vc_bt::MAX_RETRIES)))
                        .labelled_by(label.id);
                });
            }
            "set_state" => {
                ComboBox::from_label("State")
                    .selected_text(node.state.clone().unwrap_or_else(|| "—".to_owned()))
                    .show_ui(ui, |ui| {
                        for s in &states {
                            ui.selectable_value(&mut node.state, Some(s.clone()), s);
                        }
                    });
            }
            "check" | "wait_until" => {
                let list = node.conditions.get_or_insert_with(Vec::new);
                conditions(ui, theme, "Conditions", list, choices, &params);
                if node.kind == "wait_until" {
                    timeout(ui, node, &times);
                }
            }
            "command" => {
                commands(ui, node, choices, &params);
                timeout(ui, node, &times);
            }
            "run" => run(ui, node, choices),
            _ => {}
        }
    });
}

/// A number field that applies what is typed only on Enter: typing 1000
/// is not checked at 1, and Esc or clicking away puts back the number it
/// had. Dragging still applies as it goes. `shape` sets its range or speed.
fn number_field<N: egui::emath::Numeric>(
    ui: &mut Ui,
    value: &mut N,
    shape: impl FnOnce(DragValue<'_>) -> DragValue<'_>,
) -> egui::Response {
    let before = *value;
    let response = ui.add(shape(DragValue::new(value).update_while_editing(false)));
    // egui applies the text when the field loses focus, unless Esc did
    // it; only Enter is to apply, so any other loss of focus undoes it.
    if response.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        *value = before;
    }
    response
}

/// A number that can be a recipe parameter (Goal 9) or a setting of the
/// system (Goal 13): a list of "a number" and the parameters and settings
/// of the right type (`params`), and for a number its field. `name` names
/// the list. With none to offer, the number field alone.
fn number_or_param<N: egui::emath::Numeric>(
    ui: &mut Ui,
    name: &str,
    value: &mut Number<N>,
    params: &[Param],
    default: N,
    shape: impl FnOnce(DragValue<'_>) -> DragValue<'_>,
) -> egui::Response {
    if params.is_empty() {
        return match value {
            Number::Value(v) => number_field(ui, v, shape),
            Number::Param { param } => ui.label(format!("parameter {param}")),
            Number::Setting { setting } => ui.label(format!("setting {setting}")),
        };
    }
    let shown = match &*value {
        Number::Value(_) => "a number".to_owned(),
        Number::Param { param } => params
            .iter()
            .find(|p| !p.setting && p.name == *param)
            .map_or_else(|| param.clone(), Param::shown),
        Number::Setting { setting } => params
            .iter()
            .find(|p| p.setting && p.name == *setting)
            .map_or_else(|| format!("setting {setting}"), Param::shown),
    };
    let list = ComboBox::from_id_salt(name)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            let number = matches!(value, Number::Value(_));
            if ui.selectable_label(number, "a number").clicked() && !number {
                *value = Number::Value(default);
            }
            for p in params {
                let on = match &*value {
                    Number::Param { param } => !p.setting && *param == p.name,
                    Number::Setting { setting } => p.setting && *setting == p.name,
                    Number::Value(_) => false,
                };
                if ui.selectable_label(on, p.shown()).clicked() {
                    *value = if p.setting {
                        Number::Setting {
                            setting: p.name.clone(),
                        }
                    } else {
                        Number::Param {
                            param: p.name.clone(),
                        }
                    };
                }
            }
        })
        .response
        .accessible_name(name);
    match value {
        Number::Value(v) => number_field(ui, v, shape),
        Number::Param { .. } | Number::Setting { .. } => list,
    }
}

fn timeout(ui: &mut Ui, node: &mut NodeDef, times: &[Param]) {
    let mut on = node.timeout_ms.is_some();
    if ui.add(Checkbox::new(&mut on, "Timeout")).changed() {
        node.timeout_ms = on.then_some(Number::Value(10_000));
    }
    if let Some(ms) = node.timeout_ms.as_mut() {
        ui.horizontal(|ui| {
            ui.label("Timeout ms");
            number_or_param(ui, "Timeout from", ms, times, 10_000, |d| {
                d.range(1..=u32::MAX as u64)
            });
        });
    }
}

/// A `wait` that counts only while its conditions hold, and how long it
/// rides out their loss (Goal 11, D119).
fn counting(ui: &mut Ui, theme: &Theme, node: &mut NodeDef, choices: &Choices, params: &[Param]) {
    let mut on = node.while_.is_some();
    if ui
        .add(Checkbox::new(&mut on, "Count only while"))
        .on_hover_text("The time counts only while these hold; it fails if they stay lost")
        .changed()
    {
        node.while_ = on.then(|| first_condition(choices).into_iter().collect());
        node.grace_ms = None;
    }
    let Some(list) = node.while_.as_mut() else {
        return;
    };
    conditions(ui, theme, "While", list, choices, params);
    let mut grace = node.grace_ms.is_some();
    if ui.add(Checkbox::new(&mut grace, "Grace")).changed() {
        node.grace_ms = grace.then_some(1000);
    }
    if let Some(ms) = node.grace_ms.as_mut() {
        ui.horizontal(|ui| {
            let label = ui.label("Grace ms");
            number_field(ui, ms, |d| d.range(0..=u32::MAX as u64)).labelled_by(label.id);
        });
    }
}

fn conditions(
    ui: &mut Ui,
    theme: &Theme,
    heading: &str,
    list: &mut Vec<ConditionDef>,
    choices: &Choices,
    params: &[Param],
) {
    ui.label(RichText::new(heading).strong());
    let mut drop = None;
    for (n, c) in list.iter_mut().enumerate() {
        ui.push_id(("condition", n), |ui| {
            ui.group(|ui| {
                condition(ui, c, choices, params);
                if ui.button("Remove condition").clicked() {
                    drop = Some(n);
                }
            });
        });
    }
    if let Some(n) = drop {
        list.remove(n);
    }
    if list.len() < vc_bt::MAX_CONDITIONS
        && ui.button("Add condition").clicked()
        && let Some(c) = first_condition(choices)
    {
        list.push(c);
    }
    let _ = theme;
}

/// Name `device` in condition `c`, with a first state or a threshold.
fn set_device(c: &mut ConditionDef, d: &Device) {
    *c = ConditionDef {
        device: Some(d.name.clone()),
        ..ConditionDef::default()
    };
    if d.kind == DeviceKind::Gauge {
        c.below = Some(Number::Value(1.0));
    } else {
        c.state = d
            .kind
            .condition_states()
            .first()
            .map(|s| s.name().to_owned());
    }
}

fn condition(ui: &mut Ui, c: &mut ConditionDef, choices: &Choices, params: &[Param]) {
    if choices.tool {
        let current = c.system.clone().unwrap_or_default();
        ComboBox::from_label("System")
            .selected_text(if current.is_empty() { "—" } else { &current })
            .show_ui(ui, |ui| {
                for (system, states, _) in &choices.systems {
                    if ui.selectable_label(current == *system, system).clicked() {
                        c.system = Some(system.clone());
                        c.state = states.first().cloned();
                    }
                }
            });
        let states = choices
            .systems
            .iter()
            .find(|s| Some(&s.0) == c.system.as_ref())
            .map(|s| s.1.clone())
            .unwrap_or_default();
        ComboBox::from_label("Is in state")
            .selected_text(c.state.clone().unwrap_or_else(|| "—".to_owned()))
            .show_ui(ui, |ui| {
                for s in &states {
                    ui.selectable_value(&mut c.state, Some(s.clone()), s);
                }
            });
        return;
    }
    // A device, a digital input, or a recipe's choice (Goal 9).
    let choices_of_recipe = of_kind(params, "choice");
    let param_label = |name: &str| {
        choices_of_recipe
            .iter()
            .find(|p| p.name == name)
            .map_or_else(|| name.to_owned(), |p| p.label.clone())
    };
    let subject = c
        .device
        .clone()
        .or_else(|| c.signal.as_ref().map(|s| format!("signal {s}")))
        .or_else(|| {
            c.param
                .as_ref()
                .map(|p| format!("parameter {}", param_label(p)))
        })
        .unwrap_or_else(|| "—".to_owned());
    ComboBox::from_label("Reads")
        .selected_text(&subject)
        .show_ui(ui, |ui| {
            for d in &choices.readable {
                if ui
                    .selectable_label(c.device.as_ref() == Some(&d.name), &d.name)
                    .clicked()
                {
                    set_device(c, d);
                }
            }
            for s in &choices.signals {
                let text = format!("signal {s}");
                if ui
                    .selectable_label(c.signal.as_ref() == Some(s), text)
                    .clicked()
                {
                    *c = ConditionDef {
                        signal: Some(s.clone()),
                        on: Some(true),
                        ..ConditionDef::default()
                    };
                }
            }
            for p in &choices_of_recipe {
                let text = format!("parameter {}", p.label);
                if ui
                    .selectable_label(c.param.as_ref() == Some(&p.name), text)
                    .clicked()
                {
                    *c = ConditionDef {
                        param: Some(p.name.clone()),
                        is: p.options.first().map(|(o, _)| o.clone()),
                        ..ConditionDef::default()
                    };
                }
            }
        });
    if let Some(param) = c.param.clone() {
        let options = choices_of_recipe
            .iter()
            .find(|p| p.name == param)
            .map(|p| p.options.clone())
            .unwrap_or_default();
        let shown = options
            .iter()
            .find(|(o, _)| Some(o) == c.is.as_ref())
            .map_or_else(
                || c.is.clone().unwrap_or_else(|| "—".to_owned()),
                |o| o.1.clone(),
            );
        ComboBox::from_label("Is option")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (name, title) in &options {
                    ui.selectable_value(&mut c.is, Some(name.clone()), title);
                }
            });
        return;
    }
    if c.signal.is_some() {
        let mut on = c.on != Some(false);
        if ui.add(Checkbox::new(&mut on, "On")).changed() {
            c.on = Some(on);
        }
        return;
    }
    let Some(device) = c
        .device
        .as_deref()
        .and_then(|d| choices.readable(d))
        .cloned()
    else {
        return;
    };
    // A kind with states and a measurement, as a temperature controller, is
    // asked for one or the other.
    let states = device.kind.condition_states();
    let measured = states.is_empty() || c.limits() != (None, None);
    if !states.is_empty() {
        let shown = match (&c.state, measured) {
            (Some(state), _) => state.clone(),
            _ if c.position.is_some() => POCKET.to_owned(),
            (None, true) => TEMPERATURE.to_owned(),
            (None, false) => "—".to_owned(),
        };
        ComboBox::from_label("Is")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for s in states {
                    let chosen = c.state.as_deref() == Some(s.name());
                    if ui.selectable_label(chosen, s.name()).clicked() {
                        *c = ConditionDef {
                            device: c.device.take(),
                            state: Some(s.name().to_owned()),
                            ..ConditionDef::default()
                        };
                    }
                }
                if device.kind.has_pockets()
                    && ui.selectable_label(c.position.is_some(), POCKET).clicked()
                    && c.position.is_none()
                {
                    *c = ConditionDef {
                        device: c.device.take(),
                        position: Some(1),
                        ..ConditionDef::default()
                    };
                }
                if device.kind.threshold_keys().is_some()
                    && ui.selectable_label(measured, TEMPERATURE).clicked()
                    && !measured
                {
                    *c = ConditionDef {
                        device: c.device.take(),
                        temperature_below: Some(Number::Value(FIRST_TEMPERATURE)),
                        ..ConditionDef::default()
                    };
                }
            });
    }
    if let Some(position) = c.position.as_mut() {
        let last = device.range.map_or(1, |(_, hi)| hi as u64);
        ui.horizontal(|ui| {
            let label = ui.label("Number");
            ui.add(DragValue::new(position).range(1..=last).speed(0.1))
                .labelled_by(label.id);
        });
        return;
    }
    if !measured {
        return;
    }
    let (first, speed, sides) = if matches!(
        device.kind,
        DeviceKind::TemperatureController | DeviceKind::CryoPump
    ) {
        let sides = [
            ("Below", &mut c.temperature_below),
            ("Above", &mut c.temperature_above),
        ];
        (FIRST_TEMPERATURE, 1.0, sides)
    } else {
        (
            1.0,
            0.01,
            [("Below", &mut c.below), ("Above", &mut c.above)],
        )
    };
    for (label, side) in sides {
        let mut on = side.is_some();
        ui.horizontal(|ui| {
            let check = ui.add(Checkbox::new(&mut on, label));
            if check.changed() {
                *side = on.then_some(Number::Value(first));
            }
            if let Some(v) = side.as_mut() {
                let floats = of_kind(params, "float");
                number_or_param(ui, &format!("{label} from"), v, &floats, first, |d| {
                    d.speed(speed)
                })
                .labelled_by(check.id);
            }
        });
    }
}

/// What the "Is" list calls a condition on a temperature, and what it
/// starts with, in the device's unit.
const TEMPERATURE: &str = "temperature";
const FIRST_TEMPERATURE: f64 = 50.0;
/// And one on an indexer's pocket (Goal 21, D205).
const POCKET: &str = "pocket";

/// The value a command begins with in the editor: zero, or for one that
/// would be refused with it the lowest the device takes.
fn first_value(command: DeviceCommand, device: &Device) -> Number<f64> {
    let low = device.range.map_or(0.0, |(low, _)| f64::from(low));
    Number::Value(if command.refuses_out_of_range() {
        low
    } else {
        0.0
    })
}

fn commands(ui: &mut Ui, node: &mut NodeDef, choices: &Choices, params: &[Param]) {
    ui.label(RichText::new("Commands").strong());
    let list = node.commands.get_or_insert_with(Vec::new);
    let mut drop = None;
    for (n, c) in list.iter_mut().enumerate() {
        ui.push_id(("command", n), |ui| {
            ui.group(|ui| {
                command(ui, c, choices, params);
                if ui.button("Remove command").clicked() {
                    drop = Some(n);
                }
            });
        });
    }
    if let Some(n) = drop {
        list.remove(n);
    }
    let can_add = list.len() < vc_api::behavior::MAX_COMMANDS && !choices.own.is_empty();
    if ui
        .add_enabled(can_add, egui::Button::new("Add command"))
        .clicked()
    {
        // The first device not already named, with its first command.
        let free = choices
            .own
            .iter()
            .filter(|d| !d.commands.is_empty())
            .find(|d| !list.iter().any(|c| c.device.as_deref() == Some(&d.name)));
        let mut c = CommandDef::default();
        if let Some(d) = free {
            set_command_device(&mut c, d);
        }
        list.push(c);
    }
}

fn command_id(kind: DeviceKind, command: DeviceCommand) -> Option<&'static str> {
    vc_api::registry::device_command_id(kind, command).map(|id| id.as_str())
}

fn set_command_device(c: &mut CommandDef, d: &Device) {
    c.device = Some(d.name.clone());
    let first = d.commands.first().copied();
    c.command = first
        .and_then(|cmd| command_id(d.kind, cmd))
        .map(str::to_owned);
    c.value = first
        .filter(|c| c.value().is_some())
        .map(|c| first_value(c, d));
    c.until = None;
}

fn command(ui: &mut Ui, c: &mut CommandDef, choices: &Choices, params: &[Param]) {
    ComboBox::from_label("Device")
        .selected_text(c.device.clone().unwrap_or_else(|| "—".to_owned()))
        .show_ui(ui, |ui| {
            for d in choices.own.iter().filter(|d| !d.commands.is_empty()) {
                if ui
                    .selectable_label(c.device.as_ref() == Some(&d.name), &d.name)
                    .clicked()
                {
                    set_command_device(c, d);
                }
            }
        });
    let Some(device) = c.device.as_deref().and_then(|d| choices.own(d)).cloned() else {
        return;
    };
    ComboBox::from_label("Command")
        .selected_text(c.command.clone().unwrap_or_else(|| "—".to_owned()))
        .show_ui(ui, |ui| {
            for cmd in &device.commands {
                let Some(id) = command_id(device.kind, *cmd) else {
                    continue;
                };
                if ui
                    .selectable_label(c.command.as_deref() == Some(id), id)
                    .clicked()
                {
                    c.command = Some(id.to_owned());
                    c.value = cmd.value().map(|_| {
                        c.value
                            .clone()
                            .unwrap_or_else(|| first_value(*cmd, &device))
                    });
                }
            }
        });
    if let Some(v) = c.value.as_mut() {
        ui.horizontal(|ui| {
            ui.label("Value");
            let floats = of_kind(params, "float");
            number_or_param(ui, "Value from", v, &floats, 0.0, |d| d.speed(0.1));
        });
    }
    ComboBox::from_label("Until")
        .selected_text(c.until.clone().unwrap_or_else(|| "— (sent)".to_owned()))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut c.until, None, "— (sent)");
            for s in device.kind.condition_states() {
                ui.selectable_value(&mut c.until, Some(s.name().to_owned()), s.name());
            }
        });
}

fn run(ui: &mut Ui, node: &mut NodeDef, choices: &Choices) {
    let current = node.system.clone().unwrap_or_default();
    ComboBox::from_label("System")
        .selected_text(if current.is_empty() { "—" } else { &current })
        .show_ui(ui, |ui| {
            for (system, _, behaviors) in &choices.systems {
                if ui.selectable_label(current == *system, system).clicked() {
                    node.system = Some(system.clone());
                    node.behavior = behaviors.first().cloned();
                }
            }
        });
    let behaviors = choices
        .systems
        .iter()
        .find(|s| Some(&s.0) == node.system.as_ref())
        .map(|s| s.2.clone())
        .unwrap_or_default();
    ComboBox::from_label("Behavior")
        .selected_text(node.behavior.clone().unwrap_or_else(|| "—".to_owned()))
        .show_ui(ui, |ui| {
            for b in &behaviors {
                ui.selectable_value(&mut node.behavior, Some(b.clone()), b);
            }
        });
}

#[cfg(test)]
mod tests {
    use egui_kittest::{Harness, kittest::Queryable as _};
    use vc_config::{BENCH_HEATER_BEHAVIORS, BENCH_HEATER_CONFIG, BENCH_HEATER_DEVICES};

    use super::*;

    /// A temperature controller is asked for a state or for a temperature,
    /// never both (Goal 17 step 17.10).
    #[test]
    fn a_condition_on_a_controller_is_a_state_or_a_temperature() {
        let catalogue = vc_config::Catalogue::builtin().unwrap();
        let bus = vc_config::resolve("bus.toml", BENCH_HEATER_CONFIG, &catalogue).unwrap();
        let devices = vc_config::resolve_devices("d.toml", BENCH_HEATER_DEVICES, &bus).unwrap();
        let sources = BENCH_HEATER_BEHAVIORS.map(|(owner, text)| vc_config::BehaviorSource {
            owner,
            file: owner,
            text,
        });
        let all = vc_config::resolve_behaviors(&sources, &devices, &bus).unwrap();
        let description = vc_io::describe_tool(&bus, &devices, &all);
        let choices = Choices::new(&description, 1);
        let controller = choices.readable("tc_heater").unwrap().clone();
        let mut c = ConditionDef::default();
        set_device(&mut c, &controller);
        assert_eq!(
            (c.state.as_deref(), c.limits()),
            (Some("off"), (None, None))
        );

        let mut h = Harness::new_ui_state(
            |ui, c: &mut ConditionDef| condition(ui, c, &choices, &[]),
            c,
        );
        let pick = |h: &mut Harness<'_, ConditionDef>, what: &str| {
            h.get_by_role_and_label(egui::Role::ComboBox, "Is").click();
            h.run();
            h.get_by_role_and_label(egui::Role::Button, what).click();
            h.run();
        };
        assert!(h.query_by_label("Below").is_none());
        pick(&mut h, TEMPERATURE);
        let first = Number::Value(FIRST_TEMPERATURE);
        assert_eq!(h.state().state, None);
        assert_eq!(h.state().temperature_below, Some(first.clone()));
        h.get_by_role_and_label(egui::Role::CheckBox, "Above")
            .click();
        h.run();
        assert_eq!(h.state().temperature_above, Some(first));
        assert_eq!((&h.state().below, &h.state().above), (&None, &None));
        pick(&mut h, "at_temperature");
        assert_eq!(h.state().state.as_deref(), Some("at_temperature"));
        assert_eq!(h.state().limits(), (None, None));
        assert_eq!(h.state().device.as_deref(), Some("tc_heater"));
    }

    /// An indexer is asked for being at rest, or for a certain pocket (Goal
    /// 21 step 21.6), and a new Go goes to a pocket it has.
    #[test]
    fn a_condition_on_an_indexer_is_at_rest_or_a_pocket() {
        use vc_config::{BENCH_GENEVA_CONFIG, BENCH_GENEVA_DEVICES};
        let catalogue = vc_config::Catalogue::builtin().unwrap();
        let bus = vc_config::resolve("bus.toml", BENCH_GENEVA_CONFIG, &catalogue).unwrap();
        let text = format!(
            "[[system]]\nname = \"hearth\"\n{}",
            BENCH_GENEVA_DEVICES.replace(
                "name = \"crucible\"",
                "name = \"crucible\"\nsystem = \"hearth\""
            )
        );
        let devices = vc_config::resolve_devices("d.toml", &text, &bus).unwrap();
        let source = vc_config::BehaviorSource {
            owner: "hearth",
            file: "hearth",
            text: r#"{ "states": ["s"], "behaviors": [ { "name": "b", "root":
                { "kind": "set_state", "state": "s" } } ] }"#,
        };
        let all = vc_config::resolve_behaviors(&[source], &devices, &bus).unwrap();
        let description = vc_io::describe_tool(&bus, &devices, &all);
        let choices = Choices::new(&description, 1);
        let crucible = choices.readable("crucible").unwrap().clone();
        let mut command = CommandDef::default();
        set_command_device(&mut command, &crucible);
        assert_eq!(command.command.as_deref(), Some("geneva.go"));
        assert_eq!(command.value, Some(Number::Value(1.0)));

        let mut c = ConditionDef::default();
        set_device(&mut c, &crucible);
        assert_eq!(c.state.as_deref(), Some("at_position"));
        let mut h = Harness::new_ui_state(
            |ui, c: &mut ConditionDef| condition(ui, c, &choices, &[]),
            c,
        );
        let pick = |h: &mut Harness<'_, ConditionDef>, what: &str| {
            h.get_by_role_and_label(egui::Role::ComboBox, "Is").click();
            h.run();
            h.get_by_role_and_label(egui::Role::Button, what).click();
            h.run();
        };
        assert!(h.query_by_label("Number").is_none());
        pick(&mut h, POCKET);
        assert_eq!((&h.state().state, h.state().position), (&None, Some(1)));
        h.get_by_role_and_label(egui::Role::SpinButton, "Number");
        pick(&mut h, "at_position");
        assert_eq!(h.state().state.as_deref(), Some("at_position"));
        assert_eq!(h.state().position, None);
        assert_eq!(h.state().device.as_deref(), Some("crucible"));
    }
}
