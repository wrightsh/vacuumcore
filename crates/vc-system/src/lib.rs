//! An owner at run time (Goal 7, D74 to D76): a system or the tool, its
//! state, its behaviors, and the one it is running.
//!
//! A [`System`] is plain data and a `tick`, like a device. It reaches its
//! devices only through [`Devices`], so it is tested with no bus and no
//! cyclic task. The [`Tool`] is the same, over the systems: its trees run
//! system behaviors and read system states, and never name a device. Both
//! allocate when they are made and never after: `tick` and every command
//! obey the real-time rules.
//!
//! A behavior ends in one of three ways besides succeeding (Goal 11,
//! D116 to D118). An abort, a failure, a device fault, or a trip halts
//! its root and runs its `on_abort` tree, which brings the system to rest.
//! A `hold` node in the root catches a failure, a fault, or a trip
//! instead: it runs its `on_hold` and waits for a person's Retry or
//! Abort. A halt ends it where it is.
//!
//! A system behavior with a log shape is recorded while it runs (Goal 12,
//! D134): [`System::rows`] hands the task a row when one is due, after
//! the devices have stepped.
//!
//! A behavior, its `on_abort`, and its `on_hold` are sequencing for
//! equipment protection and process correctness. None is a safety
//! function.

#![forbid(unsafe_code)]

mod recording;
mod tool;

pub use tool::Tool;

use vc_api::behavior::{
    AbortCause, BehaviorId, Condition, EventKind, FailReason, Failure, HaltCause, HeldStatus, Leaf,
    MAX_BEHAVIORS, MAX_EVENTS_PER_CYCLE, Mode, NodeCommand, OwnerStatus, ParamId, RecipeKey,
    RecipeTable, RunStatus, SettingId, SettingsTable, StateId, Time, Tree, Value,
};
use vc_api::process_data::{FLAG_ON_HOLD, NO_STEP, Row, with_window};
use vc_api::{DeviceCommand, DeviceId, DeviceStatus, RejectReason, SignalId};
use vc_bt::{Caught, Kind, LeafTick, Leaves, NodeId, NodeStatus, RetryRefused, Run, Status};

use recording::{Now, Recording, Where, row_status};
use vc_device::{BusDuration, BusTime};

/// What became of a command a tree handed to a device, as the device loop
/// decided it later in the same cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// The device took it.
    Applied,
    /// An interlock or the device's state machine refused it. `interlock`
    /// is the blocking interlock's place among the device's.
    Rejected {
        reason: RejectReason,
        interlock: Option<u8>,
    },
}

/// A system's view of the devices and the bus. The cyclic task implements
/// it over its device table; tests implement it over a few variables.
pub trait Devices {
    /// The device's status as the last device step left it.
    fn status(&self, device: DeviceId) -> Option<DeviceStatus>;

    /// The level of a digital input, or `None` if it cannot be trusted.
    fn input(&self, signal: SignalId) -> Option<bool>;

    /// Hand `command` to the device as its command for this cycle. It
    /// goes through the device's interlocks and state machine like a
    /// person's. An error means it was not even handed over: the device
    /// already has a command waiting this cycle.
    fn command(&mut self, device: DeviceId, command: DeviceCommand) -> Result<(), RejectReason>;

    /// What became of the last command handed to the device; `None` until
    /// the device has stepped.
    fn taken(&self, device: DeviceId) -> Option<Taken>;

    /// A bit per interlock of the device that has sent its `on_lost`
    /// command (Goal 8), as
    /// [`InterlockStatus::tripped`](vc_api::InterlockStatus) has it.
    fn tripped(&self, device: DeviceId) -> u16;

    /// A bit per interlock of the device with an `on_lost` command whose
    /// conditions do not hold now (Goal 11). A Retry is refused while one
    /// that tripped in the run is set.
    fn trip_lost(&self, device: DeviceId) -> u16;
}

pub use vc_api::behavior::Behavior;

/// An owner's behaviors: a fixed number of slots, each empty or holding
/// one. A [`BehaviorId`] is a slot. What is in a slot changes only by a
/// swap, so nothing is allocated or freed after the owner is made.
#[derive(Clone, Debug)]
pub(crate) struct Slots {
    list: Box<[Option<Box<Behavior>>]>,
    /// Per slot, the load that last filled it; 0 since startup.
    versions: Box<[u32]>,
}

impl Slots {
    pub(crate) fn new(behaviors: Vec<Behavior>) -> Self {
        let mut list: Vec<Option<Box<Behavior>>> =
            behaviors.into_iter().map(Box::new).map(Some).collect();
        list.resize_with(MAX_BEHAVIORS.max(list.len()), || None);
        Slots {
            versions: vec![0; list.len()].into(),
            list: list.into(),
        }
    }

    pub(crate) fn get(&self, id: BehaviorId) -> Option<&Behavior> {
        self.list.get(usize::from(id.0))?.as_deref()
    }

    pub(crate) fn has_slot(&self, id: BehaviorId) -> bool {
        usize::from(id.0) < self.list.len()
    }

    pub(crate) fn version(&self, id: BehaviorId) -> u32 {
        self.versions.get(usize::from(id.0)).copied().unwrap_or(0)
    }

    /// Put `behavior` in the slot and leave what was there in its place.
    pub(crate) fn swap(
        &mut self,
        id: BehaviorId,
        behavior: &mut Option<Box<Behavior>>,
        version: u32,
    ) {
        let n = usize::from(id.0);
        if let (Some(slot), Some(v)) = (self.list.get_mut(n), self.versions.get_mut(n)) {
            std::mem::swap(slot, behavior);
            *v = version;
        }
    }
}

/// What an owner has to report, kept until the cyclic task takes it at
/// the end of the cycle. Its room is made once; more than fits is counted.
#[derive(Debug)]
pub(crate) struct Events {
    list: Vec<EventKind>,
    lost: u32,
}

impl Clone for Events {
    /// With the same room: a `Vec`'s own clone has only as much as it holds,
    /// and [`push`](Self::push) would count every event of the copy as lost.
    fn clone(&self) -> Self {
        let mut list = Vec::with_capacity(self.list.capacity());
        list.extend_from_slice(&self.list);
        Events {
            list,
            lost: self.lost,
        }
    }
}

