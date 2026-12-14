//! The process data chart on screen (Goal 12, D138, D139), drawn with
//! `egui_plot`: a pane per unit, stacked on one X axis; step edges with
//! their names; the time Held shaded and each retry marked; setpoints
//! dashed and readbacks solid; and the tray beside it, with a box per
//! entry, the value of each line under the pointer, and the axes.
//!
//! What is shown and how the axes are set is kept while the application
//! runs, and is not saved.

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, Checkbox, PointerButton, RichText, TextEdit, Ui, Vec2, WidgetInfo};
use egui_plot::{GridInput, GridMark, Line, LineStyle, Plot, PlotPoints, Span, VLine};
use vc_theme::Theme;

use crate::chart::{ChartData, Series, decimate};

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

/// What the chart shows and how its axes are set.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartView {
    /// Entries hidden, by name; every other entry is shown.
    pub hidden: HashSet<String>,
    pub x: AxisSetting,
    /// By unit (`None` for values with no unit).
    pub panes: HashMap<Option<String>, PaneSetting>,
    /// The time under the pointer, in seconds since the start.
    pub pointer: Option<f64>,
    /// The rows the labels above the chart took when last drawn, so the
    /// strip is as tall as they need.
    label_rows: usize,
}

impl Default for ChartView {
    fn default() -> Self {
        Self {
            hidden: HashSet::new(),
            x: AxisSetting::automatic(),
            panes: HashMap::new(),
            pointer: None,
            label_rows: 1,
        }
    }
}

impl ChartView {
    pub fn shown(&self, series: &Series) -> bool {
        !self.hidden.contains(&series.name)
    }

    pub fn pane(&mut self, unit: &Option<String>) -> &mut PaneSetting {
        self.panes
            .entry(unit.clone())
            .or_insert_with(|| PaneSetting::for_unit(unit.as_deref()))
    }

    /// Draw the panes of `data` in the space left in `ui`.
    pub fn chart(&mut self, ui: &mut Ui, data: &ChartData, theme: &Theme) {
        let units = data.units(|s| self.shown(s));
        if units.is_empty() {
            ui.label("No entries are shown: tick one in the tray.");
            return;
        }
        let colors = theme.color.chart.series();
        let gap = theme.space.s;
        // The step names, Held and the retries, in a strip above the
        // panes where they crowd no line.
        let marks = marks(data, theme);
        let row = ui.text_style_height(&egui::TextStyle::Body);
        let strip = (!marks.is_empty()).then(|| {
            let size = Vec2::new(
                ui.available_width(),
                row * self.label_rows as f32 + theme.space.xs,
            );
            ui.allocate_exact_size(size, egui::Sense::hover()).0
        });
        let height = ((ui.available_height() - gap * (units.len() as f32 - 1.0))
            / units.len() as f32)
            .max(theme.size.chart_pane);
        let group = ui.make_persistent_id("process data chart");
        let x_range = self.x.range();
        let mut pointer = None;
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
            let series: Vec<(usize, &Series)> = data
                .series
                .iter()
                .enumerate()
                .filter(|(_, s)| self.shown(s) && &s.unit == unit)
                .collect();
            let unit_text = unit.clone().unwrap_or_else(|| "no unit".into());
            let label = format!(
                "Chart of {unit_text}: {}",
                series
                    .iter()
                    .map(|(_, s)| s.title.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            let mut plot = Plot::new(("process data pane", unit_text.as_str()))
                .id(pane_id(unit))
                .height(height)
                .link_axis(group, [true, false])
                .link_cursor(group, [true, false])
                .allow_drag(false)
                .allow_scroll(false)
                .allow_zoom(false)
                .allow_boxed_zoom(true)
                .boxed_zoom_pointer_button(PointerButton::Primary)
                .allow_double_click_reset(true)
                .show_axes([last, true])
                .y_axis_label(unit_text.clone())
                .y_axis_min_width(theme.size.chart_axis)
                .cursor_color(theme.color.text.secondary)
                // The tray reads the values under the pointer out.
                .label_formatter(|_| None)
                .grid_color(theme.color.border.default);
            if last {
                plot = plot.x_axis_label("s since the start");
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
                        p.zoom_bounds_around_hovered(Vec2::new((scroll * SCROLL_ZOOM).exp(), 1.0));
                    }
                }
                let bounds = p.plot_bounds();
                let (x0, x1) = (bounds.min()[0], bounds.max()[0]);
                let columns = p.transform().frame().width().max(1.0) as usize;

                let held_fill = theme.color.chart.held;
                for (a, b) in &data.held {
                    p.span(Span::new("", *a..=*b).fill(held_fill).border_width(0.0));
                }
                let edge = theme.color.viewport.line;
                for part in data.parts.iter().skip(1) {
                    p.vline(
                        VLine::new("", part.start)
                            .color(edge)
                            .width(theme.size.border_width),
                    );
                }
                let retry = theme.color.warning.text;
                for (t, _) in &data.retries {
                    p.vline(
                        VLine::new("", *t)
                            .color(retry)
                            .width(theme.size.chart_line)
                            .style(LineStyle::dashed_dense()),
                    );
                }
                for (c, s) in &series {
                    let color = colors[c % colors.len()];
                    for (k, seg) in s.segments.iter().enumerate() {
                        let points = plotted(seg, log, x0, x1, columns);
                        if points.is_empty() {
                            continue;
                        }
                        let mut line = Line::new(s.title.clone(), PlotPoints::from(points))
                            .id((s.name.as_str(), k))
                            .color(color)
                            .width(theme.size.chart_line)
                            .allow_hover(false);
                        if s.setpoint {
                            line = line.style(LineStyle::dashed_loose());
                        }
                        p.line(line);
                    }
                }
                p.pointer_coordinate()
                    .filter(|_| p.response().hovered())
                    .map(|c| c.x)
            });
            if first && let Some(strip) = strip {
                let frame = *response.transform.frame();
                let painter = ui.painter_at(egui::Rect::from_x_y_ranges(
                    frame.x_range(),
                    strip.y_range(),
                ));
                let font = egui::TextStyle::Body.resolve(ui.style());
                let placed: Vec<_> = marks
                    .iter()
                    .map(|(t, text, color)| {
                        let x = response.transform.position_from_point_x(*t) + theme.space.xs;
                        (
                            x,
                            painter.layout_no_wrap(text.clone(), font.clone(), *color),
                        )
                    })
                    .collect();
                let spans: Vec<(f32, f32)> = placed.iter().map(|(x, g)| (*x, g.size().x)).collect();
                let rows = label_rows(&spans, theme.space.s);
                for ((x, galley), r) in placed.into_iter().zip(&rows) {
                    let pos = egui::pos2(x, strip.top() + row * *r as f32);
                    painter.galley(pos, galley, theme.color.text.secondary);
                }
                let needed = rows.iter().max().map_or(1, |r| r + 1);
                if needed != self.label_rows {
                    self.label_rows = needed;
                    ui.ctx().request_repaint();
                }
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
        self.pointer = pointer;
    }

