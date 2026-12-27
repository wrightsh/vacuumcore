//! What a behavior tree's own nodes and conditions are, once a behavior
//! file has been checked and compiled (Goal 7, D72 to D74).
//!
//! The engine in `vc-bt` knows the standard nodes. A [`Leaf`] is one of
//! ours: set the owner's state, send device commands, or run a system's
//! behavior. A [`Condition`] is what a `check` or a `wait_until` reads.
//! Both are `Copy` and name things by index, so a compiled tree can be
//! handed to the cyclic task whole and ticked without allocating.

use vc_bt::{MAX_NODES, NodeStatus};
pub use vc_bt::{ParamId, SettingId, Time};
use vc_device::{BusDuration, BusTime};
use vc_serial::InstrumentStatus;

use crate::{ConditionState, DeviceCommand, DeviceId, RejectReason, SignalId};

/// The most settings one system can declare (Goal 13, D141).
pub const MAX_SETTINGS: usize = 32;

/// The most commands in one `command` node.
pub const MAX_COMMANDS: usize = 8;
/// The most behaviors one owner can have.
pub const MAX_BEHAVIORS: usize = 32;
/// The most states one owner can declare, `unknown` not counted.
pub const MAX_STATES: usize = 16;

/// The name of the tool as an owner. No system can have it.
pub const TOOL: &str = "tool";
/// The state every owner starts in and returns to when what a behavior
/// claimed can no longer be trusted (D74). No file can name it.
pub const UNKNOWN: &str = "unknown";

/// Who a behavior belongs to: the tool, or one declared system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Tool,
    /// An index into the device file's systems.
    System(u16),
}

/// One of an owner's declared states, by its place in the owner's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StateId(pub u8);

/// One of an owner's behaviors, by its place in the owner's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BehaviorId(pub u8);

/// The most run parameters in one recipe shape (Goal 9, D98).
pub const MAX_RUN_PARAMS: usize = 16;
/// The most step parameters in one recipe shape.
pub const MAX_STEP_PARAMS: usize = 32;
/// The most steps in one recipe.
pub const MAX_STEPS: usize = 32;
/// The most options of one `choice` parameter.
pub const MAX_OPTIONS: usize = 8;

/// The most entries in one log shape (Goal 12, D133), so a row has a
/// fixed size.
pub const MAX_LOG_ENTRIES: usize = 64;
/// A log shape's sample period when it gives none, in ms (D134).
pub const LOG_PERIOD_MS: u64 = 100;
/// A log shape's period while Held when it gives none, in ms (D134).
pub const LOG_HELD_PERIOD_MS: u64 = 1_000;
/// The longest period of a log shape, in ms.
pub const MAX_LOG_PERIOD_MS: u64 = 60_000;

/// A number in a tree: written in the file, a `float` parameter of the
/// behavior's recipe (Goal 9, D98), or a `float` setting of its system
/// (Goal 13, D141).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Fixed(f32),
    Param(ParamId),
    Setting(SettingId),
}

impl Value {
    /// The number written in the file; `None` for a parameter.
    pub fn fixed(self) -> Option<f32> {
        match self {
            Value::Fixed(v) => Some(v),
            Value::Param(_) | Value::Setting(_) => None,
        }
    }
}

/// One command of a `command` node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeCommand {
    /// A device of the tree's own system.
    pub device: DeviceId,
    /// For a command that takes a value and has `param` or `setting`, the
    /// value here is a placeholder.
    pub command: DeviceCommand,
    /// The recipe's `float` parameter whose value the command is sent
    /// with (Goal 9, D98).
    pub param: Option<ParamId>,
    /// The system's `float` setting whose value the command is sent with
    /// (Goal 13, D141). Never with `param`.
    pub setting: Option<SettingId>,
    /// The settled state to wait for after the command is taken.
    pub until: Option<ConditionState>,
}

