//! The authored file of a kind, `docs/devices/<kind>.toml` (Goal 16,
//! D169): what a program cannot print, in a fixed shape, with the checks
//! that keep it complete and its sources real.

use std::collections::BTreeMap;

use blake2::{Blake2s256, Digest};
use serde::Deserialize;
use vc_api::DeviceKind;

use crate::facts::Facts;

/// The shape of the file this code reads.
const FORMAT: u32 = 1;

/// A line of fewer words says nothing.
const FEW_WORDS: usize = 3;

/// The two keys [`approve`] writes.
const APPROVED: &str = "approved";
const DIGEST: &str = "approved_digest";

/// Where a kind's authored file is in the repository.
pub fn authored_path(kind: DeviceKind) -> String {
    format!("docs/devices/{}.toml", kind.word())
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Authored {
    pub format: u32,
    /// The day the assumptions were approved, and the digest of what was.
    pub approved: Option<String>,
    pub approved_digest: Option<String>,
    pub summary: String,
    /// The hardware it stands for.
    pub models: Vec<String>,
    #[serde(default)]
    pub state: BTreeMap<String, Entry>,
    #[serde(default)]
    pub fault: BTreeMap<String, Entry>,
    #[serde(default)]
    pub key: BTreeMap<String, Entry>,
    #[serde(default)]
    pub command: BTreeMap<String, Entry>,
    #[serde(default)]
    pub reading: BTreeMap<String, Entry>,
    #[serde(default)]
    pub assumption: Vec<Assumption>,
    #[serde(default)]
    pub does_not: Vec<Entry>,
    #[serde(default)]
    pub builder: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub text: String,
}

/// What an assumption is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum About {
    Hardware,
    Wiring,
    Process,
    Software,
}

impl About {
    pub fn word(self) -> &'static str {
        match self {
            About::Hardware => "hardware",
            About::Wiring => "wiring",
            About::Process => "process",
            About::Software => "software",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assumption {
    /// Kept for good: `MFC-A3`.
    pub id: String,
    pub about: About,
    pub text: String,
    #[serde(default)]
    pub source: Vec<String>,
    #[serde(default)]
    pub checked_by: Vec<String>,
    /// Why nothing checks it.
    pub not_checked: Option<String>,
}

/// What the authored file's sources and checks are looked up in.
pub struct References<'a> {
    /// The text of `docs/decisions.md`.
    pub decisions: &'a str,
    /// The documents in `docs/goals/`.
    pub goals: &'a [Goal],
    /// The names of the kind's scenarios.
    pub scenarios: &'a [&'a str],
    /// The text of a file of the repository, by its path from the root.
    pub file: &'a dyn Fn(&str) -> Option<String>,
}

/// A document in `docs/goals/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    pub file: String,
    /// Its first heading.
    pub title: String,
}

impl Goal {
    pub fn new(file: String, text: &str) -> Self {
        let title = text.lines().find_map(|l| l.strip_prefix("# "));
        Goal {
            title: title.unwrap_or(&file).to_owned(),
            file,
        }
    }
}

impl References<'_> {
    /// The goal a source like `goal-04` names.
    pub(crate) fn goal(&self, source: &str) -> Option<&Goal> {
        source.strip_prefix("goal-").filter(|n| is_number(n))?;
        let start = format!("{source}-");
        self.goals.iter().find(|g| g.file.starts_with(&start))
    }

    /// What the decision `D43` is called, without its date.
    pub(crate) fn decision(&self, source: &str) -> Option<String> {
        source.strip_prefix('D').filter(|n| is_number(n))?;
        let heading = format!("**{source} (");
        let start = self
            .decisions
            .lines()
            .position(|l| l.starts_with(&heading))?;
        let text: Vec<&str> = self.decisions.lines().skip(start).take(8).collect();
        let text = text.join(" ");
        let (_, rest) = text.split_once(") — ")?;
        let (title, _) = rest.split_once("**")?;
        Some(title.trim_end_matches('.').to_owned())
    }
}

