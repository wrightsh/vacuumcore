//! Process data (Goal 12, D133 to D135): what the cyclic task records of
//! a run of a system behavior that has a log shape.
//!
//! A behavior's [`LogSpec`] arrives on the load ring with its tree: up to
//! [`MAX_LOG_ENTRIES`] readings of its system's devices and two periods
//! in whole cycles. While the behavior runs, the task makes a [`Row`]
//! when one is due and pushes it on a ring of its own
//! ([`RowSender`](crate::local::RowSender)); a row that does not fit is
//! counted ([`Snapshot::rows_lost`](crate::Snapshot)) and never waited
//! for. A recorder outside the task writes the rows to a file per run.
//! Nothing in control reads them.
//!
//! Both types are of a fixed size and `Copy`, so making and sending a row
//! allocates nothing.

use crate::behavior::{BehaviorId, MAX_LOG_ENTRIES};
use crate::{DeviceId, Reading};

/// One entry of a log shape: a reading of a device of the behavior's own
/// system. One column of a run file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub device: DeviceId,
    pub reading: Reading,
}

/// A behavior's log shape, compiled for the cyclic task: its entries in
/// order, the sample period, and the period while Held with `on_hold`
/// ended, both in cycles (D134).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogSpec {
    len: u8,
    entries: [LogEntry; MAX_LOG_ENTRIES],
    /// At least 1.
    period: u32,
    /// At least 1.
    held_period: u32,
}

impl LogSpec {
    /// A spec of `entries`, a row every `period` cycles, and every
    /// `held_period` cycles while Held. `None` with no entry, more than
    /// [`MAX_LOG_ENTRIES`], or a period of 0.
    pub fn new(entries: &[LogEntry], period: u32, held_period: u32) -> Option<Self> {
        if entries.is_empty() || entries.len() > MAX_LOG_ENTRIES || period == 0 || held_period == 0
        {
            return None;
        }
        let mut spec = LogSpec {
            // At most MAX_LOG_ENTRIES, so it fits.
            len: entries.len() as u8,
            entries: [LogEntry {
                device: DeviceId(0),
                reading: Reading::Pressure,
            }; MAX_LOG_ENTRIES],
            period,
            held_period,
        };
        spec.entries[..entries.len()].copy_from_slice(entries);
        Some(spec)
    }

    pub fn entries(&self) -> &[LogEntry] {
        &self.entries[..usize::from(self.len)]
    }

    /// The sample period, in cycles.
    pub fn period(&self) -> u32 {
        self.period
    }

    /// The period while Held with `on_hold` ended, in cycles.
    pub fn held_period(&self) -> u32 {
        self.held_period
    }
}

/// A row's `step` outside the recipe's steps: before them, after them, or
/// in a behavior with no recipe.
pub const NO_STEP: u8 = u8::MAX;

/// A row's `flags`: `on_hold` is running.
pub const FLAG_ON_HOLD: u8 = 1;
/// A row's `flags`, bits 1 to 4: the window of the `wait` that runs,
/// from 1, or 0 outside every window (Goal 13, D143). A 0.12 file has 0
/// there.
pub const FLAG_WINDOW_SHIFT: u8 = 1;
pub const FLAG_WINDOW_MASK: u8 = 0b1_1110;

/// Rows the ring holds between two reads by the ring drain, which
/// empties it every 10 ms whether or not a window is drawn (D114). Step
/// 12.4 checks it against four systems at one row a cycle.
pub const ROW_CAPACITY: usize = 1024;

/// What the behavior was doing in a row's cycle. Only an active run is
/// recorded; how it ended is the footer's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RowStatus {
    Running = 0,
    Held = 1,
    Aborting = 2,
}

impl RowStatus {
    /// The number a run file stores.
    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn of_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(RowStatus::Running),
            1 => Some(RowStatus::Held),
            2 => Some(RowStatus::Aborting),
            _ => None,
        }
    }
}

