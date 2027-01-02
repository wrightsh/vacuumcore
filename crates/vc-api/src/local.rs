//! In-process link between a client and the cyclic task.
//!
//! Requests travel to the task through a bounded SPSC ring buffer, All off
//! through a place of its own beside it, which cannot be full (D240), and
//! their outcomes back through another ring; snapshots through a triple buffer
//! that always holds the latest one; behavior events through a ring of
//! their own, and process data rows through another (Goal 12). All are
//! wait-free on both sides and allocate only in [`link`].
//!
//! The outcome, event, and row rings, with the number of the last published
//! cycle, can be taken from the client as a [`Feed`] and emptied on a
//! thread of their own, so that a client that stops drawing does not let
//! them fill (D114).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::behavior::{BehaviorEvent, Load};
use crate::process_data::{ROW_CAPACITY, Row};
use crate::{Command, IoDescription, Outcome, OutcomeSink, Request, Snapshot};

/// The command queue was full; the request was not sent.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[error("command queue full")]
pub struct QueueFull(pub Request);

/// Outcome slots per command slot. A client that drains outcomes once a
/// frame can send this many queues' worth of requests between drains
/// before outcomes are lost.
pub const OUTCOMES_PER_COMMAND: usize = 4;

/// Behavior events the ring holds between two reads by the client. The
/// owners report a few a cycle at most; the gateway empties the ring
/// every few milliseconds whether or not its window is drawn (D114).
pub const EVENT_CAPACITY: usize = 1024;

/// Loads in flight each way. A save makes one, and the client takes each
/// back before it sends many more.
pub const LOAD_CAPACITY: usize = 8;

/// Create a connected pair for the bus in `description`.
/// `command_capacity` bounds the number of requests in flight; the outcome
/// ring holds [`OUTCOMES_PER_COMMAND`] times as many.
pub fn link(description: IoDescription, command_capacity: usize) -> (ClientEnd, CoreEnd) {
    let (cmd_tx, cmd_rx) = rtrb::RingBuffer::new(command_capacity);
    let (out_tx, out_rx) =
        rtrb::RingBuffer::new(command_capacity.saturating_mul(OUTCOMES_PER_COMMAND));
    let (snap_tx, snap_rx) = triple_buffer::triple_buffer(&Snapshot::for_description(&description));
    let (event_tx, event_rx) = rtrb::RingBuffer::new(EVENT_CAPACITY);
    let (row_tx, row_rx) = rtrb::RingBuffer::new(ROW_CAPACITY);
    let (load_tx, load_rx) = rtrb::RingBuffer::new(LOAD_CAPACITY);
    let (back_tx, back_rx) = rtrb::RingBuffer::new(LOAD_CAPACITY);
    let counts = Arc::new(Counts::default());
    let all_off = Arc::new(AllOffPlace::default());
    (
        ClientEnd {
            description,
            commands: cmd_tx,
            all_off: Arc::clone(&all_off),
            snapshots: snap_rx,
            feed: Some(Feed {
                outcomes: out_rx,
                events: event_rx,
                rows: row_rx,
                counts: Arc::clone(&counts),
            }),
            loads: load_tx,
            loaded: back_rx,
        },
        CoreEnd {
            commands: cmd_rx,
            all_off,
            outcomes: out_tx,
            snapshots: snap_tx,
            events: Some(EventSender(event_tx)),
            rows: Some(RowSender(row_tx)),
            loads: load_rx,
            loaded: back_tx,
            counts,
        },
    )
}

/// The place of an All off that the task has not taken yet: 0, or its
/// request's number with [`AllOffPlace::SET`]. A second one before the task
/// looks takes the place of the first: one All off is done for both.
#[derive(Default)]
struct AllOffPlace(AtomicU64);

impl AllOffPlace {
    const SET: u64 = 1 << 32;

    /// After every request sent before it: who sees this sees those.
    fn set(&self, seq: u32) {
        self.0.store(Self::SET | u64::from(seq), Ordering::Release);
    }

    fn take(&self) -> Option<Request> {
        let place = self.0.swap(0, Ordering::Acquire);
        // The low half is the number.
        (place != 0).then(|| Request::new(place as u32, Command::AllOff))
    }
}

/// The client (UI) side.
pub struct ClientEnd {
    description: IoDescription,
    commands: rtrb::Producer<Request>,
    all_off: Arc<AllOffPlace>,
    snapshots: triple_buffer::Output<Snapshot>,
    /// Until [`ClientEnd::take_feed`].
    feed: Option<Feed>,
    loads: rtrb::Producer<Box<Load>>,
    loaded: rtrb::Consumer<Box<Load>>,
}

