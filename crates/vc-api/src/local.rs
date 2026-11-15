//! In-process link between a client and the cyclic task.
//!
//! Commands travel through a bounded SPSC ring buffer; snapshots through a
//! triple buffer that always holds the latest one. Both are wait-free on
//! both sides and allocate only in [`link`].

use crate::{Command, Snapshot};

/// The command queue was full; the command was not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("command queue full")]
pub struct QueueFull(pub Command);

/// Create a connected pair. `command_capacity` bounds the number of
/// commands in flight.
pub fn link(command_capacity: usize) -> (ClientEnd, CoreEnd) {
    let (cmd_tx, cmd_rx) = rtrb::RingBuffer::new(command_capacity);
    let (snap_tx, snap_rx) = triple_buffer::triple_buffer(&Snapshot::default());
    (
        ClientEnd {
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
    commands: rtrb::Producer<Command>,
    snapshots: triple_buffer::Output<Snapshot>,
}

impl ClientEnd {
    /// Queue a command for the cyclic task. Never blocks.
    pub fn send(&mut self, command: Command) -> Result<(), QueueFull> {
        self.commands
            .push(command)
            .map_err(|rtrb::PushError::Full(c)| QueueFull(c))
    }

    /// The most recently published snapshot. Never blocks.
    pub fn latest(&mut self) -> Snapshot {
        *self.snapshots.read()
    }
}

/// The cyclic-task side.
pub struct CoreEnd {
    commands: rtrb::Consumer<Command>,
    snapshots: triple_buffer::Input<Snapshot>,
}

impl CoreEnd {
    /// The next pending command, if any. Never blocks.
    pub fn try_recv(&mut self) -> Option<Command> {
        self.commands.pop().ok()
    }

    /// Publish a snapshot, replacing any the client has not read. Never
    /// blocks.
    pub fn publish(&mut self, snapshot: Snapshot) {
        self.snapshots.write(snapshot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_bounded_and_ordered() {
        let (mut client, mut core) = link(2);
        client.send(Command::AllOff).unwrap();
        let set = Command::SetOutputMode {
            channel: 3,
            mode: crate::OutputMode::Manual { on: true },
        };
        client.send(set).unwrap();
        assert_eq!(
            client.send(Command::AllOff),
            Err(QueueFull(Command::AllOff))
        );
        assert_eq!(core.try_recv(), Some(Command::AllOff));
        assert_eq!(core.try_recv(), Some(set));
        assert_eq!(core.try_recv(), None);
    }

    #[test]
    fn client_sees_latest_snapshot() {
        let (mut client, mut core) = link(1);
        assert_eq!(client.latest(), Snapshot::default());
        for cycle in 1..=3 {
            core.publish(Snapshot {
                cycle,
                ..Snapshot::default()
            });
        }
        assert_eq!(client.latest().cycle, 3);
    }
}
