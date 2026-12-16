//! The process data chart on screen (Goal 12, D138, D139), drawn with
//! `egui_plot`: a pane per unit, stacked on one X axis; step edges with
//! their names; the time Held shaded and each retry marked; setpoints
//! dashed and readbacks solid; and the tray beside it, with a box per
//! entry, the value of each line under the pointer, and the axes.
//!
//! What is shown and how the axes are set is kept while the application
//! runs, and is not saved.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use eframe::egui::{
    self, Checkbox, PointerButton, RichText, ScrollArea, TextEdit, Ui, Vec2, WidgetInfo,
};
use egui_plot::{GridInput, GridMark, Line, LineStyle, Plot, PlotPoints, Span, VLine};
use vc_theme::Theme;

use crate::chart::{ChartData, LineUp, Series, decimate, lined_up, x_of};

/// How much one point of scrolling zooms the time axis.
const SCROLL_ZOOM: f32 = 0.002;

/// An axis set by hand, or automatic.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AxisSetting {
    pub auto: bool,
    /// As typed.
    pub min: String,
    pub max: String,
}

impl AxisSetting {
    fn automatic() -> Self {
        Self {
            auto: true,
            ..Self::default()
        }
    }

    /// The range typed, if the axis is set by hand and both ends parse
    /// with the minimum below the maximum.
    pub fn range(&self) -> Option<(f64, f64)> {
        if self.auto {
            return None;
        }
        let (min, max) = (
            self.min.trim().parse::<f64>().ok()?,
            self.max.trim().parse::<f64>().ok()?,
        );
        (min.is_finite() && max.is_finite() && min < max).then_some((min, max))
    }
}

/// One pane's Y axis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneSetting {
    pub y: AxisSetting,
    /// Logarithmic, for a pressure across decades.
    pub log: bool,
}

impl PaneSetting {
    /// A pressure starts logarithmic; anything else linear.
    fn for_unit(unit: Option<&str>) -> Self {
        let log = unit.is_some_and(|u| u.ends_with("Torr") || u.ends_with("bar") || u == "Pa");
        Self {
            y: AxisSetting::automatic(),
            log,
        }
    }
}

/// How runs are lined up on the X axis (D138).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineUpBy {
    /// Each part of the runs at the same X: the default.
    #[default]
    Step,
    /// Seconds since each run started.
    Time,
}

/// How the lines of several runs are coloured (D138). With one run drawn,
/// a colour per entry whatever this says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColourBy {
    #[default]
    Run,
    Entry,
}

/// A selected run, read, to draw.
#[derive(Clone, Debug)]
pub struct ChartRun {
    pub id: String,
    /// Its place among the selected runs, from 0: its colour, and the
    /// number it goes by in the tray.
    pub number: usize,
    pub data: Arc<ChartData>,
}

/// An entry of the runs drawn: what its lines have in common.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub title: String,
    pub unit: Option<String>,
    pub device: String,
    pub setpoint: bool,
    /// Its place among the entries, from 0: its colour by entry.
    pub index: usize,
    /// For each run drawn, which of its series it is, if the run has it.
    pub series: Vec<Option<usize>>,
}

/// The runs drawn, lined up: made again only when the runs or the line-up
/// change, as lining up a long run touches every point.
#[derive(Clone, Debug, PartialEq)]
struct Prepared {
    /// The runs drawn, and which read of each (a run read again is a new
    /// allocation).
    key: Vec<(String, usize)>,
    by: LineUpBy,
    line_up: Option<LineUp>,
    /// Each run's lines on the X axis.
    lines: Vec<Vec<Series>>,
    /// The first and the last time of those lines: what the time axis
    /// shows when it is automatic. `egui_plot` fits an automatic axis to
    /// the points it is given, and those are only the ones in view.
    extent: Option<(f64, f64)>,
    entries: Vec<Entry>,
}

impl Prepared {
    fn new(runs: &[&ChartRun], by: LineUpBy) -> Self {
        let line_up =
            (by == LineUpBy::Step).then(|| LineUp::by_step(runs.iter().map(|r| &*r.data)));
        let lines: Vec<Vec<Series>> = runs
            .iter()
            .map(|r| lined_up(&r.data, line_up.as_ref()))
            .collect();
        let extent = lines
            .iter()
            .flatten()
            .flat_map(|s| &s.segments)
            .filter_map(|seg| Some((seg.first()?[0], seg.last()?[0])))
            .reduce(|(a, b), (first, last)| (a.min(first), b.max(last)));
        let mut entries: Vec<Entry> = Vec::new();
        for (r, run) in runs.iter().enumerate() {
            for (k, s) in run.data.series.iter().enumerate() {
                let i = match entries.iter().position(|e| e.name == s.name) {
                    Some(i) => i,
                    None => {
                        entries.push(Entry {
                            name: s.name.clone(),
                            title: s.title.clone(),
                            unit: s.unit.clone(),
                            device: s.device.clone(),
                            setpoint: s.setpoint,
                            index: entries.len(),
                            series: vec![None; runs.len()],
                        });
                        entries.len() - 1
                    }
                };
                entries[i].series[r] = Some(k);
            }
        }
        Self {
            key: key(runs),
            by,
            line_up,
            lines,
            extent,
            entries,
        }
    }

