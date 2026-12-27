//! The sections of a device document, in the one order every kind has.
//! What is printed from facts has the authored line of each beside it;
//! what is recorded from scenarios and what is only authored have sections
//! of their own.

use std::collections::{BTreeMap, BTreeSet};

use vc_api::{DeviceKind, registry::Param};
use vc_config::{Direction, KeyDefault, KeyNeed, KeyType, KeyWhen, RangeEnd, SignalKind};

use crate::authored::{About, Assumption, Authored, Entry, References, authored_path};
use crate::facts::Facts;
use crate::markdown::{code, codes, line, number, table};
use crate::run::Runs;
use crate::scenario::{CYCLE_MS, scenarios_path};

/// A kind's document, whole.
pub fn document(facts: &Facts, runs: &Runs, authored: &Authored, refs: &References<'_>) -> String {
    let kind = facts.kind;
    let mut out = format!(
        "<!-- Built by `cargo xtask device-docs` from the code, {}, and {}. \
         Do not edit it: change those and build again. -->\n\n",
        authored_path(kind),
        scenarios_path(kind)
    );
    out.push_str(&sections(facts, Some(runs), Some(authored)));
    for section in [
        assumptions(authored, refs),
        list("What it does not do", &authored.does_not),
        list("For the tool builder", &authored.builder),
        decided(authored, refs),
    ] {
        out.push('\n');
        out.push_str(&section);
    }
    out
}

/// The headings under which two documents differ, each once, in order; the
/// text before the first heading is "the header".
pub fn changed_sections(old: &str, new: &str) -> Vec<String> {
    let split = |text: &str| {
        let mut out: Vec<(String, String)> = vec![("the header".to_owned(), String::new())];
        for line in text.lines() {
            match line.strip_prefix("## ").or(line.strip_prefix("### ")) {
                Some(heading) => out.push((heading.to_owned(), String::new())),
                None => {
                    if let Some((_, body)) = out.last_mut() {
                        body.push_str(line);
                        body.push('\n');
                    }
                }
            }
        }
        out
    };
    let (old, new) = (split(old), split(new));
    let mut out: Vec<String> = Vec::new();
    let only = |of: &[(String, String)], other: &[(String, String)], out: &mut Vec<String>| {
        for section in of {
            if !other.contains(section) && !out.contains(&section.0) {
                out.push(section.0.clone());
            }
        }
    };
    only(&new, &old, &mut out);
    only(&old, &new, &mut out);
    out
}

/// The document's built sections, as Markdown: from the facts, from the
/// runs of the kind's scenarios when it has them, and with the lines of its
/// authored file when it has one.
fn sections(facts: &Facts, runs: Option<&Runs>, authored: Option<&Authored>) -> String {
    let mut sections = vec![header(facts, authored)];
    sections.extend(authored.map(what_it_is));
    sections.extend([
        SAFETY.to_owned(),
        signals(facts, authored),
        keys(facts, authored),
        states(facts, runs, authored),
        commands(facts, authored),
        faults(facts, runs, authored),
        readings(facts, authored),
        interlocks(facts),
        behaviors(facts),
    ]);
    sections.extend(runs.map(scenarios));
    sections.join("\n")
}

const SAFETY: &str = "\
## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.
";

/// `rows` as a table, each named by its first cell's entry in `lines`: with
/// a last column for what the authored file says of it.
fn meant<'a>(
    head: &[&str],
    rows: Vec<(&'a str, Vec<String>)>,
    lines: Option<&'a BTreeMap<String, Entry>>,
) -> String {
    let Some(lines) = lines else {
        let rows: Vec<Vec<String>> = rows.into_iter().map(|(_, row)| row).collect();
        return table(head, &rows);
    };
    let rows: Vec<Vec<String>> = rows
        .into_iter()
        .map(|(name, mut row)| {
            row.push(lines.get(name).map_or_else(String::new, |e| line(&e.text)));
            row
        })
        .collect();
    table(&[head, &["Meaning"]].concat(), &rows)
}

