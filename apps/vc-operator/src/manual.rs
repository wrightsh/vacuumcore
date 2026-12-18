//! The Manual tab: one subtab per system, each a canvas of device icons.

use eframe::egui::{
    self, Align2, Button, FontId, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use vc_api::{Command, DeviceId, DeviceStatus, IoDescription, Snapshot};
use vc_config::{ResolvedLayout, Shape, SystemLayout, ValueSide};
use vc_theme::Theme;

use crate::canvas::{Grid, paint_dots};
use crate::icons;
use crate::settings::MfcReading;

/// How many cells wide a device icon is. The canvas scales as a whole
/// (D125): at the cell where a device icon is this wide, every size on it
/// is its theme token; at twice that cell, twice the token.
const DEVICE_ICON_CELLS: f32 = 1.75;

/// How much the canvas's tokens are scaled at a cell of `cell` points.
pub fn canvas_scale(cell: f32, theme: &Theme) -> f32 {
    cell * DEVICE_ICON_CELLS / theme.size.device_icon.max(1.0)
}

/// A font size on the canvas: `token` scaled, rounded to whole points so
/// a resize renders few sizes, and never below the theme's small text.
pub fn canvas_text(token: f32, scale: f32, theme: &Theme) -> f32 {
    (token * scale).round().max(theme.font.small)
}

/// Which system is showing, and what is selected in each. The layout is
/// the gateway's (D155), so a saved one is drawn at once.
#[derive(Default)]
pub struct Manual {
    system: usize,
    /// One per system, so a selection survives a change of subtab.
    selected: Vec<Option<DeviceId>>,
}

impl Manual {
    /// The device selected in the system showing.
    pub fn selected(&self) -> Option<DeviceId> {
        self.selected.get(self.system).copied().flatten()
    }

    /// The system showing, by its place in the description's systems.
    pub fn system(&self) -> usize {
        self.system
    }

    /// Show `device`'s system and select it.
    pub fn select(&mut self, description: &IoDescription, device: DeviceId) {
        self.selected.resize(description.systems.len(), None);
        if let Some(n) = description
            .systems
            .iter()
            .position(|s| s.devices.contains(&device))
            && let Some(slot) = self.selected.get_mut(n)
        {
            self.system = n;
            *slot = Some(device);
        }
    }

    /// The subtabs, `switch` for the system showing (its mode, if it has
    /// one), and the canvas drawn from `layout`. Returns what `switch`
    /// asked for.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        layout: &ResolvedLayout,
        description: &IoDescription,
        snapshot: &Snapshot,
        theme: &Theme,
        pressure: vc_panel::PressureDisplay,
        mfc_reading: MfcReading,
        names: bool,
        switch: impl FnOnce(&mut Ui, usize) -> Option<Command>,
    ) -> Option<Command> {
        if description.systems.is_empty() {
            ui.label("This tool has no devices.");
            return None;
        }
        self.selected.resize(description.systems.len(), None);
        ui.horizontal(|ui| {
            for (n, system) in description.systems.iter().enumerate() {
                let tab = Button::selectable(self.system == n, &system.title);
                if ui.add(tab).clicked() {
                    self.system = n;
                }
            }
        });
        ui.add_space(theme.space.s);
        let asked = switch(ui, self.system);

        let (Some(system), Some(drawn)) = (
            description.systems.get(self.system),
            layout.systems.get(self.system),
        ) else {
            return asked;
        };
        let rect = ui.available_rect_before_wrap();
        let canvas = ui.allocate_rect(rect, Sense::click());
        let label = format!("{} canvas", system.title);
        canvas.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &label));
        let mut selection = self.selected.get(self.system).copied().flatten();
        if canvas.clicked() {
            selection = None;
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, theme.radius.m, theme.color.viewport.background);
        let grid = Grid::fit(rect, drawn.grid, 1.0);
        paint_dots(&painter, grid, drawn.grid, theme);
        let scale = canvas_scale(grid.cell, theme);
        let text = |token: f32| canvas_text(token, scale, theme);
        paint_shapes(&painter, grid, drawn, text(theme.font.body), theme);

        for place in &drawn.devices {
            let (Some(info), Some(status)) = (
                description.devices.get(place.device),
                snapshot.devices.get(place.device),
            ) else {
                continue;
            };
            let Ok(id) = u16::try_from(place.device).map(DeviceId) else {
                continue;
            };
            let center = grid.at(place.at);
            let size = match status {
                DeviceStatus::Gauge(_) => theme.size.gauge_icon,
                _ => theme.size.device_icon,
            } * scale;
            let hit = Rect::from_center_size(center, Vec2::splat(size));
            let response = ui.interact(
                hit,
                ui.scope_id().with(("device icon", place.device)),
                Sense::click(),
            );
            let state = vc_panel::device_text(status).state;
            let badge = icons::interlock_badge(snapshot.interlocks.get(place.device).copied());
            let accessible = match badge {
                Some(badge) => format!("{} {state} ({})", info.name, badge.text()),
                None => format!("{} {state}", info.name),
            };
            response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &accessible));
            if response.clicked() {
                selection = Some(id);
            }
            match status {
                DeviceStatus::Gauge(gauge) => {
                    icons::paint_gauge(&painter, center, size, gauge.state, theme);
                }
                DeviceStatus::Mfc(mfc) => {
                    icons::paint_mfc(&painter, center, size, place.rotate, mfc.state, theme);
                }
                DeviceStatus::TurboPump(pump) => {
                    icons::paint_turbo(&painter, center, size, place.rotate, pump.state, theme);
                }
                DeviceStatus::RfGenerator(rf) => {
                    icons::paint_rf(&painter, center, size, place.rotate, rf.state, theme);
                }
                DeviceStatus::ThrottleValve(apc) => {
                    icons::paint_throttle_valve(&painter, center, size, place.rotate, apc, theme);
                }
                _ => icons::paint(
                    &painter,
                    center,
                    size,
                    place.rotate,
                    icons::look(status),
                    icons::position_assumed(info),
                    theme,
                ),
            }
            if let Some(badge) = badge {
                let badge_size = theme.size.interlock_badge * scale;
                icons::paint_interlock_badge(&painter, hit, badge, badge_size, theme);
            }
            if selection == Some(id) {
                icons::paint_selection(&painter, hit, theme);
            } else if response.hovered() {
                icons::paint_hover(&painter, hit, theme);
            }
            // The name under the icon, unless the setting hides it; a
            // reading below goes under the name, or under the icon.
            let under = center + Vec2::Y * (size / 2.0 + theme.space.xs * scale);
            let below = if names {
                let short = info.name.rsplit('.').next().unwrap_or(&info.name);
                painter
                    .text(
                        under,
                        Align2::CENTER_TOP,
                        short,
                        FontId::proportional(text(theme.font.small)),
                        theme.color.viewport.label,
                    )
                    .center_bottom()
            } else {
                under
            };
            let reading = match mfc_reading {
                MfcReading::FlowOnly => vc_panel::flow_text(status, &info.unit),
                MfcReading::FlowAndSetpoint => None,
            };
            if let Some(value) =
                reading.or_else(|| vc_panel::value_text(status, &info.unit, pressure))
            {
                let beside = size / 2.0 + theme.space.s * scale;
                let (at, align) = match place.value {
                    ValueSide::Right => (center + Vec2::X * beside, Align2::LEFT_CENTER),
                    ValueSide::Left => (center - Vec2::X * beside, Align2::RIGHT_CENTER),
                    ValueSide::Above => (
                        center - Vec2::Y * (size / 2.0 + theme.space.xs * scale),
                        Align2::CENTER_BOTTOM,
                    ),
                    ValueSide::Below => (below, Align2::CENTER_TOP),
                };
                painter.text(
                    at,
                    align,
                    value,
                    FontId::proportional(text(theme.font.device_value)),
                    theme.color.viewport.label,
                );
            }
        }
        if let Some(slot) = self.selected.get_mut(self.system) {
            *slot = selection;
        }
        asked
    }
}

