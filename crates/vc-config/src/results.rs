//! A behavior's results, checked (Goal 13, D144 to D147): what the
//! recorder calculates from a run's rows when it ends. Nothing in control
//! reads them (D135).
//!
//! A result names a variable of the behavior's log and one of its
//! windows. A number it needs is written, a setting of the system, or a
//! recipe parameter, and is made a number when a run starts, for the run
//! file's header; this module keeps the names.

use serde::Serialize;

/// The most results in one behavior.
pub const MAX_RESULTS: usize = 16;

/// The fewest rows a window must have for a result to have a value
/// (D147).
pub const MIN_WINDOW_ROWS: usize = 10;

/// A number a result needs, as the behavior file gives it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Source {
    Number(f64),
    /// A setting of the system, by name.
    Setting(String),
    /// A `float` parameter of the behavior's recipe, by name: a run
    /// parameter, or for a result under `steps` a step parameter.
    Param(String),
}

/// What a result calculates.
#[derive(Clone, Debug, PartialEq)]
pub enum ResultKind {
    /// The signed least-squares slope of the variable over the window,
    /// in `unit`: the variable's unit, or Torr or mTorr for a pressure,
    /// per second or per minute. Limits are numbers or settings (D146).
    Rate {
        min: Option<Source>,
        max: Option<Source>,
    },
    /// A flow by rate of rise, in sccm (D145): the slope in Torr/s, less
    /// `subtract`'s, times the volume in litres, over 760, times 60 000,
    /// times (273.15 + `reference_c`) over (273.15 + the temperature in
    /// °C). With `expected` the error in % is recorded too, and
    /// `tolerance_pct` is its limit.
    Flow {
        /// A `rate` result of the same behavior.
        subtract: Option<String>,
        volume: Source,
        temperature: Source,
        reference_c: f64,
        expected: Option<Source>,
        tolerance_pct: Option<Source>,
    },
}

/// One result of a behavior, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedResult {
    pub name: String,
    pub title: Option<String>,
    pub kind: ResultKind,
    /// The log entry it reads, `device.reading`, and its place among the
    /// log's columns.
    pub variable: String,
    pub column: usize,
    /// The variable's unit.
    pub variable_unit: Option<String>,
    /// The window it reads, by name and by its number in the rows.
    pub window: String,
    pub window_number: u8,
    /// Its window is under the `steps` node: one value per step.
    pub per_step: bool,
    /// What its value is in: `mTorr/min`, or `sccm` for a flow.
    pub unit: String,
}

impl ResolvedResult {
    /// The name shown on screen: the title, or the name.
    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }

    /// `rate` or `flow`.
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            ResultKind::Rate { .. } => "rate",
            ResultKind::Flow { .. } => "flow",
        }
    }
}

/// How many of a pressure unit make a Torr; `None` for another unit.
pub fn torr_per(unit: &str) -> Option<f64> {
    match unit {
        "Torr" => Some(1.0),
        "mTorr" => Some(1e-3),
        _ => None,
    }
}

/// A rate's unit, `numerator/s` or `numerator/min`, for a variable in
/// `variable`: the numerator is the variable's unit, or for a pressure
/// Torr or mTorr. Returns how much one of the variable's units per second
/// is in it; `None` when it is not one of those.
pub fn rate_scale(unit: &str, variable: Option<&str>) -> Option<f64> {
    let (top, per) = unit.split_once('/')?;
    let per_s = match per {
        "s" => 1.0,
        "min" => 60.0,
        _ => return None,
    };
    let variable = variable?;
    let top = match (torr_per(variable), torr_per(top)) {
        (Some(from), Some(to)) => from / to,
        _ if top == variable => 1.0,
        _ => return None,
    };
    Some(top * per_s)
}