impl Events {
    pub(crate) fn new() -> Self {
        Events {
            list: Vec::with_capacity(MAX_EVENTS_PER_CYCLE),
            lost: 0,
        }
    }

    /// Never allocates: the list does not grow past the room it was made
    /// with.
    pub(crate) fn push(&mut self, event: EventKind) {
        if self.list.len() < self.list.capacity() {
            self.list.push(event);
        } else {
            self.lost = self.lost.saturating_add(1);
        }
    }

    /// Hand every event to `take`, oldest first; how many were lost.
    pub(crate) fn drain(&mut self, take: impl FnMut(EventKind)) -> u32 {
        self.list.drain(..).for_each(take);
        std::mem::take(&mut self.lost)
    }
}

/// Set `state` to `to`, and report it if that changes it.
pub(crate) fn set_state(state: &mut Option<StateId>, to: Option<StateId>, events: &mut Events) {
    if *state != to {
        *state = to;
        events.push(EventKind::State(to));
    }
}

/// One declared system.
#[derive(Clone, Debug)]
pub struct System {
    /// The system's own devices.
    devices: Box<[DeviceId]>,
    /// Per device: it was in Fault at the last tick, to see it go there.
    faulted: Box<[bool]>,
    /// Per device: its tripped bits at the last tick, to see one set.
    tripped: Box<[u16]>,
    /// Per device: the interlocks that tripped during the run. A Retry
    /// waits for their conditions (D117); a device's own tripped bits are
    /// cleared by the next command it takes, such as `on_hold`'s.
    run_trips: Box<[u16]>,
    /// How many states it declares.
    states: u8,
    behaviors: Slots,
    /// The load that filled the slot of the behavior running or last run.
    run_version: u32,
    mode: Mode,
    state: Option<StateId>,
    status: RunStatus,
    /// The behavior that is running, or that ran last.
    behavior: Option<BehaviorId>,
    started: BusTime,
    halted_by: Option<HaltCause>,
    /// Why it failed: before its `on_abort`, for one that runs it.
    failure: Option<Failure>,
    /// Why its `on_abort` runs or ran.
    aborted_by: Option<AbortCause>,
    /// Where its `on_abort` failed.
    abort_failure: Option<Failure>,
    /// The `hold` node that caught something, while Held.
    held: Option<HeldStatus>,
    /// A Retry was answered this cycle: the child starts again on the next
    /// tick, after the devices have taken their Reset.
    retrying: bool,
    /// While Held, a trip of the run whose conditions are still lost, as
    /// of the last tick: for the screens and the gateway.
    retry_blocked: Option<(DeviceId, u8)>,
    /// A `run` node of the tool started the behavior that is running, or
    /// that ran last.
    from_tool: bool,
    /// How the last behavior the tool started here stands. A behavior a
    /// person starts afterwards does not change it.
    tool_run: RunStatus,
    run: Box<Run>,
    events: Events,
    /// The recipe slot (Goal 9, D98): the table a behavior that needs a
    /// recipe runs with. Swapped by a load, never while such a behavior
    /// runs.
    recipe: Option<Box<RecipeTable>>,
    /// Its settings (Goal 13): empty until a load gives them.
    settings: SettingsTable,
    /// The table the running or last behavior was started on.
    run_recipe: Option<RecipeKey>,
    /// The step running or run last, and how many there are.
    step: Option<u8>,
    steps: u8,
    /// Retries answered in the run (Goal 12): a row's `retries`.
    retries: u8,
    /// A behavior started since the last [`rows`](Self::rows).
    log_started: bool,
    /// Starts since the task started (Goal 12): the `run` of a `started`
    /// event and of the run's rows.
    runs: u32,
    /// The run being recorded (Goal 12).
    recording: Recording,
}

impl System {
    /// A system in Manual with its state `unknown`. Allocates; call it
    /// before the cyclic task starts.
    pub fn new(devices: &[DeviceId], states: usize, behaviors: Vec<Behavior>) -> Self {
        System {
            devices: devices.into(),
            faulted: vec![false; devices.len()].into(),
            tripped: vec![0; devices.len()].into(),
            run_trips: vec![0; devices.len()].into(),
            states: u8::try_from(states).unwrap_or(u8::MAX),
            behaviors: Slots::new(behaviors),
            run_version: 0,
            mode: Mode::Manual,
            state: None,
            status: RunStatus::Idle,
            behavior: None,
            started: BusTime(0),
            halted_by: None,
            failure: None,
            aborted_by: None,
            abort_failure: None,
            held: None,
            retrying: false,
            retry_blocked: None,
            from_tool: false,
            tool_run: RunStatus::Idle,
            run: Box::new(Run::new()),
            events: Events::new(),
            recipe: None,
            settings: SettingsTable::default(),
            run_recipe: None,
            step: None,
            steps: 0,
            retries: 0,
            log_started: false,
            runs: 0,
            recording: Recording::default(),
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// `None`: `unknown`.
    pub fn state(&self) -> Option<StateId> {
        self.state
    }

    pub fn run_status(&self) -> RunStatus {
        self.status
    }

    /// A behavior is running, held, or aborting
    /// ([`RunStatus::is_active`]).
    pub fn is_running(&self) -> bool {
        self.status.is_active()
    }

    /// Whether `behavior` is the one running, held, or aborting: an
    /// Abort, a Retry, or a Halt names it, and is refused for any other
    /// (Goal 11 step 11.13).
    pub fn is_running_behavior(&self, behavior: BehaviorId) -> bool {
        self.status.is_active() && self.behavior == Some(behavior)
    }

    /// The load that put in `behavior`'s slot what is there now; 0 since
    /// startup.
    pub fn version(&self, behavior: BehaviorId) -> u32 {
        self.behaviors.version(behavior)
    }

    /// Switch the mode (D75). To Manual is always accepted: it halts a
    /// running behavior and the state becomes `unknown`. To Behavior is
    /// refused while one of the system's devices has an interlock override
    /// on. Switching moves no device.
    pub fn set_mode(
        &mut self,
        mode: Mode,
        overridden: impl Fn(DeviceId) -> bool,
    ) -> Result<(), RejectReason> {
        match mode {
            Mode::Manual => {
                self.halt_now(HaltCause::Manual);
                self.switch_mode(Mode::Manual);
                set_state(&mut self.state, None, &mut self.events);
            }
            Mode::Behavior => {
                if self.devices.iter().any(|d| overridden(*d)) {
                    return Err(RejectReason::OverrideOn);
                }
                self.switch_mode(Mode::Behavior);
            }
        }
        Ok(())
    }

    fn switch_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.mode = mode;
            self.events.push(EventKind::Mode(mode));
        }
    }

