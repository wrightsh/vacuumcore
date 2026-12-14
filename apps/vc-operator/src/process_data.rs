//! The Process data subtab of Datalog (Goal 12, D137): the recorded runs,
//! found by filters, and up to [`MAX_SELECTED`] of them selected to be
//! charted.
//!
//! The list is read through the gateway's [`Runs`] on a worker thread, for
//! the dates asked; the other filters work on what was read, so their
//! choices are the systems, behaviors, and recipes of the runs in range.
//! It is read again when the dates change, every few seconds while the
//! subtab shows, when a run ends, and on Refresh.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use chrono::{Days, Local, NaiveDate};
use eframe::egui::{
    self, Button, Checkbox, ComboBox, Grid, Label, RichText, ScrollArea, TextEdit, Ui, WidgetInfo,
};
use vc_api::process_data::{RunEnd, RunFilter, RunSummary};
use vc_gateway::Gateway;
use vc_gateway::runs::Runs;
use vc_theme::Theme;

use crate::chart::ChartData;
use crate::chart_view::ChartView;

/// At most this many runs are selected at once (D138).
pub const MAX_SELECTED: usize = 12;

/// The date range at first: the last 30 days, today included.
const FIRST_DAYS: u64 = 30;

/// How often the list is read again while the subtab shows.
const LIST_EVERY_S: f64 = 5.0;

/// Why a thirteenth run is not selected.
pub const LIMIT_REASON: &str = "At most 12 runs are selected at once: clear one to select another.";

/// A list being read: the dates it is for, and where it arrives.
type Loading = ((String, String), Receiver<Vec<RunSummary>>);

/// The Process data subtab's state. Kept while the application runs; not
/// saved.
pub struct ProcessData {
    /// System, behavior, recipe, how it ended, with retries, and text. Its
    /// dates are taken from [`ProcessData::from`] and [`ProcessData::to`].
    pub filter: RunFilter,
    /// The first and last day, `YYYY-MM-DD`, as typed.
    pub from: String,
    pub to: String,
    /// The runs of the dates listed, newest first, before the other
    /// filters.
    in_range: Vec<RunSummary>,
    /// The dates `in_range` is for, and when it was read.
    listed: Option<(String, String)>,
    listed_at: Option<f64>,
    /// How many runs the recorder had finished when last listed.
    finished: u64,
    loading: Option<Loading>,
    /// The selected runs, in the order selected; kept when a filter hides
    /// them.
    selected: Vec<RunSummary>,
    /// Why the last selection was refused.
    pub refused: Option<String>,
    /// What the chart shows and how its axes are set.
    pub view: ChartView,
    /// The run drawn: its id, how it had ended when read, and what was
    /// read.
    charted: Option<Charted>,
    chart_loading: Option<ChartLoading>,
}

/// A run being read for the chart: its id, how it had ended, and where
/// what is read arrives.
type ChartLoading = (String, RunEnd, Receiver<Result<ChartData, String>>);

/// A run read for the chart.
struct Charted {
    id: String,
    end: RunEnd,
    data: Result<Arc<ChartData>, String>,
}

impl Default for ProcessData {
    fn default() -> Self {
        Self::for_today(Local::now().date_naive())
    }
}

impl ProcessData {
    /// The subtab as it opens on `today`: the last 30 days, every run.
    pub fn for_today(today: NaiveDate) -> Self {
        let first = today
            .checked_sub_days(Days::new(FIRST_DAYS - 1))
            .unwrap_or(today);
        Self {
            filter: RunFilter::default(),
            from: first.to_string(),
            to: today.to_string(),
            in_range: Vec::new(),
            listed: None,
            listed_at: None,
            finished: 0,
            loading: None,
            selected: Vec::new(),
            refused: None,
            view: ChartView::default(),
            charted: None,
            chart_loading: None,
        }
    }

    /// The dates typed, or why they cannot be used.
    pub fn dates(&self) -> Result<(String, String), String> {
        let day = |text: &str, which: &str| {
            NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
                .map_err(|_| format!("{which}: write a date as YYYY-MM-DD"))
        };
        let (from, to) = (day(&self.from, "From")?, day(&self.to, "To")?);
        if from > to {
            return Err("From is after To".into());
        }
        Ok((from.to_string(), to.to_string()))
    }