    /// The units of the entries `shown`, in the order of their first entry:
    /// a pane each.
    fn units(&self, shown: impl Fn(&Entry) -> bool) -> Vec<Option<String>> {
        let mut out: Vec<Option<String>> = Vec::new();
        for e in self.entries.iter().filter(|e| shown(e)) {
            if !out.contains(&e.unit) {
                out.push(e.unit.clone());
            }
        }
        out
    }
}

/// A piece of line as last drawn: its points cut to the pixel columns of
/// the view it was cut for.
#[derive(Clone, Debug, PartialEq)]
struct Cut {
    log: bool,
    x0: f64,
    x1: f64,
    columns: usize,
    points: Vec<[f64; 2]>,
}

/// The pieces of line last drawn, by run, series, and segment of
/// [`Prepared::lines`]. The window is drawn again at display rate, and
/// cutting a line reads every row in view: an hour at 10 ms is cut once
/// for a view, not once a frame.
#[derive(Clone, Debug, Default, PartialEq)]
struct Cuts {
    kept: HashMap<(usize, usize, usize), Cut>,
    /// How many times a piece was cut: for the tests.
    made: usize,
}

impl Cuts {
    /// [`plotted`], cut again only when the view is not the one kept.
    fn points(
        &mut self,
        piece: (usize, usize, usize),
        segment: &[[f64; 2]],
        log: bool,
        x0: f64,
        x1: f64,
        columns: usize,
    ) -> &[[f64; 2]] {
        let same = |c: &Cut| c.log == log && c.x0 == x0 && c.x1 == x1 && c.columns == columns;
        if !self.kept.get(&piece).is_some_and(same) {
            self.made += 1;
            let cut = Cut {
                log,
                x0,
                x1,
                columns,
                points: plotted(segment, log, x0, x1, columns),
            };
            self.kept.insert(piece, cut);
        }
        self.kept.get(&piece).map_or(&[], |c| &c.points)
    }
}

fn key(runs: &[&ChartRun]) -> Vec<(String, usize)> {
    runs.iter()
        .map(|r| (r.id.clone(), Arc::as_ptr(&r.data) as usize))
        .collect()
}

/// What the chart shows and how its axes are set.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartView {
    /// Entries hidden, by name; every other entry is shown.
    pub hidden: HashSet<String>,
    /// Selected runs hidden, by id, without unselecting them.
    pub hidden_runs: HashSet<String>,
    pub line_up: LineUpBy,
    pub colour: ColourBy,
    pub x: AxisSetting,
    /// The steps' edges and names drawn.
    pub step_marks: bool,
    /// A drag pans time rather than zooming to a box: the command key
    /// was held as it began.
    panning: bool,
    /// By unit (`None` for values with no unit).
    pub panes: HashMap<Option<String>, PaneSetting>,
    /// Where the pointer is on the X axis.
    pub pointer: Option<f64>,
    /// The rows the labels above the chart took when last drawn, so the
    /// strip is as tall as they need.
    label_rows: usize,
    prepared: Option<Arc<Prepared>>,
    /// Of `prepared`'s lines; emptied when it is made again.
    cuts: Cuts,
}

impl Default for ChartView {
    fn default() -> Self {
        Self {
            hidden: HashSet::new(),
            hidden_runs: HashSet::new(),
            line_up: LineUpBy::default(),
            colour: ColourBy::default(),
            x: AxisSetting::automatic(),
            step_marks: true,
            panning: false,
            panes: HashMap::new(),
            pointer: None,
            label_rows: 1,
            prepared: None,
            cuts: Cuts::default(),
        }
    }
}

impl ChartView {
    pub fn shown(&self, entry: &Entry) -> bool {
        !self.hidden.contains(&entry.name)
    }

    pub fn pane(&mut self, unit: &Option<String>) -> &mut PaneSetting {
        self.panes
            .entry(unit.clone())
            .or_insert_with(|| PaneSetting::for_unit(unit.as_deref()))
    }

