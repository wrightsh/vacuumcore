//! The command registry: a stable id, a label, and a default access level
//! for every command (D52).
//!
//! The tray, the panel, the command log, and later `vc-cli` and the MCP
//! server take their names from here. Ids name the kind and the verb
//! (`valve.open`), not the device; the device is the command's target.
//! The registry is static data: nothing in it allocates, and the cyclic
//! task never uses it.

use std::fmt;

use vc_device::RfMode;

use crate::behavior::{BehaviorAction, Mode, Owner};
use crate::{
    Command, DeviceCommand, DeviceKind, InterlockAction, IoDescription, OutputMode, SignalKind,
};

/// Who may do what. Ordered: each level can do everything the levels
/// below it can.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Nobody logged in: look, and All off.
    Viewer,
    /// Runs the tool from the Run tab.
    Operator,
    /// Adds what recipe editing needs.
    Process,
    /// Every device control on the Manual tab, and resetting faults.
    Service,
    /// Direct control of the I/O.
    Engineer,
    /// Anything that changes the tool's definition, and the passwords.
    Admin,
}

impl Level {
    /// Every level, lowest first.
    pub const ALL: [Level; 6] = [
        Level::Viewer,
        Level::Operator,
        Level::Process,
        Level::Service,
        Level::Engineer,
        Level::Admin,
    ];

    /// The name used in `access.toml` and in the command log.
    pub fn name(self) -> &'static str {
        match self {
            Level::Viewer => "viewer",
            Level::Operator => "operator",
            Level::Process => "process",
            Level::Service => "service",
            Level::Engineer => "engineer",
            Level::Admin => "admin",
        }
    }

    /// The name shown on screen, as in "Needs Engineer".
    pub fn label(self) -> &'static str {
        match self {
            Level::Viewer => "Viewer",
            Level::Operator => "Operator",
            Level::Process => "Process",
            Level::Service => "Service",
            Level::Engineer => "Engineer",
            Level::Admin => "Admin",
        }
    }

    /// The level called `name` (see [`Level::name`]).
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.name() == name)
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// A command's stable name, such as `valve.open`. Every id other than
/// [`CommandId::ALL_OFF`] is `<kind>.<verb>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommandId(&'static str);

impl CommandId {
    /// Every output to its safe value. Allowed at every level; it cannot
    /// be named in `access.toml` (D55).
    pub const ALL_OFF: CommandId = CommandId("all_off");

    pub fn as_str(self) -> &'static str {
        self.0
    }

    /// The part before the dot: `valve` for `valve.open`, `None` for
    /// `all_off`.
    pub fn kind(self) -> Option<&'static str> {
        self.0.split_once('.').map(|(kind, _)| kind)
    }

    /// The part after the dot: `open` for `valve.open`, `None` for
    /// `all_off`.
    pub fn verb(self) -> Option<&'static str> {
        self.0.split_once('.').map(|(_, verb)| verb)
    }
}

impl fmt::Display for CommandId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// What a command acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The whole tool.
    Tool,
    /// One output signal of this kind.
    Signal(SignalKind),
    /// One device of this kind.
    Device(DeviceKind),
    /// One device with an interlock that can be overridden, of any kind
    /// (Goal 6).
    Interlock,
    /// One declared system that can run behaviors (Goal 7).
    System,
    /// One behavior of the tool or of a system; for an abort, a retry, or
    /// a halt, its owner (Goals 7 and 11).
    Behavior,
    /// One recipe file (Goal 9).
    Recipe,
}

/// The parameter a command takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Param {
    /// A number in the target's unit.
    Number,
}

/// Everything the registry knows about one command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    pub id: CommandId,
    /// Button text.
    pub label: &'static str,
    pub target: Target,
    pub param: Option<Param>,
    /// The level needed when `access.toml` says nothing about it.
    pub default_level: Level,
}

