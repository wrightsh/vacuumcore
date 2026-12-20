//! The Files table: every location as a row, with where it is, where
//! that came from, and its state (Goal 15, D159). The Settings tab and
//! `--where` show the same rows.

use std::path::{Path, PathBuf};

use crate::{Backend, Locations, Place, Source, ToolPlace};

/// Whether a row is a file or a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
}

/// Where a row's location is, for showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    /// On disk: Copy puts the whole path on the clipboard.
    Path(PathBuf),
    /// Not on disk: compiled in, or nothing.
    Text(String),
}

impl std::fmt::Display for Where {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Where::Path(p) => write!(f, "{}", p.display()),
            Where::Text(t) => f.write_str(t),
        }
    }
}

/// One row of the Files table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// What it is: `Bus file`, `Behaviors`, …
    pub what: String,
    pub place: Where,
    /// Where that came from: a flag by name, `tool folder`, `built in`,
    /// `station`, `setting`, `default`, or `0.13`.
    pub from: String,
    pub kind: Kind,
    /// The application writes here, so whether it can is part of the
    /// state.
    pub writes: bool,
    /// Where a save goes, when that is not [`Row::place`]: the station's
    /// file, while the tool folder's is used.
    pub saves_to: Option<PathBuf>,
    /// A fixed state: why the location is not read.
    pub note: Option<String>,
}

impl Row {
    fn new(what: &str, place: Where, from: impl Into<String>, kind: Kind) -> Self {
        // Shown whole: a path given relative to where the application was
        // started is made absolute, for the table and for Copy.
        let place = match place {
            Where::Path(p) => Where::Path(std::path::absolute(&p).unwrap_or(p)),
            text => text,
        };
        Self {
            what: what.to_owned(),
            place,
            from: from.into(),
            kind,
            writes: false,
            saves_to: None,
            note: None,
        }
    }

    fn writes(mut self) -> Self {
        self.writes = true;
        self
    }

    /// A row of an application's own, such as the operator's themes.
    pub fn own(what: &str, path: Option<PathBuf>, kind: Kind, writes: bool) -> Self {
        let place = path.map_or_else(|| Where::Text("none".to_owned()), Where::Path);
        Self {
            writes,
            ..Self::new(what, place, "default", kind)
        }
    }

    /// The path to copy, for a row on disk.
    pub fn path(&self) -> Option<&Path> {
        match &self.place {
            Where::Path(p) => Some(p),
            Where::Text(_) => None,
        }
    }
}

/// What the header says: the tool, the version, and the backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The tool's title, its name, and where it came from; `None` for a
    /// tool from flags alone.
    pub tool: Option<(String, String, String)>,
    pub version: &'static str,
    pub backend: &'static str,
}

/// The name of a source, as the table shows it.
pub fn source_name(source: Source) -> String {
    match source {
        Source::Flag(flag) => flag.to_owned(),
        Source::BuiltIn => "built in".to_owned(),
        Source::ToolFolder => "tool folder".to_owned(),
        Source::Station => "station".to_owned(),
        Source::Setting => "setting".to_owned(),
        Source::Default => "default".to_owned(),
    }
}

impl Locations {
    /// The header of the Files table.
    pub fn header(&self, backend: Backend) -> Header {
        Header {
            tool: self.tool.as_ref().map(|t| {
                let from = match &t.folder.place {
                    ToolPlace::BuiltIn(_) => "built in".to_owned(),
                    ToolPlace::Folder(dir) => match &t.folder.link {
                        Some(link) => format!("{} (by the link {})", dir.display(), link.display()),
                        None => dir.display().to_string(),
                    },
                };
                let from = match t.from {
                    Source::Flag(flag) => format!("{from}, {flag}"),
                    _ => format!("{from}, default"),
                };
                (t.folder.def.title.clone(), t.folder.def.name.clone(), from)
            }),
            version: env!("CARGO_PKG_VERSION"),
            backend: match backend {
                Backend::Sim => "Simulator",
                Backend::Igh => "Real bus",
            },
        }
    }