    /// The runs of `runs` drawn: those not hidden.
    fn drawn<'a>(&self, runs: &'a [ChartRun]) -> Vec<&'a ChartRun> {
        runs.iter()
            .filter(|r| !self.hidden_runs.contains(&r.id))
            .collect()
    }

    fn prepare(&mut self, drawn: &[&ChartRun]) -> Arc<Prepared> {
        match &self.prepared {
            Some(p) if p.by == self.line_up && p.key == key(drawn) => p.clone(),
            _ => {
                let p = Arc::new(Prepared::new(drawn, self.line_up));
                self.prepared = Some(p.clone());
                self.cuts.kept.clear();
                p
            }
        }
    }

    /// The line-up last drawn, if by step: for the tests.
    #[cfg(test)]
    pub fn line_up_drawn(&self) -> Option<&LineUp> {
        self.prepared.as_ref()?.line_up.as_ref()
    }

    /// The entries of the runs drawn, with their lines: for the tests.
    #[cfg(test)]
    pub fn entries(&mut self, runs: &[ChartRun]) -> Vec<Entry> {
        let drawn = self.drawn(runs);
        self.prepare(&drawn).entries.clone()
    }

    /// Draw the panes of `runs` in the space left in `ui`.
    pub fn chart(&mut self, ui: &mut Ui, runs: &[ChartRun], theme: &Theme) {
        let drawn = self.drawn(runs);
        if drawn.is_empty() {
            ui.label("No runs are shown: tick one in the tray.");
            self.pointer = None;
            return;
        }
        let prepared = self.prepare(&drawn);
        let units = prepared.units(|e| self.shown(e));
        if units.is_empty() {
            ui.label("No entries are shown: tick one in the tray.");
            self.pointer = None;
            return;
        }
        let colors = theme.color.chart.series();
        let one = (drawn.len() == 1).then(|| &*drawn[0].data);
        let by_entry = one.is_some() || self.colour == ColourBy::Entry;
        let line_up = prepared.line_up.as_ref();
        let gap = theme.space.s;
        // The steps' edges; with one run, the time Held and the retries.
        // A step starts, or the steps end; not where a repeating behavior
        // was between two steps for a row.
        let edges: Vec<f64> = match (line_up, one) {
            _ if !self.step_marks => Vec::new(),
            (Some(l), _) => edges(l.slots.iter().map(|s| (s.start, s.name.is_some()))),
            (None, Some(run)) => edges(run.parts.iter().map(|p| (p.start, p.step.is_some()))),
            (None, None) => Vec::new(),
        };
        let held: Vec<(f64, f64)> = one
            .map(|run| {
                run.held
                    .iter()
                    .map(|(a, b)| (x_of(run, line_up, *a), x_of(run, line_up, *b)))
                    .collect()
            })
            .unwrap_or_default();
        // With one run, each window a result reads (Goal 13).
        let windows: Vec<(f64, f64)> = one
            .map(|run| {
                run.windows
                    .iter()
                    .map(|(a, b, _)| (x_of(run, line_up, *a), x_of(run, line_up, *b)))
                    .collect()
            })
            .unwrap_or_default();
        let retries: Vec<f64> = one
            .map(|run| {
                run.retries
                    .iter()
                    .map(|(t, _)| x_of(run, line_up, *t))
                    .collect()
            })
            .unwrap_or_default();
        // Their names, in a strip above the panes where they crowd no line.
        let marks = marks(line_up, one, self.step_marks, theme);
        let row = ui.text_style_height(&egui::TextStyle::Body);
        let strip = (!marks.is_empty()).then(|| {
            let size = Vec2::new(
                ui.available_width(),
                row * self.label_rows as f32 + theme.space.xs,
            );
            ui.allocate_exact_size(size, egui::Sense::hover()).0
        });
        // The panes stay in the space left, less a gap so the edge of a
        // panel below can still be dragged; when they need more, as each
        // is at least `chart_pane` tall, they scroll rather than spill.
        let space = (ui.available_height() - gap).max(theme.size.chart_pane);
        let height = ((space - gap * (units.len() as f32 - 1.0)) / units.len() as f32)
            .max(theme.size.chart_pane);
        let group = ui.make_persistent_id("process data chart");
        let x_range = self.x.range();
        // A drag with the command key held pans time; one without zooms to
        // the box dragged. Which it is holds until the button is let go.
        ui.input(|i| {
            if i.pointer.any_pressed() || !i.pointer.any_down() {
                self.panning = i.modifiers.command;
            }
        });
        let panning = self.panning;
        let mut pointer = None;
        let mut first_pane = None;
        // Out of `self` while the panes, which read `self`, are drawn.
        let mut cuts = std::mem::take(&mut self.cuts);
        ScrollArea::vertical()
            .id_salt("process data panes")
            .max_height(space)
            // The wheel zooms time; only the bar scrolls.
            .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (i, unit) in units.iter().enumerate() {
                    let first = i == 0;
                    let last = i + 1 == units.len();
                    let setting = self.pane(unit).clone();
                    let log = setting.log;
                    let y_range = setting
                        .y
                        .range()
                        .map(|(a, b)| if log { (a.log10(), b.log10()) } else { (a, b) })
                        .filter(|(a, b)| a.is_finite() && b.is_finite());
                    let entries: Vec<&Entry> = prepared
                        .entries
                        .iter()
                        .filter(|e| self.shown(e) && &e.unit == unit)
                        .collect();
                    let unit_text = unit.clone().unwrap_or_else(|| "no unit".into());
                    let label = format!(
                        "Chart of {unit_text}: {}",
                        entries
                            .iter()
                            .map(|e| e.title.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                    let mut plot = Plot::new(("process data pane", unit_text.as_str()))
                        .id(pane_id(unit))
                        .height(height)
                        .link_axis(group, [true, false])
                        .link_cursor(group, [true, false])
                        .allow_drag([panning, false])
                        .allow_scroll(false)
                        .allow_zoom(false)
                        .allow_boxed_zoom(!panning)
                        .boxed_zoom_pointer_button(PointerButton::Primary)
                        .allow_double_click_reset(true)
                        .show_axes([last, true])
                        .y_axis_label(unit_text.clone())
                        .y_axis_min_width(theme.size.chart_axis)
                        .cursor_color(theme.color.text.secondary)
                        // The tray reads the values under the pointer out.
                        .label_formatter(|_| None)
                        .grid_color(theme.color.border.default);
                    // An automatic time axis shows the runs whole.
                    if let Some((a, b)) = prepared.extent {
                        plot = plot.include_x(a).include_x(b);
                    }
                    if last {
                        // One run lined up by step is on its own time.
                        plot = plot.x_axis_label(match (line_up, one) {
                            (Some(_), None) => "s, the runs lined up by step",
                            _ => "s since the start",
                        });
                    }
                    if log {
                        plot = plot
                            .y_grid_spacer(log_grid)
                            .y_axis_formatter(|mark, _| log_label(mark));
                    }
                    let response = plot.show(ui, |p| {
                        if let Some((a, b)) = x_range {
                            p.set_plot_bounds_x(a..=b);
                        }
                        if let Some((a, b)) = y_range {
                            p.set_plot_bounds_y(a..=b);
                        }
                        // Scroll zooms time about the pointer, unless time is set
                        // by hand.
                        if x_range.is_none() && p.response().hovered() {
                            let scroll = p.ctx().input(|i| i.smooth_scroll_delta.y);
                            if scroll != 0.0 {
                                p.zoom_bounds_around_hovered(Vec2::new(
                                    (scroll * SCROLL_ZOOM).exp(),
                                    1.0,
                                ));
                            }
                        }
                        let bounds = p.plot_bounds();
                        let (x0, x1) = (bounds.min()[0], bounds.max()[0]);
                        let columns = p.transform().frame().width().max(1.0) as usize;

                        for (a, b) in &held {
                            p.span(
                                Span::new("", *a..=*b)
                                    .fill(theme.color.chart.held)
                                    .border_width(0.0),
                            );
                        }
                        for (a, b) in &windows {
                            p.span(
                                Span::new("", *a..=*b)
                                    .fill(theme.color.chart.window)
                                    .border_width(0.0),
                            );
                        }
                        // The edges in view, unless they are closer than
                        // a few pixels: then they would only fill the pane.
                        let shown = edges.iter().filter(|x| (x0..=x1).contains(*x));
                        let dense =
                            shown.clone().count() as f32 * MIN_EDGE_SPACING > columns as f32;
                        for x in shown.filter(|_| !dense) {
                            p.vline(
                                VLine::new("", *x)
                                    .color(theme.color.viewport.line)
                                    .width(theme.size.border_width),
                            );
                        }
                        for x in &retries {
                            p.vline(
                                VLine::new("", *x)
                                    .color(theme.color.warning.text)
                                    .width(theme.size.chart_line)
                                    .style(LineStyle::dashed_dense()),
                            );
                        }
                        for (r, run) in drawn.iter().enumerate() {
                            for e in &entries {
                                let Some(s) = e.series[r].and_then(|k| prepared.lines[r].get(k))
                                else {
                                    continue;
                                };
                                let color = if by_entry {
                                    colors[e.index % colors.len()]
                                } else {
                                    colors[run.number % colors.len()]
                                };
                                for (k, seg) in s.segments.iter().enumerate() {
                                    let first = seg.first().map_or(f64::NAN, |p| p[0]);
                                    let last = seg.last().map_or(f64::NAN, |p| p[0]);
                                    // Out of view: nothing to draw.
                                    if seg.is_empty() || last < x0 || first > x1 {
                                        continue;
                                    }
                                    // Cut over the columns the segment covers,
                                    // not the pane's: a part of a run lined up
                                    // by step is drawn from its own extremes.
                                    let (a, b) = (first.max(x0), last.min(x1).max(first.max(x0)));
                                    let width = (x1 - x0) / columns as f64;
                                    let cols = ((b - a) / width).ceil().max(1.0) as usize;
                                    let piece = (r, e.series[r].unwrap_or_default(), k);
                                    let points = cuts.points(piece, seg, log, a, b, cols);
                                    if points.is_empty() {
                                        continue;
                                    }
                                    let mut line = Line::new(
                                        e.title.clone(),
                                        PlotPoints::from(points.to_vec()),
                                    )
                                    .id((run.id.as_str(), e.name.as_str(), k))
                                    .color(color)
                                    .width(theme.size.chart_line)
                                    .allow_hover(false)
                                    // Already cut to each column's
                                    // extremes; egui_plot's own band
                                    // for a dense line overshoots
                                    // where the value steps.
                                    .allow_band(false);
                                    if e.setpoint {
                                        line = line.style(LineStyle::dashed_loose());
                                    }
                                    p.line(line);
                                }
                            }
                        }
                        p.pointer_coordinate()
                            .filter(|_| p.response().hovered())
                            .map(|c| c.x)
                    });
                    if first {
                        first_pane = Some(response.transform);
                    }
                    response
                        .response
                        .widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &label));
                    if let Some(t) = response.inner {
                        pointer = Some(t);
                    }
                    if !last {
                        ui.add_space(gap);
                    }
                }
            });
        self.cuts = cuts;
        // The names are painted here, outside the panes' scroll area,
        // which clips what lies above it.
        if let (Some(strip), Some(transform)) = (strip, first_pane) {
            self.paint_marks(ui, &transform, strip, &marks, row, theme);
        }
        self.pointer = pointer;
    }

    /// The names above the chart, painted over it rather than added to
    /// it: a plot item counts towards the automatic Y axis. A label that
    /// would overlap the one before it goes to a row below.
    fn paint_marks(
        &mut self,
        ui: &Ui,
        transform: &egui_plot::PlotTransform,
        strip: egui::Rect,
        marks: &[(f64, String, egui::Color32)],
        row: f32,
        theme: &Theme,
    ) {
        let frame = *transform.frame();
        let painter = ui.painter_at(egui::Rect::from_x_y_ranges(
            frame.x_range(),
            strip.y_range(),
        ));
        let font = egui::TextStyle::Body.resolve(ui.style());
        // Only the marks in view take a row.
        let bounds = transform.bounds();
        let (x0, x1) = (bounds.min()[0], bounds.max()[0]);
        let placed: Vec<_> = marks
            .iter()
            .filter(|(t, _, _)| (x0..=x1).contains(t))
            .map(|(t, text, color)| {
                let x = transform.position_from_point_x(*t) + theme.space.xs;
                (
                    x,
                    painter.layout_no_wrap(text.clone(), font.clone(), *color),
                )
            })
            .collect();
        let spans: Vec<(f32, f32)> = placed.iter().map(|(x, g)| (*x, g.size().x)).collect();
        let rows = label_rows(&spans, theme.space.s);
        // A label that needs a further row is left out: zoomed in, there
        // is room for it.
        for ((x, galley), r) in placed.into_iter().zip(&rows) {
            if *r >= MAX_LABEL_ROWS {
                continue;
            }
            let pos = egui::pos2(x, strip.top() + row * *r as f32);
            painter.galley(pos, galley, theme.color.text.secondary);
        }
        let needed = rows.iter().max().map_or(1, |r| r + 1).min(MAX_LABEL_ROWS);
        if needed != self.label_rows {
            self.label_rows = needed;
            ui.ctx().request_repaint();
        }
    }

    /// The tray's part for the chart: how several runs are lined up and
    /// coloured; the entries by device, each with its box, colour, and the
    /// value of each run under the pointer; then the axes.
    pub fn tray(&mut self, ui: &mut Ui, runs: &[ChartRun], theme: &Theme) {
        let colors = theme.color.chart.series();
        let drawn = self.drawn(runs);
        let prepared = self.prepare(&drawn);
        if runs.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.label("Line up");
                ui.radio_value(&mut self.line_up, LineUpBy::Step, "By step");
                ui.radio_value(&mut self.line_up, LineUpBy::Time, "By time");
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Colour");
                ui.radio_value(&mut self.colour, ColourBy::Run, "By run");
                ui.radio_value(&mut self.colour, ColourBy::Entry, "By entry");
            });
        }
        ui.checkbox(&mut self.step_marks, "Step marks");
        ui.add_space(theme.space.s);
        let by_entry = drawn.len() == 1 || self.colour == ColourBy::Entry;
        match self.pointer {
            Some(x) if prepared.line_up.is_some() && drawn.len() > 1 => {
                ui.label(format!("At {x:.2} s on the line-up"))
            }
            Some(x) => ui.label(format!("At {x:.2} s")),
            None => ui.weak("Point at the chart to read its values."),
        };
        ui.add_space(theme.space.s);
        let swatch = |ui: &mut Ui, color: egui::Color32| {
            let (rect, _) = ui.allocate_exact_size(
                Vec2::new(theme.size.icon, theme.size.chart_line * 2.0),
                egui::Sense::hover(),
            );
            ui.painter().rect_filled(rect, theme.radius.none, color);
        };
        let reading = |r: usize, e: &Entry, x: f64| {
            let s = e.series[r].and_then(|k| prepared.lines[r].get(k))?;
            let unit = e.unit.as_deref().unwrap_or("");
            let text = match s.value_at(x) {
                Some(v) => format!("{} {unit}", number(v)).trim_end().to_owned(),
                None if s.in_gap(x) => "no rows".to_owned(),
                None => "—".to_owned(),
            };
            Some(text)
        };
        let mut devices: Vec<&str> = Vec::new();
        for e in &prepared.entries {
            if !devices.contains(&e.device.as_str()) {
                devices.push(&e.device);
            }
        }
        for device in devices {
            ui.label(RichText::new(device).strong());
            for e in prepared.entries.iter().filter(|e| e.device == device) {
                ui.horizontal_wrapped(|ui| {
                    if by_entry {
                        swatch(ui, colors[e.index % colors.len()]);
                    }
                    let mut on = self.shown(e);
                    if ui.add(Checkbox::new(&mut on, &e.title)).changed() {
                        if on {
                            self.hidden.remove(&e.name);
                        } else {
                            self.hidden.insert(e.name.clone());
                        }
                    }
                    if drawn.len() == 1
                        && let Some(x) = self.pointer
                        && let Some(text) = reading(0, e, x)
                    {
                        ui.label(text);
                    }
                });
                if drawn.len() > 1 {
                    let has: Vec<usize> = (0..drawn.len())
                        .filter(|r| e.series[*r].is_some())
                        .collect();
                    if has.len() < drawn.len() {
                        let numbers: Vec<String> = has
                            .iter()
                            .map(|r| (drawn[*r].number + 1).to_string())
                            .collect();
                        ui.weak(format!("Only in run {}", numbers.join(", ")));
                    }
                    if let Some(x) = self.pointer {
                        ui.horizontal_wrapped(|ui| {
                            for r in has {
                                if let Some(text) = reading(r, e, x) {
                                    swatch(ui, colors[drawn[r].number % colors.len()]);
                                    ui.label(text);
                                }
                            }
                        });
                    }
                }
            }
        }
        ui.add_space(theme.space.m);
        ui.label(RichText::new("Axes").strong());
        let width = theme.size.field * 0.75;
        let field = |ui: &mut Ui, text: &mut String, name: &str, enabled: bool| {
            ui.add_enabled(enabled, TextEdit::singleline(text).desired_width(width))
                .widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, enabled, name));
        };
        // Each axis on its own lines, which wrap in a narrow tray.
        ui.label("Time, s");
        ui.horizontal_wrapped(|ui| {
            ui.add(Checkbox::new(&mut self.x.auto, "Automatic"))
                .widget_info(|| {
                    WidgetInfo::selected(egui::Role::CheckBox, true, self.x.auto, "Time automatic")
                });
            let manual = !self.x.auto;
            field(ui, &mut self.x.min, "Time minimum", manual);
            field(ui, &mut self.x.max, "Time maximum", manual);
        });
        for unit in prepared.units(|e| self.shown(e)) {
            let name = unit.clone().unwrap_or_else(|| "no unit".into());
            let pane = self.pane(&unit);
            ui.add_space(theme.space.s);
            ui.label(&name);
            ui.horizontal_wrapped(|ui| {
                let auto = pane.y.auto;
                ui.add(Checkbox::new(&mut pane.y.auto, "Automatic"))
                    .widget_info(|| {
                        WidgetInfo::selected(
                            egui::Role::CheckBox,
                            true,
                            auto,
                            format!("{name} automatic"),
                        )
                    });
                let manual = !pane.y.auto;
                field(ui, &mut pane.y.min, &format!("{name} minimum"), manual);
                field(ui, &mut pane.y.max, &format!("{name} maximum"), manual);
                let log = pane.log;
                ui.add(Checkbox::new(&mut pane.log, "Log")).widget_info(|| {
                    WidgetInfo::selected(
                        egui::Role::CheckBox,
                        true,
                        log,
                        format!("{name} logarithmic"),
                    )
                });
            });
            let bad = |a: &AxisSetting| !a.auto && a.range().is_none();
            if bad(&pane.y) {
                ui.colored_label(theme.color.error.text, "Give a minimum below the maximum.");
            } else if pane.log && pane.y.range().is_some_and(|(a, _)| a <= 0.0) {
                ui.colored_label(theme.color.error.text, "A logarithmic axis starts above 0.");
            }
        }
        ui.add_space(theme.space.s);
        if !self.x.auto && self.x.range().is_none() {
            ui.colored_label(
                theme.color.error.text,
                "Give a time minimum below the maximum.",
            );
        }
        ui.weak(
            "Drag to zoom, Ctrl-drag to move along time, scroll to zoom time, double-click for the whole run.",
        );
    }
}

