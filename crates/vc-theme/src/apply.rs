//! The one place that knows egui's style structure.

use egui::style::{Selection, WidgetVisuals};
use egui::{Color32, CornerRadius, FontId, Stroke, TextStyle, Vec2, Visuals};

use crate::Theme;
use crate::color::is_dark;

fn radius(points: f32) -> CornerRadius {
    CornerRadius::same(points.round().clamp(0.0, 255.0) as u8)
}

fn widget(
    fill: Color32,
    text: Color32,
    border: Color32,
    width: f32,
    corner: CornerRadius,
) -> WidgetVisuals {
    WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: Stroke::new(width, border),
        corner_radius: corner,
        fg_stroke: Stroke::new(1.0, text),
        expansion: 0.0,
    }
}

/// Set the style of `ctx` from `theme`, for both of egui's built-in
/// light/dark slots, so the result does not depend on the system theme.
/// Takes effect in the next frame; nothing is restarted.
pub fn apply(ctx: &egui::Context, theme: &Theme) {
    ctx.all_styles_mut(|style| set(style, theme));
}

/// `base` as `theme` has it, for one [`egui::Ui`] of an application that is
/// drawn in another style or none.
pub fn style(base: &egui::Style, theme: &Theme) -> egui::Style {
    let mut style = base.clone();
    set(&mut style, theme);
    style
}

fn set(style: &mut egui::Style, theme: &Theme) {
    let c = &theme.color;
    let corner = radius(theme.radius.m);
    let width = theme.size.border_width;

    let mut visuals = if is_dark(c.panel.background) {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.dark_mode = is_dark(c.panel.background);
    visuals.override_text_color = None;
    visuals.weak_text_color = Some(c.text.secondary);
    visuals.hyperlink_color = c.accent.default;
    // Only a striped grid's every other row is drawn in it: the tables'
    // stripe, as the Run screen's table paints its own.
    visuals.faint_bg_color = c.table.stripe;
    visuals.extreme_bg_color = c.panel.sunken;
    visuals.text_edit_bg_color = Some(c.panel.sunken);
    visuals.code_bg_color = c.panel.sunken;
    visuals.warn_fg_color = c.warning.text;
    visuals.error_fg_color = c.error.text;
    visuals.panel_fill = c.panel.background;
    visuals.window_fill = c.panel.overlay;
    visuals.window_stroke = Stroke::new(width, c.border.default);
    visuals.window_corner_radius = radius(theme.radius.l);
    visuals.menu_corner_radius = radius(theme.radius.m);
    visuals.selection = Selection {
        bg_fill: c.selection.background,
        stroke: Stroke::new(theme.size.focus_width, c.selection.border),
    };
    let w = &mut visuals.widgets;
    w.noninteractive = widget(
        c.panel.raised,
        c.text.primary,
        c.border.default,
        width,
        corner,
    );
    w.inactive = widget(
        c.control.background,
        c.control.text,
        c.border.default,
        width,
        corner,
    );
    w.hovered = widget(
        c.control.hovered,
        c.control.text,
        c.border.strong,
        width,
        corner,
    );
    w.active = widget(
        c.control.pressed,
        c.control.text,
        c.border.focus,
        width,
        corner,
    );
    w.open = widget(
        c.control.hovered,
        c.control.text,
        c.border.strong,
        width,
        corner,
    );
    // Disabled widgets are drawn by egui from the inactive style, faded; the
    // disabled text token is used by custom widgets.

    let space = &theme.space;
    let fonts = [
        (TextStyle::Small, theme.font.small),
        (TextStyle::Body, theme.font.body),
        (TextStyle::Button, theme.font.body),
        (TextStyle::Heading, theme.font.heading),
        (TextStyle::Monospace, theme.font.body),
    ];
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::splat(space.s);
    style.spacing.button_padding = Vec2::new(space.m, space.xs + 1.0);
    style.spacing.window_margin = egui::Margin::same(space.m.round() as i8);
    style.spacing.interact_size.y = theme.size.control_height;
    style.spacing.icon_width = theme.size.icon;
    for (text_style, size) in &fonts {
        if let Some(font) = style.text_styles.get_mut(text_style) {
            *font = FontId::new(*size, font.family.clone());
        }
    }
}
