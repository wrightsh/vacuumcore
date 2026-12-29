//! The cyclic task.
//!
//! - [`CyclicTask`] is one cycle of work: exchange process data, apply
//!   commands, compute outputs, scale. It knows nothing about time beyond
//!   the cycle counter, so it is tested cycle by cycle.
//! - [`StatsAccumulator`] turns wake-up times into [`vc_api::CycleStats`].
//! - [`spawn`] runs a task on its own thread at a fixed period.
//!
//! - [`RtConfig`] says what to ask the operating system for: memory
//!   locking, `SCHED_FIFO`, CPU affinity. The runner always sleeps to
//!   absolute deadlines on a monotonic clock.

// `rt` is the only place `unsafe` is allowed here.
#![deny(unsafe_code)]

mod rt;
mod runner;
mod stats;
mod task;

pub use rt::{RtConfig, RtStatus};
pub use runner::{
    Opening, RunnerConfig, RunnerHandle, Stopper, spawn, spawn_opened, spawn_paced,
    spawn_with_behaviors, spawn_with_devices,
};
pub use stats::StatsAccumulator;
pub use task::{BUS_LOSS_CYCLES, CyclicTask};
