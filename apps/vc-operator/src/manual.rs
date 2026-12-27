//! The Manual tab: one subtab per system, each a canvas of device icons.

use eframe::egui::{
    self, Align2, Button, FontId, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use vc_api::{Command, DeviceId, DeviceStatus, IoDescription, Snapshot};
use vc_config::{ResolvedLayout, Shape, SystemLayout, ValueSide};
use vc_gateway::{Gateway, Session};
use vc_theme::Theme;

use crate::layout_draft::{Drawn, Item};
use crate::layout_edit::LayoutEdit;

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
    pub(crate) system: usize,
    /// One per system, so a selection survives a change of subtab.
    selected: Vec<Option<DeviceId>>,
    /// The layout editor (D154), while a draft is open.
    pub(crate) edit: Option<LayoutEdit>,
}

/// A thing drawn on the canvas, and where a pointer finds it.
pub(crate) struct Hit {
    /// Its place in the drawn system's devices or shapes.
    pub n: usize,
    pub response: egui::Response,
    /// What an outline of it covers.
    pub bounds: Rect,
}

impl Manual {
    /// The device selected in the system showing: none while the layout
    /// is edited, when a click selects and never commands (D154).
    pub fn selected(&self) -> Option<DeviceId> {
        if self.editing() {
            return None;
        }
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

    /// The subtabs with Edit, `switch` for the system showing (its mode,
    /// if it has one), and the canvas drawn from the gateway's layout, or
    /// from the draft while it is edited. Returns what `switch` asked for.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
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
            ui.set_min_height(theme.size.control_height);
            for (n, system) in description.systems.iter().enumerate() {
                let tab = Button::selectable(self.system == n, &system.title);
                if ui.add(tab).clicked() {
                    self.system = n;
                }
            }
            self.top_line(ui, gateway, session);
        });
        ui.add_space(theme.space.s);
        // In edit mode the mode switch is not drawn: nothing on the tab
        // commands (D154).
        let asked = if self.editing() {
            None
        } else {
            switch(ui, self.system)
        };

        let none = ResolvedLayout::default();
        let saved = gateway.layout().map_or(&none, |f| f.layout());
        let drawn = match &self.edit {
            Some(edit) => edit.draft.drawn(self.system),
            None => saved.systems.get(self.system).map(|layout| Drawn {
                places: (0..layout.devices.len()).collect(),
                shapes: (0..layout.shapes.len()).collect(),
                layout: layout.clone(),
            }),
        };
        let (Some(system), Some(drawn)) = (description.systems.get(self.system), drawn) else {
            return asked;
        };
        // Edit mode, and not its Preview: a click selects and drags move.
        let editing = self.edit.as_ref().is_some_and(|e| !e.preview);
        let rect = ui.available_rect_before_wrap();
        let canvas = ui.allocate_rect(rect, Sense::click());
        let label = format!("{} canvas", system.title);
        canvas.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &label));
        let mut selection = self.selected.get(self.system).copied().flatten();
        if canvas.clicked() && self.edit.is_none() {
            selection = None;
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, theme.radius.m, theme.color.viewport.background);
        let grid = Grid::fit(rect, drawn.layout.grid, 1.0);
        paint_dots(&painter, grid, drawn.layout.grid, theme);
        let scale = canvas_scale(grid.cell, theme);
        let text = |token: f32| canvas_text(token, scale, theme);
        let shape_bounds =
            paint_shapes(&painter, grid, &drawn.layout, text(theme.font.body), theme);
        // A shape is found by its outline, so a click inside a rectangle
        // is a click on the canvas; devices are over shapes.
        let mut shape_hits = Vec::new();
        if editing {
            for (n, (bands, bounds)) in shape_bounds.iter().enumerate() {
                let kind = shape_word(&drawn.layout.shapes[n]);
                let label = format!("{kind} {}", drawn.shapes[n] + 1);
                let mut response: Option<egui::Response> = None;
                for (b, band) in bands.iter().enumerate() {
                    let r = ui.interact(
                        *band,
                        ui.scope_id().with(("layout shape", n, b)),
                        Sense::click_and_drag(),
                    );
                    if b == 0 {
                        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
                    }
                    response = Some(match response {
                        Some(all) => all | r,
                        None => r,
                    });
                }
                if let Some(response) = response {
                    shape_hits.push(Hit {
                        n,
                        response,
                        bounds: *bounds,
                    });
                }
            }
        }
        let selected_icon = match self.edit.as_ref() {
            Some(edit) if editing => match edit.draft.selected(self.system) {
                Some(Item::Device(n)) => drawn.places.iter().position(|p| *p == n),
                _ => None,
            },
            _ => None,
        };

        let mut icon_hits = Vec::new();
        // The largest first, so that a wide one is under what stands on it,
        // for the eye and for a click. Those with no size of their own stay
        // in their order, last.
        let mut order: Vec<_> = drawn.layout.devices.iter().enumerate().collect();
        order.sort_by_key(|(_, p)| {
            let area = p.size.map_or(0, |[w, h]| u32::from(w) * u32::from(h));
            std::cmp::Reverse(area)
        });
        for (n, place) in order {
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
            // An icon with a size of its own fills it, or keeps its shape in
            // it, as its kind does (D211).
            let own = place
                .size
                .map(|[w, h]| Vec2::new(f32::from(w), f32::from(h)) * grid.cell);
            let stretched = own.filter(|_| icons::stretches(info.kind));
            let (size, extent) = match (own, stretched) {
                (_, Some(extent)) => (size, extent),
                (Some(own), None) => (own.min_elem(), Vec2::splat(own.min_elem())),
                (None, None) => (size, Vec2::splat(size)),
            };
            let hit = Rect::from_center_size(center, extent);
            let sense = match &self.edit {
                None => Sense::click(),
                Some(_) if editing => Sense::click_and_drag(),
                Some(_) => Sense::hover(),
            };
            let response = ui.interact(
                hit,
                ui.scope_id().with(("device icon", place.device)),
                sense,
            );
            let state = vc_panel::device_text(status).state;
            let badge = icons::interlock_badge(snapshot.interlocks.get(place.device).copied());
            let accessible = match badge {
                Some(badge) => format!("{} {state} ({})", info.name, badge.text()),
                None => format!("{} {state}", info.name),
            };
            response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &accessible));
            if self.edit.is_none() && response.clicked() {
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
                DeviceStatus::Contactor(k) => {
                    let assumed = icons::position_assumed(info);
                    icons::paint_contactor(
                        &painter,
                        center,
                        size,
                        place.rotate,
                        k.state,
                        assumed,
                        theme,
                    );
                }
                DeviceStatus::TemperatureController(tc) => {
                    icons::paint_temperature(&painter, center, size, place.rotate, tc, theme);
                }
                DeviceStatus::RfMatch(m) => {
                    icons::paint_match(&painter, center, size, place.rotate, m.state, theme);
                }
                DeviceStatus::CryoPump(pump) => {
                    icons::paint_cryo(&painter, center, size, place.rotate, pump.state, theme);
                }
                DeviceStatus::RotationDrive(s) => {
                    let half = icons::half_of(info.kind, size, stretched, place.rotate);
                    icons::paint_drive(&painter, center, size, half, place.rotate, s.state, theme);
                }
                DeviceStatus::GenevaIndexer(s) => {
                    let half = icons::half_of(info.kind, size, stretched, place.rotate);
                    icons::paint_geneva(&painter, center, half, place.rotate, s, theme);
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
            let chosen = match &self.edit {
                None => selection == Some(id),
                Some(_) => selected_icon == Some(n),
            };
            if chosen {
                icons::paint_selection(&painter, hit, theme);
            } else if response.hovered() && (self.edit.is_none() || editing) {
                icons::paint_hover(&painter, hit, theme);
            }
            // The name under the icon, unless the setting hides it; a
            // reading below goes under the name, or under the icon.
            let under = center + Vec2::Y * (extent.y / 2.0 + theme.space.xs * scale);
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
                // A match's two capacitors are too wide for one line here.
                let value = match status {
                    DeviceStatus::RfMatch(_) => value.replace(", ", "\n"),
                    _ => value,
                };
                let beside = extent.x / 2.0 + theme.space.s * scale;
                let (at, align) = match place.value {
                    ValueSide::Right => (center + Vec2::X * beside, Align2::LEFT_CENTER),
                    ValueSide::Left => (center - Vec2::X * beside, Align2::RIGHT_CENTER),
                    ValueSide::Above => (
                        center - Vec2::Y * (extent.y / 2.0 + theme.space.xs * scale),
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
            icon_hits.push(Hit {
                n,
                response,
                bounds: hit,
            });
        }
        if editing {
            let view = CanvasView {
                rect,
                grid,
                scale,
                background: &canvas,
            };
            self.edit_canvas(ui, theme, &view, &drawn, &shape_hits, &icon_hits);
            self.keys(ui);
        }
        if self.edit.is_some() {
            self.discard_window(ui.ctx());
        } else if let Some(slot) = self.selected.get_mut(self.system) {
            *slot = selection;
        }
        asked
    }
}

/// Where the canvas is on the screen, for the layout editor.
pub(crate) struct CanvasView<'a> {
    pub rect: Rect,
    pub grid: Grid,
    /// How much the canvas's tokens are scaled.
    pub scale: f32,
    /// The canvas itself: a click on it is on no device or shape.
    pub background: &'a egui::Response,
}