/// Read a kind's authored file. What it says is for [`Authored::problems`].
pub fn parse_authored(text: &str) -> Result<Authored, String> {
    let authored: Authored = toml::from_str(text).map_err(|e| e.to_string())?;
    if authored.format != FORMAT {
        return Err(format!(
            "key `format`: {} is not {FORMAT}, the only format there is",
            authored.format
        ));
    }
    Ok(authored)
}

/// How an assumption's id starts for a kind.
fn id_prefix(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::TwoPosition => "TWO-A",
        DeviceKind::Valve => "VALVE-A",
        DeviceKind::Gauge => "GAUGE-A",
        DeviceKind::Mfc => "MFC-A",
        DeviceKind::TurboPump => "TURBO-A",
        DeviceKind::RfGenerator => "RF-A",
        DeviceKind::ThrottleValve => "THROTTLE-A",
        DeviceKind::TemperatureController => "TEMP-A",
        DeviceKind::Contactor => "CONTACTOR-A",
        DeviceKind::RfMatch => "MATCH-A",
        DeviceKind::CryoPump => "CRYO-A",
        DeviceKind::GenevaIndexer => "GENEVA-A",
        DeviceKind::RotationDrive => "DRIVE-A",
    }
}

/// The words of a text, in lower case; `settle_timeout` is two.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Why `text` says nothing about `name`, if it does not.
fn empty(name: &str, text: &str) -> Option<&'static str> {
    let said = words(text);
    if said == words(name) {
        Some("only repeats the name")
    } else if said.len() < FEW_WORDS {
        Some("says too little: write a sentence")
    } else {
        None
    }
}

impl Authored {
    /// Everything wrong with the file but its approval, each a line that
    /// names the entry.
    pub fn problems(&self, facts: &Facts, refs: &References<'_>) -> Vec<String> {
        let path = authored_path(facts.kind);
        let mut out = Vec::new();
        let states = facts.states.iter().map(|s| s.name).collect();
        let keys = facts.keys.iter().map(|k| k.name).collect();
        let commands = facts.commands.iter().map(|c| c.spec.id.as_str()).collect();
        let readings = facts.readings.iter().map(|r| r.name()).collect();
        let tables: [(&str, Vec<&str>, &BTreeMap<String, Entry>); 5] = [
            ("state", states, &self.state),
            ("fault", facts.faults.to_vec(), &self.fault),
            ("key", keys, &self.key),
            ("command", commands, &self.command),
            ("reading", readings, &self.reading),
        ];
        for (what, names, entries) in tables {
            for name in &names {
                match entries.get(*name) {
                    None => out.push(format!("{what} `{name}` has no entry in {path}")),
                    Some(entry) => {
                        if let Some(why) = empty(name, &entry.text) {
                            out.push(format!("{what} `{name}` in {path}: its text {why}"));
                        }
                    }
                }
            }
            for name in entries.keys().filter(|n| !names.contains(&n.as_str())) {
                out.push(format!(
                    "{what} `{name}` in {path}: the kind has no such {what}"
                ));
            }
        }

        if let Some(why) = empty("", &self.summary) {
            out.push(format!("`summary` in {path} {why}"));
        }
        let does_not = self.does_not.iter().map(|e| e.text.as_str()).collect();
        let builder = self.builder.iter().map(|e| e.text.as_str()).collect();
        let models = self.models.iter().map(String::as_str).collect();
        let lists: [(&str, Vec<&str>); 3] = [
            ("models", models),
            ("does_not", does_not),
            ("builder", builder),
        ];
        for (what, texts) in lists {
            if texts.is_empty() {
                out.push(format!("{path} has no `{what}`"));
            }
            for (n, text) in texts.iter().enumerate() {
                if let Some(why) = empty("", text) {
                    out.push(format!("`{what}` {} in {path} {why}", n + 1));
                }
            }
        }

        if self.assumption.is_empty() {
            out.push(format!("{path} has no assumption"));
        }
        for (n, a) in self.assumption.iter().enumerate() {
            let mut bad = |problem: String| {
                out.push(format!("assumption `{}` in {path}: {problem}", a.id));
            };
            let prefix = id_prefix(facts.kind);
            let number =
                a.id.strip_prefix(prefix)
                    .and_then(|n| n.parse::<u32>().ok());
            if !number.is_some_and(|n| n > 0 && a.id == format!("{prefix}{n}")) {
                bad(format!("an id here is `{prefix}` and a number from 1"));
            }
            if self.assumption.iter().take(n).any(|b| b.id == a.id) {
                bad("the id is used twice".into());
            }
            for problem in a.problems(refs) {
                bad(problem);
            }
        }
        for problem in &mut out {
            *problem = format!("{}: {problem}", facts.kind.word());
        }
        out
    }