impl CommandSpec {
    /// The kind name used in ids for devices of `kind`, or `None` for a
    /// kind with no commands.
    pub fn kind_name(kind: DeviceKind) -> Option<&'static str> {
        match kind {
            DeviceKind::TwoPosition => Some("two_position"),
            DeviceKind::Valve => Some("valve"),
            DeviceKind::Gauge => None,
            DeviceKind::Mfc => Some("mfc"),
            DeviceKind::TurboPump => Some("turbo"),
            DeviceKind::RfGenerator => Some("rf"),
            DeviceKind::ThrottleValve => Some("apc"),
            DeviceKind::TemperatureController => Some("temp"),
            DeviceKind::Contactor => Some("contactor"),
            DeviceKind::RfMatch => Some("match"),
            DeviceKind::CryoPump => Some("cryo"),
            DeviceKind::GenevaIndexer => Some("geneva"),
            DeviceKind::RotationDrive => Some("drive"),
        }
    }
}

const fn entry(
    id: &'static str,
    label: &'static str,
    target: Target,
    param: Option<Param>,
    default_level: Level,
) -> CommandSpec {
    CommandSpec {
        id: CommandId(id),
        label,
        target,
        param,
        default_level,
    }
}

use DeviceKind as K;
use Level as L;
use Target::{Device as D, Signal as S};

const NUM: Option<Param> = Some(Param::Number);