    /// Every location as a row of the Files table, in the table's order.
    /// `own` are the application's own rows, put after the station's.
    pub fn rows(&self, own: &[Row]) -> Vec<Row> {
        let mut rows = Vec::new();
        let path_row = |what: &str, l: &crate::Location, kind: Kind| -> Row {
            let place = match &l.place {
                Place::Path(p) => Where::Path(p.clone()),
                Place::BuiltIn { name, .. } => Where::Text(name.clone()),
                Place::Nothing => Where::Text("none".to_owned()),
            };
            Row::new(what, place, source_name(l.from), kind)
        };
        if let Some(tool) = &self.tool {
            let file = tool.folder.path(vc_config::TOOL_FILE);
            let (place, from) = match &tool.folder.place {
                ToolPlace::BuiltIn(_) => (
                    Where::Text(format!("{} (built in)", file.display())),
                    "built in",
                ),
                ToolPlace::Folder(_) => (Where::Path(file), "tool folder"),
            };
            rows.push(Row::new("Tool file", place, from, Kind::File));
        }
        rows.push(path_row("Bus file", &self.bus, Kind::File));
        rows.push(path_row("Device file", &self.devices, Kind::File));
        rows.push(self.saved_or_tool("Layout", &self.layout, "layout.json"));
        rows.push(path_row("Behaviors", &self.behaviors, Kind::Folder).writes());
        if let Some(tool) = &self.tool {
            let dir = tool.folder.path("behaviors");
            let (place, from) = match &tool.folder.place {
                ToolPlace::BuiltIn(_) => (
                    Where::Text(format!("{}/ (built in)", dir.display())),
                    "built in",
                ),
                ToolPlace::Folder(_) => (Where::Path(dir), "tool folder"),
            };
            rows.push(Row::new(
                "Behaviors of the tool folder",
                place,
                from,
                Kind::Folder,
            ));
        }
        rows.push(path_row("Recipes", &self.recipes, Kind::Folder).writes());
        rows.push(self.saved_or_tool("Run screen", &self.run_screen, "run.json"));
        rows.push(path_row("Settings", &self.settings, Kind::File).writes());
        rows.push(path_row("Station file", &self.station_file, Kind::File).writes());
        rows.push(path_row("Process data", &self.runs, Kind::Folder).writes());
        rows.push(path_row("Command log", &self.log, Kind::Folder).writes());
        rows.push(path_row("Users", &self.users, Kind::File).writes());
        let mut access = path_row("Access", &self.access, Kind::File);
        if self.access.place == Place::Nothing {
            access.place = Where::Text("built-in levels".to_owned());
        }
        rows.push(access);
        rows.push(Row::new(
            "Catalogue",
            Where::Text("catalog/ (built in)".to_owned()),
            "built in",
            Kind::Folder,
        ));
        for dir in &self.catalogs {
            rows.push(Row::new(
                "Catalogue",
                Where::Path(dir.clone()),
                "--catalog or tool folder",
                Kind::Folder,
            ));
        }
        rows.extend(own.iter().cloned());
        for left in &self.left_from_0_13 {
            let mut row = Row::new(
                &format!("{} (0.13)", capitalize(left.what)),
                Where::Path(left.old.clone()),
                "0.13",
                if left.old.is_dir() {
                    Kind::Folder
                } else {
                    Kind::File
                },
            );
            row.note = Some(if left.own {
                format!("not read; this tool has its own, {}", left.new.display())
            } else {
                format!("not read; this tool's is {}", left.new.display())
            });
            rows.push(row);
        }
        rows
    }

