//! What the user approved (D225): the day, a digest of what is authored, and
//! the class of every trial. The file is written by `cargo xtask trials
//! --approve`, which only the user runs, and by nothing else.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use blake2::{Blake2s256, Digest};
use serde::Deserialize;
use vc_config::TrialsDef;

use crate::authored::authored_lines;
use crate::{Bench, Class, Results};

const FORMAT: u32 = 1;

/// A digest of everything the user approves in a tool's files: of what each
/// line says, and not of its place in the file or a comment.
pub fn digest(bench: &Bench, def: &TrialsDef) -> String {
    let mut hash = Blake2s256::new();
    // Each line with its length, so that no two run together.
    for line in authored_lines(bench, def) {
        hash.update((line.len() as u64).to_le_bytes());
        hash.update(line.as_bytes());
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// `docs/trials/<tool>.approved`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Approved {
    format: u32,
    /// The day.
    pub approved: String,
    digest: String,
    #[serde(default)]
    behavior: Vec<BehaviorThen>,
    /// The class of each case written by hand.
    #[serde(default)]
    cases: BTreeMap<String, char>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct BehaviorThen {
    name: String,
    /// The class of the run with no fault.
    reference: char,
    points: Vec<String>,
    /// By the fault: the cell's class, and a letter for each point.
    #[serde(default)]
    cells: BTreeMap<String, String>,
}

/// One thing that is not as it was approved.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// In words, from what to what.
    pub text: String,
    /// A cell that was run, where it is one.
    pub cell: Option<ChangedCell>,
    /// The behavior's place in [`Results`], where it is its run with no fault.
    pub reference: Option<usize>,
    /// Only that a behavior's points are others: no class has moved by it.
    pub points_only: bool,
}

/// A cell's place in [`Results`], and the point to look at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChangedCell {
    pub behavior: usize,
    pub cell: usize,
    pub point: usize,
}

impl Change {
    fn new(text: String) -> Self {
        Self {
            text,
            cell: None,
            reference: None,
            points_only: false,
        }
    }
}

/// How a tool stands against its approval.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    Never,
    /// Whole and unchanged since that day.
    Approved(String),
    /// Something has changed since that day.
    Changed(String),
}

impl Approved {
    pub fn parse(file: &str, text: &str) -> Result<Self, String> {
        let read: Self = toml::from_str(text).map_err(|e| format!("{file}: {e}"))?;
        let letters = read.behavior.iter().flat_map(|b| {
            let cells = b.cells.values().flat_map(|c| c.chars());
            cells.filter(|c| *c != ' ').chain([b.reference])
        });
        let mut letters = letters.chain(read.cases.values().copied());
        if read.format != FORMAT {
            return Err(format!("{file}: format {} is not read", read.format));
        }
        match letters.find(|c| Class::of_letter(*c).is_none()) {
            Some(letter) => Err(format!("{file}: `{letter}` is no class")),
            None => Ok(read),
        }
    }

    /// `results` approved on `day`.
    pub fn of(digest: &str, results: &Results, day: &str) -> Self {
        let behavior = results.behaviors.iter().map(|b| BehaviorThen {
            name: b.name.clone(),
            reference: b.tried.seen.class().letter(),
            points: point_names(b),
            cells: b
                .cells
                .iter()
                .map(|c| (c.name.clone(), letters(c)))
                .collect(),
        });
        let cases = results.cases.iter();
        Self {
            format: FORMAT,
            approved: day.to_owned(),
            digest: digest.to_owned(),
            behavior: behavior.collect(),
            cases: cases.map(|c| (c.name.clone(), c.class.letter())).collect(),
        }
    }

    /// The file, for the tool called `tool`, approved with `--approve
    /// {approve}`.
    pub fn text(&self, tool: &str, approve: &str) -> String {
        let mut out = format!(
            "# What the user approved of the trials of `{tool}`. Written by `cargo xtask trials\n\
             # --approve {approve}`, which only the user runs, and by nothing else (D171, D225).\n\
             # A cell has its class, then a letter for each point:\n"
        );
        for class in Class::ALL {
            let _ = writeln!(out, "#   {}  {}", class.letter(), class.name());
        }
        let _ = writeln!(out, "format = {}", self.format);
        let _ = writeln!(out, "approved = {}", quoted(&self.approved));
        let _ = writeln!(out, "digest = {}", quoted(&self.digest));
        for b in &self.behavior {
            let _ = writeln!(out, "\n[[behavior]]\nname = {}", quoted(&b.name));
            let _ = writeln!(out, "reference = \"{}\"", b.reference);
            let points: Vec<String> = b.points.iter().map(|p| quoted(p)).collect();
            let _ = writeln!(out, "points = [{}]", points.join(", "));
            let _ = writeln!(out, "[behavior.cells]");
            for (cell, letters) in &b.cells {
                let _ = writeln!(out, "{} = {}", quoted(cell), quoted(letters));
            }
        }
        if !self.cases.is_empty() {
            let _ = writeln!(out, "\n[cases]");
        }
        for (case, class) in &self.cases {
            let _ = writeln!(out, "{} = \"{class}\"", quoted(case));
        }
        out
    }

    /// The authored lines are the ones approved.
    pub fn is_of(&self, digest: &str) -> bool {
        self.digest == digest
    }

    pub fn standing(&self, digest: &str, results: &Results) -> Standing {
        let day = self.approved.clone();
        match self.is_of(digest) && self.changes(results).is_empty() {
            true => Standing::Approved(day),
            false => Standing::Changed(day),
        }
    }