static SPECS: &[CommandSpec] = &[
    entry("all_off", "All off", Target::Tool, None, L::Viewer),
    entry(
        "io.set_digital",
        "Set output",
        S(SignalKind::Digital),
        None,
        L::Engineer,
    ),
    entry(
        "io.toggle",
        "Toggle",
        S(SignalKind::Digital),
        None,
        L::Engineer,
    ),
    entry(
        "io.set_analog",
        "Set value",
        S(SignalKind::Analog),
        NUM,
        L::Engineer,
    ),
    entry(
        "two_position.actuate",
        "Actuate",
        D(K::TwoPosition),
        None,
        L::Service,
    ),
    entry(
        "two_position.return",
        "Return",
        D(K::TwoPosition),
        None,
        L::Service,
    ),
    entry(
        "two_position.reset",
        "Reset",
        D(K::TwoPosition),
        None,
        L::Service,
    ),
    entry("valve.open", "Open", D(K::Valve), None, L::Service),
    entry("valve.close", "Close", D(K::Valve), None, L::Service),
    entry("valve.reset", "Reset", D(K::Valve), None, L::Service),
    entry("apc.open", "Open", D(K::ThrottleValve), None, L::Service),
    entry("apc.close", "Close", D(K::ThrottleValve), None, L::Service),
    entry(
        "apc.set_pressure",
        "Set pressure",
        D(K::ThrottleValve),
        NUM,
        L::Service,
    ),
    entry("apc.reset", "Reset", D(K::ThrottleValve), None, L::Service),
    entry("contactor.on", "On", D(K::Contactor), None, L::Service),
    entry("contactor.off", "Off", D(K::Contactor), None, L::Service),
    entry(
        "contactor.reset",
        "Reset",
        D(K::Contactor),
        None,
        L::Service,
    ),
    entry(
        "temp.set",
        "Set temperature",
        D(K::TemperatureController),
        NUM,
        L::Service,
    ),
    entry(
        "temp.off",
        "Off",
        D(K::TemperatureController),
        None,
        L::Service,
    ),
    entry(
        "temp.reset",
        "Reset",
        D(K::TemperatureController),
        None,
        L::Service,
    ),
    entry("mfc.set_flow", "Set flow", D(K::Mfc), NUM, L::Service),
    entry("mfc.reset", "Reset", D(K::Mfc), None, L::Service),
    entry("turbo.start", "Start", D(K::TurboPump), None, L::Service),
    entry("turbo.stop", "Stop", D(K::TurboPump), None, L::Service),
    entry("turbo.reset", "Reset", D(K::TurboPump), None, L::Service),
    entry("cryo.start", "Start", D(K::CryoPump), None, L::Service),
    entry("cryo.stop", "Stop", D(K::CryoPump), None, L::Service),
    entry("cryo.reset", "Reset", D(K::CryoPump), None, L::Service),
    entry("drive.start", "Start", D(K::RotationDrive), NUM, L::Service),
    entry("drive.stop", "Stop", D(K::RotationDrive), None, L::Service),
    entry("drive.park", "Park", D(K::RotationDrive), None, L::Service),
    entry(
        "drive.reset",
        "Reset",
        D(K::RotationDrive),
        None,
        L::Service,
    ),
    entry("geneva.go", "Go", D(K::GenevaIndexer), NUM, L::Service),
    entry("geneva.stop", "Stop", D(K::GenevaIndexer), None, L::Service),
    entry(
        "geneva.reset",
        "Reset",
        D(K::GenevaIndexer),
        None,
        L::Service,
    ),
    entry(
        "rf.set_power",
        "Set power",
        D(K::RfGenerator),
        NUM,
        L::Service,
    ),
    entry("rf.on", "RF on", D(K::RfGenerator), None, L::Service),
    entry("rf.off", "RF off", D(K::RfGenerator), None, L::Service),
    entry(
        "rf.regulate_forward",
        "Regulate forward",
        D(K::RfGenerator),
        None,
        L::Service,
    ),
    entry(
        "rf.regulate_load",
        "Regulate load",
        D(K::RfGenerator),
        None,
        L::Service,
    ),
    entry("rf.reset", "Reset", D(K::RfGenerator), None, L::Service),
    entry("match.auto", "Auto", D(K::RfMatch), None, L::Service),
    entry("match.hold", "Hold", D(K::RfMatch), None, L::Service),
    entry("match.set_load", "Set load", D(K::RfMatch), NUM, L::Service),
    entry("match.set_tune", "Set tune", D(K::RfMatch), NUM, L::Service),
    entry("match.reset", "Reset", D(K::RfMatch), None, L::Service),
    entry(
        "interlock.override",
        "Override",
        Target::Interlock,
        None,
        L::Service,
    ),
    entry(
        "interlock.release",
        "Release",
        Target::Interlock,
        None,
        L::Service,
    ),
    entry(
        "system.set_manual",
        "Manual",
        Target::System,
        None,
        L::Service,
    ),
    entry(
        "system.set_behavior",
        "Behavior",
        Target::System,
        None,
        L::Service,
    ),
    entry(
        "behavior.start",
        "Start",
        Target::Behavior,
        None,
        L::Service,
    ),
    // Goal 11 (D123): Abort runs `on_abort`, Retry answers a hold, and
    // Halt is the Stop of Goal 7.
    entry(
        "behavior.abort",
        "Abort",
        Target::Behavior,
        None,
        L::Service,
    ),
    entry(
        "behavior.retry",
        "Retry",
        Target::Behavior,
        None,
        L::Service,
    ),
    entry("behavior.halt", "Halt", Target::Behavior, None, L::Service),
    // A behavior is part of the tool's definition (D77).
    entry("behavior.save", "Save", Target::Behavior, None, L::Admin),
    entry(
        "behavior.delete",
        "Delete",
        Target::Behavior,
        None,
        L::Admin,
    ),
    // Recipe editing is Process's (D61, D101). The shape and its limits
    // stay with the behavior, at Admin.
    entry("recipe.save", "Save", Target::Recipe, None, L::Process),
    entry("recipe.delete", "Delete", Target::Recipe, None, L::Process),
    // The Run tab (Goal 10, D109): a start, an abort, or a retry of a
    // behavior that is on the saved run screen, and saving that screen.
    // There is no `run.halt` (D123).
    entry("run.start", "Start", Target::Behavior, None, L::Operator),
    entry("run.abort", "Abort", Target::Behavior, None, L::Operator),
    entry("run.retry", "Retry", Target::Behavior, None, L::Operator),
    entry("run_screen.save", "Save", Target::Tool, None, L::Admin),
    // The Manual tab's layout (Goal 14, D154): saved at Admin, like the
    // run screen.
    entry("layout.save", "Save", Target::Tool, None, L::Admin),
    // Process data (Goal 12, D140): looking at runs is everyone's (D61);
    // writing one out as CSV is Operator's.
    entry("run_data.export", "Export", Target::Tool, None, L::Operator),
    // A system's settings (Goal 13, D141): edited at Engineer, the
    // user's choice; what a setting is stays with the behaviors, at Admin.
    entry("settings.save", "Save", Target::System, None, L::Engineer),
];

