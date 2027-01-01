//! Serial ports on EtherCAT terminals (Goal 17, D176).
//!
//! [`Handshake`] is the controller's side of an EL6021's control and status
//! words: it turns the terminal's process image into a pipe that takes and
//! gives up to [`CHUNK`] bytes at a time. It knows nothing of the protocol
//! in those bytes. [`Master`] is a Modbus RTU master that polls the
//! instruments on the line, and [`Port`] is the two together.
//!
//! A register is what an instrument was last told, not an output that goes
//! off (D177): it stands when the bus is lost or the program ends.
//!
//! Everything here is plain data and a `step` run from the cyclic task: no
//! bus, no clock (the bus time is handed in), and no allocation.

#![forbid(unsafe_code)]

mod handshake;
mod master;
mod port;
pub mod rtu;

pub use handshake::{CHUNK, Counters, Handshake, SendError};
pub use master::{
    Float, Instrument, InstrumentStatus, Link, Master, Output, PollError, Read, Timing, Write,
};
pub use port::Port;