/// A node of ours in a compiled tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leaf {
    /// Set the owner's state.
    SetState(StateId),
    /// System trees only: send every command in one cycle, then wait for
    /// each `until`.
    Command {
        /// The commands, in file order, then `None`s.
        commands: [Option<NodeCommand>; MAX_COMMANDS],
        timeout: Option<Time>,
    },
    /// Tool trees only: run one behavior of one system.
    Run { system: u16, behavior: BehaviorId },
}

impl Leaf {
    /// The commands of a `command` node, in file order; none for others.
    pub fn commands(&self) -> impl Iterator<Item = &NodeCommand> {
        let commands: &[Option<NodeCommand>] = match self {
            Leaf::Command { commands, .. } => commands,
            _ => &[],
        };
        commands.iter().flatten()
    }
}

/// What a `check` or a `wait_until` reads. It holds only when positively
/// true (D65): the rules are [`ConditionState::holds`] and
/// [`DeviceStatus::within`](crate::DeviceStatus::within).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Condition {
    /// System trees: the device is in this settled state.
    State {
        device: DeviceId,
        state: ConditionState,
    },
    /// System trees: the gauge's pressure or the controller's temperature
    /// is valid and on that side of the thresholds, in the device's unit. A
    /// threshold that is a parameter with no value to read does not hold.
    Threshold {
        device: DeviceId,
        above: Option<Value>,
        below: Option<Value>,
    },
    /// System trees: the indexer is at rest in this pocket.
    Position { device: DeviceId, position: u8 },
    /// System trees: the digital input is valid and reads `on`.
    Signal { signal: SignalId, on: bool },
    /// Tool trees: the system is in this declared state.
    SystemState { system: u16, state: StateId },
    /// System trees: the recipe's `choice` parameter is option `is`, by
    /// its place in the parameter's list (Goal 9, D98).
    Param { param: ParamId, is: u8 },
}

/// A compiled behavior.
pub type Tree = vc_bt::Tree<Leaf, Condition>;

/// One behavior, ready to run.
#[derive(Clone, Debug, PartialEq)]
pub struct Behavior {
    pub tree: Tree,
    /// A device of the system going to Fault does not fail it (D76).
    /// Nothing to a tool behavior.
    pub ignore_device_faults: bool,
    /// `false`: nobody can abort it while it runs (Goal 11, D122).
    pub interruptible: bool,
    /// What recipe it needs to start (Goal 9); `None` for a behavior that
    /// takes none.
    pub recipe: Option<RecipeShape>,
    /// A tool behavior with a `run` node on a recipe behavior: the one
    /// its recipe goes to (Goal 9, D97). It is started with a recipe and
    /// reads no value from it (D74).
    pub passes: Option<RecipeTarget>,
    /// What it records while it runs (Goal 12, D133); `None` for a
    /// behavior that records nothing, and for every tool behavior.
    pub log: Option<crate::process_data::LogSpec>,
}

/// The system behavior a tool behavior hands its recipe to (Goal 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecipeTarget {
    pub system: u16,
    pub behavior: BehaviorId,
}

/// The size of the recipe a behavior needs (Goal 9, D98): a table must
/// have this many run and step parameters, and from 1 to `max_steps`
/// steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecipeShape {
    pub run: u8,
    pub step: u8,
    pub max_steps: u8,
}

/// Names a recipe table: given when the table is loaded into a system's
/// slot, and again when a behavior is started on it, so that the start
/// runs the recipe it was asked to (Goal 9, D99).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecipeKey(pub u32);

/// A recipe compiled for one behavior of one system (Goal 9, D98): its
/// run values, then a row of step values per step. A `float` is in its
/// parameter's unit, a `time` in milliseconds, a `choice` the place of
/// its option. Parameter names are gone: a tree reads a value by its
/// [`ParamId`], the run parameters first. Made, and later freed, outside
/// the cyclic task; of fixed size, so reading it allocates nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct RecipeTable {
    pub key: RecipeKey,
    /// The behavior, of the system whose slot holds it, it was compiled
    /// for.
    pub behavior: BehaviorId,
    /// The load that last changed that behavior's slot when the table was
    /// compiled (0 for one unchanged since startup), as an owner's status
    /// reports it. A start refuses a table compiled for an earlier version
    /// of its behavior: a save may have changed the shape, so the values
    /// would no longer mean what was checked. [`RecipeTable::new`] sets 0.
    pub version: u32,
    run_len: u8,
    step_len: u8,
    steps: u8,
    run: [f64; MAX_RUN_PARAMS],
    step: [[f64; MAX_STEP_PARAMS]; MAX_STEPS],
}

