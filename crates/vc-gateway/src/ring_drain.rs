//! Empties the cyclic task's outcome and event rings on a thread of its
//! own, every [`DRAIN_PERIOD`], so that they never fill while the
//! application's window is not drawn (D114).
//!
//! What it takes waits here, in order, for [`Gateway::poll`](crate::Gateway::poll)
//! to log it. Each event is dated as it is taken, from its cycle: the time
//! then, less as many cycle periods as the task has run since. So an entry
//! written long after keeps the time of its cycle. When the task has
//! dropped events or outcomes, or this queue was full, a [`Taken::Lost`]
//! takes their place, so that the log never looks complete when it is not.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use vc_api::Outcome;
use vc_api::behavior::BehaviorEvent;
use vc_api::local::Feed;

use crate::process::Process;

/// How often the thread empties the rings. The event ring holds 1024
/// (`vc_api::local::EVENT_CAPACITY`); the owners report a few a cycle at
/// most, so at 1 kHz it takes a quarter of a second or more to fill.
pub const DRAIN_PERIOD: Duration = Duration::from_millis(10);

/// Events kept waiting for `poll`: about a day and a half of steps at
/// the bench's rate, 16 MB at most. Beyond it they are counted as lost.
pub const MAX_WAITING_EVENTS: usize = 1 << 18;

/// Outcomes kept waiting for `poll`. Requests are sent from the screen,
/// so few come while it is not drawn.
pub const MAX_WAITING_OUTCOMES: usize = 4096;

/// One thing the cyclic task reported, in the order it reported them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Taken {
    Event {
        event: BehaviorEvent,
        /// When its cycle ran.
        time: SystemTime,
        /// For the start of a run that is recorded, its id (Goal 12).
        run: Option<String>,
    },
    /// Events and outcomes the task dropped, or this queue had no room
    /// for, since the last report of the kind; noticed at `cycle`.
    Lost {
        events: u64,
        outcomes: u64,
        cycle: u64,
        time: SystemTime,
    },
}

struct Waiting {
    feed: Feed,
    /// Seconds per cycle; 0 if not known, when an event is dated when it
    /// is taken.
    period: f64,
    outcomes: VecDeque<Outcome>,
    taken: VecDeque<Taken>,
    /// Events in `taken`.
    events: usize,
    max_events: usize,
    /// The task's counts as last reported.
    events_lost: u64,
    outcomes_lost: u64,
    /// Process data (Goal 12): what hands rows and runs to the recorder.
    /// Without it, rows are taken and dropped.
    process: Option<Process>,
}

impl Waiting {
    fn drain(&mut self) {
        let mut events = 0u64;
        let mut outcomes = 0u64;
        while let Some(outcome) = self.feed.outcomes().next() {
            if let Some(process) = &mut self.process {
                process.outcome(&outcome);
            }
            if self.outcomes.len() < MAX_WAITING_OUTCOMES {
                self.outcomes.push_back(outcome);
            } else {
                outcomes += 1;
            }
        }
        // The cycle and the time are read after the events, so every
        // event taken ran at or before that cycle.
        let mut pending: Vec<BehaviorEvent> = Vec::new();
        pending.extend(self.feed.events());
        let (cycle, now) = (self.feed.cycle(), SystemTime::now());
        // Rows after the events: a cycle's rows are sent before its
        // events, so a run's last rows are taken no later than its end.
        // The recorder has them before the end, and may have a run's
        // first rows before its start, which it keeps.
        let rows: Vec<_> = self.feed.rows().collect();
        if let Some(process) = &mut self.process {
            process.rows(rows, self.feed.rows_lost());
        }
        for event in pending {
            if self.events < self.max_events {
                let ago = cycle.saturating_sub(event.cycle) as f64 * self.period;
                let time = Duration::try_from_secs_f64(ago)
                    .ok()
                    .and_then(|ago| now.checked_sub(ago))
                    .unwrap_or(now);
                let run = self.process.as_mut().and_then(|p| p.event(&event, time));
                self.taken.push_back(Taken::Event { event, time, run });
                self.events += 1;
            } else {
                events += 1;
            }
        }
        // The ring drops only while it is full, and nothing was taken
        // from it in between, so everything it dropped came after
        // everything taken above.
        let (task_events, task_outcomes) = (self.feed.events_lost(), self.feed.outcomes_lost());
        events += task_events.saturating_sub(self.events_lost);
        outcomes += task_outcomes.saturating_sub(self.outcomes_lost);
        self.events_lost = self.events_lost.max(task_events);
        self.outcomes_lost = self.outcomes_lost.max(task_outcomes);
        if events == 0 && outcomes == 0 {
            return;
        }
        // One entry for a run of losses with nothing kept between them.
        if let Some(Taken::Lost {
            events: e,
            outcomes: o,
            cycle: c,
            ..
        }) = self.taken.back_mut()
        {
            *e += events;
            *o += outcomes;
            *c = cycle;
        } else {
            self.taken.push_back(Taken::Lost {
                events,
                outcomes,
                cycle,
                time: now,
            });
        }
    }
}

