//! Results as a function of files (Goal 13 step 13.6, D144 to D147): a
//! known slope with noise, a flow with the leak-up subtracted, a
//! reference of 20 °C, each "no value", verdicts at and beside a limit, a
//! result per step and a step tried again, a grace time and a hold left
//! out, the index written again with results, and a 0.12 file with none.
//! Listing them (step 13.7, D148): a run's results from the index, the
//! filter "out of limit", and the export.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::PathBuf;

use vc_api::behavior::BehaviorId;
use vc_api::process_data::{FLAG_ON_HOLD, NO_STEP, Row, RowStatus, RunFilter, with_window};
use vc_gateway::results::{calculate, no_values};
use vc_gateway::run_file::{
    self, Column, Footer, Header, INDEX, ResultHeader, ResultRecord, RowData, SpecNumber, Started,
    Verdict,
};
use vc_gateway::runs::Runs;

const SUCCEEDED: &str = "succeeded";

fn column(name: &str, unit: &str) -> Column {
    let (device, reading) = name.split_once('.').unwrap();
    Column {
        name: name.into(),
        title: name.into(),
        unit: Some(unit.into()),
        device: device.into(),
        reading: reading.into(),
    }
}

/// A leak check's header: `g_chamber.pressure` and `g_baratron.pressure`
/// in Torr, windows `leak` (1) and `fill` (2), and `results`.
fn header(results: Vec<ResultHeader>, steps: usize) -> Header {
    Header {
        run: "20261215-101500-chamber-flow_check".into(),
        system: "chamber".into(),
        behavior: "flow_check".into(),
        behavior_title: None,
        started: Started {
            local: "2026-12-15T10:15:00.000-05:00".into(),
            cycle: 1,
        },
        user: None,
        level: None,
        tool_run: None,
        recipe: None,
        steps: (0..steps).map(|s| format!("Step {}", s + 1)).collect(),
        settings: Vec::new(),
        windows: vec!["leak".into(), "fill".into()],
        results,
        period_ms: 100,
        held_period_ms: 1000,
        cycle_ms: 10,
        columns: vec![
            column("g_chamber.pressure", "Torr"),
            column("g_baratron.pressure", "Torr"),
        ],
        encoding: "raw".into(),
        row_bytes: run_file::row_bytes(2),
        version: "test".into(),
    }
}

fn rate(name: &str, column: usize, window: u8, unit: &str) -> ResultHeader {
    ResultHeader {
        name: name.into(),
        title: None,
        kind: "rate".into(),
        variable: if column == 0 {
            "g_chamber.pressure"
        } else {
            "g_baratron.pressure"
        }
        .into(),
        column,
        window: ["", "leak", "fill"][usize::from(window)].into(),
        window_number: window,
        per_step: false,
        unit: unit.into(),
        min: None,
        max: None,
        subtract: None,
        volume: None,
        temperature: None,
        reference_c: None,
        expected: None,
        tolerance_pct: None,
    }
}

fn flow(subtract: Option<&str>, reference_c: Option<f64>) -> ResultHeader {
    ResultHeader {
        kind: "flow".into(),
        unit: "sccm".into(),
        subtract: subtract.map(Into::into),
        volume: Some(SpecNumber::Setting {
            setting: "volume".into(),
            value: Some(20.0),
        }),
        temperature: Some(SpecNumber::Number(20.0)),
        reference_c,
        expected: Some(SpecNumber::Number(100.0)),
        tolerance_pct: Some(SpecNumber::Number(2.0)),
        ..rate("flow", 1, 2, "sccm")
    }
}

/// Rows a test builds: one per period of 100 ms.
#[derive(Default)]
struct Rows {
    rows: Vec<RowData>,
    t: u32,
    counted: u32,
}

