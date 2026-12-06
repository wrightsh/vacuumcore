//! The run screen as saved (Goal 10, D107): `run.json`, read at startup
//! and written only by [`Gateway::save_run_screen`](crate::Gateway).
//!
//! A file that is refused never stops startup: the screen is empty and
//! the problem is kept to be shown. Until a file exists a tool's own
//! built-in screen is used, as the demo's behaviors are.

use std::path::{Path, PathBuf};

use vc_config::{RunProblem, RunScreen, parse_run_screen};

/// The run screen file and what was read from it.
#[derive(Clone, Debug, PartialEq)]
pub struct RunScreenFile {
    path: PathBuf,
    /// The screen in use: the file's, the built-in one, or none.
    screen: Option<RunScreen>,
    /// Why the file (or the built-in screen) was refused.
    problem: Option<RunProblem>,
}

impl RunScreenFile {
    /// Read `path`. With no file there, `built_in` is used, if given.
    pub fn load(path: impl Into<PathBuf>, built_in: Option<&str>) -> Self {
        let path = path.into();
        let read = match std::fs::read_to_string(&path) {
            Ok(text) => Some(parse_run_screen(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => built_in.map(parse_run_screen),
            Err(e) => Some(Err(RunProblem {
                object: None,
                text: format!("could not read {}: {e}", path.display()),
            })),
        };
        let (screen, problem) = match read {
            None => (None, None),
            Some(Ok(screen)) => (Some(screen), None),
            Some(Err(problem)) => (None, Some(problem)),
        };
        RunScreenFile {
            path,
            screen,
            problem,
        }
    }

    /// Where the file is, or would be written.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The screen in use; `None` when there is none, or it was refused.
    pub fn screen(&self) -> Option<&RunScreen> {
        self.screen.as_ref()
    }

    /// Why the file was refused, for the tab to say.
    pub fn problem(&self) -> Option<&RunProblem> {
        self.problem.as_ref()
    }

    /// Write `screen` through a temporary file and use it. Checks
    /// nothing: the gateway has.
    pub(crate) fn write(&mut self, screen: RunScreen) -> Result<(), String> {
        let said = |what: &str, path: &Path, e: std::io::Error| {
            format!("could not {what} {}: {e}", path.display())
        };
        if let Some(dir) = self.path.parent()
            && !dir.as_os_str().is_empty()
        {
            std::fs::create_dir_all(dir).map_err(|e| said("create", dir, e))?;
        }
        let temporary = self.path.with_extension("json.tmp");
        std::fs::write(&temporary, screen.to_json()).map_err(|e| said("write", &temporary, e))?;
        std::fs::rename(&temporary, &self.path).map_err(|e| said("write", &self.path, e))?;
        self.screen = Some(screen);
        self.problem = None;
        Ok(())
    }
}
