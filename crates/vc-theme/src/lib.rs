//! Design tokens, theme files, and their mapping onto egui.
//!
//! Nothing in the operator application names a colour, a spacing, or a size
//! directly. It reads a token from a [`Theme`], and the active theme says
//! what the token is. See `docs/goals/goal-04-operator-application.md` for
//! the design.
//!
//! ```text
//! theme file ─> ThemeSource (partial, as written)
//!                  │  merge onto the base chain, resolve references and the ramp
//!                  v
//!               Theme (every token a concrete value) ─> egui Style + custom widgets
//! ```
//!
//! This crate depends on `egui` and no other VacuumCore crate.

#![forbid(unsafe_code)]

mod apply;
mod color;
mod error;
mod export;
mod library;
mod resolve;
mod source;
mod tokens;

pub use apply::{apply, style};
pub use color::{contrast_ratio, format_hex, parse_hex, ramp_from_seed};
pub use error::ThemeError;
pub use library::{Entry, ExportForm, Library, LibraryError, Origin, file_name_for};
pub use resolve::{Resolved, resolve, resolve_builtin};
pub use source::{FORMAT, ThemeSource};
pub use tokens::{
    Accent, Border, COLOR_TOKENS, Colors, Control, Device, Font, METRIC_TOKENS, Panel, RAMP_STEPS,
    Radius, Ramp, Selection, Semantic, Sim, Size, Space, Text, Theme, Viewport,
};

/// The built-in theme sources, as files in the same format as user themes.
pub const LIGHT_JSON: &str = include_str!("../../../themes/light.json");
pub const DARK_JSON: &str = include_str!("../../../themes/dark.json");

/// Names of the built-in themes, in the order a picker lists them.
pub const BUILTIN_NAMES: [&str; 2] = ["light", "dark"];

/// The parsed source of a built-in theme, or `None` for any other name.
pub fn builtin_source(name: &str) -> Option<ThemeSource> {
    let (file, text) = match name {
        "light" => ("themes/light.json", LIGHT_JSON),
        "dark" => ("themes/dark.json", DARK_JSON),
        _ => return None,
    };
    // The built-in files are tested; failing to parse one is a build error
    // caught by `cargo test`.
    let mut source = ThemeSource::parse(file, text).ok()?;
    source.builtin = true;
    Some(source)
}

#[cfg(test)]
mod tests {
    use egui::Color32;

    use super::*;

    fn builtin(name: &str) -> Theme {
        let source = builtin_source(name).expect("a built-in theme");
        resolve_builtin(&source).expect("resolves").theme
    }

    fn source(text: &str) -> ThemeSource {
        ThemeSource::parse("user.json", text).expect("parses")
    }

    fn error(text: &str) -> ThemeError {
        resolve_builtin(&source(text)).expect_err("should not resolve")
    }

    #[test]
    fn the_built_in_themes_are_complete_in_their_own_files() {
        for name in BUILTIN_NAMES {
            let s = builtin_source(name).unwrap();
            assert_eq!(s.base, None, "{name}");
            assert!(s.warnings.is_empty(), "{name}: {:?}", s.warnings);
            for token in COLOR_TOKENS {
                assert!(s.colors.contains_key(*token), "{name} lacks colour {token}");
            }
            for token in METRIC_TOKENS {
                assert!(
                    s.metrics.contains_key(*token),
                    "{name} lacks metric {token}"
                );
            }
            assert_eq!(s.colors.len(), COLOR_TOKENS.len(), "{name}");
            assert_eq!(s.metrics.len(), METRIC_TOKENS.len(), "{name}");
        }
    }

    #[test]
    fn the_built_in_themes_meet_the_contrast_rule() {
        for name in BUILTIN_NAMES {
            let r = resolve_builtin(&builtin_source(name).unwrap()).unwrap();
            assert!(r.warnings.is_empty(), "{name}: {:#?}", r.warnings);
        }
    }

    /// A match's capacitors are drawn in the inactive fill on either (D196).
    #[test]
    fn a_mark_in_the_inactive_fill_is_seen_on_active_and_manual() {
        for name in BUILTIN_NAMES {
            let device = builtin(name).color.viewport.device;
            assert_ne!(device.active, device.manual, "{name}");
            for fill in [device.active, device.manual] {
                let ratio = contrast_ratio(device.inactive, fill);
                assert!(ratio >= 3.0, "{name}: {ratio}");
            }
        }
    }

    #[test]
    fn light_and_dark_differ_where_they_should() {
        let (light, dark) = (builtin("light"), builtin("dark"));
        assert!(light.color.panel.background.r() > 200);
        assert!(dark.color.panel.background.r() < 60);
        assert_eq!(light.size, dark.size);
    }

    #[test]
    fn the_light_themes_neutrals_are_a_warm_grey() {
        // D156: the light theme's neutral seed is #93918c, a slightly warm grey.
        let light = builtin("light");
        assert_eq!(format_hex(light.color.panel.background), "#f6f5f3");
        assert_eq!(format_hex(light.color.panel.sunken), "#dbd9d6");
        assert_eq!(format_hex(light.color.border.default), "#c0bfba");
        assert_eq!(format_hex(light.color.text.primary), "#1b1a19");
        // The dark theme keeps its blue-grey seed.
        let dark = builtin("dark");
        assert_eq!(format_hex(dark.color.panel.background), "#191b1d");
    }

