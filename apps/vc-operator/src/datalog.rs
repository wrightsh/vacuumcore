//! The Datalog tab (D57). Commands, from Goal 5: the command log as a
//! table, newest first, with filters. Process data, from Goal 12: the
//! recorded runs ([`crate::process_data`]). Results, from Goal 13: a
//! result against the date ([`crate::results_tab`]).
//!
//! Today's entries come from the gateway's memory, so they appear as they
//! happen and show even while the log file cannot be written. An earlier
//! day is read from its file on a worker thread when it is picked.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use chrono::{Local, NaiveDate};
use eframe::egui::{
    self, Button, Checkbox, ComboBox, Grid, Label, RichText, ScrollArea, Sense, TextStyle, Ui,
    WidgetInfo,
};
use serde_json::Value;
use vc_api::IoDescription;
use vc_gateway::Gateway;
use vc_gateway::log::Entry;
use vc_theme::Theme;

/// One row of the table, from an entry in memory or a line of a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Time of day, `14:03:27`.
    pub time: String,
    pub user: String,
    pub level: String,
    pub source: String,
    pub target: String,
    /// The command id, or what happened for a row that is not a command.
    pub command: String,
    pub value: String,
    pub result: String,
    pub kind: Kind,
}

/// The source of a row about the simulator.
const SIMULATOR: &str = "simulator";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A request that was applied.
    Applied,
    /// A request that was denied, refused, rejected, or got no outcome.
    NotApplied,
    /// A session event, a policy entry, a shutdown, or lost entries.
    Other,
}

