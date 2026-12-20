//! Every file and folder an application reads or writes, resolved once
//! at startup (Goal 15, D159).
//!
//! Startup reads each location from one [`Locations`] value, and the
//! Files section of the Settings tab will show the same value, so a
//! location cannot be shown from one place and used from another.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::{
    Backend, ChosenTool, CommonArgs, STATION_FILE, StationFile, TARGET_ACCESS_FILE,
    TARGET_BEHAVIORS_DIR, TARGET_LOG_DIR, TARGET_RECIPES_DIR, TARGET_RUNS_DIR, TARGET_USERS_FILE,
    ToolPlace, config_dir, data_dir,
};

/// Why a location is where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A command-line flag, by name. A file placed beside a folder given
    /// by a flag (`run.json` beside `--behaviors`) names that flag.
    Flag(&'static str),
    /// Compiled into the application.
    BuiltIn,
    /// The tool folder (Goal 15).
    ToolFolder,
    /// What this station writes for the tool, kept per tool on the
    /// simulator (D158).
    Station,
    /// A choice saved in the station file (the recipe folder).
    Setting,
    /// The default for this backend.
    Default,
}

/// Where a location is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A file or folder on disk, which need not exist.
    Path(PathBuf),
    /// A text compiled into the application, under the name it is known
    /// by in messages.
    BuiltIn { name: String, text: &'static str },
    /// Nothing: no device file, or the built-in access levels.
    Nothing,
}

/// One location and why it is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub place: Place,
    pub from: Source,
}

impl Location {
    fn path(path: impl Into<PathBuf>, from: Source) -> Self {
        Self {
            place: Place::Path(path.into()),
            from,
        }
    }

    fn built_in(name: impl Into<String>, text: &'static str) -> Self {
        Self {
            place: Place::BuiltIn {
                name: name.into(),
                text,
            },
            from: Source::BuiltIn,
        }
    }

    /// The path, for a location on disk.
    pub fn as_path(&self) -> Option<&Path> {
        match &self.place {
            Place::Path(p) => Some(p),
            _ => None,
        }
    }
}

/// What an application starts with, beyond the common arguments.
#[derive(Clone, Copy, Debug, Default)]
pub struct Start<'a> {
    /// The tool, from [`crate::choose_tool`].
    pub tool: Option<&'a ChosenTool>,
    /// The device file used with the built-in bench description when no
    /// `--devices` is given, as `(name, text)`.
    pub default_devices: Option<(&'static str, &'static str)>,
    /// `--layout`, which only the operator takes.
    pub layout: Option<&'a Path>,
}

/// The per-user folders and what is on the target, as found when the
/// application starts. A value of its own so tests can give their own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Homes {
    /// The per-user configuration directory, [`config_dir`].
    pub config: Option<PathBuf>,
    /// The per-user data directory, [`data_dir`].
    pub data: Option<PathBuf>,
    /// Whether [`TARGET_ACCESS_FILE`] exists.
    pub target_access: bool,
}

impl Homes {
    /// As found on this machine.
    pub fn here() -> Self {
        Self {
            config: config_dir(),
            data: data_dir(),
            target_access: Path::new(TARGET_ACCESS_FILE).exists(),
        }
    }
}

/// Every location an application reads or writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locations {
    /// The tool, when one is run: `None` for a tool from flags alone.
    pub tool: Option<ChosenTool>,
    pub bus: Location,
    /// [`Place::Nothing`] when the tool has no devices.
    pub devices: Location,
    /// The `--catalog` folders, then the tool's own, beside the built-in
    /// catalogue.
    pub catalogs: Vec<PathBuf>,
    pub layout: Location,
    pub behaviors: Location,
    pub recipes: Location,
    /// Where recipes are when neither `--recipes` nor the station file
    /// names a folder: what Files goes back to.
    pub recipes_default: PathBuf,
    /// Why the default is where it is: the station, or the backend's
    /// default.
    pub recipes_default_from: Source,
    /// The station file, which holds the recipe folder chosen for this
    /// station (D158). Beside the behaviors directory.
    pub station_file: Location,
    pub run_screen: Location,
    pub settings: Location,
    pub runs: Location,
    pub log: Location,
    pub users: Location,
    /// [`Place::Nothing`] for the built-in levels.
    pub access: Location,
    /// On the simulator, the folder of the tool's station data in the
    /// per-user configuration directory: `tools/<name>/` (D158).
    pub station: Option<PathBuf>,
    /// Files and folders of 0.13 in the per-user directories that would
    /// now be in the tool's own, which does not have them yet. They are
    /// named, never moved or read (D158).
    pub left_from_0_13: Vec<LeftOver>,
}