impl RecipeTable {
    /// A table of `run` values and one row of `step` values per step, each
    /// row as long as the first. `None` past the fixed numbers, with no
    /// step, or with rows of different lengths.
    pub fn new(
        key: RecipeKey,
        behavior: BehaviorId,
        run: &[f64],
        steps: &[Vec<f64>],
    ) -> Option<Box<Self>> {
        let step_len = steps.first().map_or(0, Vec::len);
        if run.len() > MAX_RUN_PARAMS
            || step_len > MAX_STEP_PARAMS
            || steps.is_empty()
            || steps.len() > MAX_STEPS
            || steps.iter().any(|s| s.len() != step_len)
        {
            return None;
        }
        let mut table = Box::new(RecipeTable {
            key,
            behavior,
            version: 0,
            // All three are within the fixed numbers, so they fit.
            run_len: run.len() as u8,
            step_len: step_len as u8,
            steps: steps.len() as u8,
            run: [0.0; MAX_RUN_PARAMS],
            step: [[0.0; MAX_STEP_PARAMS]; MAX_STEPS],
        });
        table.run[..run.len()].copy_from_slice(run);
        for (row, values) in table.step.iter_mut().zip(steps) {
            row[..step_len].copy_from_slice(values);
        }
        Some(table)
    }

    /// How many steps it has.
    pub fn steps(&self) -> u8 {
        self.steps
    }

    /// It is the size `shape` needs.
    pub fn fits(&self, shape: RecipeShape) -> bool {
        self.run_len == shape.run
            && self.step_len == shape.step
            && (1..=shape.max_steps).contains(&self.steps)
    }

    /// Parameter `param`'s value; for a step parameter, in step `step`
    /// (from 0). `None` for a parameter or a step it does not have.
    pub fn value(&self, param: ParamId, step: u8) -> Option<f64> {
        let n = usize::from(param.0);
        let run = usize::from(self.run_len);
        if n < run {
            return self.run.get(n).copied();
        }
        if step >= self.steps || n - run >= usize::from(self.step_len) {
            return None;
        }
        self.step.get(usize::from(step))?.get(n - run).copied()
    }
}

/// A system's setting values as the cyclic task reads them (Goal 13,
/// D142): a fixed array, indexed by [`SettingId`]. A `float` is in its
/// unit, a `time` in milliseconds. Reading one in a tick is an index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingsTable {
    len: u8,
    values: [f64; MAX_SETTINGS],
}

impl Default for SettingsTable {
    /// No settings: every read is `None`.
    fn default() -> Self {
        SettingsTable {
            len: 0,
            values: [0.0; MAX_SETTINGS],
        }
    }
}

impl SettingsTable {
    /// A table of `values`, in declaration order. `None` past
    /// [`MAX_SETTINGS`].
    pub fn new(values: &[f64]) -> Option<Self> {
        if values.len() > MAX_SETTINGS {
            return None;
        }
        let mut table = SettingsTable {
            // At most MAX_SETTINGS, so it fits.
            len: values.len() as u8,
            ..SettingsTable::default()
        };
        table.values[..values.len()].copy_from_slice(values);
        Some(table)
    }

    /// Setting `setting`'s value; `None` for one the table does not have.
    pub fn value(&self, setting: SettingId) -> Option<f64> {
        let n = usize::from(setting.0);
        (n < usize::from(self.len)).then(|| self.values[n])
    }