impl Row {
    /// The row from one line of the log, or `None` for a line it does not
    /// understand.
    pub fn from_json(line: &Value) -> Option<Self> {
        let text = |key: &str| line[key].as_str().unwrap_or_default().to_owned();
        let time = line["time"].as_str()?;
        let time = time.get(11..19).unwrap_or(time).to_owned();
        let (command, target, value, result, kind) = match line["kind"].as_str()? {
            "command" => {
                let result = text("result");
                let kind = if result == "applied" {
                    Kind::Applied
                } else {
                    Kind::NotApplied
                };
                let value = line["value"].as_f64().map(number).unwrap_or_default();
                (text("command"), text("target"), value, result, kind)
            }
            "session" => (
                text("event"),
                text("detail"),
                String::new(),
                String::new(),
                Kind::Other,
            ),
            "policy" => (
                format!("policy {}", text("key")),
                text("scope"),
                String::new(),
                // An interlock note (Goal 6) has a detail; a lowering has
                // what it lowered.
                if line["detail"].is_string() {
                    text("detail")
                } else {
                    format!(
                        "{} lowered to {}: {}",
                        text("from"),
                        text("level"),
                        text("reason")
                    )
                },
                Kind::Other,
            ),
            // What a behavior did (Goal 7): a device command it sent reads
            // like a person's; anything else names what happened.
            "behavior" => {
                let event = text("event");
                let about: Vec<String> = ["behavior", "node", "result", "detail", "cause"]
                    .iter()
                    .map(|key| text(key))
                    .filter(|t| !t.is_empty())
                    .collect();
                let value = line["value"].as_f64().map(number).unwrap_or_default();
                let (command, kind) = match event.as_str() {
                    "command" if text("result") == "applied" => (text("command"), Kind::Applied),
                    "command" => (text("command"), Kind::NotApplied),
                    _ => (event, Kind::Other),
                };
                (command, text("target"), value, about.join(" · "), kind)
            }
            // An interlock moved a device, or was held (Goal 8). It reads
            // like a command that nobody sent.
            "trip" => {
                let result = text("result");
                let kind = if result == "applied" {
                    Kind::Applied
                } else {
                    Kind::NotApplied
                };
                (
                    text("command"),
                    text("target"),
                    String::new(),
                    format!("trip {result} · {}", text("cause")),
                    kind,
                )
            }
            // A recipe's step began (Goal 9): "step 2 of 3 · Etch".
            "step" => {
                let mut about = format!(
                    "step {} of {}",
                    line["step"].as_u64().unwrap_or(0),
                    line["of"].as_u64().unwrap_or(0)
                );
                for key in ["name", "recipe"] {
                    if line[key].is_string() {
                        about.push_str(&format!(" · {}", text(key)));
                    }
                }
                (
                    "step".into(),
                    text("target"),
                    String::new(),
                    about,
                    Kind::Other,
                )
            }
            // A fault of the simulator, set or cleared (Goal 22): the device
            // that has its signal, or else the signal, the bus, or the air.
            "sim" => {
                let device = text("device");
                let own = text("target");
                let mut about = Vec::new();
                if line["fault"].is_string() {
                    about.push(text("fault"));
                }
                if !device.is_empty() {
                    about.push(format!("on {own}"));
                }
                if let Some(n) = line["count"].as_u64() {
                    let what = match line["event"].as_str() {
                        Some("stepped" | "replay") => "cycle",
                        _ => "fault",
                    };
                    let s = if n == 1 { "" } else { "s" };
                    about.push(format!("{n} {what}{s}"));
                }
                if let Some(after) = line["after_s"].as_f64() {
                    about.push(format!("after {} s", number(after)));
                }
                if line["note"].is_string() {
                    about.push(text("note"));
                }
                (
                    text("event").replace('_', " "),
                    if device.is_empty() { own } else { device },
                    line["value"].as_f64().map(number).unwrap_or_default(),
                    about.join(" · "),
                    Kind::Other,
                )
            }
            "shutdown" => (
                "shutdown".into(),
                String::new(),
                String::new(),
                String::new(),
                Kind::Other,
            ),
            "lost" => (
                "lost".into(),
                String::new(),
                String::new(),
                format!(
                    "{} entries not written",
                    line["count"].as_u64().unwrap_or(0)
                ),
                Kind::Other,
            ),
            _ => return None,
        };
        Some(Row {
            time,
            user: text("user"),
            level: text("level"),
            // A behavior's entries name it as their source: a tree's device
            // command then reads apart from a person's.
            source: match line["kind"].as_str() {
                Some("behavior") => "behavior".to_owned(),
                Some("sim") => SIMULATOR.to_owned(),
                _ => text("source"),
            },
            target,
            command,
            value,
            result,
            kind,
        })
    }

    /// The row for an entry in memory: the same as for its line in a file.
    pub fn from_entry(entry: &Entry) -> Option<Self> {
        Self::from_json(&serde_json::from_str(&entry.to_json()).ok()?)
    }

    /// What a screen reader and the tests find the row by.
    pub fn label(&self) -> String {
        let user = if self.user.is_empty() {
            "-"
        } else {
            &self.user
        };
        format!(
            "{} {} {} {} {}",
            self.time, user, self.command, self.target, self.result
        )
        .trim_end()
        .to_owned()
    }
}

/// A number as the log shows it: whole numbers plain, others to three
/// decimals.
fn number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{v:.0}")
    } else {
        format!("{v:.3}")
    }
}

/// Which results show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResultFilter {
    #[default]
    All,
    Applied,
    NotApplied,
}

impl ResultFilter {
    const ALL: [ResultFilter; 3] = [
        ResultFilter::All,
        ResultFilter::Applied,
        ResultFilter::NotApplied,
    ];

    fn label(self) -> &'static str {
        match self {
            ResultFilter::All => "All results",
            ResultFilter::Applied => "Applied",
            ResultFilter::NotApplied => "Not applied",
        }
    }
}