pub(crate) fn title(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::TwoPosition => "Two-position device",
        DeviceKind::Valve => "Valve",
        DeviceKind::Gauge => "Gauge",
        DeviceKind::Mfc => "Mass flow controller (MFC)",
        DeviceKind::TurboPump => "Turbo pump",
        DeviceKind::RfGenerator => "RF generator",
        DeviceKind::ThrottleValve => "Throttle valve",
        DeviceKind::TemperatureController => "Temperature controller",
        DeviceKind::Contactor => "Contactor",
        DeviceKind::RfMatch => "RF match",
        DeviceKind::CryoPump => "Cryo pump",
        DeviceKind::GenevaIndexer => "Geneva indexer",
        DeviceKind::RotationDrive => "Rotation drive",
    }
}

fn header(f: &Facts, authored: Option<&Authored>) -> String {
    let mut rows = vec![
        vec![
            "In a device file".into(),
            code(&format!("type = \"{}\"", f.kind.word())),
        ],
        vec![
            "State machine".into(),
            format!("[{0}](../../{0})", f.source),
        ],
        vec!["VacuumCore".into(), env!("CARGO_PKG_VERSION").into()],
    ];
    if let Some(a) = authored {
        let approved = match (&a.approved, a.not_approved(f.kind)) {
            (Some(date), None) => format!("approved {date}"),
            (Some(date), Some(_)) => format!("**not approved**: changed since {date}"),
            (None, _) => "**not approved**".to_owned(),
        };
        rows.push(vec!["[Assumptions](#assumptions)".into(), approved]);
    }
    format!("# {}\n\n{}", title(f.kind), table(&["", ""], &rows))
}

fn what_it_is(a: &Authored) -> String {
    let mut out = format!(
        "## What it is\n\n{}\n\nIt stands for:\n\n",
        line(&a.summary)
    );
    for model in &a.models {
        out.push_str(&format!("- {}\n", line(model)));
    }
    out
}

fn list(title: &str, entries: &[Entry]) -> String {
    let mut out = format!("## {title}\n\n");
    for entry in entries {
        out.push_str(&format!("- {}\n", line(&entry.text)));
    }
    out
}

fn assumptions(a: &Authored, refs: &References<'_>) -> String {
    let row = |a: &Assumption| {
        let sources: Vec<String> = a.source.iter().map(|s| source_link(s, refs)).collect();
        let checked = match &a.not_checked {
            Some(why) => format!("**not checked.** {}", line(why)),
            None => {
                let checks: Vec<String> = a.checked_by.iter().map(|c| check_link(c)).collect();
                checks.join(", ")
            }
        };
        vec![a.id.clone(), line(&a.text), sources.join(", "), checked]
    };
    let mut out = String::from(
        "## Assumptions\n\nWhat it takes to be true and cannot see for itself. An id is kept for \
         good. One that is not\nchecked rests on the hardware, the wiring, or the process alone.\n",
    );
    for about in [
        About::Hardware,
        About::Wiring,
        About::Process,
        About::Software,
    ] {
        let rows: Vec<Vec<String>> = a
            .assumption
            .iter()
            .filter(|a| a.about == about)
            .map(row)
            .collect();
        if !rows.is_empty() {
            out.push_str(&format!(
                "\nAbout the {}:\n\n{}",
                about.word(),
                table(&["Id", "Assumption", "Source", "Checked by"], &rows)
            ));
        }
    }
    out
}

/// A decision or a goal as a link; a manual or a bench result as it is.
fn source_link(source: &str, refs: &References<'_>) -> String {
    match refs.goal(source) {
        Some(goal) => format!("[{source}](../goals/{})", goal.file),
        None if refs.decision(source).is_some() => format!("[{source}](../decisions.md)"),
        None => line(source),
    }
}

/// A scenario as a link to its timeline, a test as its name with a link to
/// its file.
fn check_link(check: &str) -> String {
    if let Some(name) = check.strip_prefix("scenario: ") {
        return format!("scenario [{}](#{name})", code(name));
    }
    match check
        .strip_prefix("test: ")
        .and_then(|t| t.split_once("::"))
    {
        Some((file, name)) => format!("test [{}](../../{file})", code(name)),
        None => line(check),
    }
}

