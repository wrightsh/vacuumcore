//! A run's results, calculated from its file when it ends (Goal 13, D144
//! to D147): a function of the header, the rows, and how the run ended,
//! with no clock and no screen, so it is tested with files. The recorder
//! calls it in its own thread; nothing in control reads what it returns
//! (D135).
//!
//! A result reads one column over one window. Of the rows that carry the
//! window's number it takes the last stretch in its scope (the run, or
//! for a result per step that step): a step tried again has its window
//! again, and the try that ended the step is the one that counts. A row
//! of the running behavior outside the window ends a stretch; a row of a
//! hold does not. Of the stretch it uses the rows where the behavior ran,
//! not held, and, when the step's counted time moves in it (a counting
//! wait), only those where the counted time moved: the rows of a grace
//! time are left out.
//!
//! `rate` is the slope of a least-squares line through those rows against
//! their time, in `f64`. `flow` is that slope in Torr/s less a `rate`'s,
//! by D145's formula. No value, with the reason in words, when the run
//! did not succeed, rows were lost inside the window, it has fewer than
//! [`MIN_WINDOW_ROWS`] rows, a value in it is NaN, or a number the result
//! needs had none (D147). Never a number from part of a window.

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use vc_api::behavior::BehaviorId;
use vc_api::process_data::{Row, RowStatus, window_of};
use vc_config::{
    CheckedRecipe, MIN_WINDOW_ROWS, OwnerBehaviors, ParamKind, ParamScope, SettingKind, rate_scale,
    torr_per,
};

use crate::process::{columns, result_headers};
use crate::run_file::{
    self, Header, ResultHeader, ResultRecord, RowData, SettingHeader, Started, Verdict,
};

/// The outcome a result needs for a value.
pub const SUCCEEDED: &str = "succeeded";

/// Torr in a standard atmosphere, and ml in a litre times s in a minute:
/// sccm per Torr·l/s at the reference temperature.
const TORR_PER_ATM: f64 = 760.0;
const SCCM_PER_ATM_L_PER_S: f64 = 60_000.0;
const ZERO_C_IN_K: f64 = 273.15;

/// Every result of a run that ended `outcome` with `lost_rows` rows lost,
/// in the header's order, and for a result per step in step order.
pub fn calculate(
    header: &Header,
    rows: &[RowData],
    outcome: &str,
    lost_rows: u64,
) -> Vec<ResultRecord> {
    if outcome != SUCCEEDED {
        return no_values(header, &format!("the run ended {outcome}"));
    }
    // A flow subtracts a rate: the rates first, by name and step, as Torr/s.
    let mut rates: HashMap<(&str, Option<u8>), Result<f64, ()>> = HashMap::new();
    let mut out: Vec<(usize, ResultRecord)> = Vec::new();
    for pass in [Pass::Rates, Pass::Flows] {
        for (n, result) in header.results.iter().enumerate() {
            if (result.kind == "flow") != (pass == Pass::Flows) {
                continue;
            }
            for step in scopes(header, result) {
                let record = one(header, rows, lost_rows, result, step, &rates);
                if result.kind == "rate" {
                    let torr = record
                        .slope
                        .zip(variable_unit(header, result).and_then(torr_per))
                        .map(|(s, t)| s * t)
                        .filter(|_| record.value.is_some());
                    rates.insert((&result.name, step), torr.ok_or(()));
                }
                out.push((n, record));
            }
        }
    }
    out.sort_by_key(|(n, r)| (*n, r.step));
    out.into_iter().map(|(_, r)| r).collect()
}