impl Rows {
    /// `n` rows in `window` (0 for none) and `step`, the two columns given
    /// by `chamber` and `baratron` of the time in s since the stretch began.
    fn add(
        &mut self,
        n: usize,
        window: u8,
        step: u8,
        chamber: impl Fn(f64) -> f64,
        baratron: impl Fn(f64) -> f64,
    ) -> &mut Self {
        let start = self.t;
        for _ in 0..n {
            let s = f64::from(self.t - start) / 1000.0;
            self.rows.push(RowData {
                t_ms: self.t,
                counted_ms: self.counted,
                step,
                status: Some(RowStatus::Running),
                retries: 0,
                flags: with_window(0, window),
                values: vec![chamber(s) as f32, baratron(s) as f32],
            });
            self.t += 100;
        }
        self
    }

    /// `n` rows outside any window, the gauges steady.
    fn gap(&mut self, n: usize, step: u8) -> &mut Self {
        self.add(n, 0, step, |_| 1e-4, |_| 0.0)
    }
}

/// 7.5 mTorr/min in Torr/s.
const LEAK: f64 = 7.5e-3 / 60.0;

/// The rise of 100 sccm into 20 l at 20 °C, sccm at 0 °C, in Torr/s.
fn rise_of(sccm: f64, reference_c: f64) -> f64 {
    sccm * 760.0 / 60_000.0 / 20.0 * (273.15 + 20.0) / (273.15 + reference_c)
}

/// A leak window of 60 s then a fill of 7 s at 100 sccm, both with the
/// leak-up: before and after them rows outside any window.
fn leak_and_fill(step: u8) -> Rows {
    let mut rows = Rows::default();
    let fill = rise_of(100.0, 0.0) + LEAK;
    rows.gap(5, step)
        .add(600, 1, step, |s| 5e-5 + LEAK * s, |_| 0.0)
        .gap(5, step)
        .add(70, 2, step, |_| 1e-2, |s| 1e-3 + fill * s)
        .gap(5, step);
    rows
}

fn only(records: &[ResultRecord], name: &str) -> ResultRecord {
    let found: Vec<_> = records.iter().filter(|r| r.name == name).collect();
    assert_eq!(found.len(), 1, "{name} in {records:?}");
    found[0].clone()
}

fn close(a: f64, b: f64, within: f64) -> bool {
    (a - b).abs() <= within * b.abs()
}

#[test]
fn a_rate_is_the_least_squares_slope_not_the_two_ends() {
    let mut leak = rate("leak_rate", 0, 1, "mTorr/min");
    leak.max = Some(SpecNumber::Number(10.0));
    let h = header(vec![leak], 0);
    // Every other row 20 µTorr high: the ends alone would be off by it.
    let mut rows = Rows::default();
    rows.gap(3, NO_STEP).add(
        600,
        1,
        NO_STEP,
        |s| {
            5e-5 + LEAK * s
                + if (s * 10.0).round() as i64 % 2 == 0 {
                    2e-5
                } else {
                    0.0
                }
        },
        |_| 0.0,
    );
    rows.rows.last_mut().unwrap().values[0] += 2e-5;
    let r = only(&calculate(&h, &rows.rows, SUCCEEDED, 0), "leak_rate");
    assert!(close(r.value.unwrap(), 7.5, 0.01), "{r:?}");
    assert_eq!(r.unit, "mTorr/min");
    assert_eq!(r.verdict, Some(Verdict::InLimit));
    assert_eq!((r.rows, r.max, r.reason), (Some(600), Some(10.0), None));
    assert!(close(r.window_s.unwrap(), 59.9, 1e-9));
    assert!(close(r.slope.unwrap(), LEAK, 0.01));
}