fn paint_shapes(
    painter: &egui::Painter,
    grid: Grid,
    drawn: &SystemLayout,
    font_size: f32,
    theme: &Theme,
) {
    let viewport = &theme.color.viewport;
    let stroke = Stroke::new(theme.size.focus_width, viewport.line);
    let font = FontId::proportional(font_size);
    for shape in &drawn.shapes {
        match shape {
            Shape::Rect { from, to, label } => {
                let rect = Rect::from_two_pos(grid.at(*from), grid.at(*to));
                painter.rect_stroke(rect, theme.radius.m, stroke, StrokeKind::Middle);
                if let Some(label) = label {
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        label,
                        font.clone(),
                        viewport.label,
                    );
                }
            }
            Shape::Line { points } => {
                let points = points.iter().map(|p| grid.at(*p)).collect();
                painter.add(egui::Shape::line(points, stroke));
            }
            Shape::Text { at, label } => {
                painter.text(
                    grid.at(*at),
                    Align2::LEFT_CENTER,
                    label,
                    font.clone(),
                    viewport.label,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> Theme {
        vc_theme::resolve_builtin(&vc_theme::builtin_source("light").unwrap())
            .unwrap()
            .theme
    }

    #[test]
    fn the_canvas_scales_as_a_whole_with_its_cell() {
        let theme = theme();
        // At the cell where a device icon is 1.75 cells, every token is
        // its own size.
        let cell = theme.size.device_icon / DEVICE_ICON_CELLS;
        assert!((canvas_scale(cell, &theme) - 1.0).abs() < 1e-6);
        let icon = |cell: f32| theme.size.device_icon * canvas_scale(cell, &theme);
        assert!((icon(cell) / cell - DEVICE_ICON_CELLS).abs() < 1e-5);
        // Half the cell, half the icon: icons keep their place in the
        // drawing rather than crowding together.
        assert!((icon(cell / 2.0) - icon(cell) / 2.0).abs() < 1e-4);
        assert!((icon(cell * 2.0) - icon(cell) * 2.0).abs() < 1e-4);
    }

    #[test]
    fn canvas_text_is_whole_points_and_never_below_small() {
        let theme = theme();
        let body = theme.font.body;
        assert_eq!(canvas_text(body, 1.0, &theme), body.round());
        assert_eq!(canvas_text(body, 2.0, &theme), (body * 2.0).round());
        let between = canvas_text(body, 1.37, &theme);
        assert_eq!(between, between.round());
        assert_eq!(canvas_text(body, 0.1, &theme), theme.font.small);
    }
}