    pub fn len(&self) -> usize {
        usize::from(self.len)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// A system's settings to put in the task (Goal 13, D142). Copied in, so
/// nothing comes back to be freed.
#[derive(Clone, Copy, Debug)]
pub struct SettingsEntry {
    /// An index into the device file's systems.
    pub system: u16,
    pub table: SettingsTable,
}

/// A recipe table to put in a system's slot, or `None` to empty it. After
/// the task has applied the load, what the slot held before, to be freed
/// by the receiver (D79).
#[derive(Debug)]
pub struct RecipeEntry {
    /// An index into the device file's systems.
    pub system: u16,
    pub table: Option<Box<RecipeTable>>,
}

/// One behavior to put in an owner's slot, or to take out of it.
#[derive(Debug)]
pub struct LoadEntry {
    pub owner: Owner,
    pub slot: BehaviorId,
    /// What to load; `None` empties the slot. After the task has applied
    /// the load, what was there before, to be freed by the receiver.
    pub behavior: Option<Box<Behavior>>,
}

/// A change to the behaviors the cyclic task holds, applied whole in one
/// cycle or not at all (D79). It is made, and later freed, outside the
/// real-time thread: the task only swaps what is in it with what it has.
#[derive(Debug)]
pub struct Load {
    /// Counts the loads; each slot it changes remembers it, and an owner's
    /// status says which one the behavior it last ran was loaded by.
    pub version: u32,
    pub entries: Vec<LoadEntry>,
    /// Owners whose list of states changed, with how many they now have.
    /// It needs the owner idle and makes its state `unknown`.
    pub states: Vec<(Owner, u8)>,
    /// Recipe tables for systems' slots (Goal 9). A slot is not changed
    /// while its system runs a behavior that needs a recipe, so a run
    /// keeps the values it started with.
    pub recipes: Vec<RecipeEntry>,
    /// Systems' settings (Goal 13). Refused while the system runs,
    /// holds, or aborts a behavior: a value never changes under a run
    /// (D142).
    pub settings: Vec<SettingsEntry>,
    /// Filled in by the task: applied, or why not.
    pub result: Option<Result<(), RejectReason>>,
}

/// Who commands a system's devices (D75).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// People command its devices; it runs no behavior. Every system
    /// starts here.
    #[default]
    Manual,
    /// It runs behaviors and refuses device commands from people.
    Behavior,
}

/// What [`Command::Behavior`](crate::Command::Behavior) does. All but
/// Start act on whatever the owner is running; the command's behavior is
/// not looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BehaviorAction {
    Start,
    /// Run its `on_abort` (Goal 11, D116); halt it if it has none.
    Abort,
    /// Run a held `hold` node's child again (Goal 11, D118).
    Retry,
    /// End it where it is, moving nothing (the Stop of D76).
    Halt,
}

/// Whether an owner is running a behavior, or how the last one ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunStatus {
    /// Nothing has run since startup.
    #[default]
    Idle,
    Running,
    /// A `hold` node caught a failure, a fault, or a trip: `on_hold` runs
    /// or has run, and it waits for Retry or Abort (Goal 11, D118).
    Held,
    /// `on_abort` is running (Goal 11, D116).
    Aborting,
    Succeeded,
    /// Failed; after its `on_abort`, if it has one.
    Failed,
    /// Ended by an abort, after its `on_abort`.
    Aborted,
    /// Ended where it was (Goal 11; was Stopped).
    Halted,
}

impl RunStatus {
    /// A behavior is running, held, or aborting: the owner starts
    /// nothing else, and a load leaves it alone.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            RunStatus::Running | RunStatus::Held | RunStatus::Aborting
        )
    }
}

/// Why a behavior was halted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HaltCause {
    /// Someone pressed Halt.
    Person,
    /// An abort of a behavior with no `on_abort` (Goal 11, D116).
    Abort,
    /// The system was switched to Manual.
    Manual,
    AllOff,
    BusLost,
    /// The tool's behavior that started it was halted, or its `run` node
    /// was.
    Parent,
}

impl HaltCause {
    /// Short text for the command log and the screen.
    pub fn text(self) -> &'static str {
        match self {
            HaltCause::Person => "halt",
            HaltCause::Abort => "abort with no on_abort",
            HaltCause::Manual => "manual",
            HaltCause::AllOff => "all off",
            HaltCause::BusLost => "bus lost",
            HaltCause::Parent => "parent",
        }
    }
}