    /// Hand what happened since the last call to `take`, oldest first;
    /// how many events did not fit and were lost. Call it once a cycle.
    pub fn drain_events(&mut self, take: impl FnMut(EventKind)) -> u32 {
        self.events.drain(take)
    }

    /// Start `behavior`. Refused in Manual, while another is running, held,
    /// or aborting, and
    /// for a behavior the system does not have. Its first tick is the next
    /// [`tick`](Self::tick). The state is not changed (D74). A behavior
    /// that needs a recipe is refused: see [`start_with`](Self::start_with).
    pub fn start(&mut self, behavior: BehaviorId, now: BusTime) -> Result<(), RejectReason> {
        self.begin(behavior, None, now, false)
    }

    /// [`start`](Self::start), on recipe `recipe` (Goal 9). A behavior that
    /// needs a recipe starts only if the slot holds that table, compiled
    /// for it and of its size; one that needs none ignores it.
    pub fn start_with(
        &mut self,
        behavior: BehaviorId,
        recipe: Option<RecipeKey>,
        now: BusTime,
    ) -> Result<(), RejectReason> {
        self.begin(behavior, recipe, now, false)
    }

    /// The slot may take a new table now: no behavior that needs a recipe
    /// is running, so no run's values change under it (D99).
    pub fn can_load_recipe(&self) -> bool {
        !(self.is_running() && self.current().is_some_and(|b| b.recipe.is_some()))
    }

    /// Put `table` in the recipe slot and leave what was there in its
    /// place, to be freed outside the real-time thread. Check
    /// [`can_load_recipe`](Self::can_load_recipe) first.
    pub fn load_recipe(&mut self, table: &mut Option<Box<RecipeTable>>) {
        std::mem::swap(&mut self.recipe, table);
    }

    /// Whether its settings may change: not while a behavior runs, holds,
    /// or aborts, so a value never changes under a run (Goal 13, D142).
    pub fn can_load_settings(&self) -> bool {
        !self.is_running()
    }

    /// Its settings from now on. Check
    /// [`can_load_settings`](Self::can_load_settings) first.
    pub fn load_settings(&mut self, table: &SettingsTable) {
        self.settings = *table;
    }

    /// Its settings as the task reads them.
    pub fn settings(&self) -> &SettingsTable {
        &self.settings
    }

    /// [`start`](Self::start), for a `run` node of the tool. How that
    /// behavior stands is then [`tool_run`](Self::tool_run).
    pub fn start_from_tool(
        &mut self,
        behavior: BehaviorId,
        recipe: Option<RecipeKey>,
        now: BusTime,
    ) -> Result<(), RejectReason> {
        self.begin(behavior, recipe, now, true)
    }

    /// Whether the slot holds table `key`, compiled for `behavior` as it
    /// is loaded now and of its size: what a start of it on `key` needs.
    /// A table compiled before the behavior was saved again is refused,
    /// even of the same size: the save may have changed what each value
    /// means or its limits (D99).
    pub fn has_recipe(&self, behavior: BehaviorId, key: RecipeKey) -> bool {
        let Some(Some(shape)) = self.behaviors.get(behavior).map(|b| b.recipe) else {
            return false;
        };
        let version = self.behaviors.version(behavior);
        self.recipe.as_deref().is_some_and(|t| {
            t.key == key && t.behavior == behavior && t.version == version && t.fits(shape)
        })
    }

    /// How the last behavior the tool started here stands: running, or how
    /// it ended.
    pub fn tool_run(&self) -> RunStatus {
        self.tool_run
    }

    /// The tool was halted: halt the behavior its `run` node started, if
    /// that is still the one running.
    pub fn halt_from_tool(&mut self) {
        if self.from_tool {
            self.halt_now(HaltCause::Parent);
        }
    }

    /// The tool was aborted, or its tree halted the `run` node: abort the
    /// behavior that node started, if it is still running (D121). One that
    /// cannot be interrupted runs on to its end, and the tool waits for it
    /// (D122); one already aborting goes on.
    pub fn abort_from_tool(&mut self) {
        if self.from_tool {
            let _ = self.abort(AbortCause::Tool);
        }
    }

    /// A behavior the tool started is running, held, or aborting.
    pub fn is_tool_running(&self) -> bool {
        self.from_tool && self.is_running()
    }

    /// A behavior the tool started is running and cannot be interrupted:
    /// an abort of the tool is refused (D122).
    pub fn tool_cannot_be_interrupted(&self) -> bool {
        self.from_tool
            && self.status == RunStatus::Running
            && self.current().is_some_and(|b| !b.interruptible)
    }

    fn begin(
        &mut self,
        behavior: BehaviorId,
        recipe: Option<RecipeKey>,
        now: BusTime,
        from_tool: bool,
    ) -> Result<(), RejectReason> {
        let Some(needs) = self.behaviors.get(behavior).map(|b| b.recipe) else {
            return Err(RejectReason::UnknownTarget);
        };
        if self.mode == Mode::Manual {
            return Err(RejectReason::SystemInManual);
        }
        if self.is_running() {
            return Err(RejectReason::Busy);
        }
        // A behavior that needs a recipe runs the table in the slot, and
        // only the one the start names (D99).
        let run_recipe = match needs {
            None => None,
            Some(_) => {
                let key = recipe.ok_or(RejectReason::NeedsRecipe)?;
                if !self.has_recipe(behavior, key) {
                    return Err(RejectReason::RecipeNotLoaded);
                }
                Some(key)
            }
        };
        self.run_recipe = run_recipe;
        self.step = None;
        self.steps = match run_recipe {
            Some(_) => self.recipe.as_deref().map_or(0, RecipeTable::steps),
            None => 0,
        };
        self.run.start();
        self.from_tool = from_tool;
        self.run_version = self.behaviors.version(behavior);
        self.set_status(RunStatus::Running);
        self.behavior = Some(behavior);
        self.started = now;
        self.halted_by = None;
        self.failure = None;
        self.aborted_by = None;
        self.abort_failure = None;
        self.held = None;
        self.retrying = false;
        self.retries = 0;
        self.log_started = true;
        self.runs = self.runs.wrapping_add(1).max(1);
        self.run_trips.iter_mut().for_each(|t| *t = 0);
        self.events.push(EventKind::Started {
            behavior,
            by_tool: from_tool,
            run: self.runs,
        });
        Ok(())
    }

