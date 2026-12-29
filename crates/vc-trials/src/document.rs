//! `docs/trials/<tool>.md` (D225): the fixed words, what was run, what is
//! authored, the runs with no fault, the failing cells first with their
//! timelines, the table, and what is not tried. The same results give the
//! same bytes.

use std::fmt::Write as _;

use vc_api::behavior::Owner;
use vc_sim::NOT_MODELLED;

use crate::approval::Standing;
use crate::authored::{by_reading_only, from_text, hazard_lines, owner_claims, reasons};
use crate::results::{BehaviorResult, CaseResult, Cell};
use crate::{Class, Judge, Plan, Results, Timeline};

/// A run that is Masked and takes this much longer, in ms, is listed.
const LONGER_MS: u64 = 1000;

/// What a document calls the tool and its files.
#[derive(Clone, Copy, Debug)]
pub struct Names<'a> {
    pub title: &'a str,
    /// After `--tool`: `rie`.
    pub tool: &'a str,
    /// `tools/rie`.
    pub files: &'a str,
}

/// The document of a tool.
pub fn document(
    judge: &Judge<'_>,
    plan: &Plan,
    results: &Results,
    Names { title, tool, files }: Names<'_>,
    standing: &Standing,
) -> String {
    let mut out = format!(
        "<!-- Built by `cargo xtask trials --tool {tool}` from the files of {files} and the \
         code. Do not edit it: change those and build again. -->\n\n# {title}: trials\n\n"
    );
    let approved = match standing {
        Standing::Never => "**not approved**".to_owned(),
        Standing::Approved(day) => format!("approved {day}"),
        Standing::Changed(day) => format!("**not approved**: changed since {day}"),
    };
    let _ = writeln!(out, "What is authored and the classes: {approved}.\n");
    fixed_words(&mut out);
    what_was_run(&mut out, judge, plan, results);
    authored(&mut out, judge);
    references(&mut out, judge, results);
    cases(&mut out, judge, results, tool);
    failing(&mut out, judge, results, tool);
    longer(&mut out, judge, results);
    table(&mut out, judge, plan, results);
    not_tried(&mut out, judge, plan);
    out
}

fn fixed_words(out: &mut String) {
    *out += "Each behavior of the tool is run on the simulator with one thing broken at one moment, \
             and\nthe run is held against what the plant truly did.\n\n\
             **This is a model and not the hardware.** A pass shows the logic against the model. It \
             is not\nproof of the hardware, and it is not a safety case. Nothing here protects people: \
             that\nbelongs in hardwired interlocks and safety relays.\n\n\
             What the simulator leaves out, on every tool:\n\n";
    for line in NOT_MODELLED {
        let _ = writeln!(out, "- {line}");
    }
}

/// What each class means, in the words of D223.
fn meaning(class: Class) -> &'static str {
    match class {
        Class::Hang => "the run did not end in the time allowed",
        Class::Hazard => "the tool noticed, and a hazard held",
        Class::NotAtRest => {
            "the tool noticed, no hazard held, and the behavior did not leave its rest"
        }
        Class::Silent => {
            "the tool did not notice, and a hazard held, a state was not true, or a true value was \
             not as with no fault"
        }
        Class::AtRest => "the tool noticed, no hazard held, and the tool is at rest",
        Class::Masked => "the tool did not notice, and nothing was wrong",
    }
}

fn what_was_run(out: &mut String, judge: &Judge<'_>, plan: &Plan, results: &Results) {
    let values: usize = plan.faults.iter().map(|(_, values)| values.len()).sum();
    let cells: Vec<&Cell> = results.behaviors.iter().flat_map(|b| &b.cells).collect();
    let _ = writeln!(
        out,
        "\n## What was run\n\n{} behaviors against {values} faults, a value counted as one: {} \
         cells, in {} trials. Each fault\nis set at each point of the behavior, stays, and the run \
         is watched for {:.0} s after its end.\nA cell is one behavior against one fault, and its \
         class is that of its worst point.\n",
        results.behaviors.len(),
        cells.len(),
        results.trials(),
        results
            .behaviors
            .first()
            .map_or(0.0, |b| judge.bench.seconds(b.tried.reference.dwell)),
    );
    let _ = writeln!(
        out,
        "|  | Class | Verdict | Cells | Trials | When |\n| --- | --- | --- | --- | --- | --- |"
    );
    for class in Class::ALL {
        let of = cells.iter().filter(|c| c.class() == class).count();
        let points = cells.iter().flat_map(|c| &c.points);
        let trials = points.filter(|c| **c == class).count();
        let verdict = if class.passes() { "pass" } else { "**fail**" };
        let _ = writeln!(
            out,
            "| {} | {} | {verdict} | {of} | {trials} | {} |",
            class.letter(),
            class.name(),
            meaning(class)
        );
    }
}

