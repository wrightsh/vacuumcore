//! The Results subtab of Datalog (Goal 13, D149): one result of one
//! behavior drawn against the date, from the runs' indexes, with its
//! limits as they were recorded, and a table of the runs under it.
//!
//! The runs are read through the gateway's [`Runs`] on a worker thread,
//! for the system, the behavior, and the dates chosen; read again when a
//! choice changes and every few seconds while the subtab shows. Nothing
//! here reads a run's rows.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use chrono::{DateTime, Days, Local, NaiveDate};
use eframe::egui::{self, Button, Checkbox, ComboBox, Grid, RichText, ScrollArea, TextEdit, Ui};
use egui_plot::{HoverPosition, Line, LineStyle, MarkerShape, Plot, PlotPoint, PlotPoints, Points};
use vc_api::process_data::{RunFilter, RunSummary, Verdict};
use vc_gateway::runs::Runs;
use vc_gateway::{Gateway, Session};
use vc_theme::Theme;

use crate::chart::figures;
use crate::process_data::short_time;
use crate::trend::{Point, Show, Trend, trend};

/// The date range at first: the last 90 days, today included.
const FIRST_DAYS: u64 = 90;

/// How often the runs are read again while the subtab shows.
const LIST_EVERY_S: f64 = 5.0;

/// What a read is for: the system, the behavior, and the dates.
type Key = (String, String, String, String);

/// The subtab's state. Kept while the application runs; not saved.
pub struct ResultsTab {
    pub system: Option<String>,
    pub behavior: Option<String>,
    pub result: Option<String>,
    pub show: Show,
    pub from: String,
    pub to: String,
    /// The runs read for `listed`, newest first.
    runs: Vec<RunSummary>,
    listed: Option<Key>,
    listed_at: Option<f64>,
    loading: Option<(Key, Receiver<Vec<RunSummary>>)>,
    /// The series not drawn, by name.
    pub hidden: HashSet<String>,
    /// The point chosen on the chart or in the table: its run and step.
    pub selected: Option<(String, Option<u8>)>,
    /// "Open run" was clicked: the run, for Datalog to show in Process
    /// data.
    pub open_run: Option<RunSummary>,
    /// Export was clicked: the file's name and its text, for the
    /// application to ask where it goes.
    pub export_asked: Option<(String, String)>,
    /// The last export's outcome.
    pub exported: Option<Result<String, String>>,
    pub export_folder: Option<PathBuf>,
}

impl Default for ResultsTab {
    fn default() -> Self {
        Self::for_today(Local::now().date_naive())
    }
}

/// A behavior with results, for the choices: its system, name, title,
/// and its results as (name, title).
struct Checked {
    system: String,
    name: String,
    title: String,
    results: Vec<(String, String)>,
}

fn checked(gateway: &Gateway) -> Vec<Checked> {
    let Some(library) = gateway.library() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for owner in &library.behaviors().owners {
        for b in &owner.behaviors {
            if b.results.is_empty() {
                continue;
            }
            out.push(Checked {
                system: owner.name.clone(),
                name: b.name.clone(),
                title: b.title.clone().unwrap_or_else(|| b.name.clone()),
                results: b
                    .results
                    .iter()
                    .map(|r| (r.name.clone(), r.label().to_owned()))
                    .collect(),
            });
        }
    }
    out
}

/// `day`, days since 1970, as `12-14` on the axis.
fn date_text(day: f64) -> String {
    let ms = (day * 86_400_000.0).round() as i64;
    DateTime::from_timestamp_millis(ms)
        .map(|t| t.with_timezone(&Local).format("%m-%d").to_string())
        .unwrap_or_default()
}

