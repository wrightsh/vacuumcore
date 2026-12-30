//! The simulated backend: an [`IoBackend`](vc_io::IoBackend) with a plant
//! behind its terminals, configured by the `[sim]` entries of the bus file.
//!
//! It is a model for testing sequencing and equipment protection. What
//! passes on it shows the logic against the model, not the hardware. It
//! knows the bus and nothing of devices, and it runs inside the cyclic
//! task, so the real-time rules hold for all of it.

#![forbid(unsafe_code)]

mod fault;
mod link;
mod named;
mod sim;
mod sim_port;

pub use fault::{FAULTS, Fault, FaultError, FaultKind, FaultRow, FaultValue, Layer, Model, Target};
/// Whether the simulated bus runs or stands still: made beside [`link`], and
/// given with its handle.
pub use vc_io::PaceHandle;

pub use link::{COMMAND_CAPACITY, SimCommand, SimError, SimHandle, link, link_to};
pub use named::NamedFaultError;
pub use sim::{
    End, FaultInForce, MAX_FAULTS, Moves, NOT_MODELLED, Part, PartKind, Path, PlantDescription,
    PlantSnapshot, Seat, Setting, SettingOf, SimBackend, TimedFault, Truth,
};
