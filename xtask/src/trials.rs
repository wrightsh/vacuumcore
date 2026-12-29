//! `cargo xtask trials` (Goal 23): every trial of the built-in tools, their
//! documents in `docs/trials/`, the check against what the user approved, and
//! the approval itself.

use std::fmt::Write as _;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use vc_config::{
    BUILT_IN_TOOLS, BehaviorSource, CheckedRecipe, TRIALS_FILE, TrialsDef, check_recipe,
    parse_recipe, parse_trials, problems_text, resolve_behaviors,
};
use vc_host::{
    CommonArgs, Homes, Location, Locations, Place, Start, ToolFile, choose_tool, load_tool,
};
use vc_trials::{
    Approved, Bench, Class, Judge, Names, Plan, Results, Standing, cell_text, digest, document,
    reference_text,
};

use crate::device_docs::{Repo, root, write_built};

const USAGE: &str = "\
usage: cargo xtask trials [--check] [--tool <name>]
       cargo xtask trials [--check] --tool <name or folder> --out <folder>
       cargo xtask trials --tool <name or folder> --check --behavior <system>.<behavior>
       cargo xtask trials --tool <name or folder> --cell '<id>'
       cargo xtask trials --tool <name or folder> --list | --authored
       cargo xtask trials --approve <name>
       cargo xtask trials --approve <name or folder> --out <folder>
  --out <folder>   the document and the approved file of a tool that is not
                   built in; never inside its tool folder
  --as-started     with --check, --cell, --list, or --authored: the files an
                   application would start with on the simulator, station data
                   too, and --config, --devices, --catalog, --behaviors, and
                   --recipes as it takes them";

const DOCUMENTS: &str = "docs/trials";

/// The file flags of the applications, for `--as-started`.
const FILE_FLAGS: [&str; 5] = [
    "--config",
    "--devices",
    "--catalog",
    "--behaviors",
    "--recipes",
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum What<'a> {
    #[default]
    Build,
    Check,
    Approve,
    Cell(&'a str),
    List,
    Authored,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Asked<'a> {
    what: What<'a>,
    tool: Option<&'a str>,
    out: Option<&'a str>,
    behavior: Option<&'a str>,
    as_started: bool,
    /// [`FILE_FLAGS`] with their values, one after the other.
    files: Vec<&'a str>,
}

/// `None` for words that do not go together.
fn parse<'a>(args: &[&'a str]) -> Option<Asked<'a>> {
    let mut args = args.iter().copied();
    let mut asked = Asked::default();
    let mut what = None;
    while let Some(arg) = args.next() {
        let next = match arg {
            "--tool" if asked.tool.is_none() => {
                asked.tool = Some(args.next()?);
                continue;
            }
            "--out" if asked.out.is_none() => {
                asked.out = Some(args.next()?);
                continue;
            }
            "--behavior" if asked.behavior.is_none() => {
                asked.behavior = Some(args.next()?);
                continue;
            }
            "--as-started" => {
                asked.as_started = true;
                continue;
            }
            flag if FILE_FLAGS.contains(&flag) => {
                asked.files.extend([flag, args.next()?]);
                continue;
            }
            "--approve" if asked.tool.is_none() => {
                asked.tool = Some(args.next()?);
                What::Approve
            }
            "--check" => What::Check,
            "--cell" => What::Cell(args.next()?),
            "--list" => What::List,
            "--authored" => What::Authored,
            _ => return None,
        };
        if what.replace(next).is_some() {
            return None;
        }
    }
    asked.what = what.unwrap_or_default();
    let what = asked.what;
    let reads_only = matches!(what, What::Cell(_) | What::List | What::Authored);
    let one = reads_only || asked.out.is_some() || asked.behavior.is_some() || asked.as_started;
    let fits = (asked.tool.is_some() || !one)
        && (asked.out.is_none() || !reads_only)
        && (asked.behavior.is_none() || what == What::Check)
        // What is approved is a tool folder, and not what a machine has saved.
        && (!asked.as_started || reads_only || what == What::Check)
        && (asked.files.is_empty() || asked.as_started);
    fits.then_some(asked)
}

pub fn trials(args: &[String]) -> Result<()> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(asked) = parse(&words) else {
        bail!("{USAGE}");
    };
    let light = matches!(asked.what, What::List | What::Authored);
    if cfg!(debug_assertions) && !light {
        // The task runs some thousand times real time in release, and far
        // slower as `cargo xtask` is built.
        let mut run = vec!["run", "--quiet", "--release", "--locked", "-p", "xtask"];
        run.extend(["--", "trials"]);
        run.extend(&words);
        return crate::cargo(&run);
    }
    let repo = Repo::open(root())?;
    let one = || match asked.tool {
        Some(tool) => load(tool, &asked, &Homes::here()),
        None => bail!("{USAGE}"),
    };
    match asked.what {
        What::List => print!("{}", list(&one()?)),
        What::Authored => {
            let (text, problems) = authored(&repo, &one()?)?;
            print!("{text}");
            if !problems.is_empty() {
                bail!("wrong or missing:\n  {}", problems.join("\n  "));
            }
        }
        What::Cell(id) => {
            let loaded = one()?;
            let (def, plan) = planned(&repo, &loaded)?;
            println!("{}", heading(&loaded));
            let judge = Judge::new(&loaded.bench, def).map_err(|e| anyhow!(e))?;
            let text = judge.by_id(&plan, id, &loaded.words, threads());
            println!("{}", text.map_err(|e| anyhow!(e))?.trim_start());
        }
        What::Approve => {
            linux("--approve")?;
            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
            let loaded = one()?;
            let kept = kept(&loaded, asked.out)?;
            approve(&repo, &Ran::of(&repo, &loaded, kept)?, &today)?;
        }
        What::Build => {
            linux("building a document")?;
            for loaded in tools(&asked)? {
                let kept = kept(&loaded, asked.out)?;
                let ran = Ran::of(&repo, &loaded, kept)?;
                let standing = ran.standing(&approved(&repo, &ran.approved_path())?);
                write_built(&repo, &ran.document_path(), &ran.document(&standing))?;
                println!("{}", ran.counts());
            }
        }
        What::Check => {
            if let Some(behavior) = asked.behavior {
                let loaded = one()?;
                let kept = kept(&loaded, asked.out)?;
                return check_behavior(&repo, &loaded, kept, behavior);
            }
            let mut problems = match asked.tool {
                Some(_) => Vec::new(),
                None => left_over(&repo)?,
            };
            for loaded in tools(&asked)? {
                let kept = kept(&loaded, asked.out)?;
                match Ran::of(&repo, &loaded, kept) {
                    Ok(ran) => problems.extend(check(&repo, &ran)?),
                    Err(e) => problems.push(format!("{}: {e:#}", loaded.name)),
                }
            }
            if !problems.is_empty() {
                bail!("trials:\n  {}", problems.join("\n  "));
            }
            println!("trials: every class is as approved, and nothing to change");
        }
    }
    Ok(())
}