/// The results of a run that succeeded and that nobody recorded (Goal 23):
/// `rows` as the task sent them, `settings` as the task has them, and the
/// recipe it ran. By the same header and the same [`calculate`] as a file's.
/// Empty for a behavior with no results.
pub fn of_rows(
    owner: &OwnerBehaviors,
    behavior: BehaviorId,
    settings: &[f64],
    recipe: Option<&CheckedRecipe>,
    cycle_ms: u64,
    rows: &[Row],
) -> Vec<ResultRecord> {
    let Some(run) = owner.behaviors.get(usize::from(behavior.0)) else {
        return Vec::new();
    };
    let Some(log) = run.log.as_ref().filter(|_| !run.results.is_empty()) else {
        return Vec::new();
    };
    // The task has a time in milliseconds, and a file in seconds.
    let settings: Vec<SettingHeader> = owner
        .settings
        .iter()
        .zip(settings)
        .map(|(s, v)| SettingHeader {
            name: s.name.clone(),
            title: None,
            value: match s.kind {
                SettingKind::Time => v / 1000.0,
                SettingKind::Float { .. } => *v,
            },
            unit: None,
            default: false,
        })
        .collect();
    let values = recipe.zip(run.recipe.as_ref()).map(|(recipe, shape)| {
        let named = |scope: ParamScope, values: &[f64]| -> Value {
            let params = shape.params.iter().filter(|p| p.scope == scope);
            let named = params.zip(values).map(|(p, v)| {
                let time = matches!(p.kind, ParamKind::Time);
                (p.name.clone(), json!(if time { v / 1000.0 } else { *v }))
            });
            Value::Object(named.collect::<Map<_, _>>())
        };
        let steps = recipe.steps.iter().map(|s| named(ParamScope::Step, s));
        json!({ "run": named(ParamScope::Run, &recipe.run),
                "steps": steps.collect::<Vec<_>>() })
    });
    let columns = columns(log);
    let header = Header {
        run: String::new(),
        system: owner.name.clone(),
        behavior: run.name.clone(),
        behavior_title: None,
        started: Started {
            local: String::new(),
            cycle: 0,
        },
        user: None,
        level: None,
        tool_run: None,
        recipe: None,
        // Counted, not named.
        steps: recipe.map_or_else(Vec::new, |r| vec![String::new(); r.steps.len()]),
        results: result_headers(&run.results, &settings, values.as_ref()),
        settings,
        windows: run.windows.clone(),
        period_ms: log.period_ms,
        held_period_ms: log.held_period_ms,
        cycle_ms,
        encoding: "raw".to_owned(),
        row_bytes: run_file::row_bytes(columns.len()),
        columns,
        version: String::new(),
    };
    let rows: Vec<RowData> = rows
        .iter()
        .map(|r| RowData {
            t_ms: r.t_ms,
            counted_ms: r.counted_ms,
            step: r.step,
            status: Some(r.status),
            retries: r.retries,
            flags: r.flags,
            values: r.values().to_vec(),
        })
        .collect();
    calculate(&header, &rows, SUCCEEDED, 0)
}

/// Every result of a run with no value, for `reason`: the limits and
/// expected values are kept, as the run started with them.
pub fn no_values(header: &Header, reason: &str) -> Vec<ResultRecord> {
    header
        .results
        .iter()
        .flat_map(|result| {
            scopes(header, result).into_iter().map(|step| ResultRecord {
                reason: Some(reason.to_owned()),
                ..frame(result, step)
            })
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Rates,
    Flows,
}

/// The steps a result has a value for: each of the run's for a result per
/// step, or the run's one.
fn scopes(header: &Header, result: &ResultHeader) -> Vec<Option<u8>> {
    if result.per_step {
        // At most 255 steps: each fits.
        (0..header.steps.len().min(usize::from(u8::MAX)))
            .map(|s| Some(s as u8))
            .collect()
    } else {
        vec![None]
    }
}

/// A record with what is known before any row is read: the name, the
/// step, the unit, the limits and the expected value.
fn frame(result: &ResultHeader, step: Option<u8>) -> ResultRecord {
    let at = step.map(usize::from);
    let number = |n: &Option<crate::run_file::SpecNumber>| n.as_ref().and_then(|n| n.at(at));
    ResultRecord {
        name: result.name.clone(),
        step,
        unit: result.unit.clone(),
        expected: number(&result.expected),
        min: number(&result.min),
        max: number(&result.max),
        tolerance_pct: number(&result.tolerance_pct),
        ..ResultRecord::default()
    }
}

fn variable_unit<'a>(header: &'a Header, result: &ResultHeader) -> Option<&'a str> {
    header
        .columns
        .get(result.column)
        .and_then(|c| c.unit.as_deref())
}