    /// A digest of the assumptions: of what each says, and not of the
    /// file's comments, spacing, or anything else in it.
    pub fn digest(&self, kind: DeviceKind) -> String {
        let mut hash = Blake2s256::new();
        // Each text with its length, so that no two lists run together.
        let mut text = |t: &str| {
            hash.update((t.len() as u64).to_le_bytes());
            hash.update(t.as_bytes());
        };
        text(kind.word());
        for a in &self.assumption {
            text(&a.id);
            text(a.about.word());
            text(&a.text);
            for list in [&a.source, &a.checked_by] {
                text(&list.len().to_string());
                for item in list {
                    text(item);
                }
            }
            text(a.not_checked.as_deref().unwrap_or(""));
        }
        hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Why the assumptions are not approved, if they are not.
    pub fn not_approved(&self, kind: DeviceKind) -> Option<String> {
        let word = kind.word();
        let run = format!("the user runs `cargo xtask device-docs --approve {word}`");
        match (&self.approved, &self.approved_digest) {
            (Some(_), Some(digest)) if *digest == self.digest(kind) => None,
            (Some(date), Some(_)) => Some(format!(
                "{word}: the assumptions have changed since they were approved on {date}: \
                 not approved until {run}"
            )),
            _ => Some(format!(
                "{word}: the assumptions are not approved until {run}"
            )),
        }
    }
}

impl Assumption {
    fn problems(&self, refs: &References<'_>) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(why) = empty(&self.id, &self.text) {
            out.push(format!("its text {why}"));
        }
        if self.source.is_empty() {
            out.push("has no `source`".to_owned());
        }
        out.extend(self.source.iter().filter_map(|s| source_problem(s, refs)));
        out.extend(
            self.checked_by
                .iter()
                .filter_map(|c| check_problem(c, refs)),
        );
        match (&self.not_checked, self.checked_by.is_empty()) {
            (None, true) => {
                out.push("has no `checked_by`: say why in `not_checked`".to_owned());
            }
            (Some(_), false) => {
                out.push("has both `checked_by` and `not_checked`".to_owned());
            }
            (Some(why), true) => {
                if let Some(problem) = empty("", why) {
                    out.push(format!("its `not_checked` {problem}"));
                }
            }
            (None, false) => {}
        }
        out
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// What is wrong with a source, of an assumption or of a hazard (Goal 23).
pub fn source_problem(source: &str, refs: &References<'_>) -> Option<String> {
    if let Some((prefix, what)) = source.split_once(':') {
        return if !matches!(prefix, "manual" | "bench") {
            Some(format!(
                "source `{source}`: `{prefix}:` is not `manual:` or `bench:`"
            ))
        } else if what.trim().is_empty() {
            Some(format!("source `{source}`: does not say which"))
        } else {
            None
        };
    }
    if source.strip_prefix('D').is_some_and(is_number) {
        let there = refs.decision(source).is_some();
        return (!there).then(|| format!("source `{source}`: not in docs/decisions.md"));
    }
    if source.strip_prefix("goal-").is_some_and(is_number) {
        let there = refs.goal(source).is_some();
        return (!there).then(|| format!("source `{source}`: not in docs/goals/"));
    }
    Some(format!(
        "source `{source}`: not a decision (`D43`), a goal (`goal-04`), `manual: …`, or `bench: …`"
    ))
}

fn check_problem(check: &str, refs: &References<'_>) -> Option<String> {
    if let Some(name) = check.strip_prefix("scenario: ") {
        let there = refs.scenarios.contains(&name);
        return (!there).then(|| format!("checked by `{check}`: the kind has no such scenario"));
    }
    let Some((file, name)) = check
        .strip_prefix("test: ")
        .and_then(|test| test.split_once("::"))
    else {
        return Some(format!(
            "checked by `{check}`: not `test: <file>::<name>` or `scenario: <name>`"
        ));
    };
    let Some(text) = (refs.file)(file) else {
        return Some(format!("checked by `{check}`: there is no file {file}"));
    };
    (!has_test(&text, name)).then(|| format!("checked by `{check}`: {file} has no test `{name}`"))
}

/// `text` has `fn name`, marked as a test.
fn has_test(text: &str, name: &str) -> bool {
    let head = format!("fn {name}(");
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines.iter().enumerate().any(|(n, line)| {
        line.starts_with(&head)
            && lines
                .iter()
                .take(n)
                .rev()
                .take_while(|l| l.starts_with("#[") || l.starts_with("//"))
                .any(|l| *l == "#[test]")
    })
}

/// The authored file `text` with its assumptions approved on `date`: only
/// the two approval keys differ, and every comment stays.
pub fn approve(kind: DeviceKind, text: &str, date: &str) -> Result<String, String> {
    let authored = parse_authored(text)?;
    let digest = authored.digest(kind);
    let key_of = |line: &str| line.split_once('=').map(|(key, _)| key.trim().to_owned());
    let mut out = String::new();
    let mut in_head = true;
    let mut written = false;
    for line in text.lines() {
        in_head &= !line.trim_start().starts_with('[');
        let key = if in_head { key_of(line) } else { None };
        if key.as_deref().is_some_and(|k| k == APPROVED || k == DIGEST) {
            continue;
        }
        out.push_str(line);
        out.push('\n');
        if key.as_deref() == Some("format") && !written {
            written = true;
            out.push_str(&format!(
                "{APPROVED} = \"{date}\"\n{DIGEST} = \"{digest}\"\n"
            ));
        }
    }
    // The file was edited as text, to keep its comments: read it back.
    let expected = Authored {
        approved: Some(date.to_owned()),
        approved_digest: Some(digest),
        ..authored
    };
    if parse_authored(&out).as_ref() == Ok(&expected) {
        Ok(out)
    } else {
        Err("cannot place the approval: put `format = 1` on a line of its own at the top".into())
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::parse_scenarios;

    const MFC: &str = include_str!("../../../docs/devices/mfc.toml");

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The problems of an MFC's authored file, against this repository.
    fn problems(text: &str) -> Vec<String> {
        let kind = DeviceKind::Mfc;
        let read = |file: &str| std::fs::read_to_string(root().join(file)).ok();
        let goals: Vec<Goal> = std::fs::read_dir(root().join("docs/goals"))
            .unwrap()
            .map(|e| Goal::new(e.unwrap().file_name().into_string().unwrap(), ""))
            .collect();
        let scenarios =
            parse_scenarios(kind, &read("docs/devices/mfc.scenarios.toml").unwrap()).unwrap();
        let names: Vec<&str> = scenarios.iter().map(|s| s.name.as_str()).collect();
        parse_authored(text).unwrap().problems(
            &Facts::of(kind),
            &References {
                decisions: &read("docs/decisions.md").unwrap(),
                goals: &goals,
                scenarios: &names,
                file: &read,
            },
        )
    }

    /// The MFC's file with an assumption added.
    fn with(assumption: &str) -> Vec<String> {
        problems(&format!(
            "{MFC}\n[[assumption]]\nid = \"MFC-A99\"\nabout = \"wiring\"\n{assumption}\n"
        ))
    }

    #[test]
    fn the_mfcs_file_is_complete() {
        assert_eq!(problems(MFC), Vec::<String>::new());
    }

    #[test]
    fn an_entry_missing_gone_or_empty_is_named() {
        for (from, to, says) in [
            (
                "[fault.deviation]",
                "[fault.drift]",
                [
                    "mfc: fault `deviation` has no entry in docs/devices/mfc.toml",
                    "mfc: fault `drift` in docs/devices/mfc.toml: the kind has no such fault",
                ]
                .as_slice(),
            ),
            (
                "[reading.flow]",
                "[reading.flow]\ntext = \"Flow.\"\n[command.x]",
                &[
                    "mfc: command `x` in docs/devices/mfc.toml: the kind has no such command",
                    "mfc: reading `flow` in docs/devices/mfc.toml: its text only repeats the name",
                ],
            ),
            (
                "[state.idle]\n",
                "[state.idle]\ntext = \"… off …\"\n[key.y]\n",
                &[
                    "mfc: state `idle` in docs/devices/mfc.toml: its text says too little: \
                     write a sentence",
                    "mfc: key `y` in docs/devices/mfc.toml: the kind has no such key",
                ],
            ),
        ] {
            assert!(MFC.contains(from), "{from}");
            assert_eq!(problems(&MFC.replacen(from, to, 1)), says, "{to}");
        }
    }

    #[test]
    fn a_source_or_a_check_that_is_not_there_is_named() {
        let text = "text = \"The two wires are not swapped.\"\n";
        let good = "source = [\"D43\"]\nnot_checked = \"Nothing can see it.\"";
        assert_eq!(with(&format!("{text}{good}")), Vec::<String>::new());
        for (rest, says) in [
            ("not_checked = \"Nothing can see it.\"", "has no `source`"),
            (
                "source = [\"D999\"]\nnot_checked = \"Nothing can see it.\"",
                "source `D999`: not in docs/decisions.md",
            ),
            (
                "source = [\"goal-99\"]\nnot_checked = \"Nothing can see it.\"",
                "source `goal-99`: not in docs/goals/",
            ),
            (
                "source = [\"manual: \"]\nnot_checked = \"Nothing can see it.\"",
                "source `manual: `: does not say which",
            ),
            (
                "source = [\"I think\"]\nnot_checked = \"Nothing can see it.\"",
                "source `I think`: not a decision",
            ),
            (
                "source = [\"D43\"]",
                "has no `checked_by`: say why in `not_checked`",
            ),
            (
                "source = [\"D43\"]\nnot_checked = \"no\"",
                "its `not_checked` says too little",
            ),
            (
                "source = [\"D43\"]\nchecked_by = [\"scenario: settle\"]\n\
                 not_checked = \"Nothing can see it.\"",
                "has both `checked_by` and `not_checked`",
            ),
            (
                "source = [\"D43\"]\nchecked_by = [\"scenario: nope\"]",
                "checked by `scenario: nope`: the kind has no such scenario",
            ),
            (
                "source = [\"D43\"]\nchecked_by = [\"test: crates/nope.rs::a\"]",
                "there is no file crates/nope.rs",
            ),
            (
                "source = [\"D43\"]\nchecked_by = [\"test: crates/vc-device/src/mfc.rs::nope\"]",
                "crates/vc-device/src/mfc.rs has no test `nope`",
            ),
            (
                // There, and not a test.
                "source = [\"D43\"]\nchecked_by = [\"test: crates/vc-device/src/mfc.rs::within\"]",
                "has no test `within`",
            ),
            (
                "source = [\"D43\"]\nchecked_by = [\"by eye\"]",
                "checked by `by eye`: not `test: <file>::<name>`",
            ),
        ] {
            let found = with(&format!("{text}{rest}"));
            assert_eq!(found.len(), 1, "{rest}: {found:?}");
            assert!(
                found[0].starts_with("mfc: assumption `MFC-A99` in docs/devices/mfc.toml: ")
                    && found[0].contains(says),
                "{rest}: {found:?}"
            );
        }
    }

    #[test]
    fn an_id_is_the_kinds_and_used_once() {
        for (id, says) in [
            ("MFC-A1", "the id is used twice"),
            ("MFC-A099", "an id here is `MFC-A` and a number from 1"),
            ("RF-A1", "an id here is `MFC-A` and a number from 1"),
        ] {
            let found = problems(&format!(
                "{MFC}\n[[assumption]]\nid = \"{id}\"\nabout = \"wiring\"\n\
                 text = \"The two wires are not swapped.\"\nsource = [\"D43\"]\n\
                 not_checked = \"Nothing can see it.\"\n"
            ));
            assert!(found.len() == 1 && found[0].contains(says), "{found:?}");
        }
    }

    #[test]
    fn another_format_or_an_unknown_key_is_refused() {
        let other = MFC.replacen("format = 1", "format = 2", 1);
        assert!(parse_authored(&other).unwrap_err().contains("`format`"));
        let unknown = MFC.replacen("format = 1", "format = 1\nnote = \"x\"", 1);
        assert!(parse_authored(&unknown).unwrap_err().contains("note"));
    }

    #[test]
    fn the_digest_is_of_what_the_assumptions_say() {
        let digest = |text: &str| parse_authored(text).unwrap().digest(DeviceKind::Mfc);
        let base = digest(MFC);
        assert_eq!(digest(&format!("# A comment.\n{MFC}\n\n")), base);
        assert_eq!(
            digest(&MFC.replacen("summary = \"", "summary = \"X ", 1)),
            base
        );
        let at = MFC.find("[[assumption]]").unwrap();
        let (head, assumptions) = MFC.split_at(at);
        for (from, to) in [
            ("text = \"", "text = \"Not so: "),
            ("source = [", "source = [\"D21\", "),
            ("about = \"hardware\"", "about = \"process\""),
        ] {
            assert!(assumptions.contains(from), "{from}");
            let changed = format!("{head}{}", assumptions.replacen(from, to, 1));
            assert_ne!(digest(&changed), base, "{from}");
        }
        assert_ne!(parse_authored(MFC).unwrap().digest(DeviceKind::Valve), base);
    }

    #[test]
    fn approval_holds_until_an_assumption_changes() {
        let kind = DeviceKind::Mfc;
        // Whether or not the file in the repository is approved.
        let bare: String = MFC
            .lines()
            .filter(|l| !l.starts_with(APPROVED))
            .map(|l| format!("{l}\n"))
            .collect();
        let why = |text: &str| parse_authored(text).unwrap().not_approved(kind);
        assert!(why(&bare).unwrap().contains("are not approved until"));

        let first = approve(kind, &bare, "2026-01-02").unwrap();
        assert_eq!(why(&first), None);
        // Two lines more, and every other line as it was.
        let kept: Vec<&str> = first.lines().filter(|l| !l.starts_with(APPROVED)).collect();
        assert_eq!(kept, bare.lines().collect::<Vec<_>>());
        assert_eq!(first.lines().count(), bare.lines().count() + 2);

        let changed = first.replacen("[[assumption]]", "[[assumption]]\n# note", 1);
        assert_eq!(why(&changed), None, "a comment is not an assumption");
        let at = first.find("[[assumption]]").unwrap();
        let (head, rest) = first.split_at(at);
        let changed = format!(
            "{head}{}",
            rest.replacen("text = \"", "text = \"Not so: ", 1)
        );
        assert!(why(&changed).unwrap().contains("approved on 2026-01-02"));
        // Approved again, the old keys are replaced.
        let again = approve(kind, &changed, "2026-03-04").unwrap();
        assert_eq!(why(&again), None);
        assert_eq!(again.lines().count(), first.lines().count());
    }

    #[test]
    fn approval_that_cannot_be_placed_is_refused() {
        let odd = MFC.replacen("format = 1", "\"format\" = 1", 1);
        assert!(approve(DeviceKind::Mfc, &odd, "2026-01-02").is_err());
    }
}
