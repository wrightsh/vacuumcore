//! The access levels to start with (D56).

use std::path::{Path, PathBuf};

use anyhow::Result;
use vc_api::IoDescription;
use vc_gateway::Policy;

use crate::{Backend, CommonArgs};

/// Where the access file lives on the target.
pub const TARGET_ACCESS_FILE: &str = "/etc/vacuumcore/access.toml";

/// The policy for the tool in `description`: from `--access`, or on the
/// real bus from [`TARGET_ACCESS_FILE`] if it exists, or the built-in
/// levels. Any problem in the file stops startup. On the real bus the file
/// must be owned by root and not writable by group or others; on the
/// simulator that is a warning. Every lowering is printed.
pub fn load_policy(args: &CommonArgs, description: &IoDescription) -> Result<Policy> {
    let path: Option<PathBuf> = match &args.access {
        Some(path) => Some(path.clone()),
        None if args.backend == Backend::Igh && Path::new(TARGET_ACCESS_FILE).exists() => {
            Some(TARGET_ACCESS_FILE.into())
        }
        None => None,
    };
    let Some(path) = path else {
        if args.backend == Backend::Igh {
            eprintln!("access: no {TARGET_ACCESS_FILE}; using the built-in levels");
        }
        return Ok(Policy::defaults());
    };
    match Policy::check_ownership(&path) {
        Ok(()) => {}
        Err(e) if args.backend == Backend::Igh => return Err(e.into()),
        Err(e) => eprintln!("warning: {e} (allowed on the simulator)"),
    }
    let policy = Policy::load(&path, description)?;
    eprintln!("access: {}", path.display());
    for lowering in policy.lowerings() {
        eprintln!("access: lowered from the defaults: {lowering}");
    }
    Ok(policy)
}
