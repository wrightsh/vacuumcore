//! What the process data chart draws, from a run file, with no screen
//! (Goal 12, D138): each entry's line, broken where rows are missing or a
//! value is not valid; the steps; the time Held; the retries; and a line
//! cut down to the minimum and maximum of each pixel column, so an hour
//! of rows at 10 ms draws as fast as a minute. With several runs: lining
//! them up by step, and the recipe values and settings that are not the
//! same in all. Goal 13: the windows, and the results as a table reads
//! them.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;
use vc_api::process_data::{FLAG_ON_HOLD, NO_STEP, RowStatus, Verdict, window_of};
use vc_gateway::run_file::{RecipeHeader, ResultRecord, RunFile, SettingHeader};

/// One entry of the log shape as lines to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    /// `mfc_ar.flow`.
    pub name: String,
    pub title: String,
    pub unit: Option<String>,
    pub device: String,
    /// A setpoint is drawn dashed, a readback solid.
    pub setpoint: bool,
    /// Runs of points, `[seconds since the start, value]`, between gaps.
    pub segments: Vec<Vec<[f64; 2]>>,
}

impl Series {
    /// The value at `t` seconds: the last row at or before it, if `t` is
    /// not in a gap.
    pub fn value_at(&self, t: f64) -> Option<f64> {
        self.segments.iter().find_map(|seg| {
            let (first, last) = (seg.first()?, seg.last()?);
            if t < first[0] || t > last[0] {
                return None;
            }
            let n = seg.partition_point(|p| p[0] <= t);
            seg.get(n.checked_sub(1)?).map(|p| p[1])
        })
    }

    /// Whether `t` falls between two of the line's segments: rows are
    /// missing there, or have no valid value.
    pub fn in_gap(&self, t: f64) -> bool {
        let first = self.segments.first().and_then(|s| s.first());
        let last = self.segments.last().and_then(|s| s.last());
        match (first, last) {
            (Some(a), Some(b)) => t >= a[0] && t <= b[0] && self.value_at(t).is_none(),
            _ => false,
        }
    }
}

/// A part of the run with one step: before the steps, a step, or after.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// From 0; `None` before or after the steps.
    pub step: Option<u8>,
    /// The step's name, `Step n` when the run has no names.
    pub name: Option<String>,
    pub start: f64,
    pub end: f64,
}

/// A run, ready to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartData {
    pub series: Vec<Series>,
    pub parts: Vec<Part>,
    /// Spans of seconds the run was Held.
    pub held: Vec<(f64, f64)>,
    /// When a retry began, and its count.
    pub retries: Vec<(f64, u8)>,
    /// The last row's time.
    pub end: f64,
    /// Rows missing in the file: lost, or a gap longer than the period.
    pub gaps: usize,
    /// The recipe the run started on, with every value it used.
    pub recipe: Option<RecipeHeader>,
    /// Spans of seconds a window ran, with its name (Goal 13, D143).
    pub windows: Vec<(f64, f64, String)>,
    /// Its system's settings as the run started (Goal 13).
    pub settings: Vec<SettingHeader>,
    /// Its results, as the table under the chart reads them (D148).
    pub results: Vec<ResultLine>,
}

/// One result of a run, or of a step of it, as the table under the
/// chart shows it (Goal 13, D148): each a text, `—` where there is none.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultLine {
    /// The title, or the name.
    pub label: String,
    /// `Step 2 · 50 sccm`, or empty for a result of the run.
    pub step: String,
    /// `49.98 sccm`, or `—` with no value.
    pub value: String,
    pub expected: String,
    /// `+0.04 %`.
    pub error: String,
    /// `≤ 10 mTorr/min`, `−5 to 15 mTorr/min`, `± 2 %`.
    pub limit: String,
    /// `None` with no value: then `reason` says why.
    pub verdict: Option<Verdict>,
    pub reason: Option<String>,
    /// What went into it, on a line of its own.
    pub inputs: String,
}

