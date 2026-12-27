//! Device state machines.
//!
//! A device is plain data and one `step` function. It is handed the bus
//! time, its input values, and at most one command, and it returns the output
//! level to write. It never reads a clock, touches the bus, or allocates
//! after construction, so every behaviour is testable by calling `step` with
//! whatever times and inputs the test likes.
//!
//! Faults and `on_fault` settings here are equipment protection and process
//! correctness. They are not safety functions.

#![forbid(unsafe_code)]

mod contactor;
mod cryo;
mod drive;
mod gauge;
mod geneva;
mod mfc;
mod pressure;
mod rf;
mod rf_match;
mod temperature;
mod throttle_valve;
mod time;
mod turbo;
mod two_position;
mod valve;

pub use contactor::{
    Contactor, ContactorCommand, ContactorConfig, ContactorFault, ContactorInputs,
    ContactorSensing, ContactorState, ContactorStatus, ContactorStep,
};
pub use cryo::{
    COLDEST_KELVIN, CryoCommand, CryoConfig, CryoFault, CryoInputs, CryoOnFault, CryoPump,
    CryoState, CryoStatus, CryoStep,
};
pub use drive::{
    Drive, DriveCommand, DriveConfig, DriveFault, DriveInputs, DriveState, DriveStatus, DriveStep,
};
pub use gauge::{Gauge, GaugeConfig, GaugeConversion, GaugeInputs, GaugeState, GaugeStatus};
pub use geneva::{
    Geneva, GenevaCommand, GenevaConfig, GenevaCount, GenevaFault, GenevaInputs, GenevaReverse,
    GenevaState, GenevaStatus, GenevaStep, MAX_POCKETS, PocketCodes,
};
pub use mfc::{
    Mfc, MfcCommand, MfcConfig, MfcFault, MfcInputs, MfcOnFault, MfcState, MfcStatus, MfcStep,
};
pub use pressure::PressureUnit;
pub use rf::{
    Regulation, RfCommand, RfConfig, RfFault, RfGenerator, RfInputs, RfMode, RfState, RfStatus,
    RfStep,
};
pub use rf_match::{
    RfMatch, RfMatchCommand, RfMatchConfig, RfMatchFault, RfMatchInputs, RfMatchPositioning,
    RfMatchState, RfMatchStatus, RfMatchStep,
};
pub use temperature::{
    TemperatureCommand, TemperatureConfig, TemperatureController, TemperatureFault,
    TemperatureInputs, TemperatureOnFault, TemperatureState, TemperatureStatus, TemperatureStep,
};
pub use throttle_valve::{
    ThrottleValve, ThrottleValveCommand, ThrottleValveConfig, ThrottleValveFault,
    ThrottleValveInputs, ThrottleValveState, ThrottleValveStatus, ThrottleValveStep,
};
pub use time::{BusDuration, BusTime};
pub use turbo::{
    Turbo, TurboCommand, TurboConfig, TurboFault, TurboInputs, TurboOnFault, TurboState,
    TurboStatus, TurboStep,
};
pub use two_position::{
    FaultCause, OnFault, StepResult, TwoPosition, TwoPositionCommand, TwoPositionConfig,
    TwoPositionInputs, TwoPositionState, TwoPositionStatus,
};
pub use valve::{
    Normally, Valve, ValveCommand, ValveConfig, ValveFault, ValveInputs, ValveState, ValveStatus,
    ValveStep,
};
