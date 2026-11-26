use vc_api::Level;

/// Who is asking, and at what level. There is one account per level, named
/// after it (D60), so a logged-in session's user is its level's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    user: String,
    level: Level,
}

impl Session {
    /// Nobody logged in: Viewer, with no name.
    pub fn nobody() -> Self {
        Self {
            user: String::new(),
            level: Level::Viewer,
        }
    }

    /// Logged in as the account of `level`.
    pub fn login(level: Level) -> Self {
        Self {
            user: level.name().to_owned(),
            level,
        }
    }

    /// The login name; empty for [`Session::nobody`].
    pub fn user(&self) -> &str {
        &self.user
    }

    pub fn level(&self) -> Level {
        self.level
    }

    /// Somebody is logged in.
    pub fn is_logged_in(&self) -> bool {
        !self.user.is_empty()
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::nobody()
    }
}
