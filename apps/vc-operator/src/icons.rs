//! Device icons, drawn from theme tokens so they scale and follow the
//! theme. State shows in shape as well as colour.

use eframe::egui::{Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use vc_api::{DeviceDescription, DeviceKind, DeviceStatus};
use vc_device::{TwoPositionState, ValveState};
use vc_theme::Theme;

/// How a two-position device looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// In its active position: an open bowtie.
    Active,
    /// In its inactive position: a bowtie with the inactive fill.
    Inactive,
    /// Moving toward active: the leading half filled.
    Rising,
    /// Moving toward inactive: the other half filled.
    Falling,
    /// A cross over the bowtie.
    Fault,
}

/// The look of a device in `status`.
pub fn look(status: &DeviceStatus) -> Look {
    match status {
        DeviceStatus::Valve(s) => match s.state {
            ValveState::Open => Look::Active,
            ValveState::Closed => Look::Inactive,
            ValveState::Opening => Look::Rising,
            ValveState::Closing => Look::Falling,
            ValveState::Fault => Look::Fault,
        },
        DeviceStatus::TwoPosition(s) => match s.state {
            TwoPositionState::Actuated => Look::Active,
            TwoPositionState::Rest => Look::Inactive,
            TwoPositionState::Actuating => Look::Rising,
            TwoPositionState::Returning => Look::Falling,
            TwoPositionState::Fault => Look::Fault,
        },
    }
}

/// A valve missing a position switch: its position is assumed, not sensed.
pub fn position_assumed(info: &DeviceDescription) -> bool {
    let has = |role: &str| info.signals.iter().any(|(r, _)| r == role);
    match info.kind {
        DeviceKind::Valve => !(has("open_input") && has("closed_input")),
        DeviceKind::TwoPosition => !(has("rest_input") && has("actuated_input")),
    }
}

/// Height of the bowtie as a share of its width.
const WAIST: f32 = 0.6;
/// Half the length of the fault cross, as a share of half the size.
const CROSS: f32 = 0.8;
/// The "assumed" marker's radius, as a share of the size.
const MARKER: f32 = 0.12;

/// Rotate `v` by a whole number of quarter turns, clockwise on screen.
fn turn(v: Vec2, degrees: u16) -> Vec2 {
    match degrees {
        90 => Vec2::new(-v.y, v.x),
        180 => -v,
        270 => Vec2::new(v.y, -v.x),
        _ => v,
    }
}

/// Paint a two-position icon of `size` points centred on `center`.
pub fn paint(
    painter: &Painter,
    center: Pos2,
    size: f32,
    rotate: u16,
    look: Look,
    assumed: bool,
    theme: &Theme,
) {
    let device = &theme.color.viewport.device;
    let h = size / 2.0;
    let at = |x: f32, y: f32| center + turn(Vec2::new(x * h, y * h), rotate);
    let (outline, left, right) = match look {
        Look::Active => (device.outline, device.active, device.active),
        Look::Inactive => (device.outline, device.inactive, device.inactive),
        Look::Rising => (device.moving, device.moving, device.inactive),
        Look::Falling => (device.moving, device.inactive, device.moving),
        Look::Fault => (device.fault, device.inactive, device.inactive),
    };
    let stroke = Stroke::new(theme.size.focus_width, outline);
    painter.add(Shape::convex_polygon(
        vec![at(-1.0, -WAIST), at(0.0, 0.0), at(-1.0, WAIST)],
        left,
        stroke,
    ));
    painter.add(Shape::convex_polygon(
        vec![at(1.0, -WAIST), at(1.0, WAIST), at(0.0, 0.0)],
        right,
        stroke,
    ));
    if look == Look::Fault {
        painter.line_segment([at(-CROSS, -CROSS), at(CROSS, CROSS)], stroke);
        painter.line_segment([at(-CROSS, CROSS), at(CROSS, -CROSS)], stroke);
    }
    if assumed {
        // Not rotated: it marks the icon, not the flow.
        let ring = center + Vec2::new(h, -h);
        painter.circle_stroke(
            ring,
            size * MARKER,
            Stroke::new(theme.size.border_width, device.outline),
        );
    }
}

/// The selection frame around an icon.
pub fn paint_selection(painter: &Painter, rect: Rect, theme: &Theme) {
    painter.rect_stroke(
        rect,
        theme.radius.m,
        Stroke::new(theme.size.focus_width, theme.color.viewport.device.selected),
        StrokeKind::Outside,
    );
}

/// The dotted frame around an icon under the pointer.
pub fn paint_hover(painter: &Painter, rect: Rect, theme: &Theme) {
    let frame = rect.expand(theme.size.focus_width / 2.0);
    let path = [
        frame.left_top(),
        frame.right_top(),
        frame.right_bottom(),
        frame.left_bottom(),
        frame.left_top(),
    ];
    painter.extend(Shape::dotted_line(
        &path,
        theme.color.viewport.device.selected,
        theme.space.s,
        theme.size.focus_width / 2.0,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_turns_are_exact() {
        let v = Vec2::new(1.0, 0.0);
        assert_eq!(turn(v, 0), v);
        assert_eq!(turn(v, 90), Vec2::new(0.0, 1.0));
        assert_eq!(turn(v, 180), Vec2::new(-1.0, 0.0));
        assert_eq!(turn(v, 270), Vec2::new(0.0, -1.0));
    }
}
