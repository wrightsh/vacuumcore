//! A part's symbol, by its kind. It follows the truth, never a reading: how
//! much of it is filled is how far it is open, turning, or on.

use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, vec2};
use vc_sim::PartKind;
use vc_theme::Theme;

/// Half the height of a valve's bowtie, for half its width.
const WAIST: f32 = 0.6;
/// The bodies that are a box: half their height, for half their width.
const BODY: f32 = 0.6;
const RAYS: usize = 6;
const POCKETS: usize = 6;

/// A symbol being drawn: shares of half its size, from its centre.
struct Pen<'a> {
    painter: &'a Painter,
    centre: Pos2,
    half: f32,
    stroke: Stroke,
    fill: egui::Color32,
    empty: egui::Color32,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.centre + vec2(x, y) * self.half
    }

    fn line(&self, points: &[(f32, f32)]) {
        let points = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter.add(Shape::line(points, self.stroke));
    }

    fn circle(&self, radius: f32, fill: egui::Color32) {
        self.painter
            .circle(self.centre, radius * self.half, fill, self.stroke);
    }

    /// A box, its left `share` filled.
    fn body(&self, share: f32) {
        let body = Rect::from_two_pos(self.at(-1.0, -BODY), self.at(1.0, BODY));
        self.painter.rect_filled(body, 0.0, self.empty);
        let mut filled = body;
        filled.set_width(body.width() * share);
        self.painter.rect_filled(filled, 0.0, self.fill);
        self.painter
            .rect_stroke(body, 0.0, self.stroke, StrokeKind::Middle);
    }

    fn shape(&self, points: &[(f32, f32)], fill: egui::Color32) {
        let points = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter
            .add(Shape::convex_polygon(points, fill, self.stroke));
    }
}

/// Whether a part of `kind` has a symbol of its own. The others are a plain
/// box with their kind and name, so a new model is on screen before anyone
/// draws it.
#[cfg(test)]
fn has_symbol(kind: PartKind) -> bool {
    match kind {
        PartKind::Chamber | PartKind::Instrument | PartKind::Actuator | PartKind::Link => false,
        PartKind::Valve
        | PartKind::Pump
        | PartKind::CryoPump
        | PartKind::Geneva
        | PartKind::Drive
        | PartKind::ThrottleValve
        | PartKind::Mfc
        | PartKind::GasLine
        | PartKind::Rf
        | PartKind::Match
        | PartKind::MatchCapacitor
        | PartKind::Plasma
        | PartKind::Gauge
        | PartKind::Contactor => true,
    }
}

