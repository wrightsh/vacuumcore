//! In-process link between a client and the cyclic task.
//!
//! Requests travel to the task through a bounded SPSC ring buffer, and
//! their outcomes back through another; snapshots through a triple buffer
//! that always holds the latest one. All are wait-free on both sides and
//! allocate only in [`link`].

use crate::{IoDescription, Outcome, OutcomeSink, Request, Snapshot};

/// The command queue was full; the request was not sent.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[error("command queue full")]
pub struct QueueFull(pub Request);

/// Outcome slots per command slot. A client that drains outcomes once a
/// frame can send this many queues' worth of requests between drains
/// before outcomes are lost.
pub const OUTCOMES_PER_COMMAND: usize = 4;

/// Create a connected pair for the bus in `description`.
/// `command_capacity` bounds the number of requests in flight; the outcome
/// ring holds [`OUTCOMES_PER_COMMAND`] times as many.
pub fn link(description: IoDescription, command_capacity: usize) -> (ClientEnd, CoreEnd) {
    let (cmd_tx, cmd_rx) = rtrb::RingBuffer::new(command_capacity);
    let (out_tx, out_rx) =
        rtrb::RingBuffer::new(command_capacity.saturating_mul(OUTCOMES_PER_COMMAND));
    let (snap_tx, snap_rx) = triple_buffer::triple_buffer(&Snapshot::for_description(&description));
    (
        ClientEnd {
            description,
            commands: cmd_tx,
            outcomes: out_rx,
            snapshots: snap_rx,
        },
        CoreEnd {
            commands: cmd_rx,
            outcomes: out_tx,
            snapshots: snap_tx,
        },
    )
}

/// The client (UI) side.
pub struct ClientEnd {
    description: IoDescription,
    commands: rtrb::Producer<Request>,
    outcomes: rtrb::Consumer<Outcome>,
    snapshots: triple_buffer::Output<Snapshot>,
}

impl ClientEnd {
    /// The bus this link was made for.
    pub fn description(&self) -> &IoDescription {
        &self.description
    }

    /// Queue a request for the cyclic task. A bare [`Command`](crate::Command)
    /// is sent as request 0. Never blocks.
    pub fn send(&mut self, request: impl Into<Request>) -> Result<(), QueueFull> {
        self.commands
            .push(request.into())
            .map_err(|rtrb::PushError::Full(r)| QueueFull(r))
    }

    /// The outcomes reported since the last call, oldest first. Never
    /// blocks.
    pub fn outcomes(&mut self) -> impl Iterator<Item = Outcome> + '_ {
        std::iter::from_fn(|| self.outcomes.pop().ok())
    }

    /// The most recently published snapshot. Never blocks.
    pub fn latest(&mut self) -> &Snapshot {
        self.snapshots.read()
    }
}

/// The pending requests, oldest first.
pub struct Requests<'a>(&'a mut rtrb::Consumer<Request>);

impl Iterator for Requests<'_> {
    type Item = Request;

    fn next(&mut self) -> Option<Request> {
        self.0.pop().ok()
    }
}

/// The outcome ring, as the cyclic task sees it.
pub struct Outcomes<'a>(&'a mut rtrb::Producer<Outcome>);

impl OutcomeSink for Outcomes<'_> {
    fn push(&mut self, outcome: Outcome) -> bool {
        self.0.push(outcome).is_ok()
    }
}

/// The cyclic-task side.
pub struct CoreEnd {
    commands: rtrb::Consumer<Request>,
    outcomes: rtrb::Producer<Outcome>,
    snapshots: triple_buffer::Input<Snapshot>,
}

impl CoreEnd {
    /// One cycle's exchange: `cycle` drains the pending requests, reports
    /// their outcomes, and fills the snapshot in place, and the snapshot is
    /// then published, replacing any the client has not read. Never blocks
    /// or allocates.
    ///
    /// The snapshot handed to `cycle` holds stale values from an earlier
    /// cycle; `cycle` must overwrite every field.
    pub fn exchange(&mut self, cycle: impl FnOnce(Requests<'_>, &mut Snapshot, Outcomes<'_>)) {
        cycle(
            Requests(&mut self.commands),
            self.snapshots.input_buffer_mut(),
            Outcomes(&mut self.outcomes),
        );
        self.snapshots.publish();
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
                })
                .collect(),
        }
    }

    #[test]
    fn commands_are_bounded_and_ordered() {
        let (mut client, mut core) = link(description(4), 2);
        client.send(Command::AllOff).unwrap();
        let set = Command::SetDigital {
            signal: SignalId(3),
            mode: OutputMode::Manual { on: true },
        };
        client.send(set).unwrap();
        assert_eq!(
            client.send(Request::new(7, Command::AllOff)),
            Err(QueueFull(Request::new(7, Command::AllOff)))
        );
        let mut seen = Vec::new();
        core.exchange(|requests, _, _| seen.extend(requests));
        assert_eq!(seen, [Command::AllOff.into(), set.into()]);
        core.exchange(|mut requests, _, _| assert_eq!(requests.next(), None));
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
                snapshot.raw[2] = 1;
            });
        }
        let latest = client.latest();
        assert_eq!(latest.cycle, 3);
        assert!(latest.is_on(SignalId(2)));
        assert!(!latest.is_on(SignalId(99)));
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
}