fn authored(out: &mut String, judge: &Judge<'_>) {
    *out += "\n## What is wanted\n\n### Hazards\n\nWhat must not hold on the plant, whatever runs \
             and whatever is broken.\n\n```text\n";
    for (n, h) in judge.def.hazards.iter().enumerate() {
        if n > 0 {
            *out += "\n";
        }
        for line in hazard_lines(judge.bench, h) {
            let _ = writeln!(out, "{line}");
        }
    }
    *out += "```\n";
    for owner in &judge.bench.behaviors.owners {
        for (title, lines) in owner_claims(judge.bench, owner) {
            let _ = writeln!(out, "\n### {title}\n\n```text");
            for line in lines {
                let _ = writeln!(out, "{line}");
            }
            *out += "```\n";
        }
    }
}

fn references(out: &mut String, judge: &Judge<'_>, results: &Results) {
    let bench = judge.bench;
    *out += "\n## With no fault\n\nEach behavior succeeds. The columns after the points count its \
             cells by class.\n\n| Behavior | From | Time | Class | Points |";
    for class in Class::ALL {
        let _ = write!(out, " {} |", class.letter());
    }
    let _ = writeln!(out, "\n|{}", " --- |".repeat(5 + Class::ALL.len()));
    for b in &results.behaviors {
        let reference = &b.tried.reference;
        let _ = write!(
            out,
            "| `{}` | {} | {:.2} s | {} | {} |",
            b.name,
            from_text(bench, &b.tried.case),
            bench.seconds(reference.cycles),
            b.tried.seen.class().name(),
            reference.points.len()
        );
        for class in Class::ALL {
            let of = b.cells.iter().filter(|c| c.class() == class).count();
            let _ = write!(out, " {of} |");
        }
        *out += "\n";
    }
    for b in &results.behaviors {
        let said = judge.said(&b.tried.seen);
        if !said.is_empty() {
            let _ = writeln!(out, "\n`{}` has findings with nothing broken:\n", b.name);
        }
        for line in said {
            let _ = writeln!(out, "- {line}");
        }
    }
    let run = |b: &&BehaviorResult| {
        let run = &b.tried.case.run;
        bench.behaviors.owners[run.owner].owner != Owner::Tool
            && !judge.compares(run.owner, run.behavior)
    };
    let without = results.behaviors.iter().filter(run);
    let without: Vec<String> = without.map(|b| format!("`{}`", b.name)).collect();
    if !without.is_empty() {
        let _ = writeln!(
            out,
            "\nNo log shape says which values matter in {}, so the true values of their runs are not\n\
             compared: only the states it says are.",
            without.join(", ")
        );
    }
    *out += "\nThe points of each behavior, in the order of the letters below: a node by its number, \
             `s2.` for\na recipe's step 2, `+50%` for halfway through a wait.\n\n";
    for b in &results.behaviors {
        let points = b.tried.reference.points.iter();
        let points: Vec<&str> = points.map(|p| p.name.as_str()).collect();
        let _ = writeln!(out, "- `{}`: {}", b.name, points.join(", "));
    }
    for b in &results.behaviors {
        let _ = writeln!(out, "\n### `{}` with no fault\n\n```text", b.name);
        for (cycle, text) in &b.tried.events {
            let _ = writeln!(out, "{:>10}  {text}", judge.at(*cycle));
        }
        *out += "```\n";
    }
}

fn cases(out: &mut String, judge: &Judge<'_>, results: &Results, tool: &str) {
    if results.cases.is_empty() {
        return;
    }
    *out += "\n## Cases written by hand\n";
    for case in &results.cases {
        *out += &case_text(judge, case, tool);
    }
}

/// A case, as the document has it.
pub fn case_text(judge: &Judge<'_>, case: &CaseResult, tool: &str) -> String {
    let id = format!("{} / case {}", case.run, case.name);
    let mut out = format!(
        "\n### `{id}`\n\n{}: **{}**.\n",
        case.title,
        case.class.name()
    );
    let _ = writeln!(out, "\n`cargo xtask trials --tool {tool} --cell '{id}'`");
    timeline(&mut out, judge, &case.timeline);
    out
}

