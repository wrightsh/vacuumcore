//! Where the password file is, and setting a password from the terminal
//! (D60).

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use vc_api::Level;
use vc_gateway::{MIN_PASSWORD_CHARS, Users};

use crate::{Backend, CommonArgs};

/// Where the password file lives on the target.
pub const TARGET_USERS_FILE: &str = "/var/lib/vacuumcore/users.toml";

/// The per-user configuration directory for VacuumCore.
pub fn config_dir() -> Option<PathBuf> {
    let base = if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("vacuumcore"))
}

/// The password file: `--users`, or on the real bus
/// [`TARGET_USERS_FILE`], or `users.toml` in the per-user configuration
/// directory.
pub fn users(args: &CommonArgs) -> Result<Users> {
    let path = match (&args.users, args.backend) {
        (Some(path), _) => path.clone(),
        (None, Backend::Igh) => TARGET_USERS_FILE.into(),
        (None, Backend::Sim) => config_dir()
            .context("no home directory for the password file; name one with --users")?
            .join("users.toml"),
    };
    Ok(Users::new(path))
}

/// `--set-password <level>`: ask for a password twice on the terminal,
/// without showing it, and store it. Returns whether the option was given,
/// in which case the caller exits.
pub fn set_password_command(args: &CommonArgs) -> Result<bool> {
    let Some(name) = &args.set_password else {
        return Ok(false);
    };
    let names: Vec<_> = Level::ALL.iter().skip(1).map(|l| l.name()).collect();
    let level = Level::from_name(name)
        .filter(|l| *l != Level::Viewer)
        .with_context(|| {
            format!(
                "--set-password: `{name}` is not a level with a password; one of {}",
                names.join(", ")
            )
        })?;
    let users = users(args)?;
    println!("Password file: {}", users.path().display());
    let first = rpassword::prompt_password(format!("New password for {}: ", level.name()))
        .context("reading the password from the terminal")?;
    if first.chars().count() < MIN_PASSWORD_CHARS {
        bail!("a password needs at least {MIN_PASSWORD_CHARS} characters; nothing was changed");
    }
    let second =
        rpassword::prompt_password("Again: ").context("reading the password from the terminal")?;
    if first != second {
        bail!("the two did not match; nothing was changed");
    }
    users.set_password(level, &first)?;
    println!("Password set for {}.", level.name());
    Ok(true)
}