    /// The runs the filters keep, newest first.
    pub fn runs(&self) -> Vec<&RunSummary> {
        self.in_range
            .iter()
            .filter(|r| self.filter.keeps(r))
            .collect()
    }

    /// Set the runs of the dates listed, as a read gives them.
    pub fn set_listed(&mut self, dates: (String, String), runs: Vec<RunSummary>) {
        // A selected run takes what was read of it now: a running run
        // may have ended since.
        for s in &mut self.selected {
            if let Some(r) = runs.iter().find(|r| r.id == s.id) {
                *s = r.clone();
            }
        }
        self.in_range = runs;
        self.listed = Some(dates);
    }

    pub fn selected(&self) -> &[RunSummary] {
        &self.selected
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.iter().any(|r| r.id == id)
    }

    /// Select `run`, unless [`MAX_SELECTED`] are; then nothing changes and
    /// the reason is kept to show.
    pub fn select(&mut self, run: &RunSummary) -> Result<(), &'static str> {
        if self.is_selected(&run.id) {
            return Ok(());
        }
        if let Some(why) = &run.unreadable {
            self.refused = Some(format!("{}: {why}", run.id));
            return Err("unreadable");
        }
        if self.selected.len() >= MAX_SELECTED {
            self.refused = Some(LIMIT_REASON.into());
            return Err(LIMIT_REASON);
        }
        self.refused = None;
        self.selected.push(run.clone());
        Ok(())
    }

    pub fn unselect(&mut self, id: &str) {
        self.selected.retain(|r| r.id != id);
        self.refused = None;
    }

    /// Read the list for `dates` with `runs` on a worker thread.
    fn request(&mut self, runs: Runs, dates: (String, String)) {
        let (tx, rx) = mpsc::channel();
        let filter = RunFilter {
            from: Some(dates.0.clone()),
            to: Some(dates.1.clone()),
            ..RunFilter::default()
        };
        let spawned = std::thread::Builder::new()
            .name("vc-runs".into())
            .spawn(move || {
                let _ = tx.send(runs.list(&filter));
            });
        if spawned.is_ok() {
            self.loading = Some((dates, rx));
        }
    }

    fn poll(&mut self) {
        let Some((dates, rx)) = self.loading.take() else {
            return;
        };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => self.loading = Some((dates, rx)),
            Err(TryRecvError::Disconnected) => {}
            Ok(runs) => self.set_listed(dates, runs),
        }
    }

    /// Read the list again if it is due: new dates, a run ended, a few
    /// seconds passed, or `now_asked`.
    fn list_if_due(&mut self, gateway: &Gateway, now: f64, now_asked: bool) {
        let (Some(runs), Ok(dates)) = (gateway.runs(), self.dates()) else {
            return;
        };
        let finished = gateway.runs_finished();
        let due = now_asked
            || self.listed.as_ref() != Some(&dates)
            || finished != self.finished
            || self.listed_at.is_none_or(|t| now - t >= LIST_EVERY_S);
        if !due
            || self
                .loading
                .as_ref()
                .is_some_and(|(d, _)| *d == dates && !now_asked)
        {
            return;
        }
        self.finished = finished;
        self.listed_at = Some(now);
        self.request(runs, dates);
    }

    /// Whether the list is being read for the first time.
    pub fn loading(&self) -> bool {
        self.loading.is_some() && self.listed.is_none()
    }

    /// The data of the run drawn, once read.
    #[cfg(test)]
    pub fn chart_data(&self) -> Option<&ChartData> {
        match &self.charted {
            Some(Charted { data: Ok(d), .. }) => Some(d),
            _ => None,
        }
    }

    /// Read the run to draw, the first selected, if it is not the one
    /// read, has ended since, or `again`.
    fn chart_if_due(&mut self, runs: Runs, again: bool) {
        let Some(want) = self.selected.first() else {
            self.charted = None;
            self.chart_loading = None;
            return;
        };
        let (id, end) = (want.id.clone(), want.end);
        let read = self
            .charted
            .as_ref()
            .is_some_and(|c| c.id == id && c.end == end);
        let reading = self
            .chart_loading
            .as_ref()
            .is_some_and(|(i, e, _)| *i == id && *e == end);
        if (read || reading) && !again {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let run = id.clone();
        let spawned = std::thread::Builder::new()
            .name("vc-run-read".into())
            .spawn(move || {
                let data = runs
                    .read(&run)
                    .map(|file| ChartData::from_file(&file))
                    .map_err(|e| e.to_string());
                let _ = tx.send(data);
            });
        if spawned.is_ok() {
            self.chart_loading = Some((id, end, rx));
        }
    }

    fn poll_chart(&mut self) {
        let Some((id, end, rx)) = self.chart_loading.take() else {
            return;
        };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => self.chart_loading = Some((id, end, rx)),
            Err(TryRecvError::Disconnected) => {
                self.charted = Some(Charted {
                    id,
                    end,
                    data: Err("the read failed".into()),
                });
            }
            Ok(data) => {
                self.charted = Some(Charted {
                    id,
                    end,
                    data: data.map(Arc::new),
                });
            }
        }
    }

    /// Draw the subtab.
    pub fn show(&mut self, ui: &mut Ui, gateway: &Gateway, theme: &Theme) {
        self.poll();
        if gateway.runs().is_none() {
            ui.label("Process data is not recorded by this application.");
            return;
        }
        let now = ui.input(|i| i.time);
        let mut refresh = false;
        egui::Panel::left("process data runs")
            .resizable(true)
            .default_size(theme.size.run_list_width)
            .min_size(theme.size.tray_width)
            .show(ui, |ui| {
                refresh = self.filter_bar(ui, theme);
                ui.add_space(theme.space.s);
                self.list(ui, theme);
            });
        self.list_if_due(gateway, now, refresh);
        if let Some(runs) = gateway.runs() {
            self.chart_if_due(runs, refresh);
        }
        self.poll_chart();
        if self.loading.is_some() || self.chart_loading.is_some() {
            ui.ctx().request_repaint();
        } else {
            // A finished run or a new day is picked up without input.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(LIST_EVERY_S));
        }
        if self.selected.is_empty() {
            ui.label("Select runs in the list to chart them.");
            return;
        }
        let data = match &self.charted {
            Some(c) if self.selected.first().is_some_and(|s| s.id == c.id) => Some(&c.data),
            _ => None,
        }
        .cloned();
        egui::Panel::right("process data tray")
            .resizable(true)
            .default_size(theme.size.chart_tray_width)
            .min_size(theme.size.tray_width)
            .show(ui, |ui| {
                ScrollArea::both()
                    .auto_shrink(false)
                    .id_salt("process data tray")
                    .show(ui, |ui| {
                        self.selection(ui, theme);
                        if let Some(Ok(data)) = &data {
                            ui.separator();
                            self.view.tray(ui, data, theme);
                        }
                    });
            });
        // The tray may have cleared the selection.
        let Some(first) = self.selected.first().cloned() else {
            ui.label("Select runs in the list to chart them.");
            return;
        };
        ui.label(RichText::new(run_label(&first)).strong());
        if self.selected.len() > 1 {
            ui.weak("The first selected run is drawn.");
        }
        match &data {
            None => {
                ui.label("Reading the run…");
            }
            Some(Err(e)) => {
                ui.colored_label(theme.color.error.text, format!("Cannot read it: {e}"));
            }
            Some(Ok(data)) => {
                if data.gaps > 0 || first.lost_rows > 0 {
                    ui.colored_label(
                        theme.color.warning.text,
                        "Rows are missing where a line breaks.",
                    );
                }
                self.view.chart(ui, data, theme);
            }
        }
    }

    /// The filters; returns whether Refresh was clicked.
    fn filter_bar(&mut self, ui: &mut Ui, theme: &Theme) -> bool {
        let mut refresh = false;
        let in_system: Vec<&RunSummary> = self
            .in_range
            .iter()
            .filter(|r| self.filter.system.as_ref().is_none_or(|s| *s == r.system))
            .collect();
        let systems = distinct(self.in_range.iter().map(|r| r.system.clone()));
        let behaviors = distinct(in_system.iter().map(|r| r.behavior.clone()));
        let titles: Vec<(String, String)> = behaviors
            .iter()
            .map(|b| {
                let title = in_system
                    .iter()
                    .find(|r| &r.behavior == b)
                    .and_then(|r| r.behavior_title.clone())
                    .unwrap_or_else(|| b.clone());
                (b.clone(), title)
            })
            .collect();
        let recipes = distinct(
            in_system
                .iter()
                .filter(|r| {
                    self.filter
                        .behavior
                        .as_ref()
                        .is_none_or(|b| *b == r.behavior)
                })
                .filter_map(|r| r.recipe.clone()),
        );

        Grid::new("process data filters")
            .num_columns(2)
            .spacing([theme.space.m, theme.space.s])
            .show(ui, |ui| {
                ui.label("System");
                choice(
                    ui,
                    "runs system",
                    &mut self.filter.system,
                    &systems,
                    "Every system",
                    |s| s.to_owned(),
                );
                ui.end_row();

                ui.label("Behavior");
                choice(
                    ui,
                    "runs behavior",
                    &mut self.filter.behavior,
                    &behaviors,
                    "Every behavior",
                    |b| {
                        titles
                            .iter()
                            .find(|(n, _)| n == b)
                            .map_or_else(|| b.to_owned(), |(_, t)| t.clone())
                    },
                );
                ui.end_row();

                ui.label("Recipe");
                choice(
                    ui,
                    "runs recipe",
                    &mut self.filter.recipe,
                    &recipes,
                    "Any recipe",
                    |r| r.to_owned(),
                );
                ui.end_row();

                ui.label("Dates");
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut self.from).desired_width(theme.size.field))
                        .widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, "From"));
                    ui.label("to");
                    ui.add(TextEdit::singleline(&mut self.to).desired_width(theme.size.field))
                        .widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, "To"));
                });
                ui.end_row();

                ui.label("Ended");
                let ended_text = |e: Option<RunEnd>| e.map_or("Any way", RunEnd::label);
                ComboBox::from_id_salt("runs ended")
                    .selected_text(ended_text(self.filter.ended))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.filter.ended, None, ended_text(None));
                        for e in RunEnd::ALL {
                            ui.selectable_value(&mut self.filter.ended, Some(e), e.label());
                        }
                    });
                ui.end_row();

                ui.label("Find");
                ui.add(
                    TextEdit::singleline(&mut self.filter.text)
                        .hint_text("a name, recipe, or user")
                        .desired_width(theme.size.field * 2.0),
                )
                .widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, "Text to find"));
                ui.end_row();
            });
        ui.horizontal(|ui| {
            ui.add(Checkbox::new(&mut self.filter.with_retries, "With retries"));
            if ui.add(Button::new("Refresh")).clicked() {
                refresh = true;
            }
        });
        if let Err(e) = self.dates() {
            ui.colored_label(theme.color.error.text, e);
        }
        refresh
    }

    fn list(&mut self, ui: &mut Ui, theme: &Theme) {
        if self.loading() {
            ui.label("Loading…");
            return;
        }
        let shown: Vec<RunSummary> = self.runs().into_iter().cloned().collect();
        ui.label(format!(
            "{} of {} runs · {} of {MAX_SELECTED} selected",
            shown.len(),
            self.in_range.len(),
            self.selected.len()
        ));
        if let Some(why) = &self.refused {
            ui.colored_label(theme.color.warning.text, why);
        }
        if shown.is_empty() {
            ui.label("No runs.");
            return;
        }
        let titles = [
            "", "Started", "Behavior", "Recipe", "Duration", "Ended", "Retries",
        ];
        let mut toggled: Option<(RunSummary, bool)> = None;
        // Both ways, so the panel can be narrower than the list.
        ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            Grid::new("process data runs")
                .num_columns(titles.len())
                .striped(true)
                .spacing([theme.space.m, theme.space.s])
                .show(ui, |ui| {
                    for title in titles {
                        ui.label(RichText::new(title).strong());
                    }
                    ui.end_row();
                    for run in &shown {
                        let mut on = self.is_selected(&run.id);
                        let readable = run.unreadable.is_none();
                        let label = run_label(run);
                        let response = ui.add_enabled(readable, Checkbox::without_text(&mut on));
                        response.widget_info(|| {
                            WidgetInfo::selected(egui::Role::CheckBox, readable, on, &label)
                        });
                        if response.changed() {
                            toggled = Some((run.clone(), on));
                        }
                        ui.label(short_time(&run.started));
                        ui.label(
                            run.behavior_title
                                .clone()
                                .unwrap_or_else(|| run.behavior.clone()),
                        );
                        let recipe = run.recipe.clone().unwrap_or_else(|| "—".into());
                        if run.recipe_changed {
                            ui.add(Label::new(
                                RichText::new(format!("{recipe} (changed since)"))
                                    .color(theme.color.warning.text),
                            ))
                            .on_hover_text("The recipe's file has changed since this run.");
                        } else {
                            ui.label(recipe);
                        }
                        ui.label(run.duration_ms.map(duration).unwrap_or_default());
                        match &run.unreadable {
                            Some(why) => {
                                ui.colored_label(theme.color.error.text, "Unreadable")
                                    .on_hover_text(why);
                            }
                            None => {
                                let color = match run.end {
                                    RunEnd::Succeeded | RunEnd::Running => None,
                                    _ => Some(theme.color.warning.text),
                                };
                                let text = RichText::new(run.end.label());
                                let text = match color {
                                    Some(c) => text.color(c),
                                    None => text,
                                };
                                let r = ui.label(text);
                                if let Some(cause) = &run.cause {
                                    r.on_hover_text(cause);
                                }
                            }
                        }
                        ui.label(if run.retries > 0 {
                            run.retries.to_string()
                        } else {
                            String::new()
                        });
                        ui.end_row();
                    }
                });
        });
        match toggled {
            Some((run, true)) => {
                let _ = self.select(&run);
            }
            Some((run, false)) => self.unselect(&run.id),
            None => {}
        }
    }

    /// The selected runs, each with a way to clear it.
    fn selection(&mut self, ui: &mut Ui, theme: &Theme) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Selected runs").strong());
            if ui.add(Button::new("Clear all")).clicked() {
                self.selected.clear();
                self.refused = None;
            }
        });
        ui.add_space(theme.space.s);
        let mut clear = None;
        for run in self.selected() {
            ui.horizontal(|ui| {
                let label = format!("Clear {}", run_label(run));
                let button = ui.add(Button::new("Clear"));
                button.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
                if button.clicked() {
                    clear = Some(run.id.clone());
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(run_label(run)).strong());
                    ui.label(details(run));
                    if let Some(cause) = &run.cause {
                        ui.label(cause);
                    }
                    if run.lost_rows > 0 {
                        ui.colored_label(
                            theme.color.warning.text,
                            format!("{} rows lost", run.lost_rows),
                        );
                    }
                });
            });
            ui.add_space(theme.space.s);
        }

        if let Some(id) = clear {
            self.unselect(&id);
        }
    }
}