/// Why `on_abort` runs (Goal 11, D116 and D117).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbortCause {
    /// Someone pressed Abort.
    Person,
    /// The tool's behavior that started it was aborted.
    Tool,
    /// The root failed, or an `on_hold` did.
    Failure,
    /// A device of the system went to Fault outside a `hold` node.
    DeviceFault,
    /// An interlock of a device of the system tripped outside a `hold`.
    Trip,
}

impl AbortCause {
    /// Short text for the command log and the screen.
    pub fn text(self) -> &'static str {
        match self {
            AbortCause::Person => "abort",
            AbortCause::Tool => "tool aborted",
            AbortCause::Failure => "failure",
            AbortCause::DeviceFault => "device fault",
            AbortCause::Trip => "trip",
        }
    }

    /// A person or the tool asked for it: the behavior ends Aborted, not
    /// Failed.
    pub fn is_asked(self) -> bool {
        matches!(self, AbortCause::Person | AbortCause::Tool)
    }
}

/// A `hold` node that has caught something (Goal 11, D118).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldStatus {
    /// The `hold` node.
    pub node: u16,
    /// What it caught: where and why the child failed, or the device
    /// fault or trip, at the `hold` node.
    pub failure: Failure,
    /// `on_hold` has ended, and Retry can be answered.
    pub waiting: bool,
    pub retries_left: u8,
    pub max_retries: u8,
    /// The time its child's counting `wait` had counted (D119).
    pub counted: BusDuration,
}

/// Why a behavior failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailReason {
    /// The node returned Failure: a `check` that did not hold, a `failure`
    /// node, an `invert` whose child succeeded.
    Node,
    /// A `wait_until` or a `command` node passed its timeout.
    TimedOut,
    /// A device did not take a command of a `command` node. For
    /// [`RejectReason::Interlocked`], `interlock` is the interlock's place
    /// among the device's, so its reason can be shown (D73).
    Rejected {
        device: DeviceId,
        reason: RejectReason,
        interlock: Option<u8>,
    },
    /// A device of the system went to Fault (D76). `node` is then the
    /// `command` node waiting on it, or the root when the fault failed the
    /// whole behavior.
    DeviceFault { device: DeviceId },
    /// An interlock of a device of the system lost its conditions and
    /// moved the device (Goal 8, D94). `interlock` is its place among the
    /// device's; `node` is the root.
    Tripped { device: DeviceId, interlock: u8 },
    /// A `run` node of the tool could not start its behavior: the system
    /// is in Manual, or is running a behavior already.
    NotStarted { system: u16, reason: RejectReason },
    /// The behavior a `run` node started on that system failed or was
    /// stopped. The system's own status says how.
    Child { system: u16 },
}

/// Where and why a behavior failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The node, as an index into the behavior's tree.
    pub node: u16,
    pub reason: FailReason,
}

/// Most events one owner can report in one cycle; more are counted as
/// lost.
pub const MAX_EVENTS_PER_CYCLE: usize = 32;