/// The bytes of a document are Linux's (row 27).
fn linux(what: &str) -> Result<()> {
    if !cfg!(target_os = "linux") {
        bail!("{what} is for Linux alone, whose numbers are the ones approved; --check works here");
    }
    Ok(())
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, NonZeroUsize::get)
}

fn document_path(tool: &str) -> String {
    format!("{DOCUMENTS}/{tool}.md")
}

fn approved_path(tool: &str) -> String {
    format!("{DOCUMENTS}/{tool}.approved")
}

fn approved(repo: &Repo, path: &str) -> Result<Option<Approved>> {
    if !repo.root.join(path).is_file() {
        return Ok(None);
    }
    let read = Approved::parse(path, &repo.read(path)?);
    read.map(Some).map_err(|e| anyhow!(e))
}

/// The tool asked for, or every built-in one that has trials. One that has
/// none is said.
fn tools(asked: &Asked<'_>) -> Result<Vec<Loaded>> {
    let homes = Homes::here();
    if let Some(tool) = asked.tool {
        return Ok(vec![load(tool, asked, &homes)?]);
    }
    let mut out = Vec::new();
    for tool in BUILT_IN_TOOLS {
        let loaded = load(&tool.def()?.name, asked, &homes)?;
        match loaded.def {
            Some(_) => out.push(loaded),
            None => println!(
                "{}: it has no {TRIALS_FILE}, so nothing is tried",
                loaded.name
            ),
        }
    }
    Ok(out)
}

/// The folder with a tool's document and its approved file: `--out`, or
/// [`DOCUMENTS`] for a built-in tool.
fn kept(loaded: &Loaded, out: Option<&str>) -> Result<Kept> {
    let Some(out) = out else {
        if loaded.folder.is_some() {
            bail!(
                "`{}` is no built-in tool, and only those have their trials in {DOCUMENTS}: name \
                 a folder for its document and its approved file with --out",
                loaded.arg
            );
        }
        return Ok(Kept {
            folder: DOCUMENTS.to_owned(),
            out: None,
        });
    };
    let folder = std::path::absolute(out).with_context(|| format!("--out {out}"))?;
    // It need not be there yet, so the part of it that is.
    let there = folder.ancestors().find_map(|p| p.canonicalize().ok());
    let tool = loaded.folder.as_ref().and_then(|p| p.canonicalize().ok());
    if let (Some(there), Some(tool)) = (there, tool) {
        if there.starts_with(&tool) {
            bail!("--out {out} is in the tool folder, into which nothing is written (D158)");
        }
    }
    let Some(folder) = folder.to_str() else {
        bail!("--out {out}: not a name that can be printed");
    };
    Ok(Kept {
        folder: folder.to_owned(),
        out: Some(quoted(out)),
    })
}

/// Where a tool's document and its approved file are.
struct Kept {
    /// In the repository, or a whole path.
    folder: String,
    /// `--out` as it was given.
    out: Option<String>,
}

/// `text` as one word of a command.
fn quoted(text: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+=:,@%".contains(c);
    match !text.is_empty() && text.chars().all(plain) {
        true => text.to_owned(),
        false => format!("'{}'", text.replace('\'', "'\\''")),
    }
}

/// Every trial of a tool, run.
struct Ran<'a> {
    loaded: &'a Loaded,
    kept: Kept,
    judge: Judge<'a>,
    plan: Plan,
    results: Results,
    digest: String,
}

impl<'a> Ran<'a> {
    /// An error is an authored line that is wrong or missing, or a behavior
    /// that does not succeed with no fault.
    fn of(repo: &Repo, loaded: &'a Loaded, kept: Kept) -> Result<Self> {
        println!("{}", heading(loaded));
        let (def, plan) = planned(repo, loaded)?;
        Self::run(loaded, kept, def, plan)
    }

    fn run(loaded: &'a Loaded, kept: Kept, def: &'a TrialsDef, plan: Plan) -> Result<Self> {
        let judge = Judge::new(&loaded.bench, def).map_err(|e| anyhow!(e))?;
        let started = std::time::Instant::now();
        let results = Results::of(&judge, &plan, threads(), |done, of| {
            if done % 5000 == 0 || done == of {
                let s = started.elapsed().as_secs();
                println!("{done} of {of} trials, {s} s");
            }
        });
        Ok(Self {
            loaded,
            kept,
            judge,
            plan,
            results: results.map_err(|e| anyhow!(e))?,
            digest: digest(&loaded.bench, def),
        })
    }

    fn standing(&self, approved: &Option<Approved>) -> Standing {
        match approved {
            None => Standing::Never,
            Some(approved) => approved.standing(&self.digest, &self.results),
        }
    }

    fn document_path(&self) -> String {
        format!("{}/{}.md", self.kept.folder, self.loaded.name)
    }

