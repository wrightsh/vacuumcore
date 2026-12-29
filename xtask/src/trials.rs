//! `cargo xtask trials` (Goal 23): every trial of the built-in tools, their
//! documents in `docs/trials/`, the check against what the user approved, and
//! the approval itself.

use std::num::NonZeroUsize;

use anyhow::{Result, anyhow, bail};
use vc_config::{
    BUILT_IN_TOOLS, BehaviorSource, CheckedRecipe, TRIALS_FILE, TrialsDef, check_recipe,
    parse_recipe, parse_trials, problems_text, resolve_behaviors,
};
use vc_host::{CommonArgs, Homes, Location, Locations, Place, Start, choose_tool, load_tool};
use vc_trials::{Approved, Bench, Class, Judge, Plan, Results, Standing, digest, document};

use crate::device_docs::{Repo, root, write_built};

const USAGE: &str = "\
usage: cargo xtask trials [--check] [--tool <name>]
       cargo xtask trials --tool <name or folder> --cell '<id>'
       cargo xtask trials --tool <name or folder> --list | --authored
       cargo xtask trials --approve <name>";

const DOCUMENTS: &str = "docs/trials";

#[derive(Debug, PartialEq)]
enum What<'a> {
    Build,
    Check,
    Approve,
    Cell(&'a str),
    List,
    Authored,
}

