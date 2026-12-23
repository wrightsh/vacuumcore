//! `cargo xtask device-docs`: the device documents (Goal 16). It builds
//! `docs/devices/<kind>.md`, checks that it is what would be built, and
//! records the user's approval of a kind's assumptions.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use vc_api::DeviceKind;
use vc_devdoc::{
    Authored, Facts, Goal, References, Runs, Scenario, approve, authored_path, changed_sections,
    document, parse_authored, parse_scenarios, scenarios_path,
};

const USAGE: &str = "\
usage: cargo xtask device-docs [--check] [--kind <kind>]
       cargo xtask device-docs --approve <kind>";

pub fn device_docs(args: &[String]) -> Result<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let ["--approve", word] = args[..] {
        let kind = kind_of(word)?;
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        return approve_kind(&Repo::open(root())?, kind, &today);
    }
    let mut check = false;
    let mut kinds = DeviceKind::ALL.to_vec();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match (arg, args.len()) {
            ("--check", _) => check = true,
            ("--kind", 1..) => kinds = vec![kind_of(args.next().unwrap_or_default())?],
            _ => bail!("{USAGE}"),
        }
    }
    let repo = Repo::open(root())?;
    if check {
        let problems: Vec<String> = kinds.iter().flat_map(|k| check_kind(&repo, *k)).collect();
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
                write_document(&repo, kind, &built.text)?;
                for problem in built.problems {
                    println!("  to do: {problem}");
                }
            }
            Err(e) => failed.push(format!("{e:#}")),
        }
    }
    if !failed.is_empty() {
        bail!("not built:\n  {}", failed.join("\n  "));
    }
    Ok(())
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
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The repository's files, and those every kind's sources are looked up in.
struct Repo {
    root: PathBuf,
    decisions: String,
    goals: Vec<Goal>,
}

impl Repo {
    fn open(root: PathBuf) -> Result<Self> {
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

    fn read(&self, path: &str) -> Result<String> {
        fs::read_to_string(self.root.join(path)).with_context(|| format!("reading {path}"))
    }

    fn write(&self, path: &str, text: &str) -> Result<()> {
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

fn write_document(repo: &Repo, kind: DeviceKind, text: &str) -> Result<()> {
    let path = document_path(kind);
    if repo.read(&path).is_ok_and(|old| old == text) {
        println!("{path}: unchanged");
        return Ok(());
    }
    repo.write(&path, text)?;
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
    match repo.read(&path) {
        Err(_) => built
            .problems
            .push(format!("there is no {path}: run cargo xtask device-docs")),
        Ok(old) if old != built.text => {
            let changed = changed_sections(&old, &built.text);
            let place = if changed.is_empty() {
                "its line ends or spacing".to_owned()
            } else {
                changed.join(", ")
            };
            built.problems.push(format!(
                "{path} is not what would be built (differs in: {place}): run cargo xtask \
                 device-docs. To change what it says, edit {}, {}, or the code",
                authored_path(kind),
                scenarios_path(kind)
            ));
        }
        Ok(_) => {}
    }
    built.problems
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
    write_document(repo, kind, &build(repo, kind)?.text)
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
    }
}
