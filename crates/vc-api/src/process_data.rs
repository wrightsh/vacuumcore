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
    /// [`FLAG_ON_HOLD`]; the other bits 0.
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
    #[test]
    fn a_row_is_of_a_bounded_size() {
        assert!(std::mem::size_of::<Row>() <= 16 + 4 * MAX_LOG_ENTRIES + 8);
    }
}
