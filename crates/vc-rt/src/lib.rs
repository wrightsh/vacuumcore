//! The cyclic task.
//!
//! - [`CyclicTask`] is one cycle of work: exchange process data, apply
//!   commands, compute outputs, scale. It knows nothing about time beyond
//!   the cycle counter, so it is tested cycle by cycle.
//! - [`StatsAccumulator`] turns wake-up times into [`vc_api::CycleStats`].
//! - [`spawn`] runs a task on its own thread at a fixed period.
//!
//! Real-time thread setup (`mlockall`, `SCHED_FIFO`, CPU affinity, absolute
//! sleeps on `CLOCK_MONOTONIC`) arrives in Goal 1 step 1.7; until then the
//! runner uses portable `std` sleeps.

// Step 1.7 adds an RT setup module, the only place `unsafe` is allowed here.
#![deny(unsafe_code)]

pub mod goal1;
mod runner;
mod stats;
mod task;

pub use runner::{RunnerConfig, RunnerHandle, spawn};
pub use stats::StatsAccumulator;
pub use task::CyclicTask;
