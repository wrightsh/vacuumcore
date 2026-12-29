//! `cargo xtask device-docs`: the device documents (Goal 16). It builds
//! `docs/devices/<kind>.md`, a sheet for each tool folder, and their index,
//! checks that each is what would be built, and records the user's approval
//! of a kind's assumptions.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use vc_api::DeviceKind;
use vc_config::{
    BehaviorSource, Catalogue, ResolvedBehaviors, ResolvedBus, ResolvedDevices, TOOL_FILE, ToolDef,
    parse_tool, resolve, resolve_behaviors, resolve_devices, valid_tool_name,
};
use vc_devdoc::{
    Authored, Facts, Goal, References, Runs, Scenario, Tool, approve, authored_path,
    changed_sections, document, index, parse_authored, parse_scenarios, scenarios_path, sheet_path,
    tool_sheet,
};

const USAGE: &str = "\
usage: cargo xtask device-docs [--check] [--kind <kind> | --tool <name or folder>]
       cargo xtask device-docs --tool <name or folder> --out <file>
       cargo xtask device-docs --approve <kind>";

const INDEX: &str = "docs/devices/README.md";
const SHEETS: &str = "docs/tools";

pub fn device_docs(args: &[String]) -> Result<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let ["--approve", word] = args[..] {
        let kind = kind_of(word)?;
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        return approve_kind(&Repo::open(root())?, kind, &today);
    }
    let options = Options::parse(&args)?;
    let repo = Repo::open(root())?;
    if let (Some(tool), Some(out)) = (&options.tool, &options.out) {
        let text = LoadedTool::find(&repo, tool)?.sheet()?;
        fs::write(out, text).with_context(|| format!("writing {out}"))?;
        println!("{out}: written");
        return Ok(());
    }
    let (kinds, tools, index) = match (options.kind, &options.tool) {
        (Some(kind), _) => (vec![kind], Vec::new(), false),
        (None, Some(tool)) => {
            let tool = LoadedTool::find(&repo, tool)?;
            if tool.folder.is_none() {
                bail!("the tool is not in the repository: say where its sheet goes with --out");
            }
            (Vec::new(), vec![tool], false)
        }
        (None, None) => (DeviceKind::ALL.to_vec(), repo_tools(&repo)?, true),
    };
    if options.check {
        let mut problems: Vec<String> = kinds.iter().flat_map(|k| check_kind(&repo, *k)).collect();
        problems.extend(tools.iter().filter_map(|t| check_sheet(&repo, t)));
        if index {
            problems.extend(check_index(&repo, &tools));
        }
        if !problems.is_empty() {
            bail!("device documents:\n  {}", problems.join("\n  "));
        }
        println!("device documents: nothing to change");
        return Ok(());
    }
    let mut failed = Vec::new();
    for kind in kinds {
        match build(&repo, kind) {
            Ok(built) => {
                write_built(&repo, &document_path(kind), &built.text)?;
                for problem in built.problems {
                    println!("  to do: {problem}");
                }
            }
            Err(e) => failed.push(format!("{e:#}")),
        }
    }
    for tool in &tools {
        write_built(&repo, &sheet_path(&tool.def.name), &tool.sheet()?)?;
    }
    if index {
        match build_index(&repo, &tools) {
            Ok(text) => write_built(&repo, INDEX, &text)?,
            Err(e) => failed.push(format!("{INDEX}: {e:#}")),
        }
        for path in left_over(&repo, &tools) {
            println!("  to do: {path}");
        }
    }
    if !failed.is_empty() {
        bail!("not built:\n  {}", failed.join("\n  "));
    }
    Ok(())
}

#[derive(Default)]
struct Options {
    check: bool,
    kind: Option<DeviceKind>,
    tool: Option<String>,
    out: Option<String>,
}

impl Options {
    fn parse(args: &[&str]) -> Result<Self> {
        let mut o = Options::default();
        let mut args = args.iter().copied();
        while let Some(arg) = args.next() {
            match (arg, args.len()) {
                ("--check", _) => o.check = true,
                ("--kind", 1..) => o.kind = Some(kind_of(args.next().unwrap_or_default())?),
                ("--tool", 1..) => o.tool = args.next().map(str::to_owned),
                ("--out", 1..) => o.out = args.next().map(str::to_owned),
                _ => bail!("{USAGE}"),
            }
        }
        let two = o.kind.is_some() && o.tool.is_some();
        if two || o.out.is_some() && (o.tool.is_none() || o.check) {
            bail!("{USAGE}");
        }
        Ok(o)
    }
}