/// What the cyclic task reports back besides snapshots: the outcome,
/// event, and row rings, the number of the last cycle it published, and how many
/// of each it has dropped. It can be moved to another thread
/// ([`ClientEnd::take_feed`]).
pub struct Feed {
    outcomes: rtrb::Consumer<Outcome>,
    events: rtrb::Consumer<BehaviorEvent>,
    rows: rtrb::Consumer<Row>,
    counts: Arc<Counts>,
}

/// Copied from each snapshot as it is published, for a [`Feed`] that does
/// not read snapshots.
#[derive(Default)]
struct Counts {
    cycle: AtomicU64,
    events_lost: AtomicU64,
    outcomes_lost: AtomicU64,
    rows_lost: AtomicU64,
}

impl Feed {
    /// The outcomes reported since the last call, oldest first. Never
    /// blocks.
    pub fn outcomes(&mut self) -> impl Iterator<Item = Outcome> + '_ {
        std::iter::from_fn(|| self.outcomes.pop().ok())
    }

    /// The behavior events reported since the last call, oldest first.
    /// Never blocks.
    pub fn events(&mut self) -> impl Iterator<Item = BehaviorEvent> + '_ {
        std::iter::from_fn(|| self.events.pop().ok())
    }

    /// The process data rows reported since the last call, oldest first
    /// (Goal 12). Never blocks.
    pub fn rows(&mut self) -> impl Iterator<Item = Row> + '_ {
        std::iter::from_fn(|| self.rows.pop().ok())
    }

    /// The cycle of the snapshot published last: with the time it is
    /// read, what dates an event by its cycle. 0 before the first.
    pub fn cycle(&self) -> u64 {
        self.counts.cycle.load(Ordering::Acquire)
    }

    /// [`Snapshot::events_lost`] as of [`Feed::cycle`].
    pub fn events_lost(&self) -> u64 {
        self.counts.events_lost.load(Ordering::Acquire)
    }

    /// [`Snapshot::outcomes_lost`] as of [`Feed::cycle`].
    pub fn outcomes_lost(&self) -> u64 {
        self.counts.outcomes_lost.load(Ordering::Acquire)
    }

    /// [`Snapshot::rows_lost`] as of [`Feed::cycle`].
    pub fn rows_lost(&self) -> u64 {
        self.counts.rows_lost.load(Ordering::Acquire)
    }
}

impl ClientEnd {
    /// The bus this link was made for.
    pub fn description(&self) -> &IoDescription {
        &self.description
    }

    /// Queue a request for the cyclic task. A bare [`Command`](crate::Command)
    /// is sent as request 0. Never blocks.
    ///
    /// All off is never refused: it has a place beside the queue, and the
    /// task takes it before anything that waits (D240). Of two that it has
    /// not taken yet, only the later has an outcome.
    pub fn send(&mut self, request: impl Into<Request>) -> Result<(), QueueFull> {
        let request = request.into();
        if request.command == Command::AllOff {
            self.all_off.set(request.seq);
            return Ok(());
        }
        self.commands
            .push(request)
            .map_err(|rtrb::PushError::Full(r)| QueueFull(r))
    }

    /// The outcomes reported since the last call, oldest first; none
    /// once the feed has been taken. Never blocks.
    pub fn outcomes(&mut self) -> impl Iterator<Item = Outcome> + '_ {
        self.feed.iter_mut().flat_map(Feed::outcomes)
    }

    /// The behavior events reported since the last call, oldest first;
    /// none once the feed has been taken. Never blocks.
    pub fn events(&mut self) -> impl Iterator<Item = BehaviorEvent> + '_ {
        self.feed.iter_mut().flat_map(Feed::events)
    }

    /// The process data rows reported since the last call, oldest first;
    /// none once the feed has been taken. Never blocks.
    pub fn rows(&mut self) -> impl Iterator<Item = Row> + '_ {
        self.feed.iter_mut().flat_map(Feed::rows)
    }

    /// The outcome, event, and row rings, once, to be emptied elsewhere.
    pub fn take_feed(&mut self) -> Option<Feed> {
        self.feed.take()
    }

    /// Hand `load` to the cyclic task, which applies it whole or not at
    /// all and sends it back ([`ClientEnd::loaded`]). Given back if the
    /// ring is full. Never blocks.
    pub fn send_load(&mut self, load: Box<Load>) -> Result<(), Box<Load>> {
        self.loads
            .push(load)
            .map_err(|rtrb::PushError::Full(load)| load)
    }

    /// The loads the task has dealt with since the last call, each with
    /// its result, and holding what it replaced. Dropping them here is
    /// what frees the old trees, outside the real-time thread.
    pub fn loaded(&mut self) -> impl Iterator<Item = Box<Load>> + '_ {
        std::iter::from_fn(|| self.loaded.pop().ok())
    }

    /// The most recently published snapshot. Never blocks.
    pub fn latest(&mut self) -> &Snapshot {
        self.snapshots.read()
    }
}