    /// A file a station saves, which the tool folder gives until then.
    fn saved_or_tool(&self, what: &str, station: &crate::Location, rel: &str) -> Row {
        let mut row = Row::new(
            what,
            match &station.place {
                Place::Path(p) => Where::Path(p.clone()),
                _ => Where::Text("none".to_owned()),
            },
            source_name(station.from),
            Kind::File,
        )
        .writes();
        let saved = station.as_path().is_some_and(Path::exists);
        if let (false, Some(tool)) = (saved, &self.tool) {
            let file = tool.folder.path(rel);
            let given = match &tool.folder.place {
                ToolPlace::BuiltIn(t) => t.file(rel).map(|_| {
                    (
                        Where::Text(format!("{} (built in)", file.display())),
                        "built in",
                    )
                }),
                ToolPlace::Folder(_) => file
                    .exists()
                    .then(|| (Where::Path(file.clone()), "tool folder")),
            };
            if let Some((place, from)) = given {
                row.saves_to = station.as_path().map(Path::to_path_buf);
                row.place = match place {
                    Where::Path(p) => Where::Path(std::path::absolute(&p).unwrap_or(p)),
                    text => text,
                };
                row.from = from.to_owned();
            }
        }
        row
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// What is true of `row` now: read from disk, so call it off the UI
/// thread. `tool_behaviors` is the tool folder's behavior files, as
/// `(owner, text)`, to tell a station file that differs from them.
/// `min_free` is the free space below which the runs directory is
/// warned of.
pub fn state(row: &Row, tool_behaviors: &[(String, String)], min_free: u64) -> String {
    if let Some(note) = &row.note {
        return note.clone();
    }
    let Some(path) = row.path() else {
        return match &row.place {
            Where::Text(t) if t.ends_with("(built in)") => match &row.saves_to {
                Some(to) => format!("not saved; saves go to {}", to.display()),
                None => String::new(),
            },
            _ => String::new(),
        };
    };
    let mut parts: Vec<String> = Vec::new();
    match (row.kind, path.exists()) {
        (Kind::File, false) => parts.push("missing".to_owned()),
        (Kind::File, true) if row.saves_to.is_some() => parts.push("read".to_owned()),
        (Kind::File, true) if row.writes => parts.push("saved".to_owned()),
        (Kind::File, true) => parts.push("read".to_owned()),
        (Kind::Folder, false) => parts.push("missing".to_owned()),
        (Kind::Folder, true) => {
            let files = json_like_files(path);
            if row.what == "Behaviors" {
                parts.push(behaviors_state(path, tool_behaviors));
            } else if row.what == "Process data" {
                // Runs are in a folder per system and month, not at the top.
                parts.push(match runs_in(path) {
                    1 => "1 run".to_owned(),
                    n => format!("{n} runs"),
                });
            } else {
                parts.push(match files {
                    1 => "1 file".to_owned(),
                    n => format!("{n} files"),
                });
            }
        }
    }
    if let Some(to) = &row.saves_to {
        parts.push(format!("not saved; saves go to {}", to.display()));
    }
    if row.writes {
        parts.push(if writable(path) {
            "writable".to_owned()
        } else {
            "read-only".to_owned()
        });
    }
    if row.what == "Process data"
        && let Some(free) = vc_gateway::free_bytes(path)
    {
        let gb = free as f64 / 1e9;
        if free < min_free {
            parts.push(format!(
                "{gb:.1} GB free, below {:.1} GB",
                min_free as f64 / 1e9
            ));
        } else {
            parts.push(format!("{gb:.1} GB free"));
        }
    }
    parts.join("; ")
}

/// The run files under a runs folder, at any depth.
fn runs_in(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| e.path())
        .map(|p| {
            if p.is_dir() {
                runs_in(&p)
            } else {
                usize::from(p.extension().is_some_and(|x| x == "vcrun"))
            }
        })
        .sum()
}

/// The files directly in `dir`.
fn json_like_files(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries.flatten().filter(|e| e.path().is_file()).count()
    })
}

/// How many owners the station has a behavior file for, and which of
/// them differ from the tool folder's.
fn behaviors_state(dir: &Path, tool: &[(String, String)]) -> String {
    let mut saved: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json") && p.is_file())
                .filter_map(|p| p.file_stem()?.to_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    saved.sort();
    let mut text = if tool.is_empty() {
        match saved.len() {
            1 => "1 owner".to_owned(),
            n => format!("{n} owners"),
        }
    } else {
        let of_tool = saved
            .iter()
            .filter(|o| tool.iter().any(|(t, _)| t == *o))
            .count();
        format!("{of_tool} of {} owners", tool.len())
    };
    let differ: Vec<&str> = saved
        .iter()
        .filter(|owner| {
            tool.iter().any(|(t, text)| {
                t == *owner
                    && std::fs::read_to_string(dir.join(format!("{owner}.json")))
                        .is_ok_and(|s| s != *text)
            })
        })
        .map(String::as_str)
        .collect();
    if !differ.is_empty() {
        text.push_str(&format!(
            "; differs from the tool folder's: {}",
            differ.join(", ")
        ));
    }
    text
}

/// Whether this process can write at `path`, or where it would be made:
/// its nearest existing parent.
pub fn writable(path: &Path) -> bool {
    let mut at = Some(path);
    while let Some(p) = at {
        if p.exists() {
            return can_write(p);
        }
        at = p.parent();
    }
    false
}

#[cfg(unix)]
fn can_write(path: &Path) -> bool {
    rustix::fs::access(path, rustix::fs::Access::WRITE_OK).is_ok()
}

#[cfg(not(unix))]
fn can_write(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| !m.permissions().readonly())
}