/// A combo box over `values`, with `none` for every one of them.
fn choice(
    ui: &mut Ui,
    id: &str,
    value: &mut Option<String>,
    values: &[String],
    none: &str,
    text: impl Fn(&str) -> String,
) {
    let shown = value.as_deref().map_or_else(|| none.to_owned(), &text);
    ComboBox::from_id_salt(id)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, none);
            for v in values {
                ui.selectable_value(value, Some(v.clone()), text(v));
            }
        });
}

/// Each distinct value, sorted.
fn distinct(values: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = values.collect();
    out.sort();
    out.dedup();
    out
}

/// `2026-12-13T10:14:55.000-05:00` as `2026-12-13 10:14:55`.
pub fn short_time(started: &str) -> String {
    started.get(..19).unwrap_or(started).replacen('T', " ", 1)
}

/// Milliseconds as `m:ss`, or `h:mm:ss` from an hour.
pub fn duration(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// What a screen reader and the tests find a run by: when it started, the
/// behavior, and the recipe.
pub fn run_label(run: &RunSummary) -> String {
    let behavior = run.behavior_title.as_deref().unwrap_or(&run.behavior);
    let mut label = format!("{} {behavior}", short_time(&run.started));
    if let Some(recipe) = &run.recipe {
        label.push_str(&format!(" · {recipe}"));
    }
    label
}

/// How a selected run ended, how long it took, and who started it.
fn details(run: &RunSummary) -> String {
    let mut parts = vec![run.system.clone(), run.end.label().to_owned()];
    if let Some(ms) = run.duration_ms {
        parts.push(duration(ms));
    }
    if run.retries > 0 {
        parts.push(format!(
            "{} {}",
            run.retries,
            if run.retries == 1 { "retry" } else { "retries" }
        ));
    }
    if run.end != RunEnd::Running {
        parts.push(format!("{} rows", run.rows));
    }
    if let Some(user) = &run.user {
        parts.push(format!("by {user}"));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: &str, started: &str) -> RunSummary {
        RunSummary {
            id: id.into(),
            system: "chamber".into(),
            behavior: "process".into(),
            behavior_title: Some("Run process".into()),
            started: started.into(),
            ended: None,
            user: Some("operator".into()),
            recipe: Some("descum".into()),
            recipe_hash: None,
            recipe_changed: false,
            end: RunEnd::Succeeded,
            cause: None,
            retries: 0,
            rows: 10,
            lost_rows: 0,
            duration_ms: Some(65_000),
            unreadable: None,
        }
    }

    #[test]
    fn the_dates_start_as_the_last_30_days_and_are_checked() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        let mut p = ProcessData::for_today(today);
        assert_eq!(p.dates(), Ok(("2026-11-14".into(), "2026-12-13".into())));
        p.from = "2026-12-14".into();
        assert_eq!(p.dates(), Err("From is after To".into()));
        p.from = "yesterday".into();
        assert!(p.dates().unwrap_err().starts_with("From:"));
    }

    #[test]
    fn a_thirteenth_run_is_refused_with_the_reason_and_nothing_is_dropped() {
        let mut p = ProcessData::for_today(NaiveDate::from_ymd_opt(2026, 12, 13).unwrap());
        let runs: Vec<RunSummary> = (0..13)
            .map(|n| {
                run(
                    &format!("r{n}"),
                    &format!("2026-12-13T10:{n:02}:00.000-05:00"),
                )
            })
            .collect();
        for r in &runs[..12] {
            p.select(r).unwrap();
        }
        assert_eq!(p.select(&runs[12]), Err(LIMIT_REASON));
        assert_eq!(p.refused.as_deref(), Some(LIMIT_REASON));
        assert_eq!(p.selected().len(), 12);
        assert!(p.is_selected("r0") && !p.is_selected("r12"));
        // Selecting one already selected is not a thirteenth.
        p.select(&runs[3]).unwrap();
        p.unselect("r0");
        assert_eq!(p.refused, None);
        p.select(&runs[12]).unwrap();
        assert_eq!(p.selected().len(), 12);
    }

    #[test]
    fn an_unreadable_run_is_not_selected() {
        let mut p = ProcessData::default();
        let mut r = run("r", "2026-12-13T10:00:00.000-05:00");
        r.unreadable = Some("format 2 is not known to this release".into());
        assert!(p.select(&r).is_err());
        assert!(p.selected().is_empty());
        assert!(p.refused.unwrap().contains("format 2"));
    }

    #[test]
    fn a_selected_run_takes_what_a_later_read_says_of_it() {
        let mut p = ProcessData::default();
        let mut r = run("r", "2026-12-13T10:00:00.000-05:00");
        r.end = RunEnd::Running;
        p.select(&r).unwrap();
        r.end = RunEnd::Aborted;
        p.set_listed(("a".into(), "b".into()), vec![r]);
        assert_eq!(p.selected()[0].end, RunEnd::Aborted);
        // Filtered out, it stays selected.
        p.filter.ended = Some(RunEnd::Succeeded);
        assert!(p.runs().is_empty());
        assert_eq!(p.selected().len(), 1);
    }

    #[test]
    fn times_and_durations_read_short() {
        assert_eq!(
            short_time("2026-12-13T10:14:55.000-05:00"),
            "2026-12-13 10:14:55"
        );
        assert_eq!(duration(65_400), "1:05");
        assert_eq!(duration(3_723_000), "1:02:03");
        let r = run("r", "2026-12-13T10:14:55.000-05:00");
        assert_eq!(run_label(&r), "2026-12-13 10:14:55 Run process · descum");
        assert_eq!(
            details(&r),
            "chamber · Succeeded · 1:05 · 10 rows · by operator"
        );
    }
}