    /// This approval for the behaviors and the cases that `behavior` and
    /// `case` take by their names, for results of those alone.
    pub fn only(&self, behavior: impl Fn(&str) -> bool, case: impl Fn(&str) -> bool) -> Self {
        let mut part = self.clone();
        part.behavior.retain(|b| behavior(&b.name));
        part.cases.retain(|name, _| case(name));
        part
    }

    /// [`Self::compared`], in words.
    pub fn changes(&self, results: &Results) -> Vec<String> {
        let all = self.compared(results).into_iter();
        all.map(|change| change.text).collect()
    }

    /// Every class that is not as approved, each from what to what. Of a
    /// behavior whose points are others, that is said, and its cells are
    /// compared by their class alone. The runs with no fault come first: every
    /// trial is held against one.
    pub fn compared(&self, results: &Results) -> Vec<Change> {
        let mut out = Vec::new();
        for (place, b) in results.behaviors.iter().enumerate() {
            let name = &b.name;
            let Some(then) = self.behavior.iter().find(|t| t.name == *name) else {
                out.push(Change::new(format!(
                    "{name}: not there when this was approved"
                )));
                continue;
            };
            let now = b.tried.seen.class();
            if then.reference != now.letter() {
                let was = named(then.reference);
                let now = now.name();
                out.push(Change {
                    reference: Some(place),
                    ..Change::new(format!("{name}, with no fault: {was}, now {now}"))
                });
            }
            let points = point_names(b);
            let same_points = points == then.points;
            if !same_points {
                let text = format!(
                    "{name}: its points changed, {} then and {} now; its cells are compared by \
                     class alone",
                    then.points.len(),
                    points.len()
                );
                out.push(Change {
                    points_only: true,
                    ..Change::new(text)
                });
            }
            for (n, cell) in b.cells.iter().enumerate() {
                let changed = |text: String, point: usize| Change {
                    cell: Some(ChangedCell {
                        behavior: place,
                        cell: n,
                        point,
                    }),
                    ..Change::new(text)
                };
                let id = format!("{name} / {}", cell.name);
                let Some(was) = then.cells.get(&cell.name) else {
                    let class = cell.class().name();
                    let text = format!("{id}: a new cell, {class}");
                    out.push(changed(text, cell.worst_point()));
                    continue;
                };
                let (class_was, points_was) = was.split_once(' ').unwrap_or((was, ""));
                let class_was = class_was.chars().next().unwrap_or(' ');
                let mut at: Vec<(String, Vec<&str>)> = Vec::new();
                let mut first = None;
                if same_points {
                    let both = points.iter().zip(points_was.chars().zip(&cell.points));
                    let both = both.enumerate();
                    for (n, (point, (was, now))) in both.filter(|(_, (_, (w, n)))| *w != n.letter())
                    {
                        first.get_or_insert(n);
                        let moved = format!("{}, now {}", named(was), now.name());
                        match at.iter_mut().find(|(m, _)| *m == moved) {
                            Some((_, all)) => all.push(point),
                            None => at.push((moved, vec![point])),
                        }
                    }
                }
                let moved = class_was != cell.class().letter();
                if !moved && at.is_empty() {
                    continue;
                }
                let what = match moved {
                    true => format!("{}, now {}", named(class_was), cell.class().name()),
                    false => format!("still {}", cell.class().name()),
                };
                let at = at
                    .iter()
                    .map(|(m, all)| format!("; {m} at {}", all.join(", ")));
                let text = format!("{id}: {what}{}", at.collect::<String>());
                out.push(changed(text, first.unwrap_or(cell.worst_point())));
            }
            let gone = then.cells.keys();
            let gone = gone.filter(|c| !b.cells.iter().any(|cell| cell.name == **c));
            out.extend(gone.map(|c| Change::new(format!("{name} / {c}: no longer tried"))));
        }
        let gone = self.behavior.iter();
        let gone = gone.filter(|t| !results.behaviors.iter().any(|b| b.name == t.name));
        out.extend(gone.map(|t| Change::new(format!("{}: no longer tried", t.name))));
        for case in &results.cases {
            let now = case.class.name();
            match self.cases.get(&case.name) {
                Some(was) if *was == case.class.letter() => {}
                Some(was) => out.push(Change::new(format!(
                    "case {}: {}, now {now}",
                    case.name,
                    named(*was)
                ))),
                None => out.push(Change::new(format!(
                    "case {}: a new case, {now}",
                    case.name
                ))),
            }
        }
        let gone = self.cases.keys();
        let gone = gone.filter(|c| !results.cases.iter().any(|case| case.name == **c));
        out.extend(gone.map(|c| Change::new(format!("case {c}: no longer there"))));
        out.sort_by_key(|change| change.reference.is_none());
        out
    }
}

fn point_names(b: &crate::BehaviorResult) -> Vec<String> {
    let points = b.tried.reference.points.iter();
    points.map(|p| p.name.clone()).collect()
}

fn letters(cell: &crate::Cell) -> String {
    let points: String = cell.points.iter().map(|c| c.letter()).collect();
    format!("{} {points}", cell.class().letter())
}

fn named(letter: char) -> &'static str {
    Class::of_letter(letter).map_or("?", Class::name)
}

/// A name has no quote and no backslash in it: it is made of words, digits,
/// and a few signs.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace(['"', '\\'], ""))
}
