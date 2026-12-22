//! Device documents (Goal 16, D166): what a device kind does, printed
//! from the tables the applications read.
//!
//! Everything here is a function of data. Nothing reads a clock, a bus,
//! or a file, so the same code gives the same bytes.

#![forbid(unsafe_code)]

mod facts;
mod markdown;
mod template;

pub use facts::{CommandFacts, Facts, RefusalTable, StateFacts, TripFacts, ValuePlaceFacts};
pub use template::fact_sections;
