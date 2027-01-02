//! The token set: one field per token, so a misspelt token does not compile.

use egui::Color32;

/// The steps of a ramp, as named in theme files.
pub const RAMP_STEPS: [u16; 10] = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900];

/// A ten-step colour scale, `50` (lightest) to `900` (darkest).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ramp(pub [Color32; 10]);

impl Ramp {
    /// The colour of step `n` (50, 100, 200, … 900); `None` for any other.
    pub fn step(&self, n: u16) -> Option<Color32> {
        RAMP_STEPS.iter().position(|s| *s == n).map(|i| self.0[i])
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    pub background: Color32,
    pub raised: Color32,
    pub sunken: Color32,
    pub overlay: Color32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub primary: Color32,
    pub secondary: Color32,
    pub disabled: Color32,
    pub on_accent: Color32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Border {
    pub default: Color32,
    pub strong: Color32,
    pub focus: Color32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Control {
    pub background: Color32,
    pub hovered: Color32,
    pub pressed: Color32,
    pub disabled: Color32,
    pub text: Color32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accent {
    pub default: Color32,
    pub hovered: Color32,
    pub pressed: Color32,
    pub subtle: Color32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub background: Color32,
    pub text: Color32,
    pub border: Color32,
}

/// `error`, `warning`, and `success` share this shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Semantic {
    pub text: Color32,
    pub background: Color32,
    pub border: Color32,
}

/// How the Manual canvas draws a device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Device {
    pub outline: Color32,
    pub inactive: Color32,
    pub active: Color32,
    /// Working, but held by hand or by a sequence where it would else work
    /// by itself: an RF match told to hold (Goal 19).
    pub manual: Color32,
    pub moving: Color32,
    pub fault: Color32,
    pub selected: Color32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Viewport {
    pub background: Color32,
    pub grid: Color32,
    pub line: Color32,
    pub label: Color32,
    /// In the layout editor, the guide drawn while a dragged vertex is
    /// level with a neighbour (Goal 14).
    pub guide: Color32,
    pub device: Device,
}

/// How the command log shows its rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Log {
    /// A request that was denied, refused, or rejected.
    pub denied: Color32,
}

/// How interlocks show (Goal 6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Interlock {
    /// An interlock that does not hold: its row in the tray, and the badge
    /// on an icon whose command it blocks.
    pub blocked: Color32,
    /// A device whose interlocks are overridden: the badge, the tray, and
    /// the header indicator.
    pub overridden: Color32,
    /// A device an interlock has moved, or is kept from moving (Goal 8):
    /// the badge, the tray, and the Alarms tab.
    pub tripped: Color32,
}

/// How the Behaviors tab shows a node's status and the links of its tree
/// (Goal 7). Each status also has its own mark, so it does not rest on
/// colour alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Behavior {
    pub idle: Color32,
    pub running: Color32,
    pub succeeded: Color32,
    pub failed: Color32,
    /// Held by a `hold` node, waiting for Retry or Abort (Goal 11).
    pub held: Color32,
    /// Running its `on_abort` (Goal 11).
    pub aborting: Color32,
    /// Ended by an abort, brought to rest (Goal 11).
    pub aborted: Color32,
    /// Ended by a halt: stopped where it was (Goal 11).
    pub halted: Color32,
    /// The lines from a node to its children.
    pub link: Color32,
    /// An insert point: a place a node may go, drawn while a kind is
    /// armed or a node is dragged (Goal 14).
    pub insert: Color32,
}

/// How the Recipe tab marks its cells (Goal 9). Each mark also has a word
/// or a tooltip, so it does not rest on colour alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Recipe {
    /// A value outside its range, a row filled with a default the person
    /// has not yet seen saved, and their reasons.
    pub marked: Color32,
    /// The mark on a cell asked for at the start of a run.
    pub ask: Color32,
    /// The background of the column of the step being run.
    pub running: Color32,
}

