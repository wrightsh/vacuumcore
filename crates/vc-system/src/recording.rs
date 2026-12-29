//! Process data rows of a system's run (Goal 12, D134).
//!
//! A run of a behavior with a log shape is recorded from the cycle it
//! starts to the cycle it ends: a row every sample period, or every held
//! period while Held with `on_hold` ended; and also in any cycle where
//! the step, the run status, the retries, or whether `on_hold` runs
//! changes, so an edge is exact at any period; and in the last cycle.
//!
//! [`System::rows`](crate::System::rows) is called once a cycle after
//! the devices have stepped, so a row holds that cycle's values. Periods
//! count calls, that is cycles. Nothing here allocates.

use vc_api::behavior::{BehaviorId, RunStatus};
use vc_api::process_data::{FLAG_ON_HOLD, LogSpec, NO_STEP, Row, RowStatus};
use vc_api::{DeviceId, DeviceStatus};
use vc_device::BusTime;

/// What a row's fixed columns say besides the time: a change in any of
/// them is an edge, and writes a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Where {
    pub step: u8,
    pub status: RowStatus,
    pub retries: u8,
    pub flags: u8,
}

/// The run being recorded, if any.
#[derive(Clone, Debug, Default)]
pub(crate) struct Recording {
    /// `Some` while a run is recorded: its log shape, kept for the whole
    /// run (a load never changes a running behavior's slot).
    spec: Option<LogSpec>,
    behavior: Option<BehaviorId>,
    run: u32,
    started: BusTime,
    /// Cycles since the last row.
    since: u32,
    /// The last row's fixed columns, and its counted time.
    last: Option<(Where, u32)>,
}

/// What the system says about its run in this cycle.
pub(crate) struct Now {
    pub now: BusTime,
    /// `None`: no run is active (it ended, or none started).
    pub at: Option<Where>,
    pub counted_ms: u32,
}

impl Recording {
    pub fn is_recording(&self) -> bool {
        self.spec.is_some()
    }

    /// Begin recording run `run` of `behavior`, started at `started`.
    pub fn begin(&mut self, spec: LogSpec, behavior: BehaviorId, run: u32, started: BusTime) {
        *self = Recording {
            spec: Some(spec),
            behavior: Some(behavior),
            run,
            started,
            since: 0,
            last: None,
        };
    }

    /// One cycle of the run: hand `send` the row that is due, if any.
    /// With `at` `None` the run has ended: its last row is written, with
    /// the fixed columns of the row before, and recording stops.
    pub fn cycle(
        &mut self,
        system: u16,
        now: Now,
        status: &impl Fn(DeviceId) -> Option<DeviceStatus>,
        send: &mut impl FnMut(Row),
    ) {
        let Some(spec) = self.spec else {
            return;
        };
        self.since = self.since.saturating_add(1);
        let ended = now.at.is_none();
        let (at, counted_ms) = match (now.at, self.last) {
            (Some(at), _) => (at, now.counted_ms),
            (None, Some(last)) => last,
            // Ended in the cycle it started, before any row: one row, as
            // Running.
            (None, None) => (
                Where {
                    step: NO_STEP,
                    status: RowStatus::Running,
                    retries: 0,
                    flags: 0,
                },
                now.counted_ms,
            ),
        };
        let period = if at.status == RowStatus::Held && at.flags & FLAG_ON_HOLD == 0 {
            spec.held_period()
        } else {
            spec.period()
        };
        let edge = self.last.is_none_or(|(last, _)| last != at);
        if edge || ended || self.since >= period {
            let mut row = Row::new(system, self.behavior.unwrap_or(BehaviorId(0)), self.run);
            let ms = now.now.0.saturating_sub(self.started.0) / 1_000_000;
            row.t_ms = u32::try_from(ms).unwrap_or(u32::MAX);
            row.counted_ms = counted_ms;
            row.step = at.step;
            row.status = at.status;
            row.retries = at.retries;
            row.flags = at.flags;
            for entry in spec.entries() {
                row.push(status(entry.device).and_then(|s| s.reading(entry.reading)));
            }
            send(row);
            self.since = 0;
            self.last = Some((at, counted_ms));
        }
        if ended {
            self.spec = None;
        }
    }
}

/// A row's status for an active run; `None` once it has ended.
pub(crate) fn row_status(status: RunStatus) -> Option<RowStatus> {
    match status {
        RunStatus::Running => Some(RowStatus::Running),
        RunStatus::Held => Some(RowStatus::Held),
        RunStatus::Aborting => Some(RowStatus::Aborting),
        _ => None,
    }
}
