//! Serial ports on EtherCAT terminals (Goal 17, D176).
//!
//! [`Handshake`] is the controller's side of an EL6021's control and status
//! words: it turns the terminal's process image into a pipe that takes and
//! gives up to [`CHUNK`] bytes at a time. It knows nothing of the protocol
//! in those bytes.
//!
//! Everything here is plain data and a `step` run from the cyclic task: no
//! bus, no clock (the bus time is handed in), and no allocation.

#![forbid(unsafe_code)]

mod handshake;

pub use handshake::{CHUNK, Counters, Handshake, SendError};
