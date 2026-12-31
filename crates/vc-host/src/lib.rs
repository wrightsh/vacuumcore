//! What every VacuumCore application does before it draws anything: read
//! its arguments, load the catalogue, the bus file and the device file,
//! open a backend, and arrange for the outputs to go off when the process
//! is told to stop. Both `vc-bench` and `vc-operator` host the cyclic task
//! in-process (D28) and start the same way.

#![forbid(unsafe_code)]

mod access;
mod args;
mod backend;
mod behaviors;
mod files;
mod load;
mod locations;
mod signals;
mod sim_list;
mod station_file;
mod tool;
mod trials;
mod users;

pub use access::{TARGET_ACCESS_FILE, load_policy};
pub use args::{Backend, COMMON_USAGE, CommonArgs};
pub use backend::{Opened, open_backend};
pub use behaviors::{
    TARGET_BEHAVIORS_DIR, TARGET_RECIPES_DIR, layout, library, load_behaviors, load_behaviors_from,
    recipes, run_screen, seed_recipes, seed_tool_recipes, settings,
};
pub use files::{
    Header, Kind, Row, Where, source_name, state, states, table, tool_behaviors, where_command,
    writable,
};
pub use load::{Tool, load_catalogue, load_tool};
pub use locations::{Homes, Location, Locations, Place, Source, Start};
pub use signals::{SignalExit, exit_on_signal, print_timing};
pub use sim_list::{SignalName, device_of, signal_names, sim_list, sim_list_command};
pub use station_file::{STATION_FILE, StationFile};
pub use tool::{
    ChosenTool, DEFAULT_TOOL, TARGET_TOOL_DIR, ToolFile, ToolFolder, ToolPlace, choose_tool,
};
pub use trials::{REPLAY_FLAGS, ReplayHome, TrialTool, load_trials, replay, replay_asked};
pub use users::{
    TARGET_LOG_DIR, TARGET_RUNS_DIR, TARGET_USERS_FILE, config_dir, data_dir, set_password_command,
    start_log, start_recorder, users,
};

use vc_config::ResolvedBus;
use vc_rt::{RtConfig, RunnerConfig};

/// The runner configuration for `bus`, with the real-time settings the
/// arguments ask for.
pub fn runner_config(args: &CommonArgs, bus: &ResolvedBus) -> RunnerConfig {
    let mut config = RunnerConfig::for_bus(bus);
    if args.rt {
        config.rt = RtConfig {
            priority: Some(args.rt_priority),
            ..RtConfig::target(args.rt_cpu)
        };
    }
    config
}