/// The requests of one cycle: All off if it was sent, then those that
/// waited when the first was asked for, oldest first. What arrives later is
/// for the next cycle, so a cycle's work has an end (D244).
///
/// All off is looked for before the waiting requests are counted. Everything
/// sent before it is then among the counted ones, so that none of it can
/// come in a later cycle and act after it.
pub struct Requests<'a> {
    commands: &'a mut rtrb::Consumer<Request>,
    all_off: &'a AllOffPlace,
    /// How many are still to come; `None` before the first is asked for.
    left: Option<usize>,
}

impl Iterator for Requests<'_> {
    type Item = Request;

    fn next(&mut self) -> Option<Request> {
        if self.left.is_none() {
            let all_off = self.all_off.take();
            self.left = Some(self.commands.slots());
            if all_off.is_some() {
                return all_off;
            }
        }
        let left = self.left.as_mut()?;
        *left = left.checked_sub(1)?;
        self.commands.pop().ok()
    }
}

/// The outcome ring, as the cyclic task sees it.
pub struct Outcomes<'a>(&'a mut rtrb::Producer<Outcome>);

impl OutcomeSink for Outcomes<'_> {
    fn push(&mut self, outcome: Outcome) -> bool {
        self.0.push(outcome).is_ok()
    }
}

/// The cyclic task's end of the behavior event ring. The task keeps it
/// for as long as it runs.
pub struct EventSender(rtrb::Producer<BehaviorEvent>);

impl EventSender {
    /// Report `event`; `false` if the ring was full and it was dropped.
    /// Never blocks or allocates.
    pub fn push(&mut self, event: BehaviorEvent) -> bool {
        self.0.push(event).is_ok()
    }
}

/// The cyclic task's end of the process data row ring (Goal 12). The
/// task keeps it for as long as it runs.
pub struct RowSender(rtrb::Producer<Row>);

impl RowSender {
    /// Send `row`; `false` if the ring was full and it was dropped. Never
    /// blocks or allocates.
    pub fn push(&mut self, row: Row) -> bool {
        self.0.push(row).is_ok()
    }
}

/// The cyclic-task side.
pub struct CoreEnd {
    commands: rtrb::Consumer<Request>,
    all_off: Arc<AllOffPlace>,
    outcomes: rtrb::Producer<Outcome>,
    snapshots: triple_buffer::Input<Snapshot>,
    events: Option<EventSender>,
    rows: Option<RowSender>,
    loads: rtrb::Consumer<Box<Load>>,
    loaded: rtrb::Producer<Box<Load>>,
    /// From the snapshot published last, for the [`Feed`].
    counts: Arc<Counts>,
}

impl CoreEnd {
    /// Let `apply` deal with each load that waits now, between two cycles,
    /// and send it back; one that arrives meanwhile is for the next time. A load is taken only when there is room to send it
    /// back, so nothing is ever freed here. Never blocks or allocates.
    pub fn loads(&mut self, mut apply: impl FnMut(&mut Load)) {
        for _ in 0..self.loads.slots() {
            if self.loaded.slots() == 0 {
                return;
            }
            let Ok(mut load) = self.loads.pop() else {
                return;
            };
            apply(&mut load);
            // There is room: it was checked, and only this end pushes.
            if let Err(rtrb::PushError::Full(load)) = self.loaded.push(load) {
                std::mem::forget(load);
            }
        }
    }

    /// The sending end of the behavior event ring, once: the cyclic task
    /// takes it when it is made.
    pub fn take_events(&mut self) -> Option<EventSender> {
        self.events.take()
    }

    /// The sending end of the row ring, once: the cyclic task takes it
    /// when it is made.
    pub fn take_rows(&mut self) -> Option<RowSender> {
        self.rows.take()
    }