#[test]
fn a_flow_subtracts_the_leak_up_and_has_its_error() {
    let h = header(
        vec![
            rate("leak_rate", 0, 1, "mTorr/min"),
            flow(Some("leak_rate"), None),
        ],
        0,
    );
    let rows = leak_and_fill(NO_STEP);
    let records = calculate(&h, &rows.rows, SUCCEEDED, 0);
    assert_eq!(records.len(), 2);
    let f = only(&records, "flow");
    assert!(close(f.value.unwrap(), 100.0, 1e-3), "{f:?}");
    assert!(f.error_pct.unwrap().abs() < 0.1, "{f:?}");
    assert_eq!(f.verdict, Some(Verdict::InLimit));
    assert_eq!((f.expected, f.tolerance_pct), (Some(100.0), Some(2.0)));
    assert_eq!(
        (f.volume, f.temperature, f.reference_c),
        (Some(20.0), Some(20.0), Some(0.0))
    );
    assert!(close(f.subtracted.unwrap(), LEAK, 0.01));
    // Without the subtraction the leak-up reads as flow: 0.12 sccm here.
    let h = header(vec![flow(None, None)], 0);
    let f = only(&calculate(&h, &rows.rows, SUCCEEDED, 0), "flow");
    let leak_sccm = 20.0 * LEAK / 760.0 * 60_000.0 * 273.15 / 293.15;
    assert!(close(f.value.unwrap(), 100.0 + leak_sccm, 1e-3), "{f:?}");
    assert_eq!(f.subtracted, None);
}

#[test]
fn a_reference_of_20_c_reads_7_percent_more() {
    let h = header(
        vec![
            rate("leak_rate", 0, 1, "Torr/s"),
            flow(Some("leak_rate"), Some(20.0)),
        ],
        0,
    );
    let rows = leak_and_fill(NO_STEP);
    let f = only(&calculate(&h, &rows.rows, SUCCEEDED, 0), "flow");
    // The same rise is 100 sccm at 0 °C, so 107.3 at 20 °C: out of 2 %.
    assert!(
        close(f.value.unwrap(), 100.0 * 293.15 / 273.15, 1e-3),
        "{f:?}"
    );
    assert_eq!(f.verdict, Some(Verdict::OutOfLimit));
    assert_eq!(f.reference_c, Some(20.0));
}

fn reason(records: &[ResultRecord], name: &str) -> String {
    let r = only(records, name);
    assert_eq!((r.value, r.verdict), (None, None), "{r:?}");
    r.reason.unwrap()
}

#[test]
fn each_no_value_has_its_reason() {
    let h = header(
        vec![
            rate("leak_rate", 0, 1, "mTorr/min"),
            flow(Some("leak_rate"), None),
        ],
        0,
    );
    let rows = leak_and_fill(NO_STEP);

    // The run did not succeed: none, with the limits kept.
    let records = calculate(&h, &rows.rows, "failed", 0);
    assert_eq!(reason(&records, "flow"), "the run ended failed");
    assert_eq!(only(&records, "flow").tolerance_pct, Some(2.0));
    assert_eq!(
        reason(&calculate(&h, &rows.rows, "aborted", 0), "leak_rate"),
        "the run ended aborted"
    );

    // Rows lost inside the leak window: none, and the flow, which
    // subtracts it, none either.
    let mut lost = rows.rows.clone();
    lost.remove(300);
    let records = calculate(&h, &lost, SUCCEEDED, 1);
    assert_eq!(
        reason(&records, "leak_rate"),
        "rows were lost inside the window"
    );
    assert_eq!(
        reason(&records, "flow"),
        "leak_rate, which it subtracts, has no value"
    );
    // A row lost just before the window counts too.
    let mut lost = rows.rows.clone();
    lost.remove(4);
    assert_eq!(
        reason(&calculate(&h, &lost, SUCCEEDED, 1), "leak_rate"),
        "rows were lost inside the window"
    );
    // A gap where the run lost no row is not a loss.
    let mut late = rows.rows.clone();
    for r in &mut late[300..] {
        r.t_ms += 40;
    }
    assert!(
        only(&calculate(&h, &late, SUCCEEDED, 0), "leak_rate")
            .value
            .is_some()
    );
    // Lost elsewhere in the run: a value.
    let mut elsewhere = rows.rows.clone();
    elsewhere.remove(607);
    assert!(
        only(&calculate(&h, &elsewhere, SUCCEEDED, 1), "leak_rate")
            .value
            .is_some()
    );

    // Fewer than 10 rows.
    let mut short = Rows::default();
    short
        .gap(2, NO_STEP)
        .add(9, 1, NO_STEP, |s| s, |_| 0.0)
        .gap(2, NO_STEP);
    assert_eq!(
        reason(&calculate(&h, &short.rows, SUCCEEDED, 0), "leak_rate"),
        "the window has 9 rows, fewer than 10"
    );
    assert_eq!(
        reason(&calculate(&h, &short.rows, SUCCEEDED, 0), "flow"),
        "the window fill did not run"
    );

    // A NaN in the window.
    let mut nan = rows.rows.clone();
    nan[100].values[0] = f32::NAN;
    assert_eq!(
        reason(&calculate(&h, &nan, SUCCEEDED, 0), "leak_rate"),
        "a value in the window is not a number"
    );
    // A NaN in another column or outside the window: a value.
    nan[100].values[0] = 1e-4;
    nan[100].values[1] = f32::NAN;
    nan[2].values[0] = f32::NAN;
    assert!(
        only(&calculate(&h, &nan, SUCCEEDED, 0), "leak_rate")
            .value
            .is_some()
    );

    // A volume with no value when the run started.
    let mut no_volume = flow(None, None);
    no_volume.volume = Some(SpecNumber::Param {
        param: "volume".into(),
        value: None,
        steps: Vec::new(),
    });
    let h = header(vec![no_volume], 0);
    assert_eq!(
        reason(&calculate(&h, &rows.rows, SUCCEEDED, 0), "flow"),
        "the volume had no value when the run started"
    );

    // What the recorder writes when it could not keep the rows.
    let records = no_values(&h, "too long");
    assert_eq!(reason(&records, "flow"), "too long");
}