/// A file or folder left from 0.13 on the simulator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOver {
    /// What it is: `behaviors`, `run screen`, …
    pub what: &'static str,
    /// Where it is.
    pub old: PathBuf,
    /// Where it would be for this tool.
    pub new: PathBuf,
    /// Whether this tool has its own there already. The Files section
    /// names a 0.13 file either way; a startup note only while the
    /// tool has none of its own.
    pub own: bool,
}

impl std::fmt::Display for LeftOver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "not read, left from 0.13: {}, {}. This tool's place for it is {}; \
             copy it there to use it",
            self.what,
            self.old.display(),
            self.new.display()
        )
    }
}

/// `name` beside the folder `dir`, as 0.13 places `run.json`,
/// `layout.json`, and `settings.json` beside the behaviors directory.
fn beside(dir: &Path, name: &str) -> PathBuf {
    dir.parent()
        .map_or_else(|| PathBuf::from(name), |p| p.join(name))
}

impl Locations {
    /// Resolve every location from `args`, what the application starts
    /// with, and the per-user folders.
    pub fn resolve(args: &CommonArgs, start: &Start<'_>, homes: &Homes) -> Result<Self> {
        let igh = args.backend == Backend::Igh;
        let config = |what: &str, flag: &str| -> Result<PathBuf> {
            homes
                .config
                .clone()
                .with_context(|| format!("no home directory for the {what}; name one with {flag}"))
        };
        let data = |what: &str, flag: &str| -> Result<PathBuf> {
            homes
                .data
                .clone()
                .with_context(|| format!("no home directory for the {what}; name one with {flag}"))
        };

        // The tool's file `rel`, from the tool folder.
        let of_tool = |tool: &ChosenTool, rel: &str| -> Location {
            match &tool.folder.place {
                ToolPlace::BuiltIn(t) => match t.file(rel) {
                    Some(text) => Location {
                        place: Place::BuiltIn {
                            name: format!("{} (built in)", tool.folder.path(rel).display()),
                            text,
                        },
                        from: Source::ToolFolder,
                    },
                    // Not compiled in: named, and refused when read.
                    None => Location::path(tool.folder.path(rel), Source::ToolFolder),
                },
                ToolPlace::Folder(_) => Location::path(tool.folder.path(rel), Source::ToolFolder),
            }
        };
        // Each flag comes first, file by file (D157).
        let bus = match (&args.config, start.tool) {
            (Some(path), _) => Location::path(path, Source::Flag("--config")),
            (None, Some(tool)) => of_tool(tool, &tool.folder.def.bus),
            (None, None) => {
                Location::built_in("tools/bench/bus.toml (built in)", vc_config::BENCH_CONFIG)
            }
        };
        let devices = match (&args.devices, start.tool, start.default_devices) {
            (Some(path), _, _) => Location::path(path, Source::Flag("--devices")),
            (None, Some(tool), _) => of_tool(tool, &tool.folder.def.devices),
            (None, None, Some((name, text))) if args.config.is_none() => {
                Location::built_in(name, text)
            }
            (None, None, _) => Location {
                place: Place::Nothing,
                from: Source::Default,
            },
        };
        let mut catalogs = args.catalogs.clone();
        if let Some(tool) = start.tool {
            catalogs.extend(tool.folder.def.catalog.iter().map(|c| tool.folder.path(c)));
        }

        // On the simulator a named tool keeps what the station writes in
        // folders of its own (D158); a tool from flags alone, and the real
        // bus, keep the places of 0.13.
        let station_name = start
            .tool
            .filter(|_| !igh)
            .map(|t| t.folder.def.name.clone());
        let per_tool = |base: PathBuf| match &station_name {
            Some(name) => (base.join("tools").join(name), Source::Station),
            None => (base, Source::Default),
        };
        let behaviors = match (&args.behaviors, igh) {
            (Some(dir), _) => Location::path(dir, Source::Flag("--behaviors")),
            (None, true) => Location::path(TARGET_BEHAVIORS_DIR, Source::Default),
            (None, false) => {
                let (base, from) = per_tool(config("behavior files", "--behaviors")?);
                Location::path(base.join("behaviors"), from)
            }
        };
        let behaviors_dir = behaviors.as_path().unwrap_or(Path::new("behaviors"));
        let beside_behaviors = |name: &str| Location {
            place: Place::Path(beside(behaviors_dir, name)),
            from: behaviors.from,
        };

        let (recipes_default, recipes_from) = if igh {
            (PathBuf::from(TARGET_RECIPES_DIR), Source::Default)
        } else {
            let (base, from) = per_tool(config("recipe files", "--recipes")?);
            (base.join("recipes"), from)
        };
        // The station's own choice, read by every application that runs
        // the tool. A bad station file stops startup, naming it.
        let station_file = beside_behaviors(STATION_FILE);
        let chosen = match station_file.as_path() {
            Some(path) => StationFile::load(path)?.recipes_dir,
            None => None,
        };
        let recipes = match (&args.recipes, chosen) {
            (Some(dir), _) => Location::path(dir, Source::Flag("--recipes")),
            (None, Some(dir)) => Location::path(dir, Source::Setting),
            (None, None) => Location::path(&recipes_default, recipes_from),
        };

        let run_screen = match &args.run_screen {
            Some(file) => Location::path(file, Source::Flag("--run-screen")),
            None => beside_behaviors("run.json"),
        };
        let layout = match start.layout {
            Some(file) => Location::path(file, Source::Flag("--layout")),
            None => beside_behaviors("layout.json"),
        };
        let settings = beside_behaviors("settings.json");

        let runs = match (&args.runs_dir, igh) {
            (Some(dir), _) => Location::path(dir, Source::Flag("--runs-dir")),
            (None, true) => Location::path(TARGET_RUNS_DIR, Source::Default),
            (None, false) => {
                let (base, from) = per_tool(data("process data", "--runs-dir")?);
                Location::path(base.join("runs"), from)
            }
        };
        let log = match (&args.log_dir, igh) {
            (Some(dir), _) => Location::path(dir, Source::Flag("--log-dir")),
            (None, true) => Location::path(TARGET_LOG_DIR, Source::Default),
            (None, false) => {
                let (base, from) = per_tool(data("command log", "--log-dir")?);
                Location::path(base.join("log"), from)
            }
        };
        let users = match (&args.users, igh) {
            (Some(file), _) => Location::path(file, Source::Flag("--users")),
            (None, true) => Location::path(TARGET_USERS_FILE, Source::Default),
            (None, false) => Location::path(
                config("password file", "--users")?.join("users.toml"),
                Source::Default,
            ),
        };
        let access = match &args.access {
            Some(file) => Location::path(file, Source::Flag("--access")),
            None if igh && homes.target_access => {
                Location::path(TARGET_ACCESS_FILE, Source::Default)
            }
            None => Location {
                place: Place::Nothing,
                from: Source::Default,
            },
        };

        // What 0.13 left where this tool's own would be (D158, as of
        // 2026-12-19: named for as long as it is there).
        let mut left_from_0_13 = Vec::new();
        if station_name.is_some() {
            let olds = [
                (
                    "behaviors",
                    &behaviors,
                    homes.config.as_ref().map(|c| c.join("behaviors")),
                ),
                (
                    "recipes",
                    &recipes,
                    homes.config.as_ref().map(|c| c.join("recipes")),
                ),
                (
                    "run screen",
                    &run_screen,
                    homes.config.as_ref().map(|c| c.join("run.json")),
                ),
                (
                    "layout",
                    &layout,
                    homes.config.as_ref().map(|c| c.join("layout.json")),
                ),
                (
                    "settings",
                    &settings,
                    homes.config.as_ref().map(|c| c.join("settings.json")),
                ),
                (
                    "process data",
                    &runs,
                    homes.data.as_ref().map(|d| d.join("runs")),
                ),
                (
                    "command log",
                    &log,
                    homes.data.as_ref().map(|d| d.join("log")),
                ),
            ];
            for (what, location, old) in olds {
                let (Some(new), Some(old)) = (location.as_path(), old) else {
                    continue;
                };
                if location.from == Source::Station && old.exists() {
                    left_from_0_13.push(LeftOver {
                        what,
                        old,
                        new: new.to_path_buf(),
                        own: new.exists(),
                    });
                }
            }
        }
        let station = station_name
            .as_ref()
            .and_then(|name| homes.config.as_ref().map(|c| c.join("tools").join(name)));

        Ok(Self {
            tool: start.tool.cloned(),
            bus,
            devices,
            catalogs,
            layout,
            behaviors,
            recipes,
            recipes_default,
            recipes_default_from: recipes_from,
            station_file,
            run_screen,
            settings,
            runs,
            log,
            users,
            access,
            station,
            left_from_0_13,
        })
    }

