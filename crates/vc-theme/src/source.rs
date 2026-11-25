//! A theme file as written: partial, with references unresolved.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::tokens::{COLOR_TOKENS, METRIC_TOKENS, RAMP_STEPS};
use crate::{ThemeError, parse_hex};

/// The theme file format this program reads. A file with a higher `format`
/// is refused.
pub const FORMAT: u64 = 1;

/// One accent or neutral ramp as written: a seed, single steps, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RampSource {
    /// `#rrggbb` from which all ten steps are computed.
    pub seed: Option<String>,
    /// Steps given by hand; applied after the seed.
    pub steps: BTreeMap<u16, String>,
}

/// A parsed theme file. Colours are kept as written (`#rrggbb` or
/// `{reference}`); nothing is resolved until [`resolve`](crate::resolve).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThemeSource {
    /// Where it came from, for messages.
    pub file: String,
    /// One of the themes compiled into the binary. Never set from a file.
    pub builtin: bool,
    pub name: String,
    /// The theme this one inherits from.
    pub base: Option<String>,
    pub accent: RampSource,
    pub neutral: RampSource,
    /// Colour tokens given, by dotted path.
    pub colors: BTreeMap<String, String>,
    /// Metric tokens given, by dotted path.
    pub metrics: BTreeMap<String, f32>,
    /// Keys the program does not know. They never stop a theme loading.
    pub warnings: Vec<String>,
}

/// The leaves of nested objects, with dotted paths.
fn leaves<'a>(prefix: &str, map: &'a Map<String, Value>, out: &mut Vec<(String, &'a Value)>) {
    for (key, value) in map {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            Value::Object(inner) => leaves(&path, inner, out),
            other => out.push((path, other)),
        }
    }
}

impl ThemeSource {
    /// Parse a theme file. `file` is used in messages.
    pub fn parse(file: &str, text: &str) -> Result<Self, ThemeError> {
        let err = |token: Option<&str>, problem: String| ThemeError::new(file, token, problem);
        let root: Value =
            serde_json::from_str(text).map_err(|e| err(None, format!("not valid JSON: {e}")))?;
        let Value::Object(root) = root else {
            return Err(err(None, "the top level must be an object".into()));
        };

        let mut source = ThemeSource {
            file: file.to_owned(),
            ..ThemeSource::default()
        };

        match root.get("format") {
            None => {}
            Some(Value::Number(n)) if n.as_u64().is_some() => {
                let format = n.as_u64().unwrap_or(0);
                if format > FORMAT {
                    return Err(err(
                        Some("format"),
                        format!(
                            "format {format} is newer than this program reads (format {FORMAT}); \
                             update VacuumCore to use this theme"
                        ),
                    ));
                }
            }
            Some(_) => return Err(err(Some("format"), "must be a whole number".into())),
        }
        source.name = match root.get("name") {
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_owned(),
            Some(_) => return Err(err(Some("name"), "must be a non-empty string".into())),
            None => return Err(err(Some("name"), "missing".into())),
        };
        source.base = match root.get("base") {
            None => None,
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_owned()),
            Some(_) => return Err(err(Some("base"), "must be a non-empty string".into())),
        };

