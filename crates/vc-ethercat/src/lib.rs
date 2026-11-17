//! Safe wrapper over the IgH EtherCAT master and the `IghBackend`.
//!
//! - [`terminal`]: vendor IDs, product codes, and PDO layouts of the Goal 1
//!   terminals, as plain data.
//! - [`discover`]: finds the terminals on the bus by product code.
//! - [`bus_state`]: turns master and domain state into [`vc_api::BusState`].
//! - With the `igh` feature (Linux, IgH master installed): [`Master`] and
//!   [`ActiveMaster`], a safe wrapper over `libethercat`, and
//!   [`IghBackend`], the [`vc_io::goal1::IoBackend`] for the real bus.
//!
//! Everything outside the `igh` feature builds and tests on macOS.
//!
//! `unsafe` is allowed only in the `master` module, which is the FFI
//! boundary to `vc-igh-sys` (decision D18).

#![deny(unsafe_code)]

mod discovery;
mod error;
mod state;
pub mod terminal;

#[cfg(feature = "igh")]
mod backend;
#[cfg(feature = "igh")]
#[allow(unsafe_code, reason = "FFI boundary to libethercat (decision D18)")]
mod master;

pub use discovery::{BusLayout, SlaveIdentity, discover};
pub use error::Error;
pub use state::{MasterState, WcState, bus_state};

#[cfg(feature = "igh")]
pub use backend::IghBackend;
#[cfg(feature = "igh")]
pub use master::{ActiveMaster, DomainId, EntryOffset, Master, SlaveConfigId};