/// The decisions and the goals the assumptions name, with their titles.
fn decided(a: &Authored, refs: &References<'_>) -> String {
    let named: BTreeSet<&str> = a
        .assumption
        .iter()
        .flat_map(|a| a.source.iter().map(String::as_str))
        .collect();
    let mut decisions: Vec<(u32, String)> = named
        .iter()
        .filter_map(|s| {
            let number = s.strip_prefix('D')?.parse().ok()?;
            Some((
                number,
                format!("- {}: {}\n", source_link(s, refs), refs.decision(s)?),
            ))
        })
        .collect();
    decisions.sort();
    let mut out = String::from("## Where it was decided\n\n");
    out.extend(decisions.into_iter().map(|(_, line)| line));
    for goal in named.iter().filter_map(|s| refs.goal(s)) {
        out.push_str(&format!("- [{}](../goals/{})\n", goal.title, goal.file));
    }
    out
}

/// Whether a file must have a key.
fn needed(need: KeyNeed, when: Option<KeyWhen>) -> String {
    let base = match need {
        KeyNeed::Required => "yes".to_owned(),
        KeyNeed::Or(other) => format!("this or {}", code(other)),
        KeyNeed::Optional | KeyNeed::Default(_) => "no".to_owned(),
    };
    match when {
        None => base,
        Some(when) => {
            let when = match when {
                KeyWhen::Given(key) => format!("with {}", code(key)),
                KeyWhen::Is(key, word) => format!("with {}", code(&format!("{key} = \"{word}\""))),
            };
            match need {
                KeyNeed::Required => format!("{when}; refused otherwise"),
                _ => format!("{base}; only {when}"),
            }
        }
    }
}

fn default(need: KeyNeed) -> String {
    let KeyNeed::Default(default) = need else {
        return String::new();
    };
    match default {
        KeyDefault::Ms(ms) => ms.to_string(),
        KeyDefault::Number(v) => number(v),
        KeyDefault::Flag(v) => v.to_string(),
        KeyDefault::Word(word) => code(&format!("\"{word}\"")),
        KeyDefault::ScaleUnit("") => "the unit its signals are scaled in, or none".to_owned(),
        KeyDefault::ScaleUnit(unit) => {
            format!("the unit its signals are scaled in, or {}", code(unit))
        }
    }
}

fn signals(f: &Facts, authored: Option<&Authored>) -> String {
    let rows: Vec<(&str, Vec<String>)> = f
        .keys
        .iter()
        .filter_map(|k| {
            let (KeyType::Signal(direction, kind) | KeyType::Signals(direction, kind)) = k.ty
            else {
                return None;
            };
            let row = vec![
                code(k.name),
                match direction {
                    Direction::Input => "input",
                    Direction::Output => "output",
                }
                .to_owned(),
                match kind {
                    SignalKind::Digital => "digital",
                    SignalKind::Analog => "analog",
                }
                .to_owned(),
                needed(k.need, k.when),
            ];
            Some((k.name, row))
        })
        .collect();
    format!(
        "## Signals\n\nEach is a key of the device file that names a signal of the bus file. \
         Input and output\nare as VacuumCore sees them. One signal belongs to one device.\n\n{}",
        meant(
            &["Key", "Direction", "Kind", "Required"],
            rows,
            authored.map(|a| &a.key)
        )
    )
}

fn keys(f: &Facts, authored: Option<&Authored>) -> String {
    let rows: Vec<(&str, Vec<String>)> = f
        .keys
        .iter()
        .filter_map(|k| {
            let ty = match k.ty {
                KeyType::Signal(..) | KeyType::Signals(..) => return None,
                KeyType::Whole => "a list of whole numbers".to_owned(),
                KeyType::Flag => "true or false".to_owned(),
                KeyType::Duration => "milliseconds".to_owned(),
                KeyType::Number => "number".to_owned(),
                KeyType::Unit => "unit".to_owned(),
                KeyType::Curve => "a sensor curve in `catalog/`".to_owned(),
                KeyType::Choice(words) => {
                    let words: Vec<String> =
                        words.iter().map(|w| code(&format!("\"{w}\""))).collect();
                    words.join(", ")
                }
                KeyType::Keys(names) => format!("a list of {}", codes(names.iter().copied())),
            };
            let row = vec![code(k.name), ty, needed(k.need, k.when), default(k.need)];
            Some((k.name, row))
        })
        .collect();
    let example = match &f.example {
        Some((file, text)) => {
            format!("From [{file}](../../{file}):\n\n```toml\n{text}```\n")
        }
        None => "No tool in the repository has one to show.\n".to_owned(),
    };
    format!(
        "## Device-file keys\n\nBeside the signals above, and the keys of every device: `name`, \
         `system`, `type`, and\n`[[device.interlock]]`.\n\n{}\n{example}",
        meant(
            &["Key", "Value", "Required", "Default"],
            rows,
            authored.map(|a| &a.key)
        )
    )
}