/// `interlock.override` (D67).
pub const INTERLOCK_OVERRIDE: CommandId = CommandId("interlock.override");
/// `interlock.release` (D67).
pub const INTERLOCK_RELEASE: CommandId = CommandId("interlock.release");

/// `system.set_manual` (D75).
pub const SYSTEM_SET_MANUAL: CommandId = CommandId("system.set_manual");
/// `system.set_behavior` (D75).
pub const SYSTEM_SET_BEHAVIOR: CommandId = CommandId("system.set_behavior");
/// `behavior.start`.
pub const BEHAVIOR_START: CommandId = CommandId("behavior.start");
/// `behavior.abort` (Goal 11): runs the `on_abort` of whatever its owner
/// is running.
pub const BEHAVIOR_ABORT: CommandId = CommandId("behavior.abort");
/// `behavior.retry` (Goal 11): answers its owner's hold.
pub const BEHAVIOR_RETRY: CommandId = CommandId("behavior.retry");
/// `behavior.halt` (Goal 11; was `behavior.stop`): ends whatever its
/// owner is running where it is.
pub const BEHAVIOR_HALT: CommandId = CommandId("behavior.halt");
/// `behavior.save`. It never reaches the command queue: the gateway
/// writes the file and hands the tree to the task (D77).
pub const BEHAVIOR_SAVE: CommandId = CommandId("behavior.save");
/// `behavior.delete`; like [`BEHAVIOR_SAVE`].
pub const BEHAVIOR_DELETE: CommandId = CommandId("behavior.delete");
/// `recipe.save` (Goal 9, D101). It never reaches the command queue: the
/// gateway checks the recipe and writes its file; nothing reaches the
/// task until a start.
pub const RECIPE_SAVE: CommandId = CommandId("recipe.save");
/// `recipe.delete`; like [`RECIPE_SAVE`].
pub const RECIPE_DELETE: CommandId = CommandId("recipe.delete");

/// `run.start` (Goal 10, D109): `behavior.start` for a behavior, and
/// for a recipe button its recipe, that is on the saved run screen. The
/// command the task gets is the same start; only the gateway tells them
/// apart.
pub const RUN_START: CommandId = CommandId("run.start");
/// `run.abort` (Goal 11): `behavior.abort` of a behavior that is on the
/// run screen.
pub const RUN_ABORT: CommandId = CommandId("run.abort");
/// `run.retry` (Goal 11): `behavior.retry` of a behavior that is on the
/// run screen.
pub const RUN_RETRY: CommandId = CommandId("run.retry");

/// Ids an older `access.toml` may name that are gone, each with the ids
/// that replace it (Goal 11, D123).
pub const RENAMED: [(&str, &[&str]); 2] = [
    (
        "behavior.stop",
        &["behavior.abort", "behavior.retry", "behavior.halt"],
    ),
    ("run.stop", &["run.abort", "run.retry"]),
];
/// `run_screen.save`. It never reaches the command queue: the gateway
/// checks the screen and writes `run.json`.
pub const RUN_SCREEN_SAVE: CommandId = CommandId("run_screen.save");
/// `layout.save` (Goal 14, D154). It never reaches the command queue:
/// the gateway checks the layout and writes `layout.json`.
pub const LAYOUT_SAVE: CommandId = CommandId("layout.save");
/// `run_data.export` (Goal 12, D140). It never reaches the command
/// queue: the gateway writes a run's CSV and JSON files.
pub const RUN_DATA_EXPORT: CommandId = CommandId("run_data.export");
/// `settings.save` (Goal 13, D141, D142), on a system. It never reaches
/// the command queue: the gateway checks the values, writes
/// `settings.json`, and hands the system's table to the task.
pub const SETTINGS_SAVE: CommandId = CommandId("settings.save");

