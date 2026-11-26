use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

use vc_api::{CommandId, DeviceId, Level};

/// The operator application's tabs, as far as access goes (D55).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Run,
    Manual,
    Recipe,
    Alarms,
    Datalog,
    Maintenance,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 7] = [
        Tab::Run,
        Tab::Manual,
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

    /// The level needed to open the tab when `access.toml` says nothing.
    pub fn default_level(self) -> Level {
        match self {
            Tab::Run | Tab::Alarms | Tab::Datalog | Tab::Settings => Level::Viewer,
            Tab::Manual => Level::Operator,
            Tab::Recipe => Level::Engineer,
            Tab::Maintenance => Level::Maintenance,
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

/// An `access.toml` entry that sets a level below what would apply
/// without it, with the reason it gives (D56).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lowering {
    /// Line of the entry in the file.
    pub line: usize,
    /// The table it is in: `tabs`, `commands`, `system.<name>`, or
    /// `device."<name>"`.
    pub scope: String,
    /// The tab or command key, as written.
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

/// Which level each command and each tab needs, the Linux group of each
/// level, and the idle time before logout. The code defaults, with what
/// `access.toml` sets over them.
#[derive(Clone, Debug)]
pub struct Policy {
    pub(crate) groups: [String; 5],
    pub(crate) idle_logout: Duration,
    pub(crate) tabs: [Level; 7],
    /// Levels that differ from the command's default, by device (`None`
    /// for a signal command).
    pub(crate) commands: HashMap<(Option<DeviceId>, CommandId), Level>,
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

    /// The code defaults: each command's and each tab's default level,
    /// groups `vc-viewer` to `vc-admin`, logout after 15 idle minutes.
    pub fn defaults() -> Self {
        Self {
            groups: Level::ALL.map(|l| format!("vc-{}", l.name())),
            idle_logout: Duration::from_secs(Self::DEFAULT_IDLE_LOGOUT_MIN * 60),
            tabs: Tab::ALL.map(Tab::default_level),
            commands: HashMap::new(),
            lowerings: Vec::new(),
        }
    }

    /// The level needed to send `id` to `device` (`None` for a signal or
    /// the tool). All off is always Viewer.
    pub fn required(&self, id: CommandId, device: Option<DeviceId>) -> Level {
        if id == CommandId::ALL_OFF {
            return Level::Viewer;
        }
        if let Some(level) = self.commands.get(&(device, id)) {
            return *level;
        }
        vc_api::spec(id.as_str()).map_or(Level::Admin, |s| s.default_level)
    }

    /// The level needed to open `tab`.
    pub fn tab_level(&self, tab: Tab) -> Level {
        self.tabs[tab.index()]
    }

    /// The Linux group that grants `level`.
    pub fn group(&self, level: Level) -> &str {
        let n = Level::ALL.iter().position(|l| *l == level).unwrap_or(0);
        &self.groups[n]
    }

    /// The level a user in `groups` has: the highest level whose group is
    /// among them, or `None` for someone who is not a VacuumCore user.
    pub fn level_of<'a>(&self, groups: impl IntoIterator<Item = &'a str>) -> Option<Level> {
        let groups: Vec<&str> = groups.into_iter().collect();
        Level::ALL
            .into_iter()
            .rev()
            .find(|l| groups.contains(&self.group(*l)))
    }

    pub fn idle_logout(&self) -> Duration {
        self.idle_logout
    }

    /// Every entry of the access file that lowers a level, in file order.
    pub fn lowerings(&self) -> &[Lowering] {
        &self.lowerings
    }
}