/// The waiting queue, shared by the gateway and its thread.
#[derive(Clone)]
pub struct RingDrain(Arc<Mutex<Waiting>>);

impl RingDrain {
    pub(crate) fn new(feed: Feed, cycle_rate_hz: f64) -> Self {
        Self::with_limit(feed, cycle_rate_hz, MAX_WAITING_EVENTS)
    }

    fn with_limit(feed: Feed, cycle_rate_hz: f64, max_events: usize) -> Self {
        let period = if cycle_rate_hz.is_finite() && cycle_rate_hz > 0.0 {
            1.0 / cycle_rate_hz
        } else {
            0.0
        };
        Self(Arc::new(Mutex::new(Waiting {
            feed,
            period,
            outcomes: VecDeque::new(),
            taken: VecDeque::new(),
            events: 0,
            max_events,
            events_lost: 0,
            outcomes_lost: 0,
            process: None,
        })))
    }

    /// Hand rows and runs to the recorder from now on (Goal 12).
    pub(crate) fn set_process(&self, process: Process) {
        self.lock().process = Some(process);
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        // A panic while holding it leaves whole entries; keep going.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Take what the cyclic task has reported, and keep it for `poll`,
    /// as the thread does every [`DRAIN_PERIOD`]. Never waits for the
    /// task.
    pub fn drain(&self) {
        self.lock().drain();
    }

    /// Everything waiting, after a last drain: the outcomes, then the
    /// events and losses in order.
    pub(crate) fn take(&self) -> (VecDeque<Outcome>, VecDeque<Taken>) {
        let mut waiting = self.lock();
        waiting.drain();
        waiting.events = 0;
        (
            std::mem::take(&mut waiting.outcomes),
            std::mem::take(&mut waiting.taken),
        )
    }

    /// Start the thread that drains this every [`DRAIN_PERIOD`]. `None` if
    /// it could not be started; `poll` still drains.
    pub(crate) fn spawn(&self) -> Option<DrainThread> {
        let stop = Arc::new(AtomicBool::new(false));
        let (rings, stopped) = (self.clone(), Arc::clone(&stop));
        let handle = std::thread::Builder::new()
            .name("vc-gateway-drain".into())
            .spawn(move || {
                while !stopped.load(Ordering::Acquire) {
                    rings.drain();
                    std::thread::park_timeout(DRAIN_PERIOD);
                }
            })
            .ok()?;
        Some(DrainThread {
            stop,
            handle: Some(handle),
        })
    }
}

/// The running thread; dropping it stops it.
pub(crate) struct DrainThread {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for DrainThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            handle.thread().unpark();
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use vc_api::behavior::{EventKind, Owner};
    use vc_api::local::{self, CoreEnd, EventSender};
    use vc_api::{CommandResult, IoDescription};

    use super::*;

    fn description() -> IoDescription {
        IoDescription::default()
    }

    /// Run cycle `cycle`, reporting `events` events and `lost` dropped.
    fn cycle(core: &mut CoreEnd, ring: &mut EventSender, cycle: u64, events: u32, lost: u64) {
        for _ in 0..events {
            assert!(ring.push(BehaviorEvent {
                cycle,
                owner: Owner::Tool,
                kind: EventKind::State(None),
            }));
        }
        core.exchange(|_, snapshot, _| {
            snapshot.cycle = cycle;
            snapshot.events_lost = lost;
        });
    }

    fn rig(rate: f64, max_events: usize) -> (RingDrain, CoreEnd, EventSender) {
        let (mut client, mut core) = local::link(description(), 4);
        let ring = core.take_events().unwrap();
        let drain = RingDrain::with_limit(client.take_feed().unwrap(), rate, max_events);
        (drain, core, ring)
    }