fn states(f: &Facts, runs: Option<&Runs>, authored: Option<&Authored>) -> String {
    let rows: Vec<(&str, Vec<String>)> = f
        .states
        .iter()
        .map(|s| (s.name, vec![code(s.name), yes_no(s.settled)]))
        .collect();
    let some_settled = f.states.iter().any(|s| s.settled);
    let about = match (some_settled, threshold_words(f)) {
        (false, Some(_)) => {
            "None is settled: an interlock's condition or a behavior compares its reading instead."
                .to_owned()
        }
        (true, Some(words)) => format!(
            "An interlock's condition or a behavior can require a settled state, or compare its \
             reading\n({words})."
        ),
        (_, None) => {
            let groups = groups(f);
            let last = match groups.as_slice() {
                [] => "and no other".to_owned(),
                groups => groups
                    .iter()
                    .map(|(name, states)| {
                        let states: Vec<String> = states.iter().map(|s| code(s)).collect();
                        format!("or {}, which is {}", code(name), states.join(" or "))
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            format!("An interlock's condition or a behavior can require a settled state, {last}.")
        }
    };
    format!(
        "## States\n\n{about}\n\n{}{}",
        meant(&["State", "Settled"], rows, authored.map(|a| &a.state)),
        runs.map_or_else(String::new, diagram)
    )
}

/// The first few scenarios, and how many more.
fn shown_by(names: &[String]) -> String {
    const FEW: usize = 3;
    let few = codes(names.iter().take(FEW).map(String::as_str));
    match names.len().saturating_sub(FEW) {
        0 => few,
        more => format!("{few}, and {more} more"),
    }
}

/// The transitions the scenarios show, drawn and listed.
fn diagram(runs: &Runs) -> String {
    let edges = runs.edges();
    let mut out = String::from("\n```mermaid\nstateDiagram-v2\n");
    for state in runs.initial() {
        out.push_str(&format!("    [*] --> {state}\n"));
    }
    for e in &edges {
        out.push_str(&format!("    {} --> {} : {}\n", e.from, e.to, e.on));
    }
    let rows: Vec<Vec<String>> = edges
        .iter()
        .map(|e| {
            vec![
                code(e.from),
                code(e.to),
                e.on.clone(),
                shown_by(&e.shown_by),
            ]
        })
        .collect();
    out.push_str(&format!(
        "```\n\nDrawn from the scenarios below. An edge that is not drawn is not shown by a \
         scenario; it is\nnot proved impossible. An edge names the command given or the input \
         that changed in the\ncycle the state changed, or \"time\" when neither did, and the \
         fault it leads to.\n\n{}",
        table(&["From", "To", "On", "Shown by"], &rows)
    ));
    out
}

fn yes_no(yes: bool) -> String {
    if yes { "yes" } else { "no" }.to_owned()
}

/// "0 to `full_scale`".
fn range(range: Option<(RangeEnd, RangeEnd)>) -> String {
    let end = |e| match e {
        RangeEnd::Zero => "0".to_owned(),
        RangeEnd::FullTravel => "100".to_owned(),
        RangeEnd::One => "1".to_owned(),
        RangeEnd::Top(key) => format!("the top of the scale of {}", code(key)),
        RangeEnd::Count(key) => format!("how many {} there are", code(key)),
        RangeEnd::Coldest => {
            format!(
                "the coldest its `curve` has, or {} K",
                vc_config::MIN_KELVIN
            )
        }
        RangeEnd::Warmest => format!("the warmest, or {} K", vc_config::MAX_KELVIN),
        RangeEnd::Key(key) => code(key),
    };
    range.map_or_else(String::new, |(low, high)| {
        format!("{} to {}", end(low), end(high))
    })
}

fn commands(f: &Facts, authored: Option<&Authored>) -> String {
    if f.commands.is_empty() {
        return "## Commands\n\nNone: it only reads.\n".to_owned();
    }
    let rows: Vec<(&str, Vec<String>)> = f
        .commands
        .iter()
        .map(|c| {
            let id = c.spec.id.as_str();
            let value = match c.spec.param {
                None => String::new(),
                Some(Param::Number) => {
                    let place = f.value_places.iter().find(|p| p.command == Some(id));
                    range(place.and_then(|p| p.range))
                }
            };
            let row = vec![
                code(id),
                c.spec.label.to_owned(),
                value,
                c.spec.default_level.label().to_owned(),
            ];
            (id, row)
        })
        .collect();
    let mut out = format!(
        "## Commands\n\nThe level is the lowest that may send it when `access.toml` says nothing \
         about it.\n\n{}\n### What each state refuses\n",
        meant(
            &["Command", "Button", "Value", "Level"],
            rows,
            authored.map(|a| &a.command)
        )
    );
    let mut head = vec!["State".to_owned()];
    head.extend(f.commands.iter().map(|c| code(c.spec.id.as_str())));
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    for refusals in &f.refusals {
        if let Some(when) = refusals.when {
            out.push_str(&format!("\n{when}:\n"));
        }
        let rows: Vec<Vec<String>> = refusals
            .rows
            .iter()
            .map(|(state, row)| {
                let mut cells = vec![code(state)];
                cells.extend(row.iter().map(|r| match r {
                    None => "accepted".to_owned(),
                    Some(why) => format!("refused: \"{why}\""),
                }));
                cells
            })
            .collect();
        out.push_str(&format!("\n{}", table(&head, &rows)));
    }
    for c in &f.commands {
        if let Some(why) = c.not_a_number {
            out.push_str(&format!(
                "\nA value of {} that is not a finite number is refused: \"{why}\".\n",
                code(c.spec.id.as_str())
            ));
        }
    }
    out
}

fn faults(f: &Facts, runs: Option<&Runs>, authored: Option<&Authored>) -> String {
    if f.faults.is_empty() {
        return "## Faults\n\nNone: it has no state that needs a Reset.\n".to_owned();
    }
    let rows = f.faults.iter().map(|n| (*n, vec![code(n)])).collect();
    format!(
        "## Faults\n\nEach takes the device to `fault`.\n\n{}{}",
        meant(&["Fault"], rows, authored.map(|a| &a.fault)),
        runs.map_or_else(String::new, reactions)
    )
}

/// What each fault leaves on the outputs.
fn reactions(runs: &Runs) -> String {
    let words: Vec<String> = runs.reactions.first().map_or_else(Vec::new, |r| {
        r.outputs
            .iter()
            .map(|(word, ..)| match word {
                Some(word) => code(&format!("on_fault = \"{word}\"")),
                None => "Outputs".to_owned(),
            })
            .collect()
    });
    let rows: Vec<Vec<String>> = runs
        .reactions
        .iter()
        .map(|r| {
            // The outputs depend on how the scenario's device is set up.
            let shown = runs.timelines.iter().find(|t| t.name == r.scenario);
            let names = shown.map_or(&[][..], |t| &t.outputs[..]);
            let mut row = vec![code(r.fault), r.on.clone()];
            row.extend(r.outputs.iter().map(|(_, before, after)| {
                let each: Vec<String> = names
                    .iter()
                    .zip(before.iter().zip(after))
                    .map(|(name, (before, after))| format!("{} {after}, was {before}", code(name)))
                    .collect();
                each.join("; ")
            }));
            row.push(code(&r.scenario));
            row
        })
        .collect();
    let mut head = vec!["Fault", "On"];
    head.extend(words.iter().map(String::as_str));
    head.push("Scenario");
    let mut shown = runs.reactions.iter().flat_map(|r| &r.outputs);
    let each = if shown.any(|(word, ..)| word.is_some()) {
        ", run with each `on_fault`"
    } else {
        ""
    };
    format!(
        "\nWhat each leaves on the outputs, from the scenario named{each}:\n\n{}",
        table(&head, &rows)
    )
}

fn scenarios(runs: &Runs) -> String {
    let mut out = format!(
        "## Scenarios\n\nEach is run through the state machine alone, every {CYCLE_MS} ms of \
         bus time: no bus, no\nsimulator, and none of the scaling and interlocks the cyclic task \
         adds. There is a row for\neach cycle in which something changed, and one for the last. \
         The inputs start at 0, or off,\nand valid.\n"
    );
    for t in &runs.timelines {
        out.push_str(&format!("\n### `{}`\n\n{}.\n", t.name, t.title));
        if !t.changes.is_empty() {
            let with: Vec<String> = t
                .changes
                .iter()
                .map(|(k, v)| match v.as_str() {
                    "true" => format!("with {}", code(k)),
                    "false" => format!("without {}", code(k)),
                    _ => format!("with {}", code(&format!("{k} = {v}"))),
                })
                .collect();
            let mut with = with.join(", ");
            if let Some(first) = with.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            out.push_str(&format!("\n{with}.\n"));
        }
        let outputs: Vec<String> = t
            .outputs
            .iter()
            .map(|o| format!("{} out", code(o)))
            .chain(t.readings.iter().map(|r| format!("{} read", code(r))))
            .collect();
        let mut head = vec!["t (ms)", "Input", "Command", "State"];
        head.extend(outputs.iter().map(String::as_str));
        head.push("Fault");
        let rows: Vec<Vec<String>> = t
            .rows
            .iter()
            .map(|r| {
                let mut row = vec![
                    r.t_ms.to_string(),
                    r.input.clone(),
                    r.command.clone(),
                    code(r.state),
                ];
                row.extend(r.outputs.iter().cloned());
                row.extend(r.readings.iter().cloned());
                row.push(r.fault.map_or_else(String::new, code));
                row
            })
            .collect();
        out.push_str(&format!("\n{}", table(&head, &rows)));
    }
    out
}

fn readings(f: &Facts, authored: Option<&Authored>) -> String {
    if f.readings.is_empty() {
        return "## Readings\n\nNone.\n".to_owned();
    }
    let rows: Vec<(&str, Vec<String>)> = f
        .readings
        .iter()
        .map(|r| {
            let row = vec![
                code(r.name()),
                r.title().to_owned(),
                r.unit().unwrap_or("the device's").to_owned(),
                if r.is_setpoint() {
                    "setpoint"
                } else {
                    "measurement"
                }
                .to_owned(),
            ];
            (r.name(), row)
        })
        .collect();
    format!(
        "## Readings\n\nFor the run screen, a log shape, and a result, as \
         `system.device.reading`.\n\n{}",
        meant(
            &["Reading", "Title", "Unit", "What it is"],
            rows,
            authored.map(|a| &a.reading)
        )
    )
}

/// What a condition can require: the settled states, and each word for
/// several of them.
fn settled(f: &Facts) -> String {
    let states = f.states.iter().filter(|s| s.settled).map(|s| s.name);
    codes(states.chain(groups(f).into_iter().map(|(name, _)| name)))
}

/// Each word a condition can require that stands for several states, with
/// those states.
fn groups(f: &Facts) -> Vec<(&'static str, Vec<&'static str>)> {
    f.kind
        .condition_states()
        .iter()
        .filter(|c| c.is_group())
        .map(|c| {
            let holds = |s: &&str| {
                vc_api::DeviceStatus::in_state(f.kind, s).is_some_and(|status| c.holds(&status))
            };
            let states = f.kind.states().iter().copied().filter(holds).collect();
            (c.name(), states)
        })
        .collect()
}

/// The words of a condition that compares its reading, for a kind that has
/// one.
fn threshold_words(f: &Facts) -> Option<String> {
    let (below, above) = f.kind.threshold_keys()?;
    Some(format!("`{above}` or `{below}`"))
}

fn interlocks(f: &Facts) -> String {
    let mut out = String::from("## Interlocks and trips\n");
    let rows: Vec<Vec<String>> = f
        .commands
        .iter()
        .map(|c| {
            let blocked = match (c.interlockable, c.blocked_above_zero_only) {
                (false, _) => "no",
                (true, true) => "yes, a value above zero",
                (true, false) => "yes",
            };
            vec![code(c.spec.id.as_str()), blocked.to_owned()]
        })
        .collect();
    if !rows.is_empty() {
        out.push_str(&format!(
            "\nWhat an interlock of this device can block:\n\n{}",
            table(&["Command", "Can be blocked"], &rows)
        ));
    }
    let states = Some(settled(f)).filter(|s| !s.is_empty());
    let requires = [
        states.map(|s| format!("the states {s}")),
        threshold_words(f).map(|words| format!("its reading {words} a value, in its unit")),
    ];
    let requires = requires.into_iter().flatten().collect::<Vec<_>>();
    let requires = requires.join("; or ");
    out.push_str(&format!(
        "\nWhat an interlock of another device can require of this one: {requires}.\n"
    ));
    if f.trips.is_empty() {
        if !f.commands.is_empty() {
            out.push_str("\nAn interlock of this device cannot send a command (`on_lost`).\n");
        }
        return out;
    }
    let rows: Vec<Vec<String>> = f
        .trips
        .iter()
        .map(|t| {
            let zero = if t.at_zero { " at 0" } else { "" };
            let above = if t.at_zero { " above 0" } else { "" };
            vec![
                format!("{}{zero}", code(t.command)),
                format!("{}{above}", codes(t.undoes.iter().copied())),
                codes(t.nothing_to_send.iter().copied()),
            ]
        })
        .collect();
    out.push_str(&format!(
        "\nWhat an interlock of this device can send when its conditions are lost (`on_lost`).\n\
         The device file refuses one that would switch an output on. A device in `fault` takes no\n\
         command; an output its fault left on is switched off instead.\n\n{}",
        table(&["Sends", "Undoes", "Nothing to send in"], &rows)
    ));
    out
}

fn behaviors(f: &Facts) -> String {
    let mut out = String::from("## In behaviors and recipes\n\n");
    if f.commands.is_empty() {
        out.push_str("- A `command` node has nothing to send to it.\n");
    } else {
        out.push_str(&format!(
            "- A `command` node can wait (`until`) for {}.\n",
            settled(f)
        ));
    }
    for place in &f.value_places {
        let what = match place.command {
            Some(id) => format!("the value of {}", code(id)),
            None => {
                let words = threshold_words(f).unwrap_or_default();
                let article = if f.kind == vc_api::DeviceKind::Gauge {
                    "an"
                } else {
                    "a"
                };
                format!("{article} {words} it is compared with")
            }
        };
        out.push_str(&format!(
            "- A recipe parameter or a system setting can be {what}: {}, in the device's unit.\n",
            range(place.range)
        ));
    }
    if f.value_places.is_empty() {
        out.push_str("- No recipe parameter or system setting can be bound to it.\n");
    }
    let reset = f
        .commands
        .iter()
        .find(|c| c.spec.id.verb() == Some("reset"));
    if let (Some(reset), false) = (reset, f.faults.is_empty()) {
        out.push_str(&format!(
            "- A `command` node fails when the device is in `fault`.\n\
             - Retry sends {} to the device if it is in `fault`.\n\
             - In `on_abort` and `on_hold`, a `command` node passes over the device while it is\n  \
             in `fault`.\n",
            code(reset.spec.id.as_str())
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_the_sections_in_one_order() {
        for kind in DeviceKind::ALL.iter().copied() {
            let facts = Facts::of(kind);
            let text = sections(&facts, None, None);
            assert_eq!(text, sections(&Facts::of(kind), None, None), "{kind:?}");
            let heads: Vec<&str> = text.lines().filter(|l| l.starts_with("## ")).collect();
            assert_eq!(
                heads,
                [
                    "## Not a safety function",
                    "## Signals",
                    "## Device-file keys",
                    "## States",
                    "## Commands",
                    "## Faults",
                    "## Readings",
                    "## Interlocks and trips",
                    "## In behaviors and recipes",
                ]
            );
            for k in facts.keys {
                assert!(text.contains(&format!("| `{}` |", k.name)), "{}", k.name);
            }
            assert!(!text.contains("\n\n\n") && text.ends_with('\n'), "{kind:?}");
            // Every row of a table has its heading's columns.
            let mut width = 0;
            for line in text.lines() {
                let columns = line.replace("\\|", "").matches('|').count();
                assert!(columns == 0 || width == 0 || columns == width, "{line}");
                width = columns;
            }
        }
    }

    /// With its scenarios a kind has the diagram, what a fault leaves on
    /// the outputs, and the timelines, and no absolute path or date.
    #[test]
    fn the_scenarios_join_the_sections() {
        let kind = DeviceKind::Mfc;
        let file = include_str!("../../../docs/devices/mfc.scenarios.toml");
        let scenarios = crate::parse_scenarios(kind, file).unwrap();
        let runs = Runs::of(kind, &scenarios).unwrap();
        let text = sections(&Facts::of(kind), Some(&runs), None);
        for has in [
            "```mermaid\nstateDiagram-v2\n    [*] --> idle\n",
            "    controlling --> fault : time, deviation\n",
            "not proved impossible",
            "| `deviation` | time | `setpoint` 0, was 100 | `setpoint` 100, was 100 |",
            "\n### `deviation`\n",
        ] {
            assert!(text.contains(has), "{has}");
        }
        assert!(!text.contains("\n\n\n"));
        assert!(text.ends_with('\n') && !text.ends_with("\n\n"));
    }

    /// A kind with no output has what it reads in its timelines instead.
    #[test]
    fn a_gauges_timelines_show_its_reading() {
        let kind = DeviceKind::Gauge;
        let file = include_str!("../../../docs/devices/gauge.scenarios.toml");
        let runs = Runs::of(kind, &crate::parse_scenarios(kind, file).unwrap()).unwrap();
        let text = scenarios(&runs);
        for has in [
            "| t (ms) | Input | Command | State | `pressure` read | Fault |\n",
            "| 1000 | inputs invalid |  | `invalid` | none |  |\n",
        ] {
            assert!(text.contains(has), "{has}");
        }
    }

    /// A kind with no `on_fault` has one column of outputs, and each row the
    /// outputs of its own scenario's device.
    #[test]
    fn a_fault_without_on_fault_shows_every_output() {
        let kind = DeviceKind::RfGenerator;
        let device = "[device]\nmax_power = 1000\ntolerance_pct = 2\nmin_tolerance_w = 5\n\
                      ramp_timeout_ms = 1000\ndeviation_ms = 1000\nreflected_limit_w = 100\n\
                      reflected_ms = 500\n";
        let scenario = |name: &str, device: &str, input: &str| {
            format!(
                "[[scenario]]\nname = \"{name}\"\ntitle = \"A\"\ndevice = {{ {device} }}\nsteps = [\
                 {{ at_ms = 0, command = \"rf.on\" }}, {{ at_ms = 10, input = {{ {input} }} }}, \
                 {{ until_ms = 20 }}]\n"
            )
        };
        let selectable = "regulation = \"selectable\", regulation_load_level = \"off\"";
        let file = [
            device.to_owned(),
            scenario("fixed", "", "valid = false"),
            scenario("selectable", selectable, "bus_lost = true"),
        ]
        .concat();
        let runs = Runs::of(kind, &crate::parse_scenarios(kind, &file).unwrap()).unwrap();
        let text = reactions(&runs);
        for has in [
            "from the scenario named:\n",
            "| `io_invalid` | inputs invalid | `rf_on` off, was on; `setpoint` 0, was 0 | `fixed` |\n",
            "`setpoint` 0, was 0; `regulation_output` on, was on | `selectable` |\n",
        ] {
            assert!(text.contains(has), "{has}\n{text}");
        }
    }

    /// Each fact has its line from the authored file beside it.
    #[test]
    fn the_authored_lines_join_the_facts() {
        let facts = Facts::of(DeviceKind::Mfc);
        let file = include_str!("../../../docs/devices/mfc.toml");
        let authored = crate::parse_authored(file).unwrap();
        let text = sections(&facts, None, Some(&authored));
        let tables = [
            &authored.state,
            &authored.fault,
            &authored.key,
            &authored.command,
            &authored.reading,
        ];
        for (name, entry) in tables.into_iter().flatten() {
            let beside = text.lines().any(|l| {
                l.starts_with(&format!("| `{name}` |"))
                    && l.ends_with(&format!("| {} |", entry.text))
            });
            assert!(beside, "{name}");
        }
    }

    #[test]
    fn a_change_is_named_by_its_heading() {
        let old = "# A\n\n## States\n\nx\n\n### `one`\n\n1\n\n### `two`\n\n2\n";
        assert_eq!(changed_sections(old, old), Vec::<String>::new());
        let new = old.replace("2\n", "3\n");
        assert_eq!(changed_sections(old, &new), ["`two`"]);
        assert_eq!(changed_sections(old, &old.replace("# A", "# B")).len(), 1);
        // One taken away, and one added.
        assert_eq!(
            changed_sections(old, &old.replace("`two`", "`2`")),
            ["`2`", "`two`"]
        );
    }
}
