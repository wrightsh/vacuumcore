//! The Manual tab: one subtab per system, each a canvas of device icons.

use eframe::egui::{
    self, Align2, Button, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use vc_api::{Command, DeviceId, DeviceStatus, IoDescription, Snapshot};
use vc_config::{Cell, ResolvedLayout, Shape, SystemLayout, ValueSide};
use vc_theme::Theme;

use crate::icons;
use crate::settings::MfcReading;

/// Empty cells kept around the drawing, in total on each axis.
const MARGIN_CELLS: f32 = 2.0;
/// An icon is at most this many cells wide, however large its token.
const ICON_CELLS: f32 = 2.5;

/// Which system is showing, and what is selected in each.
pub struct Manual {
    layout: ResolvedLayout,
    system: usize,
    /// One per system, so a selection survives a change of subtab.
    selected: Vec<Option<DeviceId>>,
}

/// Maps grid cells onto the screen.
#[derive(Clone, Copy)]
struct Grid {
    origin: Pos2,
    cell: f32,
}

impl Grid {
    fn fit(rect: Rect, grid: Cell) -> Self {
        let (columns, rows) = (f32::from(grid[0]), f32::from(grid[1]));
        let cell = (rect.width() / (columns + MARGIN_CELLS))
            .min(rect.height() / (rows + MARGIN_CELLS))
            .max(1.0);
        let drawing = Vec2::new(columns, rows) * cell;
        Grid {
            origin: rect.center() - drawing / 2.0,
            cell,
        }
    }

    fn at(self, cell: Cell) -> Pos2 {
        self.origin + Vec2::new(f32::from(cell[0]), f32::from(cell[1])) * self.cell
    }
}

impl Manual {
    pub fn new(layout: ResolvedLayout) -> Self {
        let selected = vec![None; layout.systems.len()];
        Manual {
            layout,
            system: 0,
            selected,
        }
    }

    /// The device selected in the system showing.
    pub fn selected(&self) -> Option<DeviceId> {
        self.selected.get(self.system).copied().flatten()
    }

    /// Show `device`'s system and select it.
    pub fn select(&mut self, description: &IoDescription, device: DeviceId) {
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
    /// one), and the canvas. Returns what `switch` asked for.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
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
            self.layout.systems.get(self.system),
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
        let grid = Grid::fit(rect, drawn.grid);
        paint_grid(&painter, grid, drawn.grid, theme);
        paint_shapes(&painter, grid, drawn, theme);

        let largest = grid.cell * ICON_CELLS;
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
            }
            .min(largest);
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
                icons::paint_interlock_badge(&painter, hit, badge, theme);
            }
            if selection == Some(id) {
                icons::paint_selection(&painter, hit, theme);
            } else if response.hovered() {
                icons::paint_hover(&painter, hit, theme);
            }
            // The name under the icon, unless the setting hides it; a
            // reading below goes under the name, or under the icon.
            let under = center + Vec2::Y * (size / 2.0 + theme.space.xs);
            let below = if names {
                let short = info.name.rsplit('.').next().unwrap_or(&info.name);
                painter
                    .text(
                        under,
                        Align2::CENTER_TOP,
                        short,
                        FontId::proportional(theme.font.small),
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
                let beside = size / 2.0 + theme.space.s;
                let (at, align) = match place.value {
                    ValueSide::Right => (center + Vec2::X * beside, Align2::LEFT_CENTER),
                    ValueSide::Left => (center - Vec2::X * beside, Align2::RIGHT_CENTER),
                    ValueSide::Above => (
                        center - Vec2::Y * (size / 2.0 + theme.space.xs),
                        Align2::CENTER_BOTTOM,
                    ),
                    ValueSide::Below => (below, Align2::CENTER_TOP),
                };
                painter.text(
                    at,
                    align,
                    value,
                    FontId::proportional(theme.font.device_value),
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

fn paint_grid(painter: &egui::Painter, grid: Grid, size: Cell, theme: &Theme) {
    for x in 0..=size[0] {
        for y in 0..=size[1] {
            painter.circle_filled(
                grid.at([x, y]),
                theme.size.border_width,
                theme.color.viewport.grid,
            );
        }
    }
}

fn paint_shapes(painter: &egui::Painter, grid: Grid, drawn: &SystemLayout, theme: &Theme) {
    let viewport = &theme.color.viewport;
    let stroke = Stroke::new(theme.size.focus_width, viewport.line);
    let font = FontId::proportional(theme.font.body);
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
