//! A tool folder's `trials.toml` (Goal 23, D222): its hazards, where each
//! behavior is tried from, the values of the faults that take one, what is not
//! tried and why, and the cases written by hand.
//!
//! This reads the file and checks its shape. That a name in it is there, and
//! that nothing is missing, is checked by `vc-trials`, which knows the
//! simulator's parts. No application reads the file.

use serde::Deserialize;

use crate::Error;

/// The name of the file in a tool folder.
pub const TRIALS_FILE: &str = "trials.toml";

/// The format this release reads.
pub const TRIALS_FORMAT: u32 = 1;

/// A reason of fewer words says nothing.
const FEW_WORDS: usize = 3;

/// All of a kind, where a line names what it is on.
pub const ALL: &str = "*";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrialsDef {
    pub hazards: Vec<HazardDef>,
    pub trials: Vec<TrialDef>,
    pub faults: Vec<FaultValues>,
    pub untried: Vec<UntriedDef>,
    pub cases: Vec<CaseDef>,
    pub unseen: Vec<UnseenDef>,
}

/// A hazard that no line can stand for, since the simulator has no part for
/// it: the document says so, and nothing is run for it.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UnseenDef {
    pub title: String,
    pub why: String,
}

/// What must not hold, whatever is run and whatever is broken.
#[derive(Clone, Debug, PartialEq)]
pub struct HazardDef {
    /// Kept for good, and never used again: `RIE-H1`.
    pub id: String,
    pub title: String,
    /// All of these at once.
    pub when: Vec<WhenDef>,
    /// And at least one of these, where there are any.
    pub any: Vec<WhenDef>,
    /// How long they may hold together: 0 for never.
    pub for_ms: u64,
    /// Decisions, goals, manuals: as a device document's sources.
    pub source: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WhenDef {
    /// A true value of the plant, `chamber.tmp.speed`, above `above` and
    /// below `below`; at least one is given.
    Actual {
        path: String,
        above: Option<f64>,
        below: Option<f64>,
    },
    /// What the tool drives a device's output to, for one that nothing
    /// simulates.
    Output { device: String, on: bool },
}

/// Where a behavior is tried from, and on which recipe.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TrialDef {
    pub behavior: String,
    pub recipe: Option<String>,
    /// Run before it, in order, each to success.
    #[serde(default)]
    pub from: Vec<String>,
    /// How long it may run, and how long it is watched after, in place of the
    /// rule's.
    pub allowed_s: Option<u32>,
    pub dwell_s: Option<u32>,
}

/// The values a fault is tried at.
#[derive(Clone, Debug, PartialEq)]
pub struct FaultValues {
    /// Devices or signals, or [`ALL`] that take it. A line that names one
    /// comes before a line for all.
    pub on: Vec<String>,
    pub fault: String,
    pub values: Vec<f64>,
}

/// What is not tried, and why: a behavior, or a fault on what `on` names.
#[derive(Clone, Debug, PartialEq)]
pub struct UntriedDef {
    pub what: Untried,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Untried {
    Behavior(String),
    Fault { on: Vec<String>, fault: String },
}

/// One run written by hand, for faults that only show together.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CaseDef {
    /// One word, for its id: `dead_gauge_and_leak`.
    pub name: String,
    pub title: String,
    pub behavior: String,
    pub recipe: Option<String>,
    #[serde(default)]
    pub from: Vec<String>,
    pub faults: Vec<CaseFault>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CaseFault {
    pub on: String,
    pub fault: String,
    pub value: Option<f64>,
    pub at: CaseAt,
}

/// When a fault of a case is set.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum CaseAt {
    /// `before` or `after`.
    End(String),
    Node(NodeAt),
}

