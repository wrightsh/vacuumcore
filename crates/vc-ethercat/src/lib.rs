//! The IgH EtherCAT master as a VacuumCore I/O backend.
//!
//! - [`check_bus`]: compares the slaves on the bus with the bus file
//!   (decision D19); [`starter_file`] writes a bus file for `--scan`.
//! - [`pdo`]: reading and writing a signal in the process data.
//! - [`bus_state`]: turns master and domain state into [`vc_api::BusState`].
//! - With the `igh` feature (Linux, IgH master installed): [`Master`] and
//!   [`ActiveMaster`], a safe wrapper over `libethercat`, and
//!   [`IghBackend`], the [`vc_io::IoBackend`] for the real bus, built from
//!   a [`vc_config::ResolvedBus`].
//!
//! Everything outside the `igh` feature builds and tests on macOS.
//!
//! `unsafe` is allowed only in the `master` module, which is the FFI
//! boundary to `vc-igh-sys` (decision D18).

#![deny(unsafe_code)]

mod check;
mod error;
pub mod pdo;
mod state;

#[cfg(feature = "igh")]
mod backend;
#[cfg(feature = "igh")]
#[allow(unsafe_code, reason = "FFI boundary to libethercat (decision D18)")]
mod master;

pub use check::{SlaveIdentity, check_bus, check_ports, starter_file};
pub use error::Error;
pub use state::{MasterState, WcState, bus_state};

#[cfg(feature = "igh")]
pub use backend::IghBackend;
#[cfg(feature = "igh")]
pub use master::{ActiveMaster, DomainId, EntryOffset, Master, SlaveConfigId};
