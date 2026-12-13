use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

use vc_api::behavior::Owner;
use vc_api::{CommandId, DeviceId, Level};

/// The operator application's tabs, for the record of where a request
/// came from. Every tab is open to everyone; only actions need a level
/// (D61).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Run,
    Manual,
    Behaviors,
    Recipe,
    Alarms,
    Datalog,
    Maintenance,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 8] = [
        Tab::Run,
        Tab::Manual,
        Tab::Behaviors,
        Tab::Recipe,
        Tab::Alarms,
        Tab::Datalog,
        Tab::Maintenance,
        Tab::Settings,
    ];

    /// The name used in `access.toml` and in the command log.
    pub fn name(self) -> &'static str {
        match self {
            Tab::Run => "run",
            Tab::Manual => "manual",
            Tab::Behaviors => "behaviors",
            Tab::Recipe => "recipe",
            Tab::Alarms => "alarms",
            Tab::Datalog => "datalog",
            Tab::Maintenance => "maintenance",
            Tab::Settings => "settings",
        }
    }

    /// The tab called `name` (see [`Tab::name`]).
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }
}

/// An `access.toml` entry that sets a level below what would apply
/// without it, with the reason it gives (D56).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lowering {
    /// Line of the entry in the file.
    pub line: usize,
    /// The table it is in: `commands`, `system.<name>`,
    /// `device."<name>"`, or `behavior."<owner>.<name>"`.
    pub scope: String,
    /// The command key, as written.
    pub key: String,
    /// The level it sets.
    pub level: Level,
    /// The highest level it replaces.
    pub from: Level,
    pub reason: String,
}

impl fmt::Display for Lowering {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, [{}] \"{}\": {} lowered to {}: {}",
            self.line,
            self.scope,
            self.key,
            self.from.name(),
            self.level.name(),
            self.reason
        )
    }
}

/// Where a command is sent, for the level it needs there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    /// A signal, or the tool as a whole.
    None,
    Device(DeviceId),
    /// A system's mode, or stopping whatever an owner runs.
    Owner(Owner),
    /// One behavior of an owner, by name: start, save, delete.
    Behavior(Owner, &'a str),
}

/// Which level each command needs, and the idle time before logout. The
/// code defaults, with what `access.toml` sets over them.
#[derive(Clone, Debug)]
pub struct Policy {
    pub(crate) idle_logout: Duration,
    /// Below this free space in the runs directory the status bar warns
    /// (D135): `[process_data] warn_free_gb`, 5 GB by default.
    pub(crate) runs_warn_free_bytes: u64,
    /// Levels that differ from the command's default, by device (`None`
    /// for a signal command).
    pub(crate) commands: HashMap<(Option<DeviceId>, CommandId), Level>,
    /// Levels that differ from the default for an owner: a system's mode
    /// commands, and the behavior commands of every behavior of the owner
    /// that has no entry of its own (one made later included).
    pub(crate) owners: HashMap<(Owner, CommandId), Level>,
    /// Levels for one behavior, by name, from `[behavior."<owner>.<name>"]`
    /// or wherever they differ from the owner's.
    pub(crate) behaviors: Vec<(Owner, String, CommandId, Level)>,
    pub(crate) lowerings: Vec<Lowering>,
}

impl Default for Policy {
    fn default() -> Self {
        Self::defaults()
    }
}

impl Policy {
    /// Idle time before the station logs out by itself, by default.
    pub const DEFAULT_IDLE_LOGOUT_MIN: u64 = 15;

    /// The code defaults: each command's default level, logout after 15
    /// idle minutes.
    pub fn defaults() -> Self {
        Self {
            idle_logout: Duration::from_secs(Self::DEFAULT_IDLE_LOGOUT_MIN * 60),
            runs_warn_free_bytes: crate::recorder::DEFAULT_MIN_FREE_BYTES,
            commands: HashMap::new(),
            owners: HashMap::new(),
            behaviors: Vec::new(),
            lowerings: Vec::new(),
        }
    }

    /// The level needed to send `id` to `device` (`None` for a signal or
    /// the tool). All off is always Viewer.
    pub fn required(&self, id: CommandId, device: Option<DeviceId>) -> Level {
        self.required_at(id, device.map_or(Place::None, Place::Device))
    }

    /// The level needed to send `id` at `place`. All off is always Viewer.
    pub fn required_at(&self, id: CommandId, place: Place<'_>) -> Level {
        if id == CommandId::ALL_OFF {
            return Level::Viewer;
        }
        let set = match place {
            Place::None => self.commands.get(&(None, id)).copied(),
            Place::Device(device) => self.commands.get(&(Some(device), id)).copied(),
            Place::Owner(owner) => self.owners.get(&(owner, id)).copied(),
            Place::Behavior(owner, name) => self
                .behaviors
                .iter()
                .find(|(o, n, i, _)| *o == owner && n == name && *i == id)
                .map(|(_, _, _, level)| *level)
                .or_else(|| self.owners.get(&(owner, id)).copied()),
        };
        set.unwrap_or_else(|| vc_api::spec(id.as_str()).map_or(Level::Admin, |s| s.default_level))
    }

    pub fn idle_logout(&self) -> Duration {
        self.idle_logout
    }

    /// Below this many free bytes in the runs directory the status bar
    /// warns. 0: never.
    pub fn runs_warn_free_bytes(&self) -> u64 {
        self.runs_warn_free_bytes
    }

    /// Every entry of the access file that lowers a level, in file order.
    pub fn lowerings(&self) -> &[Lowering] {
        &self.lowerings
    }
}
