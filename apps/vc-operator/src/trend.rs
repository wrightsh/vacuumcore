//! What the Results subtab draws, from the runs' indexes, with no screen
//! (Goal 13, D149): a point for each run and step that has the chosen
//! result, against when the run started; a series for each expected value
//! or step; the limits as lines that step where a run recorded another;
//! and the runs with no value, with their reasons.

use chrono::DateTime;
use vc_api::process_data::{RunResult, RunSummary, Verdict};

use crate::chart::figures;

/// What the Y axis shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Show {
    #[default]
    Value,
    /// The error in %, for a result with an expected value.
    Error,
}

/// One run's, or one step's, record of the chosen result.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// The run's id and its summary's place in the list.
    pub run: String,
    pub started: String,
    /// When it started, in days since 1970 (UTC).
    pub day: f64,
    pub recipe: Option<String>,
    pub step: Option<u8>,
    /// Its place in [`Trend::series`].
    pub series: usize,
    pub result: RunResult,
}

impl Point {
    /// What the Y axis shows of it; `None` with no value.
    pub fn y(&self, show: Show) -> Option<f64> {
        match show {
            Show::Value => self.result.value,
            Show::Error => self.result.error_pct,
        }
    }

    pub fn out_of_limit(&self) -> bool {
        self.result.verdict == Some(Verdict::OutOfLimit)
    }
}

/// The chosen result over the listed runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trend {
    /// Each series' name: `20 sccm`, `Step 2`, or the result's for one of
    /// the run. In order: by expected value, else by step.
    pub series: Vec<String>,
    /// Oldest first.
    pub points: Vec<Point>,
    pub unit: String,
    /// A record has an expected value: the error can be shown.
    pub has_expected: bool,
}

/// When `started` (RFC 3339) was, in days since 1970.
pub fn day_of(started: &str) -> Option<f64> {
    let t = DateTime::parse_from_rfc3339(started).ok()?;
    Some(t.timestamp_millis() as f64 / 86_400_000.0)
}

/// The result named `name` of each of `runs` that has it.
pub fn trend(runs: &[RunSummary], name: &str) -> Trend {
    let mut raw: Vec<(&RunSummary, &RunResult, f64)> = runs
        .iter()
        .flat_map(|run| {
            let day = day_of(&run.started);
            run.results
                .iter()
                .filter(move |r| r.name == name)
                .filter_map(move |r| Some((run, r, day?)))
        })
        .collect();
    raw.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.1.step.cmp(&b.1.step)));
    let unit = raw.first().map(|r| r.1.unit.clone()).unwrap_or_default();
    let has_expected = raw.iter().any(|r| r.1.expected.is_some());
    let per_step = raw.iter().any(|r| r.1.step.is_some());

    // The series' keys, sorted: by expected value, else by step.
    #[derive(Clone, Copy, PartialEq, PartialOrd)]
    enum Key {
        Run,
        Expected(f64),
        Step(u8),
        NoExpected,
    }
    let key = |r: &RunResult| match (per_step, has_expected, r.expected, r.step) {
        (false, _, _, _) => Key::Run,
        (true, true, Some(e), _) => Key::Expected(e),
        (true, true, None, _) => Key::NoExpected,
        (true, false, _, step) => Key::Step(step.unwrap_or(0)),
    };
    let mut keys: Vec<Key> = Vec::new();
    for (_, r, _) in &raw {
        let k = key(r);
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    keys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let series = keys
        .iter()
        .map(|k| match k {
            Key::Run => name.to_owned(),
            Key::Expected(e) => format!("{} {unit}", figures(*e)),
            Key::Step(s) => format!("Step {}", u16::from(*s) + 1),
            Key::NoExpected => "No expected value".to_owned(),
        })
        .collect();
    let points = raw
        .into_iter()
        .map(|(run, r, day)| Point {
            run: run.id.clone(),
            started: run.started.clone(),
            day,
            recipe: run.recipe.clone(),
            step: r.step,
            series: keys.iter().position(|k| *k == key(r)).unwrap_or(0),
            result: r.clone(),
        })
        .collect();
    Trend {
        series,
        points,
        unit,
        has_expected,
    }
}

/// A limit as a line over the points that have it, stepping where a run
/// recorded another: `[day, limit]` pairs, broken into parts where a
/// point has none.
pub type Staircase = Vec<Vec<[f64; 2]>>;

