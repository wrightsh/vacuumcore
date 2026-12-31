//! Reading recorded runs (Goal 12, D137, D140): the list, one run, and
//! a run written out as CSV, with its results (Goal 13, D148).
//!
//! The list is read from each month's `index.jsonl`, never from the
//! rows. The run files are the record: a month whose index is missing,
//! or has a line that does not parse, is listed from its files' headers
//! and footers, and its index written again. A [`Runs`] is cheap to clone
//! and reads only files, so a screen calls it off the UI thread.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Deserialize;
use serde_json::{Map, Value, json};
use vc_api::process_data::{NO_STEP, RowStatus, RunEnd, RunFilter, RunSummary};

use crate::run_file::{
    self, EXTENSION, FORMAT, Footer, Header, INDEX, ReadError, ResultRecord, RunFile,
};

/// What reads the runs under one runs directory.
#[derive(Clone, Debug)]
pub struct Runs {
    dir: PathBuf,
    /// The runs the recorder is writing now.
    open: Arc<Mutex<Vec<String>>>,
}

impl Runs {
    pub(crate) fn new(dir: PathBuf, open: Arc<Mutex<Vec<String>>>) -> Self {
        Self { dir, open }
    }

    /// The runs under `dir`, with no recorder writing there: a run with
    /// no end is cut short.
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self::new(dir.into(), Arc::default())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn open(&self) -> Vec<String> {
        self.open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The runs `filter` lets through, newest first. Only the months its
    /// dates take are read.
    pub fn list(&self, filter: &RunFilter) -> Vec<RunSummary> {
        self.list_with(filter, &|| self.open())
    }

    /// `now` gives the runs being written. The recorder goes on meanwhile, so
    /// it is asked before a month is read and again after: a run open at
    /// either has not been cut short.
    fn list_with(&self, filter: &RunFilter, now: &dyn Fn() -> Vec<String>) -> Vec<RunSummary> {
        let before = now();
        let open = || [before.as_slice(), &now()].concat();
        let mut out = Vec::new();
        for system in dirs(&self.dir) {
            let name = file_name(&system);
            if filter.system.as_deref().is_some_and(|s| s != name) {
                continue;
            }
            for year in dirs(&system) {
                for month in dirs(&year) {
                    let key = format!("{}-{}", file_name(&year), file_name(&month));
                    if filter.takes_month(&key) {
                        out.extend(month_runs(&month, &open));
                    }
                }
            }
        }
        out.retain(|r| filter.keeps(r));
        out.sort_by(|a, b| started_key(b).cmp(&started_key(a)).then(b.id.cmp(&a.id)));
        mark_changed_recipes(&mut out);
        out
    }

    /// Where run `id`'s file is: in its system's folder of the month its
    /// id starts with.
    pub fn path(&self, id: &str) -> Option<PathBuf> {
        let mut parts = id.splitn(4, '-');
        let date = parts.next().filter(|d| d.len() == 8)?;
        let _time = parts.next()?;
        let system = parts.next().filter(|s| !s.is_empty())?;
        Some(
            self.dir
                .join(system)
                .join(&date[..4])
                .join(&date[4..6])
                .join(format!("{id}.{EXTENSION}")),
        )
    }

    /// Run `id`, read whole: up to its last flushed row while it is being
    /// recorded.
    pub fn read(&self, id: &str) -> Result<RunFile, ReadError> {
        let path = self
            .path(id)
            .ok_or_else(|| ReadError::Io(format!("`{id}` is not a run's name")))?;
        run_file::read(&path)
    }
}

fn dirs(p: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(p) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    out.sort();
    out
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What orders runs by when they started, across time zones.
fn started_key(r: &RunSummary) -> i64 {
    chrono::DateTime::parse_from_rfc3339(&r.started)
        .map(|t| t.timestamp_millis())
        .unwrap_or(0)
}

/// Mark each run whose recipe hash differs from the newest run of that
/// recipe in `runs`, which is newest first.
fn mark_changed_recipes(runs: &mut [RunSummary]) {
    let mut newest: HashMap<String, Option<String>> = HashMap::new();
    for r in runs.iter_mut() {
        let Some(recipe) = &r.recipe else { continue };
        let hash = newest
            .entry(recipe.clone())
            .or_insert_with(|| r.recipe_hash.clone());
        r.recipe_changed = *hash != r.recipe_hash;
    }
}

/// The runs of one month's folder: from its index, or from its files
/// when the index is missing or does not parse. `open` is asked after they
/// are read.
fn month_runs(folder: &Path, open: &dyn Fn() -> Vec<String>) -> Vec<RunSummary> {
    match std::fs::read_to_string(folder.join(INDEX)) {
        Ok(text) => match parse_index(&text, &open()) {
            Some(runs) => runs,
            None => rebuild(folder, open),
        },
        Err(_) => rebuild(folder, open),
    }
}

/// The runs of an index; `None` if a line does not parse.
fn parse_index(text: &str, open: &[String]) -> Option<Vec<RunSummary>> {
    let mut runs: Vec<RunSummary> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(line) else {
            return None;
        };
        let text = |key: &str| map.get(key).and_then(Value::as_str).map(str::to_owned);
        let number = |key: &str| map.get(key).and_then(Value::as_u64);
        let id = text("run")?;
        match text("line").as_deref() {
            Some("start") => {
                let recipe = map.get("recipe");
                let recipe_text = |k: &str| {
                    recipe
                        .and_then(|r| r.get(k))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                };
                let unreadable = match (number("format"), text("unreadable")) {
                    (_, Some(why)) => Some(why),
                    (Some(n), _) if n != u64::from(FORMAT) => {
                        Some(ReadError::UnknownFormat(n.to_string()).to_string())
                    }
                    _ => None,
                };
                at.insert(id.clone(), runs.len());
                runs.push(RunSummary {
                    end: if open.contains(&id) {
                        RunEnd::Running
                    } else {
                        RunEnd::CutShort
                    },
                    system: text("system").unwrap_or_default(),
                    behavior: text("behavior").unwrap_or_default(),
                    behavior_title: text("behavior_title"),
                    started: map
                        .get("started")
                        .and_then(|s| s.get("local"))
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    ended: None,
                    user: text("user"),
                    recipe: recipe_text("name"),
                    recipe_hash: recipe_text("hash"),
                    recipe_changed: false,
                    cause: None,
                    retries: 0,
                    rows: 0,
                    lost_rows: 0,
                    duration_ms: None,
                    unreadable,
                    results: Vec::new(),
                    id,
                });
            }
            Some("end") => {
                // An end with no start: its start line was lost; the
                // files would tell, but the index parses.
                let Some(r) = at.get(&id).map(|n| &mut runs[*n]) else {
                    continue;
                };
                r.end = text("outcome")
                    .and_then(|o| RunEnd::of_name(&o))
                    .unwrap_or(RunEnd::Failed);
                r.ended = text("ended");
                r.cause = text("cause");
                r.retries = number("retries").map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX));
                r.rows = number("rows").unwrap_or(0);
                r.lost_rows = number("lost_rows").unwrap_or(0);
                r.duration_ms = number("duration_ms");
                // A result this release cannot read is left out; the run's
                // file has it.
                r.results = map
                    .get("results")
                    .and_then(Value::as_array)
                    .map(|results| {
                        results
                            .iter()
                            .filter_map(|v| ResultRecord::deserialize(v).ok())
                            .map(|r| r.summary())
                            .collect()
                    })
                    .unwrap_or_default();
            }
            _ => return None,
        }
    }
    Some(runs)
}