/// What is named above the chart, in X order, with the colour of its
/// text: lined up, each named part of the line-up; else, with one run,
/// its named steps; with one run, the start of each time Held, each
/// window, and each retry.
fn marks(
    line_up: Option<&LineUp>,
    one: Option<&ChartData>,
    steps: bool,
    theme: &Theme,
) -> Vec<(f64, String, egui::Color32)> {
    let text = theme.color.text.secondary;
    let mut marks: Vec<(f64, String, egui::Color32)> = match (line_up, one) {
        _ if !steps => Vec::new(),
        (Some(l), _) => l
            .slots
            .iter()
            .filter_map(|s| Some((s.start, s.name.clone()?, text)))
            .collect(),
        (None, Some(run)) => run
            .parts
            .iter()
            .filter_map(|p| Some((p.start, p.name.clone()?, text)))
            .collect(),
        (None, None) => Vec::new(),
    };
    if let Some(run) = one {
        marks.extend(
            run.held
                .iter()
                .map(|(a, _)| (x_of(run, line_up, *a), "Held".to_owned(), text)),
        );
        marks.extend(
            run.windows
                .iter()
                .map(|(a, _, name)| (x_of(run, line_up, *a), name.clone(), text)),
        );
        marks.extend(run.retries.iter().map(|(t, n)| {
            (
                x_of(run, line_up, *t),
                format!("Retry {n}"),
                theme.color.warning.text,
            )
        }));
    }
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    marks
}