/// Tables of values (Goal 10): the run screen's variable table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Every other row's background, under the object's own, so a row is
    /// read across without a rule.
    pub stripe: Color32,
}

/// The process data chart (Goal 12, D138, D139): twelve series colours,
/// one per run or per entry. Each line also has its name in the tray and
/// under the pointer, so a series does not rest on colour alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chart {
    pub series_1: Color32,
    pub series_2: Color32,
    pub series_3: Color32,
    pub series_4: Color32,
    pub series_5: Color32,
    pub series_6: Color32,
    pub series_7: Color32,
    pub series_8: Color32,
    pub series_9: Color32,
    pub series_10: Color32,
    pub series_11: Color32,
    pub series_12: Color32,
    /// The shading of the time a run was Held, under its lines.
    pub held: Color32,
    /// The shading of a window a result reads (Goal 13), under its lines.
    pub window: Color32,
    /// A result's limit drawn on the Results subtab (Goal 13, D149).
    pub limit: Color32,
    /// A result's point out of its limit on the Results subtab.
    pub out_of_limit: Color32,
}

impl Chart {
    /// The series colours in order.
    pub fn series(&self) -> [Color32; 12] {
        [
            self.series_1,
            self.series_2,
            self.series_3,
            self.series_4,
            self.series_5,
            self.series_6,
            self.series_7,
            self.series_8,
            self.series_9,
            self.series_10,
            self.series_11,
            self.series_12,
        ]
    }
}

/// The simulator window (Goal 22): the plant as it is beside what the tool
/// reads of it, and the mark of a fault in force by its layer. A mark also
/// has its layer's first letter, so it does not rest on colour alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sim {
    /// A true value.
    pub truth: Color32,
    /// The reading beside it.
    pub reading: Color32,
    pub actuation: Color32,
    pub physics: Color32,
    pub sensing: Color32,
    /// A line that carries gas or power.
    pub flow: Color32,
    /// What the simulator leaves out.
    pub not_modelled: Color32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Colors {
    pub panel: Panel,
    pub text: Text,
    pub border: Border,
    pub control: Control,
    pub accent: Accent,
    pub selection: Selection,
    pub error: Semantic,
    pub warning: Semantic,
    pub success: Semantic,
    pub viewport: Viewport,
    pub log: Log,
    pub interlock: Interlock,
    pub behavior: Behavior,
    pub recipe: Recipe,
    pub table: Table,
    pub chart: Chart,
    pub sim: Sim,
}