/// The runs of a folder from its files' headers and footers; its index
/// is written again unless one of them is still being recorded, whose
/// lines the recorder is about to add.
fn rebuild(folder: &Path, open: &dyn Fn() -> Vec<String>) -> Vec<RunSummary> {
    let Ok(read) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == EXTENSION))
        .collect();
    files.sort();
    let mut lines = Vec::new();
    for path in &files {
        let id = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        match run_file::read_ends(path) {
            Ok((header, footer)) => {
                let mut header: Header = header;
                header.run.clone_from(&id);
                lines.push(run_file::index_start(&header));
                if let Some(footer) = footer {
                    lines.push(run_file::index_end(&footer, &id));
                }
            }
            Err(e) => lines.push(unreadable_line(&id, &e)),
        }
    }
    let mut text = lines.join("\n");
    text.push('\n');
    let runs = parse_index(&text, &open()).unwrap_or_default();
    if lines.is_empty() || runs.iter().any(|r| r.end == RunEnd::Running) {
        return runs;
    }
    // Written beside it and moved over it, so a reader never sees half.
    let tmp = folder.join(format!(".{INDEX}.tmp"));
    if std::fs::write(&tmp, &text).is_ok() {
        let _ = std::fs::rename(&tmp, folder.join(INDEX));
    }
    runs
}