/// The fewest pixels between two step edges for them to be drawn.
const MIN_EDGE_SPACING: f32 = 4.0;

/// The most rows of labels above the chart.
const MAX_LABEL_ROWS: usize = 3;

/// Where to draw the steps' edges, from each part's start and whether it
/// is a step, in time order: at each step's start but the first part's,
/// and at the start of the part after the last step. A part outside the
/// steps between two steps (a repeating behavior starting again) has none.
fn edges(parts: impl Iterator<Item = (f64, bool)>) -> Vec<f64> {
    let parts: Vec<(f64, bool)> = parts.collect();
    let last = parts.len().saturating_sub(1);
    let stepped = parts.iter().position(|(_, step)| *step);
    parts
        .iter()
        .enumerate()
        .filter(|(i, (_, step))| *step || (*i == last && stepped.is_some_and(|f| f < *i)))
        .map(|(_, (x, _))| *x)
        .filter(|x| *x > 0.0)
        .collect()
}

/// The row of each label, given its left edge and width in time order:
/// the first row where it clears the label before it by `gap`.
fn label_rows(labels: &[(f32, f32)], gap: f32) -> Vec<usize> {
    let mut ends: Vec<f32> = Vec::new();
    labels
        .iter()
        .map(|(x, w)| {
            let r = ends
                .iter()
                .position(|end| *x >= end + gap)
                .unwrap_or(ends.len());
            if r == ends.len() {
                ends.push(x + w);
            } else {
                ends[r] = x + w;
            }
            r
        })
        .collect()
}

