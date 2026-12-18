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
mod load;
mod signals;
mod users;

pub use access::{TARGET_ACCESS_FILE, load_policy};
pub use args::{Backend, COMMON_USAGE, CommonArgs};
pub use backend::open_backend;
pub use behaviors::{
    TARGET_BEHAVIORS_DIR, TARGET_RECIPES_DIR, behaviors_dir, layout, layout_path, library,
    load_behaviors, load_behaviors_from, recipes, recipes_dir, run_screen, run_screen_path,
    seed_recipes, settings, settings_path,
};
pub use load::{BuiltInTool, Tool, load_catalogue, load_tool};
pub use signals::{SignalExit, exit_on_signal};
pub use users::{
    TARGET_LOG_DIR, TARGET_RUNS_DIR, TARGET_USERS_FILE, config_dir, data_dir, log_dir, runs_dir,
    set_password_command, start_log, start_recorder, users,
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
