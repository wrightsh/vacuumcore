//! Types that cross the boundary between the cyclic task and its clients.
//!
//! Clients send [`Command`]s and read [`Snapshot`]s. In Goal 1 both sides
//! live in one process and are connected by [`local::link`]; in Goal 3 the
//! same types move onto a socket.

#![forbid(unsafe_code)]

pub mod local;
pub mod toggle;

/// Number of digital output channels (EL2008) and input channels (EL1008).
pub const CHANNELS: usize = 8;

/// How the cyclic task drives one output channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputMode {
    /// Hold the output at a fixed level.
    Manual { on: bool },
    /// 50 % duty square wave, high for `half_period_cycles`, then low for
    /// as many. Use [`toggle::setting`] to derive it from a frequency.
    /// A value of 0 is treated as 1.
    Toggle { half_period_cycles: u32 },
}

impl Default for OutputMode {
    fn default() -> Self {
        Self::Manual { on: false }
    }
}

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

/// Bus health as reported by the I/O backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BusState {
    /// Ethernet link of the EtherCAT port is up.
    pub link_up: bool,
    /// Number of slaves answering on the bus.
    pub slaves_responding: u16,
    /// Bitwise OR of the AL states of all responding slaves
    /// (see the `AL_*` constants). Exactly [`BusState::AL_OP`] when every
    /// slave is in OP.
    pub al_states: u8,
    /// The process-data working counter matched the expected value.
    pub wkc_ok: bool,
}

impl BusState {
    pub const AL_INIT: u8 = 0x01;
    pub const AL_PREOP: u8 = 0x02;
    pub const AL_SAFEOP: u8 = 0x04;
    pub const AL_OP: u8 = 0x08;

    /// Link up, all slaves in OP, and process data exchanged correctly.
    pub fn is_operational(&self) -> bool {
        self.link_up && self.slaves_responding > 0 && self.al_states == Self::AL_OP && self.wkc_ok
    }
}

/// Timing of the cyclic task since it started. All values in nanoseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CycleStats {
    /// The configured cycle period.
    pub nominal_period_ns: u64,
    /// Shortest, longest, and mean time between consecutive wake-ups.
    pub period_min_ns: u64,
    pub period_max_ns: u64,
    pub period_mean_ns: u64,
    /// Longest delay between a scheduled wake-up time and the actual one.
    pub latency_max_ns: u64,
    /// Number of cycle deadlines missed entirely.
    pub overruns: u64,
}

impl CycleStats {
    /// The configured cycle rate in Hz, or 0 if the period is unknown.
    pub fn nominal_rate_hz(&self) -> f64 {
        if self.nominal_period_ns == 0 {
            0.0
        } else {
            1e9 / self.nominal_period_ns as f64
        }
    }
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
