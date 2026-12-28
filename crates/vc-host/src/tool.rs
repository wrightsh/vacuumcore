//! Finding a tool by name or folder (Goal 15, D157).
//!
//! `--tool <name>` is a built-in tool and `--tool <folder>` one on disk:
//! a name is looked for among the built-in tools first, and what is not
//! one is taken as a folder. A built-in tool runs on the simulator only.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use vc_config::{TOOL_FILE, ToolDef};

use crate::{Backend, CommonArgs, Source};

/// Where the target's tool folder is, when it has one (D158). Used on
/// the real bus when no `--tool`, `--config`, or `--devices` is given.
pub const TARGET_TOOL_DIR: &str = "/etc/vacuumcore/tool";

/// The tool started with no `--tool` on the simulator.
pub const DEFAULT_TOOL: &str = "rie";

/// Where a tool's folder is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolPlace {
    /// Compiled in: its folder under `tools/` in the repository.
    BuiltIn(vc_config::BuiltInTool),
    /// A folder on disk.
    Folder(PathBuf),
}

/// A tool folder and its `tool.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolFolder {
    pub def: ToolDef,
    pub place: ToolPlace,
    /// The link it was opened by, when the folder named was a symbolic
    /// link: `place` is then where the link points.
    pub link: Option<PathBuf>,
}

/// One of a tool folder's files: what to call it in messages, and its
/// text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolFile {
    pub name: String,
    pub text: String,
}

impl ToolFolder {
    /// The tool `arg` names: a built-in tool's name, or a folder with a
    /// `tool.toml`. A built-in tool is refused on the real bus.
    pub fn find(arg: &str, backend: Backend) -> Result<Self> {
        if let Some(tool) = vc_config::built_in_tool(arg) {
            if backend == Backend::Igh {
                bail!(
                    "--tool {arg}: `{arg}` is a built-in tool, which runs on the simulator \
                     only; on the real bus name a tool folder"
                );
            }
            return Ok(Self {
                def: tool.def()?,
                place: ToolPlace::BuiltIn(tool),
                link: None,
            });
        }
        let dir = PathBuf::from(arg);
        if !dir.is_dir() {
            bail!("--tool {arg}: not a built-in tool, and no folder `{arg}`");
        }
        Self::open(&dir).with_context(|| format!("--tool {arg}"))
    }

    /// The tool in the folder `dir`.
    pub fn open(dir: &Path) -> Result<Self> {
        let file = dir.join(TOOL_FILE);
        if !file.is_file() {
            bail!(
                "{} is not a tool folder: it has no {TOOL_FILE}",
                dir.display()
            );
        }
        let text = std::fs::read_to_string(&file)
            .with_context(|| format!("reading {}", file.display()))?;
        let def = vc_config::parse_tool(&file.display().to_string(), &text)?;
        // Whole, so the Files table shows the whole path. A link is
        // followed, so a path in tool.toml that leaves the folder
        // (`../mfc/bus.toml`) is found from where the folder really is:
        // `/etc/vacuumcore/tool` may be a link to a set-up in a checkout.
        let whole = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
        let (place, link) = if dir.is_symlink() {
            let real = std::fs::canonicalize(dir)
                .with_context(|| format!("following the link {}", dir.display()))?;
            (real, Some(whole))
        } else {
            (whole, None)
        };
        Ok(Self {
            def,
            place: ToolPlace::Folder(place),
            link,
        })
    }