    /// Whether the recipe folder was given with `--recipes`, which comes
    /// before the station's choice.
    pub fn recipes_by_flag(&self) -> bool {
        matches!(self.recipes.from, Source::Flag(_))
    }

    /// Whether the recipe folder is the default: neither `--recipes` nor
    /// the station file names one.
    pub fn recipes_are_default(&self) -> bool {
        !matches!(self.recipes.from, Source::Flag(_) | Source::Setting)
    }

    /// Choose the recipe folder for this station, or with `None` go back
    /// to the default: written to the station file, and the location
    /// follows. Refused when `--recipes` names the folder for this run.
    /// The one location changed while the application runs (D159).
    pub fn choose_recipes(&mut self, dir: Option<PathBuf>) -> Result<()> {
        if self.recipes_by_flag() {
            anyhow::bail!("the recipe folder is set by --recipes for this run");
        }
        let path = self
            .station_file
            .as_path()
            .context("no station file here")?;
        StationFile {
            recipes_dir: dir.clone(),
        }
        .save(path)?;
        self.recipes = match dir {
            Some(dir) => Location::path(dir, Source::Setting),
            None => Location::path(&self.recipes_default, self.recipes_default_from),
        };
        Ok(())
    }

    /// The 0.13 files to name at startup: those this tool has no own
    /// copy of yet, so the note is there only while it asks for
    /// something (D158).
    pub fn notes_from_0_13(&self) -> impl Iterator<Item = &LeftOver> {
        self.left_from_0_13.iter().filter(|left| !left.own)
    }