    fn approved_path(&self) -> String {
        format!("{}/{}.approved", self.kept.folder, self.loaded.name)
    }

    /// The tool as its document has it. A folder's place is not in the bytes,
    /// so that they are the same on another machine.
    fn word(&self) -> &str {
        match self.loaded.folder {
            Some(_) => "<folder>",
            None => &self.loaded.name,
        }
    }

    /// The words after `cargo xtask trials` that do `what` with this tool:
    /// `--approve rie`, or with a folder and its `--out`.
    fn command(&self, what: &str) -> String {
        let out = self.kept.out.iter().map(|out| format!(" --out {out}"));
        format!("{what} {}{}", self.loaded.arg, out.collect::<String>())
    }

    /// What the user does to approve what was run.
    fn to_approve(&self) -> String {
        let run = format!(
            "the user runs `cargo xtask trials {}`",
            self.command("--approve")
        );
        match self.loaded.as_started {
            true => format!("it is in the tool folder too and {run}"),
            false => run,
        }
    }

    fn document(&self, standing: &Standing) -> String {
        let files = match self.loaded.folder {
            Some(_) => "the tool folder".to_owned(),
            None => format!("tools/{}", self.loaded.name),
        };
        let names = Names {
            title: &self.loaded.title,
            tool: self.word(),
            files: &files,
        };
        document(&self.judge, &self.plan, &self.results, names, standing)
    }

    /// Its cells by class, in one line.
    fn counts(&self) -> String {
        let cells = || self.results.behaviors.iter().flat_map(|b| &b.cells);
        let counts = Class::ALL.into_iter().map(|class| {
            let of = cells().filter(|c| c.class() == class).count();
            format!("{of} {}", class.name())
        });
        let counts: Vec<String> = counts.collect();
        format!("{}: cells: {}", self.loaded.name, counts.join("; "))
    }
}

/// What is authored for `loaded`, and its plan, with nothing wrong.
fn planned<'a>(repo: &Repo, loaded: &'a Loaded) -> Result<(&'a TrialsDef, Plan)> {
    let (def, plan, problems) = plan_of(repo, loaded)?;
    if !problems.is_empty() {
        bail!("wrong or missing:\n    {}", problems.join("\n    "));
    }
    Ok((def, plan))
}

fn plan_of<'a>(repo: &Repo, loaded: &'a Loaded) -> Result<(&'a TrialsDef, Plan, Vec<String>)> {
    let Some(def) = &loaded.def else {
        bail!(
            "{} has no {TRIALS_FILE}: there is nothing to try",
            loaded.title
        );
    };
    let (plan, mut problems) = loaded.bench.plan(def, &loaded.recipes);
    for h in &def.hazards {
        let wrong = h.source.iter().filter_map(|s| repo.source_problem(s));
        problems.extend(wrong.map(|w| format!("hazard `{}`: {w}", h.id)));
    }
    Ok((def, plan, problems))
}

/// Everything that is not as the user approved it, or as it would be built.
fn check(repo: &Repo, ran: &Ran<'_>) -> Result<Vec<String>> {
    let tool = &ran.loaded.name;
    let approved = approved(repo, &ran.approved_path())?;
    let run = ran.to_approve();
    let mut out = Vec::new();
    match &approved {
        None => out.push(format!("{tool}: not approved until {run}")),
        Some(then) => {
            let day = &then.approved;
            let changes = then.changes(&ran.results);
            if !changes.is_empty() {
                out.push(format!(
                    "{tool}: not as approved on {day}. What was not meant is a finding; what was \
                     is approved when {run}:"
                ));
                out.extend(changes.iter().map(|c| format!("  {c}")));
            }
            if !then.is_of(&ran.digest) {
                out.push(format!(
                    "{tool}: a hazard, a definition, a rest, or what is tried has changed since \
                     it was approved on {day}: not approved until {run}"
                ));
            }
        }
    }
    if !cfg!(target_os = "linux") {
        println!("{tool}: the classes are compared here, and not the document's bytes");
        return Ok(out);
    }
    if ran.loaded.as_started {
        // The document is of the tool folder's files.
        return Ok(out);
    }
    let path = ran.document_path();
    let build = format!("run `cargo xtask trials {}`", ran.command("--tool"));
    let text = ran.document(&ran.standing(&approved));
    match repo.read(&path) {
        Err(_) => out.push(format!("there is no {path}: {build}")),
        Ok(old) if old != text => {
            let changed = vc_devdoc::changed_sections(&old, &text);
            let place = match changed.len() {
                0 => "its line ends or spacing".to_owned(),
                n @ 1..=FEW => changed[..n].join(", "),
                n => format!("{}, and {} more", changed[..FEW].join(", "), n - FEW),
            };
            out.push(format!(
                "{path} is not what would be built (differs in: {place}): {build}"
            ));
        }
        Ok(_) => {}
    }
    Ok(out)
}

/// The check after an edit to `name`: its trials and those of what runs it,
/// against the approval of the same. It builds no document. Each cell that
/// changed is printed with its timeline.
fn check_behavior(repo: &Repo, loaded: &Loaded, kept: Kept, name: &str) -> Result<()> {
    println!("{}", heading(loaded));
    let (def, whole) = planned(repo, loaded)?;
    let part = whole.part(&loaded.bench, name).map_err(|e| anyhow!(e))?;
    let run: Vec<&str> = part.plan.behaviors.iter().map(|b| &*b.name).collect();
    println!("tried: {}", run.join(", "));
    if !part.from_it.is_empty() {
        println!(
            "not tried, though they start from where it leaves the tool: {}",
            part.from_it.join(", ")
        );
    }
    let ran = Ran::run(loaded, kept, def, part.plan)?;
    let (text, moved) = changed(repo, &ran, &whole, name)?;
    print!("{text}");
    if moved > 0 {
        bail!(
            "{moved} not as approved. What was not meant is a finding; what was is approved when {}",
            ran.to_approve()
        );
    }
    Ok(())
}