/// A node by its title, since its number moves when the tree is edited.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct NodeAt {
    pub node: String,
    /// Of a recipe, from 1.
    pub step: Option<u8>,
    /// 10, 50, or 90 % of the time it takes; its start without.
    pub pct: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    format: u32,
    #[serde(default)]
    hazard: Vec<RawHazard>,
    #[serde(default)]
    trial: Vec<TrialDef>,
    #[serde(default)]
    fault: Vec<RawFault>,
    #[serde(default)]
    untried: Vec<RawUntried>,
    #[serde(default)]
    case: Vec<CaseDef>,
    #[serde(default)]
    unseen: Vec<UnseenDef>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHazard {
    id: String,
    title: String,
    #[serde(default)]
    when: Vec<RawWhen>,
    any: Option<Vec<RawWhen>>,
    for_ms: Option<u64>,
    #[serde(default)]
    source: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWhen {
    actual: Option<String>,
    above: Option<f64>,
    below: Option<f64>,
    output: Option<String>,
    on: Option<bool>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMore {
    One(String),
    More(Vec<String>),
}

impl OneOrMore {
    fn list(self) -> Vec<String> {
        match self {
            OneOrMore::One(one) => vec![one],
            OneOrMore::More(all) => all,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFault {
    on: OneOrMore,
    fault: String,
    values: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawUntried {
    behavior: Option<String>,
    on: Option<OneOrMore>,
    fault: Option<String>,
    why: String,
}

/// Read a `trials.toml`; `file` is what to call it in the message.
pub fn parse_trials(file: &str, text: &str) -> Result<TrialsDef, Error> {
    let err = |problem: String| Error::Trials {
        file: file.to_owned(),
        problem,
    };
    // The whole message: it has the line.
    let raw: Raw = toml::from_str(text).map_err(|e| err(e.to_string().trim_end().to_owned()))?;
    if raw.format != TRIALS_FORMAT {
        return Err(err(format!(
            "format {} is not read by this release, which reads format {TRIALS_FORMAT}",
            raw.format
        )));
    }
    let mut out = TrialsDef {
        trials: raw.trial,
        cases: raw.case,
        unseen: raw.unseen,
        ..TrialsDef::default()
    };
    for h in raw.hazard {
        let id = h.id.clone();
        if out.hazards.iter().any(|other| other.id == id) {
            return Err(err(format!("hazard `{id}` is there twice")));
        }
        let hazard = hazard(h).map_err(|p| err(format!("hazard `{id}`: {p}")))?;
        out.hazards.push(hazard);
    }
    for f in raw.fault {
        let on = f.on.list();
        let name = format!("fault `{}` on `{}`", f.fault, on.join("`, `"));
        if on.is_empty() || f.values.is_empty() {
            return Err(err(format!("{name}: `on` and `values` each need one")));
        }
        out.faults.push(FaultValues {
            on,
            fault: f.fault,
            values: f.values,
        });
    }
    for u in raw.untried {
        let what = match (u.behavior, u.on, u.fault) {
            (Some(behavior), None, None) => Untried::Behavior(behavior),
            (None, Some(on), Some(fault)) => Untried::Fault {
                on: on.list(),
                fault,
            },
            _ => {
                return Err(err(
                    "an `untried` names a `behavior`, or a `fault` and what it is `on`".to_owned(),
                ));
            }
        };
        if u.why.split_whitespace().count() < FEW_WORDS {
            return Err(err(format!("untried: `{}` says too little", u.why)));
        }
        out.untried.push(UntriedDef { what, why: u.why });
    }
    for u in &out.unseen {
        for text in [&u.title, &u.why] {
            if text.split_whitespace().count() < FEW_WORDS {
                return Err(err(format!("unseen: `{text}` says too little")));
            }
        }
    }
    for (n, case) in out.cases.iter().enumerate() {
        let name = &case.name;
        if !valid_case_name(name) {
            return Err(err(format!(
                "case `{name}`: a name is lower-case letters, digits, and `_`"
            )));
        }
        if out.cases[..n].iter().any(|c| c.name == *name) {
            return Err(err(format!("case `{name}` is there twice")));
        }
        if case.faults.is_empty() {
            return Err(err(format!("case `{name}`: it sets no fault")));
        }
        for fault in &case.faults {
            let ok = match &fault.at {
                CaseAt::End(word) => matches!(word.as_str(), "before" | "after"),
                CaseAt::Node(node) => {
                    node.step != Some(0) && matches!(node.pct, None | Some(10 | 50 | 90))
                }
            };
            if !ok {
                return Err(err(format!(
                    "case `{name}`: `at` is \"before\", \"after\", or {{ node = \"<its title>\" }} \
                     with a `step` from 1 and a `pct` of 10, 50, or 90"
                )));
            }
        }
    }
    Ok(out)
}

fn hazard(h: RawHazard) -> Result<HazardDef, String> {
    let (head, number) = h.id.rsplit_once("-H").unwrap_or_default();
    let upper = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit();
    if head.is_empty()
        || !head.chars().all(upper)
        || number.is_empty()
        || !number.chars().all(|c| c.is_ascii_digit())
    {
        return Err("an id is like `RIE-H1`".to_owned());
    }
    if h.title.split_whitespace().count() < FEW_WORDS {
        return Err("its `title` says too little".to_owned());
    }
    if h.source.is_empty() {
        return Err("has no `source`".to_owned());
    }
    let Some(for_ms) = h.for_ms else {
        return Err("has no `for_ms`: how long it may hold, 0 for never".to_owned());
    };
    if h.when.is_empty() {
        return Err("`when` is empty".to_owned());
    }
    if h.any.as_ref().is_some_and(|any| any.len() < 2) {
        return Err("`any` needs two or more: one alone goes in `when`".to_owned());
    }
    Ok(HazardDef {
        id: h.id,
        title: h.title,
        when: conditions(h.when)?,
        any: conditions(h.any.unwrap_or_default())?,
        for_ms,
        source: h.source,
    })
}

fn conditions(all: Vec<RawWhen>) -> Result<Vec<WhenDef>, String> {
    let mut out = Vec::new();
    for w in all {
        out.push(match (w.actual, w.output) {
            (Some(path), None) => {
                if w.on.is_some() {
                    return Err(format!("`{path}`: `on` goes with an `output`"));
                }
                match (w.above, w.below) {
                    (None, None) => {
                        return Err(format!("`{path}`: give `above`, `below`, or both"));
                    }
                    (Some(a), Some(b)) if a >= b => {
                        return Err(format!("`{path}`: `above` must be less than `below`"));
                    }
                    _ => {}
                }
                WhenDef::Actual {
                    path,
                    above: w.above,
                    below: w.below,
                }
            }
            (None, Some(device)) => {
                if w.above.is_some() || w.below.is_some() {
                    return Err(format!("`{device}`: an `output` is `on`, true or false"));
                }
                let Some(on) = w.on else {
                    return Err(format!("`{device}`: say `on`, true or false"));
                };
                WhenDef::Output { device, on }
            }
            _ => return Err("each condition names an `actual` or an `output`".to_owned()),
        });
    }
    Ok(out)
}

fn valid_case_name(name: &str) -> bool {
    let word = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    !name.is_empty() && name.chars().all(word)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAZARD: &str = "[[hazard]]\nid = \"T-H1\"\ntitle = \"The turbo meets the air\"\n\
        when = [{ actual = \"chamber.tmp.speed\", above = 0.5 }]\nfor_ms = 0\n\
        source = [\"D89\"]\n";

    fn problem(text: &str) -> String {
        let text = format!("format = 1\n{text}");
        parse_trials("trials.toml", &text).unwrap_err().to_string()
    }

    #[test]
    fn a_whole_file_is_read() {
        let text = format!(
            "format = 1\n{HAZARD}\
             [[trial]]\nbehavior = \"chamber.vent\"\nfrom = [\"chamber.pump_down\"]\n\
             [[fault]]\non = \"*\"\nfault = \"leak\"\nvalues = [1.0, 5.0]\n\
             [[untried]]\non = [\"a.b\", \"a.c\"]\nfault = \"slow\"\nwhy = \"it has no switch\"\n\
             [[untried]]\nbehavior = \"tool.prepare\"\nwhy = \"it only runs others\"\n\
             [[case]]\nname = \"two\"\ntitle = \"Both\"\nbehavior = \"chamber.vent\"\n\
             faults = [{{ on = \"a.b\", fault = \"dead\", at = \"after\" }},\n\
             {{ on = \"a.b\", fault = \"leak\", value = 5.0, at = {{ node = \"Wait\", step = 2, \
             pct = 50 }} }}]\n"
        );
        let def = parse_trials("trials.toml", &text).unwrap();
        assert_eq!(def.hazards[0].id, "T-H1");
        assert!(def.hazards[0].any.is_empty());
        let any =
            "any = [{ output = \"a.b\", on = true }, { output = \"a.c\", on = false }]\nfor_ms";
        let text = format!("format = 1\n{}", HAZARD.replacen("for_ms", any, 1));
        let two = parse_trials("trials.toml", &text).unwrap();
        assert_eq!(
            (two.hazards[0].when.len(), two.hazards[0].any.len()),
            (1, 2)
        );
        assert_eq!(def.faults[0].on, [ALL]);
        assert_eq!(def.untried.len(), 2);
        let CaseAt::Node(at) = &def.cases[0].faults[1].at else {
            panic!("{def:?}");
        };
        assert_eq!((at.step, at.pct), (Some(2), Some(50)));
    }

    #[test]
    fn each_thing_that_is_wrong_is_named() {
        let of = |from: &str, to: &str| {
            assert!(HAZARD.contains(from), "{from}");
            problem(&HAZARD.replacen(from, to, 1))
        };
        for (text, wanted) in [
            (of("for_ms = 0\n", ""), "`T-H1`: has no `for_ms`"),
            (of("[\"D89\"]", "[]"), "`T-H1`: has no `source`"),
            (
                of("for_ms", "any = [{ output = \"a.b\", on = true }]\nfor_ms"),
                "`T-H1`: `any` needs two or more",
            ),
            (of("T-H1", "turbo"), "an id is like `RIE-H1`"),
            (of("above = 0.5", "on = true"), "`on` goes with an `output`"),
            (of(", above = 0.5", ""), "give `above`, `below`, or both"),
            (
                of("above = 0.5", "above = 2, below = 1"),
                "less than `below`",
            ),
            (
                of(
                    "actual = \"chamber.tmp.speed\", above = 0.5",
                    "output = \"a.b\"",
                ),
                "say `on`",
            ),
            (
                of("title = \"The turbo meets the air\"", "title = \"Turbo\""),
                "says too little",
            ),
            (of("for_ms", "for_s"), "unknown field `for_s`"),
            (
                problem(&format!("{HAZARD}{HAZARD}")),
                "`T-H1` is there twice",
            ),
            (
                problem("[[untried]]\nfault = \"slow\"\nwhy = \"it has no switch\"\n"),
                "a `fault` and what it is `on`",
            ),
            (
                problem("[[unseen]]\ntitle = \"The gate shuts on the arm\"\nwhy = \"no\"\n"),
                "unseen: `no` says too little",
            ),
            (
                problem("[[untried]]\nbehavior = \"a.b\"\nwhy = \"no\"\n"),
                "`no` says too little",
            ),
            (
                problem(
                    "[[case]]\nname = \"c\"\ntitle = \"C\"\nbehavior = \"a.b\"\n\
                     faults = [{ on = \"a.b\", fault = \"dead\", at = \"later\" }]\n",
                ),
                "`at` is \"before\", \"after\", or",
            ),
        ] {
            assert!(text.contains(wanted), "{wanted:?} is not in: {text}");
        }
        let other = parse_trials("trials.toml", "format = 2\n").unwrap_err();
        assert!(other.to_string().contains("format 2 is not read"));
    }
}