/// What the filters ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filters {
    /// `None` is today.
    pub day: Option<NaiveDate>,
    pub user: Option<String>,
    /// A system name (its devices) or a device's full name.
    pub target: Option<String>,
    pub result: ResultFilter,
    /// Session, policy, shutdown, and lost rows.
    pub show_other: bool,
    /// What behaviors did (Goal 7): their device commands, and their
    /// starts, ends, states, and modes.
    pub show_behaviors: bool,
    /// What was done to the simulator (Goal 22).
    pub show_simulator: bool,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            day: None,
            user: None,
            target: None,
            result: ResultFilter::All,
            show_other: true,
            show_behaviors: true,
            show_simulator: true,
        }
    }
}

impl Filters {
    pub fn keeps(&self, row: &Row) -> bool {
        if let Some(user) = &self.user
            && &row.user != user
        {
            return false;
        }
        let behavior = row.source == "behavior";
        if behavior && !self.show_behaviors {
            return false;
        }
        let simulator = row.source == SIMULATOR;
        if simulator && !self.show_simulator {
            return false;
        }
        let target_ok = |target: &str| {
            self.target
                .as_ref()
                .is_none_or(|t| target == t || target.starts_with(&format!("{t}.")))
        };
        match row.kind {
            // A behavior's own rows name its owner: a system's are kept
            // with that system's devices.
            Kind::Other if behavior || simulator => {
                target_ok(&row.target) && self.result == ResultFilter::All
            }
            Kind::Other => {
                self.show_other && self.target.is_none() && self.result == ResultFilter::All
            }
            kind => {
                let result_ok = match self.result {
                    ResultFilter::All => true,
                    ResultFilter::Applied => kind == Kind::Applied,
                    ResultFilter::NotApplied => kind == Kind::NotApplied,
                };
                result_ok && target_ok(&row.target)
            }
        }
    }
}

type Loading = Receiver<Result<Vec<Row>, String>>;

/// The Datalog tab's subtabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Subtab {
    #[default]
    Commands,
    ProcessData,
    Results,
}

impl Subtab {
    const ALL: [Subtab; 3] = [Subtab::Commands, Subtab::ProcessData, Subtab::Results];

    fn label(self) -> &'static str {
        match self {
            Subtab::Commands => "Commands",
            Subtab::ProcessData => "Process data",
            Subtab::Results => "Results",
        }
    }
}

/// The Datalog tab's state.
#[derive(Default)]
pub struct Datalog {
    pub subtab: Subtab,
    pub process: crate::process_data::ProcessData,
    pub results: crate::results_tab::ResultsTab,
    pub filters: Filters,
    /// Today's rows, oldest first, built from the gateway's entries as
    /// they arrive.
    today: Vec<Row>,
    /// How many of the gateway's entries `today` has seen.
    seen: u64,
    /// An earlier day's rows, once read.
    earlier: Option<(NaiveDate, Result<Vec<Row>, String>)>,
    loading: Option<(NaiveDate, Loading)>,
    /// The days with a file, newest first, and when they were last listed.
    days: Vec<NaiveDate>,
    listed_at: Option<f64>,
}

impl Datalog {
    /// Take the entries the gateway has written since the last call.
    pub fn update(&mut self, gateway: &Gateway) {
        let total = gateway.entries_written();
        if total == self.seen {
            return;
        }
        let entries = gateway.entries();
        let new = usize::try_from(total - self.seen)
            .unwrap_or(usize::MAX)
            .min(entries.len());
        self.today.extend(
            entries
                .iter()
                .skip(entries.len() - new)
                .filter_map(Row::from_entry),
        );
        // Keep the same bound as the gateway.
        let excess = self.today.len().saturating_sub(vc_gateway::MAX_RECORDS);
        self.today.drain(..excess);
        self.seen = total;
    }

    /// The rows the filters keep, newest first.
    pub fn rows(&self) -> Vec<&Row> {
        let all: &[Row] = match (&self.filters.day, &self.earlier) {
            (None, _) => &self.today,
            (Some(day), Some((d, Ok(rows)))) if d == day => rows,
            _ => &[],
        };
        all.iter().rev().filter(|r| self.filters.keeps(r)).collect()
    }