/// What `ran`, a part of `whole`, has that is not as approved, and how many of
/// those are more than other points.
fn changed(repo: &Repo, ran: &Ran<'_>, whole: &Plan, name: &str) -> Result<(String, usize)> {
    let path = ran.approved_path();
    let Some(then) = approved(repo, &path)? else {
        bail!("there is no {path}, so there is nothing to compare with");
    };
    let base = |name: &str| name.split('[').next().unwrap_or(name).to_owned();
    let ours: Vec<String> = ran.plan.behaviors.iter().map(|b| b.name.clone()).collect();
    let part = then.only(
        // One of its trials that is no longer there is said too, but not one
        // on another recipe than the one asked for.
        |b| ours.iter().any(|o| o == b) || (base(b) == name && !tried(whole, b)),
        // A case that is on another behavior is not run.
        |c| {
            let run = ran.plan.cases.iter().any(|case| case.name == c);
            run || !whole.cases.iter().any(|case| case.name == c)
        },
    );
    let changes = part.compared(&ran.results);
    let mut out = String::new();
    for change in &changes {
        if let Some(n) = change.reference {
            out += &reference_text(&ran.judge, &ran.results.behaviors[n]);
        }
        let Some(at) = change.cell else { continue };
        let behavior = &ran.results.behaviors[at.behavior];
        let cell = &behavior.cells[at.cell];
        let set = (&behavior.tried, at.point, cell.set);
        let timeline = ran.judge.timeline_at(set.0, set.1, set.2, &cell.name);
        let timeline = timeline.map_err(|e| anyhow!(e))?;
        let words = &ran.loaded.words;
        out += &cell_text(&ran.judge, behavior, cell, (at.point, &timeline), words);
    }
    let _ = writeln!(out, "\nAgainst what was approved on {}:", then.approved);
    for change in &changes {
        let _ = writeln!(out, "  {}", change.text);
    }
    let moved = changes.iter().filter(|c| !c.points_only).count();
    if moved == 0 {
        let _ = writeln!(out, "  no class moved");
    }
    if !then.is_of(&ran.digest) {
        let _ = writeln!(
            out,
            "  a hazard, a definition, a rest, or what is tried has changed since, which the \
             whole check asks to be approved"
        );
    } else if moved == 0 && !changes.is_empty() {
        let _ = writeln!(
            out,
            "  the whole check asks for the new points to be approved"
        );
    }
    Ok((out, moved))
}

fn tried(plan: &Plan, name: &str) -> bool {
    plan.behaviors.iter().any(|b| b.name == name)
}

/// So many sections of a stale document are named.
const FEW: usize = 8;

/// The files in [`DOCUMENTS`] of no built-in tool with trials.
fn left_over(repo: &Repo) -> Result<Vec<String>> {
    let mut known = Vec::new();
    for tool in BUILT_IN_TOOLS {
        if tool.file(TRIALS_FILE).is_some() {
            let name = tool.def()?.name;
            known.extend([document_path(&name), approved_path(&name)]);
        }
    }
    let Ok(entries) = std::fs::read_dir(repo.root.join(DOCUMENTS)) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for entry in entries {
        let path = format!("{DOCUMENTS}/{}", entry?.file_name().to_string_lossy());
        if !known.contains(&path) {
            out.push(format!("{path} is of no built-in tool with trials"));
        }
    }
    out.sort();
    Ok(out)
}

/// Record what is authored and every class as approved, and build the
/// document, whose head says so. The document must be the one that would be
/// built: that is what the user has read.
fn approve(repo: &Repo, ran: &Ran<'_>, today: &str) -> Result<()> {
    let tool = &ran.loaded.name;
    let then = approved(repo, &ran.approved_path())?;
    let standing = ran.standing(&then);
    let path = ran.document_path();
    if repo.read(&path).ok().as_ref() != Some(&ran.document(&standing)) {
        bail!(
            "not approved: {path} is not what these trials give. Run `cargo xtask trials {}`, \
             read it, and approve it then",
            ran.command("--tool")
        );
    }
    println!("{}", ran.counts());
    if let Standing::Approved(day) = &standing {
        println!("{tool}: already approved on {day}, and unchanged since");
        return Ok(());
    }
    for change in then.iter().flat_map(|then| then.changes(&ran.results)) {
        println!("  {change}");
    }
    let now = Approved::of(&ran.digest, &ran.results, today);
    let words = match &ran.kept.out {
        Some(_) => format!("{} --out <out>", ran.word()),
        None => tool.clone(),
    };
    repo.write(&ran.approved_path(), &now.text(tool, &words))?;
    write_built(
        repo,
        &path,
        &ran.document(&Standing::Approved(today.to_owned())),
    )?;
    println!("{tool}: what is authored and these classes are approved, {today}");
    Ok(())
}

/// What is authored for a tool, in words, and what is wrong with it.
fn authored(repo: &Repo, loaded: &Loaded) -> Result<(String, Vec<String>)> {
    let (def, plan, problems) = plan_of(repo, loaded)?;
    let text = vc_trials::authored_text(&loaded.bench, def, &plan);
    Ok((heading(loaded) + "\n" + &text, problems))
}