    /// The tray's part for the chart: the entries by device, each with its
    /// box, colour, and the value under the pointer; then the axes.
    pub fn tray(&mut self, ui: &mut Ui, data: &ChartData, theme: &Theme) {
        let colors = theme.color.chart.series();
        match self.pointer {
            Some(t) => ui.label(format!("At {t:.2} s")),
            None => ui.weak("Point at the chart to read its values."),
        };
        ui.add_space(theme.space.s);
        let mut devices: Vec<&str> = Vec::new();
        for s in &data.series {
            if !devices.contains(&s.device.as_str()) {
                devices.push(&s.device);
            }
        }
        for device in devices {
            ui.label(RichText::new(device).strong());
            for (c, s) in data
                .series
                .iter()
                .enumerate()
                .filter(|(_, s)| s.device == device)
            {
                ui.horizontal_wrapped(|ui| {
                    let (rect, _) = ui.allocate_exact_size(
                        Vec2::new(theme.size.icon, theme.size.chart_line * 2.0),
                        egui::Sense::hover(),
                    );
                    ui.painter()
                        .rect_filled(rect, theme.radius.none, colors[c % colors.len()]);
                    let mut on = self.shown(s);
                    if ui.add(Checkbox::new(&mut on, &s.title)).changed() {
                        if on {
                            self.hidden.remove(&s.name);
                        } else {
                            self.hidden.insert(s.name.clone());
                        }
                    }
                    if let Some(t) = self.pointer {
                        let value = s.value_at(t).map_or("—".into(), number);
                        let unit = s.unit.as_deref().unwrap_or("");
                        ui.label(format!("{value} {unit}").trim_end().to_owned());
                    }
                });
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
        for unit in data.units(|s| self.shown(s)) {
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
        ui.weak("Drag to zoom, scroll to zoom time, double-click for the whole run.");
    }
}

/// What is named above the chart, in time order: each named step from
/// the second on, the start of each time Held, and each retry; with the
/// colour of its text.
fn marks(data: &ChartData, theme: &Theme) -> Vec<(f64, String, egui::Color32)> {
    let mut marks: Vec<(f64, String, egui::Color32)> = data
        .parts
        .iter()
        .skip(1)
        .filter_map(|p| Some((p.start, p.name.clone()?, theme.color.text.secondary)))
        .chain(
            data.held
                .iter()
                .map(|(a, _)| (*a, "Held".to_owned(), theme.color.text.secondary)),
        )
        .chain(
            data.retries
                .iter()
                .map(|(t, n)| (*t, format!("Retry {n}"), theme.color.warning.text)),
        )
        .collect();
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    marks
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
}
