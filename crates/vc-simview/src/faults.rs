//! Faults in the window (D219): what a part can have, set and cleared by a
//! click, and the list of what is in force. All of it comes from the
//! simulator's table, so a new row is on screen with no change here, and the
//! handle does the checking: nothing is clamped, and what it refuses is shown
//! in its own words.

use egui::{Button, Color32, RichText, TextEdit, Ui};
use vc_sim::{Fault, FaultInForce, FaultKind, FaultRow, FaultValue, Layer, Model, Part};
use vc_sim::{SimCommand, Target};
use vc_theme::Theme;

use crate::plan::Mark;
use crate::{Did, Reading, Readings, Selected, SimView, words};

/// How many lines of faults are seen at once under the picture.
const LINES_SEEN: f32 = 5.0;

/// The value typed for one fault, and why it was not taken.
#[derive(Clone, Debug)]
struct Field {
    target: Target,
    kind: FaultKind,
    text: String,
    problem: Option<String>,
}

/// What has been typed, for each fault that has a field on screen or had one.
#[derive(Clone, Debug, Default)]
pub(crate) struct Fields(Vec<Field>);

impl Fields {
    fn of(&mut self, target: Target, kind: FaultKind) -> &mut Field {
        let place = |f: &Field| f.target == target && f.kind == kind;
        let n = self.0.iter().position(place).unwrap_or_else(|| {
            self.0.push(Field {
                target,
                kind,
                text: String::new(),
                problem: None,
            });
            self.0.len() - 1
        });
        &mut self.0[n]
    }
}

/// A layer's word, and its first letter, which marks a part: a mark is never
/// told by its colour alone.
pub(crate) fn layer(layer: Layer) -> (&'static str, &'static str) {
    match layer {
        Layer::Actuation => ("A", "actuation"),
        Layer::Physics => ("P", "physics"),
        Layer::Sensing => ("S", "sensing"),
    }
}

pub(crate) fn colour(layer: Layer, theme: &Theme) -> Color32 {
    match layer {
        Layer::Actuation => theme.color.sim.actuation,
        Layer::Physics => theme.color.sim.physics,
        Layer::Sensing => theme.color.sim.sensing,
    }
}

/// A value as it was given, with its unit: `5 Torr·l/s`.
fn value_text(row: &FaultRow, value: Option<f64>) -> String {
    match (row.value, value) {
        (FaultValue::None, _) | (_, None) => String::new(),
        (FaultValue::Number { unit, .. }, Some(v)) => format!("{v} {unit}").trim_end().to_owned(),
        (FaultValue::Raw, Some(v)) => format!("raw {v}"),
    }
}

impl SimView {
    /// The faults that were in force at the last [`SimView::refresh`].
    pub(crate) fn in_force(&self) -> impl Iterator<Item = &FaultInForce> {
        self.now.faults.iter().flatten()
    }