/// A tool's files, made ready for its trials.
struct Loaded {
    /// `rie`.
    name: String,
    title: String,
    /// The tool as it was named, for a command.
    arg: String,
    /// The same with the flags that give the same files.
    words: String,
    /// Its folder; `None` for a built-in tool.
    folder: Option<PathBuf>,
    as_started: bool,
    /// What was read, and where it is.
    files: Vec<(&'static str, String)>,
    bench: Bench,
    /// Checked.
    recipes: Vec<(String, CheckedRecipe)>,
    /// `None` when the tool has no `trials.toml`.
    def: Option<TrialsDef>,
}

/// The tool folder's files and nothing else (row 23): what a station has
/// saved is not read, so that a verdict depends on no machine. With
/// `--as-started`, those an application would start with on the simulator.
fn load(name: &str, asked: &Asked<'_>, homes: &Homes) -> Result<Loaded> {
    // The simulator, which is the default, by the code that starts a tool.
    let words = ["--tool", name].into_iter().chain(asked.files.clone());
    let args = CommonArgs::parse(words.map(str::to_owned), &[], USAGE)?;
    let chosen = choose_tool(&args, true)?;
    let start = Start {
        tool: chosen.as_ref(),
        ..Start::default()
    };
    let locations = Locations::resolve(&args, &start, homes)?;
    let tool = load_tool(&locations)?;
    let mut files = vec![
        ("bus", read_from(&locations.bus)),
        ("devices", read_from(&locations.devices)),
    ];
    // There is a tool: it was named.
    let Some(folder) = chosen.as_ref().map(|c| &c.folder) else {
        bail!("{USAGE}");
    };
    let texts = folder.json_files("behaviors")?;
    let (behaviors, settings, recipes) = if asked.as_started {
        let behaviors = vc_host::load_behaviors(&locations, &tool)?;
        for owner in &behaviors.owners {
            let saved = locations
                .behaviors_dir()
                .join(format!("{}.json", owner.name));
            if saved.is_file() {
                files.push(("behaviors", saved.display().to_string()));
            } else if let Some((_, own)) = texts.iter().find(|(name, _)| *name == owner.name) {
                files.push(("behaviors", own.name.clone()));
            }
        }
        let settings = vc_host::settings(&locations, &behaviors)?;
        if settings.path().is_file() {
            files.push(("settings", settings.path().display().to_string()));
        }
        let entries = settings.entries(&behaviors);
        let saved = saved_recipes(locations.recipes_dir())?;
        (behaviors, entries, saved)
    } else {
        files.extend(texts.iter().map(|(_, f)| ("behaviors", f.name.clone())));
        let sources: Vec<BehaviorSource<'_>> = texts
            .iter()
            .map(|(owner, file)| BehaviorSource {
                owner,
                file: &file.name,
                text: &file.text,
            })
            .collect();
        let behaviors = resolve_behaviors(&sources, &tool.devices, &tool.bus)?;
        (behaviors, Vec::new(), Vec::new())
    };
    let saved = !recipes.is_empty();
    let texts = match saved {
        true => recipes,
        // An application writes these into its empty recipe folder.
        false => folder.json_files("recipes")?,
    };
    let mut recipes = Vec::new();
    for (name, file) in texts {
        let checked = parse_recipe(&file.text)
            .map_err(|p| vec![p])
            .and_then(|def| check_recipe(&def, &behaviors))
            .map_err(|p| format!("{}: {}", file.name, problems_text(&p)));
        match checked {
            Ok(checked) => {
                files.push(("recipes", file.name));
                recipes.push((name, checked));
            }
            // As an application: marked, and no reason not to start.
            Err(why) if saved => eprintln!("note: recipe left out: {why}"),
            Err(why) => bail!(why),
        }
    }
    let trials = folder.file(TRIALS_FILE)?;
    files.extend(trials.iter().map(|f| ("trials", f.name.clone())));
    let def = trials.map(|f| parse_trials(&f.name, &f.text)).transpose()?;
    let arg = quoted(name);
    let mut words = arg.clone();
    if asked.as_started {
        words += " --as-started";
    }
    for word in &asked.files {
        words += &format!(" {}", quoted(word));
    }
    Ok(Loaded {
        name: folder.def.name.clone(),
        title: tool.name,
        arg,
        words,
        folder: (!folder.is_built_in()).then(|| folder.path("")),
        as_started: asked.as_started,
        files,
        bench: Bench::new(tool.bus, tool.devices, behaviors, settings),
        recipes,
        def,
    })
}

/// The recipe files of a station, by name; none where there is no folder.
fn saved_recipes(dir: &Path) -> Result<Vec<(String, ToolFile)>> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for entry in entries {
        let path = entry?.path();
        let name = path.file_stem().and_then(|s| s.to_str());
        let (Some(name), true) = (name, path.extension().is_some_and(|e| e == "json")) else {
            continue;
        };
        let text = std::fs::read_to_string(&path);
        let file = ToolFile {
            name: path.display().to_string(),
            text: text.with_context(|| format!("reading {}", path.display()))?,
        };
        out.push((name.to_owned(), file));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// The tool, and the files that were read.
fn heading(loaded: &Loaded) -> String {
    let mut out = loaded.title.clone() + "\n";
    for (what, file) in &loaded.files {
        out += &format!("  {what:<9}  {file}\n");
    }
    out
}

/// The files that were read, then the list.
fn list(loaded: &Loaded) -> String {
    let bench = &loaded.bench;
    let list = vc_trials::list(&bench.bus, &bench.devices, &bench.plant);
    heading(loaded) + "\n" + &list
}

fn read_from(location: &Location) -> String {
    match &location.place {
        Place::Path(path) => path.display().to_string(),
        Place::BuiltIn { name, .. } => name.clone(),
        Place::Nothing => "none".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tool as `cargo xtask trials --tool <tool>` reads it.
    fn of(tool: &str) -> Result<Loaded> {
        load(tool, &Asked::default(), &Homes::here())
    }

    #[test]
    fn a_built_in_tool_is_found_by_its_name_and_a_folder_by_its_path() {
        let text = list(&of("rie").unwrap());
        assert!(text.starts_with("RIE (demo)\n  bus        "), "{text}");
        assert!(text.contains("chamber.tmp.speed"), "{text}");
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/bench/heater");
        let text = list(&of(folder).unwrap());
        assert!(text.contains("tools/bench/heater/bus.toml\n"), "{text}");
        assert!(of("no-such-tool").is_err());
    }

    /// The demo's own lines name what is there, and nothing is missing.
    #[test]
    fn what_is_authored_for_the_demo_tool_is_whole() {
        let repo = Repo::open(root()).unwrap();
        let (text, problems) = authored(&repo, &of("rie").unwrap()).unwrap();
        assert!(problems.is_empty(), "{problems:#?}");
        for wanted in ["RIE-H1  ", "high_vacuum:", "chamber.process[descum]"] {
            assert!(text.contains(wanted), "{wanted:?} is not in\n{text}");
        }
        let none = authored(&repo, &of("test-two-systems").unwrap())
            .unwrap_err()
            .to_string();
        assert!(none.contains("has no trials.toml"), "{none}");
    }

    /// Its behaviors too, and no station's: a run of it can be made.
    #[test]
    fn a_tool_from_its_folder_runs_its_behaviors() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/evaporator");
        for tool in ["evaporator", folder] {
            let Loaded { files, bench, .. } = of(tool).unwrap();
            let behaviors: Vec<_> = files.iter().filter(|(w, _)| *w == "behaviors").collect();
            assert_eq!(behaviors.len(), 1, "{files:?}");
            let case = vc_trials::Case {
                from: Vec::new(),
                run: bench.start("chamber.park_dome", None).unwrap(),
            };
            let (reference, _) = bench.reference(&case, |_| ()).unwrap();
            assert!(reference.points.len() > 4);
        }
    }

    #[test]
    fn the_words_of_the_command_are_told_apart() {
        for (args, what) in [
            (&[][..], Some((What::Build, None))),
            (&["--check"], Some((What::Check, None))),
            (
                &["--tool", "rie", "--check"],
                Some((What::Check, Some("rie"))),
            ),
            (&["--approve", "rie"], Some((What::Approve, Some("rie")))),
            (
                &["--approve", "../a", "--out", "b"],
                Some((What::Approve, Some("../a"))),
            ),
            (
                &["--tool", "rie", "--cell", "a / b"],
                Some((What::Cell("a / b"), Some("rie"))),
            ),
            (
                &["--tool", "rie", "--check", "--behavior", "a.b"],
                Some((What::Check, Some("rie"))),
            ),
            (&["--list"], None),
            (&["--approve"], None),
            (&["--approve", "rie", "--check"], None),
            (&["--check", "--tool", "a", "--tool", "b"], None),
            (&["--full"], None),
            // Words that do not go together.
            (&["--check", "--out", "b"], None),
            (&["--tool", "a", "--list", "--out", "b"], None),
            (&["--check", "--behavior", "a.b"], None),
            (&["--tool", "a", "--behavior", "a.b"], None),
            (&["--check", "--as-started"], None),
            (&["--tool", "a", "--as-started"], None),
            (&["--approve", "a", "--as-started"], None),
            (&["--tool", "a", "--check", "--behaviors", "b"], None),
        ] {
            let asked = parse(args).map(|a| (a.what, a.tool));
            assert_eq!(asked, what, "{args:?}");
        }
        let args = "--tool a --check --as-started --recipes r --catalog c";
        let args: Vec<&str> = args.split(' ').collect();
        let asked = parse(&args).unwrap();
        assert!(asked.as_started);
        assert_eq!(asked.files, ["--recipes", "r", "--catalog", "c"]);
    }

    #[test]
    fn a_folder_has_its_document_where_out_names_it_and_never_in_itself() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/evaporator");
        let loaded = of(folder).unwrap();
        let why = |out: Option<&str>| kept(&loaded, out).err().unwrap().to_string();
        assert!(why(None).contains("--out"), "{}", why(None));
        for inside in [folder.to_owned(), format!("{folder}/not/yet")] {
            let why = why(Some(inside.as_str()));
            assert!(why.contains("nothing is written"), "{why}");
        }
        let there = kept(&loaded, Some("some where")).unwrap();
        assert!(Path::new(&there.folder).is_absolute());
        assert_eq!(there.out.as_deref(), Some("'some where'"));
        assert_eq!(quoted("it's"), r"'it'\''s'");
        let own = kept(&of("evaporator").unwrap(), None).unwrap();
        assert_eq!(own.folder, DOCUMENTS);
    }

    /// A folder with what [`Repo::open`] reads, so that no test approves or
    /// builds the repository's.
    #[cfg(target_os = "linux")]
    fn elsewhere(name: &str) -> Repo {
        let name = format!("vc-trials-{}-{name}", std::process::id());
        let to = std::env::temp_dir().join(name);
        std::fs::create_dir_all(to.join("docs/goals")).unwrap();
        std::fs::write(to.join("docs/decisions.md"), "").unwrap();
        Repo::open(to).unwrap()
    }

    /// The whole way of a tool, on a few of the demo's trials: not approved,
    /// built, approved, checked, changed.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_class_that_changes_is_named_until_it_is_approved() {
        let repo = elsewhere("approve");
        let loaded = of("rie").unwrap();
        let def = loaded.def.as_ref().unwrap();
        let (mut plan, _) = loaded.bench.plan(def, &loaded.recipes);
        plan.behaviors.retain(|b| b.name == "loadlock.vent");
        plan.faults.retain(|(f, _)| f.on == "loadlock.v_vent");
        plan.cases.clear();
        let mut ran = Ran::run(&loaded, kept(&loaded, None).unwrap(), def, plan).unwrap();
        let found = |ran: &Ran<'_>| check(&repo, ran).unwrap();
        let says = |found: &[String], wanted: &[&str]| {
            assert_eq!(found.len(), wanted.len(), "{found:#?}");
            for (line, wanted) in found.iter().zip(wanted) {
                assert!(line.contains(wanted), "{wanted:?}: {found:#?}");
            }
        };
        says(
            &found(&ran),
            &["rie: not approved until", "there is no docs/trials/rie.md"],
        );
        // Nothing to have read, so nothing to approve.
        let why = approve(&repo, &ran, "2026-01-02").unwrap_err().to_string();
        assert!(why.contains("read it, and approve it then"), "{why}");
        let document = ran.document(&Standing::Never);
        write_built(&repo, "docs/trials/rie.md", &document).unwrap();
        says(&found(&ran), &["rie: not approved until"]);

        approve(&repo, &ran, "2026-01-02").unwrap();
        says(&found(&ran), &[]);
        let first = repo.read("docs/trials/rie.approved").unwrap();
        let built = repo.read("docs/trials/rie.md").unwrap();
        assert!(built.contains("the classes: approved 2026-01-02."));
        // Again on another day: nothing changed, so the day stays.
        approve(&repo, &ran, "2026-03-04").unwrap();
        assert_eq!(repo.read("docs/trials/rie.approved").unwrap(), first);

        // One class moves.
        let cell = &mut ran.results.behaviors[0].cells[0];
        let (id, was) = (cell.name.clone(), cell.class().name());
        cell.points[0] = Class::Hang;
        let now = found(&ran);
        let line = format!("loadlock.vent / {id}: {was}, now Hang; ");
        says(
            &now,
            &[
                "rie: not as approved on 2026-01-02",
                &line,
                "is not what would be built",
            ],
        );
        assert!(now[1].contains(" at before"), "{now:#?}");
        ran.results.behaviors[0].cells[0].points[0] = was_letter(&first, &id);
        says(&found(&ran), &[]);

        // An authored line.
        ran.digest = "0".to_owned();
        says(
            &found(&ran),
            &[
                "has changed since it was approved on 2026-01-02",
                "is not what would be built",
            ],
        );
        std::fs::remove_dir_all(&repo.root).unwrap();
    }