fn kind_of(word: &str) -> Result<DeviceKind> {
    DeviceKind::from_word(word).ok_or_else(|| {
        let words: Vec<&str> = DeviceKind::ALL.iter().map(|k| k.word()).collect();
        anyhow!(
            "there is no device kind `{word}`; there are {}",
            words.join(", ")
        )
    })
}

/// The repository, wherever the command is run.
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The repository's files, and those every kind's sources are looked up in.
pub struct Repo {
    pub root: PathBuf,
    decisions: String,
    goals: Vec<Goal>,
}

impl Repo {
    pub fn open(root: PathBuf) -> Result<Self> {
        let mut goals = Vec::new();
        for entry in fs::read_dir(root.join("docs/goals")).context("reading docs/goals")? {
            let path = entry?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.ends_with(".md") {
                let text = fs::read_to_string(&path).with_context(|| format!("reading {name}"))?;
                goals.push(Goal::new(name.into_owned(), &text));
            }
        }
        // A folder is listed in any order.
        goals.sort_by(|a, b| a.file.cmp(&b.file));
        let mut repo = Repo {
            root,
            decisions: String::new(),
            goals,
        };
        repo.decisions = repo.read("docs/decisions.md")?;
        Ok(repo)
    }

    pub fn read(&self, path: &str) -> Result<String> {
        fs::read_to_string(self.root.join(path)).with_context(|| format!("reading {path}"))
    }

    pub fn write(&self, path: &str, text: &str) -> Result<()> {
        fs::write(self.root.join(path), text).with_context(|| format!("writing {path}"))
    }

