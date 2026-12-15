//! The behavior tree engine (Goal 7, D73 and D79).
//!
//! A [`Tree`] is a flat array of `Copy` nodes, built once outside the
//! real-time thread from a nested [`Spec`]. A [`Run`] holds what one
//! execution of a tree needs (a status, a counter, and a start time per
//! node) in arrays of fixed size, so a tick allocates nothing and its work
//! is bounded by the limits below.
//!
//! The engine knows the standard nodes. What a tree does to the outside
//! (send device commands, run another behavior, set a state) is a leaf of
//! the caller's own type `L`, and what it reads is a condition of the
//! caller's type `C`; both reach the caller through [`Leaves`]. So do a
//! time that is a recipe's parameter ([`Time::Param`]) and the steps of a
//! `steps` node (Goal 9, D98): the engine knows no recipe. The engine
//! does no I/O and reads no clock: time is the bus time handed to
//! [`Run::tick`].
//!
//! Abort, hold, and retry (Goal 11, D118 and D119): the `all` node goes
//! on past a failure; a `hold` node catches its child's failure, or a
//! fault the caller hands it ([`Run::catch`]), runs its `on_hold`, and
//! waits for [`Run::retry`]; a `wait` with conditions counts only while
//! they hold and keeps its count across a retry.
//!
//! A behavior is sequencing for equipment protection and process
//! correctness. It is not a safety function.

#![forbid(unsafe_code)]

mod run;
mod tree;

pub use run::{Caught, Held, LeafTick, Leaves, NodeStatus, RetryRefused, Run, Status};
pub use tree::{BuildError, Kind, Node, NodeId, ParamId, Problem, SettingId, Spec, Time, Tree};

/// The most nodes in one tree.
pub const MAX_NODES: usize = 128;
/// The deepest a tree can be; the root is at depth 1.
pub const MAX_DEPTH: usize = 16;
/// The most conditions in one `check`, `wait_until`, or counting `wait`.
pub const MAX_CONDITIONS: usize = 8;
/// The most retries a `hold` node may allow (Goal 11, D118).
pub const MAX_RETRIES: u8 = 100;
/// The most windows in one tree (Goal 13, D143): a window's number, from
/// 1, fits in four bits of a process data row.
pub const MAX_WINDOWS: u8 = 15;