/// A number with at most four significant figures, as a person reads it:
/// `49.98`, `7.5`, `1.25e-4`.
pub fn figures(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return if v == 0.0 { "0".into() } else { v.to_string() };
    }
    let magnitude = v.abs().log10().floor();
    if !(-3.0..6.0).contains(&magnitude) {
        let text = format!("{v:.3e}");
        // `1.250e-4` as `1.25e-4`.
        return match text.split_once('e') {
            Some((m, e)) if m.contains('.') => {
                format!("{}e{e}", m.trim_end_matches('0').trim_end_matches('.'))
            }
            _ => text,
        };
    }
    let decimals = (3.0 - magnitude).max(0.0) as usize;
    let text = format!("{v:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

/// The results of `file` as lines of the table, in the footer's order.
fn result_lines(file: &RunFile) -> Vec<ResultLine> {
    let h = &file.header;
    let Some(footer) = &file.footer else {
        return Vec::new();
    };
    let with = |v: f64, unit: &str| format!("{} {unit}", figures(v));
    footer
        .results
        .iter()
        .map(|r: &ResultRecord| {
            let spec = h.results.iter().find(|s| s.name == r.name);
            let label = spec
                .and_then(|s| s.title.clone())
                .unwrap_or_else(|| r.name.clone());
            let step = r
                .step
                .map_or(String::new(), |s| match h.steps.get(usize::from(s)) {
                    Some(name) => format!("Step {} · {name}", u16::from(s) + 1),
                    None => format!("Step {}", u16::from(s) + 1),
                });
            let dash = || "—".to_owned();
            let limit = match (r.min, r.max, r.tolerance_pct) {
                (_, _, Some(t)) => format!("± {} %", figures(t)),
                (Some(lo), Some(hi), _) => format!("{} to {}", figures(lo), with(hi, &r.unit)),
                (Some(lo), None, _) => format!("≥ {}", with(lo, &r.unit)),
                (None, Some(hi), _) => format!("≤ {}", with(hi, &r.unit)),
                (None, None, None) => dash(),
            };
            // What went into it.
            let variable_unit = spec
                .and_then(|s| h.columns.get(s.column))
                .and_then(|c| c.unit.clone());
            let mut inputs = Vec::new();
            if let (Some(slope), Some(rows), Some(window)) = (r.slope, r.rows, r.window_s) {
                let per_s = match &variable_unit {
                    Some(u) => format!("{u}/s"),
                    None => "/s".into(),
                };
                inputs.push(format!(
                    "slope {} {per_s} over {rows} rows, {} s",
                    figures(slope),
                    figures(window)
                ));
            }
            if let Some(v) = r.volume {
                inputs.push(format!("volume {} l", figures(v)));
            }
            if let Some(t) = r.temperature {
                let reference = r.reference_c.unwrap_or(0.0);
                inputs.push(format!(
                    "gas at {} °C, sccm at {} °C",
                    figures(t),
                    figures(reference)
                ));
            }
            if let Some(sub) = r.subtracted {
                let name = spec.and_then(|s| s.subtract.clone()).unwrap_or_default();
                inputs.push(format!("less {name} {} Torr/s", figures(sub)));
            }
            ResultLine {
                label,
                step,
                value: r.value.map_or_else(dash, |v| with(v, &r.unit)),
                expected: r.expected.map_or_else(dash, |v| with(v, &r.unit)),
                error: r.error_pct.map_or_else(dash, |e| {
                    let sign = if e > 0.0 { "+" } else { "" };
                    format!("{sign}{} %", figures(e))
                }),
                limit,
                verdict: r.verdict,
                reason: r.reason.clone(),
                inputs: inputs.join(" · "),
            }
        })
        .collect()
}

impl ChartData {
    pub fn from_file(file: &RunFile) -> Self {
        let h = &file.header;
        let rows = &file.rows;
        let secs = |t_ms: u32| f64::from(t_ms) / 1000.0;
        // A gap before row `i`: longer than the period that applied after
        // the row before it, with a cycle to spare. Edge rows only come
        // sooner, never later.
        let gap: Vec<bool> = (0..rows.len())
            .map(|i| {
                let Some(prev) = i.checked_sub(1).map(|p| &rows[p]) else {
                    return false;
                };
                let held = prev.status == Some(RowStatus::Held) && prev.flags & FLAG_ON_HOLD == 0;
                let period = if held { h.held_period_ms } else { h.period_ms };
                let dt = u64::from(rows[i].t_ms.saturating_sub(prev.t_ms));
                dt > period + h.cycle_ms
            })
            .collect();
        let series = h
            .columns
            .iter()
            .enumerate()
            .map(|(c, column)| {
                let mut segments: Vec<Vec<[f64; 2]>> = Vec::new();
                let mut current: Vec<[f64; 2]> = Vec::new();
                for (row, gap) in rows.iter().zip(&gap) {
                    let v = row.values.get(c).copied().unwrap_or(f32::NAN);
                    if (*gap || !v.is_finite()) && !current.is_empty() {
                        segments.push(std::mem::take(&mut current));
                    }
                    if v.is_finite() {
                        current.push([secs(row.t_ms), f64::from(v)]);
                    }
                }
                if !current.is_empty() {
                    segments.push(current);
                }
                Series {
                    name: column.name.clone(),
                    title: column.title.clone(),
                    unit: column.unit.clone(),
                    device: column.device.clone(),
                    setpoint: column.reading == "setpoint",
                    segments,
                }
            })
            .collect();

        let mut parts: Vec<Part> = Vec::new();
        let mut held = Vec::new();
        let mut held_from: Option<f64> = None;
        let mut retries = Vec::new();
        let mut last_retries = 0;
        for row in rows {
            let t = secs(row.t_ms);
            let step = (row.step != NO_STEP).then_some(row.step);
            if parts.last().is_none_or(|p| p.step != step) {
                if let Some(p) = parts.last_mut() {
                    p.end = t;
                }
                let name = step.map(|s| {
                    h.steps
                        .get(usize::from(s))
                        .cloned()
                        .unwrap_or_else(|| format!("Step {}", u16::from(s) + 1))
                });
                parts.push(Part {
                    step,
                    name,
                    start: t,
                    end: t,
                });
            } else if let Some(p) = parts.last_mut() {
                p.end = t;
            }
            match (row.status == Some(RowStatus::Held), held_from) {
                (true, None) => held_from = Some(t),
                (false, Some(from)) => {
                    held.push((from, t));
                    held_from = None;
                }
                _ => {}
            }
            if row.retries > last_retries {
                retries.push((t, row.retries));
            }
            last_retries = row.retries;
        }
        let end = rows.last().map_or(0.0, |r| secs(r.t_ms));
        if let Some(from) = held_from {
            held.push((from, end));
        }
        // Each stretch of rows with a window's number, to the next row.
        let mut windows: Vec<(f64, f64, String)> = Vec::new();
        let mut open: Option<(u8, f64)> = None;
        for row in rows {
            let t = secs(row.t_ms);
            let n = window_of(row.flags);
            match open {
                Some((m, _)) if m == n => continue,
                Some((m, from)) => {
                    let name = h.windows.get(usize::from(m) - 1).cloned();
                    windows.push((from, t, name.unwrap_or_else(|| format!("Window {m}"))));
                    open = None;
                }
                None => {}
            }
            if n != 0 {
                open = Some((n, t));
            }
        }
        if let Some((m, from)) = open {
            let name = h.windows.get(usize::from(m) - 1).cloned();
            windows.push((from, end, name.unwrap_or_else(|| format!("Window {m}"))));
        }
        ChartData {
            series,
            parts,
            held,
            retries,
            end,
            gaps: gap.iter().filter(|g| **g).count(),
            recipe: h.recipe.clone(),
            windows,
            settings: h.settings.clone(),
            results: result_lines(file),
        }
    }
}

/// Which part of a run a part is, to line runs up by: the part before
/// the steps, step `n` (and which time the run entered it, should it come
/// back to a step), or the part after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PartKey {
    Before,
    Step(u8, u16),
    After(u16),
}