    /// `then` with what a kind's authored file is checked against.
    fn with_references<T>(
        &self,
        scenarios: &[Scenario],
        then: impl FnOnce(&References<'_>) -> T,
    ) -> T {
        let names: Vec<&str> = scenarios.iter().map(|s| s.name.as_str()).collect();
        then(&References {
            decisions: &self.decisions,
            goals: &self.goals,
            scenarios: &names,
            file: &|file| fs::read_to_string(self.root.join(file)).ok(),
        })
    }

    /// What is wrong with `source`, by the rules of a device document's: for
    /// whatever else names one (Goal 23).
    pub fn source_problem(&self, source: &str) -> Option<String> {
        let problem = |refs: &References<'_>| vc_devdoc::source_problem(source, refs);
        self.with_references(&[], problem)
    }

    fn authored(&self, kind: DeviceKind) -> Result<(String, Authored)> {
        let path = authored_path(kind);
        let text = self.kind_file(kind, &path)?;
        let authored = parse_authored(&text).map_err(|e| anyhow!("{path}: {e}"))?;
        Ok((text, authored))
    }

    fn scenarios(&self, kind: DeviceKind) -> Result<Vec<Scenario>> {
        let path = scenarios_path(kind);
        let text = self.kind_file(kind, &path)?;
        parse_scenarios(kind, &text).map_err(|e| anyhow!("{path}: {e}"))
    }

    fn kind_file(&self, kind: DeviceKind, path: &str) -> Result<String> {
        if !self.root.join(path).is_file() {
            bail!("{}: there is no {path}", kind.word());
        }
        self.read(path)
    }
}

fn document_path(kind: DeviceKind) -> String {
    format!("docs/devices/{}.md", kind.word())
}

/// A kind's document, and what is still wrong with what it is built from.
struct Built {
    text: String,
    problems: Vec<String>,
}

/// An error is what leaves no document to build.
fn build(repo: &Repo, kind: DeviceKind) -> Result<Built> {
    let (_, authored) = repo.authored(kind)?;
    let scenarios = repo.scenarios(kind)?;
    let facts = Facts::of(kind);
    let runs = Runs::of(kind, &scenarios).map_err(|e| anyhow!("{}: {e}", scenarios_path(kind)))?;
    Ok(repo.with_references(&scenarios, |refs| {
        let mut problems = authored.problems(&facts, refs);
        problems.extend(runs.uncovered());
        problems.extend(authored.not_approved(kind));
        Built {
            text: document(&facts, &runs, &authored, refs),
            problems,
        }
    }))
}

pub fn write_built(repo: &Repo, path: &str, text: &str) -> Result<()> {
    if repo.read(path).is_ok_and(|old| old == text) {
        println!("{path}: unchanged");
        return Ok(());
    }
    if let Some(folder) = repo.root.join(path).parent() {
        fs::create_dir_all(folder).with_context(|| format!("making the folder of {path}"))?;
    }
    repo.write(path, text)?;
    println!("{path}: written");
    Ok(())
}

/// Everything wrong with a kind's document and what it is built from.
fn check_kind(repo: &Repo, kind: DeviceKind) -> Vec<String> {
    let mut built = match build(repo, kind) {
        Ok(built) => built,
        Err(e) => return vec![format!("{e:#}")],
    };
    let path = document_path(kind);
    built.problems.extend(stale(
        repo,
        &path,
        &built.text,
        &format!(
            "{}, {}, or the code",
            authored_path(kind),
            scenarios_path(kind)
        ),
    ));
    built.problems
}

/// What is wrong with the built file at `path`, if it is not `text`.
fn stale(repo: &Repo, path: &str, text: &str, edit: &str) -> Option<String> {
    let Ok(old) = repo.read(path) else {
        return Some(format!("there is no {path}: run cargo xtask device-docs"));
    };
    if old == text {
        return None;
    }
    let changed = changed_sections(&old, text);
    let place = if changed.is_empty() {
        "its line ends or spacing".to_owned()
    } else {
        changed.join(", ")
    };
    Some(format!(
        "{path} is not what would be built (differs in: {place}): run cargo xtask device-docs. \
         To change what it says, edit {edit}"
    ))
}

/// A tool folder with its files loaded, as the applications load them.
struct LoadedTool {
    /// The folder in the repository, `tools/rie`; `None` for one elsewhere.
    folder: Option<String>,
    def: ToolDef,
    bus: ResolvedBus,
    devices: ResolvedDevices,
    device_text: String,
    behaviors: ResolvedBehaviors,
}

impl LoadedTool {
    /// A tool of the repository by its name, or a tool folder anywhere.
    fn find(repo: &Repo, arg: &str) -> Result<Self> {
        if valid_tool_name(arg) {
            for folder in tool_folders(repo)? {
                let tool = Self::open(&repo.root.join(&folder), Some(folder))?;
                if tool.def.name == arg {
                    return Ok(tool);
                }
            }
        }
        let dir = Path::new(arg);
        if !dir.join(TOOL_FILE).is_file() {
            bail!(
                "no tool of the repository is named `{arg}`, and no folder `{arg}` has a {TOOL_FILE}"
            );
        }
        let inside = |dir: &Path| -> Option<String> {
            let root = repo.root.canonicalize().ok()?;
            let dir = dir.canonicalize().ok()?;
            let folder = dir.strip_prefix(root).ok()?.to_str()?.replace('\\', "/");
            folder.starts_with("tools/").then_some(folder)
        };
        Self::open(dir, inside(dir))
    }