/// Paint the symbol of `kind`, `size` points wide, filled by `share`.
pub fn paint(
    painter: &Painter,
    centre: Pos2,
    size: f32,
    kind: PartKind,
    share: f32,
    theme: &Theme,
) {
    let device = &theme.color.viewport.device;
    let on = share > 0.0;
    let pen = Pen {
        painter,
        centre,
        half: size / 2.0,
        stroke: Stroke::new(theme.size.focus_width, device.outline),
        fill: device.active,
        empty: device.inactive,
    };
    let fill = if on { pen.fill } else { pen.empty };
    match kind {
        PartKind::Valve => {
            // Off its seat it conducts, however little, and is filled. On its
            // way it is in the colour of what moves.
            let fill = match share {
                s if s <= 0.0 => pen.empty,
                s if s < 1.0 => device.moving,
                _ => pen.fill,
            };
            for side in [-1.0, 1.0] {
                pen.shape(&[(0.0, 0.0), (side, -WAIST), (side, WAIST)], fill);
            }
        }
        PartKind::ThrottleValve => {
            // A vane, across when shut and along the flow when open.
            pen.circle(1.0, pen.empty);
            let vane = Vec2::angled(share * FRAC_PI_2);
            pen.line(&[(-vane.x, -vane.y), (vane.x, vane.y)]);
        }
        PartKind::Pump => {
            // The rotor grows to full speed.
            pen.circle(1.0, pen.empty);
            painter.circle_filled(centre, pen.half * share, pen.fill);
            pen.line(&[(-0.4, 0.92), (-0.9, -0.44)]);
            pen.line(&[(0.4, 0.92), (0.9, -0.44)]);
        }
        PartKind::CryoPump => {
            pen.circle(1.0, fill);
            for n in 0..RAYS {
                let ray = Vec2::angled(TAU * n as f32 / RAYS as f32 + FRAC_PI_2);
                pen.line(&[(0.0, 0.0), (ray.x * 0.65, ray.y * 0.65)]);
            }
        }
        PartKind::Geneva => {
            pen.circle(1.0, pen.empty);
            for n in 0..POCKETS {
                let to = Vec2::angled(TAU * n as f32 / POCKETS as f32) * 0.62;
                painter.circle_stroke(pen.at(to.x, to.y), pen.half * 0.2, pen.stroke);
            }
        }
        PartKind::Drive => {
            // A dome, over the axle that turns it.
            let dome: Vec<(f32, f32)> = (0..=2 * RAYS)
                .map(|n| Vec2::angled(-FRAC_PI_2 * n as f32 / RAYS as f32))
                .map(|v| (v.x, v.y * 0.8 + 0.4))
                .collect();
            pen.shape(&dome, fill);
            pen.line(&[(0.0, 0.4), (0.0, 0.9)]);
        }
        PartKind::Mfc => {
            pen.body(share);
            pen.line(&[(-0.6, 0.0), (0.6, 0.0)]);
            pen.line(&[(0.35, -0.25), (0.6, 0.0), (0.35, 0.25)]);
        }
        PartKind::GasLine => {
            // An arrow into the chamber.
            pen.shape(&[(-1.0, -0.2), (0.3, -0.2), (0.3, 0.2), (-1.0, 0.2)], fill);
            pen.shape(&[(0.3, -0.55), (1.0, 0.0), (0.3, 0.55)], fill);
        }
        PartKind::Rf => {
            pen.circle(1.0, fill);
            let wave: Vec<(f32, f32)> = (0..=2 * RAYS)
                .map(|n| n as f32 / RAYS as f32 - 1.0)
                .map(|x| (x * 0.65, -(x * TAU / 2.0).sin() * 0.35))
                .collect();
            pen.line(&wave);
        }
        PartKind::Match => {
            // A coil's three turns in a box.
            pen.body(0.0);
            pen.line(&[(-1.0, 0.0), (-0.6, 0.0)]);
            for x in [-0.4, 0.0, 0.4] {
                painter.circle_stroke(pen.at(x, 0.0), pen.half * 0.2, pen.stroke);
            }
            pen.line(&[(0.6, 0.0), (1.0, 0.0)]);
        }
        PartKind::MatchCapacitor => {
            // Two plates, and under them where it is on its way.
            pen.line(&[(-1.0, -0.3), (-0.15, -0.3)]);
            pen.line(&[(-0.15, -0.8), (-0.15, 0.2)]);
            pen.line(&[(0.15, -0.8), (0.15, 0.2)]);
            pen.line(&[(0.15, -0.3), (1.0, -0.3)]);
            pen.line(&[(-0.9, 0.7), (0.9, 0.7)]);
            let at = pen.at(share * 1.8 - 0.9, 0.7);
            painter.circle(at, pen.half * 0.16, pen.fill, pen.stroke);
        }
        PartKind::Plasma => {
            let glow = Rect::from_two_pos(pen.at(-1.0, -0.55), pen.at(1.0, 0.55));
            painter.add(egui::epaint::EllipseShape {
                center: glow.center(),
                radius: glow.size() / 2.0,
                fill,
                stroke: pen.stroke,
                angle: 0.0,
            });
        }
        PartKind::Gauge => {
            pen.circle(0.8, pen.empty);
            pen.line(&[(0.0, 0.0), (0.4, -0.4)]);
            pen.line(&[(0.0, 0.8), (0.0, 1.0)]);
        }
        PartKind::Contactor => {
            pen.body(0.0);
            let raised = (1.0 - share) * 0.45;
            pen.line(&[(-1.0, 0.0), (-0.4, 0.0)]);
            pen.line(&[(-0.4, -raised), (0.4, 0.0)]);
            pen.line(&[(0.4, 0.0), (1.0, 0.0)]);
        }
        PartKind::Chamber | PartKind::Instrument | PartKind::Actuator | PartKind::Link => {
            pen.body(share);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kinds with only the plain box. A new kind is added to
    /// `has_symbol` or it does not compile, and here if it has none.
    #[test]
    fn these_kinds_have_only_the_plain_box() {
        use PartKind as K;
        let all = [
            K::Chamber,
            K::Valve,
            K::Pump,
            K::CryoPump,
            K::Geneva,
            K::Drive,
            K::ThrottleValve,
            K::Mfc,
            K::GasLine,
            K::Rf,
            K::Match,
            K::MatchCapacitor,
            K::Plasma,
            K::Gauge,
            K::Contactor,
            K::Instrument,
            K::Actuator,
            K::Link,
        ];
        let plain: Vec<_> = all.into_iter().filter(|k| !has_symbol(*k)).collect();
        assert_eq!(plain, [K::Chamber, K::Instrument, K::Actuator, K::Link]);
    }
}
