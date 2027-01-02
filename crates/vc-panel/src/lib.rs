//! The bench panel: one group per slave, generated from the bus description,
//! a Devices section, the serial ports, and a status bar. It is drawn by `vc-bench` as its
//! whole window and by `vc-operator` as its Maintenance tab.
//!
//! The panel reads the latest snapshot and sends commands, and nothing
//! else: it never touches the backend and never waits on the cyclic thread.

#![forbid(unsafe_code)]

mod devices;
mod login;
mod overrides;
mod panel;
mod ports;

pub use devices::{
    DeviceText, PressureDisplay, flow_text, reading_text, signal_text, text as device_text,
    value_text,
};
pub use login::{LoginDialog, LoginEvent};
pub use overrides::{LogoutAnswer, logout_dialog, overrides_line, release_dialog};
pub use panel::{DIALOG_WIDTH, Panel, bus_text, slave_text};