    /// The class of the first point of `cell` in an approved file.
    #[cfg(target_os = "linux")]
    fn was_letter(approved: &str, cell: &str) -> Class {
        let mut lines = approved.lines();
        let line = lines
            .find(|l| l.starts_with(&format!("\"{cell}\"")))
            .unwrap();
        let (_, letters) = line.rsplit_once(' ').unwrap();
        Class::of_letter(letters.chars().next().unwrap()).unwrap()
    }

    /// The document in the repository has every fault that the simulator
    /// takes, in its table or under what is not tried, and every behavior.
    #[test]
    fn every_fault_and_every_behavior_is_in_the_document() {
        let repo = Repo::open(root()).unwrap();
        assert_eq!(left_over(&repo).unwrap(), Vec::<String>::new());
        let loaded = of("rie").unwrap();
        let text = repo.read("docs/trials/rie.md").unwrap();
        for fault in loaded.bench.faults() {
            let name = fault.name(None);
            let there = text.contains(&format!("`{name}`")) || text.contains(&format!("`{name}="));
            assert!(there, "{name}");
        }
        for owner in &loaded.bench.behaviors.owners {
            for b in &owner.behaviors {
                assert!(text.contains(&format!("`{}.{}", owner.name, b.name)));
            }
        }
        assert!(!text.contains(&*root().canonicalize().unwrap().to_string_lossy()));
    }

