//! What the process data chart draws, from a run file, with no screen
//! (Goal 12, D138): each entry's line, broken where rows are missing or a
//! value is not valid; the steps; the time Held; the retries; and a line
//! cut down to the minimum and maximum of each pixel column, so an hour
//! of rows at 10 ms draws as fast as a minute.

use vc_api::process_data::{FLAG_ON_HOLD, NO_STEP, RowStatus};
use vc_gateway::run_file::RunFile;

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
        ChartData {
            series,
            parts,
            held,
            retries,
            end,
            gaps: gap.iter().filter(|g| **g).count(),
        }
    }

    /// The units of `shown` series, in the order of their first entry:
    /// a pane each. `None` is a pane of values with no unit.
    pub fn units(&self, shown: impl Fn(&Series) -> bool) -> Vec<Option<String>> {
        let mut out: Vec<Option<String>> = Vec::new();
        for s in self.series.iter().filter(|s| shown(s)) {
            if !out.contains(&s.unit) {
                out.push(s.unit.clone());
            }
        }
        out
    }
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
    }

    #[test]
    fn a_pane_per_unit_of_what_is_shown() {
        let d = ChartData::from_file(&run());
        assert_eq!(
            d.units(|_| true),
            [Some("sccm".to_owned()), Some("mTorr".to_owned())]
        );
        assert_eq!(
            d.units(|s| s.unit.as_deref() != Some("sccm")),
            [Some("mTorr".to_owned())]
        );
        assert!(d.units(|_| false).is_empty());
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
