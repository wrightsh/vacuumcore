//! Device documents (Goal 16, D166): what a device kind does, printed
//! from the tables the applications read, and recorded from its state
//! machine by running named scenarios; and what a person writes of it,
//! checked.
//!
//! Everything here is a function of data. Nothing reads a clock, a bus,
//! or a file, so the same code gives the same bytes.

#![forbid(unsafe_code)]

mod authored;
mod facts;
mod markdown;
mod run;
mod scenario;
mod template;
mod tool;

pub use authored::{
    About, Assumption, Authored, Entry, Goal, References, approve, authored_path, parse_authored,
    source_problem,
};
pub use facts::{CommandFacts, Facts, RefusalTable, StateFacts, TripFacts, ValuePlaceFacts};
pub use run::{Edge, Reaction, Row, Runs, Timeline, Transition, run};
pub use scenario::{CYCLE_MS, Scenario, parse_scenarios, scenarios_path};
pub use template::{changed_sections, document};
pub use tool::{Tool, index, sheet_path, tool_sheet};