/// What happened to an owner, or to a device an interlock moved, for the
/// command log. The cyclic task
/// reports these on a ring of their own and never waits for a reader: a
/// full ring drops and counts ([`Snapshot::events_lost`](crate::Snapshot)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    /// The system's mode changed, by a command, All off, or a lost bus.
    Mode(Mode),
    /// A behavior started; `by_tool` when a `run` node of the tool
    /// started it. `run` counts the owner's starts since the task
    /// started, from 1: a system's process data rows of this run carry
    /// the same number (Goal 12).
    Started {
        behavior: BehaviorId,
        by_tool: bool,
        run: u32,
    },
    Succeeded {
        behavior: BehaviorId,
    },
    /// Step `step` (from 0) of `of` began, in a behavior running a recipe
    /// (Goal 9).
    Step {
        behavior: BehaviorId,
        step: u8,
        of: u8,
    },
    Failed {
        behavior: BehaviorId,
        failure: Failure,
    },
    /// Ended where it was (Goal 11; was Stopped).
    Halted {
        behavior: BehaviorId,
        cause: HaltCause,
    },
    /// `on_abort` began (Goal 11). For a failure, a fault, or a trip,
    /// `failure` says what.
    Aborting {
        behavior: BehaviorId,
        cause: AbortCause,
        failure: Option<Failure>,
    },
    /// `on_abort` ended after an abort by a person or the tool.
    Aborted {
        behavior: BehaviorId,
    },
    /// `on_abort` failed, at this node; the behavior ended Failed.
    AbortFailed {
        behavior: BehaviorId,
        failure: Failure,
    },
    /// A `hold` node caught something; `step` is the recipe step running.
    Held {
        behavior: BehaviorId,
        held: HeldStatus,
        step: Option<u8>,
    },
    /// A person answered Retry: the `retry`th of `max_retries`.
    Retried {
        behavior: BehaviorId,
        node: u16,
        retry: u8,
        max_retries: u8,
    },
    /// The owner's state changed; `None` is `unknown`.
    State(Option<StateId>),
    /// A `command` node sent `command` to `device`, and what the device
    /// made of it: `None` when it was taken, otherwise the reason and,
    /// for an interlock, its place among the device's.
    Command {
        behavior: BehaviorId,
        node: u16,
        device: DeviceId,
        command: DeviceCommand,
        rejected: Option<(RejectReason, Option<u8>)>,
    },
    /// Interlock `interlock` of `device` lost its conditions and sent
    /// `command`, its `on_lost` (Goal 8, D92). With `held_by`, it did
    /// not: that interlock of the device blocks the command (D93), and
    /// this is reported once, when the hold begins. The event's owner is
    /// the device's system, or the tool for a device whose system runs no
    /// behaviors; a trip needs no owner to be logged.
    Trip {
        device: DeviceId,
        interlock: u8,
        command: DeviceCommand,
        held_by: Option<u8>,
    },
    /// An instrument on a serial port has not answered for its limit
    /// (Goal 17). `instrument` is an index into
    /// [`IoDescription::instruments`](crate::IoDescription), and `status`
    /// its counters then. The event's owner is the tool, and plays no part.
    InstrumentLost {
        instrument: u16,
        status: InstrumentStatus,
    },
    /// It answers again.
    InstrumentBack {
        instrument: u16,
        status: InstrumentStatus,
    },
}

/// One [`EventKind`], with whose it is and when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BehaviorEvent {
    pub cycle: u64,
    pub owner: Owner,
    pub kind: EventKind,
}

/// One owner in every snapshot: the tool first, then each declared system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnerStatus {
    /// Always [`Mode::Behavior`] for the tool, which has no mode: it can
    /// always be started, and its `run` nodes fail on a system in Manual.
    pub mode: Mode,
    /// `None`: `unknown`.
    pub state: Option<StateId>,
    pub run: RunStatus,
    /// The behavior that is running, or that ran last.
    pub behavior: Option<BehaviorId>,
    /// When that behavior started, in bus time.
    pub started: BusTime,
    /// For [`RunStatus::Halted`].
    pub halted_by: Option<HaltCause>,
    /// For [`RunStatus::Failed`]: why it failed, before its `on_abort`.
    pub failure: Option<Failure>,
    /// Why `on_abort` ran or runs (Goal 11).
    pub aborted_by: Option<AbortCause>,
    /// `on_abort` failed, here (Goal 11).
    pub abort_failure: Option<Failure>,
    /// For [`RunStatus::Held`] (Goal 11).
    pub held: Option<HeldStatus>,
    /// What the run's counting `wait` has counted, across retries (Goal
    /// 11, D119): a step's time done.
    pub counted: BusDuration,
    /// While Held: the device and interlock of a trip of the run whose
    /// conditions are still lost, which refuses a Retry (D117).
    pub retry_blocked: Option<(DeviceId, u8)>,
    /// A `run` node of the tool started the behavior that is running, or
    /// that ran last (D121).
    pub from_tool: bool,
    /// The recipe table that behavior was started on (Goal 9); `None` for
    /// a behavior that takes no recipe.
    pub recipe: Option<RecipeKey>,
    /// The step that is running, or that ran last, from 0; and how many
    /// the recipe has. `None` before the first step.
    pub step: Option<u8>,
    pub steps: u8,
    /// The [`Load::version`] that put that behavior in its slot; 0 for
    /// one there since startup. If the slot has been loaded again since,
    /// `nodes` are of a tree that is no longer the one a client draws.
    pub version: u32,
    /// The status of each node of that behavior, indexed like its tree.
    /// Kept after the behavior ends, until the owner's next start.
    pub nodes: [NodeStatus; MAX_NODES],
    /// When each node was last entered, in bus time, indexed like `nodes`:
    /// with [`Snapshot::now`](crate::Snapshot), how long a running node
    /// has run.
    pub node_started: [BusTime; MAX_NODES],
}