/// Spacing, in egui points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Space {
    pub xs: f32,
    pub s: f32,
    pub m: f32,
    pub l: f32,
    pub xl: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Radius {
    pub none: f32,
    pub s: f32,
    pub m: f32,
    pub l: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub control_height: f32,
    pub icon: f32,
    pub device_icon: f32,
    /// A gauge's dial, drawn smaller than a valve so its reading leads.
    pub gauge_icon: f32,
    pub tab_height: f32,
    pub tray_width: f32,
    /// The widest a question in a window of its own gets (Goal 25).
    pub dialog_width: f32,
    /// The interlock badge on a device icon (Goal 6).
    pub interlock_badge: f32,
    /// A node's width on the Behaviors canvas, at a zoom of 1 (Goal 7).
    pub behavior_node: f32,
    /// The space between two nodes of a tree, across and down.
    pub behavior_gap: f32,
    /// The Behaviors tab's right panel.
    pub behavior_panel_width: f32,
    /// An insert point on the Behaviors canvas, at a zoom of 1; large
    /// enough for a finger (Goal 14).
    pub behavior_insert: f32,
    /// The Recipe tab's list, on the right (Goal 9).
    pub recipe_list_width: f32,
    /// A parameter's title in a recipe table.
    pub recipe_label: f32,
    /// One value column of a recipe table.
    pub recipe_cell: f32,
    /// The smallest cell of the run screen's grid (Goal 10): one line of
    /// body text. Below it the canvas scrolls instead of shrinking.
    pub run_cell: f32,
    /// A corner anchor of the selected object in the run screen's edit
    /// mode, dragged to resize it: large enough for a finger (D113).
    pub run_anchor: f32,
    /// The edit panel on the right of the Run tab in edit mode: fixed, so
    /// the canvas never changes size during an edit (D113).
    pub run_panel_width: f32,
    /// A handle on the selected shape in the Manual tab's layout editor,
    /// dragged: a rectangle's corner, a line's vertex (Goal 14).
    pub layout_handle: f32,
    /// The layout editor's panel, on the right of the Manual tab: fixed,
    /// as the Run tab's is (D154).
    pub layout_panel_width: f32,
    /// The run list on the left of Datalog's Process data (Goal 12).
    pub run_list_width: f32,
    /// The chart's tray, on the right of Process data.
    pub chart_tray_width: f32,
    /// The least height of one pane of the chart.
    pub chart_pane: f32,
    /// The width of a chart's lines.
    pub chart_line: f32,
    /// The width of a pane's Y axis, the same in every pane so their time
    /// axes line up.
    pub chart_axis: f32,
    /// A part's symbol in the simulator window (Goal 22); its box is so many
    /// times as large.
    pub sim_part: f32,
    /// The panel on the right of the simulator window.
    pub sim_panel_width: f32,
    /// A short typed field: a date, or an axis's end.
    pub field: f32,
    pub border_width: f32,
    pub focus_width: f32,
}

/// Text sizes, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Font {
    pub small: f32,
    pub body: f32,
    pub heading: f32,
    pub value: f32,
    /// A reading beside its icon on the canvas.
    pub device_value: f32,
}

/// A theme with every token a concrete value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Theme {
    pub name: String,
    pub accent: Ramp,
    pub neutral: Ramp,
    pub color: Colors,
    pub space: Space,
    pub radius: Radius,
    pub size: Size,
    pub font: Font,
}

/// Defines `COLOR_TOKENS` and the access by token path from one list, so the
/// file format and the struct cannot disagree.
macro_rules! colors {
    ($($path:literal => $($field:ident).+),+ $(,)?) => {
        /// Every colour token, by the dotted path used in theme files and in
        /// `{reference}`s (without the leading `color.`).
        pub const COLOR_TOKENS: &[&str] = &[$($path),+];

        impl Theme {
            pub(crate) fn color_slot(&mut self, path: &str) -> Option<&mut Color32> {
                match path {
                    $($path => Some(&mut self.color.$($field).+),)+
                    _ => None,
                }
            }

            /// The colour token at `path`, if there is one.
            pub fn color_at(&self, path: &str) -> Option<Color32> {
                match path {
                    $($path => Some(self.color.$($field).+),)+
                    _ => None,
                }
            }
        }
    };
}