#[test]
fn a_limit_is_in_at_its_value_and_out_beside_it() {
    let rows = leak_and_fill(NO_STEP);
    let value = |min: Option<f64>, max: Option<f64>| {
        let mut r = rate("leak_rate", 0, 1, "mTorr/min");
        r.min = min.map(SpecNumber::Number);
        r.max = max.map(|m| SpecNumber::Setting {
            setting: "leak_rate_limit".into(),
            value: Some(m),
        });
        only(
            &calculate(&header(vec![r], 0), &rows.rows, SUCCEEDED, 0),
            "leak_rate",
        )
    };
    let v = value(None, None).value.unwrap();
    assert_eq!(value(None, None).verdict, Some(Verdict::NoLimit));
    assert_eq!(value(None, Some(v)).verdict, Some(Verdict::InLimit));
    assert_eq!(
        value(None, Some(v - 1e-9)).verdict,
        Some(Verdict::OutOfLimit)
    );
    assert_eq!(value(Some(v), None).verdict, Some(Verdict::InLimit));
    assert_eq!(
        value(Some(v + 1e-9), None).verdict,
        Some(Verdict::OutOfLimit)
    );
    assert_eq!(
        value(Some(v - 1.0), Some(v + 1.0)).verdict,
        Some(Verdict::InLimit)
    );
    assert_eq!(value(None, Some(v)).max, Some(v));
    // A setting with no value is no limit.
    let mut r = rate("leak_rate", 0, 1, "mTorr/min");
    r.max = Some(SpecNumber::Setting {
        setting: "leak_rate_limit".into(),
        value: None,
    });
    let r = only(
        &calculate(&header(vec![r], 0), &rows.rows, SUCCEEDED, 0),
        "leak_rate",
    );
    assert_eq!(r.verdict, Some(Verdict::NoLimit));
    // A flow with no tolerance has its error and no limit.
    let mut f = flow(None, None);
    f.tolerance_pct = None;
    let f = only(
        &calculate(&header(vec![f], 0), &rows.rows, SUCCEEDED, 0),
        "flow",
    );
    assert!(f.error_pct.is_some());
    assert_eq!(f.verdict, Some(Verdict::NoLimit));
}

