//! The active theme and the library a picker shows.

use std::path::Path;

use vc_theme::{Entry, ExportForm, Library, Theme};

/// The theme used when nothing else can be.
pub const FALLBACK: &str = "dark";

pub struct ThemeState {
    library: Library,
    current: String,
    label: String,
    theme: Theme,
    warnings: Vec<String>,
    /// Bumped on every change, so the frame loop knows to re-apply.
    generation: u64,
}

impl ThemeState {
    /// Load the user themes in `dir` and start on `requested` if it is
    /// usable, otherwise on the fallback. The second value says why, when it
    /// was not possible, or that the directory could not be read.
    pub fn new(dir: Option<&Path>, requested: Option<&str>) -> (Self, Option<String>) {
        let library = Library::load(dir);
        let mut notice = library.problem().map(str::to_owned);
        let wanted = requested.and_then(|id| match library.get(id) {
            Ok((_, entry)) => Some(entry.id.clone()),
            Err(e) => {
                notice = Some(format!("theme `{id}` not applied: {e}; using {FALLBACK}"));
                None
            }
        });
        let current = wanted.unwrap_or_else(|| FALLBACK.to_owned());
        // The fallback is a built-in, or a user theme that resolved in its
        // place, so it is always there.
        let (theme, label, warnings) = match library.get(&current) {
            Ok((theme, entry)) => (theme.clone(), entry.label.clone(), entry.warnings.clone()),
            Err(_) => (Theme::default(), current.clone(), Vec::new()),
        };
        let state = ThemeState {
            library,
            current,
            label,
            theme,
            warnings,
            generation: 1,
        };
        (state, notice)
    }

    pub fn entries(&self) -> Vec<Entry> {
        self.library.entries().cloned().collect()
    }

    pub fn current_id(&self) -> &str {
        &self.current
    }

    pub fn current_label(&self) -> &str {
        &self.label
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
        let (theme, entry) = self.library.get(id).map_err(|e| e.to_string())?;
        let (theme, id, label, warnings) = (
            theme.clone(),
            entry.id.clone(),
            entry.label.clone(),
            entry.warnings.clone(),
        );
        self.current = id;
        self.label = label;
        self.theme = theme;
        self.warnings = warnings;
        self.generation += 1;
        Ok(())
    }

    /// Read the themes directory again. The active theme follows its file;
    /// if it can no longer be used it stays on screen and the reason is
    /// returned.
    pub fn reload(&mut self) -> Option<String> {
        self.library.reload();
        if let Some(problem) = self.library.problem() {
            return Some(problem.to_owned());
        }
        let current = self.current.clone();
        self.select(&current).err().map(|e| {
            format!(
                "theme `{}` kept, but its file no longer loads: {e}",
                self.label
            )
        })
    }

    /// Copy a theme file into the themes directory. Returns its id.
    pub fn import(&mut self, path: &Path) -> Result<String, String> {
        self.library.import(path).map_err(|e| e.to_string())
    }

    /// Write theme `id` to `path`.
    pub fn export(&self, id: &str, form: ExportForm, path: &Path) -> Result<(), String> {
        self.library
            .export(id, form, path)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("vc-operator-themes-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const AMBER: &str = r##"{"name": "Amber", "base": "dark", "accent": {"seed": "#ffb000"}}"##;

    #[test]
    fn starts_on_the_requested_theme_or_falls_back_with_a_reason() {
        let (s, notice) = ThemeState::new(None, Some("light"));
        assert_eq!((s.current_id(), notice), ("light", None));
        let (s, notice) = ThemeState::new(None, None);
        assert_eq!((s.current_id(), notice), (FALLBACK, None));
        let (s, notice) = ThemeState::new(None, Some("nope"));
        assert_eq!(s.current_id(), FALLBACK);
        assert!(notice.unwrap().contains("`nope`"));
    }

    #[test]
    fn selecting_changes_the_theme_and_a_bad_choice_changes_nothing() {
        let (mut s, _) = ThemeState::new(None, Some("dark"));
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
                .map(|e| e.label.clone())
                .collect::<Vec<_>>(),
            ["Light", "Dark"]
        );
    }

    #[test]
    fn a_saved_theme_that_broke_falls_back_and_names_the_token() {
        let t = TempDir::new("saved");
        std::fs::write(
            t.0.join("amber.json"),
            r##"{"name": "Amber", "base": "dark", "color": {"text": {"primary": "red"}}}"##,
        )
        .unwrap();
        let (s, notice) = ThemeState::new(Some(&t.0), Some("amber"));
        assert_eq!(s.current_id(), FALLBACK);
        assert!(notice.unwrap().contains("text.primary"));
    }

    #[test]
    fn reload_follows_the_active_file_and_keeps_it_if_it_breaks() {
        let t = TempDir::new("reload");
        let file = t.0.join("amber.json");
        std::fs::write(&file, AMBER).unwrap();
        let (mut s, _) = ThemeState::new(Some(&t.0), Some("amber"));
        assert_eq!(s.current_label(), "Amber");

        std::fs::write(
            &file,
            r##"{"name": "Amber", "base": "dark", "size": {"icon": 31}}"##,
        )
        .unwrap();
        assert_eq!(s.reload(), None);
        assert_eq!(s.theme().size.icon, 31.0);

        std::fs::write(&file, "{").unwrap();
        let (before, generation) = (s.theme().clone(), s.generation());
        assert!(s.reload().unwrap().contains("kept"));
        assert_eq!((s.theme(), s.generation()), (&before, generation));
        assert_eq!(s.current_id(), "amber");
    }
}
