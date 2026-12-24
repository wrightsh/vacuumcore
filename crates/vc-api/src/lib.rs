//! Types that cross the boundary between the cyclic task and its clients.
//!
//! A client receives one [`IoDescription`] when the link is made, then
//! sends [`Command`]s as numbered [`Request`]s, and reads [`Snapshot`]s
//! and one [`Outcome`] per request. In Goal 2 both sides live in
//! one process and are connected by [`local::link`]; at the service split,
//! a future goal (D130), the same types move onto a socket.

#![forbid(unsafe_code)]

pub mod behavior;
mod device;
pub mod interlock;
mod io;
mod lists;
pub mod local;
mod outcome;
pub mod process_data;
mod reading;
pub mod registry;
pub mod toggle;

pub use device::{
    DeviceCommand, DeviceDescription, DeviceId, DeviceKind, DeviceStatus, InterlockDescription,
    SystemDescription, trip_label,
};
pub use interlock::{ConditionState, InterlockStatus, Trip, ValuePlace};
pub use io::{
    Command, Direction, InstrumentDescription, InterlockAction, IoDescription, PortDescription,
    SignalDescription, SignalId, SignalKind, SlaveDescription, Snapshot,
};
pub use outcome::{CommandResult, Discard, Outcome, OutcomeSink, RejectReason, Request};
pub use reading::{Reading, Variable};
pub use registry::{CommandId, CommandSpec, Level, id_of, spec, specs};
pub use vc_serial::{Counters as PortCounters, InstrumentStatus, Link as InstrumentLink};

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

/// The state of one slave as the master sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlaveState {
    /// The slave answers on the bus.
    pub online: bool,
    /// The slave is in OP and its configuration has been applied.
    pub operational: bool,
    /// AL state: one of the `BusState::AL_*` values, 0 when unknown.
    pub al_state: u8,
}

impl SlaveState {
    /// A slave in OP, as the simulator reports every slave.
    pub const OP: Self = Self {
        online: true,
        operational: true,
        al_state: BusState::AL_OP,
    };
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