    /// The behaviors directory.
    pub fn behaviors_dir(&self) -> &Path {
        self.behaviors.as_path().unwrap_or(Path::new("behaviors"))
    }

    /// The recipe folder.
    pub fn recipes_dir(&self) -> &Path {
        self.recipes.as_path().unwrap_or(&self.recipes_default)
    }

    /// The run screen file.
    pub fn run_screen_path(&self) -> &Path {
        self.run_screen.as_path().unwrap_or(Path::new("run.json"))
    }

    /// The layout file.
    pub fn layout_path(&self) -> &Path {
        self.layout.as_path().unwrap_or(Path::new("layout.json"))
    }

    /// The settings file.
    pub fn settings_path(&self) -> &Path {
        self.settings
            .as_path()
            .unwrap_or(Path::new("settings.json"))
    }

    /// The process data's directory.
    pub fn runs_dir(&self) -> &Path {
        self.runs.as_path().unwrap_or(Path::new("runs"))
    }

    /// The command log's directory.
    pub fn log_dir(&self) -> &Path {
        self.log.as_path().unwrap_or(Path::new("log"))
    }

    /// The password file.
    pub fn users_path(&self) -> &Path {
        self.users.as_path().unwrap_or(Path::new("users.toml"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn homes() -> Homes {
        Homes {
            config: Some("/home/op/.config/vacuumcore".into()),
            data: Some("/home/op/.local/share/vacuumcore".into()),
            target_access: true,
        }
    }

    fn args(list: &[&str]) -> CommonArgs {
        CommonArgs::parse(list.iter().map(|s| s.to_string()), &[], "usage").unwrap()
    }

    /// The tool `list` runs, as the operator chooses it.
    fn chosen(list: &[&str]) -> Option<ChosenTool> {
        crate::choose_tool(&args(list), true).unwrap()
    }

    fn path(l: &Location) -> (&Path, Source) {
        (l.as_path().expect("a path"), l.from)
    }

    #[test]
    fn the_simulator_with_no_flags_keeps_the_demo_s_station_data_per_tool() {
        let rie = chosen(&[]);
        let start = Start {
            tool: rie.as_ref(),
            ..Start::default()
        };
        let l = Locations::resolve(&args(&[]), &start, &homes()).unwrap();
        let config = Path::new("/home/op/.config/vacuumcore");
        let data = Path::new("/home/op/.local/share/vacuumcore");
        assert_eq!(
            l.bus.place,
            Place::BuiltIn {
                name: "tools/rie/bus.toml (built in)".into(),
                text: vc_config::DEMO_BUS
            }
        );
        assert_eq!(l.bus.from, Source::ToolFolder);
        assert_eq!(
            l.tool
                .as_ref()
                .map(|t| (t.folder.def.name.as_str(), t.from)),
            Some(("rie", Source::Default))
        );
        assert!(matches!(l.devices.place, Place::BuiltIn { .. }));
        // What the station writes is the tool's own (D158).
        let st = Source::Station;
        let (rie, rie_data) = (config.join("tools/rie"), data.join("tools/rie"));
        assert_eq!(l.station.as_deref(), Some(rie.as_path()));
        assert_eq!(path(&l.behaviors), (&*rie.join("behaviors"), st));
        assert_eq!(path(&l.recipes), (&*rie.join("recipes"), st));
        assert_eq!(l.recipes_default, rie.join("recipes"));
        assert_eq!(path(&l.station_file), (&*rie.join("station.json"), st));
        assert_eq!(path(&l.run_screen), (&*rie.join("run.json"), st));
        assert_eq!(path(&l.layout), (&*rie.join("layout.json"), st));
        assert_eq!(path(&l.settings), (&*rie.join("settings.json"), st));
        assert_eq!(path(&l.runs), (&*rie_data.join("runs"), st));
        assert_eq!(path(&l.log), (&*rie_data.join("log"), st));
        // Users are the station's, for every tool it runs.
        let d = Source::Default;
        assert_eq!(path(&l.users), (&*config.join("users.toml"), d));
        // The target's access file is never read on the simulator.
        assert_eq!(l.access.place, Place::Nothing);
    }

    #[test]
    fn a_tool_from_flags_alone_on_the_simulator_is_as_in_0_13() {
        let a = args(&["--config", "b.toml", "--devices", "d.toml"]);
        assert!(chosen(&["--config", "b.toml", "--devices", "d.toml"]).is_none());
        let l = Locations::resolve(&a, &Start::default(), &homes()).unwrap();
        let config = Path::new("/home/op/.config/vacuumcore");
        let data = Path::new("/home/op/.local/share/vacuumcore");
        let d = Source::Default;
        assert_eq!(l.station, None);
        assert_eq!(path(&l.behaviors), (&*config.join("behaviors"), d));
        assert_eq!(path(&l.recipes), (&*config.join("recipes"), d));
        assert_eq!(path(&l.run_screen), (&*config.join("run.json"), d));
        assert_eq!(path(&l.layout), (&*config.join("layout.json"), d));
        assert_eq!(path(&l.settings), (&*config.join("settings.json"), d));
        assert_eq!(path(&l.station_file), (&*config.join("station.json"), d));
        assert_eq!(path(&l.runs), (&*data.join("runs"), d));
        assert_eq!(path(&l.log), (&*data.join("log"), d));
        assert!(l.left_from_0_13.is_empty());
    }

    #[test]
    fn two_tools_with_a_system_of_one_name_keep_separate_files() {
        let homes = homes();
        let resolve = |list: &[&str]| {
            let tool = chosen(list);
            let start = Start {
                tool: tool.as_ref(),
                ..Start::default()
            };
            Locations::resolve(&args(list), &start, &homes).unwrap()
        };
        let (rie, two) = (resolve(&[]), resolve(&["--tool", "test-two-systems"]));
        // Both have a `chamber`; each has its own chamber.json.
        assert_ne!(rie.behaviors_dir(), two.behaviors_dir());
        assert!(
            two.behaviors_dir()
                .ends_with("tools/test-two-systems/behaviors")
        );
        for (a, b) in [
            (rie.recipes_dir(), two.recipes_dir()),
            (rie.run_screen_path(), two.run_screen_path()),
            (rie.settings_path(), two.settings_path()),
            (rie.layout_path(), two.layout_path()),
            (rie.runs_dir(), two.runs_dir()),
            (rie.log_dir(), two.log_dir()),
        ] {
            assert_ne!(a, b);
        }
        assert_eq!(rie.users_path(), two.users_path());
    }

    #[test]
    fn files_left_from_0_13_are_named_and_not_read() {
        let base = std::env::temp_dir().join(format!("vc-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (config, data) = (base.join("config"), base.join("data"));
        std::fs::create_dir_all(config.join("behaviors")).unwrap();
        std::fs::write(config.join("behaviors/chamber.json"), "{}").unwrap();
        std::fs::write(config.join("run.json"), "{}").unwrap();
        std::fs::create_dir_all(data.join("runs")).unwrap();
        let homes = Homes {
            config: Some(config.clone()),
            data: Some(data.clone()),
            target_access: false,
        };
        let rie = chosen(&[]);
        let start = Start {
            tool: rie.as_ref(),
            ..Start::default()
        };
        let l = Locations::resolve(&args(&[]), &start, &homes).unwrap();
        let named: Vec<(&str, PathBuf, PathBuf)> = l
            .left_from_0_13
            .iter()
            .map(|x| (x.what, x.old.clone(), x.new.clone()))
            .collect();
        assert_eq!(
            named,
            [
                (
                    "behaviors",
                    config.join("behaviors"),
                    config.join("tools/rie/behaviors")
                ),
                (
                    "run screen",
                    config.join("run.json"),
                    config.join("tools/rie/run.json")
                ),
                (
                    "process data",
                    data.join("runs"),
                    data.join("tools/rie/runs")
                ),
            ]
        );
        // Read from the tool's own, never from 0.13's.
        assert_eq!(l.behaviors_dir(), config.join("tools/rie/behaviors"));
        let text = l.left_from_0_13[0].to_string();
        assert!(
            text.contains("not read") && text.contains("tools/rie/behaviors"),
            "{text}"
        );
        // While the tool has none of its own, each is a startup note.
        assert_eq!(l.notes_from_0_13().count(), 3);
        // Once the tool has its own, they are still named, for the Files
        // section, but no longer at startup.
        std::fs::create_dir_all(config.join("tools/rie/behaviors")).unwrap();
        std::fs::write(config.join("tools/rie/run.json"), "{}").unwrap();
        std::fs::create_dir_all(data.join("tools/rie/runs")).unwrap();
        let l = Locations::resolve(&args(&[]), &start, &homes).unwrap();
        assert_eq!(l.left_from_0_13.len(), 3, "{:?}", l.left_from_0_13);
        assert!(l.left_from_0_13.iter().all(|left| left.own));
        assert_eq!(l.notes_from_0_13().count(), 0);
        // Nothing was moved.
        assert!(config.join("behaviors/chamber.json").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_real_bus_with_no_flags_is_as_in_0_13() {
        let start = Start {
            default_devices: Some(("bench devices", vc_config::BENCH_DEVICES)),
            ..Start::default()
        };
        let l = Locations::resolve(&args(&["--backend", "igh"]), &start, &homes()).unwrap();
        let d = Source::Default;
        assert!(matches!(&l.bus.place, Place::BuiltIn { name, .. } if name.contains("bench")));
        assert!(matches!(&l.devices.place, Place::BuiltIn { name, .. } if name == "bench devices"));
        let lib = Path::new("/var/lib/vacuumcore");
        assert_eq!(path(&l.behaviors), (&*lib.join("behaviors"), d));
        assert_eq!(path(&l.recipes), (&*lib.join("recipes"), d));
        assert_eq!(path(&l.run_screen), (&*lib.join("run.json"), d));
        assert_eq!(path(&l.layout), (&*lib.join("layout.json"), d));
        assert_eq!(path(&l.settings), (&*lib.join("settings.json"), d));
        assert_eq!(path(&l.station_file), (&*lib.join("station.json"), d));
        assert_eq!(path(&l.runs), (&*lib.join("runs"), d));
        assert_eq!(path(&l.log), (Path::new("/var/log/vacuumcore"), d));
        assert_eq!(path(&l.users), (&*lib.join("users.toml"), d));
        assert_eq!(
            path(&l.access),
            (Path::new("/etc/vacuumcore/access.toml"), d)
        );
        let none = Homes {
            target_access: false,
            ..homes()
        };
        let l = Locations::resolve(&args(&["--backend", "igh"]), &start, &none).unwrap();
        assert_eq!(l.access.place, Place::Nothing);
    }

    /// The bench as a small tool with its run screen, as
    /// `docs/target-setup.md` ran it for 0.13 (Goal 10 step 10.10), with
    /// the files' new places.
    #[test]
    fn the_target_command_line_of_0_13() {
        let a = args(&[
            "--backend",
            "igh",
            "--rt",
            "--rt-cpu",
            "5",
            "--config",
            "tools/bench/mfc/bus.toml",
            "--devices",
            "tools/bench/small-tool/devices.toml",
            "--behaviors",
            "tools/bench/small-tool/behaviors",
            "--recipes",
            "tools/bench/small-tool/recipes",
            "--run-screen",
            "tools/bench/small-tool/run.json",
        ]);
        let start = Start {
            default_devices: Some(("bench devices", vc_config::BENCH_DEVICES)),
            ..Start::default()
        };
        let l = Locations::resolve(&a, &start, &homes()).unwrap();
        let small = Path::new("tools/bench/small-tool");
        assert_eq!(
            path(&l.bus),
            (
                Path::new("tools/bench/mfc/bus.toml"),
                Source::Flag("--config")
            )
        );
        assert_eq!(
            path(&l.devices),
            (&*small.join("devices.toml"), Source::Flag("--devices"))
        );
        let behaviors = Source::Flag("--behaviors");
        assert_eq!(path(&l.behaviors), (&*small.join("behaviors"), behaviors));
        assert_eq!(
            path(&l.recipes),
            (&*small.join("recipes"), Source::Flag("--recipes"))
        );
        assert_eq!(
            path(&l.run_screen),
            (&*small.join("run.json"), Source::Flag("--run-screen"))
        );
        // Beside the behaviors directory, as in 0.13.
        assert_eq!(
            path(&l.settings),
            (&*small.join("settings.json"), behaviors)
        );
        assert_eq!(path(&l.layout), (&*small.join("layout.json"), behaviors));
        assert_eq!(
            path(&l.runs),
            (Path::new("/var/lib/vacuumcore/runs"), Source::Default)
        );
        assert_eq!(
            path(&l.log),
            (Path::new("/var/log/vacuumcore"), Source::Default)
        );
        assert_eq!(l.recipes_default, Path::new("/var/lib/vacuumcore/recipes"));
    }

    #[test]
    fn a_config_alone_uses_no_built_in_devices() {
        // As in 0.13: --config or --devices runs no tool unless --tool
        // is given.
        assert!(chosen(&["--config", "b.toml"]).is_none());
        let start = Start {
            default_devices: Some(("bench devices", vc_config::BENCH_DEVICES)),
            ..Start::default()
        };
        let l = Locations::resolve(&args(&["--config", "b.toml"]), &start, &homes()).unwrap();
        assert_eq!(
            path(&l.bus),
            (Path::new("b.toml"), Source::Flag("--config"))
        );
        assert_eq!(l.devices.place, Place::Nothing);
        // --devices alone is on the built-in bench description.
        let l = Locations::resolve(&args(&["--devices", "d.toml"]), &start, &homes()).unwrap();
        assert!(matches!(&l.bus.place, Place::BuiltIn { name, .. } if name.contains("bench")));
    }

    #[test]
    fn a_flag_comes_before_the_tool_file_by_file() {
        let list = ["--tool", "rie", "--config", "b.toml", "--recipes", "/tmp/r"];
        let tool = chosen(&list);
        let start = Start {
            tool: tool.as_ref(),
            ..Start::default()
        };
        let l = Locations::resolve(&args(&list), &start, &homes()).unwrap();
        assert_eq!(
            path(&l.bus),
            (Path::new("b.toml"), Source::Flag("--config"))
        );
        assert!(
            matches!(&l.devices.place, Place::BuiltIn { name, .. } if name == "tools/rie/devices.toml (built in)")
        );
        assert_eq!(l.devices.from, Source::ToolFolder);
        assert_eq!(
            path(&l.recipes),
            (Path::new("/tmp/r"), Source::Flag("--recipes"))
        );
        // Everything else is as `--tool rie` has it.
        assert_eq!(
            path(&l.behaviors),
            (
                Path::new("/home/op/.config/vacuumcore/tools/rie/behaviors"),
                Source::Station
            )
        );
    }

    #[test]
    fn a_tool_folder_on_disk() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/bench/small-tool");
        let list = ["--backend", "igh", "--tool", dir.to_str().unwrap()];
        let tool = chosen(&list);
        let start = Start {
            tool: tool.as_ref(),
            ..Start::default()
        };
        let l = Locations::resolve(&args(&list), &start, &homes()).unwrap();
        let (bus, from) = path(&l.bus);
        assert!(
            bus.ends_with("tools/bench/mfc/bus.toml"),
            "{}",
            bus.display()
        );
        assert!(!bus.to_string_lossy().contains(".."), "{}", bus.display());
        assert_eq!(from, Source::ToolFolder);
        assert!(path(&l.devices).0.ends_with("small-tool/devices.toml"));
        // Station data stays where 0.13 has it on the target.
        assert_eq!(
            path(&l.behaviors),
            (Path::new("/var/lib/vacuumcore/behaviors"), Source::Default)
        );
    }

    #[test]
    fn every_flag_is_named() {
        let a = args(&[
            "--users",
            "u.toml",
            "--log-dir",
            "l",
            "--runs-dir",
            "r",
            "--access",
            "a.toml",
            "--catalog",
            "terminals",
        ]);
        let start = Start {
            layout: Some(Path::new("my-layout.json")),
            ..Start::default()
        };
        let l = Locations::resolve(&a, &start, &homes()).unwrap();
        assert_eq!(
            path(&l.users),
            (Path::new("u.toml"), Source::Flag("--users"))
        );
        assert_eq!(path(&l.log), (Path::new("l"), Source::Flag("--log-dir")));
        assert_eq!(path(&l.runs), (Path::new("r"), Source::Flag("--runs-dir")));
        assert_eq!(
            path(&l.access),
            (Path::new("a.toml"), Source::Flag("--access"))
        );
        assert_eq!(
            path(&l.layout),
            (Path::new("my-layout.json"), Source::Flag("--layout"))
        );
        assert_eq!(l.catalogs, [PathBuf::from("terminals")]);
    }

    #[test]
    fn the_recipe_folder_is_the_flag_then_the_station_file_then_the_default() {
        let base = std::env::temp_dir().join(format!("vc-recipes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let homes = Homes {
            config: Some(base.join("config")),
            data: Some(base.join("data")),
            target_access: false,
        };
        let resolve = |list: &[&str]| {
            let tool = chosen(list);
            let start = Start {
                tool: tool.as_ref(),
                ..Start::default()
            };
            Locations::resolve(&args(list), &start, &homes).unwrap()
        };
        let own = base.join("config/tools/rie/recipes");
        let mut l = resolve(&[]);
        assert_eq!(path(&l.recipes), (&*own, Source::Station));
        assert!(l.recipes_are_default());
        // Chosen: written to the station file, and there at the next
        // start, for any application that runs the tool.
        let saved = Path::new("/srv/recipes");
        l.choose_recipes(Some(saved.to_path_buf())).unwrap();
        assert_eq!(path(&l.recipes), (saved, Source::Setting));
        assert!(base.join("config/tools/rie/station.json").exists());
        let l = resolve(&[]);
        assert_eq!(path(&l.recipes), (saved, Source::Setting));
        assert_eq!(l.recipes_default, own);
        assert!(!l.recipes_are_default());
        // Another tool has its own station file, and so its own folder.
        let two = resolve(&["--tool", "test-two-systems"]);
        assert_eq!(two.recipes.from, Source::Station);
        // --recipes comes first, and the choice is refused for that run.
        let mut flag = resolve(&["--recipes", "/tmp/r"]);
        assert_eq!(
            path(&flag.recipes),
            (Path::new("/tmp/r"), Source::Flag("--recipes"))
        );
        assert!(flag.recipes_by_flag());
        let e = flag.choose_recipes(None).unwrap_err().to_string();
        assert!(e.contains("--recipes"), "{e}");
        // Back to the default.
        let mut l = resolve(&[]);
        l.choose_recipes(None).unwrap();
        assert_eq!(path(&l.recipes), (&*own, Source::Station));
        assert_eq!(resolve(&[]).recipes.from, Source::Station);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_bad_station_file_stops_startup_naming_it() {
        let base = std::env::temp_dir().join(format!("vc-bad-station-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let file = base.join("config/tools/rie/station.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{ "format": 1, "recipes": "/r" }"#).unwrap();
        let homes = Homes {
            config: Some(base.join("config")),
            data: Some(base.join("data")),
            target_access: false,
        };
        let rie = chosen(&[]);
        let start = Start {
            tool: rie.as_ref(),
            ..Start::default()
        };
        let e = Locations::resolve(&args(&[]), &start, &homes).unwrap_err();
        let text = format!("{e:#}");
        assert!(
            text.contains("station.json") && text.contains("`recipes`"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn no_home_on_the_simulator_names_the_flag() {
        let none = Homes {
            config: None,
            data: None,
            target_access: false,
        };
        let e = Locations::resolve(&args(&[]), &Start::default(), &none).unwrap_err();
        assert!(e.to_string().contains("--behaviors"), "{e}");
        // On the real bus no home is needed.
        Locations::resolve(&args(&["--backend", "igh"]), &Start::default(), &none).unwrap();
    }
}