    #[test]
    fn a_theme_that_sets_only_an_accent_seed_is_complete() {
        let r = resolve_builtin(&source(
            r##"{"name": "Amber", "base": "dark", "accent": {"seed": "#ffb000"}}"##,
        ))
        .unwrap();
        let dark = builtin("dark");
        // Everything that refers to the accent changed with it…
        assert_ne!(r.theme.accent, dark.accent);
        assert_ne!(r.theme.color.accent.default, dark.color.accent.default);
        assert_ne!(
            r.theme.color.selection.background,
            dark.color.selection.background
        );
        // …and nothing else did.
        assert_eq!(r.theme.neutral, dark.neutral);
        assert_eq!(r.theme.color.panel, dark.color.panel);
        assert_eq!(r.theme.size, dark.size);
        assert_eq!(r.theme.name, "Amber");
        // Every token has a value.
        for token in COLOR_TOKENS {
            assert_ne!(
                r.theme.color_at(token),
                Some(Color32::TRANSPARENT),
                "{token}"
            );
        }
        for token in METRIC_TOKENS {
            assert!(r.theme.metric_at(token).unwrap_or(-1.0) >= 0.0, "{token}");
        }
    }

    #[test]
    fn a_theme_gives_only_what_it_changes() {
        let r = resolve_builtin(&source(
            r##"{"name": "Fab Amber", "base": "dark", "accent": {"seed": "#ffb000"},
                "color": {"panel": {"background": "#101214"},
                          "selection": {"background": "{accent.700}"},
                          "viewport": {"device": {"active": "#00c060"}}},
                "size": {"control_height": 40}}"##,
        ))
        .unwrap();
        let t = r.theme;
        assert_eq!(
            t.color.panel.background,
            Color32::from_rgb(0x10, 0x12, 0x14)
        );
        assert_eq!(t.color.selection.background, t.accent.step(700).unwrap());
        assert_eq!(
            t.color.viewport.device.active,
            Color32::from_rgb(0, 0xc0, 0x60)
        );
        assert_eq!(t.size.control_height, 40.0);
        // Not given: from the base.
        assert_eq!(t.color.panel.raised, builtin("dark").color.panel.raised);
        assert_eq!(t.size.tray_width, builtin("dark").size.tray_width);
    }

    #[test]
    fn references_follow_chains_and_see_the_themes_own_values() {
        let r = resolve_builtin(&source(
            r##"{"name": "x", "base": "light", "color": {
                "text": {"primary": "{text.secondary}", "secondary": "#112233"}}}"##,
        ))
        .unwrap();
        // A reference resolves after inheritance: it sees this theme's secondary.
        assert_eq!(
            r.theme.color.text.primary,
            Color32::from_rgb(0x11, 0x22, 0x33)
        );
        // And something in the base that refers to text.primary follows.
        assert_eq!(
            r.theme.color.viewport.label,
            Color32::from_rgb(0x11, 0x22, 0x33)
        );
    }

    #[test]
    fn a_ramp_can_take_a_seed_and_then_single_steps() {
        let r = resolve_builtin(&source(
            r##"{"name": "x", "base": "dark",
                "accent": {"seed": "#00aa66", "500": "#ff0000"}}"##,
        ))
        .unwrap();
        assert_eq!(r.theme.accent.step(500), Some(Color32::from_rgb(255, 0, 0)));
        assert_ne!(r.theme.accent.step(400), builtin("dark").accent.step(400));
        // Steps alone, without a seed, change only those steps.
        let r = resolve_builtin(&source(
            r##"{"name": "x", "base": "dark", "accent": {"500": "#ff0000"}}"##,
        ))
        .unwrap();
        assert_eq!(r.theme.accent.step(500), Some(Color32::from_rgb(255, 0, 0)));
        assert_eq!(r.theme.accent.step(400), builtin("dark").accent.step(400));
    }

    #[test]
    fn a_chain_of_user_themes_ends_at_a_built_in() {
        let mid = source(
            r##"{"name": "mid", "base": "dark", "color": {"panel": {"raised": "#222222"}}}"##,
        );
        let leaf = source(r##"{"name": "leaf", "base": "mid", "size": {"icon": 20}}"##);
        let find = |name: &str| (name == "mid").then(|| mid.clone());
        let r = resolve(&leaf, &find).unwrap();
        assert_eq!(
            r.theme.color.panel.raised,
            Color32::from_rgb(0x22, 0x22, 0x22)
        );
        assert_eq!(r.theme.size.icon, 20.0);
        assert_eq!(
            r.theme.color.panel.background,
            builtin("dark").color.panel.background
        );
    }

    #[test]
    fn every_error_names_the_file_and_the_token() {
        let e = error(r##"{"name": "x", "base": "dark", "color": {"text": {"primary": "red"}}}"##);
        assert_eq!(
            (e.file.as_str(), e.token.as_deref()),
            ("user.json", Some("text.primary"))
        );
        assert!(e.problem.contains("not a colour"), "{e}");

        let e = error(
            r##"{"name": "x", "base": "dark", "color": {"text": {"primary": "{nope.nope}"}}}"##,
        );
        assert_eq!(e.token.as_deref(), Some("text.primary"));
        assert!(e.problem.contains("not a colour token"), "{e}");

        let e = error(
            r##"{"name": "x", "base": "dark", "color": {"text": {"primary": "{accent.55}"}}}"##,
        );
        assert!(e.problem.contains("50, 100"), "{e}");

        let e = error(
            r##"{"name": "x", "base": "dark", "color": {
                "text": {"primary": "{text.secondary}", "secondary": "{text.primary}"}}}"##,
        );
        assert!(e.problem.starts_with("reference loop: "), "{e}");
        assert!(e.problem.contains("text.primary") && e.problem.contains("text.secondary"));

        let e = error(r#"{"name": "x", "base": "nowhere"}"#);
        assert_eq!(e.token.as_deref(), Some("base"));
        assert!(e.problem.contains("`nowhere` not found"), "{e}");
    }

    #[test]
    fn a_base_loop_and_a_theme_with_no_base_are_errors() {
        let a = source(r#"{"name": "a", "base": "b"}"#);
        let b = source(r#"{"name": "b", "base": "a"}"#);
        let find = |n: &str| match n {
            "a" => Some(a.clone()),
            "b" => Some(b.clone()),
            _ => None,
        };
        let e = resolve(&a, &find).unwrap_err();
        assert!(e.problem.contains("base loop: a -> b -> a"), "{e}");

        // A chain must end at a built-in, even if the file is complete.
        let e = error(r#"{"name": "x"}"#);
        assert_eq!(e.token.as_deref(), Some("base"));
        assert!(e.problem.contains("must end at a built-in"), "{e}");
        let mut complete = builtin_source("dark").unwrap();
        complete.builtin = false;
        assert!(resolve_builtin(&complete).is_err());
    }

    #[test]
    fn a_user_theme_cannot_shadow_a_built_in_base() {
        let impostor = source(r#"{"name": "dark", "base": "light"}"#);
        let find = |_: &str| Some(impostor.clone());
        let leaf = source(r#"{"name": "x", "base": "dark"}"#);
        let r = resolve(&leaf, &find).unwrap();
        assert_eq!(r.theme.color.panel, builtin("dark").color.panel);
    }

    #[test]
    fn unknown_keys_and_poor_contrast_load_with_warnings() {
        let r = resolve_builtin(&source(
            r##"{"name": "x", "base": "dark", "future_key": true,
                "color": {"text": {"primary": "#202020"}}}"##,
        ))
        .unwrap();
        assert!(
            r.warnings.iter().any(|w| w.contains("future_key")),
            "{:?}",
            r.warnings
        );
        assert!(
            r.warnings
                .iter()
                .any(|w| w.contains("`text.primary` on `panel.background`"))
        );
    }

    #[test]
    fn a_standalone_export_round_trips() {
        for name in BUILTIN_NAMES {
            let original = builtin(name);
            let file = original.to_standalone_json();
            let reread = ThemeSource::parse("export.json", &file).unwrap();
            assert_eq!(reread.base.as_deref(), Some(name), "nearest built-in");
            assert!(reread.warnings.is_empty());
            let again = resolve_builtin(&reread).unwrap();
            assert_eq!(again.theme, original, "{name}");
        }
        // A customised theme too, and the export loads against the other base.
        let custom = resolve_builtin(&source(
            r##"{"name": "Fab Amber", "base": "dark", "accent": {"seed": "#ffb000"},
                "size": {"control_height": 40}}"##,
        ))
        .unwrap()
        .theme;
        let again =
            resolve_builtin(&ThemeSource::parse("e.json", &custom.to_standalone_json()).unwrap())
                .unwrap()
                .theme;
        assert_eq!(again, custom);
    }

    #[test]
    fn applying_a_theme_sets_the_egui_style_and_switching_replaces_it() {
        let ctx = egui::Context::default();
        let (light, dark) = (builtin("light"), builtin("dark"));
        apply(&ctx, &dark);
        let style = ctx.global_style();
        assert_eq!(style.visuals.panel_fill, dark.color.panel.background);
        assert_eq!(
            style.visuals.selection.bg_fill,
            dark.color.selection.background
        );
        assert_eq!(
            style.visuals.widgets.inactive.bg_fill,
            dark.color.control.background
        );
        assert_eq!(style.visuals.error_fg_color, dark.color.error.text);
        // A striped table's rows, as the Run screen's table paints them.
        assert_eq!(style.visuals.faint_bg_color, dark.color.table.stripe);
        assert_eq!(style.spacing.interact_size.y, dark.size.control_height);
        assert!(style.visuals.dark_mode);

        apply(&ctx, &light);
        let style = ctx.global_style();
        assert_eq!(style.visuals.panel_fill, light.color.panel.background);
        assert!(!style.visuals.dark_mode);
    }
}
