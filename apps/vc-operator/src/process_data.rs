//! The Process data subtab of Datalog (Goal 12, D137): the recorded runs,
//! found by filters, and up to [`MAX_SELECTED`] of them selected to be
//! charted.
//!
//! The list is read through the gateway's [`Runs`] on a worker thread, for
//! the dates asked; the other filters work on what was read, so their
//! choices are the systems, behaviors, and recipes of the runs in range.
//! It is read again when the dates change, every few seconds while the
//! subtab shows, when a run ends, and on Refresh.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use chrono::{Days, Local, NaiveDate};
use eframe::egui::{
    self, Button, Checkbox, ComboBox, Grid, Label, RichText, ScrollArea, TextEdit, Ui, WidgetInfo,
};
use vc_api::process_data::{RunEnd, RunFilter, RunSummary, Verdict};
use vc_gateway::runs::Runs;
use vc_gateway::{Gateway, Session};
use vc_theme::Theme;

use crate::chart::{ChartData, ResultLine, differences};
use crate::chart_view::{ChartRun, ChartView};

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
    /// The selected runs read for the chart, by id: how each had ended
    /// when read, and what was read.
    charted: HashMap<String, Charted>,
    /// The runs being read, by id.
    chart_loading: HashMap<String, ChartLoading>,
    /// The runs Export was clicked for, for the application to ask where
    /// they go.
    pub export_asked: Option<Vec<String>>,
    /// The last export's outcome: what was written, or why not.
    pub exported: Option<Result<String, String>>,
    /// The folder last exported to, where the dialog opens next.
    pub export_folder: Option<PathBuf>,
}

/// A run being read for the chart: how it had ended, and where what is
/// read arrives.
type ChartLoading = (RunEnd, Receiver<Result<ChartData, String>>);

/// A run read for the chart.
struct Charted {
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
            charted: HashMap::new(),
            chart_loading: HashMap::new(),
            export_asked: None,
            exported: None,
            export_folder: None,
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

    #[cfg(test)]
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

    /// Show `run` from elsewhere (the Results subtab): the dates widened
    /// to take it, and it selected.
    pub fn open(&mut self, run: &RunSummary) {
        let date = run.date().to_owned();
        if self.dates().is_ok_and(|(from, _)| date < from) {
            self.from = date.clone();
        }
        if self.dates().is_ok_and(|(_, to)| date > to) {
            self.to = date;
        }
        let _ = self.select(run);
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

    /// The data of the first selected run, once read.
    #[cfg(test)]
    pub fn chart_data(&self) -> Option<&ChartData> {
        let first = self.selected.first()?;
        match self.charted.get(&first.id) {
            Some(Charted { data: Ok(d), .. }) => Some(d),
            _ => None,
        }
    }

    /// The selected runs read, to draw, in the order selected.
    pub fn chart_runs(&self) -> Vec<ChartRun> {
        self.selected
            .iter()
            .enumerate()
            .filter_map(|(number, run)| match self.charted.get(&run.id) {
                Some(Charted { data: Ok(d), .. }) => Some(ChartRun {
                    id: run.id.clone(),
                    number,
                    data: d.clone(),
                }),
                _ => None,
            })
            .collect()
    }

    /// Read each selected run that is not read, has ended since, or all
    /// of them `again`; forget the runs no longer selected.
    fn chart_if_due(&mut self, runs: &Runs, again: bool) {
        let selected: Vec<(String, RunEnd)> = self
            .selected
            .iter()
            .map(|r| (r.id.clone(), r.end))
            .collect();
        self.charted
            .retain(|id, _| selected.iter().any(|(s, _)| s == id));
        self.chart_loading
            .retain(|id, _| selected.iter().any(|(s, _)| s == id));
        for (id, end) in selected {
            let read = self.charted.get(&id).is_some_and(|c| c.end == end);
            let reading = self.chart_loading.get(&id).is_some_and(|(e, _)| *e == end);
            if (read || reading) && !again {
                continue;
            }
            let (tx, rx) = mpsc::channel();
            let run = id.clone();
            let runs = runs.clone();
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
                self.chart_loading.insert(id, (end, rx));
            }
        }
    }

