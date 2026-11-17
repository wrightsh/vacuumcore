//! The Goal 1 cyclic task and runner over the two-`u8` backend. Removed
//! with the rest of the Goal 1 types in Goal 2 steps 2.4 and 2.5.

mod runner;
mod task;

pub use runner::{RunnerHandle, spawn};
pub use task::CyclicTask;
