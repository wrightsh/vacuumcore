//! The I/O backend boundary and the simulated backend.
//!
//! The rest of VacuumCore drives I/O only through [`IoBackend`] and does not
//! know whether the bus is real or simulated. The trait is deliberately
//! narrow for Goal 1 (eight inputs, eight outputs); Goal 2 replaces the two
//! `u8`s with a general process image.

#![forbid(unsafe_code)]

mod sim;

pub use sim::{InputPattern, SimBackend, SimConfig};
pub use vc_api::BusState;

/// One cycle of process-data exchange, called from the cyclic task in this
/// order: `receive`, `inputs`, `set_outputs`, `send`.
///
/// Implementations must obey the real-time rules: no allocation, no
/// blocking, no I/O other than the bus itself.
pub trait IoBackend {
    /// Fetch the process data that arrived since the last `send`.
    fn receive(&mut self);
    /// Bit n = input n, from the last `receive`.
    fn inputs(&self) -> u8;
    /// Bit n = output n, to go out with the next `send`.
    fn set_outputs(&mut self, bits: u8);
    /// Queue the process data for transmission.
    fn send(&mut self);
    fn bus_state(&self) -> BusState;
}

impl<B: IoBackend + ?Sized> IoBackend for Box<B> {
    fn receive(&mut self) {
        (**self).receive();
    }
    fn inputs(&self) -> u8 {
        (**self).inputs()
    }
    fn set_outputs(&mut self, bits: u8) {
        (**self).set_outputs(bits);
    }
    fn send(&mut self) {
        (**self).send();
    }
    fn bus_state(&self) -> BusState {
        (**self).bus_state()
    }
}