    /// Halt the behavior where it is (D76): devices stay as they are, and
    /// the state becomes `unknown`. It ends a running, held, or aborting
    /// behavior alike: the way out of an `on_abort` that hangs. Refused
    /// when nothing runs.
    pub fn halt(&mut self, cause: HaltCause) -> Result<(), RejectReason> {
        if !self.is_running() {
            return Err(RejectReason::NotRunning);
        }
        self.halt_now(cause);
        Ok(())
    }

    /// Abort the behavior (D116): halt it and run its `on_abort`, or halt
    /// it if it has none. Refused when nothing runs, while `on_abort`
    /// already runs, and while a behavior marked `"interruptible": false`
    /// runs and is not Held (D122).
    pub fn abort(&mut self, cause: AbortCause) -> Result<(), RejectReason> {
        match self.status {
            RunStatus::Aborting => return Err(RejectReason::AlreadyAborting),
            RunStatus::Running if self.current().is_some_and(|b| !b.interruptible) => {
                return Err(RejectReason::NotInterruptible);
            }
            RunStatus::Running | RunStatus::Held => {}
            _ => return Err(RejectReason::NotRunning),
        }
        self.begin_abort(cause, None);
        Ok(())
    }

    /// Answer a hold with Retry (D118): Reset each device of the system in
    /// Fault, and run the held child again from the next tick. Refused
    /// when nothing is held, while `on_hold` runs, with no retries left,
    /// and while a trip of the system's devices has its conditions lost.
    /// No refusal counts as a retry.
    pub fn retry(&mut self, devices: &mut impl Devices) -> Result<(), RejectReason> {
        if self.status != RunStatus::Held {
            return Err(RejectReason::NotHeld);
        }
        if self.lost_trip(devices).is_some() {
            return Err(RejectReason::TripLost);
        }
        let behavior = self
            .behavior
            .and_then(|b| self.behaviors.get(b))
            .ok_or(RejectReason::NotHeld)?;
        let held = self.run.held(&behavior.tree);
        let max_retries = held
            .and_then(|h| behavior.tree.node(h.node))
            .map_or(0, |n| match n.kind {
                Kind::Hold { max_retries } => max_retries,
                _ => 0,
            });
        self.run
            .retry(&behavior.tree)
            .map_err(|refused| match refused {
                RetryRefused::NotHeld => RejectReason::NotHeld,
                RetryRefused::StillHolding => RejectReason::StillHolding,
                RetryRefused::NoRetriesLeft => RejectReason::NoRetriesLeft,
            })?;
        for device in self.devices.iter() {
            let status = devices.status(*device);
            let reset =
                status.is_some_and(|s| s.is_fault() && s.refusal(DeviceCommand::Reset).is_none());
            if reset {
                // One already commanded this cycle is left in Fault: the
                // child's command to it then fails, and that holds again.
                let _ = devices.command(*device, DeviceCommand::Reset);
            }
        }
        self.retrying = true;
        self.retries = self.retries.saturating_add(1);
        self.held = None;
        self.set_status(RunStatus::Running);
        if let (Some(behavior), Some(held)) = (self.behavior, held) {
            // Accepted, so at least one was left.
            self.events.push(EventKind::Retried {
                behavior,
                node: held.node.0,
                retry: max_retries.saturating_sub(held.retries_left) + 1,
                max_retries,
            });
        }
        Ok(())
    }

    /// The first trip of the run whose conditions are lost now, as its
    /// device and its place among the device's interlocks.
    fn lost_trip(&self, devices: &impl Devices) -> Option<(DeviceId, u8)> {
        self.devices
            .iter()
            .zip(self.run_trips.iter())
            .find_map(|(d, trips)| {
                let lost = devices.trip_lost(*d) & trips;
                // At most 16 interlocks, so it fits.
                (lost != 0).then(|| (*d, lost.trailing_zeros() as u8))
            })
    }

    /// All off, or a lost bus: any behavior is halted, the system goes to
    /// Manual, and its state becomes `unknown`. No `on_abort` runs: every
    /// output is off already. Nothing restarts.
    pub fn release(&mut self, cause: HaltCause) {
        self.halt_now(cause);
        self.switch_mode(Mode::Manual);
        set_state(&mut self.state, None, &mut self.events);
    }

    /// Halt the behavior, if one runs, and forget what it claimed.
    fn halt_now(&mut self, cause: HaltCause) {
        if !self.is_running() {
            return;
        }
        if let Some(behavior) = self.behavior.and_then(|b| self.behaviors.get(b)) {
            // A halted `command` node sends nothing and leaves its devices
            // as they are, so the halt needs nothing from the devices.
            self.run.halt(&behavior.tree, &mut Halting);
        }
        set_state(&mut self.state, None, &mut self.events);
        self.held = None;
        self.set_status(RunStatus::Halted);
        self.halted_by = Some(cause);
        if let Some(behavior) = self.behavior {
            self.events.push(EventKind::Halted { behavior, cause });
        }
    }

    /// Halt the root, or the held `hold` node, and run `on_abort` from the
    /// next tick. Without one, an abort halts and anything else fails.
    fn begin_abort(&mut self, cause: AbortCause, failure: Option<Failure>) {
        let Some(behavior) = self.behavior.and_then(|b| self.behaviors.get(b)) else {
            return;
        };
        let on_abort = behavior.tree.on_abort();
        if on_abort.is_none() && cause.is_asked() {
            self.halt_now(HaltCause::Abort);
            return;
        }
        self.run.halt(&behavior.tree, &mut Halting);
        set_state(&mut self.state, None, &mut self.events);
        self.held = None;
        self.failure = failure;
        let Some(root) = on_abort else {
            self.fail(failure.unwrap_or(Failure {
                node: 0,
                reason: FailReason::Node,
            }));
            return;
        };
        self.run.start_at(&behavior.tree, root);
        self.aborted_by = Some(cause);
        self.set_status(RunStatus::Aborting);
        if let Some(behavior) = self.behavior {
            self.events.push(EventKind::Aborting {
                behavior,
                cause,
                failure,
            });
        }
    }