/// The id of the pane for `unit`, under which egui_plot keeps its bounds.
pub fn pane_id(unit: &Option<String>) -> egui::Id {
    egui::Id::unique(("process data pane", unit))
}

/// The points of `segment` to draw between `x0` and `x1` over `columns`
/// pixel columns, as `log10` of the value on a logarithmic axis, where a
/// value at or below 0 has no place.
fn plotted(segment: &[[f64; 2]], log: bool, x0: f64, x1: f64, columns: usize) -> Vec<[f64; 2]> {
    let points = decimate(segment, x0, x1, columns);
    if log {
        points
            .into_iter()
            .filter(|p| p[1] > 0.0)
            .map(|p| [p[0], p[1].log10()])
            .collect()
    } else {
        points
    }
}

/// Grid marks for a logarithmic axis drawn as `log10` of the value: each
/// decade, and 2 to 9 of it where there is room.
fn log_grid(input: GridInput) -> Vec<GridMark> {
    let (lo, hi) = input.bounds;
    let mut out = Vec::new();
    let decades = hi - lo;
    let (first, last) = (lo.floor() as i32, hi.ceil() as i32);
    for d in first..=last {
        let d = f64::from(d);
        out.push(GridMark {
            value: d,
            step_size: 1.0,
        });
        if decades < 6.0 {
            for m in 2..=9 {
                out.push(GridMark {
                    value: d + f64::from(m).log10(),
                    step_size: 0.1,
                });
            }
        }
    }
    out.retain(|m| m.value >= lo && m.value <= hi);
    out
}