/// A shape's kind, as the editor names it.
pub(crate) fn shape_word(shape: &Shape) -> &'static str {
    match shape {
        Shape::Rect { .. } => "Rectangle",
        Shape::Line { .. } => "Line",
        Shape::Text { .. } => "Text",
    }
}

/// How far either side of a shape's outline a pointer finds it, as a
/// share of a cell.
const REACH: f32 = 0.3;

/// Paint the shapes; for each, where a pointer finds it (a rectangle's
/// four sides, a line's segments, a text's words) and what an outline of
/// it covers.
fn paint_shapes(
    painter: &egui::Painter,
    grid: Grid,
    drawn: &SystemLayout,
    font_size: f32,
    theme: &Theme,
) -> Vec<(Vec<Rect>, Rect)> {
    let viewport = &theme.color.viewport;
    let stroke = Stroke::new(theme.size.focus_width, viewport.line);
    let font = FontId::proportional(font_size);
    let reach = grid.cell * REACH;
    let band = |a: egui::Pos2, b: egui::Pos2| Rect::from_two_pos(a, b).expand(reach);
    let mut out = Vec::new();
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
                let sides = vec![
                    band(rect.left_top(), rect.right_top()),
                    band(rect.left_bottom(), rect.right_bottom()),
                    band(rect.left_top(), rect.left_bottom()),
                    band(rect.right_top(), rect.right_bottom()),
                ];
                out.push((sides, rect));
            }
            Shape::Line { points } => {
                let points: Vec<egui::Pos2> = points.iter().map(|p| grid.at(*p)).collect();
                let segments = points.windows(2).map(|w| band(w[0], w[1])).collect();
                let bounds = Rect::from_points(&points);
                painter.add(egui::Shape::line(points, stroke));
                out.push((segments, bounds));
            }
            Shape::Text { at, label } => {
                let r = painter.text(
                    grid.at(*at),
                    Align2::LEFT_CENTER,
                    label,
                    font.clone(),
                    viewport.label,
                );
                out.push((vec![r], r));
            }
        }
    }
    out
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
