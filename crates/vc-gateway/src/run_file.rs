//! The run file, `.vcrun` format 1 (Goal 12, D136), and the index of a
//! month's runs (D137).
//!
//! ```text
//! VCRUN 1\n
//! { one line of JSON: the header }\n
//! row, row, row, ...            fixed width, little-endian
//! { one line of JSON: the footer }\n
//! footer length (u32), "VCEN"
//! ```
//!
//! A row is 12 bytes of fixed columns and an `f32` per entry. A file with
//! no footer was cut short (power, `kill -9`): its rows are the whole
//! rows after the header. A reader refuses a format number it does not
//! know, by name, and ignores a header key it does not know. `head -2`
//! shows the header with no tool of ours.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Local};
use serde::{Deserialize, Serialize};
use vc_api::process_data::{NO_STEP, Row, RowStatus, RunResult};

/// The format this release writes and reads.
pub const FORMAT: u32 = 1;
/// A run file's first line, up to its number.
pub const MAGIC: &str = "VCRUN ";
/// A run file's ending.
pub const EXTENSION: &str = "vcrun";
/// The last four bytes of a file with a footer.
pub const END_MARK: &[u8; 4] = b"VCEN";
/// The bytes of a row's fixed columns.
pub const FIXED_BYTES: usize = 12;
/// A month's index of runs.
pub const INDEX: &str = "index.jsonl";

/// When a run started.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Started {
    /// Local time with its offset, RFC 3339.
    pub local: String,
    /// The cycle its `started` event came in.
    pub cycle: u64,
}

/// The tool's run that started this one with a `run` node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolRun {
    /// `tool.run_recipe`.
    pub behavior: String,
    /// Local time with its offset, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<String>,
}

/// The recipe a run started on, as the command log's start entry has it
/// (D101).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecipeHeader {
    pub name: String,
    pub hash: String,
    /// `{"run": {...}, "steps": [{"name": ..., ...}]}`.
    #[serde(default)]
    pub values: serde_json::Value,
    #[serde(default)]
    pub asked: serde_json::Value,
}

/// A number a result used, as the run started with it (Goal 13): written
/// in the behavior file, a setting's value, or a recipe parameter's, for
/// a step parameter one per step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SpecNumber {
    Number(f64),
    Setting {
        setting: String,
        /// `None` when no value was known when the run started.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<f64>,
    },
    Param {
        param: String,
        /// A run parameter's value; `None` when the run had no recipe
        /// to read it from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<f64>,
        /// A step parameter's value in each step.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        steps: Vec<Option<f64>>,
    },
}

impl SpecNumber {
    /// The value in step `step` (from 0; any for one of the run).
    pub fn at(&self, step: Option<usize>) -> Option<f64> {
        match self {
            SpecNumber::Number(v) => Some(*v),
            SpecNumber::Setting { value, .. } => *value,
            SpecNumber::Param { value, steps, .. } => match (value, step) {
                (Some(v), _) => Some(*v),
                (None, Some(s)) => steps.get(s).copied().flatten(),
                (None, None) => None,
            },
        }
    }
}

/// One result as a run started with it (Goal 13, D144): what the
/// recorder calculates when the run ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResultHeader {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `rate` or `flow`.
    pub kind: String,
    /// The column it reads, by name and place.
    pub variable: String,
    pub column: usize,
    /// The window it reads, by name and by its number in the rows.
    pub window: String,
    pub window_number: u8,
    /// One value per step.
    #[serde(default)]
    pub per_step: bool,
    /// What its value is in.
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<SpecNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<SpecNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtract: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<SpecNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<SpecNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_c: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<SpecNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance_pct: Option<SpecNumber>,
}

/// One setting of the system as a run started with it (Goal 13).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingHeader {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub value: f64,
    /// Its unit; `s` for a time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// It had its default: nobody had saved a value.
    #[serde(default)]
    pub default: bool,
}

/// One entry of the log shape: one column of rows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    /// `mfc_ar.flow`: runs are matched entry to entry by it.
    pub name: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// The device's name in its system, and the reading's.
    pub device: String,
    pub reading: String,
}