/// One cycle's values of a running behavior's log shape, with where the
/// run was (D136). Made after the devices are stepped, so it holds that
/// cycle's values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// An index into the device file's systems.
    pub system: u16,
    pub behavior: BehaviorId,
    /// Counts the runs with a log since the task started, over every
    /// system, from 1: tells one run's rows from the next one's.
    pub run: u32,
    /// Bus time since the run started, in ms.
    pub t_ms: u32,
    /// The step's counted time (D119), in ms.
    pub counted_ms: u32,
    /// From 0; [`NO_STEP`] outside the steps.
    pub step: u8,
    pub status: RowStatus,
    /// Retries so far in the run.
    pub retries: u8,
    /// [`FLAG_ON_HOLD`], and the window in bits 1 to 4
    /// ([`FLAG_WINDOW_MASK`]); the other bits 0.
    pub flags: u8,
    len: u8,
    /// NaN where the device has no valid value.
    values: [f32; MAX_LOG_ENTRIES],
}

impl Row {
    /// A row with no values yet, for [`Row::push`] to fill.
    pub fn new(system: u16, behavior: BehaviorId, run: u32) -> Self {
        Row {
            system,
            behavior,
            run,
            t_ms: 0,
            counted_ms: 0,
            step: NO_STEP,
            status: RowStatus::Running,
            retries: 0,
            flags: 0,
            len: 0,
            values: [f32::NAN; MAX_LOG_ENTRIES],
        }
    }

    /// Add the next entry's value, `None` for no valid value; `false`,
    /// and nothing added, when the row is full.
    pub fn push(&mut self, value: Option<f32>) -> bool {
        let Some(slot) = self.values.get_mut(usize::from(self.len)) else {
            return false;
        };
        *slot = value.unwrap_or(f32::NAN);
        self.len += 1;
        true
    }

    /// The entries' values, in the log shape's order.
    pub fn values(&self) -> &[f32] {
        &self.values[..usize::from(self.len)]
    }

    pub fn on_hold(&self) -> bool {
        self.flags & FLAG_ON_HOLD != 0
    }

    /// The window the row is in, from 1; 0 for none (Goal 13).
    pub fn window(&self) -> u8 {
        window_of(self.flags)
    }
}

/// The window in a row's `flags`, from 1; 0 for none (Goal 13).
pub fn window_of(flags: u8) -> u8 {
    (flags & FLAG_WINDOW_MASK) >> FLAG_WINDOW_SHIFT
}

/// `flags` with window `window` (from 1; 0 for none) in bits 1 to 4.
/// A window above 15 is left out.
pub fn with_window(flags: u8, window: u8) -> u8 {
    let window = (window << FLAG_WINDOW_SHIFT) & FLAG_WINDOW_MASK;
    (flags & !FLAG_WINDOW_MASK) | window
}

/// How a recorded run ended, as the list of runs says it (D137).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RunEnd {
    /// Still being recorded.
    Running,
    Succeeded,
    Failed,
    Aborted,
    Halted,
    /// Its file has no footer: the application stopped first.
    CutShort,
}

impl RunEnd {
    pub const ALL: [RunEnd; 6] = [
        RunEnd::Running,
        RunEnd::Succeeded,
        RunEnd::Failed,
        RunEnd::Aborted,
        RunEnd::Halted,
        RunEnd::CutShort,
    ];

    /// The word in a footer and an index line.
    pub fn name(self) -> &'static str {
        match self {
            RunEnd::Running => "running",
            RunEnd::Succeeded => "succeeded",
            RunEnd::Failed => "failed",
            RunEnd::Aborted => "aborted",
            RunEnd::Halted => "halted",
            RunEnd::CutShort => "cut short",
        }
    }

    pub fn of_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.name() == name)
    }

    /// For a list: `Succeeded`, `Cut short`.
    pub fn label(self) -> &'static str {
        match self {
            RunEnd::Running => "Running",
            RunEnd::Succeeded => "Succeeded",
            RunEnd::Failed => "Failed",
            RunEnd::Aborted => "Aborted",
            RunEnd::Halted => "Halted",
            RunEnd::CutShort => "Cut short",
        }
    }
}