    /// Read `day`'s file in `dir` on a worker thread.
    fn load(&mut self, dir: &Path, day: NaiveDate) {
        let path = vc_gateway::log::day_file(dir, day);
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("vc-datalog".into())
            .spawn(move || {
                let _ = tx.send(read_day(&path));
            });
        match spawned {
            Ok(_) => self.loading = Some((day, rx)),
            Err(e) => self.earlier = Some((day, Err(format!("could not read it: {e}")))),
        }
    }

    fn poll_loading(&mut self) {
        let Some((day, rx)) = self.loading.take() else {
            return;
        };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => self.loading = Some((day, rx)),
            Err(TryRecvError::Disconnected) => {
                self.earlier = Some((day, Err("the read failed".into())));
            }
            Ok(result) => self.earlier = Some((day, result)),
        }
    }

    /// The days that have a file in `dir`, newest first; listed again
    /// every few seconds while the tab shows.
    fn list_days(&mut self, dir: Option<&Path>, now: f64) {
        const EVERY_S: f64 = 5.0;
        if self.listed_at.is_some_and(|t| now - t < EVERY_S) {
            return;
        }
        self.listed_at = Some(now);
        self.days = dir.map(days_in).unwrap_or_default();
    }

    /// Draw the tab.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &vc_gateway::Session,
        description: &IoDescription,
        theme: &Theme,
    ) {
        self.update(gateway);
        self.poll_loading();

        ui.horizontal(|ui| {
            for subtab in Subtab::ALL {
                if ui
                    .add(Button::selectable(self.subtab == subtab, subtab.label()))
                    .clicked()
                {
                    self.subtab = subtab;
                }
            }
        });
        ui.add_space(theme.space.s);
        if self.subtab == Subtab::ProcessData {
            self.process.show(ui, gateway, session, theme);
            return;
        }
        if self.subtab == Subtab::Results {
            self.results.show(ui, gateway, session, theme);
            // "Open run": the run in Process data.
            if let Some(run) = self.results.open_run.take() {
                self.process.open(&run);
                self.subtab = Subtab::ProcessData;
            }
            return;
        }
        let now = ui.input(|i| i.time);
        self.list_days(gateway.log_dir(), now);
        self.filter_bar(ui, gateway, description);
        ui.add_space(theme.space.s);

        if let Some(day) = self.filters.day {
            if self.loading.as_ref().is_some_and(|(d, _)| *d == day) {
                ui.label("Loading…");
                return;
            }
            match &self.earlier {
                Some((d, Err(e))) if *d == day => {
                    ui.colored_label(theme.color.error.text, format!("{day}: {e}"));
                    return;
                }
                Some((d, Ok(_))) if *d == day => {}
                _ => {
                    if let Some(dir) = gateway.log_dir().map(Path::to_path_buf) {
                        self.load(&dir, day);
                    }
                    ui.label("Loading…");
                    return;
                }
            }
        }
        self.table(ui, theme);
    }

    fn filter_bar(&mut self, ui: &mut Ui, gateway: &Gateway, description: &IoDescription) {
        let today = Local::now().date_naive();
        ui.horizontal_wrapped(|ui| {
            let day_text = |d: Option<NaiveDate>| match d {
                None => format!("Today ({today})"),
                Some(d) => d.to_string(),
            };
            let mut day = self.filters.day;
            ComboBox::from_id_salt("datalog day")
                .selected_text(day_text(day))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut day, None, day_text(None));
                    for d in self.days.iter().filter(|d| **d != today) {
                        ui.selectable_value(&mut day, Some(*d), d.to_string());
                    }
                });
            if day != self.filters.day {
                self.filters.day = day;
                self.earlier = None;
                self.loading = None;
            }

            let mut users: Vec<String> = match (&self.filters.day, &self.earlier) {
                (None, _) => self.today.iter().map(|r| r.user.clone()).collect(),
                (Some(_), Some((_, Ok(rows)))) => rows.iter().map(|r| r.user.clone()).collect(),
                _ => Vec::new(),
            };
            users.sort();
            users.dedup();
            let user_text = |u: &Option<String>| match u.as_deref() {
                None => "All users".to_owned(),
                Some("") => "(nobody)".to_owned(),
                Some(u) => u.to_owned(),
            };
            ComboBox::from_id_salt("datalog user")
                .selected_text(user_text(&self.filters.user))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.filters.user, None, user_text(&None));
                    for u in users {
                        let text = user_text(&Some(u.clone()));
                        ui.selectable_value(&mut self.filters.user, Some(u), text);
                    }
                });

            let target_text = |t: &Option<String>| match t {
                None => "All devices".to_owned(),
                Some(t) => t.clone(),
            };
            ComboBox::from_id_salt("datalog target")
                .selected_text(target_text(&self.filters.target))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.filters.target, None, target_text(&None));
                    for system in description.systems.iter().filter(|s| !s.name.is_empty()) {
                        let name = system.name.clone();
                        let text = format!("System: {}", system.title);
                        ui.selectable_value(&mut self.filters.target, Some(name), text);
                    }
                    for device in &description.devices {
                        let name = device.name.clone();
                        ui.selectable_value(&mut self.filters.target, Some(name.clone()), name);
                    }
                });

            ComboBox::from_id_salt("datalog result")
                .selected_text(self.filters.result.label())
                .show_ui(ui, |ui| {
                    for r in ResultFilter::ALL {
                        ui.selectable_value(&mut self.filters.result, r, r.label());
                    }
                });

            ui.add(Checkbox::new(
                &mut self.filters.show_other,
                "Sessions and policy",
            ));
            ui.add(Checkbox::new(&mut self.filters.show_behaviors, "Behaviors"));
            // Only where there is something for it to hide: never on the real
            // bus.
            let shown: &[Row] = match (&self.filters.day, &self.earlier) {
                (None, _) => &self.today,
                (Some(_), Some((_, Ok(rows)))) => rows,
                _ => &[],
            };
            if shown.iter().any(|r| r.source == SIMULATOR) {
                ui.add(Checkbox::new(&mut self.filters.show_simulator, "Simulator"));
            }
            if gateway.log_dir().is_none() {
                ui.weak("No log file: today only, from memory.");
            }
        });
    }

    fn table(&self, ui: &mut Ui, theme: &Theme) {
        let rows = self.rows();
        if rows.is_empty() {
            ui.label("No entries.");
            return;
        }
        let titles = [
            "Time", "User", "Level", "Source", "Target", "Command", "Value", "Result",
        ];
        Grid::new("datalog header")
            .num_columns(titles.len())
            .spacing([theme.space.l, theme.space.s])
            .show(ui, |ui| {
                for title in titles {
                    ui.label(RichText::new(title).strong());
                }
                ui.end_row();
            });
        // `show_rows` places rows at `row_height` plus the UI's item
        // spacing, and draws only those in view. The grid must lay them
        // out at exactly that pitch, or the height it reserves and the rows
        // it draws disagree and the bottom of the list jumps. So every row
        // is given one height, and the grid's spacing is the UI's.
        let row_height = ui
            .text_style_height(&TextStyle::Body)
            .max(ui.spacing().interact_size.y);
        let row_gap = ui.spacing().item_spacing.y;
        ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            row_height,
            rows.len(),
            |ui, range| {
                Grid::new("datalog rows")
                    .num_columns(titles.len())
                    .striped(true)
                    .min_row_height(row_height)
                    .spacing([theme.space.l, row_gap])
                    .show(ui, |ui| {
                        for row in &rows[range] {
                            let color = match row.kind {
                                Kind::NotApplied => Some(theme.color.log.denied),
                                Kind::Applied | Kind::Other => None,
                            };
                            let text = |s: &str| {
                                let t = RichText::new(s);
                                match color {
                                    Some(c) => t.color(c),
                                    None => t,
                                }
                            };
                            let label = row.label();
                            let first = ui.add(Label::new(text(&row.time)).sense(Sense::hover()));
                            first.widget_info(|| {
                                WidgetInfo::labeled(egui::Role::Label, true, &label)
                            });
                            let user = if row.user.is_empty() {
                                "—"
                            } else {
                                &row.user
                            };
                            for cell in [
                                user,
                                &row.level,
                                &row.source,
                                &row.target,
                                &row.command,
                                &row.value,
                                &row.result,
                            ] {
                                ui.label(text(cell));
                            }
                            ui.end_row();
                        }
                    });
            },
        );
    }
}