/// The first JSON line, written when the run starts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Header {
    /// The file name without its ending.
    pub run: String,
    pub system: String,
    pub behavior: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behavior_title: Option<String>,
    pub started: Started,
    /// Who started it; for a run the tool started, who started the tool's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_run: Option<ToolRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe: Option<RecipeHeader>,
    /// The recipe's steps' names.
    #[serde(default)]
    pub steps: Vec<String>,
    /// Every setting of the system with its value when the run started
    /// (Goal 13, D141). A key an older reader ignores.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<SettingHeader>,
    /// The behavior's windows in order: a row's window `n` is
    /// `windows[n - 1]` (Goal 13, D143). A key an older reader ignores.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<String>,
    /// The behavior's results, with every setting and parameter already a
    /// number, so the file says how its numbers were made (Goal 13, D144).
    /// A key an older reader ignores.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<ResultHeader>,
    pub period_ms: u64,
    pub held_period_ms: u64,
    pub cycle_ms: u64,
    pub columns: Vec<Column>,
    /// `"raw"` in format 1 (D132).
    pub encoding: String,
    pub row_bytes: usize,
    /// VacuumCore's version.
    pub version: String,
}

/// One step as the run went (D136): the record of a step's real times.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepRecord {
    /// From 0.
    pub step: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Since the run started.
    pub started_ms: u64,
    /// The step's counted time at its end (D119).
    pub counted_ms: u64,
    pub retries: u32,
}

/// The last JSON line, written when the run ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Footer {
    pub ended: String,
    /// `succeeded`, `failed`, `aborted`, or `halted`.
    pub outcome: String,
    /// The failure, or the abort's or the halt's cause, as the command log
    /// says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    pub retries: u32,
    pub rows: u64,
    pub lost_rows: u64,
    pub duration_ms: u64,
    pub steps: Vec<StepRecord>,
    /// Each result, and for a result per step each step, calculated when
    /// the run ended (Goal 13, D144). A key an older reader ignores.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<ResultRecord>,
}

pub use vc_api::process_data::Verdict;

/// A verdict as its name, `in_limit`, in a footer and an index line.
mod verdict_name {
    use serde::{Deserialize, Deserializer, Serializer};
    use vc_api::process_data::Verdict;

    pub fn serialize<S: Serializer>(v: &Option<Verdict>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(v) => s.serialize_str(v.name()),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Verdict>, D::Error> {
        // A verdict this release does not know reads as none.
        Ok(Option::<String>::deserialize(d)?.and_then(|n| Verdict::of_name(&n)))
    }
}

/// One result of a run, or of one step of it, as calculated when the run
/// ended (Goal 13, D144 to D147): its value or the reason it has none, its
/// limit and verdict, and what went into it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResultRecord {
    pub name: String,
    /// For a result per step: the step, from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<u8>,
    /// `None`: no value, and `reason` says why (D147).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    pub unit: String,
    /// A flow's expected value, and its error in %.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_pct: Option<f64>,
    /// The limits in force, as numbers: a rate's, in `unit`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// A flow's limit on the size of its error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance_pct: Option<f64>,
    /// `None` with no value.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "verdict_name"
    )]
    pub verdict: Option<Verdict>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// What went into it: the slope in the variable's unit per second,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope: Option<f64>,
    /// the rows it used, and the time from the first to the last,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_s: Option<f64>,
    /// for a flow the volume in l, the temperature and the reference in
    /// °C,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_c: Option<f64>,
    /// and the rate it subtracted, in Torr/s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtracted: Option<f64>,
}

impl ResultRecord {
    /// As the index has it: without what went into it.
    pub fn summary(&self) -> RunResult {
        RunResult {
            name: self.name.clone(),
            step: self.step,
            value: self.value,
            unit: self.unit.clone(),
            expected: self.expected,
            error_pct: self.error_pct,
            min: self.min,
            max: self.max,
            tolerance_pct: self.tolerance_pct,
            verdict: self.verdict,
            reason: self.reason.clone(),
        }
    }
}