/// A result's verdict against the limit the run started with (Goal 13,
/// D146). It marks a record; it never fails a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    InLimit,
    OutOfLimit,
    /// The result has no limit, or its limit had no value.
    NoLimit,
}

impl Verdict {
    pub const ALL: [Verdict; 3] = [Verdict::InLimit, Verdict::OutOfLimit, Verdict::NoLimit];

    /// The word in a footer and an index line.
    pub fn name(self) -> &'static str {
        match self {
            Verdict::InLimit => "in_limit",
            Verdict::OutOfLimit => "out_of_limit",
            Verdict::NoLimit => "no_limit",
        }
    }

    pub fn of_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }

    /// As a person reads it.
    pub fn label(self) -> &'static str {
        match self {
            Verdict::InLimit => "in limit",
            Verdict::OutOfLimit => "out of limit",
            Verdict::NoLimit => "no limit",
        }
    }
}

/// One result of a recorded run, or of one step of it, as the index has
/// it (Goal 13, D148): what the run list and the trend read. What went
/// into it is in the run file's footer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunResult {
    pub name: String,
    /// For a result per step: the step, from 0.
    pub step: Option<u8>,
    /// `None`: no value, and `reason` says why.
    pub value: Option<f64>,
    pub unit: String,
    pub expected: Option<f64>,
    pub error_pct: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub tolerance_pct: Option<f64>,
    /// `None` with no value.
    pub verdict: Option<Verdict>,
    pub reason: Option<String>,
}

/// One recorded run, as the list of runs shows it (D137): from a month's
/// index, never from the rows.
#[derive(Clone, Debug, PartialEq)]
pub struct RunSummary {
    /// The file's name without its ending: `20261213-101455-chamber-process`.
    pub id: String,
    pub system: String,
    pub behavior: String,
    pub behavior_title: Option<String>,
    /// Local time with its offset, RFC 3339.
    pub started: String,
    pub ended: Option<String>,
    pub user: Option<String>,
    pub recipe: Option<String>,
    pub recipe_hash: Option<String>,
    /// The recipe's file has changed since: its hash differs from the
    /// newest run of that recipe in the same list.
    pub recipe_changed: bool,
    pub end: RunEnd,
    /// The failure, or the abort's or halt's cause.
    pub cause: Option<String>,
    pub retries: u32,
    pub rows: u64,
    pub lost_rows: u64,
    pub duration_ms: Option<u64>,
    /// Why its file cannot be read by this release, such as a format it
    /// does not know. It is listed all the same.
    pub unreadable: Option<String>,
    /// Its results, in the order of the footer (Goal 13, D148); none for
    /// a run of 0.12, one still running, or one cut short.
    pub results: Vec<RunResult>,
}

impl RunSummary {
    /// A result is out of limit.
    pub fn out_of_limit(&self) -> bool {
        self.results
            .iter()
            .any(|r| r.verdict == Some(Verdict::OutOfLimit))
    }

    /// A result has no value.
    pub fn without_value(&self) -> bool {
        self.results.iter().any(|r| r.value.is_none())
    }

    /// The local date it started, `YYYY-MM-DD`.
    pub fn date(&self) -> &str {
        self.started.get(..10).unwrap_or(&self.started)
    }
}

/// Which runs to list (D137). Every part left empty lets every run
/// through.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunFilter {
    pub system: Option<String>,
    pub behavior: Option<String>,
    /// A recipe's name.
    pub recipe: Option<String>,
    /// Local dates, `YYYY-MM-DD`, both included.
    pub from: Option<String>,
    pub to: Option<String>,
    pub ended: Option<RunEnd>,
    pub with_retries: bool,
    /// Only runs with a result out of limit (Goal 13, D148).
    pub out_of_limit: bool,
    /// Kept when the run's id, system, behavior, its title, recipe, or
    /// user contains it, case ignored.
    pub text: String,
}