impl ResultsTab {
    /// The subtab as it opens on `today`: the last 90 days.
    pub fn for_today(today: NaiveDate) -> Self {
        let first = today
            .checked_sub_days(Days::new(FIRST_DAYS - 1))
            .unwrap_or(today);
        Self {
            system: None,
            behavior: None,
            result: None,
            show: Show::Value,
            from: first.to_string(),
            to: today.to_string(),
            runs: Vec::new(),
            listed: None,
            listed_at: None,
            loading: None,
            hidden: HashSet::new(),
            selected: None,
            open_run: None,
            export_asked: None,
            exported: None,
            export_folder: None,
        }
    }

    /// The dates typed, or why they cannot be used.
    fn dates(&self) -> Result<(String, String), String> {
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

    /// The chosen result over the runs read.
    pub fn trend(&self) -> Trend {
        match &self.result {
            Some(name) => trend(&self.runs, name),
            None => Trend::default(),
        }
    }

    fn poll(&mut self) {
        let Some((key, rx)) = self.loading.take() else {
            return;
        };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => self.loading = Some((key, rx)),
            Err(TryRecvError::Disconnected) => {}
            Ok(runs) => {
                self.runs = runs;
                self.listed = Some(key);
            }
        }
    }

    fn list_if_due(&mut self, runs: Runs, now: f64) {
        let (Some(system), Some(behavior), Ok((from, to))) =
            (self.system.clone(), self.behavior.clone(), self.dates())
        else {
            return;
        };
        let key = (system, behavior, from, to);
        let due = self.listed.as_ref() != Some(&key)
            || self.listed_at.is_none_or(|t| now - t >= LIST_EVERY_S);
        if !due || self.loading.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        if self.listed.as_ref() != Some(&key) {
            self.runs.clear();
        }
        self.listed_at = Some(now);
        let filter = RunFilter {
            system: Some(key.0.clone()),
            behavior: Some(key.1.clone()),
            from: Some(key.2.clone()),
            to: Some(key.3.clone()),
            ..RunFilter::default()
        };
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("vc-results".into())
            .spawn(move || {
                let _ = tx.send(runs.list(&filter));
            });
        if spawned.is_ok() {
            self.loading = Some((key, rx));
        }
    }

    /// Whether the runs for the choices are still being read.
    pub fn loading(&self) -> bool {
        self.loading.is_some() && self.listed.is_none()
    }

