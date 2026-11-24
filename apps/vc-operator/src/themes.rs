//! The active theme and the list a picker shows.

use vc_theme::{BUILTIN_NAMES, Theme, builtin_source, resolve_builtin};

/// The theme used when nothing else can be.
pub const FALLBACK: &str = "dark";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// What is saved and what `--theme` names.
    pub id: String,
    /// What the picker shows.
    pub label: String,
}

pub struct ThemeState {
    entries: Vec<Entry>,
    current: String,
    theme: Theme,
    warnings: Vec<String>,
    /// Bumped on every change, so the frame loop knows to re-apply.
    generation: u64,
}

fn title(id: &str) -> String {
    let mut chars = id.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn resolve_id(id: &str) -> Result<(Theme, Vec<String>), String> {
    let source = builtin_source(id).ok_or_else(|| format!("no theme called `{id}`"))?;
    let resolved = resolve_builtin(&source).map_err(|e| e.to_string())?;
    Ok((resolved.theme, resolved.warnings))
}

impl ThemeState {
    /// Start on `requested` if it resolves, otherwise on the fallback. The
    /// second value says why, when it was not possible.
    pub fn new(requested: Option<&str>) -> (Self, Option<String>) {
        let entries = BUILTIN_NAMES
            .iter()
            .map(|id| Entry {
                id: (*id).to_owned(),
                label: title(id),
            })
            .collect();
        let (id, theme, warnings, notice) = match requested.map(|r| (r, resolve_id(r))) {
            Some((id, Ok((theme, warnings)))) => (id.to_owned(), theme, warnings, None),
            other => {
                let notice = other.and_then(|(id, r)| {
                    r.err()
                        .map(|e| format!("theme `{id}` not applied: {e}; using {FALLBACK}"))
                });
                // The fallback is a built-in; it resolves.
                let (theme, warnings) = resolve_id(FALLBACK).unwrap_or_default();
                (FALLBACK.to_owned(), theme, warnings, notice)
            }
        };
        let state = ThemeState {
            entries,
            current: id,
            theme,
            warnings,
            generation: 1,
        };
        (state, notice)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn current_id(&self) -> &str {
        &self.current
    }

    pub fn current_label(&self) -> String {
        title(&self.current)
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Switch to `id`. On failure nothing changes and the reason is
    /// returned.
    pub fn select(&mut self, id: &str) -> Result<(), String> {
        let (theme, warnings) = resolve_id(id)?;
        self.current = id.to_owned();
        self.theme = theme;
        self.warnings = warnings;
        self.generation += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_on_the_requested_theme_or_falls_back_with_a_reason() {
        let (s, notice) = ThemeState::new(Some("light"));
        assert_eq!((s.current_id(), notice), ("light", None));
        let (s, notice) = ThemeState::new(None);
        assert_eq!((s.current_id(), notice), (FALLBACK, None));
        let (s, notice) = ThemeState::new(Some("nope"));
        assert_eq!(s.current_id(), FALLBACK);
        assert!(notice.unwrap().contains("`nope`"));
    }

    #[test]
    fn selecting_changes_the_theme_and_a_bad_choice_changes_nothing() {
        let (mut s, _) = ThemeState::new(Some("dark"));
        let before = (s.theme().clone(), s.generation());
        s.select("light").unwrap();
        assert_ne!(s.theme(), &before.0);
        assert!(s.generation() > before.1);
        let g = s.generation();
        assert!(s.select("nope").is_err());
        assert_eq!((s.current_id(), s.generation()), ("light", g));
        assert_eq!(
            s.entries()
                .iter()
                .map(|e| e.label.as_str())
                .collect::<Vec<_>>(),
            ["Light", "Dark"]
        );
    }
}