    /// `on_abort` succeeded: Aborted after an abort, Failed otherwise.
    fn end_abort(&mut self) {
        let Some(behavior) = self.behavior else {
            return;
        };
        match (self.aborted_by, self.failure) {
            (Some(cause), _) if cause.is_asked() => {
                self.set_status(RunStatus::Aborted);
                self.events.push(EventKind::Aborted { behavior });
            }
            (_, failure) => {
                let failure = failure.unwrap_or(Failure {
                    node: 0,
                    reason: FailReason::Node,
                });
                self.set_status(RunStatus::Failed);
                self.events.push(EventKind::Failed { behavior, failure });
            }
        }
    }

    fn current(&self) -> Option<&Behavior> {
        self.behaviors.get(self.behavior?)
    }

    /// Forget the state if one of the devices has newly gone to Fault or been
    /// moved by an interlock: the tool, which ticks first, must not read it
    /// (D238). [`tick`](Self::tick) sees the same event and reacts to it.
    /// Call it every cycle before the tool ticks.
    pub fn withdraw(&mut self, devices: &impl Devices) {
        let events = self.devices.iter().zip(&self.faulted).zip(&self.tripped);
        let mut new = events.map(|((device, faulted), tripped)| {
            let fault = devices.status(*device).is_some_and(|s| s.is_fault());
            (fault && !faulted) || devices.tripped(*device) & !tripped != 0
        });
        if new.any(|new| new) {
            set_state(&mut self.state, None, &mut self.events);
        }
    }

    /// One cycle: see which devices have gone to Fault or been moved by
    /// an interlock, then tick the running behavior. Call it every cycle, running or not, after the
    /// devices have taken their inputs and before they take commands.
    pub fn tick(&mut self, now: BusTime, devices: &mut impl Devices) {
        // A device going to Fault makes the state `unknown`, whether or
        // not a behavior is running (D74), and fails the behavior unless
        // it is marked to ignore that (D76). One already in Fault when a
        // behavior starts fails nothing.
        let mut fault = None;
        for (device, was) in self.devices.iter().zip(self.faulted.iter_mut()) {
            let is = devices.status(*device).is_some_and(|s| s.is_fault());
            if is && !*was {
                fault = fault.or(Some(*device));
            }
            *was = is;
        }
        // So does an interlock moving a device (D94): the device is no
        // longer where the behavior, or the state, says it is. There is
        // no ignoring this one. A trip seen before the behavior started
        // fails nothing.
        let mut trip = None;
        let running = self.is_running();
        for ((device, was), trips) in self
            .devices
            .iter()
            .zip(self.tripped.iter_mut())
            .zip(self.run_trips.iter_mut())
        {
            let is = devices.tripped(*device);
            let new = is & !*was;
            if new != 0 {
                trip = trip.or(Some((*device, new.trailing_zeros() as u8)));
                if running {
                    *trips |= new;
                }
            }
            *was = is;
        }
        if fault.is_some() || trip.is_some() {
            set_state(&mut self.state, None, &mut self.events);
        }
        // Seen together, the fault is the reason given, unless the
        // behavior ignores faults; the trip then still counts.
        let ignore = self.current().is_some_and(|b| b.ignore_device_faults);
        let fault = fault
            .filter(|_| !ignore)
            .map(|device| FailReason::DeviceFault { device });
        let trip = trip.map(|(device, interlock)| FailReason::Tripped { device, interlock });
        // Only the root reacts. `on_hold` and `on_abort` run as `ignore`
        // does, and a fault while Held changes nothing (D118). The running
        // `hold` node catches it; with none, `on_abort` runs (D117).
        if self.status == RunStatus::Running
            && let Some(reason) = fault.or(trip)
        {
            let Some(behavior) = self.behavior.and_then(|b| self.behaviors.get(b)) else {
                return;
            };
            match self.run.catch(&behavior.tree, &mut Halting) {
                Caught::Holding(node) => {
                    let held = held_status(
                        &self.run,
                        &behavior.tree,
                        node,
                        Failure {
                            node: node.0,
                            reason,
                        },
                    );
                    self.hold(held, false);
                }
                Caught::AlreadyHeld(_) | Caught::NoHold => {
                    let cause = match reason {
                        FailReason::DeviceFault { .. } => AbortCause::DeviceFault,
                        _ => AbortCause::Trip,
                    };
                    self.begin_abort(cause, Some(Failure { node: 0, reason }));
                    return;
                }
            }
        }
        self.retry_blocked = match self.status {
            RunStatus::Held => self.lost_trip(devices),
            _ => None,
        };
        if !self.is_running() {
            return;
        }
        // The devices take their Reset in this cycle; the child starts in
        // the next.
        if std::mem::take(&mut self.retrying) {
            return;
        }
        let Some(behavior) = self.behavior.and_then(|b| self.behaviors.get(b)) else {
            return;
        };
        let mut leaves = SystemLeaves {
            devices,
            tree: &behavior.tree,
            states: self.states,
            state: &mut self.state,
            events: &mut self.events,
            behavior: self.behavior.unwrap_or(BehaviorId(0)),
            failure: None,
            last_set: None,
            // Only a run started on the table reads it.
            recipe: self.recipe.as_deref().filter(|_| self.run_recipe.is_some()),
            settings: &self.settings,
            step: &mut self.step,
        };
        let status = self.run.tick(&behavior.tree, &mut leaves, now);
        let (reported, last_set) = (leaves.failure, leaves.last_set);
        match (self.status, status) {
            (_, Status::Running) => {
                let Some(now_held) = self.run.held(&behavior.tree) else {
                    return;
                };
                if self.status == RunStatus::Running {
                    // The child failed, and the `hold` node caught it.
                    let failure = failure_at(now_held.failed_at, &behavior.tree, reported);
                    let held = held_status(&self.run, &behavior.tree, now_held.node, failure);
                    let set_by_on_hold = set_in_on_hold(&behavior.tree, now_held.node, last_set);
                    self.hold(held, set_by_on_hold);
                } else if let Some(held) = &mut self.held {
                    held.waiting = now_held.waiting;
                }
            }
            (RunStatus::Aborting, Status::Success) => self.end_abort(),
            (RunStatus::Aborting, Status::Failure) => {
                // `on_abort` failed: the state it set does not stand.
                let failure = failure_of(&self.run, &behavior.tree, reported);
                set_state(&mut self.state, None, &mut self.events);
                self.abort_failure = Some(failure);
                self.set_status(RunStatus::Failed);
                if let Some(behavior) = self.behavior {
                    self.events
                        .push(EventKind::AbortFailed { behavior, failure });
                }
            }
            (_, Status::Success) => {
                self.set_status(RunStatus::Succeeded);
                if let Some(behavior) = self.behavior {
                    self.events.push(EventKind::Succeeded { behavior });
                }
            }
            // The root failed, or an `on_hold` did.
            (_, Status::Failure) => {
                let failure = failure_of(&self.run, &behavior.tree, reported);
                self.begin_abort(AbortCause::Failure, Some(failure));
            }
        }
    }

