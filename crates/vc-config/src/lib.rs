//! The terminal catalogue and the bus configuration.
//!
//! A [`Catalogue`] describes terminal types; a bus file says which type
//! sits at which position and names its signals. [`resolve`] checks one
//! against the other and produces a [`ResolvedBus`], the single description
//! that the simulator, the IgH backend, and the panel are built from.
//!
//! Everything here runs at startup, outside the cyclic task, except
//! [`Scale`], whose conversions are plain arithmetic.

#![forbid(unsafe_code)]

mod bus;
mod catalogue;
mod devices;
mod error;
mod scale;

pub use bus::{ResolvedBus, ResolvedSignal, ResolvedSlave, Sdo, SimActuator, SimLink, resolve};
pub use catalogue::{
    Catalogue, Direction, ParamDef, ParamType, Pdo, PdoEntry, RawType, SignalDef, SignalKind,
    SyncManager, TerminalType,
};
pub use devices::{DeviceSpec, ResolvedDevice, ResolvedDevices, resolve_devices};
pub use error::Error;
pub use scale::Scale;

/// The bus file for the VacuumCore bench, used when no `--config` is given.
pub const BENCH_CONFIG: &str = include_str!("../../../configs/bench.toml");
/// The device file for the VacuumCore bench.
pub const BENCH_DEVICES: &str = include_str!("../../../configs/bench-devices.toml");
