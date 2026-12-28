//! The gas that goes from one volume to another: on the lines of the picture,
//! and in the panel, with what sets it.

use egui::{Align2, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo};
use vc_sim::{End, Moves, Path, PlantSnapshot};
use vc_theme::Theme;

use crate::plan::{Label, Mark, Pipe};
use crate::{Scale, Selected, SimView, words};

/// Below this, in Torr·l/s, nothing is said to flow: two pressures that are
/// the same differ in their last figures. The least leak anyone would write in
/// a bus file is far above it.
const LEAST: f64 = 1e-9;
/// An arrowhead, for the width of the space it is in.
const ARROW: f32 = 0.3;
const UNIT: &str = "Torr·l/s";

/// What `path` carries, below 0 while it goes the other way, and 0 for what is
/// too little to say.
pub(crate) fn flow(path: &Path, now: &PlantSnapshot) -> f64 {
    let flow = now.values.get(path.value).copied().unwrap_or(0.0);
    if flow.abs() < LEAST { 0.0 } else { flow }
}

fn with_unit(flow: f64) -> String {
    format!("{} {UNIT}", words::number(flow.abs()))
}

impl SimView {
    fn path(&self, n: usize) -> &Path {
        &self.handle.description().paths[n]
    }

    pub(crate) fn path_flows(&self, n: usize) -> f64 {
        flow(self.path(n), &self.now)
    }

    fn end_name(&self, end: End) -> String {
        let part = |n: usize| self.part_name(&self.handle.description().parts[n]);
        match end {
            End::Air(_) => "the air outside".to_owned(),
            End::GasSupply => "the gas supply".to_owned(),
            End::Chamber(n) => part(n).to_owned(),
            End::Foreline(_) => "the foreline".to_owned(),
            End::RoughingPump(..) => "the roughing pump".to_owned(),
            End::CryoPump(n) => part(n).to_owned(),
            End::CryoCold(_) => "the cold of the pump".to_owned(),
        }
    }

    /// The pressure at `end`, in words. None where there is none to say.
    fn end_pressure(&self, end: End) -> Option<String> {
        let parts = &self.handle.description().parts;
        let of = |n: usize, truth| words::value(&parts[n], &self.now, truth);
        match end {
            End::Air(torr) => Some(format!("{} Torr", words::number(torr))),
            End::RoughingPump(_, torr) => Some(format!("{} Torr", words::number(torr))),
            End::Chamber(n) | End::CryoPump(n) => of(n, "pressure"),
            End::Foreline(n) => of(n, "foreline"),
            End::GasSupply | End::CryoCold(_) => None,
        }
    }

    /// `path`'s ends, the one gas leaves first.
    fn way(&self, path: &Path) -> (End, End) {
        if flow(path, &self.now) < 0.0 {
            (path.to, path.from)
        } else {
            (path.from, path.to)
        }
    }

    /// The arrow on a line that carries gas.
    pub(crate) fn arrow(&self, ui: &Ui, scale: Scale, pipe: &Pipe, path: usize, theme: &Theme) {
        let flow = self.path_flows(path);
        if flow == 0.0 {
            return;
        }
        for at in &pipe.arrows {
            let along = (Vec2::from(pipe.to) - Vec2::from(pipe.from)).normalized();
            // From the plan's way to the gas's.
            let ahead = if (flow > 0.0) == pipe.with_flow {
                along
            } else {
                -along
            };
            let side = Vec2::new(-ahead.y, ahead.x);
            let size = scale.gap.min_elem() * ARROW;
            let middle = scale.at(*at);
            let points = vec![
                middle + ahead * size,
                middle - ahead * size + side * size,
                middle - ahead * size - side * size,
            ];
            let colour = theme.color.sim.flow;
            let shape = Shape::convex_polygon(points, colour, Stroke::NONE);
            ui.painter().add(shape);
        }
    }