impl Trend {
    /// The limit lines of the points of `series` shown as `show`: for an
    /// error, ± the tolerance; for a value, the minimum and the maximum,
    /// or a flow's expected value ± its tolerance. Each a staircase.
    pub fn limits(&self, series: &[bool], show: Show) -> Vec<Staircase> {
        let mut out = Vec::new();
        // An error's limits are the same for every series; a value's are
        // its series' own.
        let groups: Vec<Vec<usize>> = match show {
            Show::Error => vec![(0..self.series.len()).filter(|s| series[*s]).collect()],
            Show::Value => (0..self.series.len())
                .filter(|s| series[*s])
                .map(|s| vec![s])
                .collect(),
        };
        type Pick = fn(&RunResult, Show) -> Option<f64>;
        let lower: Pick = |r, show| match (show, r.tolerance_pct) {
            (Show::Error, t) => t.map(|t| -t),
            (Show::Value, Some(t)) => r.expected.map(|e| e * (1.0 - t / 100.0)),
            (Show::Value, None) => r.min,
        };
        let upper: Pick = |r, show| match (show, r.tolerance_pct) {
            (Show::Error, t) => t,
            (Show::Value, Some(t)) => r.expected.map(|e| e * (1.0 + t / 100.0)),
            (Show::Value, None) => r.max,
        };
        for group in groups {
            let points: Vec<&Point> = self
                .points
                .iter()
                .filter(|p| group.contains(&p.series))
                .collect();
            for pick in [lower, upper] {
                let line = staircase(&points, |p| pick(&p.result, show));
                if !line.is_empty() {
                    out.push(line);
                }
            }
        }
        out
    }
}

impl Trend {
    /// Where a run with no value is marked: a little below the lowest
    /// value and limit of the series shown. From the data, not from the
    /// plot's bounds, which would grow to take the marks each frame.
    pub fn floor(&self, series: &[bool], show: Show, limits: &[Staircase]) -> f64 {
        let ys: Vec<f64> = self
            .points
            .iter()
            .filter(|p| series.get(p.series).copied().unwrap_or(false))
            .filter_map(|p| p.y(show))
            .chain(limits.iter().flatten().flatten().map(|p| p[1]))
            .filter(|y| y.is_finite())
            .collect();
        let lo = ys.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if !lo.is_finite() {
            return 0.0;
        }
        let span = if hi > lo { hi - lo } else { lo.abs().max(1.0) };
        lo - 0.08 * span
    }
}