impl ChartData {
    /// Whether the run went through any step.
    pub fn has_steps(&self) -> bool {
        self.parts.iter().any(|p| p.step.is_some())
    }

    /// The key of each of [`ChartData::parts`].
    pub fn part_keys(&self) -> Vec<PartKey> {
        let mut seen: BTreeMap<PartKey, u16> = BTreeMap::new();
        let mut stepped = false;
        self.parts
            .iter()
            .map(|p| {
                let base = match p.step {
                    None if !stepped => return PartKey::Before,
                    None => PartKey::After(0),
                    Some(n) => {
                        stepped = true;
                        PartKey::Step(n, 0)
                    }
                };
                let k = seen.entry(base).or_insert(0);
                let key = match base {
                    PartKey::Step(n, _) => PartKey::Step(n, *k),
                    _ => PartKey::After(*k),
                };
                *k += 1;
                key
            })
            .collect()
    }
}

/// One part of the line-up: where it starts on the X axis and how wide
/// it is, the widest of the runs' parts with its key.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub key: PartKey,
    pub start: f64,
    pub width: f64,
    /// The step's name, from the first run with the step.
    pub name: Option<String>,
}

/// Runs lined up by step (D138): each part starts at the same X in every
/// run, and is as wide as the longest of them; step `n` of one run is
/// over step `n` of another, whatever the recipe. The parts are in the
/// order the runs went through them, so a repeating behavior's steps
/// come round again in turn. A run with no steps takes no part: it is
/// drawn on its own time from 0 (Q8).
#[derive(Clone, Debug, PartialEq)]
pub struct LineUp {
    pub slots: Vec<Slot>,
}

impl LineUp {
    pub fn by_step<'a>(runs: impl IntoIterator<Item = &'a ChartData>) -> Self {
        let mut widest: HashMap<PartKey, (f64, Option<String>)> = HashMap::new();
        // Each run's parts in its order; a part no run before had goes
        // after the part the run was in before it.
        let mut order: Vec<PartKey> = Vec::new();
        for run in runs.into_iter().filter(|r| r.has_steps()) {
            let mut at = 0;
            for (part, key) in run.parts.iter().zip(run.part_keys()) {
                match order.iter().position(|k| *k == key) {
                    Some(i) => at = i + 1,
                    None => {
                        order.insert(at, key);
                        at += 1;
                    }
                }
                let slot = widest.entry(key).or_insert((0.0, None));
                slot.0 = slot.0.max(part.end - part.start);
                if slot.1.is_none() {
                    slot.1.clone_from(&part.name);
                }
            }
        }
        let mut start = 0.0;
        let slots = order
            .into_iter()
            .map(|key| {
                let (width, name) = widest.remove(&key).unwrap_or((0.0, None));
                let slot = Slot {
                    key,
                    start,
                    width,
                    name,
                };
                start += width;
                slot
            })
            .collect();
        Self { slots }
    }

    fn start(&self, key: PartKey) -> f64 {
        self.slots
            .iter()
            .find(|s| s.key == key)
            .map_or(0.0, |s| s.start)
    }

    /// How much to add to the times of each of `run`'s parts.
    fn shifts(&self, run: &ChartData) -> Vec<f64> {
        if !run.has_steps() {
            return vec![0.0; run.parts.len()];
        }
        run.parts
            .iter()
            .zip(run.part_keys())
            .map(|(part, key)| self.start(key) - part.start)
            .collect()
    }
}

