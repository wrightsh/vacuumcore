//! Trials (Goal 23): a tool's behaviors under the simulator's faults, judged
//! against what the plant truly did.
//!
//! A pass shows the logic against the model. It is not proof of the hardware
//! and not a safety case. Nothing in control depends on this crate, and it
//! can reach no real bus.

#![forbid(unsafe_code)]

mod actual;
mod approval;
mod authored;
mod bench;
mod class;
mod document;
mod faults;
mod judge;
mod list;
mod number;
mod on_plant;
mod part;
mod replay;
mod results;
mod run;
mod timeline;

pub use actual::{Actual, Actuals, UnknownActual};
pub use approval::{Approved, Change, ChangedCell, Standing, digest};
pub use authored::{Plan, Planned, PlannedCase, PlannedFault, authored_text};
pub use bench::{Bench, Case, Rig, Start, TrialError};
pub use class::{
    AskedAt, AskedOf, Class, Denied, Differs, HazardHeld, Notice, Place, Seen, Stopped,
};
pub use document::{Names, cell_text, document, reference_text};
pub use faults::{FaultHere, LeftOut};
pub use judge::{Judge, Tried};
pub use list::list;
pub use on_plant::{OnPlant, PlantTest};
pub use part::Part;
pub use replay::Replay;
pub use results::{BehaviorResult, CaseResult, Cell, Results, Timeline};
pub use run::{End, Point, Reference, shared};

pub(crate) use number::three;
