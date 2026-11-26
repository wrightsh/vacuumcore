use vc_api::Level;

/// How a session's person was established.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionKind {
    /// Nobody is logged in; the station is at Viewer.
    Nobody,
    /// Picked by hand, no password. Development and the simulator only.
    Dev,
}

/// Who is asking, and at what level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    user: String,
    level: Level,
    kind: SessionKind,
}

impl Session {
    /// Nobody logged in: Viewer, with no name.
    pub fn nobody() -> Self {
        Self {
            user: String::new(),
            level: Level::Viewer,
            kind: SessionKind::Nobody,
        }
    }

    /// A development session for `user` at `level`.
    pub fn dev(user: impl Into<String>, level: Level) -> Self {
        Self {
            user: user.into(),
            level,
            kind: SessionKind::Dev,
        }
    }

    /// A development session at `level` for the OS user running the
    /// program (`$USER`, or `dev`). Until login arrives (step 5.6).
    pub fn dev_for_os_user(level: Level) -> Self {
        let user = std::env::var("USER").unwrap_or_else(|_| "dev".to_owned());
        Self::dev(user, level)
    }

    /// The login name; empty for [`Session::nobody`].
    pub fn user(&self) -> &str {
        &self.user
    }

    pub fn level(&self) -> Level {
        self.level
    }

    pub fn kind(&self) -> SessionKind {
        self.kind
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::nobody()
    }
}
