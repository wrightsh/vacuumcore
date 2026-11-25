//! The themes a user can pick from: the built-in ones plus one JSON file
//! each in a directory. The directory is read when the library is loaded;
//! it is not watched.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::{BUILTIN_NAMES, Theme, ThemeError, ThemeSource, builtin_source, resolve};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Builtin,
    User,
}

/// How [`Library::export`] writes a theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportForm {
    /// The file as written, still depending on its base.
    AsWritten,
    /// Every token, concrete, so it loads anywhere.
    Standalone,
}

/// One line of a theme picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// What is saved and what `--theme` names: the lower-case theme name.
    /// A file that cannot own that name has `file:<file name>` instead.
    pub id: String,
    pub label: String,
    pub origin: Origin,
    /// A user theme that takes the place of the built-in of the same name.
    pub replaces_builtin: bool,
    /// Why the theme cannot be used. `None` for a usable theme.
    pub problem: Option<String>,
    /// Unknown keys and contrast problems of a usable theme.
    pub warnings: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error(transparent)]
    Theme(#[from] ThemeError),
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("a user theme called `{0}` already exists; rename one of them first")]
    AlreadyExists(String),
    #[error("no per-user configuration directory to keep themes in")]
    NoDirectory,
    #[error("no theme called `{0}`")]
    NotFound(String),
    #[error("{0}")]
    Unavailable(String),
}

fn io_error(path: &Path, source: std::io::Error) -> LibraryError {
    LibraryError::Io {
        path: path.display().to_string(),
        source,
    }
}

struct Item {
    entry: Entry,
    /// The file as written.
    text: String,
    theme: Option<Theme>,
}

/// The built-in themes and the user's.
pub struct Library {
    dir: Option<PathBuf>,
    items: Vec<Item>,
    /// Lower-case names of the user files that parsed, usable or not.
    user_names: Vec<String>,
    problem: Option<String>,
}