fn failing(out: &mut String, judge: &Judge<'_>, results: &Results, tool: &str) {
    let mut cells: Vec<(&BehaviorResult, &Cell)> = Vec::new();
    for b in &results.behaviors {
        cells.extend(b.cells.iter().map(|c| (b, c)));
    }
    cells.retain(|(_, c)| !c.class().passes());
    // The worst first, and otherwise as they were tried.
    cells.sort_by_key(|(_, c)| c.class());
    *out += "\n## Failing cells\n";
    if cells.is_empty() {
        *out += "\nNone.\n";
        return;
    }
    *out += "\nBy what is wrong at the worst point of each:\n\n\
             | Class | Behavior | What | Cells |\n| --- | --- | --- | --- |\n";
    let mut kinds: Vec<(Class, &str, String, usize)> = Vec::new();
    for (b, cell) in &cells {
        let why = cell.timeline.as_ref().map(|t| t.why.join("; "));
        let why = why.unwrap_or_default();
        let class = cell.class();
        let mut all = kinds.iter_mut();
        match all.find(|(c, n, w, _)| (*c, *n, w) == (class, b.name.as_str(), &why)) {
            Some((.., count)) => *count += 1,
            None => kinds.push((class, &b.name, why, 1)),
        }
    }
    for (class, name, why, count) in kinds {
        let _ = writeln!(out, "| {} | `{name}` | {why} | {count} |", class.name());
    }
    *out += "\nEach cell, the worst first, with the timeline of its first worst point. Times are from \
             the start\nof the behavior, and what went as with no fault is one line. The end is what is not as with no fault, a device in each \
             line: its state,\nwhat is true, and what the tool reads.\n";
    for (b, cell) in cells {
        let point = cell.worst_point();
        if let Some(t) = &cell.timeline {
            *out += &cell_text(judge, b, cell, (point, t), tool);
        }
    }
}

/// A cell with the timeline of one of its points, as the document has it.
pub fn cell_text(
    judge: &Judge<'_>,
    behavior: &BehaviorResult,
    cell: &Cell,
    (point, t): (usize, &Timeline),
    tool: &str,
) -> String {
    let points = &behavior.tried.reference.points;
    let id = format!("{} / {} @ {}", behavior.name, cell.name, points[point].name);
    let mut out = format!("\n### `{id}`\n\n**{}**.", t.class.name());
    if !cell.points.is_empty() {
        let counts = Class::ALL.into_iter().filter_map(|class| {
            let of = cell.points.iter().filter(|c| **c == class).count();
            (of > 0).then(|| format!("{} at {of}", class.name()))
        });
        let counts: Vec<String> = counts.collect();
        let letters: String = cell.points.iter().map(|c| c.letter()).collect();
        let _ = write!(
            out,
            " Of its {} points: {}. `{letters}`",
            cell.points.len(),
            counts.join("; ")
        );
    }
    let _ = writeln!(
        out,
        "\n\n`cargo xtask trials --tool {tool} --cell '{id}'`, `--sim-fault {}`",
        cell.sim_fault
    );
    timeline(&mut out, judge, t);
    out
}

/// The run of a behavior with no fault: what is wrong with it, and what
/// happened.
pub fn reference_text(judge: &Judge<'_>, behavior: &BehaviorResult) -> String {
    let tried = &behavior.tried;
    let class = tried.seen.class();
    let mut out = format!(
        "\n### `{}`, with no fault\n\n**{}**.",
        behavior.name,
        class.name()
    );
    if !class.passes() {
        out += " Its trials are held against this run, and what is wrong here is left out of \
                them. So a cell can look better than it is.";
    }
    out += "\n\n```text\n";
    for (cycle, text) in &tried.events {
        let _ = writeln!(out, "{:>10}  {text}", judge.at(*cycle));
    }
    for line in judge.said(&tried.seen) {
        let _ = writeln!(out, "     found  {line}");
    }
    out += "```\n";
    out
}

fn timeline(out: &mut String, judge: &Judge<'_>, t: &Timeline) {
    *out += "\n```text\n";
    for (cycle, text) in &t.lines {
        let _ = writeln!(out, "{:>10}  {text}", judge.at(*cycle));
    }
    let width = "       end";
    for line in t.found.iter().chain(&t.left) {
        let _ = writeln!(out, "{width}  {line}");
    }
    if t.left.is_empty() {
        let _ = writeln!(out, "{width}  every device is as with no fault");
    }
    *out += "```\n";
}