    fn open(dir: &Path, folder: Option<String>) -> Result<Self> {
        let place = folder.clone().unwrap_or_else(|| dir.display().to_string());
        let read = |rel: &str| {
            fs::read_to_string(dir.join(rel)).with_context(|| format!("reading {place}/{rel}"))
        };
        let def = parse_tool(&format!("{place}/{TOOL_FILE}"), &read(TOOL_FILE)?)?;
        let mut catalogue = Catalogue::builtin()?;
        for rel in &def.catalog {
            catalogue.add_dir(&dir.join(rel))?;
        }
        let bus = resolve(
            &format!("{place}: {}", def.bus),
            &read(&def.bus)?,
            &catalogue,
        )?;
        let device_text = read(&def.devices)?;
        let devices = resolve_devices(&format!("{place}: {}", def.devices), &device_text, &bus)?;
        let mut files = Vec::new();
        if dir.join("behaviors").is_dir() {
            for entry in fs::read_dir(dir.join("behaviors"))? {
                let name = entry?.file_name().to_string_lossy().into_owned();
                if let Some(owner) = name.strip_suffix(".json") {
                    // As the applications do: a file for no system of this
                    // tool is left out.
                    if owner == "tool" || devices.systems.iter().any(|s| s.name == owner) {
                        let rel = format!("behaviors/{name}");
                        files.push((owner.to_owned(), format!("{place}/{rel}"), read(&rel)?));
                    }
                }
            }
        }
        // A folder is listed in any order.
        files.sort();
        let sources: Vec<BehaviorSource<'_>> = files
            .iter()
            .map(|(owner, file, text)| BehaviorSource { owner, file, text })
            .collect();
        let behaviors = resolve_behaviors(&sources, &devices, &bus)?;
        Ok(LoadedTool {
            folder,
            def,
            bus,
            devices,
            device_text,
            behaviors,
        })
    }

    fn sheet(&self) -> Result<String> {
        tool_sheet(&Tool {
            def: &self.def,
            folder: self.folder.as_deref(),
            bus: &self.bus,
            devices: &self.devices,
            device_text: &self.device_text,
            behaviors: &self.behaviors,
        })
        .map_err(|e| anyhow!("{}: {e}", self.def.name))
    }
}

/// Every folder under `tools/` with a `tool.toml`, as `tools/bench/mfc`,
/// in the order of their paths.
fn tool_folders(repo: &Repo) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut folders = vec!["tools".to_owned()];
    while let Some(folder) = folders.pop() {
        let dir = repo.root.join(&folder);
        if dir.join(TOOL_FILE).is_file() {
            out.push(folder.clone());
        }
        for entry in fs::read_dir(&dir).with_context(|| format!("reading {folder}"))? {
            let entry = entry?;
            if entry.path().is_dir() {
                folders.push(format!("{folder}/{}", entry.file_name().to_string_lossy()));
            }
        }
    }
    out.sort();
    Ok(out)
}

fn repo_tools(repo: &Repo) -> Result<Vec<LoadedTool>> {
    let mut out: Vec<LoadedTool> = Vec::new();
    for folder in tool_folders(repo)? {
        let tool = LoadedTool::open(&repo.root.join(&folder), Some(folder.clone()))?;
        if let Some(other) = out.iter().find(|t| t.def.name == tool.def.name) {
            bail!(
                "{folder} and {} are both named `{}`: a tool's sheet is named after it",
                other.folder.as_deref().unwrap_or_default(),
                tool.def.name
            );
        }
        out.push(tool);
    }
    Ok(out)
}

fn check_sheet(repo: &Repo, tool: &LoadedTool) -> Option<String> {
    let files = tool.folder.as_deref().unwrap_or_default();
    match tool.sheet() {
        Ok(text) => stale(
            repo,
            &sheet_path(&tool.def.name),
            &text,
            &format!("the files of {files}"),
        ),
        Err(e) => Some(format!("{e:#}")),
    }
}

fn build_index(repo: &Repo, tools: &[LoadedTool]) -> Result<String> {
    let authored = DeviceKind::ALL
        .iter()
        .map(|kind| Ok((*kind, repo.authored(*kind)?.1)))
        .collect::<Result<Vec<_>>>()?;
    let kinds: Vec<(DeviceKind, &str)> = authored
        .iter()
        .map(|(kind, a)| (*kind, a.summary.as_str()))
        .collect();
    let tools: Vec<_> = tools
        .iter()
        .map(|t| {
            (
                t.def.name.clone(),
                t.def.title.clone(),
                t.folder.clone().unwrap_or_default(),
                t.devices.devices.len(),
            )
        })
        .collect();
    Ok(index(&kinds, &tools))
}

fn check_index(repo: &Repo, tools: &[LoadedTool]) -> Vec<String> {
    let mut out = left_over(repo, tools);
    match build_index(repo, tools) {
        Ok(text) => out.extend(stale(repo, INDEX, &text, "a kind's summary or a tool.toml")),
        Err(e) => out.push(format!("{INDEX}: {e:#}")),
    }
    out
}

