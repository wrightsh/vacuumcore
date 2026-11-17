//! The Goal 1 command and snapshot types: eight digital outputs and eight
//! digital inputs, fixed in code. The bench panel and the IgH backend
//! still use them; Goal 2 steps 2.4 and 2.5 move both to the types in the
//! crate root and this module is removed.

pub mod local;

use crate::{BusState, CycleStats, OutputMode};

/// Number of digital output channels (EL2008) and input channels (EL1008).
pub const CHANNELS: usize = 8;

/// A request from a client to the cyclic task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Set the mode of one output channel (`0..CHANNELS`). Commands for
    /// channels outside that range are ignored. Entering toggle mode always
    /// starts a fresh phase, high first.
    SetOutputMode { channel: u8, mode: OutputMode },
    /// Every channel to `Manual { on: false }`.
    AllOff,
}

/// The state of the I/O at the end of one cycle, published every cycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Cycle number, counting from 0.
    pub cycle: u64,
    /// Bit n = input n, as read this cycle.
    pub inputs: u8,
    /// Bit n = output n, as written this cycle.
    pub outputs: u8,
    /// Current mode of each output channel.
    pub modes: [OutputMode; CHANNELS],
    pub bus: BusState,
    pub timing: CycleStats,
}