    /// Draw the subtab.
    pub fn show(&mut self, ui: &mut Ui, gateway: &Gateway, session: &Session, theme: &Theme) {
        self.poll();
        let Some(runs) = gateway.runs() else {
            ui.label("Process data is not recorded by this application.");
            return;
        };
        let checks = checked(gateway);
        if checks.is_empty() {
            ui.label("No behavior has results.");
            return;
        }
        self.choices(ui, &checks, theme);
        let now = ui.input(|i| i.time);
        self.list_if_due(runs, now);
        if self.loading.is_some() {
            ui.ctx().request_repaint();
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(LIST_EVERY_S));
        }
        let trend = self.trend();
        if !trend.has_expected {
            self.show = Show::Value;
        }
        ui.add_space(theme.space.s);
        if self.loading() {
            ui.label("Loading…");
            return;
        }
        if trend.points.is_empty() {
            ui.label("No run in these dates has this result.");
            return;
        }
        self.series_boxes(ui, &trend, theme);
        let allowed = gateway.check_export(session).map_err(|d| d.to_string());
        self.actions(ui, &trend, allowed, theme);
        // The table may be dragged up only so far: the chart keeps its
        // least height, with its dates, above the table's edge.
        let (least, most) = crate::process_data::bottom_range(ui, theme);
        egui::Panel::bottom("results table")
            .resizable(true)
            .default_size((theme.size.chart_pane * 1.5).clamp(least, most))
            .size_range(least..=most)
            .show(ui, |ui| self.table(ui, &trend, theme));
        self.chart(ui, &trend, theme);
    }

    /// System, behavior, result, what to show, and the dates.
    fn choices(&mut self, ui: &mut Ui, checks: &[Checked], theme: &Theme) {
        let mut systems: Vec<String> = checks.iter().map(|c| c.system.clone()).collect();
        systems.dedup();
        if self.system.as_ref().is_none_or(|s| !systems.contains(s)) {
            self.system = systems.first().cloned();
        }
        let behaviors: Vec<&Checked> = checks
            .iter()
            .filter(|c| Some(&c.system) == self.system.as_ref())
            .collect();
        if self
            .behavior
            .as_ref()
            .is_none_or(|b| !behaviors.iter().any(|c| &c.name == b))
        {
            self.behavior = behaviors.first().map(|c| c.name.clone());
        }
        let behavior = behaviors
            .iter()
            .find(|c| Some(&c.name) == self.behavior.as_ref());
        let results = behavior.map(|c| c.results.clone()).unwrap_or_default();
        if self
            .result
            .as_ref()
            .is_none_or(|r| !results.iter().any(|(n, _)| n == r))
        {
            self.result = results.first().map(|(n, _)| n.clone());
            self.selected = None;
        }
        let has_expected = self.trend().has_expected;
        ui.horizontal_wrapped(|ui| {
            ui.label("System");
            let shown = self.system.clone().unwrap_or_default();
            ComboBox::from_id_salt("results system")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for s in &systems {
                        ui.selectable_value(&mut self.system, Some(s.clone()), s);
                    }
                });
            ui.label("Behavior");
            let title = behavior.map(|c| c.title.clone()).unwrap_or_default();
            ComboBox::from_id_salt("results behavior")
                .selected_text(title)
                .show_ui(ui, |ui| {
                    for c in &behaviors {
                        ui.selectable_value(&mut self.behavior, Some(c.name.clone()), &c.title);
                    }
                });
            ui.label("Result");
            let title = results
                .iter()
                .find(|(n, _)| Some(n) == self.result.as_ref())
                .map(|(_, t)| t.clone())
                .unwrap_or_default();
            ComboBox::from_id_salt("results result")
                .selected_text(title)
                .show_ui(ui, |ui| {
                    for (name, title) in &results {
                        ui.selectable_value(&mut self.result, Some(name.clone()), title);
                    }
                });
            ui.label("Show");
            ComboBox::from_id_salt("results show")
                .selected_text(match self.show {
                    Show::Value => "Value",
                    Show::Error => "Error, %",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.show, Show::Value, "Value");
                    if has_expected {
                        ui.selectable_value(&mut self.show, Show::Error, "Error, %");
                    }
                });
            for (label, text) in [("From", &mut self.from), ("To", &mut self.to)] {
                let l = ui.label(label);
                ui.add(TextEdit::singleline(text).desired_width(theme.size.tray_width * 0.35))
                    .labelled_by(l.id);
            }
        });
        if let Err(e) = self.dates() {
            ui.colored_label(theme.color.error.text, e);
        }
    }

    /// A box per series, in its colour, to hide it.
    fn series_boxes(&mut self, ui: &mut Ui, trend: &Trend, theme: &Theme) {
        if trend.series.len() < 2 {
            return;
        }
        let colors = theme.color.chart.series();
        ui.horizontal_wrapped(|ui| {
            ui.label("Series");
            for (n, name) in trend.series.iter().enumerate() {
                let (rect, _) = ui.allocate_exact_size(
                    egui::Vec2::new(theme.size.icon, theme.size.chart_line * 2.0),
                    egui::Sense::hover(),
                );
                ui.painter()
                    .rect_filled(rect, theme.radius.none, colors[n % colors.len()]);
                let mut on = !self.hidden.contains(name);
                if ui.add(Checkbox::new(&mut on, name)).changed() {
                    if on {
                        self.hidden.remove(name);
                    } else {
                        self.hidden.insert(name.clone());
                    }
                }
            }
        });
    }

    fn shown(&self, trend: &Trend) -> Vec<bool> {
        trend
            .series
            .iter()
            .map(|s| !self.hidden.contains(s))
            .collect()
    }

    /// Open run, and Export.
    fn actions(&mut self, ui: &mut Ui, trend: &Trend, allowed: Result<(), String>, theme: &Theme) {
        ui.horizontal_wrapped(|ui| {
            let run = self
                .selected
                .as_ref()
                .and_then(|(id, _)| self.runs.iter().find(|r| &r.id == id));
            if ui
                .add_enabled(run.is_some(), Button::new("Open run"))
                .on_disabled_hover_text("Select a point or a row first.")
                .clicked()
            {
                self.open_run = run.cloned();
            }
            let mut export = ui.add_enabled(allowed.is_ok(), Button::new("Export table…"));
            if let Err(why) = &allowed {
                export = export.on_disabled_hover_text(why);
            }
            if export.clicked() {
                let name = format!(
                    "{}-{}-{}-{}-to-{}.csv",
                    self.system.as_deref().unwrap_or_default(),
                    self.behavior.as_deref().unwrap_or_default(),
                    self.result.as_deref().unwrap_or_default(),
                    self.from.trim(),
                    self.to.trim()
                );
                let text = crate::trend::csv(trend, &step_text);
                self.export_asked = Some((name, text));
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
        });
    }

    fn chart(&mut self, ui: &mut Ui, trend: &Trend, theme: &Theme) {
        let shown = self.shown(trend);
        let show = self.show;
        let colors = theme.color.chart.series();
        let unit = match show {
            Show::Value => trend.unit.clone(),
            Show::Error => "error, %".to_owned(),
        };
        let limits = trend.limits(&shown, show);
        let bottom = trend.floor(&shown, show, &limits);
        let visible: Vec<&Point> = trend.points.iter().filter(|p| shown[p.series]).collect();
        let selected = self.selected.clone();
        let mut clicked: Option<(String, Option<u8>)> = None;
        let label = format!("Chart of {unit} by date");
        let response = Plot::new("results chart")
            .id(chart_id())
            .height(ui.available_height())
            .y_axis_label(unit)
            .x_axis_label("date the run started")
            .x_axis_formatter(|mark, _| date_text(mark.value))
            .label_formatter(|at| match at {
                HoverPosition::NearDataPoint {
                    plot_name,
                    position,
                    ..
                } if !plot_name.is_empty() && !plot_name.starts_with("Limit") => Some(format!(
                    "{plot_name}\n{}\n{}",
                    date_text(position.x),
                    figures(position.y)
                )),
                _ => None,
            })
            .allow_scroll(false)
            .y_axis_min_width(theme.size.chart_axis)
            .grid_color(theme.color.border.default)
            .show(ui, |p| {
                for staircase in &limits {
                    for part in staircase {
                        p.line(
                            Line::new("Limit", PlotPoints::from(part.clone()))
                                .color(theme.color.chart.limit)
                                .width(theme.size.chart_line)
                                .style(LineStyle::dashed_loose()),
                        );
                    }
                }
                for (s, name) in trend.series.iter().enumerate() {
                    if !shown[s] {
                        continue;
                    }
                    let (out, fine): (Vec<&&Point>, Vec<&&Point>) = visible
                        .iter()
                        .filter(|q| q.series == s && q.y(show).is_some())
                        .partition(|q| q.out_of_limit());
                    let xy = |v: &[&&Point]| -> Vec<[f64; 2]> {
                        v.iter().filter_map(|q| Some([q.day, q.y(show)?])).collect()
                    };
                    p.points(
                        Points::new(name.clone(), PlotPoints::from(xy(&fine)))
                            .color(colors[s % colors.len()])
                            .shape(MarkerShape::Circle)
                            .filled(true)
                            .radius(theme.size.chart_line * 2.5),
                    );
                    if !out.is_empty() {
                        p.points(
                            Points::new(
                                format!("{name}, out of limit"),
                                PlotPoints::from(xy(&out)),
                            )
                            .color(theme.color.chart.out_of_limit)
                            .shape(MarkerShape::Diamond)
                            .filled(true)
                            .radius(theme.size.chart_line * 3.0),
                        );
                    }
                }
                // A run with no value: a mark below the data.
                let none: Vec<[f64; 2]> = visible
                    .iter()
                    .filter(|q| q.y(show).is_none())
                    .map(|q| [q.day, bottom])
                    .collect();
                if !none.is_empty() {
                    p.points(
                        Points::new("No value", PlotPoints::from(none))
                            .color(theme.color.warning.text)
                            .shape(MarkerShape::Cross)
                            .radius(theme.size.chart_line * 3.0),
                    );
                }
                // The point chosen, ringed.
                if let Some(q) = visible
                    .iter()
                    .find(|q| selected == Some((q.run.clone(), q.step)))
                {
                    let y = q.y(show).unwrap_or(bottom);
                    p.points(
                        Points::new("", PlotPoints::from(vec![[q.day, y]]))
                            .color(theme.color.text.primary)
                            .shape(MarkerShape::Circle)
                            .filled(false)
                            .radius(theme.size.chart_line * 5.0),
                    );
                }
                // A click chooses the nearest point.
                if p.response().clicked()
                    && let Some(at) = p.response().interact_pointer_pos()
                {
                    let nearest = visible.iter().min_by(|a, b| {
                        let d = |q: &Point| {
                            let y = q.y(show).unwrap_or(bottom);
                            p.screen_from_plot(PlotPoint::new(q.day, y)).distance(at)
                        };
                        d(a).total_cmp(&d(b))
                    });
                    clicked = nearest.map(|q| (q.run.clone(), q.step));
                }
            })
            .response;
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &label));
        if clicked.is_some() {
            self.selected = clicked;
        }
    }

    /// A row per point, newest first; a row's date chooses it.
    fn table(&mut self, ui: &mut Ui, trend: &Trend, theme: &Theme) {
        let shown = self.shown(trend);
        let mut chosen = None;
        ScrollArea::both()
            .auto_shrink(false)
            .id_salt("results table")
            .show(ui, |ui| {
                Grid::new("results table")
                    .striped(true)
                    .num_columns(8)
                    .spacing([theme.space.m, theme.space.s])
                    .show(ui, |ui| {
                        for title in [
                            "Date", "Recipe", "Step", "Series", "Value", "Expected", "Error",
                            "Verdict",
                        ] {
                            ui.label(RichText::new(title).strong());
                        }
                        ui.end_row();
                        for p in trend.points.iter().rev().filter(|p| shown[p.series]) {
                            let key = (p.run.clone(), p.step);
                            let on = self.selected.as_ref() == Some(&key);
                            let date = short_time(&p.started);
                            if ui.selectable_label(on, &date).clicked() {
                                chosen = Some(key);
                            }
                            let r = &p.result;
                            ui.label(p.recipe.clone().unwrap_or_else(|| "—".into()));
                            ui.label(step_text(p));
                            ui.label(&trend.series[p.series]);
                            let with = |v: Option<f64>| {
                                v.map_or_else(
                                    || "—".into(),
                                    |v| format!("{} {}", figures(v), r.unit),
                                )
                            };
                            ui.label(with(r.value));
                            ui.label(with(r.expected));
                            ui.label(r.error_pct.map_or_else(
                                || "—".into(),
                                |e| {
                                    let sign = if e > 0.0 { "+" } else { "" };
                                    format!("{sign}{} %", figures(e))
                                },
                            ));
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
                        }
                    });
            });
        if chosen.is_some() {
            self.selected = chosen;
        }
    }
}

/// The chart's id, for its memory.
pub fn chart_id() -> egui::Id {
    egui::Id::unique("results chart")
}

/// A point's step as the table says it: `Step 2`, or empty for a result
/// of the run.
fn step_text(p: &Point) -> String {
    p.step
        .map_or(String::new(), |s| format!("Step {}", u16::from(s) + 1))
}