/// The table as text, for `--where`: the header, then one line per row
/// with its state. Paths are printed whole.
pub fn table(header: &Header, rows: &[Row], states: &[String]) -> String {
    let mut out = String::new();
    match &header.tool {
        Some((title, name, from)) => out.push_str(&format!("Tool     {title}   {name}   {from}\n")),
        None => out.push_str("Tool     none: from flags alone\n"),
    }
    out.push_str(&format!(
        "Version  {}   {}\n\n",
        header.version, header.backend
    ));
    let what = rows.iter().map(|r| r.what.len()).max().unwrap_or(4).max(4);
    let from = rows.iter().map(|r| r.from.len()).max().unwrap_or(4).max(4);
    out.push_str(&format!(
        "{:what$}  {:from$}  {}\n",
        "What", "From", "Where / State"
    ));
    for (row, state) in rows.iter().zip(states) {
        out.push_str(&format!(
            "{:what$}  {:from$}  {}\n",
            row.what, row.from, row.place
        ));
        if !state.is_empty() {
            out.push_str(&format!("{:what$}  {:from$}    {state}\n", "", ""));
        }
    }
    out
}

/// `--where`: print the Files table for `locations`, with the
/// application's `own` rows, and say whether it was asked for. It reads
/// files only: no bus is opened and no cyclic task started.
pub fn where_command(args: &crate::CommonArgs, locations: &Locations, own: &[Row]) -> bool {
    if !args.where_ {
        return false;
    }
    let rows = locations.rows(own);
    let states = states(locations, &rows, vc_gateway::DEFAULT_MIN_FREE_BYTES);
    print!("{}", table(&locations.header(args.backend), &rows, &states));
    true
}

/// The tool folder's behavior files as `(owner, text)`, for [`state`].
pub fn tool_behaviors(locations: &Locations) -> Vec<(String, String)> {
    locations
        .tool
        .as_ref()
        .and_then(|t| t.folder.json_files("behaviors").ok())
        .unwrap_or_default()
        .into_iter()
        .map(|(owner, file)| (owner, file.text))
        .collect()
}