/// One result in one scope.
fn one(
    header: &Header,
    rows: &[RowData],
    lost_rows: u64,
    result: &ResultHeader,
    step: Option<u8>,
    rates: &HashMap<(&str, Option<u8>), Result<f64, ()>>,
) -> ResultRecord {
    let mut record = frame(result, step);
    let no_value = |mut record: ResultRecord, reason: String| {
        record.reason = Some(reason);
        record
    };
    let fit = match fit(header, rows, lost_rows, result, step) {
        Ok(fit) => fit,
        Err(reason) => return no_value(record, reason),
    };
    record.slope = Some(fit.slope);
    record.rows = Some(fit.rows);
    record.window_s = Some(fit.window_s);
    let unit = variable_unit(header, result);
    if result.kind == "rate" {
        let Some(scale) = rate_scale(&result.unit, unit) else {
            return no_value(
                record,
                format!(
                    "{} is not a rate of {}",
                    result.unit,
                    unit.unwrap_or("its variable")
                ),
            );
        };
        let value = fit.slope * scale;
        record.value = Some(value);
        record.verdict = Some(range_verdict(value, record.min, record.max));
        return record;
    }
    // A flow.
    let at = step.map(usize::from);
    let Some(torr) = unit.and_then(torr_per) else {
        return no_value(
            record,
            "its variable is not a pressure in Torr or mTorr".into(),
        );
    };
    let subtracted = match &result.subtract {
        None => 0.0,
        Some(name) => {
            // A rate of the run's subtracted in each step, or the step's.
            let found = rates
                .get(&(name.as_str(), step))
                .or_else(|| rates.get(&(name.as_str(), None)));
            match found {
                Some(Ok(rate)) => *rate,
                _ => return no_value(record, format!("{name}, which it subtracts, has no value")),
            }
        }
    };
    record.subtracted = result.subtract.as_ref().map(|_| subtracted);
    let reference_c = result.reference_c.unwrap_or(0.0);
    record.reference_c = Some(reference_c);
    let volume = result.volume.as_ref().and_then(|v| v.at(at));
    let temperature = result.temperature.as_ref().and_then(|t| t.at(at));
    record.volume = volume;
    record.temperature = temperature;
    let Some(volume) = volume else {
        return no_value(
            record,
            "the volume had no value when the run started".into(),
        );
    };
    let Some(temperature) = temperature else {
        return no_value(
            record,
            "the temperature had no value when the run started".into(),
        );
    };
    let flow = volume * (fit.slope * torr - subtracted) / TORR_PER_ATM
        * SCCM_PER_ATM_L_PER_S
        * (ZERO_C_IN_K + reference_c)
        / (ZERO_C_IN_K + temperature);
    if !flow.is_finite() {
        return no_value(record, "the flow is not a number".into());
    }
    record.value = Some(flow);
    record.error_pct = record
        .expected
        .filter(|e| *e != 0.0)
        .map(|e| (flow - e) / e * 100.0);
    record.verdict = Some(match (record.error_pct, record.tolerance_pct) {
        (Some(error), Some(tolerance)) if error.abs() <= tolerance => Verdict::InLimit,
        (Some(_), Some(_)) => Verdict::OutOfLimit,
        _ => Verdict::NoLimit,
    });
    record
}

/// In limit at a limit; no limit when neither has a value.
fn range_verdict(value: f64, min: Option<f64>, max: Option<f64>) -> Verdict {
    if min.is_none() && max.is_none() {
        Verdict::NoLimit
    } else if min.is_some_and(|m| value < m) || max.is_some_and(|m| value > m) {
        Verdict::OutOfLimit
    } else {
        Verdict::InLimit
    }
}

/// A least-squares line through a window's rows.
struct Fit {
    /// In the variable's unit per second.
    slope: f64,
    rows: u64,
    window_s: f64,
}