colors! {
    "panel.background" => panel.background,
    "panel.raised" => panel.raised,
    "panel.sunken" => panel.sunken,
    "panel.overlay" => panel.overlay,
    "text.primary" => text.primary,
    "text.secondary" => text.secondary,
    "text.disabled" => text.disabled,
    "text.on_accent" => text.on_accent,
    "border.default" => border.default,
    "border.strong" => border.strong,
    "border.focus" => border.focus,
    "control.background" => control.background,
    "control.hovered" => control.hovered,
    "control.pressed" => control.pressed,
    "control.disabled" => control.disabled,
    "control.text" => control.text,
    "accent.default" => accent.default,
    "accent.hovered" => accent.hovered,
    "accent.pressed" => accent.pressed,
    "accent.subtle" => accent.subtle,
    "selection.background" => selection.background,
    "selection.text" => selection.text,
    "selection.border" => selection.border,
    "error.text" => error.text,
    "error.background" => error.background,
    "error.border" => error.border,
    "warning.text" => warning.text,
    "warning.background" => warning.background,
    "warning.border" => warning.border,
    "success.text" => success.text,
    "success.background" => success.background,
    "success.border" => success.border,
    "viewport.background" => viewport.background,
    "viewport.grid" => viewport.grid,
    "viewport.line" => viewport.line,
    "viewport.label" => viewport.label,
    "viewport.guide" => viewport.guide,
    "viewport.device.outline" => viewport.device.outline,
    "viewport.device.inactive" => viewport.device.inactive,
    "viewport.device.active" => viewport.device.active,
    "viewport.device.manual" => viewport.device.manual,
    "viewport.device.moving" => viewport.device.moving,
    "viewport.device.fault" => viewport.device.fault,
    "viewport.device.selected" => viewport.device.selected,
    "log.denied" => log.denied,
    "interlock.blocked" => interlock.blocked,
    "interlock.overridden" => interlock.overridden,
    "interlock.tripped" => interlock.tripped,
    "behavior.idle" => behavior.idle,
    "behavior.running" => behavior.running,
    "behavior.succeeded" => behavior.succeeded,
    "behavior.failed" => behavior.failed,
    "behavior.held" => behavior.held,
    "behavior.aborting" => behavior.aborting,
    "behavior.aborted" => behavior.aborted,
    "behavior.halted" => behavior.halted,
    "behavior.link" => behavior.link,
    "behavior.insert" => behavior.insert,
    "recipe.marked" => recipe.marked,
    "recipe.ask" => recipe.ask,
    "recipe.running" => recipe.running,
    "table.stripe" => table.stripe,
    "chart.series_1" => chart.series_1,
    "chart.series_2" => chart.series_2,
    "chart.series_3" => chart.series_3,
    "chart.series_4" => chart.series_4,
    "chart.series_5" => chart.series_5,
    "chart.series_6" => chart.series_6,
    "chart.series_7" => chart.series_7,
    "chart.series_8" => chart.series_8,
    "chart.series_9" => chart.series_9,
    "chart.series_10" => chart.series_10,
    "chart.series_11" => chart.series_11,
    "chart.series_12" => chart.series_12,
    "chart.held" => chart.held,
    "chart.window" => chart.window,
    "chart.limit" => chart.limit,
    "chart.out_of_limit" => chart.out_of_limit,
    "sim.truth" => sim.truth,
    "sim.reading" => sim.reading,
    "sim.actuation" => sim.actuation,
    "sim.physics" => sim.physics,
    "sim.sensing" => sim.sensing,
    "sim.flow" => sim.flow,
    "sim.not_modelled" => sim.not_modelled,
}

macro_rules! metrics {
    ($($path:literal => $field:ident . $leaf:ident),+ $(,)?) => {
        /// Every metric token, by dotted path (`space.m`, `size.tray_width`).
        pub const METRIC_TOKENS: &[&str] = &[$($path),+];

        impl Theme {
            pub(crate) fn metric_slot(&mut self, path: &str) -> Option<&mut f32> {
                match path {
                    $($path => Some(&mut self.$field.$leaf),)+
                    _ => None,
                }
            }

            /// The metric token at `path`, if there is one.
            pub fn metric_at(&self, path: &str) -> Option<f32> {
                match path {
                    $($path => Some(self.$field.$leaf),)+
                    _ => None,
                }
            }
        }
    };
}