    /// How much a line carries, beside it.
    pub(crate) fn flow_label(&self, ui: &mut Ui, scale: Scale, label: &Label, theme: &Theme) {
        let path = self.path(label.path);
        let flow = flow(path, &self.now);
        let (from, to) = self.way(path);
        let (from, to) = (self.end_name(from), self.end_name(to));
        let said = if flow == 0.0 {
            format!("no gas between {from} and {to}")
        } else {
            format!("{} from {from} to {to}", with_unit(flow))
        };
        let at = scale.at(label.at);
        let rect = Rect::from_center_size(at, Vec2::splat(scale.gap.max_elem()));
        let id = ui.scope_id().with(("gas", label.path));
        let response = ui.interact(rect, id, Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, &said));
        response.on_hover_text(&said);
        if flow == 0.0 {
            return;
        }
        let font = FontId::proportional(theme.font.small * scale.zoom);
        let colour = theme.color.sim.truth;
        // Clear of the arrow.
        let off = scale.gap.min_elem() * ARROW;
        let text = |at: Pos2, align, text: String| {
            ui.painter().text(at, align, text, font.clone(), colour);
        };
        if label.across {
            // The space between two tiles is narrow: a line above, one below.
            let number = words::number(flow.abs());
            text(at - Vec2::DOWN * off, Align2::CENTER_BOTTOM, number);
            let below = at + Vec2::DOWN * off;
            text(below, Align2::CENTER_TOP, UNIT.to_owned());
        } else {
            let beside = at + Vec2::RIGHT * off * 1.5;
            text(beside, Align2::LEFT_CENTER, with_unit(flow));
        }
    }

    /// In the panel: the gas that goes through what is selected, or into and
    /// out of it when it is a volume.
    pub(crate) fn gas(&self, ui: &mut Ui, what: Selected, theme: &Theme) {
        let paths = &self.handle.description().paths;
        if let Selected::Part(n) = what {
            for path in paths.iter().filter(|p| p.through.contains(&n)) {
                self.through(ui, path, theme);
            }
        }
        let is = |end: End| match (what, end) {
            (Selected::Part(n), End::Chamber(m) | End::CryoPump(m)) => n == m,
            (Selected::Mark(Mark::Foreline(n)), End::Foreline(m)) => n == m,
            (Selected::Mark(Mark::RoughingPump(n)), End::RoughingPump(m, _)) => n == m,
            _ => false,
        };
        if let Selected::Mark(Mark::RoughingPump(_)) = what {
            for path in paths.iter().filter(|p| is(p.to)) {
                self.through(ui, path, theme);
            }
            return;
        }
        let mut lines = Vec::new();
        let mut any = false;
        for path in paths.iter().filter(|p| is(p.from) || is(p.to)) {
            any = true;
            if flow(path, &self.now) == 0.0 {
                continue;
            }
            let (from, to) = self.way(path);
            let (word, other) = if is(to) { ("In", from) } else { ("Out", to) };
            let by = match (path.through.first(), path.moves) {
                (None, Moves::Set) => "a leak".to_owned(),
                (Some(n), _) => {
                    let part = &self.handle.description().parts[*n];
                    self.part_name(part).to_owned()
                }
                (None, _) => self.end_name(other),
            };
            let flow = with_unit(flow(path, &self.now));
            lines.push(format!("{word}: {flow}, {by}"));
        }
        if !any {
            return;
        }
        ui.add_space(theme.space.s);
        ui.strong("Gas in and out");
        if lines.is_empty() {
            ui.colored_label(theme.color.sim.truth, "none");
        }
        for line in lines {
            ui.add(egui::Label::new(egui::RichText::new(line).color(theme.color.sim.truth)).wrap());
        }
    }

    /// One path, with what sets its flow.
    fn through(&self, ui: &mut Ui, path: &Path, theme: &Theme) {
        ui.add_space(theme.space.s);
        ui.strong("Gas through it");
        let truth = theme.color.sim.truth;
        let flow = flow(path, &self.now);
        let (from, to) = self.way(path);
        if flow == 0.0 {
            ui.colored_label(truth, "none");
        } else {
            let text = format!(
                "{} from {} to {}",
                with_unit(flow),
                self.end_name(from),
                self.end_name(to)
            );
            ui.add(egui::Label::new(egui::RichText::new(text).color(truth)).wrap());
        }
        for end in [from, to] {
            let Some(pressure) = self.end_pressure(end) else {
                continue;
            };
            let what = match end {
                End::RoughingPump(..) => "at the least, by the roughing pump".to_owned(),
                end => format!("in {}", self.end_name(end)),
            };
            ui.label(format!("• {pressure} {what}"));
        }
        let speed = self.now.values.get(path.value + 1).copied();
        let speed = words::number(speed.unwrap_or(0.0));
        let rule = match path.moves {
            Moves::Difference => {
                ui.label(format!("• {speed} l/s through it now"));
                "Flow = l/s × the difference of the two pressures"
            }
            Moves::Pump => {
                ui.label(format!("• {speed} l/s through it now"));
                "Flow = l/s × the pressure it pumps from"
            }
            Moves::Set => "Set by the MFC, whatever the pressures",
        };
        let quiet = egui::RichText::new(rule).color(theme.color.text.secondary);
        ui.add(egui::Label::new(quiet).wrap());
    }
}