    fn poll_chart(&mut self) {
        let mut done = Vec::new();
        for (id, (end, rx)) in &self.chart_loading {
            let data = match rx.try_recv() {
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => Err("the read failed".into()),
                Ok(data) => data.map(Arc::new),
            };
            done.push((id.clone(), Charted { end: *end, data }));
        }
        for (id, charted) in done {
            self.chart_loading.remove(&id);
            self.charted.insert(id, charted);
        }
    }

    /// Draw the subtab.
    pub fn show(&mut self, ui: &mut Ui, gateway: &Gateway, session: &Session, theme: &Theme) {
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
            self.chart_if_due(&runs, refresh);
        }
        self.poll_chart();
        if self.loading.is_some() || !self.chart_loading.is_empty() {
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
        let runs = self.chart_runs();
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
                        if !runs.is_empty() {
                            ui.separator();
                            self.view.tray(ui, &runs, theme);
                        }
                        ui.separator();
                        let allowed = gateway.check_export(session).map_err(|d| d.to_string());
                        self.export(ui, allowed, theme);
                    });
            });
        // A margin from the run list's edge, for the Y axes' labels.
        let margin = egui::Margin {
            left: theme.space.m as i8,
            ..egui::Margin::ZERO
        };
        egui::Frame::NONE
            .inner_margin(margin)
            .show(ui, |ui| self.central(ui, theme));
    }

    /// Between the list and the tray: what is drawn, how it was read, the
    /// chart, and with several runs the values that differ.
    fn central(&mut self, ui: &mut Ui, theme: &Theme) {
        // Made again: the tray may have cleared a run.
        let runs = &self.chart_runs();
        // The tray may have cleared the selection.
        let Some(first) = self.selected.first().cloned() else {
            ui.label("Select runs in the list to chart them.");
            return;
        };
        if self.selected.len() > 1 {
            ui.label(RichText::new(format!("{} runs", self.selected.len())).strong());
            self.differences(ui, runs, theme);
        } else {
            ui.label(RichText::new(run_label(&first)).strong());
        }
        let reading = self.chart_loading.len();
        if reading > 0 {
            ui.label(if reading == 1 {
                "Reading a run…".to_owned()
            } else {
                format!("Reading {reading} runs…")
            });
        }
        for run in &self.selected {
            if let Some(Charted { data: Err(e), .. }) = self.charted.get(&run.id) {
                ui.colored_label(
                    theme.color.error.text,
                    format!("Cannot read {}: {e}", run_label(run)),
                );
            }
        }
        let missing = runs.iter().any(|r| {
            !self.view.hidden_runs.contains(&r.id)
                && (r.data.gaps > 0 || self.selected.get(r.number).is_some_and(|s| s.lost_rows > 0))
        });
        if missing {
            ui.colored_label(
                theme.color.warning.text,
                "Rows are missing where a line breaks.",
            );
        }
        if let [run] = runs.as_slice()
            && self.selected.len() == 1
            && !run.data.results.is_empty()
        {
            results_table(ui, &run.data.results, theme);
        }
        if !runs.is_empty() {
            self.view.chart(ui, runs, theme);
        }
    }

    /// The tray's Export: each selected run as a CSV and a JSON file into
    /// a folder the application asks for (D140).
    fn export(&mut self, ui: &mut Ui, allowed: Result<(), String>, theme: &Theme) {
        ui.label(RichText::new("Export").strong());
        ui.weak("Each run as a CSV of its rows and a JSON file of its header and end.");
        let n = self.selected.len();
        let text = if n == 1 {
            "Export the run…".to_owned()
        } else {
            format!("Export {n} runs…")
        };
        let mut button = ui.add_enabled(allowed.is_ok(), Button::new(text));
        if let Err(why) = &allowed {
            button = button.on_disabled_hover_text(why);
            ui.weak(why);
        }
        if button.clicked() {
            self.export_asked = Some(self.selected.iter().map(|r| r.id.clone()).collect());
        }
        match &self.exported {
            Some(Ok(done)) => {
                ui.label(done);
            }
            Some(Err(why)) => {
                ui.colored_label(theme.color.error.text, why);
            }
            None => {}
        }
    }

    /// Under the chart, with several runs: each recipe value and setting
    /// not the same in all of them, a column per run (D140, Goal 13); or
    /// that they are the same.
    fn differences(&self, ui: &mut Ui, runs: &[ChartRun], theme: &Theme) {
        if runs.len() < self.selected.len() {
            return;
        }
        let values: Vec<_> = runs
            .iter()
            .map(|r| (r.data.recipe.as_ref(), r.data.settings.as_slice()))
            .collect();
        let rows = differences(&values);
        let colors = theme.color.chart.series();
        let (least, most) = bottom_range(ui, theme);
        egui::Panel::bottom("process data differences")
            .resizable(true)
            .default_size(theme.size.chart_pane.clamp(least, most))
            .size_range(least..=most)
            .show(ui, |ui| {
                ui.label(RichText::new("Values that differ").strong());
                if rows.is_empty() {
                    ui.label("The runs' recipes and settings are the same throughout.");
                    return;
                }
                ScrollArea::both()
                    .auto_shrink(false)
                    .id_salt("process data differences")
                    .show(ui, |ui| {
                        Grid::new("process data differences")
                            .striped(true)
                            .num_columns(2 + runs.len())
                            .spacing([theme.space.m, theme.space.s])
                            .show(ui, |ui| {
                                ui.label(RichText::new("Where").strong());
                                ui.label(RichText::new("Value").strong());
                                for run in runs {
                                    ui.horizontal(|ui| {
                                        swatch(ui, colors[run.number % colors.len()], theme);
                                        ui.label(
                                            RichText::new(format!("Run {}", run.number + 1))
                                                .strong(),
                                        );
                                    });
                                }
                                ui.end_row();
                                for row in &rows {
                                    ui.label(&row.place);
                                    ui.label(&row.param);
                                    for v in &row.values {
                                        ui.label(v);
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            });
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
            ui.add(Checkbox::new(&mut self.filter.out_of_limit, "Out of limit"));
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
            "", "Started", "Behavior", "Recipe", "Duration", "Ended", "Retries", "Results",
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
                        results_cell(ui, run, theme);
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
        let several = self.selected.len() > 1;
        let colors = theme.color.chart.series();
        let mut show = Vec::new();
        for (number, run) in self.selected.iter().enumerate() {
            ui.horizontal(|ui| {
                let label = format!("Clear {}", run_label(run));
                let button = ui.add(Button::new("Clear"));
                button.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
                if button.clicked() {
                    clear = Some(run.id.clone());
                }
                ui.vertical(|ui| {
                    // A run left hidden keeps its box, to show it again.
                    if several || self.view.hidden_runs.contains(&run.id) {
                        // Its colour, and a box to hide it without
                        // unselecting it.
                        ui.horizontal(|ui| {
                            swatch(ui, colors[number % colors.len()], theme);
                            let mut on = !self.view.hidden_runs.contains(&run.id);
                            let name = format!("Show {}", run_label(run));
                            let response =
                                ui.add(Checkbox::new(&mut on, format!("Run {}", number + 1)));
                            response.widget_info(|| {
                                WidgetInfo::selected(egui::Role::CheckBox, true, on, &name)
                            });
                            if response.changed() {
                                show.push((run.id.clone(), on));
                            }
                        });
                    }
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

        for (id, on) in show {
            if on {
                self.view.hidden_runs.remove(&id);
            } else {
                self.view.hidden_runs.insert(id);
            }
        }
        if let Some(id) = clear {
            self.unselect(&id);
        }
    }
}

/// A run's results in the list (D148): how many, and a mark when one is
/// out of limit or has no value, which its hover names.
fn results_cell(ui: &mut Ui, run: &RunSummary, theme: &Theme) {
    let n = run.results.len();
    if n == 0 {
        ui.label("");
        return;
    }
    let (mark, verdict) = if run.out_of_limit() {
        (" · out of limit", Some(Verdict::OutOfLimit))
    } else if run.without_value() {
        (" · no value", None)
    } else {
        ui.label(n.to_string());
        return;
    };
    let which: Vec<String> = run
        .results
        .iter()
        .filter(|r| match verdict {
            Some(v) => r.verdict == Some(v),
            None => r.value.is_none(),
        })
        .map(|r| match r.step {
            Some(s) => format!("{}, step {}", r.name, u16::from(s) + 1),
            None => r.name.clone(),
        })
        .collect();
    ui.colored_label(theme.color.warning.text, format!("{n}{mark}"))
        .on_hover_text(which.join("\n"));
}

/// Under the chart, with one run (D148): each result by step, its value,
/// expected value, error, limit, and verdict or why it has none, and on a
/// line under it what went into it.
fn results_table(ui: &mut Ui, results: &[ResultLine], theme: &Theme) {
    let (least, most) = bottom_range(ui, theme);
    egui::Panel::bottom("process data results")
        .resizable(true)
        .default_size(theme.size.chart_pane.clamp(least, most))
        .size_range(least..=most)
        .show(ui, |ui| {
            ui.label(RichText::new("Results").strong());
            ScrollArea::both()
                .auto_shrink(false)
                .id_salt("process data results")
                .show(ui, |ui| {
                    Grid::new("process data results")
                        .num_columns(7)
                        .spacing([theme.space.m, theme.space.xs])
                        .show(ui, |ui| {
                            for title in [
                                "Result", "Step", "Value", "Expected", "Error", "Limit", "Verdict",
                            ] {
                                ui.label(RichText::new(title).strong());
                            }
                            ui.end_row();
                            for r in results {
                                ui.label(&r.label);
                                ui.label(&r.step);
                                ui.label(&r.value);
                                ui.label(&r.expected);
                                ui.label(&r.error);
                                ui.label(&r.limit);
                                match (r.verdict, &r.reason) {
                                    (Some(Verdict::OutOfLimit), _) => {
                                        ui.colored_label(
                                            theme.color.warning.text,
                                            Verdict::OutOfLimit.label(),
                                        );
                                    }
                                    (Some(v), _) => {
                                        ui.label(v.label());
                                    }
                                    (None, reason) => {
                                        let why = reason.as_deref().unwrap_or("unknown");
                                        ui.colored_label(
                                            theme.color.warning.text,
                                            format!("No value: {why}"),
                                        );
                                    }
                                }
                                ui.end_row();
                                if !r.inputs.is_empty() {
                                    second_line(ui, &r.inputs, theme);
                                    ui.end_row();
                                }
                            }
                        });
                });
        });
}

/// A line of weak text that starts in this cell and runs across the
/// row, without widening the column it starts in.
fn second_line(ui: &mut Ui, text: &str, theme: &Theme) {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let height = ui.fonts_mut(|f| f.row_height(&font));
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::new(0.0, height), egui::Sense::hover());
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        text,
        font,
        theme.color.text.secondary,
    );
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, text));
}

/// How tall a table under a chart may be: from a few rows to what leaves
/// the chart its least height, `size.chart_pane`, and its time axis.
pub fn bottom_range(ui: &Ui, theme: &Theme) -> (f32, f32) {
    let least = theme.size.chart_pane * 0.5;
    let most = ui.available_height() - theme.size.chart_pane - theme.space.l;
    (least, most.max(least))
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

/// A run's or an entry's colour, as a short bar.
fn swatch(ui: &mut Ui, color: egui::Color32, theme: &Theme) {
    let (rect, _) = ui.allocate_exact_size(
        egui::Vec2::new(theme.size.icon, theme.size.chart_line * 2.0),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(rect, theme.radius.none, color);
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
            results: Vec::new(),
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