    /// The tool to start with no `--tool`: on the simulator the built-in
    /// [`DEFAULT_TOOL`] when `default` is set; on the real bus
    /// [`TARGET_TOOL_DIR`] when it exists. `None` is the 0.13 start.
    pub fn default_for(backend: Backend, default: bool) -> Result<Option<Self>> {
        match backend {
            Backend::Sim if default => Self::find(DEFAULT_TOOL, backend).map(Some),
            Backend::Igh if Path::new(TARGET_TOOL_DIR).is_dir() => {
                Self::open(Path::new(TARGET_TOOL_DIR)).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// Whether the tool is compiled in.
    pub fn is_built_in(&self) -> bool {
        matches!(self.place, ToolPlace::BuiltIn(_))
    }

    /// The path of `rel`, a path relative to the tool folder, with `.`
    /// and `..` worked out by name. For a built-in tool, its path in the
    /// repository's `tools/`.
    pub fn path(&self, rel: &str) -> PathBuf {
        match &self.place {
            ToolPlace::BuiltIn(t) => PathBuf::from("tools")
                .join(vc_config::join_relative(t.folder, rel).unwrap_or_else(|| rel.to_owned())),
            ToolPlace::Folder(dir) => normalize(&dir.join(rel)),
        }
    }

    /// The file `rel` of the tool folder, or `None` when it has none.
    pub fn file(&self, rel: &str) -> Result<Option<ToolFile>> {
        match &self.place {
            ToolPlace::BuiltIn(t) => Ok(t.file(rel).map(|text| ToolFile {
                name: format!("{} (built in)", self.path(rel).display()),
                text: text.to_owned(),
            })),
            ToolPlace::Folder(_) => {
                let path = self.path(rel);
                match std::fs::read_to_string(&path) {
                    Ok(text) => Ok(Some(ToolFile {
                        name: path.display().to_string(),
                        text,
                    })),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
                }
            }
        }
    }

    /// The `*.json` files of one of the tool's folders (`behaviors`,
    /// `recipes`), as `(stem, file)`, by name. None when it has no such
    /// folder.
    pub fn json_files(&self, dir: &str) -> Result<Vec<(String, ToolFile)>> {
        let mut out = Vec::new();
        match &self.place {
            ToolPlace::BuiltIn(t) => {
                for (name, text) in t.files_in(dir) {
                    if let Some(stem) = name.strip_suffix(".json") {
                        out.push((
                            stem.to_owned(),
                            ToolFile {
                                name: format!(
                                    "{} (built in)",
                                    self.path(&format!("{dir}/{name}")).display()
                                ),
                                text: text.to_owned(),
                            },
                        ));
                    }
                }
            }
            ToolPlace::Folder(_) => {
                let folder = self.path(dir);
                if !folder.is_dir() {
                    return Ok(out);
                }
                for entry in std::fs::read_dir(&folder)
                    .with_context(|| format!("reading {}", folder.display()))?
                {
                    let path = entry?.path();
                    if !path.is_file() || path.extension().is_none_or(|e| e != "json") {
                        continue;
                    }
                    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    let text = std::fs::read_to_string(&path)
                        .with_context(|| format!("reading {}", path.display()))?;
                    out.push((
                        stem.to_owned(),
                        ToolFile {
                            name: path.display().to_string(),
                            text,
                        },
                    ));
                }
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }
}

/// The tool an application runs, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenTool {
    pub folder: ToolFolder,
    /// `--tool`, or the default.
    pub from: Source,
}

/// The tool to run: `--tool`, or, when no `--config` or `--devices` is
/// given either, the default of [`ToolFolder::default_for`]. `None` is a
/// tool from flags alone, started as in 0.13. `default_on_sim` is whether
/// the application runs [`DEFAULT_TOOL`] on the simulator.
pub fn choose_tool(args: &CommonArgs, default_on_sim: bool) -> Result<Option<ChosenTool>> {
    if let Some(arg) = &args.tool {
        return Ok(Some(ChosenTool {
            folder: ToolFolder::find(arg, args.backend)?,
            from: Source::Flag("--tool"),
        }));
    }
    if args.config.is_some() || args.devices.is_some() {
        return Ok(None);
    }
    Ok(
        ToolFolder::default_for(args.backend, default_on_sim)?.map(|folder| ChosenTool {
            folder,
            from: Source::Default,
        }),
    )
}

/// `path` with `.` and `..` worked out by name, never on disk.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir
                if matches!(out.components().next_back(), Some(Component::Normal(_))) =>
            {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(rel)
    }

    #[test]
    fn a_built_in_tool_by_name() {
        let t = ToolFolder::find("rie", Backend::Sim).unwrap();
        assert!(t.is_built_in());
        assert_eq!(t.def.title, "RIE (demo)");
        assert_eq!(t.path("bus.toml"), Path::new("tools/rie/bus.toml"));
        let bus = t.file("bus.toml").unwrap().unwrap();
        assert_eq!(bus.name, "tools/rie/bus.toml (built in)");
        let behaviors: Vec<String> = t
            .json_files("behaviors")
            .unwrap()
            .into_iter()
            .map(|(stem, _)| stem)
            .collect();
        assert_eq!(behaviors, ["chamber", "loadlock", "tool"]);
        assert_eq!(t.json_files("recipes").unwrap().len(), 4);
        assert_eq!(t.file("nothing.json").unwrap(), None);

        let evaporator = ToolFolder::find("evaporator", Backend::Sim).unwrap();
        assert_eq!(evaporator.def.title, "Evaporator (demo)");
        assert_eq!(evaporator.json_files("behaviors").unwrap().len(), 1);
        assert!(evaporator.file("layout.json").unwrap().is_some());

        let two = ToolFolder::find("test-two-systems", Backend::Sim).unwrap();
        assert_eq!(two.path(&two.def.bus), Path::new("tools/rie/bus.toml"));
        assert!(two.file(&two.def.bus).unwrap().is_some());
    }

    #[test]
    fn a_built_in_tool_is_refused_on_the_real_bus() {
        let e = ToolFolder::find("rie", Backend::Igh).unwrap_err();
        assert!(e.to_string().contains("simulator only"), "{e}");
    }

    #[test]
    fn a_folder_on_disk() {
        let dir = repo("tools/bench/small-tool");
        let t = ToolFolder::find(&dir.display().to_string(), Backend::Igh).unwrap();
        assert_eq!(t.def.name, "bench-small-tool");
        assert_eq!(
            t.path(&t.def.bus),
            normalize(&repo("tools/bench/mfc/bus.toml"))
        );
        assert!(t.file(&t.def.bus).unwrap().is_some());
        assert_eq!(t.json_files("behaviors").unwrap().len(), 1);
        assert_eq!(t.json_files("nothing").unwrap().len(), 0);
        assert!(t.file("layout.json").unwrap().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_folder_is_followed() {
        // The target's tool as a link to a set-up whose bus is beside it.
        let base = std::env::temp_dir().join(format!("vc-tool-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("etc")).unwrap();
        let link = base.join("etc/tool");
        std::os::unix::fs::symlink(repo("tools/bench/small-tool"), &link).unwrap();
        let t = ToolFolder::open(&link).unwrap();
        assert_eq!(t.def.name, "bench-small-tool");
        let real = std::fs::canonicalize(repo("tools/bench")).unwrap();
        assert_eq!(t.path(&t.def.bus), real.join("mfc/bus.toml"));
        assert!(t.file(&t.def.bus).unwrap().is_some());
        assert_eq!(t.link.as_deref(), Some(link.as_path()));
        // A folder that is not a link has none.
        let plain = ToolFolder::open(&repo("tools/bench/small-tool")).unwrap();
        assert_eq!(plain.link, None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_with_no_tool_file_is_refused_by_name() {
        let dir = repo("tools/bench/small-tool/behaviors");
        let e = ToolFolder::find(&dir.display().to_string(), Backend::Sim).unwrap_err();
        assert!(format!("{e:#}").contains("has no tool.toml"), "{e:#}");
        let e = ToolFolder::find("no-such-tool", Backend::Sim).unwrap_err();
        assert!(e.to_string().contains("no folder `no-such-tool`"), "{e}");
    }

    #[test]
    fn the_defaults() {
        let t = ToolFolder::default_for(Backend::Sim, true)
            .unwrap()
            .unwrap();
        assert_eq!(t.def.name, DEFAULT_TOOL);
        assert_eq!(ToolFolder::default_for(Backend::Sim, false).unwrap(), None);
    }

    fn args(list: &[&str]) -> CommonArgs {
        CommonArgs::parse(list.iter().map(|s| s.to_string()), &[], "usage").unwrap()
    }

    #[test]
    fn which_tool_runs() {
        let rie = |c: Option<ChosenTool>| c.map(|c| (c.folder.def.name, c.from));
        assert_eq!(
            rie(choose_tool(&args(&[]), true).unwrap()),
            Some(("rie".to_owned(), Source::Default))
        );
        assert_eq!(rie(choose_tool(&args(&[]), false).unwrap()), None);
        // A 0.13 command line runs no tool.
        assert_eq!(
            rie(choose_tool(&args(&["--config", "b.toml"]), true).unwrap()),
            None
        );
        assert_eq!(
            rie(choose_tool(&args(&["--devices", "d.toml"]), true).unwrap()),
            None
        );
        assert_eq!(
            rie(choose_tool(
                &args(&["--tool", "test-two-systems", "--config", "b.toml"]),
                false
            )
            .unwrap()),
            Some(("test-two-systems".to_owned(), Source::Flag("--tool")))
        );
    }

    #[test]
    fn normalize_works_by_name() {
        assert_eq!(
            normalize(Path::new("tools/bench/small-tool/../mfc/./bus.toml")),
            Path::new("tools/bench/mfc/bus.toml")
        );
        assert_eq!(normalize(Path::new("../x")), Path::new("../x"));
    }
}