fn title(id: &str) -> String {
    let mut chars = id.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A safe file name for a theme called `name`.
pub fn file_name_for(name: &str) -> String {
    format!("{}.json", slug(name))
}

fn slug(name: &str) -> String {
    let mapped: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = mapped.trim_matches('-');
    if trimmed.is_empty() {
        "theme".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The `*.json` files of `dir`, sorted, as `(path, text or error)`.
fn read_dir(dir: &Path) -> std::io::Result<Vec<(PathBuf, std::io::Result<String>)>> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_file() && path.extension().is_some_and(|e| e == "json") {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths
        .into_iter()
        .map(|p| {
            let text = std::fs::read_to_string(&p);
            (p, text)
        })
        .collect())
}

impl Library {
    /// The built-in themes plus the files in `dir`. Never fails: a file
    /// that cannot be used is listed with its reason, and a directory that
    /// cannot be read is reported by [`Library::problem`].
    pub fn load(dir: Option<&Path>) -> Self {
        let mut problem = None;
        let files = match dir.map(read_dir) {
            None => Vec::new(),
            Some(Ok(files)) => files,
            Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Some(Err(e)) => {
                if let Some(dir) = dir {
                    problem = Some(format!("could not read {}: {e}", dir.display()));
                }
                Vec::new()
            }
        };

        // Parse. The first file (by file name) owns a name.
        let mut broken = Vec::new();
        let mut parsed: BTreeMap<String, (ThemeSource, String)> = BTreeMap::new();
        for (path, text) in files {
            let file = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let text = match text {
                Ok(text) => text,
                Err(e) => {
                    broken.push((file.clone(), file, format!("could not read it: {e}")));
                    continue;
                }
            };
            match ThemeSource::parse(&file, &text) {
                Err(e) => broken.push((file.clone(), file, e.to_string())),
                Ok(source) => {
                    let key = source.name.to_lowercase();
                    if let Some((owner, _)) = parsed.get(&key) {
                        let reason = format!(
                            "{file}: the name `{}` is already used by {}",
                            source.name, owner.file
                        );
                        broken.push((file, source.name, reason));
                    } else {
                        parsed.insert(key, (source, text));
                    }
                }
            }
        }
        let user_names: Vec<String> = parsed.keys().cloned().collect();

        // Resolve, now every base a user theme may name is known.
        let find = |name: &str| {
            parsed
                .get(&name.to_lowercase())
                .map(|(source, _)| source.clone())
        };
        let mut user = Vec::new();
        for (key, (source, text)) in &parsed {
            let is_builtin_name = BUILTIN_NAMES.contains(&key.as_str());
            let item = match resolve(source, &find) {
                Ok(resolved) => Item {
                    entry: Entry {
                        id: key.clone(),
                        label: source.name.clone(),
                        origin: Origin::User,
                        replaces_builtin: is_builtin_name,
                        problem: None,
                        warnings: resolved.warnings,
                    },
                    text: text.clone(),
                    theme: Some(resolved.theme),
                },
                Err(e) => Item {
                    entry: Entry {
                        // A broken file never takes a built-in's id: the
                        // built-in stays usable.
                        id: if is_builtin_name {
                            format!("file:{}", source.file)
                        } else {
                            key.clone()
                        },
                        label: source.name.clone(),
                        origin: Origin::User,
                        replaces_builtin: false,
                        problem: Some(e.to_string()),
                        warnings: Vec::new(),
                    },
                    text: text.clone(),
                    theme: None,
                },
            };
            user.push(item);
        }
        for (file, label, reason) in broken {
            user.push(Item {
                entry: Entry {
                    id: format!("file:{file}"),
                    label,
                    origin: Origin::User,
                    replaces_builtin: false,
                    problem: Some(reason),
                    warnings: Vec::new(),
                },
                text: String::new(),
                theme: None,
            });
        }
        user.sort_by_key(|i| (i.entry.label.to_lowercase(), i.entry.id.clone()));

        let mut items = Vec::new();
        for name in BUILTIN_NAMES {
            if user
                .iter()
                .any(|i| i.entry.replaces_builtin && i.entry.id == name)
            {
                continue;
            }
            let Some(source) = builtin_source(name) else {
                continue;
            };
            let Ok(resolved) = crate::resolve_builtin(&source) else {
                continue;
            };
            items.push(Item {
                entry: Entry {
                    id: name.to_owned(),
                    label: title(name),
                    origin: Origin::Builtin,
                    replaces_builtin: false,
                    problem: None,
                    warnings: resolved.warnings,
                },
                text: match name {
                    "light" => crate::LIGHT_JSON.to_owned(),
                    _ => crate::DARK_JSON.to_owned(),
                },
                theme: Some(resolved.theme),
            });
        }
        items.extend(user);
        Library {
            dir: dir.map(Path::to_path_buf),
            items,
            user_names,
            problem,
        }
    }

    /// Read the directory again.
    pub fn reload(&mut self) {
        *self = Library::load(self.dir.as_deref());
    }

    /// Built-in themes first, then user themes by name.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.items.iter().map(|i| &i.entry)
    }

    /// Why the themes directory could not be read, if it could not.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// The usable theme `id`, with its warnings.
    pub fn get(&self, id: &str) -> Result<(&Theme, &Entry), LibraryError> {
        let key = if id.starts_with("file:") {
            id.to_owned()
        } else {
            id.trim().to_lowercase()
        };
        let item = self
            .items
            .iter()
            .find(|i| i.entry.id == key)
            .ok_or_else(|| LibraryError::NotFound(id.to_owned()))?;
        match (&item.theme, &item.entry.problem) {
            (Some(theme), _) => Ok((theme, &item.entry)),
            (None, Some(problem)) => Err(LibraryError::Unavailable(problem.clone())),
            (None, None) => Err(LibraryError::NotFound(id.to_owned())),
        }
    }

    /// Check the theme file at `path` and copy it into the themes
    /// directory. A file that does not resolve is not copied, and an
    /// existing user theme is never overwritten. Returns the new theme's id.
    pub fn import(&mut self, path: &Path) -> Result<String, LibraryError> {
        let dir = self.dir.clone().ok_or(LibraryError::NoDirectory)?;
        let text = std::fs::read_to_string(path).map_err(|e| io_error(path, e))?;
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let source = ThemeSource::parse(&file, &text)?;
        let key = source.name.to_lowercase();
        if self.user_names.contains(&key) {
            return Err(LibraryError::AlreadyExists(source.name));
        }
        let sources = self.user_sources();
        resolve(&source, &|name| sources.get(&name.to_lowercase()).cloned())?;

        std::fs::create_dir_all(&dir).map_err(|e| io_error(&dir, e))?;
        let stem = slug(&source.name);
        let mut n = 1;
        loop {
            let name = if n == 1 {
                format!("{stem}.json")
            } else {
                format!("{stem}-{n}.json")
            };
            let target = dir.join(name);
            let opened = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target);
            match opened {
                Ok(mut out) => {
                    if let Err(e) = out.write_all(text.as_bytes()) {
                        let _ = std::fs::remove_file(&target);
                        return Err(io_error(&target, e));
                    }
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(io_error(&target, e)),
            }
        }
        self.reload();
        Ok(key)
    }

    fn user_sources(&self) -> BTreeMap<String, ThemeSource> {
        self.items
            .iter()
            .filter(|i| i.entry.origin == Origin::User)
            .filter_map(|i| ThemeSource::parse(&i.entry.label, &i.text).ok())
            .map(|s| (s.name.to_lowercase(), s))
            .collect()
    }

    /// Write the usable theme `id` to `path`, replacing what is there (the
    /// save dialog has asked).
    pub fn export(&self, id: &str, form: ExportForm, path: &Path) -> Result<(), LibraryError> {
        let (theme, _) = self.get(id)?;
        let key = id.trim().to_lowercase();
        let text = match form {
            ExportForm::Standalone => theme.to_standalone_json(),
            ExportForm::AsWritten => self
                .items
                .iter()
                .find(|i| i.entry.id == key)
                .map(|i| i.text.clone())
                .ok_or(LibraryError::NotFound(key))?,
        };
        std::fs::write(path, text).map_err(|e| io_error(path, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory removed when the test ends.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("vc-theme-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
        fn write(&self, file: &str, text: &str) -> PathBuf {
            let path = self.0.join(file);
            std::fs::write(&path, text).unwrap();
            path
        }
        fn themes(&self) -> PathBuf {
            self.0.join("themes")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const AMBER: &str = r##"{"name": "Amber", "base": "dark", "accent": {"seed": "#ffb000"}}"##;

    fn ids(library: &Library) -> Vec<String> {
        library.entries().map(|e| e.id.clone()).collect()
    }

    fn entry<'a>(library: &'a Library, id: &str) -> &'a Entry {
        library.entries().find(|e| e.id == id).unwrap()
    }

    #[test]
    fn a_missing_directory_is_just_the_built_ins() {
        let t = TempDir::new("missing");
        let library = Library::load(Some(&t.themes()));
        assert_eq!(ids(&library), ["light", "dark"]);
        assert_eq!(library.problem(), None);
        assert_eq!(ids(&Library::load(None)), ["light", "dark"]);
    }

    #[test]
    fn a_partial_theme_is_listed_after_the_built_ins_and_resolves() {
        let t = TempDir::new("partial");
        t.write("zeta.json", r##"{"name": "Zeta", "base": "light"}"##);
        t.write("amber.json", AMBER);
        t.write("notes.txt", "ignored");
        let library = Library::load(Some(&t.0));
        assert_eq!(ids(&library), ["light", "dark", "amber", "zeta"]);
        let (theme, e) = library.get("Amber").unwrap();
        assert_eq!((e.label.as_str(), e.origin), ("Amber", Origin::User));
        let dark = library.get("dark").unwrap().0;
        assert_ne!(theme.accent, dark.accent);
        assert_eq!(theme.color.panel, dark.color.panel);
    }

    #[test]
    fn a_broken_theme_is_listed_with_a_reason_naming_the_token() {
        let t = TempDir::new("broken");
        t.write(
            "bad.json",
            r##"{"name": "Bad", "base": "dark", "color": {"text": {"primary": "red"}}}"##,
        );
        t.write("garbled.json", "{");
        t.write("orphan.json", r#"{"name": "Orphan", "base": "nowhere"}"#);
        let library = Library::load(Some(&t.0));
        let bad = entry(&library, "bad");
        assert!(
            bad.problem.as_ref().unwrap().contains("text.primary"),
            "{bad:?}"
        );
        assert!(matches!(
            library.get("bad"),
            Err(LibraryError::Unavailable(_))
        ));
        let garbled = entry(&library, "file:garbled.json");
        assert!(garbled.problem.as_ref().unwrap().contains("not valid JSON"));
        assert!(
            entry(&library, "orphan")
                .problem
                .as_ref()
                .unwrap()
                .contains("nowhere")
        );
        assert!(library.get("dark").is_ok());
    }

    #[test]
    fn a_user_theme_replaces_a_built_in_only_if_it_works() {
        let t = TempDir::new("replace");
        t.write(
            "mine.json",
            r##"{"name": "Dark", "base": "dark", "color": {"panel": {"raised": "#222222"}}}"##,
        );
        let library = Library::load(Some(&t.0));
        assert_eq!(ids(&library), ["light", "dark"]);
        let (theme, e) = library.get("dark").unwrap();
        assert!(e.replaces_builtin);
        assert_eq!(
            theme.color.panel.raised,
            crate::parse_hex("#222222").unwrap()
        );

        t.write(
            "mine.json",
            r##"{"name": "Dark", "base": "dark", "color": {"panel": {"raised": "nope"}}}"##,
        );
        let library = Library::load(Some(&t.0));
        let (_, e) = library.get("dark").unwrap();
        assert_eq!(e.origin, Origin::Builtin, "the built-in stays usable");
        assert!(entry(&library, "file:mine.json").problem.is_some());
    }

    #[test]
    fn two_files_with_one_name_keep_the_first() {
        let t = TempDir::new("duplicate");
        t.write("a.json", AMBER);
        t.write("b.json", AMBER);
        let library = Library::load(Some(&t.0));
        assert!(library.get("amber").is_ok());
        let second = entry(&library, "file:b.json");
        assert!(
            second.problem.as_ref().unwrap().contains("a.json"),
            "{second:?}"
        );
    }

    #[test]
    fn user_themes_can_build_on_each_other() {
        let t = TempDir::new("chain");
        t.write("amber.json", AMBER);
        t.write(
            "big.json",
            r#"{"name": "Big", "base": "Amber", "size": {"icon": 30}}"#,
        );
        let library = Library::load(Some(&t.0));
        let (big, _) = library.get("big").unwrap();
        assert_eq!(big.size.icon, 30.0);
        assert_eq!(big.accent, library.get("amber").unwrap().0.accent);
    }

    #[test]
    fn reload_sees_new_files() {
        let t = TempDir::new("reload");
        let mut library = Library::load(Some(&t.0));
        assert!(library.get("amber").is_err());
        t.write("amber.json", AMBER);
        library.reload();
        assert!(library.get("amber").is_ok());
    }

    #[test]
    fn import_copies_a_good_file_and_refuses_a_bad_one() {
        let t = TempDir::new("import");
        let mut library = Library::load(Some(&t.themes()));
        let good = t.write("download.json", AMBER);
        assert_eq!(library.import(&good).unwrap(), "amber");
        assert_eq!(
            std::fs::read_to_string(t.themes().join("amber.json")).unwrap(),
            AMBER
        );
        assert!(library.get("amber").is_ok());

        // Never overwrites.
        assert!(matches!(
            library.import(&good),
            Err(LibraryError::AlreadyExists(_))
        ));

        let bad = t.write(
            "bad.json",
            r##"{"name": "Bad", "base": "dark", "color": {"text": {"primary": "red"}}}"##,
        );
        let e = library.import(&bad).unwrap_err();
        assert!(e.to_string().contains("text.primary"), "{e}");
        assert!(!t.themes().join("bad.json").exists());
    }

    #[test]
    fn import_never_replaces_another_themes_file() {
        let t = TempDir::new("slug");
        let mut library = Library::load(Some(&t.themes()));
        let a = t.write("a.json", r#"{"name": "My Theme", "base": "dark"}"#);
        let b = t.write("b.json", r#"{"name": "my-theme", "base": "light"}"#);
        library.import(&a).unwrap();
        library.import(&b).unwrap();
        assert!(t.themes().join("my-theme.json").exists());
        assert!(t.themes().join("my-theme-2.json").exists());
        assert!(library.get("my theme").is_ok() && library.get("my-theme").is_ok());
    }

    #[test]
    fn a_file_name_cannot_leave_the_directory() {
        assert_eq!(file_name_for("../../etc/passwd"), "etc-passwd.json");
        assert_eq!(file_name_for("..."), "theme.json");
        assert_eq!(file_name_for("Fab Amber"), "fab-amber.json");
    }

    #[test]
    fn export_as_written_keeps_the_partial_file() {
        let t = TempDir::new("as-written");
        t.write("amber.json", AMBER);
        let library = Library::load(Some(&t.0));
        let out = t.0.join("out.txt");
        library
            .export("amber", ExportForm::AsWritten, &out)
            .unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), AMBER);
    }

    #[test]
    fn a_standalone_export_imports_elsewhere_to_the_same_values() {
        let t = TempDir::new("standalone");
        let here = t.0.join("here");
        std::fs::create_dir_all(&here).unwrap();
        std::fs::write(here.join("amber.json"), AMBER).unwrap();
        std::fs::write(
            here.join("big.json"),
            r#"{"name": "Big", "base": "Amber", "size": {"icon": 30}}"#,
        )
        .unwrap();
        let library = Library::load(Some(&here));
        let out = t.0.join("big-export.json");
        library.export("big", ExportForm::Standalone, &out).unwrap();

        // Another machine: it has no Amber.
        let mut other = Library::load(Some(&t.themes()));
        assert_eq!(other.import(&out).unwrap(), "big");
        assert_eq!(other.get("big").unwrap().0, library.get("big").unwrap().0);
    }

    #[test]
    fn a_built_in_exports_as_a_complete_template() {
        let t = TempDir::new("template");
        let library = Library::load(Some(&t.themes()));
        let out = t.0.join("dark-template.json");
        library
            .export("dark", ExportForm::Standalone, &out)
            .unwrap();
        let source = ThemeSource::parse("t", &std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(source.colors.len(), crate::COLOR_TOKENS.len());
        assert_eq!(source.metrics.len(), crate::METRIC_TOKENS.len());
    }

    #[test]
    fn an_unusable_theme_is_not_exported() {
        let t = TempDir::new("no-export");
        t.write("bad.json", r#"{"name": "Bad", "base": "nowhere"}"#);
        let library = Library::load(Some(&t.0));
        let out = t.0.join("out.json");
        assert!(library.export("bad", ExportForm::Standalone, &out).is_err());
        assert!(!out.exists());
    }
}