    #[test]
    fn an_event_is_dated_by_its_cycle() {
        let (drain, mut core, mut ring) = rig(100.0, 100);
        cycle(&mut core, &mut ring, 10, 1, 0);
        for n in 11..=60 {
            cycle(&mut core, &mut ring, n, 0, 0);
        }
        let before = SystemTime::now();
        drain.drain();
        let after = SystemTime::now();
        let (_, taken) = drain.take();
        let [Taken::Event { event, time, .. }] = taken.as_slices().0 else {
            panic!("{taken:?}");
        };
        assert_eq!(event.cycle, 10);
        // 50 cycles of 10 ms before it was taken.
        let ago = Duration::from_millis(500);
        assert!(*time >= before - ago && *time <= after - ago, "{time:?}");
    }

    /// The simulator can stand still (D220): what was reported just before a
    /// pause was taken in it, and what comes after is not dated back into it.
    #[test]
    fn a_pause_does_not_move_the_events_beside_it() {
        let (drain, mut core, mut ring) = rig(100.0, 100);
        let thread = drain.spawn().unwrap();
        let before = SystemTime::now();
        cycle(&mut core, &mut ring, 10, 1, 0);
        let pause = Duration::from_millis(500);
        std::thread::sleep(pause);
        let resumed = SystemTime::now();
        cycle(&mut core, &mut ring, 11, 1, 0);
        drop(thread);
        let (_, taken) = drain.take();
        let times: Vec<SystemTime> = taken
            .iter()
            .map(|t| match t {
                Taken::Event { time, .. } | Taken::Lost { time, .. } => *time,
            })
            .collect();
        assert_eq!(times.len(), 2);
        // Within a drain of its cycle, with room for a busy machine.
        assert!(times[0] < before + pause / 2, "{taken:?}");
        assert!(times[1] >= resumed, "{taken:?}");
    }

    #[test]
    fn losses_take_the_place_of_what_was_dropped() {
        let (drain, mut core, mut ring) = rig(100.0, 3);
        cycle(&mut core, &mut ring, 1, 2, 0);
        // The task dropped 5 in cycle 2.
        cycle(&mut core, &mut ring, 2, 0, 5);
        drain.drain();
        // Two more than the queue holds, then one after it is emptied.
        cycle(&mut core, &mut ring, 3, 3, 5);
        drain.drain();
        // One more dropped by the task, with nothing kept since.
        cycle(&mut core, &mut ring, 4, 0, 6);
        let (_, first) = drain.take();
        cycle(&mut core, &mut ring, 5, 1, 6);
        let (_, second) = drain.take();
        let kinds: Vec<_> = first
            .iter()
            .map(|t| match t {
                Taken::Event { event, .. } => format!("event {}", event.cycle),
                Taken::Lost {
                    events,
                    outcomes,
                    cycle,
                    ..
                } => format!("lost {events} {outcomes} at {cycle}"),
            })
            .collect();
        // The 2 and the 1 make one entry: nothing was kept between them.
        assert_eq!(
            kinds,
            [
                "event 1",
                "event 1",
                "lost 5 0 at 2",
                "event 3",
                "lost 3 0 at 4"
            ]
        );
        assert!(matches!(second.as_slices().0, [Taken::Event { .. }]));
    }

    #[test]
    fn the_thread_empties_the_rings_with_nobody_taking() {
        let (drain, mut core, mut ring) = rig(1000.0, MAX_WAITING_EVENTS);
        let thread = drain.spawn().unwrap();
        let chunk = local::EVENT_CAPACITY / 2;
        let mut n = 0;
        for c in 0..6 {
            for _ in 0..chunk {
                n += 1;
                cycle(&mut core, &mut ring, n, 1, 0);
            }
            // Room for one more chunk before the ring fills.
            if c < 5 {
                std::thread::sleep(DRAIN_PERIOD * 10);
            }
        }
        core.exchange(|_, _, mut outcomes| {
            use vc_api::OutcomeSink;
            assert!(outcomes.push(Outcome {
                seq: 1,
                cycle: n,
                result: CommandResult::Applied,
            }));
        });
        drop(thread);
        let (outcomes, taken) = drain.take();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(taken.len(), 6 * chunk);
        assert!(taken.iter().all(|t| matches!(t, Taken::Event { .. })));
    }
}
