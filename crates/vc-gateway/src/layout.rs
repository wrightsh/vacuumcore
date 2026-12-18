//! The layout as saved (Goal 14, D155): `layout.json`, read at startup
//! and written only by [`Gateway::save_layout`](crate::Gateway). The
//! Manual tab draws it from the gateway, so it can change without a
//! restart.
//!
//! A file with a problem stops startup, as a device file does. With no
//! file, a tool's own built-in layout is used until one is saved, and
//! a tool with none is a plain grid of its devices.

use std::path::{Path, PathBuf};

use vc_config::{LayoutDef, LayoutProblem, ResolvedDevices, ResolvedLayout, check_layout};

/// The layout file and what was read from it.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutFile {
    path: PathBuf,
    /// As written; `None` for a plain grid, with no file.
    def: Option<LayoutDef>,
    /// What is drawn.
    layout: ResolvedLayout,
    /// What a layout is checked against.
    devices: ResolvedDevices,
}

impl LayoutFile {
    /// Read `path` for `devices`. With no file there, `built_in` is used,
    /// if given, else a plain grid. A file that cannot be read, or has a
    /// problem, is an error naming the file.
    pub fn load(
        path: impl Into<PathBuf>,
        built_in: Option<(&str, &str)>,
        devices: &ResolvedDevices,
    ) -> Result<Self, vc_config::Error> {
        let path = path.into();
        let shown = path.display().to_string();
        let (file, text) = match std::fs::read_to_string(&path) {
            Ok(text) => (shown, Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => match built_in {
                Some((name, text)) => (name.to_owned(), Some(text.to_owned())),
                None => (shown, None),
            },
            Err(e) => {
                return Err(vc_config::Error::Layout {
                    file: shown,
                    problem: e.to_string(),
                });
            }
        };
        let (def, layout) = match text {
            Some(text) => {
                let layout = vc_config::resolve_layout(&file, &text, devices)?;
                let def = vc_config::parse_layout(&text)
                    .map_err(|problem| vc_config::Error::Layout { file, problem })?;
                (Some(def), layout)
            }
            None => (None, ResolvedLayout::plain(devices)),
        };
        Ok(LayoutFile {
            path,
            def,
            layout,
            devices: devices.clone(),
        })
    }

    /// Where the file is, or would be written.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The layout as written; `None` while it is a plain grid.
    pub fn def(&self) -> Option<&LayoutDef> {
        self.def.as_ref()
    }

    /// What is drawn.
    pub fn layout(&self) -> &ResolvedLayout {
        &self.layout
    }

    /// The tool's devices, which a layout places: what an editor checks
    /// its draft against, as a save does.
    pub fn devices(&self) -> &ResolvedDevices {
        &self.devices
    }

    /// Every problem `def` has for this tool's devices (D155): what a
    /// save refuses, for an editor to show after each change.
    pub fn problems(&self, def: &LayoutDef) -> Vec<LayoutProblem> {
        check_layout(def, &self.devices).1
    }

    /// Write `def` through a temporary file and draw it. Checks nothing:
    /// the gateway has.
    pub(crate) fn write(&mut self, def: LayoutDef) -> Result<(), String> {
        let said = |what: &str, path: &Path, e: std::io::Error| {
            format!("could not {what} {}: {e}", path.display())
        };
        if let Some(dir) = self.path.parent()
            && !dir.as_os_str().is_empty()
        {
            std::fs::create_dir_all(dir).map_err(|e| said("create", dir, e))?;
        }
        let temporary = self.path.with_extension("json.tmp");
        std::fs::write(&temporary, def.to_json()).map_err(|e| said("write", &temporary, e))?;
        std::fs::rename(&temporary, &self.path).map_err(|e| said("write", &self.path, e))?;
        self.layout = check_layout(&def, &self.devices).0;
        self.def = Some(def);
        Ok(())
    }
}
