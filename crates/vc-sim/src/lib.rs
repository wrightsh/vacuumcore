//! The simulated backend: an [`IoBackend`](vc_io::IoBackend) with a plant
//! behind its terminals, configured by the `[sim]` entries of the bus file.
//!
//! It is a model for testing sequencing and equipment protection. What
//! passes on it shows the logic against the model, not the hardware. It
//! knows the bus and nothing of devices, and it runs inside the cyclic
//! task, so the real-time rules hold for all of it.

#![forbid(unsafe_code)]

mod sim;
mod sim_port;

pub use sim::{GasFault, SimBackend};
pub use sim_port::InstrumentFault;