/// Every row of a day file. A line it does not understand is skipped.
fn read_day(path: &PathBuf) -> Result<Vec<Row>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    Ok(text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| Row::from_json(&v))
        .collect())
}

/// The days with a file in `dir`, newest first.
fn days_in(dir: &Path) -> Vec<NaiveDate> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut days: Vec<NaiveDate> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let day = name.strip_prefix("commands-")?.strip_suffix(".jsonl")?;
            NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
        })
        .collect();
    days.sort_unstable_by(|a, b| b.cmp(a));
    days
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(line: &str) -> Row {
        Row::from_json(&serde_json::from_str(line).unwrap()).unwrap()
    }

    #[test]
    fn behavior_rows_have_a_filter_of_their_own_and_follow_the_system() {
        let state = row(
            r#"{"kind":"behavior","time":"2026-11-28T10:00:01.000-05:00","source":"vc-operator","event":"state","target":"chamber","detail":"high_vacuum","cycle":7}"#,
        );
        let sent = row(
            r#"{"kind":"behavior","time":"2026-11-28T10:00:01.000-05:00","source":"vc-operator","event":"command","target":"chamber.v_rough","command":"valve.open","result":"applied","user":"service","cycle":8}"#,
        );
        let person = row(
            r#"{"kind":"command","time":"2026-11-28T10:00:01.000-05:00","user":"service","target":"chamber.v_rough","command":"valve.open","result":"applied"}"#,
        );
        let login = row(
            r#"{"kind":"session","time":"2026-11-28T10:00:01.000-05:00","user":"service","event":"login"}"#,
        );
        let mut f = Filters::default();
        assert!([&state, &sent, &person, &login].iter().all(|r| f.keeps(r)));
        // Sessions off leaves behaviors; behaviors off leaves the person's.
        f.show_other = false;
        assert!(f.keeps(&state) && f.keeps(&sent) && !f.keeps(&login));
        f.show_behaviors = false;
        assert!(!f.keeps(&state) && !f.keeps(&sent) && f.keeps(&person));
        // A system keeps its own behavior rows and its devices'.
        let f = Filters {
            target: Some("chamber".into()),
            ..Filters::default()
        };
        assert!(f.keeps(&state) && f.keeps(&sent) && f.keeps(&person));
        let f = Filters {
            target: Some("gasbox".into()),
            ..Filters::default()
        };
        assert!(!f.keeps(&state) && !f.keeps(&sent));
        // A result filter keeps a behavior's commands, not its states.
        let f = Filters {
            result: ResultFilter::Applied,
            ..Filters::default()
        };
        assert!(f.keeps(&sent) && !f.keeps(&state));
    }

    #[test]
    fn what_was_done_to_the_simulator_becomes_a_row() {
        let line = |rest: &str| {
            row(&format!(
                r#"{{"kind":"sim","time":"2026-12-27T10:00:01.000-05:00","source":"vc-operator",{rest}}}"#
            ))
        };
        let set = line(
            r#""event":"set","target":"ai.ch1.value","device":"chamber.g_chamber","fault":"leak","value":5.0,"user":"process","cycle":7"#,
        );
        assert_eq!((set.kind, set.source.as_str()), (Kind::Other, "simulator"));
        assert_eq!(
            set.label(),
            "10:00:01 process set chamber.g_chamber leak · on ai.ch1.value"
        );
        assert_eq!(set.value, "5");
        let lost = line(r#""event":"at_start","target":"bus","fault":"lost","after_s":40.0"#);
        assert_eq!(lost.label(), "10:00:01 - at start bus lost · after 40 s");
        let all = line(r#""event":"cleared_all","count":2,"user":"","cycle":9"#);
        assert_eq!(all.result, "2 faults");
        let step = line(r#""event":"stepped","count":10,"user":"","cycle":9"#);
        assert_eq!((&*step.command, &*step.result), ("stepped", "10 cycles"));
        let replay = line(
            r#""event":"replay","target":"a.b / c:d @ n4","count":712,"note":"by itself","cycle":712"#,
        );
        assert_eq!(replay.target, "a.b / c:d @ n4");
        assert_eq!(replay.result, "712 cycles · by itself");
        // With its device's system, and hidden by its own box.
        let chamber = Filters {
            target: Some("chamber".into()),
            show_other: false,
            ..Filters::default()
        };
        assert!(chamber.keeps(&set) && !chamber.keeps(&lost));
        let hidden = Filters {
            show_simulator: false,
            ..Filters::default()
        };
        assert!(!hidden.keeps(&set));
    }

    #[test]
    fn a_trip_becomes_a_row() {
        let line = |result: &str| {
            row(&format!(
                r#"{{"kind":"trip","time":"2026-11-30T10:00:01.000-05:00","source":"vc-operator","target":"chamber.v_gate","command":"valve.close","result":"{result}","cause":"interlock: chamber below 0.1 Torr","cycle":7}}"#
            ))
        };
        let sent = line("applied");
        assert_eq!(sent.kind, Kind::Applied);
        assert_eq!(
            (sent.command.as_str(), sent.user.as_str()),
            ("valve.close", "")
        );
        assert_eq!(sent.target, "chamber.v_gate");
        assert_eq!(
            sent.result,
            "trip applied · interlock: chamber below 0.1 Torr"
        );
        let held = line("held: robot arm must be home");
        assert_eq!(held.kind, Kind::NotApplied);
        assert_eq!(
            held.result,
            "trip held: robot arm must be home · interlock: chamber below 0.1 Torr"
        );
    }

    #[test]
    fn a_behaviors_entries_become_rows() {
        let sent = row(
            r#"{"kind":"behavior","time":"2026-11-28T10:00:01.000-05:00","source":"vc-operator","event":"command","target":"chamber.v_rough","behavior":"chamber.pump_down","node":"Open roughing valve","command":"valve.open","value":null,"result":"applied","user":"service","cycle":184930}"#,
        );
        assert_eq!(sent.kind, Kind::Applied);
        assert_eq!(sent.source, "behavior");
        assert_eq!(sent.command, "valve.open");
        assert_eq!(sent.target, "chamber.v_rough");
        assert_eq!(sent.user, "service");
        assert_eq!(
            sent.result,
            "chamber.pump_down · Open roughing valve · applied"
        );
        let refused = row(
            r#"{"kind":"behavior","time":"2026-11-28T10:00:01.000-05:00","source":"vc-operator","event":"command","target":"gasbox.v_o2","behavior":"gasbox.argon_oxygen","node":"Open gas valves","command":"valve.open","value":null,"result":"rejected: interlocked: H2 valve must be closed","cycle":5}"#,
        );
        assert_eq!(refused.kind, Kind::NotApplied);
        let failed = row(
            r#"{"kind":"behavior","time":"2026-11-28T10:01:01.000-05:00","source":"vc-operator","event":"failed","target":"chamber","behavior":"chamber.pump_down","node":"Wait for 0.1 Torr","detail":"timed out","user":"service","cycle":190930}"#,
        );
        assert_eq!(failed.kind, Kind::Other);
        assert_eq!(failed.command, "failed");
        assert_eq!(failed.target, "chamber");
        assert_eq!(
            failed.result,
            "chamber.pump_down · Wait for 0.1 Torr · timed out"
        );
        let stopped = row(
            r#"{"kind":"behavior","time":"2026-11-28T10:01:01.000-05:00","source":"vc-operator","event":"stopped","target":"chamber","behavior":"chamber.pump_down","cause":"all off","cycle":7}"#,
        );
        assert_eq!(stopped.result, "chamber.pump_down · all off");
        let state = row(
            r#"{"kind":"behavior","time":"2026-11-28T10:01:01.000-05:00","source":"vc-operator","event":"state","target":"chamber","detail":"high_vacuum","cycle":7}"#,
        );
        assert_eq!(state.command, "state");
        assert_eq!(state.result, "high_vacuum");
    }

    #[test]
    fn a_line_becomes_a_row_with_a_label() {
        let r = row(
            r#"{"kind":"command","time":"2026-11-25T20:41:07.512-05:00","seq":4182,"user":"service","level":"service","source":"vc-operator","tab":"manual","target":"chamber.v1","command":"valve.open","value":null,"result":"applied","cycle":1849302}"#,
        );
        assert_eq!(r.time, "20:41:07");
        assert_eq!(r.kind, Kind::Applied);
        assert_eq!(r.label(), "20:41:07 service valve.open chamber.v1 applied");
        let r = row(
            r#"{"kind":"command","time":"2026-11-25T20:41:09.020-05:00","user":"","level":"viewer","source":"vc-operator","target":"gas.mfc1","command":"mfc.set_flow","value":12.5,"result":"denied: needs service"}"#,
        );
        assert_eq!(r.kind, Kind::NotApplied);
        assert_eq!(r.value, "12.500");
        assert_eq!(
            r.label(),
            "20:41:09 - mfc.set_flow gas.mfc1 denied: needs service"
        );
        let r = row(
            r#"{"kind":"session","time":"2026-11-25T20:55:00.004-05:00","user":"service","level":"service","source":"vc-operator","event":"auto-logout"}"#,
        );
        assert_eq!((r.kind, r.command.as_str()), (Kind::Other, "auto-logout"));
        assert!(Row::from_json(&serde_json::json!({"kind": "nonsense", "time": "x"})).is_none());
    }

    #[test]
    fn the_filters_keep_what_they_say() {
        let applied = row(
            r#"{"kind":"command","time":"2026-11-25T20:41:07.512-05:00","user":"service","target":"chamber.v1","command":"valve.open","result":"applied"}"#,
        );
        let denied = row(
            r#"{"kind":"command","time":"2026-11-25T20:41:09.020-05:00","user":"","target":"gasbox.mfc1","command":"mfc.set_flow","result":"denied: needs service"}"#,
        );
        let session = row(
            r#"{"kind":"session","time":"2026-11-25T20:55:00.004-05:00","user":"service","event":"login"}"#,
        );
        let keeps = |f: &Filters| {
            [&applied, &denied, &session]
                .iter()
                .map(|r| f.keeps(r))
                .collect::<Vec<_>>()
        };
        assert_eq!(keeps(&Filters::default()), [true, true, true]);
        let f = Filters {
            result: ResultFilter::NotApplied,
            ..Filters::default()
        };
        assert_eq!(keeps(&f), [false, true, false]);
        let f = Filters {
            target: Some("chamber".into()),
            ..Filters::default()
        };
        assert_eq!(
            keeps(&f),
            [true, false, false],
            "a system keeps its devices"
        );
        let f = Filters {
            user: Some("service".into()),
            show_other: false,
            ..Filters::default()
        };
        assert_eq!(keeps(&f), [true, false, false]);
    }
}