    /// A `hold` node caught something: the state becomes `unknown`, as for
    /// any failure, and the system is Held. `on_hold` starts in the tick
    /// a child fails in, and a state it has set already stands.
    fn hold(&mut self, held: HeldStatus, set_by_on_hold: bool) {
        if !set_by_on_hold {
            set_state(&mut self.state, None, &mut self.events);
        }
        self.held = Some(held);
        self.set_status(RunStatus::Held);
        if let Some(behavior) = self.behavior {
            self.events.push(EventKind::Held {
                behavior,
                held,
                step: self.step,
            });
        }
    }

    fn set_status(&mut self, status: RunStatus) {
        self.status = status;
        if self.from_tool {
            self.tool_run = status;
        }
    }

    fn fail(&mut self, failure: Failure) {
        set_state(&mut self.state, None, &mut self.events);
        self.set_status(RunStatus::Failed);
        self.failure = Some(failure);
        if let Some(behavior) = self.behavior {
            self.events.push(EventKind::Failed { behavior, failure });
        }
    }

    /// Process data (Goal 12, D134): after the devices have stepped this
    /// cycle, hand `send` the rows of the run's log that are due, reading
    /// each entry through `status`. `system` is this system's place among
    /// the device file's systems. A row's `run` is the run's `started`
    /// event's. Call it once a cycle, running or not. Nothing is sent for
    /// a behavior with no log. Never allocates.
    pub fn rows(
        &mut self,
        now: BusTime,
        system: u16,
        status: impl Fn(DeviceId) -> Option<DeviceStatus>,
        mut send: impl FnMut(Row),
    ) {
        if std::mem::take(&mut self.log_started) {
            // A run still recorded was halted in this cycle before this
            // one started: its last row first.
            let ended = Now {
                now,
                at: None,
                counted_ms: 0,
            };
            self.recording.cycle(system, ended, &status, &mut send);
            if let (Some(behavior), Some(spec)) =
                (self.behavior, self.current().and_then(|b| b.log))
            {
                self.recording
                    .begin(spec, behavior, self.runs, self.started);
            }
        }
        if !self.recording.is_recording() {
            return;
        }
        let held_in_on_hold =
            self.status == RunStatus::Held && self.held.is_some_and(|h| !h.waiting);
        // The window of the wait that runs (Goal 13, D143): part of what
        // makes a row an edge, so a window's first and last rows are exact.
        let window = self.current().map_or(0, |b| self.run.window(&b.tree));
        let on_hold = if held_in_on_hold { FLAG_ON_HOLD } else { 0 };
        let at = row_status(self.status).map(|status| Where {
            step: self.log_step(),
            status,
            retries: self.retries,
            flags: with_window(on_hold, window),
        });
        let counted = self.run.counted().as_nanos() / 1_000_000;
        let now = Now {
            now,
            at,
            counted_ms: u32::try_from(counted).unwrap_or(u32::MAX),
        };
        self.recording.cycle(system, now, &status, &mut send);
    }

    /// The step a row records: the running one while the `steps` node
    /// runs, and [`NO_STEP`] before, after, and in `on_abort`.
    fn log_step(&self) -> u8 {
        let Some(behavior) = self.current() else {
            return NO_STEP;
        };
        let statuses = self.run.statuses();
        let in_steps = behavior
            .tree
            .nodes()
            .iter()
            .zip(statuses.iter())
            .any(|(node, status)| {
                matches!(node.kind, Kind::Steps) && *status == NodeStatus::Running
            });
        match (in_steps, self.step) {
            (true, Some(step)) => step,
            _ => NO_STEP,
        }
    }

    /// Write this system's part of the snapshot.
    pub fn fill(&self, status: &mut OwnerStatus) {
        status.mode = self.mode;
        status.state = self.state;
        status.run = self.status;
        status.behavior = self.behavior;
        status.started = self.started;
        status.halted_by = self.halted_by;
        status.failure = self.failure;
        status.aborted_by = self.aborted_by;
        status.abort_failure = self.abort_failure;
        status.held = self.held;
        status.counted = self.run.counted();
        status.retry_blocked = self.retry_blocked;
        status.from_tool = self.from_tool;
        status.recipe = self.run_recipe;
        status.step = self.step;
        status.steps = self.steps;
        status.version = self.run_version;
        status.nodes = *self.run.statuses();
        status.node_started = *self.run.starts();
    }

    /// Whether a load may change slot `slot` now, and the list of states
    /// if `states`: not the slot of the behavior that is running, and for
    /// the states, nothing running at all.
    pub fn can_load(&self, slot: BehaviorId, states: bool) -> bool {
        self.behaviors.has_slot(slot)
            && !(self.is_running() && (states || self.behavior == Some(slot)))
    }

    /// Put `behavior` in `slot` and leave what was there in its place, to
    /// be freed outside the real-time thread. Check
    /// [`can_load`](Self::can_load) first.
    pub fn load(&mut self, slot: BehaviorId, behavior: &mut Option<Box<Behavior>>, version: u32) {
        self.behaviors.swap(slot, behavior, version);
    }

