//! The I/O backend boundary and the simulated backend.
//!
//! The rest of VacuumCore drives I/O only through [`IoBackend`] and does not
//! know whether the bus is real or simulated. Process data crosses the
//! boundary as a process image: one raw `i32` per signal of the
//! [`ResolvedBus`](vc_config::ResolvedBus), indexed like its `signals`.

#![forbid(unsafe_code)]

mod describe;
mod ports;
mod sim;
mod sim_port;

pub use describe::{describe, describe_tool, describe_with_devices};
pub use ports::{InstrumentChange, Ports};
pub use sim::{GasFault, SimBackend};
pub use sim_port::InstrumentFault;
pub use vc_api::{BusState, SlaveState};
pub use vc_device::BusTime;

/// One cycle of process-data exchange, called from the cyclic task in this
/// order: `receive`, `read_inputs`, `write_outputs`, `send`.
///
/// `image` has one slot per signal on the bus. Whatever the width of a
/// signal on the wire, its slot holds the value as an `i32`; one-bit
/// signals are 0 or 1. An image of the wrong length is handled without
/// panicking: slots that do not exist are skipped.
///
/// Implementations must obey the real-time rules: no allocation, no
/// blocking, no I/O other than the bus itself.
pub trait IoBackend {
    /// Fetch the process data that arrived since the last `send`.
    fn receive(&mut self);
    /// Copy every input signal from the last `receive` into its slot.
    /// Output slots are left alone.
    fn read_inputs(&self, image: &mut [i32]);
    /// Take every output signal from its slot, to go out with the next
    /// `send`. Input slots are ignored.
    fn write_outputs(&mut self, image: &[i32]);
    /// Queue the process data for transmission.
    fn send(&mut self);
    fn bus_state(&self) -> BusState;
    /// Time on the bus: the number of process-data exchanges before this
    /// cycle's, times the cycle period, so the first cycle is 0. It does
    /// not come from the wall clock, advances by exactly one period per
    /// cycle, and is the same for every device within a cycle. Valid after
    /// `receive`.
    fn bus_time(&self) -> BusTime;
    /// Copy the state of each slave, in bus order, into `states`. A
    /// backend may refresh some slaves less often than every cycle. The
    /// default leaves `states` as it is.
    fn slave_states(&self, states: &mut [SlaveState]) {
        let _ = states;
    }
}

impl<B: IoBackend + ?Sized> IoBackend for Box<B> {
    fn receive(&mut self) {
        (**self).receive();
    }
    fn read_inputs(&self, image: &mut [i32]) {
        (**self).read_inputs(image);
    }
    fn write_outputs(&mut self, image: &[i32]) {
        (**self).write_outputs(image);
    }
    fn send(&mut self) {
        (**self).send();
    }
    fn bus_state(&self) -> BusState {
        (**self).bus_state()
    }
    fn bus_time(&self) -> BusTime {
        (**self).bus_time()
    }
    fn slave_states(&self, states: &mut [SlaveState]) {
        (**self).slave_states(states);
    }
}