    fn row(&self, fault: &Fault) -> Option<&'static FaultRow> {
        let mut rows = self.handle.faults();
        rows.find(|(target, row, _)| *target == fault.target && row.kind == fault.kind)
            .map(|(_, row, _)| row)
    }

    /// The faults of `part` itself: those on its own name, and those the
    /// table keeps on one of its inputs, such as a sensor's. `force` is not
    /// among them: it is any input's.
    pub(crate) fn faults_of(&self, part: &Part) -> Vec<(Target, &'static FaultRow)> {
        let mut targets = vec![part.target];
        for (_, signal) in &part.writes {
            let target = Target::Signal(*signal);
            if !targets.contains(&target) {
                targets.push(target);
            }
        }
        let of = |target: Target| {
            let rows = self.handle.faults().filter(move |(t, ..)| *t == target);
            rows.filter(|(_, row, _)| part.faults.contains(row))
                .map(|(target, row, _)| (target, row))
        };
        targets.into_iter().flat_map(of).collect()
    }

    /// Whether `fault` is one of `part`'s, or forces an input it writes.
    fn is_on(&self, part: &Part, fault: &Fault) -> bool {
        let writes = |signal: usize| part.writes.iter().any(|(_, s)| *s == signal);
        match (fault.kind, fault.target) {
            (FaultKind::Force, Target::Signal(signal)) => writes(signal),
            _ => {
                let rows = self.faults_of(part);
                rows.iter()
                    .any(|(target, row)| *target == fault.target && row.kind == fault.kind)
            }
        }
    }

    /// The faults in force on `part`, each with its row.
    pub(crate) fn on_part(&self, part: &Part) -> Vec<(&FaultInForce, &'static FaultRow)> {
        self.in_force()
            .filter(|f| self.is_on(part, &f.fault))
            .filter_map(|f| Some((f, self.row(&f.fault)?)))
            .collect()
    }

    /// What `target` is called: a part's name, an input's, the bus, the air.
    fn target_name(&self, target: Target) -> String {
        match target {
            Target::Signal(signal) => match self.names.get(signal) {
                Some(name) => match &name.device {
                    Some(device) => format!("{device}, {}", name.signal),
                    None => name.signal.clone(),
                },
                None => String::new(),
            },
            Target::Instrument(_) => {
                let mut parts = self.handle.description().parts.iter();
                let part = parts.find(|p| p.target == target);
                part.map_or_else(String::new, |p| p.name.clone())
            }
            Target::Bus => "Bus".to_owned(),
            Target::Plant => "Air".to_owned(),
        }
    }

    /// What `fault` is on, as its tile says it: a leak is on the chamber, though
    /// it is set by the name of the chamber's gauge.
    fn fault_name(&self, fault: &Fault) -> String {
        let mut parts = self.handle.description().parts.iter();
        match (parts.find(|p| self.is_on(p, fault)), fault.target) {
            (Some(part), _) if fault.kind == FaultKind::PumpOff => {
                format!("{} roughing pump", self.part_name(part))
            }
            (Some(part), Target::Signal(signal)) => {
                format!("{}, {}", self.part_name(part), self.signal_name(signal))
            }
            _ => self.target_name(fault.target),
        }
    }

    /// Show what `fault` is on, wherever that is.
    fn go_to(&mut self, fault: &Fault) {
        let plant = self.handle.description();
        let part = plant.parts.iter().position(|p| self.is_on(p, fault));
        let what = match (part, fault.target) {
            (Some(n), _) => {
                let on = |tab: &crate::Tab| tab.plan.tiles.iter().any(|t| t.part == n);
                if let Some(tab) = self.tabs.iter().position(on) {
                    self.tab = tab;
                }
                let pump = Mark::RoughingPump(n);
                if pump.has(fault.kind) {
                    Selected::Mark(pump)
                } else {
                    Selected::Part(n)
                }
            }
            (None, Target::Signal(signal)) => Selected::Input(signal),
            (None, target) => Selected::Whole(target),
        };
        self.selected = Some(what);
        self.look_at = Some(what);
    }

    /// Send `command`. What the handle refuses is said under the picture, but
    /// for a value that is wrong: that is returned, to be said at its field.
    pub(crate) fn send(&mut self, command: SimCommand) -> Option<String> {
        self.notice = None;
        match self.handle.send(command) {
            Ok(()) => {
                let did = self.told(command);
                self.done.push(did);
                None
            }
            Err(vc_sim::SimError::Fault(why)) => Some(why.to_string()),
            Err(why) => {
                self.notice = Some(format!("Not sent: {why}"));
                None
            }
        }
    }

    /// `target` as `--sim-fault` takes it.
    fn flag_name(&self, target: Target) -> String {
        match target {
            Target::Signal(signal) => self.signal_name(signal).to_owned(),
            Target::Instrument(_) => self.target_name(target),
            Target::Bus => "bus".to_owned(),
            Target::Plant => "plant".to_owned(),
        }
    }

    /// `event`, which is about `fault`, from the next cycle on.
    pub(crate) fn did(&self, event: &'static str, fault: &Fault) -> Did {
        let device = match fault.target {
            Target::Signal(signal) => self.names.get(signal).and_then(|n| n.device.clone()),
            _ => None,
        };
        Did {
            event,
            target: Some(self.flag_name(fault.target)),
            device,
            fault: Some(fault.kind.name()),
            value: fault.value,
            cycle: Some(self.now.cycle + 1),
            ..Did::default()
        }
    }

    /// `command`, which has been sent, as the log has it.
    fn told(&self, command: SimCommand) -> Did {
        let cycle = Some(self.now.cycle + 1);
        match command {
            SimCommand::Set(fault) => self.did("set", &fault),
            SimCommand::Clear(target, kind) => {
                // With the value it had, if it is in force.
                let mut faults = self.in_force().map(|f| f.fault);
                let was = faults.find(|f| f.target == target && f.kind == kind);
                let none = Fault {
                    target,
                    kind,
                    value: None,
                };
                self.did("cleared", &was.unwrap_or(none))
            }
            SimCommand::ClearAll => Did {
                event: "cleared_all",
                count: Some(self.in_force().count() as u64),
                cycle,
                ..Did::default()
            },
            SimCommand::PowerCycle(n) => Did {
                event: "power_cycle",
                target: Some(self.flag_name(Target::Instrument(n))),
                cycle,
                ..Did::default()
            },
        }
    }

    /// One fault of `target`, under a line and its name: what it
    /// does, its value, and Set or Clear, set in, so that a button is seen to
    /// be the fault's above it.
    fn fault(&mut self, ui: &mut Ui, target: Target, row: &'static FaultRow, theme: &Theme) {
        let kind = row.kind;
        let mut faults = self.in_force();
        let now = faults
            .find(|f| f.fault.target == target && f.fault.kind == kind)
            .copied();
        drop(faults);
        let mut fields = self.handle.faults();
        let raw = fields.find(|(t, r, _)| *t == target && r.kind == kind);
        let raw = raw.map_or((0, 0), |(_, _, raw)| raw);
        drop(fields);
        let (letter, word) = layer(row.layer);
        let mark = colour(row.layer, theme);
        ui.separator();
        ui.horizontal(|ui| {
            // Larger than the rest: the font has no bold.
            let title = RichText::new(row.title).size(theme.font.value).strong();
            ui.label(if now.is_some() {
                title.color(mark)
            } else {
                title
            });
            ui.colored_label(mark, format!("{letter}, {word}"));
        });
        let id = (format!("{target:?}"), kind.name());
        let (set, clear) = ui
            .indent(id, |ui| self.fault_body(ui, target, row, raw, now, theme))
            .inner;
        if set {
            self.set(target, row);
        }
        if clear {
            self.send(SimCommand::Clear(target, kind));
        }
    }

    /// What is under a fault's name. Whether it is to be set, and cleared.
    fn fault_body(
        &mut self,
        ui: &mut Ui,
        target: Target,
        row: &'static FaultRow,
        raw: (i32, i32),
        now: Option<FaultInForce>,
        theme: &Theme,
    ) -> (bool, bool) {
        let kind = row.kind;
        let mut set = false;
        let mut clear = false;
        ui.add(egui::Label::new(RichText::new(row.what).color(theme.color.text.secondary)).wrap());
        if row.value != FaultValue::None {
            ui.horizontal(|ui| {
                let range = match row.value {
                    FaultValue::Number { unit, min, max, .. } => {
                        format!("{unit} ({min} to {max})").trim_start().to_owned()
                    }
                    _ => format!("raw ({} to {})", raw.0, raw.1),
                };
                let field = self.fields.of(target, kind);
                let edit = TextEdit::singleline(&mut field.text)
                    .desired_width(theme.size.field)
                    .id_salt((format!("{target:?}"), kind.name()));
                let response = ui.add(edit);
                let label = format!("{} value", row.title);
                response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &label));
                if response.changed() {
                    field.problem = None;
                }
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                set |= response.lost_focus() && enter;
                ui.colored_label(theme.color.text.secondary, range);
            });
        }
        ui.horizontal(|ui| {
            // One that takes no value is set or it is not. One that takes a
            // value can be set to another while it is in force.
            if now.is_none() || row.value != FaultValue::None {
                set |= self.button(ui, "Set", row, target);
            }
            if let Some(now) = now {
                clear = self.button(ui, "Clear", row, target);
                let value = value_text(row, now.fault.value);
                let since = self.seconds(now.since);
                let text = format!("in force {value} since {since}").replace("  ", " ");
                ui.colored_label(colour(row.layer, theme), text);
            }
        });
        if let Some(problem) = &self.fields.of(target, kind).problem {
            ui.colored_label(theme.color.error.text, problem);
        }
        (set, clear)
    }

    /// The title over some faults, larger than theirs.
    fn section(ui: &mut Ui, title: &str, theme: &Theme) {
        ui.add_space(theme.space.l);
        ui.heading(title);
    }

    /// A button that says to a screen reader which fault it is for.
    fn button(&self, ui: &mut Ui, word: &str, row: &FaultRow, target: Target) -> bool {
        let label = format!("{word} {}, {}", row.title, self.target_name(target));
        let response = ui.add(Button::new(word));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        response.clicked()
    }

    pub(crate) fn set(&mut self, target: Target, row: &FaultRow) {
        let text = self.fields.of(target, row.kind).text.trim().to_owned();
        let value = match row.value {
            FaultValue::None => Ok(None),
            _ if text.is_empty() => Ok(None),
            _ => text.parse::<f64>().map(Some),
        };
        let problem = match value {
            Ok(value) => self.send(SimCommand::Set(Fault {
                target,
                kind: row.kind,
                value,
            })),
            Err(_) => Some(format!("`{text}` is not a number")),
        };
        self.fields.of(target, row.kind).problem = problem;
    }

    /// `12.3 s` of bus time for a cycle.
    fn seconds(&self, cycle: u64) -> String {
        let ms = cycle.saturating_mul(self.cycle_ms.into());
        format!("{:.1} s", ms as f64 / 1000.0)
    }

    /// What can go wrong with part `n`, and with each input it writes.
    pub(crate) fn part_faults(&mut self, ui: &mut Ui, n: usize, theme: &Theme) {
        let part = self.handle.description().parts[n].clone();
        let mut all = self.faults_of(&part);
        // It is offered at the pump.
        all.retain(|(_, row)| row.kind != FaultKind::PumpOff);
        let (own, sensors): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|(t, _)| *t == part.target);
        if !own.is_empty() {
            Self::section(ui, "What can go wrong", theme);
        }
        for (target, row) in own {
            self.fault(ui, target, row, theme);
        }
        if let Target::Instrument(n) = part.target {
            ui.separator();
            let cycle = ui.button("Power cycle");
            let what = "Turn it off and on: what it holds in RAM is gone.";
            if cycle.on_hover_text(what).clicked() {
                self.send(SimCommand::PowerCycle(n));
            }
        }
        for (role, signal) in &part.writes {
            let target = Target::Signal(*signal);
            let name = self.signal_name(*signal);
            let title = match *role {
                "reads" => format!("Its input {name}"),
                role => format!("Its input {name}: {role}"),
            };
            Self::section(ui, &title, theme);
            for (_, row) in sensors.iter().filter(|(t, _)| *t == target) {
                self.fault(ui, target, row, theme);
            }
            self.force(ui, *signal, theme);
        }
    }

    /// What can go wrong with a foreline's roughing pump. The foreline itself
    /// has no fault in the table.
    pub(crate) fn mark_faults(&mut self, ui: &mut Ui, mark: Mark, theme: &Theme) {
        let part = self.handle.description().parts[mark.chamber()].clone();
        let mut rows = self.faults_of(&part);
        rows.retain(|(_, row)| mark.has(row.kind));
        if !rows.is_empty() {
            Self::section(ui, "What can go wrong", theme);
        }
        for (target, row) in rows {
            self.fault(ui, target, row, theme);
        }
    }

    /// `force`, for an input that takes it: a serial port's does not.
    fn force(&mut self, ui: &mut Ui, signal: usize, theme: &Theme) {
        let target = Target::Signal(signal);
        let mut rows = self.handle.faults();
        let row = rows.find(|(t, row, _)| *t == target && row.model == Model::Input);
        let row = row.map(|(_, row, _)| row);
        drop(rows);
        match row {
            Some(row) => self.fault(ui, target, row, theme),
            None => {
                let text = "It comes from a serial port, and cannot be forced.";
                ui.colored_label(theme.color.text.secondary, text);
            }
        }
    }

    /// An input that is no part's.
    pub(crate) fn input(
        &mut self,
        ui: &mut Ui,
        signal: usize,
        theme: &Theme,
        readings: Readings<'_>,
    ) {
        ui.heading(self.name(signal).to_owned());
        let quiet = theme.color.text.secondary;
        ui.colored_label(quiet, format!("Input, {}", self.signal_name(signal)));
        ui.label("Nothing in the simulated plant writes it. It can be forced.");
        let Reading { text, raw } = readings(signal);
        ui.add_space(theme.space.s);
        ui.strong("The tool reads");
        ui.colored_label(theme.color.sim.reading, format!("{text} (raw {raw})"));
        self.force(ui, signal, theme);
    }

    /// The bus, or the air: what acts on the whole tool.
    pub(crate) fn whole(&mut self, ui: &mut Ui, target: Target, theme: &Theme) {
        ui.heading(self.target_name(target));
        ui.colored_label(theme.color.text.secondary, "Of the whole tool");
        let whole = self.handle.description().whole.clone();
        for (_, row) in whole.iter().filter(|(t, _)| *t == target) {
            self.fault(ui, target, row, theme);
        }
    }

    /// The faults in force and those to come, always on screen.
    pub(crate) fn list(&mut self, ui: &mut Ui, theme: &Theme) {
        let faults: Vec<FaultInForce> = self.in_force().copied().collect();
        let mut asked = None;
        let mut shown = None;
        ui.horizontal(|ui| {
            ui.set_min_height(theme.size.control_height);
            match faults.len() {
                0 => ui.label("No fault in force"),
                1 => ui.strong("1 fault in force"),
                n => ui.strong(format!("{n} faults in force")),
            };
            if !faults.is_empty() && ui.button("Clear all").clicked() {
                asked = Some(SimCommand::ClearAll);
            }
        });
        let refused = self.now.refused.saturating_sub(self.refused_seen);
        if refused > 0 {
            let text = format!(
                "{refused} not set: only {} faults can be in force at once. Clear one first.",
                vc_sim::MAX_FAULTS
            );
            ui.colored_label(theme.color.error.text, text);
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(theme.color.error.text, notice);
        }
        let height = LINES_SEEN * (theme.size.control_height + theme.space.s);
        let area = egui::ScrollArea::vertical()
            .max_height(height)
            // The panel is as high as this asks for, not the other way round.
            .min_scrolled_height(height)
            .auto_shrink([false, true]);
        area.show(ui, |ui| {
            for f in &faults {
                let Some(row) = self.row(&f.fault) else {
                    continue;
                };
                ui.horizontal(|ui| {
                    let (letter, _) = layer(row.layer);
                    ui.colored_label(colour(row.layer, theme), letter);
                    let name = self.fault_name(&f.fault);
                    let show = ui.selectable_label(false, &name);
                    if show.on_hover_text("Show it").clicked() {
                        shown = Some(f.fault);
                    }
                    let value = value_text(row, f.fault.value);
                    let text = format!("{} {value}", row.title);
                    ui.label(text.trim_end());
                    let quiet = theme.color.text.secondary;
                    ui.colored_label(quiet, format!("since {}", self.seconds(f.since)));
                    let clear = ui.small_button("Clear");
                    let label = format!("Clear from the list: {}, {name}", row.title);
                    clear.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, &label)
                    });
                    if clear.clicked() {
                        asked = Some(SimCommand::Clear(f.fault.target, f.fault.kind));
                    }
                });
            }
            let now_ms = self.now.cycle.saturating_mul(self.cycle_ms.into());
            let to_come = self.to_come.iter().filter(|f| f.after_ms > now_ms);
            for (k, f) in to_come.enumerate() {
                if k == 0 {
                    ui.strong("To come");
                }
                let Some(row) = self.row(&f.fault) else {
                    continue;
                };
                let name = self.fault_name(&f.fault);
                let value = value_text(row, f.fault.value);
                let at = words::number(f.after_ms as f64 / 1000.0);
                let text = format!("{name}: {} {value} at {at} s", row.title);
                ui.colored_label(theme.color.text.secondary, text.replace("  ", " "));
            }
        });
        if let Some(command) = asked {
            self.send(command);
            // A slot is free again, or will be.
            self.refused_seen = self.now.refused;
        }
        if let Some(fault) = shown {
            self.go_to(&fault);
        }
    }
}

#[cfg(test)]
impl SimView {
    pub(crate) fn type_value(&mut self, target: Target, kind: FaultKind, text: &str) {
        self.fields.of(target, kind).text = text.to_owned();
    }

    pub(crate) fn problem(&mut self, target: Target, kind: FaultKind) -> Option<&str> {
        self.fields.of(target, kind).problem.as_deref()
    }
}