/// The sheets of tools that are gone.
fn left_over(repo: &Repo, tools: &[LoadedTool]) -> Vec<String> {
    let Ok(entries) = fs::read_dir(repo.root.join(SHEETS)) else {
        return Vec::new();
    };
    let mut out: Vec<String> = entries
        .filter_map(|e| {
            Some(format!(
                "{SHEETS}/{}",
                e.ok()?.file_name().to_string_lossy()
            ))
        })
        .filter(|path| !tools.iter().any(|t| sheet_path(&t.def.name) == *path))
        .map(|path| format!("{path} is the sheet of no tool folder in tools/: delete it"))
        .collect();
    out.sort();
    out
}

/// Print the assumptions of `kind`, record them as approved, and build its
/// document, whose header says so. A file with anything else wrong is
/// refused, so what is approved is whole.
fn approve_kind(repo: &Repo, kind: DeviceKind, today: &str) -> Result<()> {
    let path = authored_path(kind);
    let (text, authored) = repo.authored(kind)?;
    let scenarios = repo.scenarios(kind)?;
    let problems =
        repo.with_references(&scenarios, |refs| authored.problems(&Facts::of(kind), refs));
    if !problems.is_empty() {
        bail!("not approved:\n  {}", problems.join("\n  "));
    }
    if authored.not_approved(kind).is_none() {
        println!("{path}: already approved, and unchanged since");
    } else {
        for a in &authored.assumption {
            println!("{} ({}): {}", a.id, a.about.word(), a.text);
            match &a.not_checked {
                Some(why) => println!("  not checked: {why}"),
                None => println!("  checked by {}", a.checked_by.join("; ")),
            }
        }
        let approved = approve(kind, &text, today).map_err(|e| anyhow!("{path}: {e}"))?;
        repo.write(&path, &approved)?;
        println!("{path}: these assumptions are approved, {today}");
    }
    write_built(repo, &document_path(kind), &build(repo, kind)?.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What an approval reads, copied to a folder of its own, so that no
    /// test approves the repository's file.
    fn copy(name: &str) -> PathBuf {
        let name = format!("vc-device-docs-{}-{name}", std::process::id());
        let to = std::env::temp_dir().join(name);
        for dir in [
            "docs",
            "docs/goals",
            "docs/devices",
            "crates/vc-device/src",
            "crates/vc-config/src",
            "crates/vc-rt/tests",
        ] {
            fs::create_dir_all(to.join(dir)).unwrap();
            for entry in fs::read_dir(super::root().join(dir)).unwrap() {
                let from = entry.unwrap().path();
                if from.is_file() {
                    fs::copy(&from, to.join(dir).join(from.file_name().unwrap())).unwrap();
                }
            }
        }
        to
    }

    /// Everything under `from`, to `to`.
    fn copy_all(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let path = entry.unwrap().path();
            let to = to.join(path.file_name().unwrap());
            if path.is_dir() {
                copy_all(&path, &to);
            } else {
                fs::copy(&path, to).unwrap();
            }
        }
    }

    fn check_tools(repo: &Repo) -> Vec<String> {
        let tools = repo_tools(repo).unwrap();
        let mut out: Vec<String> = tools.iter().filter_map(|t| check_sheet(repo, t)).collect();
        out.extend(check_index(repo, &tools));
        out
    }

    /// What `--check` does for the sheets and the index.
    #[test]
    fn the_sheets_and_the_index_in_the_repository_are_what_is_built() {
        let repo = Repo::open(super::root()).unwrap();
        assert_eq!(check_tools(&repo), Vec::<String>::new());
        let root = super::root().canonicalize().unwrap();
        for tool in repo_tools(&repo).unwrap() {
            let text = tool.sheet().unwrap();
            assert_eq!(text, tool.sheet().unwrap());
            assert!(!text.contains(&*root.to_string_lossy()));
        }
    }

    #[test]
    fn a_changed_tool_a_missing_sheet_and_one_left_over_are_named() {
        let root = copy("tools");
        copy_all(&super::root().join("tools"), &root.join("tools"));
        copy_all(&super::root().join(SHEETS), &root.join(SHEETS));
        let repo = Repo::open(root.clone()).unwrap();
        assert_eq!(check_tools(&repo), Vec::<String>::new());

        let file = "tools/rie/devices.toml";
        let good = repo.read(file).unwrap();
        let changed = good.replacen("open_timeout_ms = 2000", "open_timeout_ms = 2500", 1);
        repo.write(file, &changed).unwrap();
        let found = check_tools(&repo);
        assert_eq!(found.len(), 1, "{found:?}");
        for says in [
            "docs/tools/rie.md",
            "`chamber.v_rough`",
            "the files of tools/rie",
        ] {
            assert!(found[0].contains(says), "{found:?}");
        }
        repo.write(file, &good).unwrap();

        let old = root.join("docs/tools/bench-mfc.md");
        fs::rename(&old, root.join("docs/tools/gone.md")).unwrap();
        let found = check_tools(&repo);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].contains("there is no docs/tools/bench-mfc.md"));
        assert!(found[1].contains("docs/tools/gone.md is the sheet of no tool folder"));

        // Two folders with one name would write one sheet.
        copy_all(&root.join("tools/rie"), &root.join("tools/rie-2"));
        let why = repo_tools(&repo).err().unwrap().to_string();
        assert!(why.contains("both named `rie`"), "{why}");
        fs::remove_dir_all(&root).unwrap();
    }

    /// A folder outside the repository: its sheet where `--out` says, and
    /// nothing written into the folder.
    #[test]
    fn a_tool_from_elsewhere_writes_its_sheet_and_nothing_else() {
        let root = copy("elsewhere");
        let folder = root.join("my-tool");
        copy_all(&super::root().join("tools/rie"), &folder);
        let names = |dir: &Path| {
            let mut all: Vec<_> = fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            all.sort();
            all
        };
        let before = names(&folder);
        let out = root.join("sheet.md");
        let run = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            device_docs(&args)
        };
        let folder_arg = folder.to_string_lossy();
        run(&["--tool", &folder_arg, "--out", &out.to_string_lossy()]).unwrap();
        let text = fs::read_to_string(&out).unwrap();
        assert!(text.contains("### `chamber.v_rough`"));
        assert!(!text.contains(&*root.to_string_lossy()));
        assert_eq!(names(&folder), before);
        let why = run(&["--tool", &folder_arg]).unwrap_err().to_string();
        assert!(why.contains("--out"), "{why}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_approval_is_written_once_and_never_over_a_problem() {
        let root = copy("approve");
        let kind = DeviceKind::Mfc;
        let repo = Repo::open(root.clone()).unwrap();
        let file = root.join(authored_path(kind));
        let approved = |text: &str| parse_authored(text).unwrap().not_approved(kind).is_none();
        // Changed, so that it is not approved whatever the repository's is.
        let text = fs::read_to_string(&file).unwrap();
        let text = text.replacen("The MFC holds the flow", "An MFC holds the flow", 1);
        assert!(!approved(&text));

        let broken = text.replacen("\"D43\"", "\"D999\"", 1);
        fs::write(&file, &broken).unwrap();
        let why = approve_kind(&repo, kind, "2026-01-02")
            .unwrap_err()
            .to_string();
        assert!(
            why.contains("not approved") && why.contains("D999"),
            "{why}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), broken);

        fs::write(&file, &text).unwrap();
        approve_kind(&repo, kind, "2026-01-02").unwrap();
        let first = fs::read_to_string(&file).unwrap();
        assert!(approved(&first) && first.contains("approved = \"2026-01-02\""));
        // Again on another day: nothing changed, so the date stays.
        approve_kind(&repo, kind, "2026-03-04").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), first);
        // The document says it, and is built with it.
        assert_eq!(check_kind(&repo, kind), Vec::<String>::new());
        let built = fs::read_to_string(root.join(document_path(kind))).unwrap();
        assert!(built.contains("approved 2026-01-02"));
        fs::remove_dir_all(&root).unwrap();
    }

    /// The template's order, the same for every kind.
    const SECTIONS: [&str; 15] = [
        "What it is",
        "Not a safety function",
        "Signals",
        "Device-file keys",
        "States",
        "Commands",
        "Faults",
        "Readings",
        "Interlocks and trips",
        "In behaviors and recipes",
        "Scenarios",
        "Assumptions",
        "What it does not do",
        "For the tool builder",
        "Where it was decided",
    ];

    /// What `--check` does, for each kind that has an authored file.
    #[test]
    fn the_documents_in_the_repository_are_what_is_built() {
        let repo = Repo::open(super::root()).unwrap();
        let mut any = false;
        for kind in DeviceKind::ALL.iter().copied() {
            if repo.root.join(authored_path(kind)).is_file() {
                any = true;
                assert_eq!(check_kind(&repo, kind), Vec::<String>::new());
                let twice = [build(&repo, kind).unwrap(), build(&repo, kind).unwrap()];
                assert_eq!(twice[0].text, twice[1].text);
                let heads = twice[0].text.lines().filter_map(|l| l.strip_prefix("## "));
                assert_eq!(heads.collect::<Vec<_>>(), SECTIONS, "{kind:?}");
                let root = super::root().canonicalize().unwrap();
                assert!(!twice[0].text.contains(&*root.to_string_lossy()));
            }
        }
        assert!(any);
    }

    #[test]
    fn a_change_is_named_with_the_place_and_what_to_edit() {
        let root = copy("check");
        let repo = Repo::open(root.clone()).unwrap();
        let kind = DeviceKind::Mfc;
        let one = |says: &[&str]| {
            let found = check_kind(&repo, kind);
            assert_eq!(found.len(), 1, "{found:?}");
            for say in says {
                assert!(found[0].contains(say), "{say}: {found:?}");
            }
        };
        let swap = |path: &str, from: &str, to: &str| {
            let text = repo.read(path).unwrap();
            assert!(text.contains(from), "{from}");
            repo.write(path, &text.replacen(from, to, 1)).unwrap();
            text
        };
        // Edited by hand.
        let path = document_path(kind);
        let good = swap(&path, "| `idle` | yes |", "| `idle` | no |");
        one(&["differs in: States)", "edit docs/devices/mfc.toml"]);
        repo.write(&path, &good).unwrap();
        // A scenario whose timeline is another.
        let path = scenarios_path(kind);
        let good = swap(&path, "{ until_ms = 4500 }", "{ until_ms = 4600 }");
        one(&["differs in: `deviation`)"]);
        repo.write(&path, &good).unwrap();
        // No document.
        fs::remove_file(root.join(document_path(kind))).unwrap();
        one(&["there is no docs/devices/mfc.md"]);
        // A kind with nothing yet.
        fs::remove_file(root.join(authored_path(kind))).unwrap();
        one(&["mfc: there is no docs/devices/mfc.toml"]);
        fs::remove_dir_all(&root).unwrap();
    }

    /// The two files the document-device skill starts a kind with: enough
    /// to build a document, and to be told everything that is missing.
    #[test]
    fn a_kind_starts_with_two_short_files() {
        let root = copy("start");
        let repo = Repo::open(root.clone()).unwrap();
        let kind = DeviceKind::Mfc;
        let authored = "format = 1\nsummary = \"to do\"\nmodels = []\n";
        repo.write(&authored_path(kind), authored).unwrap();
        repo.write(&scenarios_path(kind), "[device]\n").unwrap();
        let built = build(&repo, kind).unwrap();
        assert!(built.text.contains("**not approved**"));
        for says in [
            "mfc: state `idle` has no entry in docs/devices/mfc.toml",
            "mfc: no scenario reaches `controlling`",
            "mfc: docs/devices/mfc.toml has no assumption",
            "not approved until the user runs",
        ] {
            assert!(built.problems.iter().any(|p| p.contains(says)), "{says}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_unknown_kind_or_option_is_refused() {
        let run = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            device_docs(&args).unwrap_err().to_string()
        };
        assert!(run(&["--approve", "pump"]).contains("no device kind `pump`"));
        assert!(run(&["--kind"]).starts_with("usage:"));
        assert!(run(&["--chekc"]).starts_with("usage:"));
        assert!(run(&["--out", "x.md"]).starts_with("usage:"));
        assert!(run(&["--kind", "mfc", "--tool", "rie"]).starts_with("usage:"));
        assert!(run(&["--tool", "no-such-tool"]).contains("no tool of the repository is named"));
    }
}