/// A start line for a file this release cannot read, from its name
/// (`<date>-<time>-<system>-<behavior>`).
fn unreadable_line(id: &str, e: &ReadError) -> String {
    let parts: Vec<&str> = id.splitn(4, '-').collect();
    let started = match parts.as_slice() {
        [d, t, ..] if d.len() == 8 && t.len() == 6 => format!(
            "{}-{}-{}T{}:{}:{}",
            &d[..4],
            &d[4..6],
            &d[6..],
            &t[..2],
            &t[2..4],
            &t[4..]
        ),
        _ => String::new(),
    };
    let mut map = Map::new();
    map.insert("line".into(), json!("start"));
    map.insert("run".into(), json!(id));
    map.insert("system".into(), json!(parts.get(2).copied().unwrap_or("")));
    map.insert(
        "behavior".into(),
        json!(parts.get(3).copied().unwrap_or("")),
    );
    map.insert("started".into(), json!({ "local": started }));
    match e {
        ReadError::UnknownFormat(n) => {
            map.insert("format".into(), json!(n.parse::<u64>().unwrap_or(0)));
        }
        other => {
            map.insert("unreadable".into(), json!(other.to_string()));
        }
    }
    Value::Object(map).to_string()
}

/// One CSV field, quoted when it needs to be.
fn field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// A run as CSV (D140): one header row naming each column with its unit,
/// then a row per sample: time in seconds, step number (from 1), step
/// name, status, retries, the step's counted time in seconds, then each
/// entry. A cell is empty where there is no value.
pub fn csv(file: &RunFile) -> String {
    let mut out = String::new();
    let mut head = vec![
        "time (s)".to_owned(),
        "step".to_owned(),
        "step name".to_owned(),
        "status".to_owned(),
        "retries".to_owned(),
        "step time (s)".to_owned(),
    ];
    head.extend(file.header.columns.iter().map(|c| match &c.unit {
        Some(unit) => format!("{} ({unit})", c.title),
        None => c.title.clone(),
    }));
    out.push_str(&head.iter().map(|h| field(h)).collect::<Vec<_>>().join(","));
    out.push('\n');
    for row in &file.rows {
        let (step, name) = if row.step == NO_STEP {
            (String::new(), String::new())
        } else {
            let name = file.header.steps.get(usize::from(row.step)).cloned();
            (
                (u16::from(row.step) + 1).to_string(),
                name.unwrap_or_default(),
            )
        };
        let status = match row.status {
            Some(RowStatus::Running) => "running",
            Some(RowStatus::Held) => "held",
            Some(RowStatus::Aborting) => "aborting",
            None => "",
        };
        let mut cells = vec![
            format!("{:.3}", f64::from(row.t_ms) / 1000.0),
            step,
            field(&name),
            status.to_owned(),
            row.retries.to_string(),
            format!("{:.3}", f64::from(row.counted_ms) / 1000.0),
        ];
        cells.extend(row.values.iter().map(|v| {
            if v.is_finite() {
                v.to_string()
            } else {
                String::new()
            }
        }));
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}

/// A number for a CSV cell: empty when there is none.
fn number(v: Option<f64>) -> String {
    v.filter(|v| v.is_finite())
        .map(|v| v.to_string())
        .unwrap_or_default()
}

/// A run's results as CSV (Goal 13, D148): a row per result and step, its
/// value, limits and verdict or the reason for none, then what went into
/// it. `None` when the run has no results.
pub fn results_csv(file: &RunFile) -> Option<String> {
    let results = &file.footer.as_ref()?.results;
    if results.is_empty() {
        return None;
    }
    let head = [
        "result",
        "title",
        "step",
        "step name",
        "value",
        "unit",
        "expected",
        "error (%)",
        "min",
        "max",
        "tolerance (%)",
        "verdict",
        "reason",
        "slope (per s)",
        "rows",
        "window (s)",
        "volume (l)",
        "temperature (°C)",
        "reference (°C)",
        "subtracted (Torr/s)",
    ];
    let mut out = head.join(",");
    out.push('\n');
    for r in results {
        let title = file
            .header
            .results
            .iter()
            .find(|h| h.name == r.name)
            .and_then(|h| h.title.clone())
            .unwrap_or_default();
        let (step, step_name) = match r.step {
            Some(s) => (
                (u16::from(s) + 1).to_string(),
                file.header
                    .steps
                    .get(usize::from(s))
                    .cloned()
                    .unwrap_or_default(),
            ),
            None => (String::new(), String::new()),
        };
        let cells = [
            field(&r.name),
            field(&title),
            step,
            field(&step_name),
            number(r.value),
            field(&r.unit),
            number(r.expected),
            number(r.error_pct),
            number(r.min),
            number(r.max),
            number(r.tolerance_pct),
            r.verdict.map(|v| v.label().to_owned()).unwrap_or_default(),
            field(r.reason.as_deref().unwrap_or_default()),
            number(r.slope),
            r.rows.map(|n| n.to_string()).unwrap_or_default(),
            number(r.window_s),
            number(r.volume),
            number(r.temperature),
            number(r.reference_c),
            number(r.subtracted),
        ];
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    Some(out)
}

/// The header and footer of a run as one JSON document, beside its CSV.
pub fn json_of(file: &RunFile) -> String {
    let footer: Option<&Footer> = file.footer.as_ref();
    let doc = json!({ "header": file.header, "footer": footer });
    let mut text = serde_json::to_string_pretty(&doc).unwrap_or_default();
    text.push('\n');
    text
}

/// Write `<id>.csv` and `<id>.json` of `file` into `folder`, created if
/// needed, and `<id>-results.csv` when the run has results (the JSON has
/// them already, in its footer). The paths written.
pub fn export(file: &RunFile, folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(folder)?;
    let id = &file.header.run;
    let csv_path = folder.join(format!("{id}.csv"));
    let json_path = folder.join(format!("{id}.json"));
    std::fs::write(&csv_path, csv(file))?;
    std::fs::write(&json_path, json_of(file))?;
    let mut written = vec![csv_path, json_path];
    if let Some(results) = results_csv(file) {
        let path = folder.join(format!("{id}-results.csv"));
        std::fs::write(&path, results)?;
        written.push(path);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    const RUN: &str = "20261230-120000-chamber-pump_down";

    /// A month's folder of its own, removed at the end.
    struct Month(PathBuf);

    impl Month {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("vc-runs-list-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("chamber/2026/12")).unwrap();
            Self(root)
        }

        fn path(&self, file: &str) -> PathBuf {
            self.0.join("chamber/2026/12").join(file)
        }

        /// The one run's end, listed while the recorder does `meanwhile`: it
        /// is done just after the open runs were first asked for. `open` is
        /// what they are then, and afterwards.
        fn listed(&self, open: [bool; 2], meanwhile: impl Fn()) -> RunEnd {
            let asked = Cell::new(0);
            let list = Runs::at(&self.0).list_with(&RunFilter::default(), &|| {
                let n = asked.replace(asked.get() + 1);
                if n == 0 {
                    meanwhile();
                }
                let is_open = open[n.min(1)];
                is_open.then(|| RUN.to_owned()).into_iter().collect()
            });
            assert_eq!(list.len(), 1, "{list:?}");
            list[0].end
        }
    }

    impl Drop for Month {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn start_line() -> String {
        json!({ "line": "start", "run": RUN, "system": "chamber", "format": FORMAT }).to_string()
    }

    #[test]
    fn a_run_that_starts_while_the_list_is_read_is_running() {
        let month = Month::new("starts");
        let start = || std::fs::write(month.path(INDEX), start_line()).unwrap();
        assert_eq!(month.listed([false, true], start), RunEnd::Running);
    }

    /// And no index is written for it: the recorder is about to.
    #[test]
    fn a_months_first_run_that_starts_while_the_list_is_read_is_running() {
        let month = Month::new("first");
        // Made, and nothing in it yet.
        let start = || std::fs::write(month.path(&format!("{RUN}.{EXTENSION}")), "").unwrap();
        assert_eq!(month.listed([false, true], start), RunEnd::Running);
        assert!(!month.path(INDEX).exists());
    }

    #[test]
    fn a_run_that_ends_after_the_index_was_read_is_not_cut_short() {
        let month = Month::new("ends");
        std::fs::write(month.path(INDEX), start_line()).unwrap();
        assert_eq!(month.listed([true, false], || ()), RunEnd::Running);
    }

    #[test]
    fn a_run_never_open_with_no_end_is_cut_short() {
        let month = Month::new("cut");
        std::fs::write(month.path(INDEX), start_line()).unwrap();
        assert_eq!(month.listed([false, false], || ()), RunEnd::CutShort);
    }
}