#[test]
fn a_result_per_step_has_a_value_for_each_step_and_the_last_try_counts() {
    // The leak-up for the run, before the steps; a flow per step with the
    // expected flow a step parameter.
    let mut f = flow(Some("leak_rate"), None);
    f.per_step = true;
    f.expected = Some(SpecNumber::Param {
        param: "flow".into(),
        value: None,
        steps: vec![Some(100.0), Some(50.0), Some(20.0)],
    });
    let h = header(vec![f, rate("leak_rate", 0, 1, "mTorr/min")], 3);
    let mut rows = Rows::default();
    rows.gap(5, NO_STEP)
        .add(600, 1, NO_STEP, |s| 5e-5 + LEAK * s, |_| 0.0);
    // Step 0: 100 sccm. Step 1: a first try at twice the rise, a row of the
    // step outside the window, then the try that ended it at 50 sccm.
    // Step 2: its window never ran.
    for (step, sccm) in [(0, 100.0), (1, 100.0), (1, 50.0), (2, 0.0)] {
        let rise = rise_of(sccm, 0.0) + LEAK;
        rows.gap(5, step);
        if step < 2 {
            rows.add(80, 2, step, |_| 1e-2, |s| 1e-3 + rise * s);
        }
    }
    rows.gap(5, NO_STEP);
    let records = calculate(&h, &rows.rows, SUCCEEDED, 0);
    let steps: Vec<_> = records.iter().map(|r| (r.name.as_str(), r.step)).collect();
    assert_eq!(
        steps,
        [
            ("flow", Some(0)),
            ("flow", Some(1)),
            ("flow", Some(2)),
            ("leak_rate", None)
        ]
    );
    assert!(
        close(records[0].value.unwrap(), 100.0, 1e-3),
        "{:?}",
        records[0]
    );
    assert!(
        close(records[1].value.unwrap(), 50.0, 1e-3),
        "{:?}",
        records[1]
    );
    assert_eq!(
        (records[1].expected, records[1].rows),
        (Some(50.0), Some(80))
    );
    assert_eq!(records[1].verdict, Some(Verdict::InLimit));
    assert_eq!(
        records[2].reason.as_deref(),
        Some("the window fill did not run")
    );
    assert_eq!(records[2].expected, Some(20.0));
}

#[test]
fn rows_of_a_grace_time_and_of_a_hold_are_left_out() {
    let h = header(vec![rate("leak_rate", 0, 1, "mTorr/min")], 0);
    let mut rows = Rows::default();
    rows.gap(5, NO_STEP);
    // A counting wait: the counted time moves, except over five rows of
    // grace, where the gauge jumps; then a hold with the window's number
    // (on_hold running), where it jumps too.
    for i in 0..300u32 {
        let grace = (100..105).contains(&i);
        let held = (200..210).contains(&i);
        if !grace && !held {
            rows.counted += 100;
        }
        let s = f64::from(i) / 10.0;
        let jump = if grace || held { 1e-2 } else { 0.0 };
        rows.rows.push(RowData {
            t_ms: rows.t,
            counted_ms: rows.counted,
            step: NO_STEP,
            status: Some(if held {
                RowStatus::Held
            } else {
                RowStatus::Running
            }),
            retries: 0,
            flags: with_window(if held { FLAG_ON_HOLD } else { 0 }, 1),
            values: vec![(5e-5 + LEAK * s + jump) as f32, 0.0],
        });
        rows.t += 100;
    }
    rows.gap(5, NO_STEP);
    let r = only(&calculate(&h, &rows.rows, SUCCEEDED, 0), "leak_rate");
    assert!(close(r.value.unwrap(), 7.5, 1e-3), "{r:?}");
    assert_eq!(r.rows, Some(285));
}

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn row_of(r: &RowData) -> Row {
    let mut row = Row::new(0, BehaviorId(0), 1);
    row.t_ms = r.t_ms;
    row.counted_ms = r.counted_ms;
    row.step = r.step;
    row.status = r.status.unwrap();
    row.flags = r.flags;
    for v in &r.values {
        row.push(Some(*v));
    }
    row
}