/// `run`'s lines on the X axis of `line_up`, or on its own time with
/// none. Lined up, a line also breaks where a part ends and the next is
/// moved by a different amount, as it may start later than the part
/// ended; where both move alike, as every part of one run alone does, the
/// line goes on.
pub fn lined_up(run: &ChartData, line_up: Option<&LineUp>) -> Vec<Series> {
    let Some(line_up) = line_up.filter(|_| run.has_steps()) else {
        return run.series.clone();
    };
    let shifts = line_up.shifts(run);
    let starts: Vec<f64> = run.parts.iter().map(|p| p.start).collect();
    // The part a time is in: the last that starts at or before it.
    let part_of = |t: f64| starts.partition_point(|s| *s <= t).saturating_sub(1);
    run.series
        .iter()
        .map(|s| {
            let mut segments = Vec::new();
            for seg in &s.segments {
                let mut current: Vec<[f64; 2]> = Vec::new();
                let mut part = None;
                for p in seg {
                    let k = part_of(p[0]);
                    let moved = |q: usize| shifts.get(q) != shifts.get(k);
                    if part.is_some_and(moved) && !current.is_empty() {
                        segments.push(std::mem::take(&mut current));
                    }
                    part = Some(k);
                    let shift = shifts.get(k).copied().unwrap_or(0.0);
                    current.push([p[0] + shift, p[1]]);
                }
                if !current.is_empty() {
                    segments.push(current);
                }
            }
            Series {
                segments,
                ..s.clone()
            }
        })
        .collect()
}

/// `t` seconds into `run` on the X axis of `line_up`.
pub fn x_of(run: &ChartData, line_up: Option<&LineUp>, t: f64) -> f64 {
    let Some(line_up) = line_up else {
        return t;
    };
    let k = run
        .parts
        .partition_point(|p| p.start <= t)
        .saturating_sub(1);
    t + line_up.shifts(run).get(k).copied().unwrap_or(0.0)
}

/// A recipe value or a setting that is not the same in every run (D140,
/// Goal 13).
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    /// `Recipe`, `Run`, the step: `Step 2 · Descum`, or `Setting`.
    pub place: String,
    pub param: String,
    /// One per run, as written; `—` where the run has none.
    pub values: Vec<String>,
}

/// The recipe values and settings not the same in all of `runs`, each
/// run's recipe and settings from its header, an asked value as the run
/// used it: by the recipe's name, the run values, each step by number,
/// then the settings. Empty when they are the same throughout. Steps are
/// matched by number, as on the chart.
pub fn differences(runs: &[(Option<&RecipeHeader>, &[SettingHeader])]) -> Vec<Difference> {
    // Every value of each run, by (place order, place, param).
    type Key = (usize, String, String);
    let values: Vec<BTreeMap<Key, String>> = runs
        .iter()
        .map(|(recipe, settings)| {
            let mut v = recipe_values(*recipe);
            for s in *settings {
                let mut text = match &s.unit {
                    Some(unit) => format!("{} {unit}", figures(s.value)),
                    None => figures(s.value),
                };
                if s.default {
                    text.push_str(" (default)");
                }
                let name = s.title.clone().unwrap_or_else(|| s.name.clone());
                v.insert((usize::MAX, "Setting".into(), name), text);
            }
            v
        })
        .collect();
    let mut keys: Vec<&Key> = values.iter().flat_map(BTreeMap::keys).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter_map(|key| {
            let row: Vec<String> = values
                .iter()
                .map(|v| v.get(key).cloned().unwrap_or_else(|| "—".into()))
                .collect();
            row.iter().any(|v| *v != row[0]).then(|| Difference {
                place: key.1.clone(),
                param: key.2.clone(),
                values: row,
            })
        })
        .collect()
}

fn recipe_values(recipe: Option<&RecipeHeader>) -> BTreeMap<(usize, String, String), String> {
    let mut out = BTreeMap::new();
    let Some(r) = recipe else {
        return out;
    };
    // A whole number as a recipe has it, `300`, not as a float, `300.0`.
    let text = |v: &Value| match v {
        Value::Null => "—".to_owned(),
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
            _ => n.to_string(),
        },
        other => other.to_string(),
    };
    out.insert((0, "Recipe".into(), "name".into()), r.name.clone());
    if let Some(run) = r.values.get("run").and_then(Value::as_object) {
        for (param, v) in run {
            out.insert((1, "Run".into(), param.clone()), text(v));
        }
    }
    let steps = r.values.get("steps").and_then(Value::as_array);
    let step_place = |i: usize| {
        let name = steps
            .and_then(|s| s.get(i))
            .and_then(|s| s.get("name"))
            .and_then(Value::as_str);
        match name {
            Some(n) => format!("Step {} · {n}", i + 1),
            None => format!("Step {}", i + 1),
        }
    };
    for (i, step) in steps.into_iter().flatten().enumerate() {
        for (param, v) in step.as_object().into_iter().flatten() {
            if param != "name" {
                out.insert((2 + i, step_place(i), param.clone()), text(v));
            }
        }
    }
    // An asked cell has its default, or null, in the values; the run used
    // the value asked.
    for a in r.asked.as_array().into_iter().flatten() {
        let (Some(param), Some(v)) = (a.get("param").and_then(Value::as_str), a.get("value"))
        else {
            continue;
        };
        let place = match a.get("step").and_then(Value::as_u64) {
            Some(i) => (2 + i as usize, step_place(i as usize)),
            None => (1, "Run".into()),
        };
        out.insert((place.0, place.1, param.to_owned()), text(v));
    }
    out
}