impl RunFilter {
    /// Whether `run` passes every part of the filter.
    pub fn keeps(&self, run: &RunSummary) -> bool {
        let same = |want: &Option<String>, have: Option<&str>| {
            want.as_deref().is_none_or(|w| Some(w) == have)
        };
        let date = run.date();
        let text = self.text.trim().to_lowercase();
        let names = [
            Some(run.id.as_str()),
            Some(run.system.as_str()),
            Some(run.behavior.as_str()),
            run.behavior_title.as_deref(),
            run.recipe.as_deref(),
            run.user.as_deref(),
        ];
        same(&self.system, Some(&run.system))
            && same(&self.behavior, Some(&run.behavior))
            && same(&self.recipe, run.recipe.as_deref())
            && self.from.as_deref().is_none_or(|from| date >= from)
            && self.to.as_deref().is_none_or(|to| date <= to)
            && self.ended.is_none_or(|e| e == run.end)
            && (!self.with_retries || run.retries > 0)
            && (!self.out_of_limit || run.out_of_limit())
            && (text.is_empty()
                || names
                    .into_iter()
                    .flatten()
                    .any(|n| n.to_lowercase().contains(&text)))
    }

    /// Whether a month, `YYYY-MM`, can hold a run the dates let through.
    pub fn takes_month(&self, month: &str) -> bool {
        self.from
            .as_deref()
            .is_none_or(|f| month >= f.get(..7).unwrap_or(f))
            && self
                .to
                .as_deref()
                .is_none_or(|t| month <= t.get(..7).unwrap_or(t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(n: u16) -> LogEntry {
        LogEntry {
            device: DeviceId(n),
            reading: Reading::Flow,
        }
    }

    #[test]
    fn a_spec_holds_its_entries_and_refuses_what_does_not_fit() {
        let spec = LogSpec::new(&[entry(3), entry(1)], 10, 100).expect("a spec");
        assert_eq!(spec.entries(), [entry(3), entry(1)]);
        assert_eq!((spec.period(), spec.held_period()), (10, 100));
        assert_eq!(LogSpec::new(&[], 10, 100), None);
        assert_eq!(LogSpec::new(&[entry(0)], 0, 100), None);
        assert_eq!(LogSpec::new(&[entry(0)], 10, 0), None);
        let full: Vec<LogEntry> = (0..MAX_LOG_ENTRIES as u16).map(entry).collect();
        assert!(LogSpec::new(&full, 1, 1).is_some());
        let over: Vec<LogEntry> = (0..=MAX_LOG_ENTRIES as u16).map(entry).collect();
        assert_eq!(LogSpec::new(&over, 1, 1), None);
    }

    #[test]
    fn a_row_takes_up_to_the_most_entries_and_stores_no_value_as_nan() {
        let mut row = Row::new(1, BehaviorId(2), 7);
        assert!(row.values().is_empty());
        assert!(row.push(Some(1.5)));
        assert!(row.push(None));
        assert_eq!(row.values()[0], 1.5);
        assert!(row.values()[1].is_nan());
        for _ in 2..MAX_LOG_ENTRIES {
            assert!(row.push(Some(0.0)));
        }
        assert!(!row.push(Some(9.0)), "full");
        assert_eq!(row.values().len(), MAX_LOG_ENTRIES);
        assert_eq!(
            (row.step, row.status, row.on_hold()),
            (NO_STEP, RowStatus::Running, false)
        );
        row.flags = FLAG_ON_HOLD;
        assert!(row.on_hold());
    }

    #[test]
    fn a_status_is_read_back_from_its_code() {
        for s in [RowStatus::Running, RowStatus::Held, RowStatus::Aborting] {
            assert_eq!(RowStatus::of_code(s.code()), Some(s));
        }
        assert_eq!(RowStatus::of_code(3), None);
    }

    /// A row stays small enough that a ring of them is a fixed few
    /// hundred KB, allocated once.
    fn summary() -> RunSummary {
        RunSummary {
            id: "20261213-101455-chamber-process".into(),
            system: "chamber".into(),
            behavior: "process".into(),
            behavior_title: Some("Run process".into()),
            started: "2026-12-13T10:14:55.000-05:00".into(),
            ended: None,
            user: Some("operator".into()),
            recipe: Some("descum".into()),
            recipe_hash: None,
            recipe_changed: false,
            end: RunEnd::Succeeded,
            cause: None,
            retries: 0,
            rows: 10,
            lost_rows: 0,
            duration_ms: Some(1000),
            unreadable: None,
            results: Vec::new(),
        }
    }

    #[test]
    fn a_run_is_marked_by_a_result_out_of_limit_or_without_a_value() {
        let mut run = summary();
        let only_out = RunFilter {
            out_of_limit: true,
            ..RunFilter::default()
        };
        assert!(!only_out.keeps(&run));
        let result = |verdict: Option<Verdict>| RunResult {
            name: "flow".into(),
            value: verdict.map(|_| 1.0),
            verdict,
            ..RunResult::default()
        };
        run.results = vec![result(Some(Verdict::InLimit)), result(None)];
        assert!(!run.out_of_limit() && run.without_value());
        assert!(!only_out.keeps(&run));
        run.results.push(result(Some(Verdict::OutOfLimit)));
        assert!(run.out_of_limit());
        assert!(only_out.keeps(&run));
        for v in Verdict::ALL {
            assert_eq!(Verdict::of_name(v.name()), Some(v));
        }
        assert_eq!(Verdict::OutOfLimit.label(), "out of limit");
    }

    #[test]
    fn a_filter_keeps_what_each_part_lets_through() {
        let run = summary();
        let keeps = |f: RunFilter| f.keeps(&run);
        assert!(keeps(RunFilter::default()));
        assert!(keeps(RunFilter {
            system: Some("chamber".into()),
            behavior: Some("process".into()),
            recipe: Some("descum".into()),
            from: Some("2026-12-13".into()),
            to: Some("2026-12-13".into()),
            ended: Some(RunEnd::Succeeded),
            text: "DESC".into(),
            ..RunFilter::default()
        }));
        assert!(!keeps(RunFilter {
            system: Some("loadlock".into()),
            ..RunFilter::default()
        }));
        assert!(!keeps(RunFilter {
            recipe: Some("oxide_etch".into()),
            ..RunFilter::default()
        }));
        assert!(!keeps(RunFilter {
            from: Some("2026-12-14".into()),
            ..RunFilter::default()
        }));
        assert!(!keeps(RunFilter {
            to: Some("2026-12-12".into()),
            ..RunFilter::default()
        }));
        assert!(!keeps(RunFilter {
            ended: Some(RunEnd::Aborted),
            ..RunFilter::default()
        }));
        assert!(!keeps(RunFilter {
            with_retries: true,
            ..RunFilter::default()
        }));
        assert!(!keeps(RunFilter {
            text: "etch".into(),
            ..RunFilter::default()
        }));
        let f = RunFilter {
            from: Some("2026-11-20".into()),
            to: Some("2026-12-05".into()),
            ..RunFilter::default()
        };
        assert!(f.takes_month("2026-11") && f.takes_month("2026-12"));
        assert!(!f.takes_month("2026-10") && !f.takes_month("2027-01"));
        for e in RunEnd::ALL {
            assert_eq!(RunEnd::of_name(e.name()), Some(e));
        }
    }

    #[test]
    fn a_row_is_of_a_bounded_size() {
        assert!(std::mem::size_of::<Row>() <= 16 + 4 * MAX_LOG_ENTRIES + 8);
    }
}