#[test]
fn the_footer_has_the_results_and_the_index_written_again_has_them_short() {
    let dir = Dir(std::env::temp_dir().join(format!("vc-results-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let folder = dir.0.join("chamber").join("2026").join("12");
    std::fs::create_dir_all(&folder).unwrap();
    let h = header(
        vec![
            rate("leak_rate", 0, 1, "mTorr/min"),
            flow(Some("leak_rate"), None),
        ],
        0,
    );
    let rows = leak_and_fill(NO_STEP);
    let mut bytes = run_file::header_bytes(&h);
    for r in &rows.rows {
        run_file::push_row(&mut bytes, &row_of(r));
    }
    // As the recorder does: the results of the rows as stored.
    let stored = run_file::decode_rows(&bytes[run_file::header_bytes(&h).len()..], h.row_bytes);
    assert_eq!(stored, rows.rows);
    let footer = Footer {
        ended: "2026-12-15T10:16:30.000-05:00".into(),
        outcome: SUCCEEDED.into(),
        cause: None,
        retries: 0,
        rows: rows.rows.len() as u64,
        lost_rows: 0,
        duration_ms: u64::from(rows.t),
        steps: Vec::new(),
        results: calculate(&h, &stored, SUCCEEDED, 0),
    };
    bytes.extend(run_file::footer_bytes(&footer));
    std::fs::write(folder.join(format!("{}.vcrun", h.run)), &bytes).unwrap();

    let file = run_file::read(&folder.join(format!("{}.vcrun", h.run))).unwrap();
    let results = &file.footer.unwrap().results;
    assert_eq!(results, &footer.results);
    assert!(results[1].slope.is_some() && results[1].volume == Some(20.0));

    // No index: listing writes it again from the files.
    let runs = Runs::at(&dir.0).list(&RunFilter::default());
    assert_eq!(runs.len(), 1);
    let index = std::fs::read_to_string(folder.join(INDEX)).unwrap();
    let end: serde_json::Value = serde_json::from_str(index.lines().nth(1).unwrap()).unwrap();
    let flow = &end["results"][1];
    assert_eq!(flow["name"], "flow");
    assert_eq!(flow["unit"], "sccm");
    assert_eq!(flow["verdict"], "in_limit");
    assert_eq!(flow["expected"], 100.0);
    assert!(flow["value"].as_f64().is_some() && flow["error_pct"].as_f64().is_some());
    for key in [
        "slope",
        "rows",
        "window_s",
        "volume",
        "temperature",
        "subtracted",
    ] {
        assert!(flow.get(key).is_none(), "{key} in the index");
    }
}

#[test]
fn a_file_of_0_12_has_no_results_and_no_key() {
    let h = header(Vec::new(), 0);
    let rows = leak_and_fill(NO_STEP);
    assert!(calculate(&h, &rows.rows, SUCCEEDED, 0).is_empty());
    let footer = Footer {
        ended: "x".into(),
        outcome: SUCCEEDED.into(),
        cause: None,
        retries: 0,
        rows: 0,
        lost_rows: 0,
        duration_ms: 0,
        steps: Vec::new(),
        results: Vec::new(),
    };
    let text = String::from_utf8(run_file::footer_bytes(&footer)).unwrap();
    assert!(!text.contains("results"));
    assert!(!run_file::index_end(&footer, "r").contains("results"));
    // A footer of 0.12, with no key, reads with none.
    let old: Footer = serde_json::from_str(
        r#"{"ended":"x","outcome":"succeeded","retries":0,"rows":0,"lost_rows":0,"duration_ms":0,"steps":[]}"#,
    )
    .unwrap();
    assert!(old.results.is_empty());
}

/// Write a run of `results` over `leak_and_fill` into `folder` as `id`,
/// with its footer; its file as read back.
fn write_run(folder: &std::path::Path, id: &str, results: Vec<ResultHeader>) -> run_file::RunFile {
    let mut h = header(results, 0);
    h.run = id.into();
    let rows = leak_and_fill(NO_STEP);
    let mut bytes = run_file::header_bytes(&h);
    for r in &rows.rows {
        run_file::push_row(&mut bytes, &row_of(r));
    }
    let footer = Footer {
        ended: "2026-12-15T10:16:30.000-05:00".into(),
        outcome: SUCCEEDED.into(),
        cause: None,
        retries: 0,
        rows: rows.rows.len() as u64,
        lost_rows: 0,
        duration_ms: u64::from(rows.t),
        steps: Vec::new(),
        results: calculate(&h, &rows.rows, SUCCEEDED, 0),
    };
    bytes.extend(run_file::footer_bytes(&footer));
    let path = folder.join(format!("{id}.vcrun"));
    std::fs::write(&path, &bytes).unwrap();
    let mut index = std::fs::read_to_string(folder.join(INDEX)).unwrap_or_default();
    index.push_str(&run_file::index_start(&h));
    index.push('\n');
    index.push_str(&run_file::index_end(&footer, id));
    index.push('\n');
    std::fs::write(folder.join(INDEX), index).unwrap();
    run_file::read(&path).unwrap()
}

#[test]
fn the_run_list_has_each_runs_results_and_a_filter_for_out_of_limit() {
    let dir = Dir(std::env::temp_dir().join(format!("vc-results-list-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let folder = dir.0.join("chamber").join("2026").join("12");
    std::fs::create_dir_all(&folder).unwrap();
    let mut titled = rate("leak_rate", 0, 1, "mTorr/min");
    titled.title = Some("Leak-up, \"base\"".into());
    let good = write_run(
        &folder,
        "20261215-101500-chamber-flow_check",
        vec![titled, flow(Some("leak_rate"), None)],
    );
    // At 20 °C the same rise is 7 % over: out of 2 %.
    write_run(
        &folder,
        "20261215-111500-chamber-flow_check",
        vec![
            rate("leak_rate", 0, 1, "mTorr/min"),
            flow(Some("leak_rate"), Some(20.0)),
        ],
    );
    write_run(&folder, "20261215-121500-chamber-flow_check", Vec::new());

    let runs = Runs::at(&dir.0);
    let all = runs.list(&RunFilter::default());
    assert_eq!(all.len(), 3);
    let by_id = |id: &str| all.iter().find(|r| r.id.contains(id)).unwrap();
    let first = by_id("101500");
    assert_eq!(first.results.len(), 2);
    let f = &first.results[1];
    assert_eq!((f.name.as_str(), f.unit.as_str()), ("flow", "sccm"));
    assert_eq!(
        (f.verdict, f.expected, f.tolerance_pct),
        (Some(Verdict::InLimit), Some(100.0), Some(2.0))
    );
    assert!(!first.out_of_limit() && !first.without_value());
    assert_eq!(
        first.results[1],
        good.footer.as_ref().unwrap().results[1].summary()
    );
    assert!(by_id("111500").out_of_limit());
    assert!(by_id("121500").results.is_empty());

    let out = runs.list(&RunFilter {
        out_of_limit: true,
        ..RunFilter::default()
    });
    assert_eq!(out.len(), 1);
    assert!(out[0].id.contains("111500"));

    // The export: the CSV and the JSON as before, and the results.
    let export = dir.0.join("out");
    let written = vc_gateway::runs::export(&good, &export).unwrap();
    assert_eq!(written.len(), 3);
    assert_eq!(
        written[2],
        export.join("20261215-101500-chamber-flow_check-results.csv")
    );
    let text = std::fs::read_to_string(&written[2]).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("result,title,step,step name,value,unit,expected,error (%)"));
    assert!(
        lines[1].starts_with("leak_rate,\"Leak-up, \"\"base\"\"\",,,"),
        "{}",
        lines[1]
    );
    let cells: Vec<&str> = lines[2].split(',').collect();
    assert_eq!(cells[0], "flow");
    assert!((cells[4].parse::<f64>().unwrap() - 100.0).abs() < 0.1);
    assert_eq!((cells[5], cells[6], cells[11]), ("sccm", "100", "in limit"));
    assert_eq!((cells[16], cells[17], cells[18]), ("20", "20", "0"));
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&written[1]).unwrap()).unwrap();
    assert_eq!(json["footer"]["results"][1]["verdict"], "in_limit");
    assert!(json["footer"]["results"][1]["slope"].as_f64().is_some());
    // A run with no results has no results CSV.
    let none = runs.read("20261215-121500-chamber-flow_check").unwrap();
    assert_eq!(vc_gateway::runs::export(&none, &export).unwrap().len(), 2);
    assert_eq!(vc_gateway::runs::results_csv(&none), None);
}