    /// A new folder of this test's own.
    fn scratch(name: &str) -> PathBuf {
        let name = format!("vc-trials-{}-{name}", std::process::id());
        let to = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&to).unwrap();
        to
    }

    /// The demo's folder copied to `to`, with `edit` on its chamber's
    /// behaviors.
    fn copy_of_the_demo(to: &Path, edit: impl Fn(String) -> String) {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/rie");
        for dir in ["", "behaviors", "recipes"] {
            std::fs::create_dir_all(to.join(dir)).unwrap();
            for entry in std::fs::read_dir(from.join(dir)).unwrap() {
                let path = entry.unwrap().path();
                if path.is_file() {
                    let text = std::fs::read_to_string(&path).unwrap();
                    let name = path.file_name().unwrap();
                    let text = match name == "chamber.json" {
                        true => edit(text),
                        false => text,
                    };
                    std::fs::write(to.join(dir).join(name), text).unwrap();
                }
            }
        }
    }

    /// `text` with `old` replaced in its one place.
    fn edited(text: &str, old: &str, new: &str) -> String {
        assert_eq!(text.matches(old).count(), 1, "{old}");
        text.replacen(old, new, 1)
    }

    const FULL: &str = r#"[ { "device": "g_chamber", "above": 700.0 } ]"#;
    const LAST: &str = r#"{ "kind": "set_state", "state": "vented" }"#;
    /// The close of the vent valve when `vent` fails, and one of the roughing
    /// valve, which is shut already.
    const ON_ABORT: &str = r#"{ "kind": "command", "title": "Close vent valve",
        "commands": [
          { "device": "v_vent", "command": "valve.close", "until": "closed" }"#;

    /// The whole way of a tool outside the repository: approved in its
    /// `--out` folder, a behavior edited, and what the check lists.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_edited_behavior_is_checked_alone_against_its_approval() {
        let repo = elsewhere("edited");
        let dir = scratch("edited-tool");
        let (tool, out) = (dir.join("tool"), dir.join("kept"));
        let (tool, out) = (tool.to_str().unwrap(), out.to_str().unwrap());
        // The trials of `vent` and what runs it, on two of the faults.
        let run = |loaded: &Loaded, then: &dyn Fn(&Ran<'_>, &Plan)| {
            let def = loaded.def.as_ref().unwrap();
            let (whole, problems) = loaded.bench.plan(def, &loaded.recipes);
            assert!(problems.is_empty(), "{problems:#?}");
            let mut part = whole.part(&loaded.bench, "chamber.vent").unwrap();
            part.plan.faults.retain(|(f, _)| {
                let fault = (&*f.on, f.row.kind.name());
                [("chamber.v_rough", "stuck"), ("chamber.g_chamber", "dead")].contains(&fault)
            });
            part.plan.behaviors.retain(|b| b.name == "chamber.vent");
            let kept = kept(loaded, Some(out)).unwrap();
            let ran = Ran::run(loaded, kept, def, part.plan).unwrap();
            then(&ran, &whole);
        };
        copy_of_the_demo(Path::new(tool), |text| text);
        run(&of(tool).unwrap(), &|ran, whole| {
            let why = changed(&repo, ran, whole, "chamber.vent").unwrap_err();
            assert!(why.to_string().contains("nothing to compare with"), "{why}");
            let text = ran.document(&Standing::Never);
            assert!(text.contains("--tool <folder> --cell"), "{text}");
            assert!(!text.contains(tool));
            write_built(&repo, &ran.document_path(), &text).unwrap();
            let found = check(&repo, ran).unwrap();
            assert!(found[0].contains(&format!("--approve {tool} --out {out}")));
            approve(&repo, ran, "2026-01-02").unwrap();
            assert_eq!(check(&repo, ran).unwrap(), Vec::<String>::new());
            let (text, moved) = changed(&repo, ran, whole, "chamber.vent").unwrap();
            assert_eq!(moved, 0);
            assert!(text.ends_with("2026-01-02:\n  no class moved\n"), "{text}");
        });
        assert!(Path::new(out).join("rie.approved").is_file());
        assert!(!repo.root.join(DOCUMENTS).exists());

        // A node that changes nothing.
        let twice = |text: String| edited(&text, LAST, &format!("{LAST}, {LAST}"));
        copy_of_the_demo(Path::new(tool), twice);
        run(&of(tool).unwrap(), &|ran, whole| {
            let (text, moved) = changed(&repo, ran, whole, "chamber.vent").unwrap();
            assert_eq!(moved, 0, "{text}");
            assert!(text.contains("chamber.vent: its points changed"), "{text}");
            assert!(text.contains("  no class moved\n"), "{text}");
        });

        // The vent valve is no longer shut when it fails.
        let open = |text: String| {
            let other = ON_ABORT.replace("v_vent", "v_rough");
            edited(&text, ON_ABORT, &other)
        };
        copy_of_the_demo(Path::new(tool), open);
        run(&of(tool).unwrap(), &|ran, whole| {
            let (text, moved) = changed(&repo, ran, whole, "chamber.vent").unwrap();
            assert_eq!(moved, 1, "{text}");
            let id = "chamber.vent / chamber.g_chamber:dead";
            let line = format!("  {id}: Silent, now Detected, not at rest; ");
            assert!(text.contains(&line), "{text}");
            // With its timeline, and the words that show it again.
            assert!(text.contains(&format!("### `{id} @ ")), "{text}");
            assert!(text.contains(&format!("--tool {tool} --cell '{id} @ ")));
        });
        // It says `vented` too soon, with nothing broken: that is said first.
        let soon = |text: String| edited(&text, FULL, &FULL.replace("700", "600"));
        copy_of_the_demo(Path::new(tool), soon);
        run(&of(tool).unwrap(), &|ran, whole| {
            let (text, moved) = changed(&repo, ran, whole, "chamber.vent").unwrap();
            assert!(moved > 0);
            let head = "\n### `chamber.vent`, with no fault\n\n**Silent**. Its trials are";
            assert!(text.starts_with(head), "{text}");
            assert!(
                text.contains("s: chamber says vented, but not on the plant"),
                "{text}"
            );
            let (_, list) = text.split_once("Against what was approved").unwrap();
            let first = list.lines().nth(1).unwrap();
            assert_eq!(first, "  chamber.vent, with no fault: Masked, now Silent");
        });

        // It ends on a state that nothing defines.
        copy_of_the_demo(Path::new(tool), |text| {
            edited(&text, LAST, &LAST.replace("vented", "venting"))
        });
        let (_, problems) = authored(&repo, &of(tool).unwrap()).unwrap();
        let wanted = "state `venting` of `chamber` has no definition, and a success of \
                      `chamber.vent` ends on it";
        assert!(problems.iter().any(|p| p == wanted), "{problems:#?}");
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&repo.root).unwrap();
    }

    /// What a station has saved is read where that is asked for, and only
    /// there; nothing is written.
    #[test]
    fn a_saved_behavior_is_the_one_tried_only_as_started() {
        let dir = scratch("as-started");
        let homes = Homes {
            config: Some(dir.join("config")),
            data: Some(dir.join("data")),
            target_access: false,
        };
        let with = |as_started: bool| {
            let asked = Asked {
                as_started,
                ..Asked::default()
            };
            load("rie", &asked, &homes).unwrap()
        };
        // Nothing is saved: the same files, and no folder is made.
        let sorted = |mut loaded: Loaded| {
            loaded.files.sort();
            loaded.files
        };
        assert_eq!(sorted(with(true)), sorted(with(false)));
        assert!(!dir.join("config").exists());

        let saved = dir.join("config/tools/rie/behaviors");
        std::fs::create_dir_all(&saved).unwrap();
        let own = vc_config::built_in_file("rie/behaviors/chamber.json").unwrap();
        let text = edited(own, LAST, &format!("{LAST}, {LAST}"));
        std::fs::write(saved.join("chamber.json"), text).unwrap();
        let nodes = |loaded: &Loaded| {
            let mut owners = loaded.bench.behaviors.owners.iter();
            let chamber = owners.find(|o| o.name == "chamber").unwrap();
            let vent = chamber.behaviors.iter().find(|b| b.name == "vent").unwrap();
            vent.tree.nodes().len()
        };
        let (shipped, started) = (with(false), with(true));
        assert_eq!(nodes(&started), nodes(&shipped) + 1);
        let file = saved.join("chamber.json").display().to_string();
        assert!(heading(&started).contains(&file));
        assert!(!heading(&shipped).contains(&file));
        assert_eq!(started.words, "rie --as-started");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
