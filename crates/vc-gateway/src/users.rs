//! The password file (D60): one account per level, named after the level,
//! with an Argon2id hash of its password and its idle-logout setting.
//!
//! Viewer is the logged-out state and has no account. A level with no
//! entry cannot log in. The file is VacuumCore's own, written by the
//! station account: it keeps people at the screen to their level, and is
//! no defence against someone with a shell on the machine.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use vc_api::Level;

use crate::Session;

/// The shortest password accepted.
pub const MIN_PASSWORD_CHARS: usize = 8;

/// Why a login did not succeed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LoginError {
    /// No such account, no password set for it, or the wrong password.
    /// Deliberately one answer for all three.
    #[error("wrong name or password")]
    Refused,
    /// The password file could not be read.
    #[error("the password file could not be used: {0}")]
    Unavailable(String),
}

/// Why a password was not set.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PasswordError {
    #[error("Viewer is the logged-out state and has no account")]
    Viewer,
    #[error("an idle time is from 1 to 1440 minutes")]
    IdleTime,
    #[error("a password needs at least {MIN_PASSWORD_CHARS} characters")]
    TooShort,
    #[error("the password file could not be written: {0}")]
    File(String),
}

/// Checks a name and a password. Blocks for as long as the check takes
/// (the hash is slow on purpose, and a wrong password waits besides), so
/// a client calls it off its UI thread.
pub trait Authenticator: Send + Sync {
    fn check(&self, user: &str, password: &str) -> Result<Session, LoginError>;
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    /// Level name to its account.
    #[serde(flatten)]
    accounts: BTreeMap<String, Account>,
}

#[derive(Default, Serialize, Deserialize)]
struct Account {
    /// A PHC string: `$argon2id$v=19$m=…,t=…,p=…$salt$hash`. Without
    /// one the level cannot log in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    password: Option<String>,
    /// Idle minutes before this level is logged out; 0 is never. Without
    /// one, the default of `access.toml` applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    idle_logout_min: Option<u32>,
}

/// What an idle station does with a level's session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleLogout {
    /// The session stays until someone logs out.
    Never,
    /// Logged out after this many minutes without input.
    Minutes(u32),
}

impl IdleLogout {
    /// The longest idle time accepted, a day.
    pub const MAX_MINUTES: u32 = 24 * 60;

    /// The idle time, or `None` for never.
    pub fn duration(self) -> Option<Duration> {
        match self {
            IdleLogout::Never => None,
            IdleLogout::Minutes(m) => Some(Duration::from_secs(u64::from(m) * 60)),
        }
    }
}

/// The password file at one path. Each call reads the file afresh, so a
/// password set by `--set-password` or by another program is seen at the
/// next login.
#[derive(Clone, Debug)]
pub struct Users {
    path: PathBuf,
    /// How long a wrong password waits before it is refused.
    fail_delay: Duration,
    params: Params,
}

impl Users {
    /// The password file at `path`. It need not exist yet.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            fail_delay: Duration::from_secs(1),
            params: Params::default(),
        }
    }

    /// For tests: no wait on a wrong password, and the cheapest hash.
    pub fn for_tests(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            fail_delay: Duration::ZERO,
            params: Params::new(Params::MIN_M_COST, 1, 1, None).unwrap_or_default(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read(&self) -> Result<File, String> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => toml::from_str(&text).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(File::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// The levels that have a password, lowest first.
    pub fn levels_with_password(&self) -> Result<Vec<Level>, LoginError> {
        let file = self.read().map_err(LoginError::Unavailable)?;
        Ok(Level::ALL
            .into_iter()
            .filter(|l| {
                file.accounts
                    .get(l.name())
                    .is_some_and(|a| a.password.is_some())
            })
            .collect())
    }

    /// What `level` has set for its idle logout, or `None` if nothing, in
    /// which case the default of `access.toml` applies.
    pub fn idle_logout(&self, level: Level) -> Result<Option<IdleLogout>, LoginError> {
        let file = self.read().map_err(LoginError::Unavailable)?;
        Ok(file
            .accounts
            .get(level.name())
            .and_then(|a| a.idle_logout_min)
            .map(|m| match m {
                0 => IdleLogout::Never,
                m => IdleLogout::Minutes(m.min(IdleLogout::MAX_MINUTES)),
            }))
    }

    /// Set what an idle station does with `level`'s session. The level's
    /// password is left as it is.
    pub fn set_idle_logout(&self, level: Level, idle: IdleLogout) -> Result<(), PasswordError> {
        if level == Level::Viewer {
            return Err(PasswordError::Viewer);
        }
        let minutes = match idle {
            IdleLogout::Never => 0,
            IdleLogout::Minutes(m) if (1..=IdleLogout::MAX_MINUTES).contains(&m) => m,
            IdleLogout::Minutes(_) => return Err(PasswordError::IdleTime),
        };
        let mut file = self.read().map_err(PasswordError::File)?;
        file.accounts
            .entry(level.name().to_owned())
            .or_default()
            .idle_logout_min = Some(minutes);
        self.save(&file)
    }

    fn save(&self, file: &File) -> Result<(), PasswordError> {
        let file_err = |e: String| PasswordError::File(e);
        let text = format!(
            "# VacuumCore accounts, one per level: a password hash, and the idle\n\
             # minutes before logout (0 is never). Written by VacuumCore: set a\n\
             # password with `--set-password <level>` or in Settings as admin.\n\
             # Delete a level's `password` line to stop it logging in.\n\n{}",
            toml::to_string(file).map_err(|e| file_err(e.to_string()))?
        );
        self.write(&text).map_err(|e| file_err(e.to_string()))
    }

    /// Set the password of `level`'s account, creating the file and its
    /// directory if needed. The file is replaced whole, readable only by
    /// its owner.
    pub fn set_password(&self, level: Level, password: &str) -> Result<(), PasswordError> {
        if level == Level::Viewer {
            return Err(PasswordError::Viewer);
        }
        if password.chars().count() < MIN_PASSWORD_CHARS {
            return Err(PasswordError::TooShort);
        }
        let file_err = |e: String| PasswordError::File(e);
        let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, self.params.clone());
        let salt = SaltString::generate(&mut OsRng);
        let hash = argon
            .hash_password(password.as_bytes(), &salt)
            .map_err(|e| file_err(e.to_string()))?
            .to_string();
        let mut file = self.read().map_err(file_err)?;
        file.accounts
            .entry(level.name().to_owned())
            .or_default()
            .password = Some(hash);
        self.save(&file)
    }

    fn write(&self, text: &str) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("toml.tmp");
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        {
            use std::io::Write;
            let mut f = options.open(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, &self.path)
    }
}

impl Authenticator for Users {
    fn check(&self, user: &str, password: &str) -> Result<Session, LoginError> {
        let file = self.read().map_err(LoginError::Unavailable)?;
        let level = Level::from_name(user.trim()).filter(|l| *l != Level::Viewer);
        let verified = level
            .and_then(|l| file.accounts.get(l.name()))
            .and_then(|account| account.password.as_deref())
            .and_then(|hash| PasswordHash::new(hash).ok())
            .is_some_and(|hash| {
                Argon2::default()
                    .verify_password(password.as_bytes(), &hash)
                    .is_ok()
            });
        match (verified, level) {
            (true, Some(level)) => Ok(Session::login(level)),
            _ => {
                std::thread::sleep(self.fail_delay);
                Err(LoginError::Refused)
            }
        }
    }
}