impl Default for OwnerStatus {
    fn default() -> Self {
        OwnerStatus {
            mode: Mode::Manual,
            state: None,
            run: RunStatus::Idle,
            behavior: None,
            started: BusTime(0),
            halted_by: None,
            failure: None,
            aborted_by: None,
            abort_failure: None,
            held: None,
            counted: BusDuration::ZERO,
            retry_blocked: None,
            from_tool: false,
            recipe: None,
            step: None,
            steps: 0,
            version: 0,
            nodes: [NodeStatus::Idle; MAX_NODES],
            node_started: [BusTime(0); MAX_NODES],
        }
    }
}

/// What a client needs to know about one behavior to list and draw it.
#[derive(Clone, Debug, PartialEq)]
pub struct BehaviorDescription {
    pub name: String,
    pub title: Option<String>,
    /// A title per node, indexed like the behavior's tree.
    pub nodes: Vec<String>,
    /// The compiled tree, as the cyclic task runs it.
    pub tree: Tree,
    /// Its recipe's parameters, indexed by [`ParamId`]: the run
    /// parameters, then the step parameters. Empty for a behavior with no
    /// recipe.
    pub params: Vec<ParamDescription>,
    /// A tool behavior: the system behavior its recipe goes to.
    pub passes: Option<RecipeTarget>,
    /// `false`: nobody can abort it while it runs (Goal 11, D122).
    pub interruptible: bool,
    /// It has an `on_abort`, its own or its file's; without one an abort
    /// halts it (D116).
    pub has_on_abort: bool,
    /// Its windows by name (Goal 13, D143): window `n` of
    /// [`Tree::window`] is `windows[n - 1]`.
    pub windows: Vec<String>,
}

/// What a client needs to know of one recipe parameter to show where a
/// tree reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamDescription {
    pub name: String,
    /// A `choice`'s options by name, in order; empty for other types.
    pub options: Vec<String>,
}

/// What a client needs to know about one owner. Sent once with the bus
/// description, in the order of [`Snapshot::owners`](crate::Snapshot).
#[derive(Clone, Debug, PartialEq)]
pub struct OwnerDescription {
    pub owner: Owner,
    /// `tool`, or the system's name.
    pub name: String,
    /// Declared states; a [`StateId`] is an index into it.
    pub states: Vec<String>,
    /// Declared settings by name; a [`SettingId`] is an index into it
    /// (Goal 13). Empty for the tool.
    pub settings: Vec<String>,
    /// A [`BehaviorId`] is an index into it.
    pub behaviors: Vec<BehaviorDescription>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settings_table_reads_what_it_holds_and_nothing_past_it() {
        let table = SettingsTable::new(&[20.0, 5e-5]).expect("fits");
        assert_eq!(table.len(), 2);
        assert_eq!(table.value(SettingId(1)), Some(5e-5));
        assert_eq!(table.value(SettingId(2)), None);
        assert!(SettingsTable::default().is_empty());
        assert_eq!(SettingsTable::default().value(SettingId(0)), None);
        assert!(SettingsTable::new(&[0.0; MAX_SETTINGS]).is_some());
        assert!(SettingsTable::new(&[0.0; MAX_SETTINGS + 1]).is_none());
    }
}