    /// One cycle's exchange: `cycle` takes the waiting requests, reports
    /// their outcomes, and fills the snapshot in place, and the snapshot is
    /// then published, replacing any the client has not read. Never blocks
    /// or allocates. The snapshot's cycle number and loss counts are then
    /// also stored for the [`Feed`]: four atomic stores.
    ///
    /// The snapshot handed to `cycle` holds stale values from an earlier
    /// cycle; `cycle` must overwrite every field.
    pub fn exchange(&mut self, cycle: impl FnOnce(Requests<'_>, &mut Snapshot, Outcomes<'_>)) {
        let snapshot = self.snapshots.input_buffer_mut();
        cycle(
            Requests {
                commands: &mut self.commands,
                all_off: &self.all_off,
                left: None,
            },
            snapshot,
            Outcomes(&mut self.outcomes),
        );
        let (number, events_lost, outcomes_lost, rows_lost) = (
            snapshot.cycle,
            snapshot.events_lost,
            snapshot.outcomes_lost,
            snapshot.rows_lost,
        );
        self.snapshots.publish();
        // The counts first: a reader that sees the cycle sees its counts.
        let counts = &self.counts;
        counts.events_lost.store(events_lost, Ordering::Relaxed);
        counts.outcomes_lost.store(outcomes_lost, Ordering::Relaxed);
        counts.rows_lost.store(rows_lost, Ordering::Relaxed);
        counts.cycle.store(number, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, CommandResult, OutputMode, SignalDescription, SignalId, SignalKind};

    fn description(signals: usize) -> IoDescription {
        IoDescription {
            slaves: Vec::new(),
            devices: Vec::new(),
            systems: Vec::new(),
            owners: Vec::new(),
            ports: Vec::new(),
            instruments: Vec::new(),
            signals: (0..signals)
                .map(|n| SignalDescription {
                    name: format!("s{n}"),
                    slave: 0,
                    direction: crate::Direction::Output,
                    kind: SignalKind::Digital,
                    unit: String::new(),
                    range: None,
                    max_toggle_hz: None,
                    fault: Vec::new(),
                    owner: None,
                    port: false,
                })
                .collect(),
        }
    }

    fn on(seq: u32) -> Request {
        let set = Command::SetDigital {
            signal: SignalId(3),
            mode: OutputMode::Manual { on: true },
        };
        Request::new(seq, set)
    }

    #[test]
    fn commands_are_bounded_and_ordered() {
        let (mut client, mut core) = link(description(4), 2);
        client.send(on(1)).unwrap();
        client.send(on(2)).unwrap();
        assert_eq!(client.send(on(3)), Err(QueueFull(on(3))));
        let mut seen = Vec::new();
        core.exchange(|requests, _, _| seen.extend(requests));
        assert_eq!(seen, [on(1), on(2)]);
        core.exchange(|mut requests, _, _| assert_eq!(requests.next(), None));
    }

    /// D240: All off is accepted with the queue full and comes before all
    /// that waits. Of two that wait, the later stands for both.
    #[test]
    fn all_off_is_never_refused_and_comes_first() {
        let (mut client, mut core) = link(description(4), 2);
        client.send(on(1)).unwrap();
        client.send(on(2)).unwrap();
        let all_off = |seq| Request::new(seq, Command::AllOff);
        client.send(all_off(3)).unwrap();
        client.send(all_off(u32::MAX)).unwrap();
        // An exchange that takes no requests loses none.
        core.exchange(|_, _, _| {});
        let mut seen = Vec::new();
        core.exchange(|requests, _, _| seen.extend(requests));
        assert_eq!(seen, [all_off(u32::MAX), on(1), on(2)]);
        core.exchange(|mut requests, _, _| assert_eq!(requests.next(), None));
    }

    /// Whatever the two threads do, no command sent before an All off comes
    /// in a later cycle than it.
    #[test]
    fn no_command_sent_before_an_all_off_comes_after_it() {
        const LAST: u32 = 200_000;
        let (mut client, mut core) = link(description(4), 8);
        let sender = std::thread::spawn(move || {
            for seq in 1..=LAST {
                let request = match seq % 7 == 0 || seq == LAST {
                    true => Request::new(seq, Command::AllOff),
                    false => on(seq),
                };
                while client.send(request).is_err() {
                    std::thread::yield_now();
                }
            }
        });
        let (mut off, mut with) = (0, 0);
        while off < LAST {
            core.exchange(|requests, _, _| {
                let before = off;
                for (n, request) in requests.enumerate() {
                    if request.command == Command::AllOff {
                        assert_eq!(n, 0, "it comes first");
                        off = request.seq;
                    } else {
                        assert!(request.seq > before, "{} after {before}", request.seq);
                        with += u32::from(off > before);
                    }
                }
            });
        }
        sender.join().unwrap();
        assert!(with > 0, "no command was ever taken with an All off");
    }

    #[test]
    fn snapshots_are_sized_for_the_bus_and_the_latest_wins() {
        let (mut client, mut core) = link(description(5), 1);
        assert_eq!(client.description().signal("s4"), Some(SignalId(4)));
        assert_eq!(client.latest(), &Snapshot::new(5, 0));
        for cycle in 1..=3 {
            core.exchange(|_, snapshot, _| {
                assert_eq!(snapshot.raw.len(), 5);
                snapshot.cycle = cycle;
                snapshot.events_lost = cycle * 2;
                snapshot.raw[2] = 1;
            });
        }
        let feed = client.take_feed().unwrap();
        assert_eq!(
            (feed.cycle(), feed.events_lost(), feed.outcomes_lost()),
            (3, 6, 0)
        );
        assert!(client.take_feed().is_none(), "taken once");
        let latest = client.latest();
        assert_eq!(latest.cycle, 3);
        assert!(latest.is_on(SignalId(2)));
        assert!(!latest.is_on(SignalId(99)));
    }

    #[test]
    fn rows_are_bounded_ordered_and_their_loss_reaches_the_feed() {
        use crate::behavior::BehaviorId;
        let (mut client, mut core) = link(description(1), 1);
        let mut sender = core.take_rows().expect("rows");
        assert!(core.take_rows().is_none(), "taken once");
        let row = |t_ms| {
            let mut row = Row::new(1, BehaviorId(0), 1);
            row.t_ms = t_ms;
            row
        };
        let pushed: Vec<bool> = (0..=ROW_CAPACITY as u32)
            .map(|t| sender.push(row(t)))
            .collect();
        assert_eq!(pushed.iter().filter(|ok| **ok).count(), ROW_CAPACITY);
        assert!(!pushed[ROW_CAPACITY], "the one past capacity is dropped");
        core.exchange(|_, snapshot, _| {
            snapshot.cycle = 1;
            snapshot.rows_lost = 1;
        });
        let mut feed = client.take_feed().expect("feed");
        assert_eq!(feed.rows_lost(), 1);
        let got: Vec<u32> = feed.rows().map(|r| r.t_ms).collect();
        assert_eq!(got, (0..ROW_CAPACITY as u32).collect::<Vec<_>>());
        assert_eq!(feed.rows().next(), None);
    }

    #[test]
    fn outcomes_are_bounded_and_ordered() {
        let (mut client, mut core) = link(description(1), 1);
        let applied = |seq| Outcome {
            seq,
            cycle: 9,
            result: CommandResult::Applied,
        };
        let capacity = OUTCOMES_PER_COMMAND;
        let mut pushed = Vec::new();
        core.exchange(|_, _, mut outcomes| {
            for seq in 0..=capacity as u32 {
                pushed.push(outcomes.push(applied(seq)));
            }
        });
        assert_eq!(pushed.iter().filter(|ok| **ok).count(), capacity);
        assert!(!pushed[capacity], "the one past capacity is dropped");
        let got: Vec<_> = client.outcomes().map(|o| o.seq).collect();
        assert_eq!(got, (0..capacity as u32).collect::<Vec<_>>());
        assert_eq!(client.outcomes().next(), None);
    }

    /// F016, D244: a cycle takes what waited when it began, and what arrives
    /// while it does waits for the next.
    #[test]
    fn a_queue_refilled_while_it_is_read_ends_at_what_waited() {
        let (mut client, mut core) = link(description(4), 2);
        client.send(on(0)).unwrap();
        client.send(on(1)).unwrap();
        let mut next = 2;
        for cycle in 0..5 {
            let mut taken = Vec::new();
            core.exchange(|requests, _, _| {
                for request in requests {
                    taken.push(request.seq);
                    client.send(on(next)).unwrap();
                    next += 1;
                }
            });
            assert_eq!(taken, [cycle * 2, cycle * 2 + 1]);
        }
    }

    /// The same for loads, though the client takes them back at once.
    #[test]
    fn loads_sent_while_they_are_taken_wait_for_the_next_cycle() {
        let (mut client, mut core) = link(description(1), 1);
        let load = |version| {
            Box::new(Load {
                version,
                entries: Vec::new(),
                states: Vec::new(),
                result: None,
                recipes: Vec::new(),
                settings: Vec::new(),
            })
        };
        assert!(client.send_load(load(0)).is_ok());
        for cycle in 0..5 {
            let mut taken = Vec::new();
            core.loads(|l| {
                taken.push(l.version);
                client.loaded().for_each(drop);
                assert!(client.send_load(load(cycle + 1)).is_ok());
            });
            assert_eq!(taken, [cycle]);
        }
    }
}