/// The keys of a [`ResultRecord`] that say what went into it: in the
/// footer, not in the index.
const INPUT_KEYS: [&str; 7] = [
    "slope",
    "rows",
    "window_s",
    "volume",
    "temperature",
    "reference_c",
    "subtracted",
];

/// One row as read back.
#[derive(Clone, Debug, PartialEq)]
pub struct RowData {
    pub t_ms: u32,
    pub counted_ms: u32,
    /// From 0; [`NO_STEP`] outside the steps.
    pub step: u8,
    /// `None`: a status this reader does not know.
    pub status: Option<RowStatus>,
    pub retries: u8,
    pub flags: u8,
    pub values: Vec<f32>,
}

/// A run file as read.
#[derive(Clone, Debug, PartialEq)]
pub struct RunFile {
    pub header: Header,
    pub rows: Vec<RowData>,
    /// `None`: cut short.
    pub footer: Option<Footer>,
}

/// Why a run file could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("{0}")]
    Io(String),
    #[error("not a run file")]
    NotARunFile,
    #[error("run file format {0}, which this release does not read (it reads {FORMAT})")]
    UnknownFormat(String),
    #[error("the header does not parse: {0}")]
    Header(String),
}

/// The bytes of a row of `entries` values.
pub fn row_bytes(entries: usize) -> usize {
    FIXED_BYTES + 4 * entries
}

/// `<runs dir>/<system>/<year>/<month>`, the month of `started`.
pub fn month_dir(runs: &Path, system: &str, started: &DateTime<Local>) -> PathBuf {
    runs.join(system)
        .join(format!("{:04}", started.year()))
        .join(format!("{:02}", started.month()))
}

/// A run's id: its local start time, the system, the behavior.
pub fn run_id(started: &DateTime<Local>, system: &str, behavior: &str) -> String {
    format!("{}-{system}-{behavior}", started.format("%Y%m%d-%H%M%S"))
}

/// The first two lines of a file.
pub fn header_bytes(header: &Header) -> Vec<u8> {
    let mut out = format!("{MAGIC}{FORMAT}\n").into_bytes();
    // Strings, numbers, and lists: it cannot fail.
    out.extend(serde_json::to_vec(header).unwrap_or_default());
    out.push(b'\n');
    out
}

/// Append `row` as stored: the fixed columns, then each value.
pub fn push_row(out: &mut Vec<u8>, row: &Row) {
    out.extend_from_slice(&row.t_ms.to_le_bytes());
    out.extend_from_slice(&row.counted_ms.to_le_bytes());
    out.push(row.step);
    out.push(row.status.code());
    out.push(row.retries);
    out.push(row.flags);
    for v in row.values() {
        out.extend_from_slice(&v.to_le_bytes());
    }
}