metrics! {
    "space.xs" => space.xs,
    "space.s" => space.s,
    "space.m" => space.m,
    "space.l" => space.l,
    "space.xl" => space.xl,
    "radius.none" => radius.none,
    "radius.s" => radius.s,
    "radius.m" => radius.m,
    "radius.l" => radius.l,
    "size.control_height" => size.control_height,
    "size.icon" => size.icon,
    "size.device_icon" => size.device_icon,
    "size.gauge_icon" => size.gauge_icon,
    "size.tab_height" => size.tab_height,
    "size.tray_width" => size.tray_width,
    "size.dialog_width" => size.dialog_width,
    "size.interlock_badge" => size.interlock_badge,
    "size.behavior_node" => size.behavior_node,
    "size.behavior_gap" => size.behavior_gap,
    "size.behavior_panel_width" => size.behavior_panel_width,
    "size.behavior_insert" => size.behavior_insert,
    "size.recipe_list_width" => size.recipe_list_width,
    "size.recipe_label" => size.recipe_label,
    "size.recipe_cell" => size.recipe_cell,
    "size.run_cell" => size.run_cell,
    "size.run_anchor" => size.run_anchor,
    "size.run_panel_width" => size.run_panel_width,
    "size.layout_handle" => size.layout_handle,
    "size.layout_panel_width" => size.layout_panel_width,
    "size.run_list_width" => size.run_list_width,
    "size.chart_tray_width" => size.chart_tray_width,
    "size.chart_pane" => size.chart_pane,
    "size.chart_line" => size.chart_line,
    "size.chart_axis" => size.chart_axis,
    "size.sim_part" => size.sim_part,
    "size.sim_panel_width" => size.sim_panel_width,
    "size.field" => size.field,
    "size.border_width" => size.border_width,
    "size.focus_width" => size.focus_width,
    "font.small" => font.small,
    "font.body" => font.body,
    "font.heading" => font.heading,
    "font.value" => font.value,
    "font.device_value" => font.device_value,
}