/// `limit` of each of `points` (in time order) as a line held level from
/// one point to the next and stepping there; a point with none breaks it.
fn staircase(points: &[&Point], limit: impl Fn(&Point) -> Option<f64>) -> Staircase {
    let mut parts: Staircase = Vec::new();
    let mut current: Vec<[f64; 2]> = Vec::new();
    for p in points {
        match limit(p) {
            Some(l) => {
                if let Some(last) = current.last().copied() {
                    if last[1] != l {
                        current.push([p.day, last[1]]);
                    }
                }
                current.push([p.day, l]);
            }
            None => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    // A single point still draws: a short level line.
    for part in &mut parts {
        if part.len() == 1 {
            let p = part[0];
            part.push([p[0] + 0.25, p[1]]);
        }
    }
    parts
}

/// The table's rows as CSV: one per point, newest first.
pub fn csv(trend: &Trend, steps: &dyn Fn(&Point) -> String) -> String {
    let head = [
        "started",
        "recipe",
        "step",
        "series",
        "value",
        "unit",
        "expected",
        "error (%)",
        "min",
        "max",
        "tolerance (%)",
        "verdict",
        "reason",
        "run",
    ];
    let field = |t: &str| {
        if t.contains([',', '"', '\n']) {
            format!("\"{}\"", t.replace('"', "\"\""))
        } else {
            t.to_owned()
        }
    };
    let number = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
    let mut out = head.join(",");
    out.push('\n');
    for p in trend.points.iter().rev() {
        let r = &p.result;
        let cells = [
            field(&p.started),
            field(p.recipe.as_deref().unwrap_or_default()),
            field(&steps(p)),
            field(&trend.series[p.series]),
            number(r.value),
            field(&r.unit),
            number(r.expected),
            number(r.error_pct),
            number(r.min),
            number(r.max),
            number(r.tolerance_pct),
            r.verdict.map(|v| v.label().to_owned()).unwrap_or_default(),
            field(r.reason.as_deref().unwrap_or_default()),
            field(&p.run),
        ];
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use vc_api::process_data::RunEnd;

    fn run(id: &str, started: &str, results: Vec<RunResult>) -> RunSummary {
        RunSummary {
            id: id.into(),
            system: "chamber".into(),
            behavior: "flow_check_ar".into(),
            behavior_title: None,
            started: started.into(),
            ended: None,
            user: None,
            recipe: Some("ar_points".into()),
            recipe_hash: None,
            recipe_changed: false,
            end: RunEnd::Succeeded,
            cause: None,
            retries: 0,
            rows: 0,
            lost_rows: 0,
            duration_ms: None,
            unreadable: None,
            results,
        }
    }

    fn flow(step: u8, expected: f64, value: Option<f64>, tolerance: f64) -> RunResult {
        let error = value.map(|v| (v - expected) / expected * 100.0);
        RunResult {
            name: "flow".into(),
            step: Some(step),
            value,
            unit: "sccm".into(),
            expected: Some(expected),
            error_pct: error,
            tolerance_pct: Some(tolerance),
            verdict: error.map(|e| {
                if e.abs() <= tolerance {
                    Verdict::InLimit
                } else {
                    Verdict::OutOfLimit
                }
            }),
            reason: value.is_none().then(|| "the run ended failed".into()),
            ..RunResult::default()
        }
    }

    fn runs() -> Vec<RunSummary> {
        vec![
            // Listed newest first, as the run list has them.
            run(
                "c",
                "2026-12-03T09:00:00.000-05:00",
                vec![flow(0, 20.0, None, 3.0), flow(1, 100.0, None, 3.0)],
            ),
            run(
                "b",
                "2026-12-02T09:00:00.000-05:00",
                vec![
                    flow(0, 20.0, Some(20.1), 2.0),
                    flow(1, 100.0, Some(103.0), 2.0),
                ],
            ),
            run(
                "a",
                "2026-12-01T09:00:00.000-05:00",
                vec![
                    flow(0, 20.0, Some(19.9), 2.0),
                    flow(1, 100.0, Some(100.5), 2.0),
                ],
            ),
        ]
    }

    #[test]
    fn a_result_per_step_has_a_series_for_each_expected_value() {
        let t = trend(&runs(), "flow");
        assert_eq!(t.series, ["20 sccm", "100 sccm"]);
        assert_eq!((t.unit.as_str(), t.has_expected), ("sccm", true));
        let order: Vec<(&str, usize)> = t
            .points
            .iter()
            .map(|p| (p.run.as_str(), p.series))
            .collect();
        assert_eq!(
            order,
            [("a", 0), ("a", 1), ("b", 0), ("b", 1), ("c", 0), ("c", 1)]
        );
        // A day apart; the error shows when asked.
        assert!((t.points[2].day - t.points[0].day - 1.0).abs() < 1e-9);
        assert_eq!(t.points[3].y(Show::Value), Some(103.0));
        assert!((t.points[3].y(Show::Error).unwrap() - 3.0).abs() < 1e-9);
        assert!(t.points[3].out_of_limit() && !t.points[2].out_of_limit());
        assert_eq!(t.points[4].y(Show::Value), None, "no value");
        // A result the runs do not have: nothing.
        assert!(trend(&runs(), "leak_rate").points.is_empty());
    }

    #[test]
    fn a_result_of_the_run_or_without_expected_values_has_its_own_series() {
        let rate = |step: Option<u8>, v: f64| RunResult {
            name: "leak_rate".into(),
            step,
            value: Some(v),
            unit: "mTorr/min".into(),
            max: Some(10.0),
            verdict: Some(Verdict::InLimit),
            ..RunResult::default()
        };
        let once = [run("a", "2026-12-01T09:00:00Z", vec![rate(None, 7.5)])];
        let t = trend(&once, "leak_rate");
        assert_eq!(
            (t.series.clone(), t.has_expected),
            (vec!["leak_rate".to_owned()], false)
        );
        let stepped = [run(
            "a",
            "2026-12-01T09:00:00Z",
            vec![rate(Some(1), 7.6), rate(Some(0), 7.5)],
        )];
        assert_eq!(trend(&stepped, "leak_rate").series, ["Step 1", "Step 2"]);
    }

    #[test]
    fn a_limit_steps_where_a_run_recorded_another() {
        let t = trend(&runs(), "flow");
        // The error: ± the tolerance, 2 % then 3 % from run c.
        let limits = t.limits(&[true, true], Show::Error);
        assert_eq!(limits.len(), 2);
        let upper: Vec<[f64; 2]> = limits[1][0].clone();
        let (a, c) = (t.points[0].day, t.points[4].day);
        assert_eq!(upper.first(), Some(&[a, 2.0]));
        assert_eq!(upper.last(), Some(&[c, 3.0]));
        assert!(
            upper.contains(&[c, 2.0]),
            "held level to the step: {upper:?}"
        );
        // A value: each series' expected ± its tolerance.
        let limits = t.limits(&[false, true], Show::Value);
        assert_eq!(limits.len(), 2);
        assert_eq!(limits[0][0][0], [a, 98.0]);
        assert_eq!(limits[1][0][0], [a, 102.0]);
    }

    #[test]
    fn a_run_with_no_value_is_marked_below_the_data_wherever_the_plot_is() {
        let t = trend(&runs(), "flow");
        let both = [true, true];
        let limits = t.limits(&both, Show::Error);
        // Errors from -0.5 % to +3 %, limits ±3 %: 8 % of the 6 below -3.
        let floor = t.floor(&both, Show::Error, &limits);
        assert!((floor - (-3.0 - 0.48)).abs() < 1e-9, "{floor}");
        // The same every time it is asked: it does not run away.
        assert_eq!(t.floor(&both, Show::Error, &limits), floor);
        // Nothing shown: 0.
        assert_eq!(t.floor(&[false, false], Show::Value, &[]), 0.0);
    }

    #[test]
    fn the_table_as_csv_is_newest_first() {
        let t = trend(&runs(), "flow");
        let text = csv(&t, &|p| format!("Step {}", p.step.map_or(0, |s| s + 1)));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 7);
        assert!(lines[0].starts_with("started,recipe,step,series,value,unit,expected"));
        assert!(lines[1].contains(",the run ended failed,c"), "{}", lines[1]);
        assert!(
            lines[6].starts_with(
                "2026-12-01T09:00:00.000-05:00,ar_points,Step 1,20 sccm,19.9,sccm,20,"
            )
        );
        assert!(lines[3].contains(",out of limit,"), "{}", lines[3]);
    }
}