/// Every command, in a fixed order.
pub fn specs() -> &'static [CommandSpec] {
    SPECS
}

/// The command called `id`.
pub fn spec(id: &str) -> Option<&'static CommandSpec> {
    SPECS.iter().find(|s| s.id.0 == id)
}

/// The spec of a device command for a device of `kind`, or `None` if that
/// kind does not have the command.
pub fn device_spec(kind: DeviceKind, command: DeviceCommand) -> Option<&'static CommandSpec> {
    spec(device_command_id(kind, command)?.0)
}

/// The button text for a device command, or an empty string for one the
/// kind does not have.
pub fn device_label(kind: DeviceKind, command: DeviceCommand) -> &'static str {
    device_spec(kind, command).map_or("", |s| s.label)
}

/// The id of `command` sent to a device of `kind`, or `None` if that kind
/// does not have the command. A new [`DeviceCommand`] without an id here
/// does not compile.
pub fn device_command_id(kind: DeviceKind, command: DeviceCommand) -> Option<CommandId> {
    use DeviceCommand as C;
    let only = |k: DeviceKind, id: &'static str| (kind == k).then_some(id);
    let id = match command {
        C::Actuate => only(K::TwoPosition, "two_position.actuate"),
        C::Return => only(K::TwoPosition, "two_position.return"),
        C::Open => match kind {
            K::Valve => Some("valve.open"),
            K::ThrottleValve => Some("apc.open"),
            _ => None,
        },
        C::Close => match kind {
            K::Valve => Some("valve.close"),
            K::ThrottleValve => Some("apc.close"),
            _ => None,
        },
        C::Reset => match kind {
            K::TwoPosition => Some("two_position.reset"),
            K::Valve => Some("valve.reset"),
            K::Gauge => None,
            K::Mfc => Some("mfc.reset"),
            K::TurboPump => Some("turbo.reset"),
            K::RfGenerator => Some("rf.reset"),
            K::ThrottleValve => Some("apc.reset"),
            K::TemperatureController => Some("temp.reset"),
            K::Contactor => Some("contactor.reset"),
            K::RfMatch => Some("match.reset"),
            K::CryoPump => Some("cryo.reset"),
            K::GenevaIndexer => Some("geneva.reset"),
            K::RotationDrive => Some("drive.reset"),
        },
        C::SetFlow(_) => only(K::Mfc, "mfc.set_flow"),
        C::Start => match kind {
            K::TurboPump => Some("turbo.start"),
            K::CryoPump => Some("cryo.start"),
            _ => None,
        },
        C::Stop => match kind {
            K::TurboPump => Some("turbo.stop"),
            K::CryoPump => Some("cryo.stop"),
            K::GenevaIndexer => Some("geneva.stop"),
            K::RotationDrive => Some("drive.stop"),
            _ => None,
        },
        C::SetPower(_) => only(K::RfGenerator, "rf.set_power"),
        C::SetPressure(_) => only(K::ThrottleValve, "apc.set_pressure"),
        C::SetTemperature(_) => only(K::TemperatureController, "temp.set"),
        C::TempOff => only(K::TemperatureController, "temp.off"),
        C::SwitchOn => only(K::Contactor, "contactor.on"),
        C::SwitchOff => only(K::Contactor, "contactor.off"),
        C::MatchAuto => only(K::RfMatch, "match.auto"),
        C::MatchHold => only(K::RfMatch, "match.hold"),
        C::SetLoad(_) => only(K::RfMatch, "match.set_load"),
        C::SetTune(_) => only(K::RfMatch, "match.set_tune"),
        C::GoTo(_) => only(K::GenevaIndexer, "geneva.go"),
        C::StartAt(_) => only(K::RotationDrive, "drive.start"),
        C::Park => only(K::RotationDrive, "drive.park"),
        C::RfOn => only(K::RfGenerator, "rf.on"),
        C::RfOff => only(K::RfGenerator, "rf.off"),
        C::SetMode(RfMode::Forward) => only(K::RfGenerator, "rf.regulate_forward"),
        C::SetMode(RfMode::Load) => only(K::RfGenerator, "rf.regulate_load"),
    };
    id.map(CommandId)
}