        for (key, value) in &root {
            match key.as_str() {
                "format" | "name" | "base" => {}
                "accent" | "neutral" => {
                    let ramp = Self::ramp(file, key, value, &mut source.warnings)?;
                    if key == "accent" {
                        source.accent = ramp;
                    } else {
                        source.neutral = ramp;
                    }
                }
                "color" => {
                    let Value::Object(map) = value else {
                        return Err(err(Some("color"), "must be an object".into()));
                    };
                    let mut found = Vec::new();
                    leaves("", map, &mut found);
                    for (path, value) in found {
                        let Value::String(text) = value else {
                            return Err(err(
                                Some(&path),
                                "a colour must be a string: `#rrggbb`, `#rrggbbaa`, or `{reference}`"
                                    .into(),
                            ));
                        };
                        if COLOR_TOKENS.contains(&path.as_str()) {
                            source.colors.insert(path, text.trim().to_owned());
                        } else {
                            source
                                .warnings
                                .push(format!("unknown token `color.{path}` ignored"));
                        }
                    }
                }
                "space" | "radius" | "size" | "font" => {
                    let Value::Object(map) = value else {
                        return Err(err(Some(key), "must be an object".into()));
                    };
                    let mut found = Vec::new();
                    leaves(key, map, &mut found);
                    for (path, value) in found {
                        let number = value.as_f64().filter(|n| n.is_finite() && *n >= 0.0);
                        let Some(number) = number else {
                            return Err(err(
                                Some(&path),
                                "a metric must be a number of points, zero or more".into(),
                            ));
                        };
                        if METRIC_TOKENS.contains(&path.as_str()) {
                            source.metrics.insert(path, number as f32);
                        } else {
                            source
                                .warnings
                                .push(format!("unknown token `{path}` ignored"));
                        }
                    }
                }
                other => source
                    .warnings
                    .push(format!("unknown key `{other}` ignored")),
            }
        }
        Ok(source)
    }

    fn ramp(
        file: &str,
        which: &str,
        value: &Value,
        warnings: &mut Vec<String>,
    ) -> Result<RampSource, ThemeError> {
        let err = |token: &str, problem: &str| ThemeError::new(file, Some(token), problem);
        let Value::Object(map) = value else {
            return Err(err(which, "must be an object with a `seed` or steps"));
        };
        let mut ramp = RampSource::default();
        for (key, value) in map {
            let token = format!("{which}.{key}");
            let text = match value {
                Value::String(s) => s.trim().to_owned(),
                _ => return Err(err(&token, "must be a colour string like `#rrggbb`")),
            };
            if key == "seed" {
                if parse_hex(&text).is_none() {
                    return Err(err(&token, "the seed must be `#rrggbb`"));
                }
                ramp.seed = Some(text);
            } else if let Some(step) = key.parse::<u16>().ok().filter(|s| RAMP_STEPS.contains(s)) {
                if parse_hex(&text).is_none() {
                    return Err(err(&token, "a ramp step must be `#rrggbb`"));
                }
                ramp.steps.insert(step, text);
            } else {
                warnings.push(format!("unknown key `{token}` ignored"));
            }
        }
        Ok(ramp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(text: &str) -> ThemeError {
        ThemeError::clone(&ThemeSource::parse("t.json", text).unwrap_err())
    }

    #[test]
    fn a_minimal_file_parses() {
        let s = ThemeSource::parse(
            "t.json",
            r##"{"name": "Amber", "base": "dark", "accent": {"seed": "#ffb000"}}"##,
        )
        .unwrap();
        assert_eq!(
            (s.name.as_str(), s.base.as_deref()),
            ("Amber", Some("dark"))
        );
        assert_eq!(s.accent.seed.as_deref(), Some("#ffb000"));
        assert!(s.colors.is_empty() && s.warnings.is_empty());
    }

    #[test]
    fn nested_colours_and_metrics_are_flattened() {
        let s = ThemeSource::parse(
            "t.json",
            r##"{"name": "x", "color": {"panel": {"background": "#101214"},
                "viewport": {"device": {"active": "{success.text}"}}},
                "size": {"control_height": 40}, "space": {"m": 10.5}}"##,
        )
        .unwrap();
        assert_eq!(s.colors["panel.background"], "#101214");
        assert_eq!(s.colors["viewport.device.active"], "{success.text}");
        assert_eq!(s.metrics["size.control_height"], 40.0);
        assert_eq!(s.metrics["space.m"], 10.5);
    }

    #[test]
    fn unknown_keys_are_warnings_not_errors() {
        let s = ThemeSource::parse(
            "t.json",
            r##"{"name": "x", "future": 1, "color": {"panel": {"glow": "#000000"}},
                "size": {"hologram": 3}, "accent": {"seed": "#ffb000", "950": "#000000"}}"##,
        )
        .unwrap();
        assert_eq!(s.warnings.len(), 4, "{:?}", s.warnings);
        assert!(s.warnings.iter().any(|w| w.contains("color.panel.glow")));
        assert!(s.colors.is_empty() && s.metrics.is_empty());
    }

    #[test]
    fn errors_name_the_file_and_the_token() {
        let e = problem("{");
        assert_eq!((e.file.as_str(), e.token), ("t.json", None));
        assert!(e.problem.contains("not valid JSON"));
        assert_eq!(problem("[]").problem, "the top level must be an object");
        assert_eq!(problem("{}").token.as_deref(), Some("name"));
        assert_eq!(problem(r#"{"name": 3}"#).token.as_deref(), Some("name"));
        assert_eq!(
            problem(r#"{"name": "x", "base": 3}"#).token.as_deref(),
            Some("base")
        );
        let e = problem(r#"{"name": "x", "color": {"text": {"primary": 5}}}"#);
        assert_eq!(e.token.as_deref(), Some("text.primary"));
        let e = problem(r#"{"name": "x", "size": {"control_height": "tall"}}"#);
        assert_eq!(e.token.as_deref(), Some("size.control_height"));
        let e = problem(r#"{"name": "x", "space": {"m": -1}}"#);
        assert_eq!(e.token.as_deref(), Some("space.m"));
        let e = problem(r#"{"name": "x", "accent": {"seed": "red"}}"#);
        assert_eq!(e.token.as_deref(), Some("accent.seed"));
        let e = problem(r#"{"name": "x", "accent": {"500": "nope"}}"#);
        assert_eq!(e.token.as_deref(), Some("accent.500"));
    }

    #[test]
    fn a_newer_format_is_refused_with_that_reason() {
        let e = problem(r#"{"format": 2, "name": "x"}"#);
        assert_eq!(e.token.as_deref(), Some("format"));
        assert!(e.problem.contains("newer"), "{}", e.problem);
        assert!(ThemeSource::parse("t.json", r#"{"format": 1, "name": "x"}"#).is_ok());
        assert_eq!(
            problem(r#"{"format": "one", "name": "x"}"#)
                .token
                .as_deref(),
            Some("format")
        );
    }
}
