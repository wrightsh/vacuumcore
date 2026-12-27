//! Device icons, drawn from theme tokens so they scale and follow the
//! theme. State shows in shape as well as colour.

use eframe::egui::{Align2, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use vc_api::{DeviceDescription, DeviceKind, DeviceStatus, InterlockStatus};
use vc_device::{
    ContactorState, CryoState, DriveState, GaugeState, GenevaState, GenevaStatus, MfcState,
    RfMatchState, RfState, TemperatureState, TemperatureStatus, ThrottleValveState,
    ThrottleValveStatus, TurboState, TwoPositionState, ValveState,
};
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
///
/// A gauge, an MFC, a turbo pump, an RF generator, a throttle valve, a
/// temperature controller, a contactor, an RF match, a cryo pump, a Geneva
/// indexer, and a rotation drive have their own icons and never reach this.
pub fn look(status: &DeviceStatus) -> Look {
    match status {
        DeviceStatus::Gauge(_)
        | DeviceStatus::Mfc(_)
        | DeviceStatus::TurboPump(_)
        | DeviceStatus::RfGenerator(_)
        | DeviceStatus::ThrottleValve(_)
        | DeviceStatus::TemperatureController(_)
        | DeviceStatus::Contactor(_)
        | DeviceStatus::RfMatch(_)
        | DeviceStatus::CryoPump(_)
        | DeviceStatus::GenevaIndexer(_)
        | DeviceStatus::RotationDrive(_) => Look::Inactive,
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

/// A valve missing a position switch, or a contactor with no auxiliary
/// contact: its position is assumed, not sensed.
pub fn position_assumed(info: &DeviceDescription) -> bool {
    let has = |role: &str| info.signals.iter().any(|(r, _)| r == role);
    match info.kind {
        DeviceKind::Valve => !(has("open_input") && has("closed_input")),
        DeviceKind::TwoPosition => !(has("rest_input") && has("actuated_input")),
        DeviceKind::Contactor => !has("contact_input"),
        DeviceKind::Gauge
        | DeviceKind::Mfc
        | DeviceKind::TurboPump
        | DeviceKind::RfGenerator
        | DeviceKind::ThrottleValve
        | DeviceKind::TemperatureController
        | DeviceKind::RfMatch
        | DeviceKind::CryoPump
        | DeviceKind::GenevaIndexer
        | DeviceKind::RotationDrive => false,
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

/// How many segments draw one rounded corner of the bowtie.
const CORNER_SEGMENTS: usize = 6;

/// The left half of a bowtie whose half width is `h`, from its centre, with
/// its two outer corners rounded by `radius`. The point at the centre stays
/// sharp, so the halves still meet there.
fn half_bowtie(h: f32, radius: f32) -> Vec<Vec2> {
    use std::f32::consts::PI;
    // The angle at an outer corner, between the end and the slanted edge.
    let corner = 1f32.atan2(WAIST);
    let half = (corner / 2.0).tan();
    // Two corners share the end, so each has at most half of it.
    let radius = radius.clamp(0.0, h * WAIST * half);
    let middle = Vec2::new(radius - h, radius / half - h * WAIST);
    let mut points = vec![Vec2::ZERO];
    // From the slanted edge round to the end; then the same, mirrored.
    let arc: Vec<Vec2> = (0..=CORNER_SEGMENTS)
        .map(|i| {
            let share = i as f32 / CORNER_SEGMENTS as f32;
            middle + Vec2::angled(-corner - (PI - corner) * share) * radius
        })
        .collect();
    points.extend(&arc);
    points.extend(arc.iter().rev().map(|p| Vec2::new(p.x, -p.y)));
    points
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
    let half = half_bowtie(h, theme.radius.s);
    for (side, fill) in [(1.0, left), (-1.0, right)] {
        // The other half is this one turned about the centre.
        let points = half.iter().map(|p| center + turn(*p * side, rotate));
        painter.add(Shape::convex_polygon(points.collect(), fill, stroke));
    }
    if look == Look::Fault {
        painter.line_segment([at(-CROSS, -CROSS), at(CROSS, CROSS)], stroke);
        painter.line_segment([at(-CROSS, CROSS), at(CROSS, -CROSS)], stroke);
    }
    if assumed {
        paint_assumed(painter, center, size, theme);
    }
}

/// The ring that marks a position nothing senses. Not rotated: it marks the
/// icon, not the flow.
fn paint_assumed(painter: &Painter, center: Pos2, size: f32, theme: &Theme) {
    let h = size / 2.0;
    let outline = theme.color.viewport.device.outline;
    painter.circle_stroke(
        center + Vec2::new(h, -h),
        size * MARKER,
        Stroke::new(theme.size.border_width, outline),
    );
}

/// A contactor's two terminals, as far from the centre as this, its lines
/// out to the edge, and how high its blade stands when open, as shares of
/// half the size. The proportions are those of the user's own switch.
const TERMINAL: f32 = 0.4;
const TERMINAL_DOT: f32 = 0.1;
const BLADE_OPEN: f32 = 0.55;

/// Paint a contactor (D182): a switch in a square, its blade across when on
/// and raised when off. On has the active fill, off the inactive one;
/// switching has the outline in the moving colour and the blade half way;
/// fault a cross. With no auxiliary contact it has the "assumed" ring.
pub fn paint_contactor(
    painter: &Painter,
    center: Pos2,
    size: f32,
    rotate: u16,
    state: ContactorState,
    assumed: bool,
    theme: &Theme,
) {
    use ContactorState as S;
    let device = &theme.color.viewport.device;
    let h = size / 2.0;
    let at = |x: f32, y: f32| center + turn(Vec2::new(x * h, y * h), rotate);
    let (outline, fill, raised) = match state {
        S::Off => (device.outline, device.inactive, BLADE_OPEN),
        S::SwitchingOn | S::SwitchingOff => (device.moving, device.inactive, BLADE_OPEN / 2.0),
        S::On => (device.outline, device.active, 0.0),
        S::Fault => (device.fault, device.inactive, BLADE_OPEN),
    };
    let stroke = Stroke::new(theme.size.focus_width, outline);
    let body = Rect::from_center_size(center, Vec2::splat(size * BODY_SQUARE));
    painter.rect(body, theme.radius.s, fill, stroke, StrokeKind::Middle);
    painter.line_segment([at(-1.0, 0.0), at(-TERMINAL, 0.0)], stroke);
    painter.line_segment([at(TERMINAL, 0.0), at(1.0, 0.0)], stroke);
    painter.line_segment([at(TERMINAL, 0.0), at(-TERMINAL, -raised)], stroke);
    for x in [-TERMINAL, TERMINAL] {
        painter.circle_filled(at(x, 0.0), h * TERMINAL_DOT, outline);
    }
    if state == S::Fault {
        let cross = CROSS * BODY_SQUARE;
        painter.line_segment([at(-cross, -cross), at(cross, cross)], stroke);
        painter.line_segment([at(-cross, cross), at(cross, -cross)], stroke);
    }
    if assumed {
        paint_assumed(painter, center, size, theme);
    }
}

/// An MFC's body: half its height as a share of half its width.
const BODY: f32 = 0.6;
/// How far an MFC's flow arrow reaches from the centre, and the size of its
/// head, as shares of half the width.
const ARROW: f32 = 0.6;
const HEAD: f32 = 0.25;

/// Paint an MFC: a box with a flow arrow along `rotate`. Idle has the
/// inactive fill; controlling the active fill; settling an outline and
/// arrow in the moving colour; fault a cross.
pub fn paint_mfc(
    painter: &Painter,
    center: Pos2,
    size: f32,
    rotate: u16,
    state: MfcState,
    theme: &Theme,
) {
    let device = &theme.color.viewport.device;
    let h = size / 2.0;
    let at = |x: f32, y: f32| center + turn(Vec2::new(x * h, y * h), rotate);
    let (outline, fill) = match state {
        MfcState::Idle => (device.outline, device.inactive),
        MfcState::Settling => (device.moving, device.inactive),
        MfcState::Controlling => (device.outline, device.active),
        MfcState::Fault => (device.fault, device.inactive),
    };
    let stroke = Stroke::new(theme.size.focus_width, outline);
    let body = Rect::from_two_pos(at(-1.0, -BODY), at(1.0, BODY));
    painter.rect(body, theme.radius.s, fill, stroke, StrokeKind::Middle);
    let tip = at(ARROW, 0.0);
    painter.line_segment([at(-ARROW, 0.0), tip], stroke);
    painter.add(Shape::line(
        vec![at(ARROW - HEAD, -HEAD), tip, at(ARROW - HEAD, HEAD)],
        stroke,
    ));
    if state == MfcState::Fault {
        painter.line_segment([at(-CROSS, -CROSS), at(CROSS, CROSS)], stroke);
        painter.line_segment([at(-CROSS, CROSS), at(CROSS, -CROSS)], stroke);
    }
}

/// A turbo pump's lines, after the OpenToolController turbo pump icon: a
/// line on each side from low on the circle up to its side, and two
/// circles at the centre. Points are shares of the radius from the centre;
/// both ends are on the circle.
const FOOT_X: f32 = 0.3976;
const FOOT_Y: f32 = 0.9174;
const SHOULDER_X: f32 = 0.8988;
const SHOULDER_Y: f32 = -0.4385;
const FOOT: Vec2 = Vec2::new(FOOT_X, FOOT_Y);
const SHOULDER: Vec2 = Vec2::new(SHOULDER_X, SHOULDER_Y);
const ROTOR: f32 = 0.432;
const HUB: f32 = 0.192;

/// Paint a turbo pump: a circle with its two side lines and two circles at
/// the centre. Stopped has the inactive fill; at speed the active fill;
/// accelerating fills the rotor circle and decelerating leaves it hollow,
/// both in the moving colour; fault adds a cross.
pub fn paint_turbo(
    painter: &Painter,
    center: Pos2,
    size: f32,
    rotate: u16,
    state: TurboState,
    theme: &Theme,
) {
    let device = &theme.color.viewport.device;
    let r = size / 2.0;
    let at = |v: Vec2| center + turn(v * r, rotate);
    let (outline, fill, rotor) = match state {
        TurboState::Stopped => (device.outline, device.inactive, device.inactive),
        TurboState::Accelerating => (device.moving, device.inactive, device.moving),
        TurboState::AtSpeed => (device.outline, device.active, device.active),
        TurboState::Decelerating => (device.moving, device.inactive, device.inactive),
        TurboState::Fault => (device.fault, device.inactive, device.inactive),
    };
    let stroke = Stroke::new(theme.size.focus_width, outline);
    painter.circle(center, r, fill, stroke);
    let mirror = |v: Vec2| Vec2::new(-v.x, v.y);
    painter.line_segment([at(FOOT), at(SHOULDER)], stroke);
    painter.line_segment([at(mirror(FOOT)), at(mirror(SHOULDER))], stroke);
    painter.circle(center, r * ROTOR, rotor, stroke);
    painter.circle(center, r * HUB, fill, stroke);
    if state == TurboState::Fault {
        let cross = Vec2::splat(CROSS);
        painter.line_segment([at(-cross), at(cross)], stroke);
        painter.line_segment([at(mirror(cross)), at(-mirror(cross))], stroke);
    }
}

/// A cryo pump's lines, after the OpenToolController cryo pump icon: a turbo
/// pump's side lines, a line across low in the circle, and a snowflake above
/// it. Shares of the radius: the line's height and half length; the flake's
/// centre, its hexagon, the ends of its arms, and where on an arm its side
/// branches begin and how long they are. The branches are further out than
/// that icon's, which run together at the size of the canvas.
const BASE_Y: f32 = 0.4587;
const BASE_X: f32 = 0.5598;
const FLAKE_Y: f32 = -0.2119;
const FLAKE_HEXAGON: f32 = 0.22;
const FLAKE_ARM: f32 = 0.56;
const FLAKE_FORK: f32 = 0.38;
const FLAKE_BRANCH: f32 = 0.17;

/// Paint a cryo pump. Off has the inactive fill and only the hexagon of the
/// snowflake; cooling adds its arms, in the moving colour; cold is the whole
/// snowflake on the active fill; fault is the hexagon under a cross.
pub fn paint_cryo(
    painter: &Painter,
    center: Pos2,
    size: f32,
    rotate: u16,
    state: CryoState,
    theme: &Theme,
) {
    use std::f32::consts::FRAC_PI_3;
    let device = &theme.color.viewport.device;
    let r = size / 2.0;
    let (outline, fill) = match state {
        CryoState::Off => (device.outline, device.inactive),
        CryoState::Cooling => (device.moving, device.inactive),
        CryoState::Cold => (device.outline, device.active),
        CryoState::Fault => (device.fault, device.inactive),
    };
    let stroke = Stroke::new(theme.size.focus_width, outline);
    painter.circle(center, r, fill, stroke);
    let line = |a: Vec2, b: Vec2| {
        let at = |v: Vec2| center + turn(v * r, rotate);
        painter.line_segment([at(a), at(b)], stroke);
    };
    let mirror = |v: Vec2| Vec2::new(-v.x, v.y);
    let base = Vec2::new(BASE_X, BASE_Y);
    line(FOOT, SHOULDER);
    line(mirror(FOOT), mirror(SHOULDER));
    line(mirror(base), base);

    let middle = Vec2::Y * FLAKE_Y;
    for n in 0..6u8 {
        // One corner straight up.
        let out = f32::from(n) * FRAC_PI_3 - std::f32::consts::FRAC_PI_2;
        let corner = middle + Vec2::angled(out) * FLAKE_HEXAGON;
        line(
            corner,
            middle + Vec2::angled(out + FRAC_PI_3) * FLAKE_HEXAGON,
        );
        if matches!(state, CryoState::Cooling | CryoState::Cold) {
            line(corner, middle + Vec2::angled(out) * FLAKE_ARM);
        }
        if state == CryoState::Cold {
            let fork = middle + Vec2::angled(out) * FLAKE_FORK;
            for side in [-FRAC_PI_3, FRAC_PI_3] {
                line(fork, fork + Vec2::angled(out + side) * FLAKE_BRANCH);
            }
        }
    }
    if state == CryoState::Fault {
        let cross = Vec2::splat(CROSS);
        line(-cross, cross);
        line(mirror(cross), -mirror(cross));
    }
}

/// The icon of `kind` takes any width and height (D211): what it stands for
/// is as wide as it is. The others keep their shape.
pub fn stretches(kind: DeviceKind) -> bool {
    matches!(kind, DeviceKind::GenevaIndexer | DeviceKind::RotationDrive)
}

/// Half the width and height that an icon which [`stretches`] fills, along
/// its own axes: of `extent`, which is as seen on the screen, or its usual
/// share of `size`.
pub fn half_of(kind: DeviceKind, size: f32, extent: Option<Vec2>, rotate: u16) -> Vec2 {
    let share = match kind {
        DeviceKind::GenevaIndexer => BLOCK_SHARE,
        _ => DOME_SHARE,
    };
    match extent {
        None => Vec2::new(size, size * share) / 2.0,
        Some(e) if matches!(rotate, 90 | 270) => Vec2::new(e.y, e.x) / 2.0,
        Some(e) => e / 2.0,
    }
}

/// A crucible, after the OpenToolController crucible icon: a block with one
/// pocket open at its top. How high the block is for its width, unless it is
/// given a size; and, as shares of half its width and half its height, the
/// pocket's half width at its mouth and its floor, and where that floor is.
const BLOCK_SHARE: f32 = 0.5;
const MOUTH_X: f32 = 0.55;
const FLOOR_X: f32 = 0.4;
const FLOOR_Y: f32 = 0.5;
/// The number's height, as a share of the width of an icon that is not
/// stretched.
const POCKET_NUMBER: f32 = 0.3;
/// The arrow of a move, in the middle of the pocket: its half length, and its
/// head's length and half height, as shares of half that width. The head is
/// wider than a right angle: egui cuts the corner off a sharper one.
const TURN_X: f32 = 0.25;
const TURN_HEAD: f32 = 0.13;
const TURN_BARB: f32 = 0.16;

/// Paint a Geneva indexer as a crucible seen from the side, `half` its width
/// and height. At a pocket, that pocket has the active fill and its number;
/// moving, an arrow in the moving colour, to the left while it turns back; not
/// knowing where it is, the pocket is empty; fault adds a cross.
pub fn paint_geneva(
    painter: &Painter,
    center: Pos2,
    half: Vec2,
    rotate: u16,
    status: &GenevaStatus,
    theme: &Theme,
) {
    let device = &theme.color.viewport.device;
    let at = |x: f32, y: f32| center + turn(Vec2::new(x, y) * half, rotate);
    // What is written in the pocket keeps its shape: the largest that fits.
    let h = half.x.min(half.y / BLOCK_SHARE);
    let pocket_at = at(0.0, (FLOOR_Y - 1.0) / 2.0);
    let (outline, pocket) = match status.state {
        GenevaState::Unknown => (device.outline, device.inactive),
        GenevaState::Moving => (device.moving, device.inactive),
        GenevaState::AtPosition => (device.outline, device.active),
        GenevaState::Fault => (device.fault, device.inactive),
    };
    let stroke = Stroke::new(theme.size.focus_width, outline);
    let polygon = |points: Vec<Pos2>, fill| {
        painter.add(Shape::convex_polygon(points, fill, stroke));
    };
    polygon(
        vec![at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)],
        device.inactive,
    );
    polygon(
        vec![
            at(-MOUTH_X, -1.0),
            at(MOUTH_X, -1.0),
            at(FLOOR_X, FLOOR_Y),
            at(-FLOOR_X, FLOOR_Y),
        ],
        pocket,
    );
    match (status.state, status.pocket) {
        (GenevaState::Moving, _) => {
            let way = if status.reverse { -1.0 } else { 1.0 };
            let from = |x: f32, y: f32| pocket_at + turn(Vec2::new(x * way, y) * h, rotate);
            let tip = from(TURN_X, 0.0);
            painter.line_segment([from(-TURN_X, 0.0), tip], stroke);
            let back = TURN_X - TURN_HEAD;
            // One line through the tip, so that its corner is joined.
            painter.line(
                vec![from(back, -TURN_BARB), tip, from(back, TURN_BARB)],
                stroke,
            );
        }
        (GenevaState::AtPosition, Some(pocket)) => {
            painter.text(
                pocket_at,
                Align2::CENTER_CENTER,
                pocket,
                FontId::proportional(h * 2.0 * POCKET_NUMBER),
                outline,
            );
        }
        (GenevaState::Fault, _) => {
            painter.line_segment([at(-CROSS, -1.0), at(CROSS, 1.0)], stroke);
            painter.line_segment([at(-CROSS, 1.0), at(CROSS, -1.0)], stroke);
        }
        _ => {}
    }
}

/// A dome seen from the side, after the OpenToolController dome icon: how high
/// it is for its width, unless it is given a size.
const DOME_SHARE: f32 = 0.375;
const DOME_SEGMENTS: u8 = 48;
/// The marks of its turning, each from and to a place along x, at a height, as
/// shares of half its width and half its height.
const DOME_MARKS: [(f32, f32, f32); 3] =
    [(-0.05, 0.3, -0.47), (-0.3, 0.1, -0.07), (0.0, 0.45, 0.33)];
/// The dot that stands for its sensor, on the rim: a share of half the icon's
/// usual width, however wide the dome is.
const DOME_SENSOR: f32 = 0.14;

/// Paint a rotation drive as a dome, `half` its width and height; `size` is
/// the usual icon's. Its marks show while it is told to turn; at speed it has
/// the active fill, and until then, and while it stops, the moving colour.
/// Parking and parked have the sensor on the rim, filled once it is parked.
/// Fault adds a cross.
pub fn paint_drive(
    painter: &Painter,
    center: Pos2,
    size: f32,
    half: Vec2,
    rotate: u16,
    state: DriveState,
    theme: &Theme,
) {
    use DriveState as S;
    let device = &theme.color.viewport.device;
    let at = |x: f32, y: f32| center + turn(Vec2::new(x, y) * half, rotate);
    let (outline, fill) = match state {
        S::Stopped | S::Parked => (device.outline, device.inactive),
        S::Starting | S::Stopping | S::Parking => (device.moving, device.inactive),
        S::Running => (device.outline, device.active),
        S::Fault => (device.fault, device.inactive),
    };
    let stroke = Stroke::new(theme.size.focus_width, outline);
    let rim = (0..=DOME_SEGMENTS).map(|n| {
        let angle = std::f32::consts::PI * f32::from(n) / f32::from(DOME_SEGMENTS);
        at(-angle.cos(), 1.0 - 2.0 * angle.sin())
    });
    painter.add(Shape::convex_polygon(rim.collect(), fill, stroke));
    if matches!(state, S::Starting | S::Running | S::Parking) {
        for (from, to, y) in DOME_MARKS {
            painter.line_segment([at(from, y), at(to, y)], stroke);
        }
    }
    if matches!(state, S::Parking | S::Parked) {
        let dot = if state == S::Parked {
            device.active
        } else {
            device.inactive
        };
        painter.circle(at(0.0, 1.0), size / 2.0 * DOME_SENSOR, dot, stroke);
    }
    if state == S::Fault {
        painter.line_segment([at(-CROSS, -1.0), at(CROSS, 1.0)], stroke);
        painter.line_segment([at(-CROSS, 1.0), at(CROSS, -1.0)], stroke);
    }
}

/// A throttle valve's body: half its side as a share of half the icon;
/// its vane's half length; and the pivot's radius.
const BODY_SQUARE: f32 = 0.8;
const VANE: f32 = 0.65;
const PIVOT: f32 = 0.14;

/// Where a throttle valve's vane points, in the icon's own frame with the
/// flow along x, as a unit vector: across the flow (0, 1) when shut,
/// along it (1, 0) when open, and turned by the share it is open in
/// between. With no position reading it follows the state: open when
/// Open, shut otherwise.
pub fn vane(status: &ThrottleValveStatus) -> Vec2 {
    let open = match (status.position, status.state) {
        (Some(p), _) if p.is_finite() => p.clamp(0.0, 100.0) / 100.0,
        (_, ThrottleValveState::Open) => 1.0,
        _ => 0.0,
    };
    let angle = open * std::f32::consts::FRAC_PI_2;
    Vec2::new(angle.sin(), angle.cos())
}

/// Paint a throttle valve (D124): a square with a vane through its
/// centre that turns with the position, across the flow when shut and
/// along it when open. Idle and shut have the inactive fill; open and
/// controlling the active fill; moving and settling the outline in the
/// moving colour; fault a cross. While it controls (VacuumCore holding a
/// pressure) the pivot is filled; otherwise it is hollow.
pub fn paint_throttle_valve(
    painter: &Painter,
    center: Pos2,
    size: f32,
    rotate: u16,
    status: &ThrottleValveStatus,
    theme: &Theme,
) {
    use ThrottleValveState as S;
    let device = &theme.color.viewport.device;
    let h = size / 2.0;
    let at = |v: Vec2| center + turn(v * h, rotate);
    let (outline, fill) = match status.state {
        S::Idle | S::Closed => (device.outline, device.inactive),
        S::Opening | S::Closing | S::Settling => (device.moving, device.inactive),
        S::Open | S::Controlling => (device.outline, device.active),
        S::Fault => (device.fault, device.inactive),
    };
    let stroke = Stroke::new(theme.size.focus_width, outline);
    let body = Rect::from_center_size(center, Vec2::splat(size * BODY_SQUARE));
    painter.rect(body, theme.radius.s, fill, stroke, StrokeKind::Middle);
    let vane = vane(status) * VANE;
    painter.line_segment([at(-vane), at(vane)], stroke);
    let pivot = if status.state == S::Controlling {
        outline
    } else {
        fill
    };
    painter.circle(center, h * PIVOT, pivot, stroke);
    if status.state == S::Fault {
        let cross = Vec2::splat(CROSS * BODY_SQUARE);
        let mirror = Vec2::new(-cross.x, cross.y);
        painter.line_segment([at(-cross), at(cross)], stroke);
        painter.line_segment([at(-mirror), at(mirror)], stroke);
    }
}

/// A heater's waves: where each begins above the plate and how tall it is,
/// how far it sways, and how far the outer ones are from the middle, as
/// shares of half the size.
const HEAT_BASE: f32 = 0.3;
const HEAT_HEIGHT: f32 = 0.8;
const HEAT_SWAY: f32 = 0.1;
const HEAT_APART: f32 = 0.42;
const HEAT_STEPS: u16 = 12;
/// The plate's half length and its place below the centre.
const PLATE: f32 = 0.6;
const PLATE_AT: f32 = 0.5;

/// Paint a temperature controller (Goal 17), after the user's own infrared
/// heater: a square with a plate, and waves of heat rising from it while the
/// controller is told to run. Off has the inactive fill; at temperature the
/// active fill; settling the outline in the moving colour; fault a cross.
pub fn paint_temperature(
    painter: &Painter,
    center: Pos2,
    size: f32,
    rotate: u16,
    status: &TemperatureStatus,
    theme: &Theme,
) {
    use TemperatureState as S;
    let device = &theme.color.viewport.device;
    let h = size / 2.0;
    let at = |x: f32, y: f32| center + turn(Vec2::new(x * h, y * h), rotate);
    let (outline, fill) = match status.state {
        S::Off => (device.outline, device.inactive),
        S::Settling => (device.moving, device.inactive),
        S::AtTemperature => (device.outline, device.active),
        S::Fault => (device.fault, device.inactive),
    };
    let stroke = Stroke::new(theme.size.focus_width, outline);
    let body = Rect::from_center_size(center, Vec2::splat(size * BODY_SQUARE));
    painter.rect(body, theme.radius.s, fill, stroke, StrokeKind::Middle);
    painter.line_segment([at(-PLATE, PLATE_AT), at(PLATE, PLATE_AT)], stroke);
    if status.run {
        for x in [-HEAT_APART, 0.0, HEAT_APART] {
            let wave = (0..=HEAT_STEPS).map(|n| {
                let t = f32::from(n) / f32::from(HEAT_STEPS);
                let sway = (t * std::f32::consts::TAU).sin() * HEAT_SWAY;
                at(x + sway, HEAT_BASE - t * HEAT_HEIGHT)
            });
            painter.add(Shape::line(wave.collect(), stroke));
        }
    }
    if status.state == S::Fault {
        let cross = CROSS * BODY_SQUARE;
        painter.line_segment([at(-cross, -cross), at(cross, cross)], stroke);
        painter.line_segment([at(-cross, cross), at(cross, -cross)], stroke);
    }
}

/// An RF generator's sine: how far it reaches from the centre across and
/// up, as shares of the radius, and how many segments draw it.
const WAVE_WIDTH: f32 = 0.6;
const WAVE_HEIGHT: f32 = 0.35;
const WAVE_STEPS: u16 = 24;

/// Paint an RF generator: the AC source symbol, a circle with one cycle of
/// a sine. Off has the inactive fill; on the active fill; ramping the
/// outline and sine in the moving colour; fault a cross.
pub fn paint_rf(
    painter: &Painter,
    center: Pos2,
    size: f32,
    rotate: u16,
    state: RfState,
    theme: &Theme,
) {
    let device = &theme.color.viewport.device;
    let r = size / 2.0;
    let at = |x: f32, y: f32| center + turn(Vec2::new(x * r, y * r), rotate);
    let (outline, fill) = match state {
        RfState::Off => (device.outline, device.inactive),
        RfState::Ramping => (device.moving, device.inactive),
        RfState::On => (device.outline, device.active),
        RfState::Fault => (device.fault, device.inactive),
    };
    let stroke = Stroke::new(theme.size.focus_width, outline);
    painter.circle(center, r, fill, stroke);
    let wave = (0..=WAVE_STEPS)
        .map(|n| {
            let t = f32::from(n) / f32::from(WAVE_STEPS);
            let x = (t * 2.0 - 1.0) * WAVE_WIDTH;
            let y = -(t * std::f32::consts::TAU).sin() * WAVE_HEIGHT;
            at(x, y)
        })
        .collect();
    painter.add(Shape::line(wave, stroke));
    if state == RfState::Fault {
        painter.line_segment([at(-CROSS, -CROSS), at(CROSS, CROSS)], stroke);
        painter.line_segment([at(-CROSS, CROSS), at(CROSS, -CROSS)], stroke);
    }
}

/// Half the width and height of a match's box, as shares of half its size.
const BOX: (f32, f32) = (1.0, 0.8);
/// How far a match's two capacitors are from its centre, and half the length
/// of their plates, as shares of half its size.
const CAPACITOR: (f32, f32) = (0.45, 0.3);
/// Half the gap between a capacitor's plates.
const GAP: f32 = 0.12;
/// Half the length of a capacitor with its leads.
const LEADS: f32 = 0.55;
/// How far the stroke of a variable capacitor reaches from its centre.
const VARIES: f32 = 0.38;

/// Paint an RF match: a rounded box with its two variable capacitors. Auto, where it
/// works by itself, has the active fill; holding the manual fill; moving the
/// outline in the moving colour; fault a cross (D196).
pub fn paint_match(
    painter: &Painter,
    center: Pos2,
    size: f32,
    rotate: u16,
    state: RfMatchState,
    theme: &Theme,
) {
    let device = &theme.color.viewport.device;
    let r = size / 2.0;
    let at = |x: f32, y: f32| center + turn(Vec2::new(x * r, y * r), rotate);
    let (outline, fill) = match state {
        RfMatchState::Auto => (device.outline, device.active),
        RfMatchState::Moving => (device.moving, device.inactive),
        RfMatchState::Holding => (device.outline, device.manual),
        RfMatchState::Fault => (device.fault, device.inactive),
    };
    let stroke = Stroke::new(theme.size.focus_width, outline);
    let (w, h) = BOX;
    let body = Rect::from_two_pos(at(-w, -h), at(w, h));
    painter.rect(body, theme.radius.s, fill, stroke, StrokeKind::Middle);
    if state == RfMatchState::Fault {
        // Inside the rounded corners, as on a throttle valve.
        let (x, y) = (w * CROSS, h * CROSS);
        painter.line_segment([at(-x, -y), at(x, y)], stroke);
        painter.line_segment([at(-x, y), at(x, -y)], stroke);
        return;
    }
    // The outline's colour is lost on a filled box.
    let mark = match state {
        RfMatchState::Auto | RfMatchState::Holding => device.inactive,
        RfMatchState::Moving | RfMatchState::Fault => outline,
    };
    let stroke = Stroke::new(theme.size.focus_width, mark);
    let (apart, plate) = CAPACITOR;
    for x in [-apart, apart] {
        for side in [-1.0, 1.0] {
            let y = GAP * side;
            painter.line_segment([at(x - plate, y), at(x + plate, y)], stroke);
            painter.line_segment([at(x, y), at(x, LEADS * side)], stroke);
        }
        painter.line_segment([at(x - VARIES, VARIES), at(x + VARIES, -VARIES)], stroke);
    }
}

/// How far a gauge's marks reach from its centre, as a share of its radius.
const CHEVRON: f32 = 0.45;
/// Where the bar crosses the vacuum symbol, as a share of its radius.
const BAR: f32 = 0.1;

/// Paint a gauge: a dial whose mark shows the state. Reading, it carries the
/// vacuum symbol, a V with a bar across it.
pub fn paint_gauge(painter: &Painter, center: Pos2, size: f32, state: GaugeState, theme: &Theme) {
    let device = &theme.color.viewport.device;
    let r = size / 2.0;
    let at = |x: f32, y: f32| center + Vec2::new(x * r, y * r);
    let color = match state {
        GaugeState::Ok => device.outline,
        GaugeState::UnderRange | GaugeState::OverRange => device.moving,
        GaugeState::Invalid => device.fault,
    };
    let stroke = Stroke::new(theme.size.focus_width, color);
    painter.circle(center, r, device.inactive, stroke);
    match state {
        GaugeState::Ok => {
            let path = vec![
                at(-CHEVRON, -CHEVRON),
                at(0.0, CHEVRON),
                at(CHEVRON, -CHEVRON),
            ];
            painter.add(Shape::line(path, stroke));
            painter.line_segment([at(-CHEVRON, -BAR), at(CHEVRON, -BAR)], stroke);
        }
        GaugeState::UnderRange => {
            let path = vec![
                at(-CHEVRON, -CHEVRON / 2.0),
                at(0.0, CHEVRON),
                at(CHEVRON, -CHEVRON / 2.0),
            ];
            painter.add(Shape::line(path, stroke));
        }
        GaugeState::OverRange => {
            let path = vec![
                at(-CHEVRON, CHEVRON / 2.0),
                at(0.0, -CHEVRON),
                at(CHEVRON, CHEVRON / 2.0),
            ];
            painter.add(Shape::line(path, stroke));
        }
        GaugeState::Invalid => {
            painter.line_segment([at(-CHEVRON, -CHEVRON), at(CHEVRON, CHEVRON)], stroke);
            painter.line_segment([at(-CHEVRON, CHEVRON), at(CHEVRON, -CHEVRON)], stroke);
        }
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

/// The interlock mark on a device's icon (Goal 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    /// An interlock does not hold, so a command of this device is blocked:
    /// a hollow square.
    Blocked,
    /// An interlock has moved the device (Goal 8): a filled triangle.
    Tripped,
    /// The device's interlocks are overridden: a filled circle.
    Overridden,
}

impl Badge {
    /// For the icon's accessible label.
    pub fn text(self) -> &'static str {
        match self {
            Badge::Blocked => "interlocked",
            Badge::Tripped => "tripped",
            Badge::Overridden => "interlock overridden",
        }
    }
}

/// The badge for a device's interlocks, if it has one. An override wins:
/// it is the one to notice; then a trip.
pub fn interlock_badge(status: Option<InterlockStatus>) -> Option<Badge> {
    let status = status?;
    if status.overridden {
        Some(Badge::Overridden)
    } else if status.tripped != 0 {
        Some(Badge::Tripped)
    } else if status.unmet != 0 {
        Some(Badge::Blocked)
    } else {
        None
    }
}

/// Paint `badge`, `size` points across, on the top-left corner of the
/// icon in `hit`, opposite the "assumed" marker. Shape as well as colour:
/// a square for blocked, a triangle for tripped, a disc for overridden.
pub fn paint_interlock_badge(painter: &Painter, hit: Rect, badge: Badge, size: f32, theme: &Theme) {
    let center = hit.left_top();
    let stroke_width = theme.size.focus_width;
    match badge {
        Badge::Blocked => {
            let square = Rect::from_center_size(center, Vec2::splat(size));
            painter.rect_filled(square, theme.radius.s, theme.color.viewport.background);
            painter.rect_stroke(
                square,
                theme.radius.s,
                Stroke::new(stroke_width, theme.color.interlock.blocked),
                StrokeKind::Inside,
            );
        }
        Badge::Tripped => {
            let r = Rect::from_center_size(center, Vec2::splat(size));
            painter.add(eframe::egui::Shape::convex_polygon(
                vec![r.center_top(), r.right_bottom(), r.left_bottom()],
                theme.color.interlock.tripped,
                Stroke::new(theme.size.border_width, theme.color.viewport.background),
            ));
        }
        Badge::Overridden => {
            painter.circle_filled(center, size / 2.0, theme.color.interlock.overridden);
            painter.circle_stroke(
                center,
                size / 2.0,
                Stroke::new(theme.size.border_width, theme.color.viewport.background),
            );
        }
    }
}

/// The ribbon's icons (Goal 10, D113; the Behaviors tab's, Goal 14), drawn
/// in a square from shares of its own size, in the button's text colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RibbonIcon {
    Button,
    RecipeButton,
    RecipeSelect,
    Variables,
    Status,
    Undo,
    Redo,
    Duplicate,
    Delete,
    Preview,
    Discard,
    Save,
    /// The Behaviors tab's Add menus: a node with children, a node with
    /// one, a node with none.
    Control,
    Decorator,
    Leaf,
    Cut,
    Copy,
    Paste,
    MoveLeft,
    MoveRight,
    Wrap,
    Fit,
    /// The layout editor's (Goal 14): Add a line, a rectangle, a text, a
    /// device;
    /// turn a device.
    Line,
    Rectangle,
    Text,
    Device,
    Rotate,
}

/// A point at shares `x`, `y` of `r`.
fn share(r: Rect, x: f32, y: f32) -> Pos2 {
    Pos2::new(r.left() + r.width() * x, r.top() + r.height() * y)
}

/// The rectangle between shares `(x0, y0)` and `(x1, y1)` of `r`.
fn shares(r: Rect, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect::from_two_pos(share(r, x0, y0), share(r, x1, y1))
}

/// Paint `icon` in the square `r`.
pub fn paint_ribbon_icon(
    painter: &Painter,
    r: Rect,
    icon: RibbonIcon,
    color: eframe::egui::Color32,
    theme: &Theme,
) {
    let stroke = Stroke::new(theme.size.border_width * LINE, color);
    let line = |a: Pos2, b: Pos2| painter.line_segment([a, b], stroke);
    let frame = |f: Rect| painter.rect_stroke(f, theme.radius.s, stroke, StrokeKind::Middle);
    let arrow = |tip: Pos2, back: f32| {
        // An arrowhead at `tip`, pointing along x by the sign of `back`.
        line(
            tip,
            tip + Vec2::X * back * r.width() * ARROW_HEAD + Vec2::Y * r.height() * ARROW_HEAD,
        );
        line(
            tip,
            tip + Vec2::X * back * r.width() * ARROW_HEAD - Vec2::Y * r.height() * ARROW_HEAD,
        );
    };
    match icon {
        RibbonIcon::Button => {
            frame(shares(r, 0.1, 0.25, 0.9, 0.75));
            line(share(r, 0.35, 0.5), share(r, 0.65, 0.5));
        }
        RibbonIcon::RecipeButton => {
            frame(shares(r, 0.2, 0.1, 0.8, 0.9));
            for y in [0.35, 0.55, 0.75] {
                line(share(r, 0.32, y), share(r, 0.68, y));
            }
        }
        RibbonIcon::RecipeSelect => {
            frame(shares(r, 0.1, 0.25, 0.9, 0.75));
            line(share(r, 0.62, 0.25), share(r, 0.62, 0.75));
            painter.add(Shape::convex_polygon(
                vec![
                    share(r, 0.68, 0.43),
                    share(r, 0.84, 0.43),
                    share(r, 0.76, 0.58),
                ],
                color,
                Stroke::NONE,
            ));
        }
        RibbonIcon::Variables => {
            frame(shares(r, 0.1, 0.15, 0.9, 0.85));
            for y in [0.38, 0.62] {
                line(share(r, 0.1, y), share(r, 0.9, y));
            }
            line(share(r, 0.42, 0.15), share(r, 0.42, 0.85));
        }
        RibbonIcon::Status => {
            painter.circle_stroke(share(r, 0.22, 0.5), r.width() * DOT, stroke);
            line(share(r, 0.42, 0.4), share(r, 0.9, 0.4));
            line(share(r, 0.42, 0.6), share(r, 0.75, 0.6));
        }
        RibbonIcon::Undo | RibbonIcon::Redo => {
            let back = if icon == RibbonIcon::Undo { 1.0 } else { -1.0 };
            let (from, to) = if back > 0.0 {
                (0.15, 0.85)
            } else {
                (0.85, 0.15)
            };
            // A hook: across the top, then down and back.
            line(share(r, from, 0.35), share(r, to, 0.35));
            line(share(r, to, 0.35), share(r, to, 0.75));
            line(share(r, to, 0.75), share(r, 0.5, 0.75));
            arrow(share(r, from, 0.35), back);
        }
        RibbonIcon::Duplicate => {
            frame(shares(r, 0.1, 0.1, 0.62, 0.62));
            frame(shares(r, 0.38, 0.38, 0.9, 0.9));
        }
        RibbonIcon::Delete => {
            line(share(r, 0.15, 0.25), share(r, 0.85, 0.25));
            line(share(r, 0.4, 0.12), share(r, 0.6, 0.12));
            frame(shares(r, 0.25, 0.25, 0.75, 0.9));
        }
        RibbonIcon::Preview => {
            painter.add(Shape::ellipse_stroke(
                share(r, 0.5, 0.5),
                r.size() * Vec2::new(EYE_WIDE, EYE_TALL),
                stroke,
            ));
            painter.circle_filled(share(r, 0.5, 0.5), r.width() * DOT, color);
        }
        RibbonIcon::Discard => {
            line(share(r, 0.2, 0.2), share(r, 0.8, 0.8));
            line(share(r, 0.8, 0.2), share(r, 0.2, 0.8));
        }
        RibbonIcon::Save => {
            line(share(r, 0.5, 0.1), share(r, 0.5, 0.65));
            line(share(r, 0.5, 0.65), share(r, 0.3, 0.45));
            line(share(r, 0.5, 0.65), share(r, 0.7, 0.45));
            line(share(r, 0.15, 0.88), share(r, 0.85, 0.88));
        }
        RibbonIcon::Control => {
            // A node over three.
            frame(shares(r, 0.35, 0.08, 0.65, 0.3));
            line(share(r, 0.5, 0.3), share(r, 0.5, 0.48));
            line(share(r, 0.18, 0.48), share(r, 0.82, 0.48));
            for x in [0.18, 0.5, 0.82] {
                line(share(r, x, 0.48), share(r, x, 0.66));
                painter.circle_stroke(share(r, x, 0.78), r.width() * DOT, stroke);
            }
        }
        RibbonIcon::Decorator => {
            // A node over one.
            frame(shares(r, 0.3, 0.08, 0.7, 0.34));
            line(share(r, 0.5, 0.34), share(r, 0.5, 0.58));
            painter.circle_stroke(share(r, 0.5, 0.74), r.width() * BIG_DOT, stroke);
        }
        RibbonIcon::Leaf => {
            // A node over none.
            painter.circle_stroke(share(r, 0.5, 0.5), r.width() * LEAF, stroke);
            painter.circle_filled(share(r, 0.5, 0.5), r.width() * DOT, color);
        }
        RibbonIcon::Cut => {
            // Scissors: two rings and the blades crossing.
            for x in [0.3, 0.7] {
                painter.circle_stroke(share(r, x, 0.76), r.width() * DOT, stroke);
            }
            line(share(r, 0.36, 0.66), share(r, 0.72, 0.1));
            line(share(r, 0.64, 0.66), share(r, 0.28, 0.1));
        }
        RibbonIcon::Copy => {
            // A sheet over the edge of the one copied.
            frame(shares(r, 0.32, 0.1, 0.9, 0.7));
            line(share(r, 0.1, 0.3), share(r, 0.1, 0.9));
            line(share(r, 0.1, 0.9), share(r, 0.68, 0.9));
        }
        RibbonIcon::Paste => {
            // A clipboard.
            frame(shares(r, 0.2, 0.18, 0.8, 0.92));
            frame(shares(r, 0.38, 0.08, 0.62, 0.26));
            for y in [0.48, 0.68] {
                line(share(r, 0.34, y), share(r, 0.66, y));
            }
        }
        RibbonIcon::MoveLeft | RibbonIcon::MoveRight => {
            let (tip, tail, back) = if icon == RibbonIcon::MoveLeft {
                (0.15, 0.85, 1.0)
            } else {
                (0.85, 0.15, -1.0)
            };
            line(share(r, tail, 0.5), share(r, tip, 0.5));
            arrow(share(r, tip, 0.5), back);
        }
        RibbonIcon::Wrap => {
            // A node inside a new one.
            frame(shares(r, 0.1, 0.1, 0.9, 0.9));
            painter.circle_stroke(share(r, 0.5, 0.5), r.width() * BIG_DOT, stroke);
        }
        RibbonIcon::Fit => {
            // Four corners.
            for (x, y, dx, dy) in [
                (0.1, 0.1, 1.0, 1.0),
                (0.9, 0.1, -1.0, 1.0),
                (0.1, 0.9, 1.0, -1.0),
                (0.9, 0.9, -1.0, -1.0),
            ] {
                let corner = share(r, x, y);
                line(corner, corner + Vec2::X * dx * r.width() * CORNER);
                line(corner, corner + Vec2::Y * dy * r.height() * CORNER);
            }
        }
        RibbonIcon::Line => {
            // Two segments at a right angle, a dot at each vertex.
            let (a, b, c) = (
                share(r, 0.15, 0.8),
                share(r, 0.15, 0.25),
                share(r, 0.85, 0.25),
            );
            line(a, b);
            line(b, c);
            for p in [a, b, c] {
                painter.circle_filled(p, r.width() * DOT / 2.0, color);
            }
        }
        RibbonIcon::Rectangle => {
            frame(shares(r, 0.1, 0.22, 0.9, 0.78));
        }
        RibbonIcon::Text => {
            // A letter T.
            line(share(r, 0.2, 0.18), share(r, 0.8, 0.18));
            line(share(r, 0.5, 0.18), share(r, 0.5, 0.85));
            line(share(r, 0.38, 0.85), share(r, 0.62, 0.85));
        }
        RibbonIcon::Device => {
            // A valve: two triangles tip to tip.
            for (a, b) in [(0.1, 0.5), (0.9, 0.5)] {
                painter.add(Shape::closed_line(
                    vec![share(r, a, 0.25), share(r, b, 0.5), share(r, a, 0.75)],
                    stroke,
                ));
            }
        }
        RibbonIcon::Rotate => {
            // Three quarters of a circle, clockwise, with its head.
            let center = share(r, 0.5, 0.55);
            let radius = r.width() * TURN;
            let points: Vec<Pos2> = (0..=18)
                .map(|k| {
                    let a = std::f32::consts::PI * (1.0 + 1.5 * k as f32 / 18.0);
                    center + Vec2::angled(a) * radius
                })
                .collect();
            let tip = *points.last().unwrap_or(&center);
            painter.add(Shape::line(points, stroke));
            // At the bottom, going left: the head's arms back to the right.
            let arm = r.width() * ARROW_HEAD;
            line(tip, tip + Vec2::new(arm, -arm));
            line(tip, tip + Vec2::new(arm, arm));
        }
    }
}

/// An eye's half width and half height, as shares of the icon.
const EYE_WIDE: f32 = 0.42;
const EYE_TALL: f32 = 0.25;
/// A ribbon icon's lines, as a share more than a border.
const LINE: f32 = 1.5;
/// An arrowhead's arms, as a share of the icon.
const ARROW_HEAD: f32 = 0.15;
/// A small circle's radius, as a share of the icon.
const DOT: f32 = 0.12;
/// A larger circle's, for one node.
const BIG_DOT: f32 = 0.18;
/// A leaf's ring.
const LEAF: f32 = 0.32;
/// A corner's arms, for Fit.
const CORNER: f32 = 0.25;
/// Rotate's circle.
const TURN: f32 = 0.32;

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

    #[test]
    fn a_bowties_outer_corners_are_rounded_and_its_centre_is_not() {
        let (h, radius) = (24.0, 2.0);
        for radius in [radius, 100.0] {
            let half = half_bowtie(h, radius);
            assert_eq!(half[0], Vec2::ZERO);
            let far = |f: fn(&Vec2) -> f32| half.iter().map(f).fold(f32::MIN, f32::max);
            // It still reaches its end, and stays inside the sharp one.
            assert!((far(|p| -p.x) - h).abs() < 1e-3);
            for p in &half {
                assert!(p.y.abs() <= -p.x * WAIST + 1e-3, "{p:?}");
            }
            // Convex, and turning one way, which the painter needs.
            for i in 0..half.len() {
                let at = |k: usize| half[(i + k) % half.len()];
                let (a, b) = (at(1) - at(0), at(2) - at(1));
                assert!(a.x * b.y - a.y * b.x < 1e-3, "{i}: {a:?} {b:?}");
            }
        }
        // The first point of the arc is on the slanted edge.
        let edge = half_bowtie(h, radius)[1];
        assert!((edge.y - edge.x * WAIST).abs() < 1e-3, "{edge:?}");
        assert!(
            (edge - Vec2::new(-20.97, -12.58)).length() < 0.01,
            "{edge:?}"
        );
    }

    #[test]
    fn the_vane_turns_with_the_position() {
        let DeviceStatus::ThrottleValve(idle) =
            DeviceStatus::initial(vc_api::DeviceKind::ThrottleValve)
        else {
            unreachable!()
        };
        let at = |position: Option<f32>, state| {
            vane(&ThrottleValveStatus {
                position,
                state,
                ..idle
            })
        };
        let near = |a: Vec2, b: Vec2| (a - b).length() < 1e-6;
        let s = ThrottleValveState::Controlling;
        assert!(near(at(Some(0.0), s), Vec2::new(0.0, 1.0)), "shut: across");
        assert!(near(at(Some(100.0), s), Vec2::new(1.0, 0.0)), "open: along");
        let half = at(Some(50.0), s);
        assert!((half.x - half.y).abs() < 1e-6 && half.x > 0.0, "{half:?}");
        assert!(near(at(Some(150.0), s), Vec2::new(1.0, 0.0)), "clamped");
        // A third open is 30 degrees from shut.
        let third = at(Some(100.0 / 3.0), s);
        assert!((third.x - 0.5).abs() < 1e-6, "{third:?}");
        // No reading: the state says.
        assert!(near(
            at(None, ThrottleValveState::Open),
            Vec2::new(1.0, 0.0)
        ));
        assert!(near(
            at(None, ThrottleValveState::Idle),
            Vec2::new(0.0, 1.0)
        ));
        assert!(near(
            at(Some(f32::NAN), ThrottleValveState::Closed),
            Vec2::new(0.0, 1.0)
        ));
        // Turned a quarter, as in the demo's vertical line: shut is
        // horizontal on screen, open vertical.
        assert!(near(turn(at(Some(0.0), s), 90), Vec2::new(-1.0, 0.0)));
        assert!(near(turn(at(Some(100.0), s), 90), Vec2::new(0.0, 1.0)));
    }

    /// Turned a quarter, the width on the screen is the icon's own height.
    #[test]
    fn a_stretched_icon_fills_its_size_whichever_way_it_is_turned() {
        let kind = DeviceKind::RotationDrive;
        let wide = Some(Vec2::new(140.0, 30.0));
        assert_eq!(half_of(kind, 40.0, wide, 0), Vec2::new(70.0, 15.0));
        assert_eq!(half_of(kind, 40.0, wide, 90), Vec2::new(15.0, 70.0));
        assert_eq!(half_of(kind, 40.0, None, 90), Vec2::new(20.0, 7.5));
        for rotate in [0, 90, 180, 270] {
            let corner = turn(half_of(kind, 40.0, wide, rotate), rotate);
            assert_eq!(corner.abs(), Vec2::new(70.0, 15.0), "{rotate}");
        }
        assert!(!stretches(DeviceKind::TurboPump));
    }
}