/// The id of `command`, or `None` for a device command whose device is not
/// in `description` or does not have that command.
pub fn id_of(command: &Command, description: &IoDescription) -> Option<CommandId> {
    match *command {
        Command::AllOff => Some(CommandId::ALL_OFF),
        Command::SetDigital {
            mode: OutputMode::Manual { .. },
            ..
        } => Some(CommandId("io.set_digital")),
        Command::SetDigital {
            mode: OutputMode::Toggle { .. },
            ..
        } => Some(CommandId("io.toggle")),
        Command::SetAnalog { .. } => Some(CommandId("io.set_analog")),
        Command::Device { device, command } => {
            let kind = description.devices.get(device.index())?.kind;
            device_command_id(kind, command)
        }
        Command::Interlock { device, action } => {
            let d = description.devices.get(device.index())?;
            d.can_override().then_some(match action {
                InterlockAction::Override => INTERLOCK_OVERRIDE,
                InterlockAction::Release => INTERLOCK_RELEASE,
            })
        }
        // Only a system that can run behaviors has a mode.
        Command::System { system, mode } => {
            let owner = Owner::System(system);
            description.owner(owner).map(|_| match mode {
                Mode::Manual => SYSTEM_SET_MANUAL,
                Mode::Behavior => SYSTEM_SET_BEHAVIOR,
            })
        }
        Command::Behavior {
            owner,
            behavior,
            action,
            ..
        } => {
            let (_, o) = description.owner(owner)?;
            match action {
                BehaviorAction::Start => o
                    .behaviors
                    .get(usize::from(behavior.0))
                    .map(|_| BEHAVIOR_START),
                // These do not look at the behavior.
                BehaviorAction::Abort => Some(BEHAVIOR_ABORT),
                BehaviorAction::Retry => Some(BEHAVIOR_RETRY),
                BehaviorAction::Halt => Some(BEHAVIOR_HALT),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::{DeviceDescription, DeviceId, SignalId};

    #[test]
    fn ids_are_unique_and_well_formed() {
        let mut seen = HashSet::new();
        for s in specs() {
            assert!(seen.insert(s.id), "{} twice", s.id);
            assert_eq!(spec(s.id.as_str()), Some(s));
            if s.id == CommandId::ALL_OFF {
                assert_eq!(s.target, Target::Tool);
                continue;
            }
            let kind = s.id.kind().expect("kind.verb");
            assert!(!s.id.verb().unwrap_or("").is_empty(), "{}", s.id);
            match s.target {
                // Saving the run screen (Goal 10), exporting a run (Goal 12),
                // saving the layout (Goal 14).
                Target::Tool => assert!(
                    ["run_screen", "run_data", "layout"].contains(&kind),
                    "{}",
                    s.id
                ),
                Target::Signal(_) => assert_eq!(kind, "io"),
                Target::Device(k) => assert_eq!(Some(kind), CommandSpec::kind_name(k)),
                Target::Interlock => assert_eq!(kind, "interlock"),
                // A system's mode, and its settings (Goal 13).
                Target::System => assert!(["system", "settings"].contains(&kind), "{}", s.id),
                // `run.start`, `run.abort`, and `run.retry` are the Run
                // tab's (D109, D123).
                Target::Behavior => assert!(["behavior", "run"].contains(&kind), "{}", s.id),
                Target::Recipe => assert_eq!(kind, "recipe"),
            }
        }
    }

    #[test]
    fn every_device_command_has_exactly_one_spec_and_no_spec_is_orphaned() {
        let mut used = HashSet::new();
        for kind in DeviceKind::ALL.iter().copied() {
            for &command in kind.commands() {
                let s = device_spec(kind, command)
                    .unwrap_or_else(|| panic!("{kind:?} {command:?} has no spec"));
                assert_eq!(s.target, Target::Device(kind));
                assert_eq!(s.param.is_some(), command.value().is_some(), "{}", s.id);
                assert!(used.insert(s.id), "{} used twice", s.id);
            }
        }
        for s in specs() {
            if let Target::Device(kind) = s.target {
                assert!(used.contains(&s.id), "{} is in no kind's commands", s.id);
                assert!(
                    kind.commands()
                        .iter()
                        .any(|&c| device_spec(kind, c) == Some(s))
                );
            }
        }
    }

    #[test]
    fn a_kind_without_the_command_has_no_id() {
        assert_eq!(device_command_id(K::Valve, DeviceCommand::Start), None);
        assert_eq!(device_command_id(K::Gauge, DeviceCommand::Reset), None);
        assert_eq!(device_label(K::Mfc, DeviceCommand::Open), "");
        assert_eq!(
            device_label(K::Mfc, DeviceCommand::SetFlow(3.0)),
            "Set flow"
        );
    }

    #[test]
    fn id_of_covers_every_command() {
        let description = IoDescription {
            devices: DeviceKind::ALL
                .iter()
                .map(|&kind| DeviceDescription {
                    name: format!("{kind:?}"),
                    kind,
                    commands: kind.commands().to_vec(),
                    signals: Vec::new(),
                    unit: String::new(),
                    range: None,
                    interlocks: Vec::new(),
                })
                .collect(),
            ..IoDescription::default()
        };
        let signal = SignalId(0);
        let id = |c: Command| id_of(&c, &description).map(CommandId::as_str);
        assert_eq!(id(Command::AllOff), Some("all_off"));
        let manual = OutputMode::Manual { on: true };
        let toggle = OutputMode::Toggle {
            half_period_cycles: 5,
        };
        assert_eq!(
            id(Command::SetDigital {
                signal,
                mode: manual
            }),
            Some("io.set_digital")
        );
        assert_eq!(
            id(Command::SetDigital {
                signal,
                mode: toggle
            }),
            Some("io.toggle")
        );
        assert_eq!(
            id(Command::SetAnalog { signal, value: 1.0 }),
            Some("io.set_analog")
        );
        let open = DeviceCommand::Open;
        assert_eq!(
            id(Command::Device {
                device: DeviceId(1),
                command: open
            }),
            Some("valve.open")
        );
        assert_eq!(
            id(Command::Device {
                device: DeviceId(0),
                command: open
            }),
            None
        );
        assert_eq!(
            id(Command::Device {
                device: DeviceId(99),
                command: open
            }),
            None
        );
        for (n, kind) in DeviceKind::ALL.iter().enumerate() {
            for &command in kind.commands() {
                let device = DeviceId(u16::try_from(n).unwrap());
                assert!(id(Command::Device { device, command }).is_some());
            }
        }
        // The override commands: only for a device with an interlock that
        // can be overridden.
        let mut description = description;
        description.devices[1].interlocks = vec![crate::InterlockDescription {
            commands: vec![DeviceCommand::Open],
            reason: String::new(),
            overridable: true,
            on_lost: None,
            on_lost_delay_ms: 0,
        }];
        description.devices[2].interlocks = vec![crate::InterlockDescription {
            overridable: false,
            ..description.devices[1].interlocks[0].clone()
        }];
        let latch = |n: u16, action| {
            id_of(
                &Command::Interlock {
                    device: DeviceId(n),
                    action,
                },
                &description,
            )
        };
        assert_eq!(
            latch(1, InterlockAction::Override),
            Some(INTERLOCK_OVERRIDE)
        );
        assert_eq!(latch(1, InterlockAction::Release), Some(INTERLOCK_RELEASE));
        assert_eq!(latch(0, InterlockAction::Override), None, "no interlocks");
        assert_eq!(
            latch(2, InterlockAction::Override),
            None,
            "none overridable"
        );
        assert_eq!(latch(99, InterlockAction::Release), None);
    }

    #[test]
    fn mode_and_behavior_commands_resolve_only_for_what_exists() {
        use crate::behavior::{BehaviorDescription, BehaviorId, OwnerDescription};
        let owner = |owner, name: &str, behaviors: usize| OwnerDescription {
            owner,
            name: name.to_owned(),
            states: Vec::new(),
            settings: Vec::new(),
            behaviors: (0..behaviors)
                .map(|n| BehaviorDescription {
                    name: format!("b{n}"),
                    title: None,
                    nodes: Vec::new(),
                    tree: crate::behavior::Tree::build(vc_bt::Spec::Success).unwrap(),
                    params: Vec::new(),
                    passes: None,
                    interruptible: true,
                    has_on_abort: false,
                    windows: Vec::new(),
                })
                .collect(),
        };
        // System 0 declares no behaviors file and is no owner.
        let description = IoDescription {
            owners: vec![
                owner(Owner::Tool, "tool", 1),
                owner(Owner::System(1), "gasbox", 2),
            ],
            ..IoDescription::default()
        };
        let id = |c: Command| id_of(&c, &description).map(CommandId::as_str);
        let mode = |system, mode| Command::System { system, mode };
        assert_eq!(id(mode(1, Mode::Manual)), Some("system.set_manual"));
        assert_eq!(id(mode(1, Mode::Behavior)), Some("system.set_behavior"));
        assert_eq!(id(mode(0, Mode::Behavior)), None);
        let run = |owner, behavior, action| Command::Behavior {
            owner,
            behavior: BehaviorId(behavior),
            action,
            recipe: None,
        };
        use BehaviorAction::{Abort, Halt, Retry, Start};
        assert_eq!(id(run(Owner::Tool, 0, Start)), Some("behavior.start"));
        assert_eq!(id(run(Owner::Tool, 1, Start)), None, "no such behavior");
        assert_eq!(id(run(Owner::System(1), 1, Start)), Some("behavior.start"));
        assert_eq!(id(run(Owner::System(0), 0, Start)), None);
        assert_eq!(id(run(Owner::System(1), 99, Halt)), Some("behavior.halt"));
        assert_eq!(id(run(Owner::System(1), 99, Abort)), Some("behavior.abort"));
        assert_eq!(id(run(Owner::Tool, 99, Retry)), Some("behavior.retry"));
        assert_eq!(id(run(Owner::System(0), 0, Halt)), None);
    }

    #[test]
    fn device_commands_default_to_service_and_raw_io_to_engineer() {
        for s in specs() {
            let want = match s.target {
                // All off is anyone's; the run screen is Admin's (D113);
                // exporting a run Operator's (D140).
                Target::Tool if s.id == CommandId::ALL_OFF => Level::Viewer,
                Target::Tool if s.id == RUN_DATA_EXPORT => Level::Operator,
                Target::Tool => Level::Admin,
                // Settings are Engineer's (Goal 13, D141).
                Target::System if s.id == SETTINGS_SAVE => Level::Engineer,
                Target::Device(_) | Target::Interlock | Target::System => Level::Service,
                Target::Signal(_) => Level::Engineer,
                // Running one is Service's; changing one is Admin's (D77).
                // From the Run tab, Operator's (D109).
                Target::Behavior => match (s.id.kind(), s.id.verb()) {
                    (Some("run"), _) => Level::Operator,
                    (_, Some("save" | "delete")) => Level::Admin,
                    _ => Level::Service,
                },
                // Writing recipes is Process's (D61, D101).
                Target::Recipe => Level::Process,
            };
            assert_eq!(s.default_level, want, "{}", s.id);
        }
    }

    #[test]
    fn level_names_round_trip_and_order() {
        for l in Level::ALL {
            assert_eq!(Level::from_name(l.name()), Some(l));
        }
        assert!(Level::ALL.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(Level::from_name("root"), None);
    }
}