    /// The list of states changed: there are now `states`, and the state
    /// is `unknown`, since a number no longer means what it did.
    pub fn set_states(&mut self, states: u8) {
        self.states = states;
        set_state(&mut self.state, None, &mut self.events);
    }
}

/// Where and why a tree failed in the tick just made. Where is the
/// engine's to say; why is the leaf's, if the failure came from one of
/// ours.
pub(crate) fn failure_of(run: &Run, tree: &Tree, reported: Option<Failure>) -> Failure {
    failure_at(run.failed_at(), tree, reported)
}

/// Where and why, for a failure the engine places at `at`.
pub(crate) fn failure_at(at: Option<NodeId>, tree: &Tree, reported: Option<Failure>) -> Failure {
    let node = at.map_or(0, |n| n.0);
    let timed_out = matches!(
        tree.node(NodeId(node)).map(|n| n.kind),
        Some(Kind::WaitUntil { .. })
    );
    let reason = match reported {
        Some(failure) if failure.node == node => failure.reason,
        _ if timed_out => FailReason::TimedOut,
        _ => FailReason::Node,
    };
    Failure { node, reason }
}

/// How `hold` node `node` stands, having caught `failure`.
pub(crate) fn held_status(run: &Run, tree: &Tree, node: NodeId, failure: Failure) -> HeldStatus {
    let max_retries = match tree.node(node).map(|n| n.kind) {
        Some(Kind::Hold { max_retries }) => max_retries,
        _ => 0,
    };
    let held = run.held(tree);
    // The step's time: what its child's counting waits have counted.
    let counted = tree
        .hold_parts(node)
        .map(|(child, _)| {
            (child.index()..tree.len())
                .map(|n| NodeId(n as u16))
                .take_while(|n| tree.contains(child, *n))
                .filter(|n| matches!(tree.node(*n).map(|k| k.kind), Some(Kind::WaitWhile { .. })))
                .map(|n| run.waited(n))
                .max()
                .unwrap_or_default()
        })
        .unwrap_or_default();
    HeldStatus {
        node: node.0,
        failure,
        waiting: held.is_some_and(|h| h.waiting),
        retries_left: held.map_or(max_retries, |h| h.retries_left),
        max_retries,
        counted,
    }
}

/// Whether the `set_state` node `last_set`, the last one ticked, is in the
/// `on_hold` of `hold` node `hold`.
pub(crate) fn set_in_on_hold(tree: &Tree, hold: NodeId, last_set: Option<NodeId>) -> bool {
    match (tree.hold_parts(hold), last_set) {
        (Some((_, on_hold)), Some(node)) => tree.contains(on_hold, node),
        _ => false,
    }
}

/// Whether `node` is in the `on_abort` tree or in an `on_hold`: a tree
/// that brings things to rest, where a device in Fault is passed over
/// (D118).
fn in_rest(tree: &Tree, node: NodeId) -> bool {
    if tree.on_abort().is_some_and(|root| node >= root) {
        return true;
    }
    (0..tree.len()).any(|n| {
        tree.hold_parts(NodeId(n as u16))
            .is_some_and(|(_, on_hold)| tree.contains(on_hold, node))
    })
}

/// The leaves of a halt: a halted node of ours does nothing.
struct Halting;

impl Leaves<Leaf, Condition> for Halting {
    fn holds(&mut self, _: &Condition) -> bool {
        false
    }

    fn tick(&mut self, _: NodeId, _: &Leaf, _: LeafTick) -> Status {
        Status::Failure
    }

    fn halt(&mut self, _: NodeId, _: &Leaf) {}
}

/// A system tree's leaves and conditions, for one tick.
struct SystemLeaves<'a, D> {
    devices: &'a mut D,
    /// The tree being ticked, to tell `on_abort` and `on_hold` apart.
    tree: &'a Tree,
    states: u8,
    state: &'a mut Option<StateId>,
    events: &'a mut Events,
    /// The behavior being ticked, for its events.
    behavior: BehaviorId,
    /// Why a leaf failed in this tick, with its node.
    failure: Option<Failure>,
    /// The last `set_state` node ticked in this tick.
    last_set: Option<NodeId>,
    /// The recipe the behavior runs with; `None` for one that takes none.
    recipe: Option<&'a RecipeTable>,
    /// The system's settings (Goal 13).
    settings: &'a SettingsTable,
    /// The step being run.
    step: &'a mut Option<u8>,
}

impl<D: Devices> SystemLeaves<'_, D> {
    /// Report what `device` made of a command of node `node`.
    fn sent(
        &mut self,
        node: NodeId,
        device: DeviceId,
        command: DeviceCommand,
        rejected: Option<(RejectReason, Option<u8>)>,
    ) {
        self.events.push(EventKind::Command {
            behavior: self.behavior,
            node: node.0,
            device,
            command,
            rejected,
        });
    }

    /// A command of a node in `on_abort` or `on_hold` (`rest`) to a device
    /// in Fault: not sent, and not waited for.
    fn passed(&self, rest: bool, c: &NodeCommand) -> bool {
        rest && self.devices.status(c.device).is_some_and(|s| s.is_fault())
    }

    fn fail(&mut self, node: NodeId, reason: FailReason) -> Status {
        self.failure = Some(Failure {
            node: node.0,
            reason,
        });
        Status::Failure
    }

    /// A `float` parameter's value, or a `choice`'s option, as of the
    /// step being run. `None`: there is no value to read, and what needs
    /// it fails or does not hold.
    fn param(&self, param: ParamId) -> Option<f32> {
        let v = self.recipe?.value(param, self.step.unwrap_or(0))?;
        Some(v as f32).filter(|v| v.is_finite())
    }

    /// A `float` setting's value (Goal 13, D141). `None` for one the
    /// table does not have: what needs it fails or does not hold.
    fn setting(&self, setting: SettingId) -> Option<f32> {
        let v = self.settings.value(setting)?;
        Some(v as f32).filter(|v| v.is_finite())
    }

    /// A threshold or a command's value: written, a parameter's, or a
    /// setting's.
    fn value(&self, value: Value) -> Option<f32> {
        match value {
            Value::Fixed(v) => Some(v),
            Value::Param(param) => self.param(param),
            Value::Setting(setting) => self.setting(setting),
        }
    }

    /// The command `c` sends: with its parameter's or setting's value, if
    /// it has one.
    fn command_of(&self, c: &NodeCommand) -> DeviceCommand {
        let value = match (c.param, c.setting) {
            (Some(p), _) => self.param(p),
            (None, Some(s)) => self.setting(s),
            (None, None) => None,
        };
        match value {
            Some(v) => c.command.with_value(v),
            None => c.command,
        }
    }

    /// A timeout: written, a parameter's, or a setting's.
    fn timeout(&mut self, time: Time) -> Option<BusDuration> {
        match time {
            Time::Fixed(duration) => Some(duration),
            Time::Param(param) => self.time(param),
            Time::Setting(setting) => self.setting_time(setting),
        }
    }
}

