//! The command gateway (D53): the only way a client reaches the cyclic
//! task.
//!
//! A client hands the gateway a [`Command`](vc_api::Command) with the
//! [`Session`] asking for it and the [`Tab`] it came from. The gateway
//! resolves it through the command registry, checks the level and the
//! device's state, records it with a sequence number, and only
//! then puts it on the queue. The cyclic task's [`Outcome`](vc_api::Outcome)
//! completes the record. Users and levels never reach the cyclic task.
//!
//! It also keeps the process data (Goal 12, D135 to D137): the ring drain
//! hands the task's rows to the recorder, a thread that writes a file per
//! run ([`run_file`]) and calculates its [`results`] when it ends (Goal 13),
//! and [`runs`] lists and reads them back.
//!
//! No egui here, so the service of the service split, a future goal
//! (D130), can use it as it is.

#![forbid(unsafe_code)]

mod access;
mod gateway;
mod layout;
mod library;
pub mod log;
mod policy;
mod process;
mod recipes;
mod recorder;
pub mod results;
mod ring_drain;
pub mod run_file;
mod run_screen;
pub mod runs;
mod seat;
mod session;
mod settings;
mod users;

pub use access::{AccessError, ownership_problem};
pub use gateway::{
    AskedRun, Denial, Edit, EditError, Gateway, MAX_RECORDS, NO_OUTCOME_CYCLES, NOT_HELD,
    NOT_INTERRUPTIBLE, NOT_ON_RUN_SCREEN, NOT_RUNNING, OverrideBy, OverrideOn, RECIPE_BY_NAME,
    RecipeEdit, RecipeRun, Record, RecordResult,
};
pub use layout::LayoutFile;
pub use library::{DraftProblem, Library};
pub use log::{CommandLog, SessionEvent};
pub use policy::{Lowering, Place, Policy, Tab};
pub use recipes::{RecipeFile, RecipeLibrary, check_recipe_name, file_hash};
pub use recorder::{DEFAULT_MIN_FREE_BYTES, Recorder, RecorderLimits, free_bytes};
pub use ring_drain::{DRAIN_PERIOD, MAX_WAITING_EVENTS, MAX_WAITING_OUTCOMES, RingDrain};
pub use run_screen::RunScreenFile;
pub use seat::{AWAY, Closed, Closer, Seat};
pub use session::Session;
pub use settings::{SettingChange, SettingsFile};
pub use users::{Authenticator, IdleLogout, LoginError, MIN_PASSWORD_CHARS, PasswordError, Users};
