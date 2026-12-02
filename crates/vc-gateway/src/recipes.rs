//! The recipe library (Goal 9, D99): one JSON file per recipe in the
//! recipes directory, each kept with whether it is valid against the
//! behaviors as saved, and why not.
//!
//! A save is checked, written through a temporary file, and checked into
//! the list; nothing reaches the cyclic task until a start, which reads
//! the file again. An invalid recipe never stops startup: it is listed,
//! marked, and cannot be started.

use std::path::{Path, PathBuf};

use blake2::{Blake2s256, Digest};
use vc_config::{
    CheckedRecipe, RecipeDef, RecipeProblem, ResolvedBehaviors, check_recipe, parse_recipe,
    problems_text, valid_recipe_name,
};

/// The first 12 hex digits of a hash of a file's bytes, to tell whether
/// two runs used the same recipe (D101). Not a signature: it shows a
/// change, it does not prove who made it.
pub fn file_hash(bytes: &[u8]) -> String {
    let digest = Blake2s256::digest(bytes);
    digest.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// One recipe file as read, and what its check found.
#[derive(Clone, Debug, PartialEq)]
pub struct RecipeFile {
    /// The file's name without `.json`.
    pub name: String,
    /// Of the bytes on disk.
    pub hash: String,
    /// As written; `None` for a file that does not parse.
    pub def: Option<RecipeDef>,
    /// Valid, with its compiled values; or every problem.
    pub check: Result<CheckedRecipe, Vec<RecipeProblem>>,
}

impl RecipeFile {
    fn read(path: &Path, name: &str, behaviors: &ResolvedBehaviors) -> Self {
        match std::fs::read(path) {
            Ok(bytes) => Self::from_bytes(name, &bytes, behaviors),
            Err(e) => RecipeFile {
                name: name.to_owned(),
                hash: String::new(),
                def: None,
                check: Err(vec![RecipeProblem {
                    step: None,
                    param: None,
                    text: format!("could not read {}: {e}", path.display()),
                }]),
            },
        }
    }

    fn from_bytes(name: &str, bytes: &[u8], behaviors: &ResolvedBehaviors) -> Self {
        let hash = file_hash(bytes);
        let text = String::from_utf8_lossy(bytes);
        match parse_recipe(&text) {
            Ok(def) => RecipeFile {
                name: name.to_owned(),
                hash,
                check: check_recipe(&def, behaviors),
                def: Some(def),
            },
            Err(problem) => RecipeFile {
                name: name.to_owned(),
                hash,
                def: None,
                check: Err(vec![problem]),
            },
        }
    }

    pub fn is_valid(&self) -> bool {
        self.check.is_ok()
    }

    /// What is wrong, as one line; empty for a valid recipe.
    pub fn problem(&self) -> String {
        match &self.check {
            Ok(_) => String::new(),
            Err(problems) => problems_text(problems),
        }
    }

    /// The behavior it is for, as written: `chamber.process`.
    pub fn behavior(&self) -> Option<&str> {
        self.def.as_ref().map(|d| d.behavior.as_str())
    }
}

/// The recipes as saved, and where their files are.
#[derive(Clone, Debug, PartialEq)]
pub struct RecipeLibrary {
    dir: PathBuf,
    /// By name.
    files: Vec<RecipeFile>,
}

impl RecipeLibrary {
    /// Read every `*.json` in `dir` (which need not exist) and check each
    /// against `behaviors`.
    pub fn load(dir: impl Into<PathBuf>, behaviors: &ResolvedBehaviors) -> Self {
        let dir = dir.into();
        let mut files = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                files.push(RecipeFile::read(&path, name, behaviors));
            }
        }
        files.sort_by(|a, b| a.name.cmp(&b.name));
        RecipeLibrary { dir, files }
    }

    /// The recipes directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Every recipe, by name, valid or not.
    pub fn recipes(&self) -> &[RecipeFile] {
        &self.files
    }

    pub fn get(&self, name: &str) -> Option<&RecipeFile> {
        self.files.iter().find(|f| f.name == name)
    }

    /// The recipes written for `behavior` (`chamber.process`).
    pub fn for_behavior<'a>(&'a self, behavior: &'a str) -> impl Iterator<Item = &'a RecipeFile> {
        self.files
            .iter()
            .filter(move |f| f.behavior() == Some(behavior))
    }

    /// What a save of `def` would find, against `behaviors`, as the save
    /// checks it: for an editor, to mark cells and disable Save.
    pub fn check(
        def: &RecipeDef,
        behaviors: &ResolvedBehaviors,
    ) -> Result<CheckedRecipe, Vec<RecipeProblem>> {
        check_recipe(def, behaviors)
    }

    /// Check every recipe again: the behaviors changed (a shape, or a
    /// device's range through a binding).
    pub fn recheck(&mut self, behaviors: &ResolvedBehaviors) {
        for file in &mut self.files {
            if let Some(def) = &file.def {
                file.check = check_recipe(def, behaviors);
            }
        }
    }

    /// Read recipe `name` from disk again and check it: what a start runs.
    pub fn reread(&mut self, name: &str, behaviors: &ResolvedBehaviors) -> Option<&RecipeFile> {
        let path = self.path(name);
        if !path.exists() {
            self.files.retain(|f| f.name != name);
            return None;
        }
        let file = RecipeFile::read(&path, name, behaviors);
        Some(self.put(file))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.json"))
    }

    fn put(&mut self, file: RecipeFile) -> &RecipeFile {
        let n = match self.files.binary_search_by(|f| f.name.cmp(&file.name)) {
            Ok(n) => {
                self.files[n] = file;
                n
            }
            Err(n) => {
                self.files.insert(n, file);
                n
            }
        };
        &self.files[n]
    }

    /// Write `def` as recipe `name`, through a temporary file; the new
    /// entry, with its hash. Checks nothing: the gateway has.
    pub(crate) fn write(
        &mut self,
        name: &str,
        def: &RecipeDef,
        behaviors: &ResolvedBehaviors,
    ) -> Result<&RecipeFile, String> {
        let text = def.to_json();
        let path = self.path(name);
        let temporary = self.dir.join(format!("{name}.json.tmp"));
        let said = |what: &str, path: &Path, e: std::io::Error| {
            format!("could not {what} {}: {e}", path.display())
        };
        std::fs::create_dir_all(&self.dir).map_err(|e| said("create", &self.dir, e))?;
        std::fs::write(&temporary, &text).map_err(|e| said("write", &temporary, e))?;
        std::fs::rename(&temporary, &path).map_err(|e| said("write", &path, e))?;
        Ok(self.put(RecipeFile::from_bytes(name, text.as_bytes(), behaviors)))
    }

    pub(crate) fn delete(&mut self, name: &str) -> Result<(), String> {
        let path = self.path(name);
        std::fs::remove_file(&path)
            .map_err(|e| format!("could not delete {}: {e}", path.display()))?;
        self.files.retain(|f| f.name != name);
        Ok(())
    }

    pub(crate) fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        let (old, new) = (self.path(from), self.path(to));
        std::fs::rename(&old, &new)
            .map_err(|e| format!("could not rename {}: {e}", old.display()))?;
        if let Some(n) = self.files.iter().position(|f| f.name == from) {
            let mut file = self.files.remove(n);
            file.name = to.to_owned();
            self.put(file);
        }
        Ok(())
    }
}

/// A recipe's name is a file's: lower-case letters, digits, and `_`.
pub fn check_recipe_name(name: &str) -> Result<(), String> {
    if valid_recipe_name(name) {
        Ok(())
    } else {
        Err(format!(
            "`{name}`: a recipe's name is lower-case letters, digits, and `_`"
        ))
    }
}
