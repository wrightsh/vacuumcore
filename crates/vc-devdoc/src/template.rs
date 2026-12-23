//! The sections of a device document, in the one order every kind has.
//! So far it has what is printed from facts, with the authored line of
//! each, and what is recorded from scenarios; the authored sections join
//! them (step 16.7).

use std::collections::BTreeMap;

use vc_api::{DeviceKind, registry::Param};
use vc_config::{Direction, KeyDefault, KeyNeed, KeyType, KeyWhen, RangeEnd, SignalKind};

use crate::authored::{Authored, Entry};
use crate::facts::Facts;
use crate::markdown::{code, codes, line, number, table};
use crate::run::Runs;
use crate::scenario::CYCLE_MS;

/// The document's built sections, as Markdown: from the facts, from the
/// runs of the kind's scenarios when it has them, and with the lines of its
/// authored file when it has one.
pub fn sections(facts: &Facts, runs: Option<&Runs>, authored: Option<&Authored>) -> String {
    let mut sections = vec![
        header(facts),
        SAFETY.to_owned(),
        signals(facts, authored),
        keys(facts, authored),
        states(facts, runs, authored),
        commands(facts, authored),
        faults(facts, runs, authored),
        readings(facts, authored),
        interlocks(facts),
        behaviors(facts),
    ];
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

fn title(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::TwoPosition => "Two-position device",
        DeviceKind::Valve => "Valve",
        DeviceKind::Gauge => "Gauge",
        DeviceKind::Mfc => "Mass flow controller (MFC)",
        DeviceKind::TurboPump => "Turbo pump",
        DeviceKind::RfGenerator => "RF generator",
        DeviceKind::ThrottleValve => "Throttle valve",
    }
}

fn header(f: &Facts) -> String {
    format!(
        "# {}\n\n{}",
        title(f.kind),
        table(
            &["", ""],
            &[
                vec![
                    "In a device file".into(),
                    code(&format!("type = \"{}\"", f.kind.word()))
                ],
                vec![
                    "State machine".into(),
                    format!("[{0}](../../{0})", f.source)
                ],
                vec!["VacuumCore".into(), env!("CARGO_PKG_VERSION").into()],
            ],
        )
    )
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
            let KeyType::Signal(direction, kind) = k.ty else {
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
                KeyType::Signal(..) => return None,
                KeyType::Duration => "milliseconds".to_owned(),
                KeyType::Number => "number".to_owned(),
                KeyType::Unit => "unit".to_owned(),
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
    let about = if is_compared(f) {
        "None is settled: an interlock's condition or a behavior compares its reading instead."
    } else {
        "An interlock's condition or a behavior can require a settled state, and no other."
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
    let mut out = format!(
        "\n```mermaid\nstateDiagram-v2\n    [*] --> {}\n",
        runs.initial
    );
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
    let names = runs.timelines.first().map_or(&[][..], |t| &t.outputs[..]);
    let rows: Vec<Vec<String>> = runs
        .reactions
        .iter()
        .map(|r| {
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
    format!(
        "\nWhat each leaves on the outputs, from the scenario named, run with each `on_fault`:\n\n{}",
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
                .map(|(k, v)| code(&format!("{k} = {v}")))
                .collect();
            out.push_str(&format!("\nWith {}.\n", with.join(", ")));
        }
        let outputs: Vec<String> = t
            .outputs
            .iter()
            .map(|o| format!("{} out", code(o)))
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

fn settled(f: &Facts) -> String {
    codes(f.states.iter().filter(|s| s.settled).map(|s| s.name))
}

/// A condition compares its reading, and does not require a state.
fn is_compared(f: &Facts) -> bool {
    f.value_places.iter().any(|p| p.command.is_none())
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
    let requires = if is_compared(f) {
        "its reading `above` or `below` a value, in its unit".to_owned()
    } else {
        format!("the states {}", settled(f))
    };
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
                format!("{}{above}", code(t.undoes)),
                codes(t.nothing_to_send.iter().copied()),
            ]
        })
        .collect();
    out.push_str(&format!(
        "\nWhat an interlock of this device can send when its conditions are lost (`on_lost`).\n\
         The device file refuses one that would switch an output on, and a device in `fault`\n\
         is left alone.\n\n{}",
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
            None => "an `above` or `below` it is compared with".to_owned(),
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
}