impl Theme {
    /// Contrast problems: each `text.primary` and `text.secondary` on each
    /// `panel` token, `text.on_accent` on the accent colours, and
    /// `control.text` on the control backgrounds, and `log.denied`, the
    /// three `interlock` colours, the behavior statuses, and the text
    /// colours of `sim` on each
    /// `panel` token, all of which must reach
    /// 4.5:1; and the chart's series on `panel.sunken`, 3:1. `text.disabled` is exempt by convention. Built-in themes have
    /// none; a user theme that has some still loads, with these as warnings.
    pub fn contrast_warnings(&self) -> Vec<String> {
        use crate::contrast_ratio;
        let c = &self.color;
        let mut out = Vec::new();
        let mut check = |fg_name: &str, fg: Color32, bg_name: &str, bg: Color32| {
            let ratio = contrast_ratio(fg, bg);
            if ratio < 4.5 {
                out.push(format!(
                    "contrast {ratio:.1}:1 of `{fg_name}` on `{bg_name}` is below 4.5:1"
                ));
            }
        };
        let panels = [
            ("panel.background", c.panel.background),
            ("panel.raised", c.panel.raised),
            ("panel.sunken", c.panel.sunken),
            ("panel.overlay", c.panel.overlay),
        ];
        for (fg_name, fg) in [
            ("text.primary", c.text.primary),
            ("text.secondary", c.text.secondary),
        ] {
            for (bg_name, bg) in panels {
                check(fg_name, fg, bg_name, bg);
            }
        }
        for (bg_name, bg) in [
            ("accent.default", c.accent.default),
            ("accent.hovered", c.accent.hovered),
            ("accent.pressed", c.accent.pressed),
        ] {
            check("text.on_accent", c.text.on_accent, bg_name, bg);
        }
        for (bg_name, bg) in [
            ("control.background", c.control.background),
            ("control.hovered", c.control.hovered),
            ("control.pressed", c.control.pressed),
        ] {
            check("control.text", c.control.text, bg_name, bg);
        }
        for (bg_name, bg) in panels {
            check("log.denied", c.log.denied, bg_name, bg);
            check("interlock.blocked", c.interlock.blocked, bg_name, bg);
            check("interlock.overridden", c.interlock.overridden, bg_name, bg);
            check("interlock.tripped", c.interlock.tripped, bg_name, bg);
            check("behavior.idle", c.behavior.idle, bg_name, bg);
            check("behavior.running", c.behavior.running, bg_name, bg);
            check("behavior.succeeded", c.behavior.succeeded, bg_name, bg);
            check("behavior.failed", c.behavior.failed, bg_name, bg);
            check("behavior.held", c.behavior.held, bg_name, bg);
            check("behavior.aborting", c.behavior.aborting, bg_name, bg);
            check("behavior.aborted", c.behavior.aborted, bg_name, bg);
            check("behavior.halted", c.behavior.halted, bg_name, bg);
            check("recipe.marked", c.recipe.marked, bg_name, bg);
            check("recipe.ask", c.recipe.ask, bg_name, bg);
            check("sim.truth", c.sim.truth, bg_name, bg);
            check("sim.reading", c.sim.reading, bg_name, bg);
            check("sim.actuation", c.sim.actuation, bg_name, bg);
            check("sim.physics", c.sim.physics, bg_name, bg);
            check("sim.sensing", c.sim.sensing, bg_name, bg);
            check("sim.not_modelled", c.sim.not_modelled, bg_name, bg);
        }
        // The running column holds values, marked or not.
        for (fg_name, fg) in [
            ("text.primary", c.text.primary),
            ("recipe.marked", c.recipe.marked),
            ("recipe.ask", c.recipe.ask),
        ] {
            check(fg_name, fg, "recipe.running", c.recipe.running);
        }
        // A striped row holds text and readings.
        for (fg_name, fg) in [
            ("text.primary", c.text.primary),
            ("text.secondary", c.text.secondary),
        ] {
            check(fg_name, fg, "table.stripe", c.table.stripe);
        }
        // A chart's lines are graphics, not text: 3:1 on the plot's
        // background, which is `panel.sunken`.
        for (n, fg) in c.chart.series().into_iter().enumerate() {
            let ratio = contrast_ratio(fg, c.panel.sunken);
            if ratio < 3.0 {
                out.push(format!(
                    "contrast {ratio:.1}:1 of `chart.series_{}` on `panel.sunken` is below 3:1",
                    n + 1
                ));
            }
        }
        for (name, fg) in [
            ("chart.limit", c.chart.limit),
            ("chart.out_of_limit", c.chart.out_of_limit),
        ] {
            let ratio = contrast_ratio(fg, c.panel.sunken);
            if ratio < 3.0 {
                out.push(format!(
                    "contrast {ratio:.1}:1 of `{name}` on `panel.sunken` is below 3:1"
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_token_has_a_slot_and_no_two_share_one() {
        let mut t = Theme::default();
        let mut seen = Vec::new();
        for (n, path) in COLOR_TOKENS.iter().enumerate() {
            let value = Color32::from_rgb(n as u8 + 1, 0, 0);
            *t.color_slot(path).unwrap() = value;
            assert_eq!(t.color_at(path), Some(value));
            seen.push(value);
        }
        // Setting one token did not disturb another.
        for (path, value) in COLOR_TOKENS.iter().zip(&seen) {
            assert_eq!(t.color_at(path), Some(*value), "{path}");
        }
        for (n, path) in METRIC_TOKENS.iter().enumerate() {
            *t.metric_slot(path).unwrap() = n as f32 + 1.0;
        }
        for (n, path) in METRIC_TOKENS.iter().enumerate() {
            assert_eq!(t.metric_at(path), Some(n as f32 + 1.0), "{path}");
        }
        assert_eq!(t.color_at("panel.nonsense"), None);
    }

    #[test]
    fn the_ramp_is_indexed_by_step_name() {
        let ramp = Ramp(std::array::from_fn(|i| Color32::from_rgb(i as u8, 0, 0)));
        assert_eq!(ramp.step(50), Some(Color32::from_rgb(0, 0, 0)));
        assert_eq!(ramp.step(900), Some(Color32::from_rgb(9, 0, 0)));
        assert_eq!(ramp.step(450), None);
    }
}
