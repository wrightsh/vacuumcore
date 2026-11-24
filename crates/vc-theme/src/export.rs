//! Writing a theme out as a file.

use serde_json::{Map, Value, json};

use crate::color::is_dark;
use crate::tokens::{COLOR_TOKENS, METRIC_TOKENS, RAMP_STEPS};
use crate::{FORMAT, Theme, format_hex};

fn insert(root: &mut Map<String, Value>, path: &str, value: Value) {
    let mut parts: Vec<&str> = path.split('.').collect();
    let leaf = parts.pop().unwrap_or(path);
    let mut node = root;
    for part in parts {
        let entry = node
            .entry(part.to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
        match entry {
            Value::Object(map) => node = map,
            _ => return,
        }
    }
    node.insert(leaf.to_owned(), value);
}

impl Theme {
    /// This theme as a *standalone* file: every token, concrete, with
    /// `base` set to the nearest built-in theme so it loads anywhere.
    pub fn to_standalone_json(&self) -> String {
        let base = if is_dark(self.color.panel.background) {
            "dark"
        } else {
            "light"
        };
        let ramp = |ramp: &crate::Ramp| {
            let mut m = Map::new();
            for (step, color) in RAMP_STEPS.iter().zip(ramp.0) {
                m.insert(step.to_string(), json!(format_hex(color)));
            }
            Value::Object(m)
        };
        let mut root = Map::new();
        root.insert("format".into(), json!(FORMAT));
        root.insert("name".into(), json!(self.name));
        root.insert("base".into(), json!(base));
        root.insert("accent".into(), ramp(&self.accent));
        root.insert("neutral".into(), ramp(&self.neutral));
        let mut colors = Map::new();
        for path in COLOR_TOKENS {
            if let Some(color) = self.color_at(path) {
                insert(&mut colors, path, json!(format_hex(color)));
            }
        }
        root.insert("color".into(), Value::Object(colors));
        for path in METRIC_TOKENS {
            if let Some(value) = self.metric_at(path) {
                insert(&mut root, path, json!(value));
            }
        }
        let mut text = serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default();
        text.push('\n');
        text
    }
}