/// The footer as stored: its line, its length, the end mark.
pub fn footer_bytes(footer: &Footer) -> Vec<u8> {
    let mut out = serde_json::to_vec(footer).unwrap_or_default();
    out.push(b'\n');
    let len = u32::try_from(out.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(END_MARK);
    out
}

/// A month's index line for a run that started (D137): the header
/// without its columns and recipe values, the format, and `"line":
/// "start"`.
pub fn index_start(header: &Header) -> String {
    let mut line = serde_json::to_value(header).unwrap_or_else(|_| serde_json::json!({}));
    if let serde_json::Value::Object(map) = &mut line {
        map.remove("columns");
        if let Some(serde_json::Value::Object(recipe)) = map.get_mut("recipe") {
            recipe.remove("values");
            recipe.remove("asked");
        }
        map.insert("line".into(), serde_json::json!("start"));
        map.insert("format".into(), serde_json::json!(FORMAT));
    }
    line.to_string()
}

/// A month's index line for run `run` that ended: the footer without its
/// steps, its results without what went into them, and `"line": "end"`.
pub fn index_end(footer: &Footer, run: &str) -> String {
    let mut line = serde_json::to_value(footer).unwrap_or_else(|_| serde_json::json!({}));
    if let serde_json::Value::Object(map) = &mut line {
        map.remove("steps");
        // The results in short: what the run list and the trend read.
        if let Some(serde_json::Value::Array(results)) = map.get_mut("results") {
            for r in results {
                if let serde_json::Value::Object(r) = r {
                    for key in INPUT_KEYS {
                        r.remove(key);
                    }
                }
            }
        }
        map.insert("line".into(), serde_json::json!("end"));
        map.insert("run".into(), serde_json::json!(run));
    }
    line.to_string()
}

/// A run file's header and footer, without reading its rows: for an
/// index written again from its folder.
pub fn read_ends(path: &Path) -> Result<(Header, Option<Footer>), ReadError> {
    use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
    let io = |e: std::io::Error| ReadError::Io(format!("{}: {e}", path.display()));
    let file = std::fs::File::open(path).map_err(io)?;
    let len = file.metadata().map_err(io)?.len();
    let mut reader = BufReader::new(file);
    let mut first = Vec::new();
    reader.read_until(b'\n', &mut first).map_err(io)?;
    let mut second = Vec::new();
    reader.read_until(b'\n', &mut second).map_err(io)?;
    let mut start = first;
    let head_len = start.len() + second.len();
    start.extend(second);
    let header = parse(&start)?.header;
    // A footer is a few KB; the last 64 KB after the header hold it.
    let tail_len = (len.saturating_sub(head_len as u64)).min(64 << 10);
    let mut tail = Vec::new();
    let mut file = reader.into_inner();
    file.seek(SeekFrom::End(-(tail_len as i64))).map_err(io)?;
    file.take(tail_len).read_to_end(&mut tail).map_err(io)?;
    Ok((header, footer_of(&tail).map(|(f, _)| f)))
}

/// Read a run file whole.
pub fn read(path: &Path) -> Result<RunFile, ReadError> {
    let bytes =
        std::fs::read(path).map_err(|e| ReadError::Io(format!("{}: {e}", path.display())))?;
    parse(&bytes)
}

/// Read a run file from its bytes.
pub fn parse(bytes: &[u8]) -> Result<RunFile, ReadError> {
    let (first, rest) = line(bytes).ok_or(ReadError::NotARunFile)?;
    let first = std::str::from_utf8(first).map_err(|_| ReadError::NotARunFile)?;
    let number = first.strip_prefix(MAGIC).ok_or(ReadError::NotARunFile)?;
    if number != FORMAT.to_string() {
        return Err(ReadError::UnknownFormat(number.to_owned()));
    }
    let (header, body) = line(rest).ok_or_else(|| ReadError::Header("no header".into()))?;
    let header: Header =
        serde_json::from_slice(header).map_err(|e| ReadError::Header(e.to_string()))?;
    let width = header.row_bytes.max(FIXED_BYTES);
    let (rows, footer) = match footer_of(body) {
        Some((footer, len)) => (&body[..body.len() - len], Some(footer)),
        None => (before_cut_footer(body, width), None),
    };
    Ok(RunFile {
        rows: decode_rows(rows, width),
        header,
        footer,
    })
}

/// Rows as stored, `width` bytes each; a part row at the end is left out.
pub fn decode_rows(rows: &[u8], width: usize) -> Vec<RowData> {
    let width = width.max(FIXED_BYTES);
    let entries = (width - FIXED_BYTES) / 4;
    rows.chunks_exact(width)
        .map(|r| RowData {
            t_ms: u32::from_le_bytes([r[0], r[1], r[2], r[3]]),
            counted_ms: u32::from_le_bytes([r[4], r[5], r[6], r[7]]),
            step: r[8],
            status: RowStatus::of_code(r[9]),
            retries: r[10],
            flags: r[11],
            values: (0..entries)
                .map(|n| {
                    let at = FIXED_BYTES + 4 * n;
                    f32::from_le_bytes([r[at], r[at + 1], r[at + 2], r[at + 3]])
                })
                .collect(),
        })
        .collect()
}

/// The first line and what follows it.
fn line(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = bytes.iter().position(|b| *b == b'\n')?;
    Some((&bytes[..end], &bytes[end + 1..]))
}

/// How a footer begins: it is written in one piece after the last whole
/// row, its first key `ended`.
const FOOTER_START: &[u8] = b"{\"ended\":";

/// The rows of a file cut short, without the start of a footer it was
/// cut in the middle of writing. A row that began with these bytes would
/// have a time of about 21 days and the same next five bytes.
fn before_cut_footer(body: &[u8], width: usize) -> &[u8] {
    let mut at = 0;
    while at + width <= body.len() {
        if body[at..].starts_with(FOOTER_START) {
            break;
        }
        at += width;
    }
    &body[..at]
}

/// The footer at the end of `body`, and the bytes it takes, if there is
/// a whole one.
fn footer_of(body: &[u8]) -> Option<(Footer, usize)> {
    let n = body.len();
    if n < 8 || &body[n - 4..] != END_MARK {
        return None;
    }
    let len = u32::from_le_bytes([body[n - 8], body[n - 7], body[n - 6], body[n - 5]]);
    let len = usize::try_from(len).ok()?;
    let start = n.checked_sub(8 + len)?;
    let footer = serde_json::from_slice(&body[start..n - 8]).ok()?;
    Some((footer, len + 8))
}

/// What steps a run went through, from its rows: for each step, when it
/// started, its counted time at its end, and its retries.
#[derive(Clone, Debug, Default)]
pub struct Steps {
    steps: Vec<StepRecord>,
    /// The retries at the start of the step being tracked.
    retries_at_start: u8,
    last_step: Option<u8>,
}

impl Steps {
    /// Take one row's fixed columns.
    pub fn row(&mut self, t_ms: u32, step: u8, counted_ms: u32, retries: u8) {
        if step == NO_STEP {
            self.last_step = None;
            return;
        }
        if self.last_step != Some(step) || self.steps.is_empty() {
            self.steps.push(StepRecord {
                step,
                name: None,
                started_ms: u64::from(t_ms),
                counted_ms: 0,
                retries: 0,
            });
            self.retries_at_start = retries;
            self.last_step = Some(step);
        }
        if let Some(last) = self.steps.last_mut() {
            last.counted_ms = last.counted_ms.max(u64::from(counted_ms));
            last.retries = u32::from(retries.saturating_sub(self.retries_at_start));
        }
    }

    /// The steps, named from `names`.
    pub fn finish(mut self, names: &[String]) -> Vec<StepRecord> {
        for s in &mut self.steps {
            s.name = names.get(usize::from(s.step)).cloned();
        }
        self.steps
    }
}

#[cfg(test)]
mod tests {
    use vc_api::behavior::BehaviorId;

    use super::*;

    fn header(entries: usize) -> Header {
        Header {
            run: "20261213-101455-chamber-process".into(),
            system: "chamber".into(),
            behavior: "process".into(),
            behavior_title: Some("Run process".into()),
            started: Started {
                local: "2026-12-13T10:14:55+01:00".into(),
                cycle: 5,
            },
            user: Some("operator".into()),
            level: Some("operator".into()),
            tool_run: None,
            recipe: None,
            steps: vec!["Purge".into()],
            settings: Vec::new(),
            windows: Vec::new(),
            results: Vec::new(),
            period_ms: 100,
            held_period_ms: 1000,
            cycle_ms: 10,
            columns: (0..entries)
                .map(|n| Column {
                    name: format!("mfc{n}.flow"),
                    title: format!("MFC {n}"),
                    unit: Some("sccm".into()),
                    device: format!("mfc{n}"),
                    reading: "flow".into(),
                })
                .collect(),
            encoding: "raw".into(),
            row_bytes: row_bytes(entries),
            version: "0.12.0".into(),
        }
    }

    fn row(t_ms: u32, values: &[f32]) -> Row {
        let mut row = Row::new(0, BehaviorId(0), 1);
        row.t_ms = t_ms;
        row.counted_ms = t_ms / 2;
        row.step = 0;
        row.status = RowStatus::Held;
        row.retries = 1;
        row.flags = 1;
        for v in values {
            row.push(Some(*v));
        }
        row
    }

    fn footer() -> Footer {
        Footer {
            ended: "2026-12-13T10:15:55+01:00".into(),
            outcome: "succeeded".into(),
            cause: None,
            retries: 1,
            rows: 2,
            lost_rows: 0,
            duration_ms: 60_000,
            steps: Vec::new(),
            results: Vec::new(),
        }
    }

    fn file(with_footer: bool) -> Vec<u8> {
        let mut bytes = header_bytes(&header(2));
        push_row(&mut bytes, &row(0, &[1.0, f32::NAN]));
        push_row(&mut bytes, &row(100, &[2.0, 3.5]));
        if with_footer {
            bytes.extend(footer_bytes(&footer()));
        }
        bytes
    }

    #[test]
    fn a_file_reads_back_as_written() {
        let read = parse(&file(true)).expect("reads");
        assert_eq!(read.header, header(2));
        assert_eq!(read.footer, Some(footer()));
        assert_eq!(read.rows.len(), 2);
        let r = &read.rows[1];
        assert_eq!(
            (r.t_ms, r.counted_ms, r.step, r.status, r.retries, r.flags),
            (100, 50, 0, Some(RowStatus::Held), 1, 1)
        );
        assert_eq!(r.values, [2.0, 3.5]);
        assert!(read.rows[0].values[1].is_nan());
    }

    #[test]
    fn the_first_two_lines_are_text() {
        let bytes = file(true);
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("VCRUN 1"));
        let header: serde_json::Value =
            serde_json::from_str(lines.next().expect("a header")).expect("JSON");
        assert_eq!(header["run"], "20261213-101455-chamber-process");
        assert_eq!(header["row_bytes"], 20);
    }

    #[test]
    fn a_file_cut_anywhere_in_its_last_row_or_footer_reads_its_whole_rows() {
        let whole = file(true);
        let rows_end = file(false).len();
        let one_row = rows_end - row_bytes(2);
        for cut in one_row..whole.len() {
            let read = parse(&whole[..cut]).expect("reads");
            let expected = if cut < rows_end { 1 } else { 2 };
            assert_eq!(read.rows.len(), expected, "cut at {cut}");
            assert_eq!(read.footer, None, "cut at {cut}");
        }
    }

    #[test]
    fn an_unknown_format_is_refused_by_number_and_an_unknown_key_ignored() {
        let mut bytes = file(true);
        bytes[6] = b'2';
        assert_eq!(parse(&bytes), Err(ReadError::UnknownFormat("2".into())));
        assert_eq!(parse(b"hello\n"), Err(ReadError::NotARunFile));

        let mut value = serde_json::to_value(header(2)).expect("JSON");
        value["from_a_later_release"] = serde_json::json!(true);
        let mut bytes = format!("VCRUN 1\n{value}\n").into_bytes();
        push_row(&mut bytes, &row(0, &[1.0, 2.0]));
        let read = parse(&bytes).expect("reads");
        assert_eq!(read.header, header(2));
        assert_eq!(read.rows.len(), 1);
    }

    #[test]
    fn steps_are_taken_from_the_rows() {
        let mut steps = Steps::default();
        for (t, step, counted, retries) in [
            (0, NO_STEP, 0, 0),
            (100, 0, 0, 0),
            (200, 0, 100, 0),
            (300, 0, 100, 1),
            (400, 0, 180, 1),
            (500, 1, 0, 1),
            (600, 1, 90, 1),
            (700, NO_STEP, 0, 1),
        ] {
            steps.row(t, step, counted, retries);
        }
        let names = ["Purge".to_owned(), "Etch".to_owned()];
        let got: Vec<(u8, Option<String>, u64, u64, u32)> = steps
            .finish(&names)
            .into_iter()
            .map(|s| (s.step, s.name, s.started_ms, s.counted_ms, s.retries))
            .collect();
        assert_eq!(
            got,
            [
                (0, Some("Purge".into()), 100, 180, 1),
                (1, Some("Etch".into()), 500, 90, 0)
            ]
        );
    }
}