/// The line through the rows `result` reads in `step`, or why there is
/// none.
fn fit(
    header: &Header,
    rows: &[RowData],
    lost_rows: u64,
    result: &ResultHeader,
    step: Option<u8>,
) -> Result<Fit, String> {
    let n = result.window_number;
    let in_scope = |r: &RowData| step.is_none_or(|s| r.step == s);
    let in_window = |r: &RowData| in_scope(r) && window_of(r.flags) == n;
    let running = |r: &RowData| r.status == Some(RowStatus::Running) && !on_hold(r);
    // The last stretch: from its last row back to a row that ends it.
    let Some(last) = rows.iter().rposition(in_window) else {
        return Err(format!("the window {} did not run", result.window));
    };
    let mut first = last;
    for i in (0..last).rev() {
        let r = &rows[i];
        if in_window(r) {
            first = i;
        } else if !in_scope(r) || running(r) {
            break;
        }
    }
    if lost_rows > 0 && lost_near(header, rows, first, last) {
        return Err("rows were lost inside the window".into());
    }
    let stretch = &rows[first..=last];
    let counting = stretch
        .windows(2)
        .any(|w| w[0].counted_ms != w[1].counted_ms);
    let used: Vec<&RowData> = stretch
        .iter()
        .enumerate()
        .filter(|(i, r)| {
            in_window(r)
                && running(r)
                && (!counting || *i == 0 || r.counted_ms > stretch[i - 1].counted_ms)
        })
        .map(|(_, r)| r)
        .collect();
    if used.len() < MIN_WINDOW_ROWS {
        return Err(format!(
            "the window has {} rows, fewer than {MIN_WINDOW_ROWS}",
            used.len()
        ));
    }
    let Some(t0) = used.first().map(|r| r.t_ms) else {
        return Err("the window has no rows".into());
    };
    let mut points = Vec::with_capacity(used.len());
    for r in &used {
        let Some(v) = r.values.get(result.column) else {
            return Err(format!("the rows have no column {}", result.variable));
        };
        if v.is_nan() {
            return Err("a value in the window is not a number".into());
        }
        points.push((f64::from(r.t_ms.wrapping_sub(t0)) / 1000.0, f64::from(*v)));
    }
    let count = points.len() as f64;
    let mean_x = points.iter().map(|p| p.0).sum::<f64>() / count;
    let mean_y = points.iter().map(|p| p.1).sum::<f64>() / count;
    let sxx: f64 = points.iter().map(|p| (p.0 - mean_x).powi(2)).sum();
    let sxy: f64 = points.iter().map(|p| (p.0 - mean_x) * (p.1 - mean_y)).sum();
    if sxx <= 0.0 {
        return Err("the window's rows are all at one time".into());
    }
    let slope = sxy / sxx;
    if !slope.is_finite() {
        return Err("the slope is not a number".into());
    }
    Ok(Fit {
        slope,
        rows: used.len() as u64,
        window_s: points.last().map_or(0.0, |p| p.0),
    })
}

fn on_hold(r: &RowData) -> bool {
    r.flags & vc_api::process_data::FLAG_ON_HOLD != 0
}

/// Whether rows are missing from `first` to `last`, or next to either:
/// two rows further apart than the period in force (held or not) and a
/// cycle. Rows are made at least once a period, so with none lost no two
/// are further apart.
fn lost_near(header: &Header, rows: &[RowData], first: usize, last: usize) -> bool {
    let from = first.saturating_sub(1);
    let to = (last + 1).min(rows.len().saturating_sub(1));
    (from + 1..=to).any(|i| {
        let (a, b) = (&rows[i - 1], &rows[i]);
        let held = |r: &RowData| r.status == Some(RowStatus::Held) || on_hold(r);
        let period = if held(a) || held(b) {
            header.period_ms.max(header.held_period_ms)
        } else {
            header.period_ms
        };
        u64::from(b.t_ms.saturating_sub(a.t_ms)) > period + header.cycle_ms
    })
}