/// A decade's label on a logarithmic axis; none between decades.
fn log_label(mark: GridMark) -> String {
    if mark.step_size < 1.0 {
        return String::new();
    }
    let e = mark.value.round() as i32;
    match e {
        -2..=0 => format!("{}", 10f64.powi(e)),
        1..=3 => format!("{}", 10i32.pow(e.unsigned_abs())),
        _ => format!("1e{e}"),
    }
}

/// A value as the chart reads it out: four significant figures, in
/// scientific form when very large or small.
pub fn number(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let a = v.abs();
    if !(1e-3..1e5).contains(&a) {
        return format!("{v:.2e}");
    }
    let digits = (3 - a.log10().floor() as i32).clamp(0, 6) as usize;
    format!("{v:.digits$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_skip_the_row_between_two_steps_of_a_repeating_behavior() {
        // Before, Low, High, a row with no step, Low, after.
        let parts = [
            (0.0, false),
            (1.0, true),
            (2.5, true),
            (4.0, false),
            (4.01, true),
            (5.5, false),
        ];
        assert_eq!(edges(parts.into_iter()), vec![1.0, 2.5, 4.01, 5.5]);
        // A run with no steps has no edges; one ended in a step none after.
        assert!(edges([(0.0, false)].into_iter()).is_empty());
        assert_eq!(edges([(0.0, true), (1.0, true)].into_iter()), vec![1.0]);
    }

    fn series(name: &str, unit: &str) -> Series {
        Series {
            name: name.into(),
            title: name.into(),
            unit: Some(unit.into()),
            device: name.split('.').next().unwrap_or_default().into(),
            setpoint: false,
            segments: vec![vec![[0.0, 1.0], [1.0, 2.0]]],
        }
    }

    fn run(id: &str, number: usize, series: Vec<Series>) -> ChartRun {
        ChartRun {
            id: id.into(),
            number,
            data: Arc::new(ChartData {
                series,
                parts: Vec::new(),
                held: Vec::new(),
                retries: Vec::new(),
                end: 1.0,
                gaps: 0,
                recipe: None,
                windows: Vec::new(),
                settings: Vec::new(),
                results: Vec::new(),
            }),
        }
    }

    #[test]
    fn the_entries_of_several_runs_and_which_runs_have_each() {
        let runs = [
            run(
                "a",
                0,
                vec![series("mfc.flow", "sccm"), series("g.p", "Torr")],
            ),
            run("b", 1, vec![series("g.p", "Torr"), series("rf.fwd", "W")]),
        ];
        let mut view = ChartView::default();
        let entries = view.entries(&runs);
        let got: Vec<(&str, usize, Vec<Option<usize>>)> = entries
            .iter()
            .map(|e| (e.name.as_str(), e.index, e.series.clone()))
            .collect();
        assert_eq!(
            got,
            [
                ("mfc.flow", 0, vec![Some(0), None]),
                ("g.p", 1, vec![Some(1), Some(0)]),
                ("rf.fwd", 2, vec![None, Some(1)]),
            ]
        );
        let drawn = view.drawn(&runs);
        let p = view.prepare(&drawn);
        assert_eq!(
            p.units(|_| true),
            ["sccm", "Torr", "W"].map(|u| Some(u.to_owned()))
        );
        assert_eq!(p.units(|e| e.unit.as_deref() != Some("sccm")).len(), 2);
        // The same runs and line-up: the same lines, not made again.
        assert!(Arc::ptr_eq(&p, &view.prepare(&drawn)));
        // A run hidden is not drawn, and its entries go with it.
        view.hidden_runs.insert("a".into());
        let entries = view.entries(&runs);
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|e| e.series == [Some(e.index)]));
    }

    #[test]
    fn labels_that_would_overlap_go_to_another_row() {
        // Held at 100 px; a retry close after it goes below; the next
        // label clears Held and goes back on the first row.
        let labels = [(100.0, 40.0), (120.0, 50.0), (180.0, 20.0), (400.0, 60.0)];
        assert_eq!(label_rows(&labels, 8.0), [0, 1, 0, 0]);
        assert_eq!(label_rows(&[], 8.0), Vec::<usize>::new());
    }

    #[test]
    fn a_typed_axis_needs_both_ends_in_order() {
        let mut a = AxisSetting::automatic();
        a.min = "0".into();
        a.max = "10".into();
        assert_eq!(a.range(), None, "automatic");
        a.auto = false;
        assert_eq!(a.range(), Some((0.0, 10.0)));
        a.max = "-1".into();
        assert_eq!(a.range(), None);
        a.max = "ten".into();
        assert_eq!(a.range(), None);
    }

    #[test]
    fn a_pressure_pane_starts_logarithmic() {
        assert!(PaneSetting::for_unit(Some("mTorr")).log);
        assert!(PaneSetting::for_unit(Some("Torr")).log);
        assert!(!PaneSetting::for_unit(Some("sccm")).log);
        assert!(!PaneSetting::for_unit(None).log);
    }

    #[test]
    fn a_log_axis_has_decades_labelled() {
        let marks = log_grid(GridInput {
            bounds: (-3.2, 0.5),
            base_step_size: 0.01,
        });
        let decades: Vec<f64> = marks
            .iter()
            .filter(|m| m.step_size == 1.0)
            .map(|m| m.value)
            .collect();
        assert_eq!(decades, [-3.0, -2.0, -1.0, 0.0]);
        let decade = marks.iter().find(|m| m.value == -3.0).unwrap();
        assert_eq!(log_label(*decade), "1e-3");
        let at = |v: f64| GridMark {
            value: v,
            step_size: 1.0,
        };
        assert_eq!(
            [-2.0, 0.0, 3.0, 6.0].map(|v| log_label(at(v))),
            ["0.01", "1", "1000", "1e6"]
        );
        let minor = marks.iter().find(|m| m.step_size < 1.0).unwrap();
        assert_eq!(log_label(*minor), "", "no label between decades");
        assert!(marks.iter().any(|m| m.step_size < 1.0));
        assert_eq!(
            plotted(&[[0.0, 100.0], [1.0, 0.0]], true, 0.0, 1.0, 10),
            [[0.0, 2.0]]
        );
    }

    #[test]
    fn values_read_out_to_four_figures() {
        assert_eq!(number(12.345_67), "12.35");
        assert_eq!(number(0.012_345), "0.01235");
        assert_eq!(number(760.0), "760.0");
        assert_eq!(number(2.5e-6), "2.50e-6");
        assert_eq!(number(0.0), "0");
    }
    #[test]
    fn a_long_run_is_whole_at_once_and_cut_once_for_a_view() {
        // Ten minutes at 10 ms, one line.
        let mut line = series("rf.fwd", "W");
        line.segments = vec![
            (0..60_000)
                .map(|i| {
                    let t = f64::from(i) / 100.0;
                    [t, (t / 30.0).sin()]
                })
                .collect(),
        ];
        let runs = [run("a", 0, vec![line])];
        let theme = Theme::default();
        let mut h = egui_kittest::Harness::builder()
            .with_size(Vec2::new(800.0, 600.0))
            .build_ui_state(
                |ui, view: &mut ChartView| view.chart(ui, &runs, &theme),
                ChartView::default(),
            );
        let time = |h: &egui_kittest::Harness<'_, ChartView>| {
            let pane = egui_plot::PlotMemory::load(&h.ctx, pane_id(&Some("W".into())));
            let bounds = *pane.expect("the pane is drawn").transform().bounds();
            (bounds.min()[0], bounds.max()[0])
        };
        // The time axis is on the whole run from the first frame, not on
        // the rows in view and a few more each frame.
        h.step();
        let (x0, x1) = time(&h);
        assert!(x0 <= 0.0 && x1 >= 599.99, "{x0} to {x1}");
        // Once the axes are still, the line is not cut again.
        for _ in 0..5 {
            h.step();
        }
        let made = h.state().cuts.made;
        assert!(made > 0);
        for _ in 0..20 {
            h.step();
        }
        assert_eq!(h.state().cuts.made, made, "cut again for the same view");
        let (still0, still1) = time(&h);
        assert!(still0 <= 0.0 && still1 >= 599.99, "{still0} to {still1}");
        // Another view is cut for.
        h.state_mut().x = AxisSetting {
            auto: false,
            min: "100".into(),
            max: "200".into(),
        };
        h.step();
        h.step();
        assert_eq!(h.state().cuts.made, made + 1);
        assert_eq!(time(&h), (100.0, 200.0));
    }
}