fn parse<'a>(args: &[&'a str]) -> Option<(What<'a>, Option<&'a str>)> {
    let mut args = args.iter().copied();
    let (mut what, mut tool) = (None, None);
    while let Some(arg) = args.next() {
        let next = match arg {
            "--tool" if tool.is_none() => {
                tool = Some(args.next()?);
                continue;
            }
            "--approve" if tool.is_none() => {
                tool = Some(args.next()?);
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
    let what = what.unwrap_or(What::Build);
    let needs_tool = matches!(what, What::Cell(_) | What::List | What::Authored);
    (tool.is_some() || !needs_tool).then_some((what, tool))
}

pub fn trials(args: &[String]) -> Result<()> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some((what, tool)) = parse(&words) else {
        bail!("{USAGE}");
    };
    let light = matches!(what, What::List | What::Authored);
    if cfg!(debug_assertions) && !light {
        // The task runs some thousand times real time in release, and far
        // slower as `cargo xtask` is built.
        let mut run = vec!["run", "--quiet", "--release", "--locked", "-p", "xtask"];
        run.extend(["--", "trials"]);
        run.extend(&words);
        return crate::cargo(&run);
    }
    let repo = Repo::open(root())?;
    let one = || tool.ok_or_else(|| anyhow!("{USAGE}"));
    match what {
        What::List => print!("{}", list(one()?)?),
        What::Authored => {
            let (text, problems) = authored(&repo, one()?)?;
            print!("{text}");
            if !problems.is_empty() {
                bail!("wrong or missing:\n  {}", problems.join("\n  "));
            }
        }
        What::Cell(id) => {
            let loaded = load(one()?)?;
            let (def, plan) = planned(&repo, &loaded)?;
            println!("{}", heading(&loaded));
            let judge = Judge::new(&loaded.bench, def).map_err(|e| anyhow!(e))?;
            let text = judge.by_id(&plan, id, &loaded.name, threads());
            println!("{}", text.map_err(|e| anyhow!(e))?.trim_start());
        }
        What::Approve => {
            linux("--approve")?;
            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
            let loaded = in_repository(one()?)?;
            approve(&repo, &Ran::of(&repo, &loaded)?, &today)?;
        }
        What::Build => {
            linux("building a document")?;
            for loaded in tools(tool)? {
                let ran = Ran::of(&repo, &loaded)?;
                let standing = ran.standing(&approved(&repo, &loaded.name)?);
                write_built(
                    &repo,
                    &document_path(&loaded.name),
                    &ran.document(&standing),
                )?;
                println!("{}", ran.counts());
            }
        }
        What::Check => {
            let mut problems = match tool {
                Some(_) => Vec::new(),
                None => left_over(&repo)?,
            };
            for loaded in tools(tool)? {
                match Ran::of(&repo, &loaded) {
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

fn approved(repo: &Repo, tool: &str) -> Result<Option<Approved>> {
    let path = approved_path(tool);
    if !repo.root.join(&path).is_file() {
        return Ok(None);
    }
    let read = Approved::parse(&path, &repo.read(&path)?);
    read.map(Some).map_err(|e| anyhow!(e))
}

/// The tool named, or every built-in one that has trials. One that has none
/// is said.
fn tools(tool: Option<&str>) -> Result<Vec<Loaded>> {
    if let Some(tool) = tool {
        return Ok(vec![in_repository(tool)?]);
    }
    let mut out = Vec::new();
    for tool in BUILT_IN_TOOLS {
        let loaded = load(&tool.def()?.name)?;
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

/// A built-in tool, by its name: only those have a document here.
fn in_repository(tool: &str) -> Result<Loaded> {
    if vc_config::built_in_tool(tool).is_none() {
        bail!(
            "`{tool}` is no built-in tool, and only those have their trials in {DOCUMENTS}; \
             --cell, --list, and --authored take any tool folder"
        );
    }
    load(tool)
}

/// Every trial of a tool, run.
struct Ran<'a> {
    loaded: &'a Loaded,
    judge: Judge<'a>,
    plan: Plan,
    results: Results,
    digest: String,
}

impl<'a> Ran<'a> {
    /// An error is an authored line that is wrong or missing, or a behavior
    /// that does not succeed with no fault.
    fn of(repo: &Repo, loaded: &'a Loaded) -> Result<Self> {
        println!("{}", heading(loaded));
        let (def, plan) = planned(repo, loaded)?;
        Self::run(loaded, def, plan)
    }

    fn run(loaded: &'a Loaded, def: &'a TrialsDef, plan: Plan) -> Result<Self> {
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

    fn document(&self, standing: &Standing) -> String {
        let names = (&*self.loaded.name, &*self.loaded.title);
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
    let approved = approved(repo, tool)?;
    let run = format!("the user runs `cargo xtask trials --approve {tool}`");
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
    let path = document_path(tool);
    let build = format!("run `cargo xtask trials --tool {tool}`");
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
    let then = approved(repo, tool)?;
    let standing = ran.standing(&then);
    let path = document_path(tool);
    if repo.read(&path).ok().as_ref() != Some(&ran.document(&standing)) {
        bail!(
            "not approved: {path} is not what these trials give. Run `cargo xtask trials --tool \
             {tool}`, read it, and approve it then"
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
    repo.write(&approved_path(tool), &now.text(tool))?;
    write_built(
        repo,
        &path,
        &ran.document(&Standing::Approved(today.to_owned())),
    )?;
    println!("{tool}: what is authored and these classes are approved, {today}");
    Ok(())
}

/// What is authored for `tool`, in words, and what is wrong with it.
fn authored(repo: &Repo, tool: &str) -> Result<(String, Vec<String>)> {
    let loaded = load(tool)?;
    let (def, plan, problems) = plan_of(repo, &loaded)?;
    let text = vc_trials::authored_text(&loaded.bench, def, &plan);
    Ok((heading(&loaded) + "\n" + &text, problems))
}

/// A tool's own files, made ready for its trials.
struct Loaded {
    /// `rie`.
    name: String,
    title: String,
    /// What was read, and where it is.
    files: Vec<(&'static str, String)>,
    bench: Bench,
    /// The tool folder's, checked; one that is not valid is an error.
    recipes: Vec<(String, CheckedRecipe)>,
    /// `None` when the tool has no `trials.toml`.
    def: Option<TrialsDef>,
}

/// The tool folder's files and nothing else (row 23): what a station has
/// saved is not read, so that a verdict depends on no machine.
fn load(tool: &str) -> Result<Loaded> {
    // The simulator, which is the default, by the code that starts a tool.
    let args = CommonArgs::parse(["--tool".to_owned(), tool.to_owned()], &[], USAGE)?;
    let chosen = choose_tool(&args, true)?;
    let start = Start {
        tool: chosen.as_ref(),
        ..Start::default()
    };
    let locations = Locations::resolve(&args, &start, &Homes::here())?;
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
    let mut recipes = Vec::new();
    for (name, file) in folder.json_files("recipes")? {
        let checked = parse_recipe(&file.text)
            .map_err(|p| vec![p])
            .and_then(|def| check_recipe(&def, &behaviors))
            .map_err(|p| anyhow!("{}: {}", file.name, problems_text(&p)))?;
        files.push(("recipes", file.name));
        recipes.push((name, checked));
    }
    let trials = folder.file(TRIALS_FILE)?;
    files.extend(trials.iter().map(|f| ("trials", f.name.clone())));
    let def = trials.map(|f| parse_trials(&f.name, &f.text)).transpose()?;
    Ok(Loaded {
        name: folder.def.name.clone(),
        title: tool.name,
        files,
        bench: Bench::new(tool.bus, tool.devices, behaviors, Vec::new()),
        recipes,
        def,
    })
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
fn list(tool: &str) -> Result<String> {
    let loaded = load(tool)?;
    let bench = &loaded.bench;
    let list = vc_trials::list(&bench.bus, &bench.devices, &bench.plant);
    Ok(heading(&loaded) + "\n" + &list)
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

    #[test]
    fn a_built_in_tool_is_found_by_its_name_and_a_folder_by_its_path() {
        let text = list("rie").unwrap();
        assert!(text.starts_with("RIE (demo)\n  bus        "), "{text}");
        assert!(text.contains("chamber.tmp.speed"), "{text}");
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/bench/heater");
        let text = list(folder).unwrap();
        assert!(text.contains("tools/bench/heater/bus.toml\n"), "{text}");
        assert!(list("no-such-tool").is_err());
    }

    /// The demo's own lines name what is there, and nothing is missing.
    #[test]
    fn what_is_authored_for_the_demo_tool_is_whole() {
        let repo = Repo::open(root()).unwrap();
        let (text, problems) = authored(&repo, "rie").unwrap();
        assert!(problems.is_empty(), "{problems:#?}");
        for wanted in ["RIE-H1  ", "high_vacuum:", "chamber.process[descum]"] {
            assert!(text.contains(wanted), "{wanted:?} is not in\n{text}");
        }
        let none = authored(&repo, "test-two-systems").unwrap_err().to_string();
        assert!(none.contains("has no trials.toml"), "{none}");
    }

    /// Its behaviors too, and no station's: a run of it can be made.
    #[test]
    fn a_tool_from_its_folder_runs_its_behaviors() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/evaporator");
        for tool in ["evaporator", folder] {
            let Loaded { files, bench, .. } = load(tool).unwrap();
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
                &["--tool", "rie", "--cell", "a / b"],
                Some((What::Cell("a / b"), Some("rie"))),
            ),
            (&["--list"], None),
            (&["--approve"], None),
            (&["--approve", "rie", "--check"], None),
            (&["--check", "--tool", "a", "--tool", "b"], None),
            (&["--full"], None),
        ] {
            assert_eq!(parse(args), what, "{args:?}");
        }
        let why = in_repository("tools/rie").err().unwrap().to_string();
        assert!(why.contains("no built-in tool"), "{why}");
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
        let loaded = load("rie").unwrap();
        let def = loaded.def.as_ref().unwrap();
        let (mut plan, _) = loaded.bench.plan(def, &loaded.recipes);
        plan.behaviors.retain(|b| b.name == "loadlock.vent");
        plan.faults.retain(|(f, _)| f.on == "loadlock.v_vent");
        plan.cases.clear();
        let mut ran = Ran::run(&loaded, def, plan).unwrap();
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
        let loaded = load("rie").unwrap();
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
}