/// The state of every row, in order.
pub fn states(locations: &Locations, rows: &[Row], min_free: u64) -> Vec<String> {
    let tool = tool_behaviors(locations);
    rows.iter().map(|r| state(r, &tool, min_free)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommonArgs, Homes, Start, choose_tool};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vc-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn resolve(base: &Path, list: &[&str]) -> Locations {
        let args = CommonArgs::parse(list.iter().map(|s| s.to_string()), &[], "usage").unwrap();
        let chosen = choose_tool(&args, true).unwrap();
        let start = Start {
            tool: chosen.as_ref(),
            ..Start::default()
        };
        let homes = Homes {
            config: Some(base.join("config")),
            data: Some(base.join("data")),
            target_access: false,
        };
        Locations::resolve(&args, &start, &homes).unwrap()
    }

    fn row<'a>(rows: &'a [Row], what: &str) -> &'a Row {
        rows.iter().find(|r| r.what == what).unwrap()
    }

    #[test]
    fn the_demo_s_rows() {
        let base = temp("demo");
        let l = resolve(&base, &[]);
        let rows = l.rows(&[]);
        let whats: Vec<&str> = rows.iter().map(|r| r.what.as_str()).collect();
        assert_eq!(
            whats,
            [
                "Tool file",
                "Bus file",
                "Device file",
                "Layout",
                "Behaviors",
                "Behaviors of the tool folder",
                "Recipes",
                "Run screen",
                "Settings",
                "Station file",
                "Process data",
                "Command log",
                "Users",
                "Access",
                "Catalogue",
            ]
        );
        let bus = row(&rows, "Bus file");
        assert_eq!(
            bus.place,
            Where::Text("tools/rie/bus.toml (built in)".into())
        );
        assert_eq!(bus.from, "tool folder");
        // Not saved yet: the tool folder's run screen, and where a save goes.
        let run = row(&rows, "Run screen");
        assert_eq!(
            run.place,
            Where::Text("tools/rie/run.json (built in)".into())
        );
        let to = base.join("config/tools/rie/run.json");
        assert_eq!(run.saves_to.as_deref(), Some(to.as_path()));
        let states = states(&l, &rows, 0);
        let at = |what: &str| &states[rows.iter().position(|r| r.what == what).unwrap()];
        assert_eq!(
            at("Run screen"),
            &format!("not saved; saves go to {}", to.display())
        );
        assert_eq!(at("Behaviors"), "missing; writable");
        assert_eq!(at("Settings"), "missing; writable");
        assert_eq!(at("Access"), "");
        assert_eq!(
            row(&rows, "Access").place,
            Where::Text("built-in levels".into())
        );
        assert!(
            at("Process data").contains("GB free"),
            "{}",
            at("Process data")
        );
        let header = l.header(Backend::Sim);
        assert_eq!(
            header.tool,
            Some((
                "RIE (demo)".to_owned(),
                "rie".to_owned(),
                "built in, default".to_owned()
            ))
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_row_from_a_flag_names_it() {
        let base = temp("flag");
        let r = base.join("r");
        let l = resolve(&base, &["--recipes", r.to_str().unwrap()]);
        let rows = l.rows(&[]);
        let recipes = row(&rows, "Recipes");
        assert_eq!(recipes.from, "--recipes");
        assert_eq!(recipes.path(), Some(r.as_path()));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_station_file_that_differs_from_the_tool_folder_s_is_marked() {
        let base = temp("differs");
        let l = resolve(&base, &[]);
        let dir = l.behaviors_dir().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        // The same tool.json, and a chamber.json changed.
        std::fs::write(dir.join("tool.json"), vc_config::DEMO_BEHAVIORS[0].1).unwrap();
        std::fs::write(dir.join("chamber.json"), "{}").unwrap();
        let rows = l.rows(&[]);
        let states = states(&l, &rows, 0);
        let behaviors = &states[rows.iter().position(|r| r.what == "Behaviors").unwrap()];
        assert_eq!(
            behaviors,
            "2 of 3 owners; differs from the tool folder's: chamber; writable"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_folder_says_so() {
        use std::os::unix::fs::PermissionsExt;
        let base = temp("read-only");
        let runs = base.join("runs");
        std::fs::create_dir_all(&runs).unwrap();
        std::fs::set_permissions(&runs, std::fs::Permissions::from_mode(0o555)).unwrap();
        let l = resolve(&base, &["--runs-dir", runs.to_str().unwrap()]);
        let rows = l.rows(&[]);
        let states = states(&l, &rows, 0);
        let at = &states[rows.iter().position(|r| r.what == "Process data").unwrap()];
        // Root can write anywhere; the test means something only for others.
        if !writable(&runs) {
            assert!(at.contains("read-only"), "{at}");
        }
        assert_eq!(row(&rows, "Process data").from, "--runs-dir");
        std::fs::set_permissions(&runs, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn process_data_counts_its_runs_in_their_folders() {
        let base = temp("runs");
        let month = base.join("data/tools/rie/runs/chamber/2026/12");
        std::fs::create_dir_all(&month).unwrap();
        for f in ["a.vcrun", "b.vcrun", "index.jsonl"] {
            std::fs::write(month.join(f), "").unwrap();
        }
        let l = resolve(&base, &[]);
        let rows = l.rows(&[]);
        let states = super::states(&l, &rows, 0);
        let at = &states[rows.iter().position(|r| r.what == "Process data").unwrap()];
        assert!(at.starts_with("2 runs; writable"), "{at}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn files_left_from_0_13_are_rows() {
        let base = temp("left");
        std::fs::create_dir_all(base.join("config/behaviors")).unwrap();
        let l = resolve(&base, &[]);
        let rows = l.rows(&[]);
        let left = row(&rows, "Behaviors (0.13)");
        assert_eq!(left.from, "0.13");
        let states = states(&l, &rows, 0);
        let at = states.last().unwrap();
        assert!(at.starts_with("not read; this tool's is"), "{at}");
        // Still a row once the tool has its own, saying so.
        std::fs::create_dir_all(base.join("config/tools/rie/behaviors")).unwrap();
        let l = resolve(&base, &[]);
        let rows = l.rows(&[]);
        assert_eq!(row(&rows, "Behaviors (0.13)").from, "0.13");
        let own = super::states(&l, &rows, 0);
        let at = own.last().unwrap();
        assert!(at.starts_with("not read; this tool has its own,"), "{at}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_table_prints_every_row_whole() {
        let base = temp("table");
        let l = resolve(&base, &[]);
        let rows = l.rows(&[Row::own(
            "This screen's own settings",
            Some(base.join("operator.json")),
            Kind::File,
            true,
        )]);
        let states = states(&l, &rows, 0);
        let text = table(&l.header(Backend::Sim), &rows, &states);
        assert!(text.starts_with("Tool     RIE (demo)   rie"), "{text}");
        for r in &rows {
            assert!(text.contains(&r.place.to_string()), "{}", r.what);
            assert!(text.contains(&r.what), "{}", r.what);
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