/// `points`, sorted by time, cut to what `columns` pixel columns from `x0`
/// to `x1` show: in each column the first, the minimum, the maximum, and
/// the last point, in time order, and one point either side of the range
/// so the line runs off the edge. Short lines are returned whole.
pub fn decimate(points: &[[f64; 2]], x0: f64, x1: f64, columns: usize) -> Vec<[f64; 2]> {
    let lo = points.partition_point(|p| p[0] < x0).saturating_sub(1);
    let hi = (points.partition_point(|p| p[0] <= x1) + 1).min(points.len());
    let Some(visible) = points.get(lo..hi) else {
        return Vec::new();
    };
    let columns = columns.max(1);
    if visible.len() <= 4 * columns || x1 <= x0 {
        return visible.to_vec();
    }
    let width = (x1 - x0) / columns as f64;
    let column = |x: f64| ((x - x0) / width).floor();
    let mut out = Vec::with_capacity(4 * columns + 2);
    let mut start = 0;
    while start < visible.len() {
        let c = column(visible[start][0]);
        let mut end = start + 1;
        while end < visible.len() && column(visible[end][0]) == c {
            end += 1;
        }
        let bucket = &visible[start..end];
        let (mut min, mut max) = (0, 0);
        for (i, p) in bucket.iter().enumerate() {
            if p[1] < bucket[min][1] {
                min = i;
            }
            if p[1] > bucket[max][1] {
                max = i;
            }
        }
        let mut keep = [0, min, max, bucket.len() - 1];
        keep.sort_unstable();
        let mut last = None;
        for i in keep {
            if last != Some(i) {
                out.push(bucket[i]);
                last = Some(i);
            }
        }
        start = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use vc_gateway::run_file::{Column, Header, RowData, Started};

    fn header(columns: &[(&str, Option<&str>, &str)]) -> Header {
        Header {
            run: "r".into(),
            system: "chamber".into(),
            behavior: "process".into(),
            behavior_title: None,
            started: Started {
                local: "2026-12-13T10:00:00.000-05:00".into(),
                cycle: 1,
            },
            user: None,
            level: None,
            tool_run: None,
            recipe: None,
            steps: vec!["Purge".into(), "Descum".into()],
            settings: Vec::new(),
            windows: Vec::new(),
            results: Vec::new(),
            period_ms: 100,
            held_period_ms: 1000,
            cycle_ms: 10,
            columns: columns
                .iter()
                .map(|(name, unit, reading)| Column {
                    name: (*name).into(),
                    title: (*name).into(),
                    unit: unit.map(Into::into),
                    device: name.split('.').next().unwrap().into(),
                    reading: (*reading).into(),
                })
                .collect(),
            encoding: "raw".into(),
            row_bytes: 0,
            version: "test".into(),
        }
    }

    fn row(t_ms: u32, step: u8, status: RowStatus, retries: u8, values: &[f32]) -> RowData {
        RowData {
            t_ms,
            counted_ms: t_ms,
            step,
            status: Some(status),
            retries,
            flags: 0,
            values: values.to_vec(),
        }
    }

    fn run() -> RunFile {
        use RowStatus::{Held, Running};
        RunFile {
            header: header(&[
                ("mfc_o2.setpoint", Some("sccm"), "setpoint"),
                ("mfc_o2.flow", Some("sccm"), "flow"),
                ("g_chamber.pressure", Some("mTorr"), "pressure"),
            ]),
            rows: vec![
                row(0, NO_STEP, Running, 0, &[0.0, 0.0, 760.0]),
                row(100, 0, Running, 0, &[50.0, 10.0, 700.0]),
                row(200, 0, Running, 0, &[50.0, 40.0, f32::NAN]),
                row(300, 1, Running, 0, &[50.0, 50.0, 20.0]),
                // Held: the held period applies.
                row(350, 1, Held, 0, &[50.0, 50.0, 21.0]),
                row(1350, 1, Held, 0, &[50.0, 49.0, 22.0]),
                row(1400, 1, Running, 1, &[50.0, 50.0, 20.0]),
                row(1500, 1, Running, 1, &[50.0, 50.0, 20.0]),
                // Rows lost here.
                row(2500, 1, Running, 1, &[50.0, 50.0, 20.0]),
                row(2600, NO_STEP, Running, 1, &[0.0, 0.0, 20.0]),
            ],
            footer: None,
        }
    }

    #[test]
    fn steps_held_and_retries_come_from_the_rows() {
        let d = ChartData::from_file(&run());
        let parts: Vec<(Option<u8>, Option<&str>, f64, f64)> = d
            .parts
            .iter()
            .map(|p| (p.step, p.name.as_deref(), p.start, p.end))
            .collect();
        assert_eq!(
            parts,
            [
                (None, None, 0.0, 0.1),
                (Some(0), Some("Purge"), 0.1, 0.3),
                (Some(1), Some("Descum"), 0.3, 2.6),
                (None, None, 2.6, 2.6),
            ]
        );
        assert_eq!(d.held, [(0.35, 1.4)]);
        assert_eq!(d.retries, [(1.4, 1)]);
        assert_eq!(d.end, 2.6);
        assert!(d.series[0].setpoint && !d.series[1].setpoint);
    }

    #[test]
    fn a_line_breaks_at_a_missing_value_and_at_lost_rows_not_while_held() {
        let d = ChartData::from_file(&run());
        assert_eq!(
            d.gaps, 1,
            "only the lost rows; Held rows a second apart are not a gap"
        );
        let lens = |s: &Series| s.segments.iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(lens(&d.series[1]), [8, 2]);
        // The gauge had no value at 0.2 s.
        assert_eq!(lens(&d.series[2]), [2, 5, 2]);
        assert_eq!(d.series[1].value_at(0.25), Some(40.0));
        assert_eq!(d.series[1].value_at(2.0), None, "in the gap");
        assert_eq!(d.series[2].value_at(0.25), None, "no value");
        assert_eq!(d.series[1].value_at(5.0), None, "after the end");
        assert!(d.series[1].in_gap(2.0) && !d.series[1].in_gap(5.0));
        assert!(!d.series[1].in_gap(0.25));
    }

    /// A run with a part before the steps of `before` ms, then each of
    /// `steps` ms, then one row after; a row every 100 ms, the value its
    /// time in seconds.
    fn timed(before: u32, steps: &[u32]) -> ChartData {
        let mut rows = Vec::new();
        let mut t = 0;
        let mut add = |step: u8, len: u32| {
            for _ in 0..len / 100 {
                rows.push(row(t, step, RowStatus::Running, 0, &[t as f32 / 1000.0]));
                t += 100;
            }
        };
        add(NO_STEP, before);
        for (i, len) in steps.iter().enumerate() {
            add(i as u8, *len);
        }
        add(NO_STEP, 100);
        ChartData::from_file(&RunFile {
            header: header(&[("g.p", Some("Torr"), "pressure")]),
            rows,
            footer: None,
        })
    }

    #[test]
    fn runs_line_up_by_step_each_part_as_wide_as_its_longest() {
        // A waits 1 s and has a 2 s first step; B waits 3 s and has a
        // 1 s first step and a second step A does not have.
        let a = timed(1000, &[2000, 500]);
        let b = timed(3000, &[1000, 500, 400]);
        assert_eq!(
            a.part_keys(),
            [
                PartKey::Before,
                PartKey::Step(0, 0),
                PartKey::Step(1, 0),
                PartKey::After(0)
            ]
        );
        let line_up = LineUp::by_step([&a, &b]);
        // To the millisecond: the widths are sums of tenths.
        let ms = |x: f64| (x * 1000.0).round() as i64;
        let slots: Vec<(PartKey, i64, i64)> = line_up
            .slots
            .iter()
            .map(|s| (s.key, ms(s.start), ms(s.width)))
            .collect();
        assert_eq!(
            slots,
            [
                (PartKey::Before, 0, 3000),
                (PartKey::Step(0, 0), 3000, 2000),
                (PartKey::Step(1, 0), 5000, 500),
                (PartKey::Step(2, 0), 5500, 400),
                (PartKey::After(0), 5900, 0),
            ]
        );
        assert_eq!(line_up.slots[1].name.as_deref(), Some("Purge"));
        // Step 1 starts at 3 s for both: A's at 1 s moves by 2 s, B's
        // stays; A's line stops where its part ends and starts again.
        assert_eq!(x_of(&a, Some(&line_up), 1.0), 3.0);
        assert_eq!(x_of(&b, Some(&line_up), 3.0), 3.0);
        assert_eq!(x_of(&a, None, 1.0), 1.0);
        let lined = lined_up(&a, Some(&line_up));
        let first: Vec<f64> = lined[0].segments.iter().map(|s| s[0][0]).collect();
        // A's steps 1 and 2 move alike: one segment for both.
        assert_eq!(first.len(), 3, "a segment per move");
        assert_eq!(ms(first[1]), 3000);
        assert_eq!(lined[0].value_at(3.0), Some(1.0), "A at 1 s");
        assert_eq!(lined_up(&a, None), a.series);
    }

    /// A run of a repeating behavior: each of `steps` in turn, `times`
    /// times over, with a row outside the steps between rounds.
    fn repeating(steps: &[u32], times: usize) -> ChartData {
        let mut rows = Vec::new();
        let mut t = 0;
        let mut add = |step: u8, len: u32| {
            for _ in 0..len.div_ceil(100) {
                rows.push(row(t, step, RowStatus::Running, 0, &[t as f32 / 1000.0]));
                t += 100;
            }
        };
        for round in 0..times {
            if round > 0 {
                add(NO_STEP, 100);
            }
            for (i, len) in steps.iter().enumerate() {
                add(i as u8, *len);
            }
        }
        ChartData::from_file(&RunFile {
            header: header(&[("g.p", Some("Torr"), "pressure")]),
            rows,
            footer: None,
        })
    }

    #[test]
    fn a_repeating_behavior_lines_up_in_the_order_it_ran() {
        let a = repeating(&[500, 300], 2);
        let line_up = LineUp::by_step([&a]);
        let keys: Vec<PartKey> = line_up.slots.iter().map(|s| s.key).collect();
        assert_eq!(
            keys,
            [
                PartKey::Step(0, 0),
                PartKey::Step(1, 0),
                PartKey::After(0),
                PartKey::Step(0, 1),
                PartKey::Step(1, 1),
            ]
        );
        // One run lined up by step is on its own time, its lines unbroken.
        for t in [0.0, 0.6, 0.85, 1.0] {
            assert!((x_of(&a, Some(&line_up), t) - t).abs() < 1e-9, "{t}");
        }
        assert_eq!(lined_up(&a, Some(&line_up))[0].segments.len(), 1);
        // A run with fewer rounds fits in between.
        let b = repeating(&[500, 300], 1);
        let both = LineUp::by_step([&b, &a]);
        assert_eq!(both.slots.iter().map(|s| s.key).collect::<Vec<_>>(), keys);
    }

    #[test]
    fn a_run_with_no_steps_is_on_its_own_time_and_sets_no_width() {
        // A pump-down: 5 s with no step.
        let pump = timed(5000, &[]);
        assert!(!pump.has_steps());
        let descum = timed(1000, &[2000]);
        let line_up = LineUp::by_step([&pump, &descum]);
        let alone = LineUp::by_step([&descum]);
        assert_eq!(line_up, alone, "the pump-down takes no part");
        assert_eq!(x_of(&pump, Some(&line_up), 4.0), 4.0);
        assert_eq!(lined_up(&pump, Some(&line_up)), pump.series);
    }

    fn recipe(name: &str, values: serde_json::Value, asked: serde_json::Value) -> RecipeHeader {
        RecipeHeader {
            name: name.into(),
            hash: "h".into(),
            values,
            asked,
        }
    }

    #[test]
    fn the_recipe_values_that_differ_by_step_and_parameter() {
        use serde_json::json;
        let a = recipe(
            "descum",
            json!({"run": {"base": 0.001}, "steps": [
                {"name": "Purge", "flow": 20, "time": 30},
                {"name": "Descum", "power": 300, "time": null}]}),
            json!([{"step": 1, "param": "time", "value": 60, "from": "operator"}]),
        );
        let b = recipe(
            "descum",
            json!({"run": {"base": 0.001}, "steps": [
                {"name": "Purge", "flow": 20, "time": 30},
                {"name": "Descum", "power": 280.0, "time": null}]}),
            json!([{"step": 1, "param": "time", "value": 60, "from": "default"}]),
        );
        assert!(
            differences(&[(Some(&a), &[]), (Some(&a), &[])]).is_empty(),
            "the same"
        );
        assert!(differences(&[(Some(&a), &[]), (Some(&b), &[])]).len() == 1);
        let d = &differences(&[(Some(&a), &[]), (Some(&b), &[])])[0];
        assert_eq!(
            (d.place.as_str(), d.param.as_str(), d.values.clone()),
            ("Step 2 · Descum", "power", vec!["300".into(), "280".into()])
        );
        // The time asked differs; a run with no recipe has none.
        let c = recipe(
            "descum",
            a.values.clone(),
            json!([{"step": 1, "param": "time", "value": 90, "from": "operator"}]),
        );
        let d = differences(&[(Some(&a), &[]), (Some(&c), &[]), (None, &[])]);
        let rows: Vec<(&str, &str, Vec<&str>)> = d
            .iter()
            .map(|d| {
                (
                    d.place.as_str(),
                    d.param.as_str(),
                    d.values.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("Recipe", "name", vec!["descum", "descum", "—"]),
                ("Run", "base", vec!["0.001", "0.001", "—"]),
                ("Step 1 · Purge", "flow", vec!["20", "20", "—"]),
                ("Step 1 · Purge", "time", vec!["30", "30", "—"]),
                ("Step 2 · Descum", "power", vec!["300", "300", "—"]),
                ("Step 2 · Descum", "time", vec!["60", "90", "—"]),
            ]
        );
    }

    #[test]
    fn a_number_keeps_four_figures() {
        assert_eq!(figures(49.982_13), "49.98");
        assert_eq!(figures(7.5), "7.5");
        assert_eq!(figures(150.0), "150");
        assert_eq!(figures(1.25e-4), "1.25e-4");
        assert_eq!(figures(-0.0412), "-0.0412");
        assert_eq!(figures(0.0), "0");
    }

    /// A flow check of two steps: a leak-up for the run, then in each
    /// step a fill; the footer's results as the recorder wrote them.
    fn checked() -> RunFile {
        use vc_api::process_data::with_window;
        use vc_gateway::run_file::{Footer, ResultHeader};
        let mut h = header(&[("g_baratron.pressure", Some("Torr"), "pressure")]);
        h.windows = vec!["leak".into(), "fill".into()];
        let spec = |name: &str, kind: &str, window: u8, unit: &str| ResultHeader {
            name: name.into(),
            title: (name == "flow").then(|| "Flow".into()),
            kind: kind.into(),
            variable: "g_baratron.pressure".into(),
            column: 0,
            window: h.windows[usize::from(window) - 1].clone(),
            window_number: window,
            per_step: window == 2,
            unit: unit.into(),
            min: None,
            max: None,
            subtract: (kind == "flow").then(|| "leak_rate".into()),
            volume: None,
            temperature: None,
            reference_c: None,
            expected: None,
            tolerance_pct: None,
        };
        h.results = vec![
            spec("leak_rate", "rate", 1, "mTorr/min"),
            spec("flow", "flow", 2, "sccm"),
        ];
        h.settings = vec![SettingHeader {
            name: "volume".into(),
            title: Some("Chamber volume".into()),
            value: 20.0,
            unit: Some("l".into()),
            default: true,
        }];
        let mut rows = Vec::new();
        let mut add = |from: u32, to: u32, step: u8, window: u8| {
            for t in (from..to).step_by(100) {
                let mut r = row(t, step, RowStatus::Running, 0, &[0.1]);
                r.flags = with_window(0, window);
                rows.push(r);
            }
        };
        add(0, 1000, NO_STEP, 0);
        add(1000, 3000, NO_STEP, 1);
        add(3000, 3500, 0, 0);
        add(3500, 4500, 0, 2);
        add(4500, 5000, 1, 0);
        add(5000, 6000, 1, 2);
        add(6000, 6200, NO_STEP, 0);
        let record = |name: &str, step: Option<u8>| ResultRecord {
            name: name.into(),
            step,
            unit: if name == "flow" { "sccm" } else { "mTorr/min" }.into(),
            ..ResultRecord::default()
        };
        let results = vec![
            ResultRecord {
                value: Some(7.512),
                max: Some(10.0),
                verdict: Some(Verdict::InLimit),
                slope: Some(1.252e-4),
                rows: Some(20),
                window_s: Some(1.9),
                ..record("leak_rate", None)
            },
            ResultRecord {
                value: Some(49.982_13),
                expected: Some(50.0),
                error_pct: Some(-0.0357),
                tolerance_pct: Some(2.0),
                verdict: Some(Verdict::InLimit),
                volume: Some(20.0),
                temperature: Some(20.0),
                reference_c: Some(0.0),
                subtracted: Some(1.252e-4),
                ..record("flow", Some(0))
            },
            ResultRecord {
                reason: Some("rows were lost inside the window".into()),
                expected: Some(100.0),
                tolerance_pct: Some(2.0),
                ..record("flow", Some(1))
            },
        ];
        RunFile {
            header: h,
            rows,
            footer: Some(Footer {
                ended: "x".into(),
                outcome: "succeeded".into(),
                cause: None,
                retries: 0,
                rows: 62,
                lost_rows: 0,
                duration_ms: 6100,
                steps: Vec::new(),
                results,
            }),
        }
    }

    #[test]
    fn a_runs_windows_are_spans_with_their_names() {
        let d = ChartData::from_file(&checked());
        let spans: Vec<(f64, f64, &str)> = d
            .windows
            .iter()
            .map(|(a, b, n)| (*a, *b, n.as_str()))
            .collect();
        assert_eq!(
            spans,
            [(1.0, 3.0, "leak"), (3.5, 4.5, "fill"), (5.0, 6.0, "fill")]
        );
        // A file of 0.12 has none.
        assert!(ChartData::from_file(&run()).windows.is_empty());
    }

    #[test]
    fn each_result_is_a_line_with_what_went_into_it() {
        let d = ChartData::from_file(&checked());
        let shown: Vec<_> = d
            .results
            .iter()
            .map(|r| {
                (
                    r.label.as_str(),
                    r.step.as_str(),
                    r.value.as_str(),
                    r.expected.as_str(),
                    r.error.as_str(),
                    r.limit.as_str(),
                    r.verdict,
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "leak_rate",
                    "",
                    "7.512 mTorr/min",
                    "—",
                    "—",
                    "≤ 10 mTorr/min",
                    Some(Verdict::InLimit)
                ),
                (
                    "Flow",
                    "Step 1 · Purge",
                    "49.98 sccm",
                    "50 sccm",
                    "-0.0357 %",
                    "± 2 %",
                    Some(Verdict::InLimit)
                ),
                (
                    "Flow",
                    "Step 2 · Descum",
                    "—",
                    "100 sccm",
                    "—",
                    "± 2 %",
                    None
                ),
            ]
        );
        assert_eq!(
            d.results[0].inputs,
            "slope 1.252e-4 Torr/s over 20 rows, 1.9 s"
        );
        assert_eq!(
            d.results[1].inputs,
            "volume 20 l · gas at 20 °C, sccm at 0 °C · less leak_rate 1.252e-4 Torr/s"
        );
        assert_eq!(
            d.results[2].reason.as_deref(),
            Some("rows were lost inside the window")
        );
        assert!(ChartData::from_file(&run()).results.is_empty());
    }

    #[test]
    fn a_setting_that_differs_is_listed_after_the_recipe() {
        let one = checked().header.settings;
        let mut other = one.clone();
        other[0].value = 22.5;
        other[0].default = false;
        let d = differences(&[(None, &one), (None, &other)]);
        assert_eq!(d.len(), 1);
        assert_eq!(
            (
                d[0].place.as_str(),
                d[0].param.as_str(),
                d[0].values.clone()
            ),
            (
                "Setting",
                "Chamber volume",
                vec!["20 l (default)".into(), "22.5 l".into()]
            )
        );
        assert!(differences(&[(None, &one), (None, &one)]).is_empty());
    }

    #[test]
    fn a_long_line_keeps_each_columns_minimum_and_maximum() {
        // An hour at 10 ms, a slow sine with one spike.
        let mut points: Vec<[f64; 2]> = (0..360_000)
            .map(|i| {
                let t = f64::from(i) / 100.0;
                [t, (t / 300.0).sin()]
            })
            .collect();
        points[123_456][1] = 50.0;
        let out = decimate(&points, 0.0, 3600.0, 1000);
        assert!(out.len() <= 4 * 1000 + 2, "{}", out.len());
        assert!(out.iter().any(|p| p[1] == 50.0), "the spike is kept");
        assert!(out.windows(2).all(|w| w[0][0] <= w[1][0]), "in time order");
        assert_eq!(out.first(), points.first());
        assert_eq!(out.last(), points.last());
        // Zoomed in, a point either side of the range, and every point in it.
        let out = decimate(&points, 100.0, 101.0, 1000);
        assert_eq!(out.len(), 101 + 2);
        assert!(out[0][0] < 100.0 && out[out.len() - 1][0] > 101.0);
        assert!(decimate(&[], 0.0, 1.0, 10).is_empty());
    }
}