impl<D: Devices> Leaves<Leaf, Condition> for SystemLeaves<'_, D> {
    fn holds(&mut self, condition: &Condition) -> bool {
        match *condition {
            Condition::State { device, state } => self
                .devices
                .status(device)
                .is_some_and(|status| state.holds(&status)),
            Condition::Threshold {
                device,
                above,
                below,
            } => {
                // A threshold with no value to read: the condition is not
                // positively true (D65).
                let side = |v: Option<Value>| v.map(|v| self.value(v));
                let (above, below) = (side(above), side(below));
                if above == Some(None) || below == Some(None) {
                    return false;
                }
                self.devices
                    .status(device)
                    .is_some_and(|s| s.within(above.flatten(), below.flatten()))
            }
            Condition::Position { device, position } => self
                .devices
                .status(device)
                .is_some_and(|s| s.at_pocket(position)),
            Condition::Signal { signal, on } => self.devices.input(signal) == Some(on),
            Condition::Param { param, is } => self.param(param) == Some(f32::from(is)),
            // A system reads devices and signals, never another system.
            Condition::SystemState { .. } => false,
        }
    }

    fn tick(&mut self, node: NodeId, leaf: &Leaf, at: LeafTick) -> Status {
        match leaf {
            Leaf::SetState(state) => {
                if state.0 >= self.states {
                    return self.fail(node, FailReason::Node);
                }
                set_state(self.state, Some(*state), self.events);
                self.last_set = Some(node);
                Status::Success
            }
            Leaf::Command { timeout, .. } => {
                let timeout = match timeout.map(|t| self.timeout(t)) {
                    Some(None) => return self.fail(node, FailReason::Node),
                    t => t.flatten(),
                };
                // In `on_abort` and `on_hold`, a device in Fault is passed
                // over, its `until` with it: its own `on_fault` has acted
                // (D118).
                let rest = in_rest(self.tree, node);
                if at.is_first() {
                    // A value that cannot be read: nothing is sent.
                    if leaf
                        .commands()
                        .any(|c| c.param.is_some_and(|p| self.param(p).is_none()))
                    {
                        return self.fail(node, FailReason::Node);
                    }
                    // Every command is handed over in this one cycle. One
                    // that cannot be fails the node; the others have been
                    // taken and are not undone (D73).
                    let mut refused = None;
                    for c in leaf.commands() {
                        if self.passed(rest, c) {
                            continue;
                        }
                        let command = self.command_of(c);
                        if let Err(reason) = self.devices.command(c.device, command) {
                            self.sent(node, c.device, command, Some((reason, None)));
                            refused = refused.or(Some((c.device, reason)));
                        }
                    }
                    return match refused {
                        Some((device, reason)) => {
                            let reason = FailReason::Rejected {
                                device,
                                reason,
                                interlock: None,
                            };
                            self.fail(node, reason)
                        }
                        None => Status::Running,
                    };
                }
                if at.ticks == 1 {
                    // The devices have stepped since: what did they say?
                    // Every command is reported; the first refusal fails
                    // the node.
                    let mut refused = None;
                    for c in leaf.commands() {
                        if self.passed(rest, c) {
                            continue;
                        }
                        let command = self.command_of(c);
                        match self.devices.taken(c.device) {
                            Some(Taken::Applied) => self.sent(node, c.device, command, None),
                            Some(Taken::Rejected { reason, interlock }) => {
                                self.sent(node, c.device, command, Some((reason, interlock)));
                                refused = refused.or(Some(FailReason::Rejected {
                                    device: c.device,
                                    reason,
                                    interlock,
                                }));
                            }
                            None => {}
                        }
                    }
                    if let Some(reason) = refused {
                        return self.fail(node, reason);
                    }
                }
                let mut settled = true;
                for c in leaf.commands() {
                    if self.passed(rest, c) {
                        continue;
                    }
                    let status = self.devices.status(c.device);
                    if status.is_some_and(|s| s.is_fault()) {
                        let reason = FailReason::DeviceFault { device: c.device };
                        return self.fail(node, reason);
                    }
                    if let Some(until) = c.until {
                        settled &= status.is_some_and(|s| until.holds(&s));
                    }
                }
                if settled {
                    Status::Success
                } else if timeout.is_some_and(|t| at.now.since(at.started) >= t) {
                    self.fail(node, FailReason::TimedOut)
                } else {
                    Status::Running
                }
            }
            // Only the tool runs behaviors; a system file cannot have one.
            Leaf::Run { .. } => self.fail(node, FailReason::Node),
        }
    }

    fn halt(&mut self, _: NodeId, _: &Leaf) {}

    /// A `time` parameter: milliseconds in the table.
    fn time(&mut self, param: ParamId) -> Option<BusDuration> {
        let ms = self.recipe?.value(param, self.step.unwrap_or(0))?;
        (ms.is_finite() && ms >= 0.0).then(|| BusDuration::from_millis(ms as u64))
    }

    /// A `time` setting (Goal 13, D141): milliseconds in the table.
    fn setting_time(&mut self, setting: SettingId) -> Option<BusDuration> {
        let ms = self.settings.value(setting)?;
        (ms.is_finite() && ms >= 0.0).then(|| BusDuration::from_millis(ms as u64))
    }

    fn steps(&mut self) -> Option<u8> {
        self.recipe.map(RecipeTable::steps)
    }

    /// A step begins: its values are read from now on, and it is reported.
    fn step(&mut self, step: u8) {
        *self.step = Some(step);
        self.events.push(EventKind::Step {
            behavior: self.behavior,
            step,
            of: self.recipe.map_or(0, RecipeTable::steps),
        });
    }
}