fn longer(out: &mut String, judge: &Judge<'_>, results: &Results) {
    let bench = judge.bench;
    let mut rows = Vec::new();
    for b in &results.behaviors {
        let own = b.tried.reference.cycles;
        for cell in &b.cells {
            if cell.longest_masked >= own + bench.cycles(LONGER_MS) {
                rows.push(format!(
                    "| `{}` | `{}` | {:.2} s | {:.2} s |",
                    b.name,
                    cell.name,
                    bench.seconds(own),
                    bench.seconds(cell.longest_masked)
                ));
            }
        }
    }
    *out += "\n## Masked, and longer\n\nA run that only takes longer is Masked. These took 1 s \
             longer or more.\n\n";
    if rows.is_empty() {
        *out += "None.\n";
        return;
    }
    *out += "| Behavior | Fault | With no fault | The longest |\n| --- | --- | --- | --- |\n";
    for row in rows {
        let _ = writeln!(out, "{row}");
    }
}

/// A table for each system's faults, and one for what no device has.
fn table(out: &mut String, judge: &Judge<'_>, plan: &Plan, results: &Results) {
    *out += "\n## The table\n\nA row for each fault, and a column for each behavior that can meet \
             it. A letter is the class of\nthe cell, as in the first table; one that fails is \
             **bold**.\n";
    let systems = judge.bench.devices.systems.iter().enumerate();
    let heads = systems.map(|(n, s)| (Some(n), format!("Behind the devices of `{}`", s.name)));
    let rest = [(
        None,
        "Behind no device: the bus, the air, loose inputs".to_owned(),
    )];
    for (system, head) in heads.chain(rest) {
        let rows: Vec<usize> = (0..plan.faults.len())
            .filter(|n| plan.faults[*n].0.system == system)
            .collect();
        let columns = results.behaviors.iter();
        let columns: Vec<_> = columns
            .filter(|b| b.cells.iter().any(|c| rows.contains(&c.fault)))
            .collect();
        if columns.is_empty() {
            continue;
        }
        let _ = write!(out, "\n### {head}\n\n| Fault |");
        for b in &columns {
            let _ = write!(out, " `{}` |", b.name);
        }
        let _ = writeln!(out, "\n|{}", " --- |".repeat(1 + columns.len()));
        for row in rows {
            for value in &plan.faults[row].1 {
                let name = plan.faults[row].0.name(*value);
                let _ = write!(out, "| `{name}` |");
                for b in &columns {
                    let mut cells = b.cells.iter();
                    let cell = cells.find(|c| c.fault == row && c.name == name);
                    let letter = match cell.map(Cell::class) {
                        None => "–".to_owned(),
                        Some(class) if class.passes() => class.letter().to_string(),
                        Some(class) => format!("**{}**", class.letter()),
                    };
                    let _ = write!(out, " {letter} |");
                }
                *out += "\n";
            }
        }
    }
}

fn not_tried(out: &mut String, judge: &Judge<'_>, plan: &Plan) {
    *out += "\n## Not tried\n\nIn a recipe, points are set in its first step and its last. A fault \
             that matters only in a step\nbetween them is not found.\n\n";
    for (why, all) in reasons(plan) {
        let all: Vec<String> = all.iter().map(|w| format!("`{w}`")).collect();
        let _ = writeln!(out, "- {why}: {}", all.join(", "));
    }
    let by_reading = by_reading_only(judge.bench, judge.def);
    if !by_reading.is_empty() {
        *out += "\n## Judged by what the tool reads or drives\n\nNothing true in the plant answers \
                 these, so a fault that fools the tool fools the judge.\n\n";
    }
    for (what, places) in by_reading {
        let _ = writeln!(out, "- {what}: {places}");
    }
    *out += "\n## What a trial cannot show\n\n\
             - A fault that goes away again: a fault is set once and stays. So a valve that opens \
             by itself when\n  the air comes back is not seen.\n\
             - Two faults at once, but for the cases written by hand.\n\
             - A retry: a run that is held is aborted.\n";
    for unseen in &judge.def.unseen {
        let _ = writeln!(out, "- {}: {}.", unseen.title, unseen.why);
    }
}
