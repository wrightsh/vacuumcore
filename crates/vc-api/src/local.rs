//! In-process link between a client and the cyclic task.
//!
//! Commands travel through a bounded SPSC ring buffer; snapshots through a
//! triple buffer that always holds the latest one. Both are wait-free on
//! both sides and allocate only in [`link`].

use crate::{Command, IoDescription, Snapshot};

/// The command queue was full; the command was not sent.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[error("command queue full")]
pub struct QueueFull(pub Command);

/// Create a connected pair for the bus in `description`.
/// `command_capacity` bounds the number of commands in flight.
pub fn link(description: IoDescription, command_capacity: usize) -> (ClientEnd, CoreEnd) {
    let (cmd_tx, cmd_rx) = rtrb::RingBuffer::new(command_capacity);
    let (snap_tx, snap_rx) = triple_buffer::triple_buffer(&Snapshot::for_description(&description));
    (
        ClientEnd {
            description,
            commands: cmd_tx,
            snapshots: snap_rx,
        },
        CoreEnd {
            commands: cmd_rx,
            snapshots: snap_tx,
        },
    )
}

/// The client (UI) side.
pub struct ClientEnd {
    description: IoDescription,
    commands: rtrb::Producer<Command>,
    snapshots: triple_buffer::Output<Snapshot>,
}

impl ClientEnd {
    /// The bus this link was made for.
    pub fn description(&self) -> &IoDescription {
        &self.description
    }

    /// Queue a command for the cyclic task. Never blocks.
    pub fn send(&mut self, command: Command) -> Result<(), QueueFull> {
        self.commands
            .push(command)
            .map_err(|rtrb::PushError::Full(c)| QueueFull(c))
    }

    /// The most recently published snapshot. Never blocks.
    pub fn latest(&mut self) -> &Snapshot {
        self.snapshots.read()
    }
}

/// The pending commands, oldest first.
pub struct Commands<'a>(&'a mut rtrb::Consumer<Command>);

impl Iterator for Commands<'_> {
    type Item = Command;

    fn next(&mut self) -> Option<Command> {
        self.0.pop().ok()
    }
}

/// The cyclic-task side.
pub struct CoreEnd {
    commands: rtrb::Consumer<Command>,
    snapshots: triple_buffer::Input<Snapshot>,
}

impl CoreEnd {
    /// One cycle's exchange: `cycle` drains the pending commands and fills
    /// the snapshot in place, and the snapshot is then published,
    /// replacing any the client has not read. Never blocks or allocates.
    ///
    /// The snapshot handed to `cycle` holds stale values from an earlier
    /// cycle; `cycle` must overwrite every field.
    pub fn exchange(&mut self, cycle: impl FnOnce(Commands<'_>, &mut Snapshot)) {
        cycle(
            Commands(&mut self.commands),
            self.snapshots.input_buffer_mut(),
        );
        self.snapshots.publish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OutputMode, SignalDescription, SignalId, SignalKind};

    fn description(signals: usize) -> IoDescription {
        IoDescription {
            slaves: Vec::new(),
            devices: Vec::new(),
            systems: Vec::new(),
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
            client.send(Command::AllOff),
            Err(QueueFull(Command::AllOff))
        );
        let mut seen = Vec::new();
        core.exchange(|commands, _| seen.extend(commands));
        assert_eq!(seen, [Command::AllOff, set]);
        core.exchange(|mut commands, _| assert_eq!(commands.next(), None));
    }

    #[test]
    fn snapshots_are_sized_for_the_bus_and_the_latest_wins() {
        let (mut client, mut core) = link(description(5), 1);
        assert_eq!(client.description().signal("s4"), Some(SignalId(4)));
        assert_eq!(client.latest(), &Snapshot::new(5, 0));
        for cycle in 1..=3 {
            core.exchange(|_, snapshot| {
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
}
