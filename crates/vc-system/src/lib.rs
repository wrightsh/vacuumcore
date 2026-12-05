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
//! A behavior is sequencing for equipment protection and process
//! correctness. It is not a safety function.

#![forbid(unsafe_code)]

mod tool;

pub use tool::Tool;

use vc_api::behavior::{
    BehaviorId, Condition, EventKind, FailReason, Failure, Leaf, MAX_BEHAVIORS,
    MAX_EVENTS_PER_CYCLE, Mode, NodeCommand, OwnerStatus, ParamId, RecipeKey, RecipeTable,
    RunStatus, StateId, StopCause, Time, Tree, Value,
};
use vc_api::interlock::pressure_holds;
use vc_api::{DeviceCommand, DeviceId, DeviceStatus, RejectReason, SignalId};
use vc_bt::{Kind, LeafTick, Leaves, NodeId, Run, Status};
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
}

pub use vc_api::behavior::Behavior;

/// An owner's behaviors: a fixed number of slots, each empty or holding
/// one. A [`BehaviorId`] is a slot. What is in a slot changes only by a
/// swap, so nothing is allocated or freed after the owner is made.
#[derive(Debug)]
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
#[derive(Debug)]
pub struct System {
    /// The system's own devices.
    devices: Box<[DeviceId]>,
    /// Per device: it was in Fault at the last tick, to see it go there.
    faulted: Box<[bool]>,
    /// Per device: its tripped bits at the last tick, to see one set.
    tripped: Box<[u16]>,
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
    stopped_by: Option<StopCause>,
    failure: Option<Failure>,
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
    /// The table the running or last behavior was started on.
    run_recipe: Option<RecipeKey>,
    /// The step running or run last, and how many there are.
    step: Option<u8>,
    steps: u8,
}

impl System {
    /// A system in Manual with its state `unknown`. Allocates; call it
    /// before the cyclic task starts.
    pub fn new(devices: &[DeviceId], states: usize, behaviors: Vec<Behavior>) -> Self {
        System {
            devices: devices.into(),
            faulted: vec![false; devices.len()].into(),
            tripped: vec![0; devices.len()].into(),
            states: u8::try_from(states).unwrap_or(u8::MAX),
            behaviors: Slots::new(behaviors),
            run_version: 0,
            mode: Mode::Manual,
            state: None,
            status: RunStatus::Idle,
            behavior: None,
            started: BusTime(0),
            stopped_by: None,
            failure: None,
            from_tool: false,
            tool_run: RunStatus::Idle,
            run: Box::new(Run::new()),
            events: Events::new(),
            recipe: None,
            run_recipe: None,
            step: None,
            steps: 0,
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

    pub fn is_running(&self) -> bool {
        self.status == RunStatus::Running
    }

    /// Switch the mode (D75). To Manual is always accepted: it stops a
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
                self.halt(StopCause::Manual);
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

    /// Start `behavior`. Refused in Manual, while another is running, and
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

    /// The tool's `run` node was halted: stop the behavior it started, if
    /// that is still the one running.
    pub fn stop_from_tool(&mut self) {
        if self.from_tool {
            self.halt(StopCause::Parent);
        }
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
        self.stopped_by = None;
        self.failure = None;
        self.events.push(EventKind::Started {
            behavior,
            by_tool: from_tool,
        });
        Ok(())
    }

    /// Stop the running behavior where it is (D76): devices stay as they
    /// are, and the state becomes `unknown`. Refused when nothing runs.
    pub fn stop(&mut self, cause: StopCause) -> Result<(), RejectReason> {
        if !self.is_running() {
            return Err(RejectReason::NotRunning);
        }
        self.halt(cause);
        Ok(())
    }

    /// All off, or a lost bus: any behavior stops, the system goes to
    /// Manual, and its state becomes `unknown`. Nothing restarts.
    pub fn release(&mut self, cause: StopCause) {
        self.halt(cause);
        self.switch_mode(Mode::Manual);
        set_state(&mut self.state, None, &mut self.events);
    }

    /// Halt the running behavior, if any, and forget what it claimed.
    fn halt(&mut self, cause: StopCause) {
        if !self.is_running() {
            return;
        }
        if let Some(behavior) = self.behavior.and_then(|b| self.behaviors.get(b)) {
            // A halted `command` node sends nothing and leaves its devices
            // as they are, so the halt needs nothing from the devices.
            self.run.halt(&behavior.tree, &mut Halting);
        }
        set_state(&mut self.state, None, &mut self.events);
        self.set_status(RunStatus::Stopped);
        self.stopped_by = Some(cause);
        if let Some(behavior) = self.behavior {
            self.events.push(EventKind::Stopped { behavior, cause });
        }
    }

    fn current(&self) -> Option<&Behavior> {
        self.behaviors.get(self.behavior?)
    }

    /// One cycle: see which devices have gone to Fault or been moved by
    /// an interlock, then tick the running behavior. Call it every cycle, running or not, before the
    /// devices step.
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
        for (device, was) in self.devices.iter().zip(self.tripped.iter_mut()) {
            let is = devices.tripped(*device);
            let new = is & !*was;
            if new != 0 {
                trip = trip.or(Some((*device, new.trailing_zeros() as u8)));
            }
            *was = is;
        }
        if fault.is_some() || trip.is_some() {
            set_state(&mut self.state, None, &mut self.events);
        }
        // Seen together, the fault is the reason given, unless the
        // behavior ignores faults; the trip then still fails it.
        let ignore = self.current().is_some_and(|b| b.ignore_device_faults);
        let fault = fault
            .filter(|_| !ignore)
            .map(|device| FailReason::DeviceFault { device });
        let trip = trip.map(|(device, interlock)| FailReason::Tripped { device, interlock });
        if self.is_running()
            && let Some(reason) = fault.or(trip)
        {
            if let Some(behavior) = self.behavior.and_then(|b| self.behaviors.get(b)) {
                self.run.halt(&behavior.tree, &mut Halting);
            }
            self.fail(Failure { node: 0, reason });
            return;
        }
        if !self.is_running() {
            return;
        }
        let Some(behavior) = self.behavior.and_then(|b| self.behaviors.get(b)) else {
            return;
        };
        let mut leaves = SystemLeaves {
            devices,
            states: self.states,
            state: &mut self.state,
            events: &mut self.events,
            behavior: self.behavior.unwrap_or(BehaviorId(0)),
            failure: None,
            // Only a run started on the table reads it.
            recipe: self.recipe.as_deref().filter(|_| self.run_recipe.is_some()),
            step: &mut self.step,
        };
        let status = self.run.tick(&behavior.tree, &mut leaves, now);
        let reported = leaves.failure;
        match status {
            Status::Running => {}
            Status::Success => {
                self.set_status(RunStatus::Succeeded);
                if let Some(behavior) = self.behavior {
                    self.events.push(EventKind::Succeeded { behavior });
                }
            }
            Status::Failure => {
                let failure = failure_of(&self.run, &behavior.tree, reported);
                self.fail(failure);
            }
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

    /// Write this system's part of the snapshot.
    pub fn fill(&self, status: &mut OwnerStatus) {
        status.mode = self.mode;
        status.state = self.state;
        status.run = self.status;
        status.behavior = self.behavior;
        status.started = self.started;
        status.stopped_by = self.stopped_by;
        status.failure = self.failure;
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
fn failure_of(run: &Run, tree: &Tree, reported: Option<Failure>) -> Failure {
    let node = run.failed_at().map_or(0, |n| n.0);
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
    states: u8,
    state: &'a mut Option<StateId>,
    events: &'a mut Events,
    /// The behavior being ticked, for its events.
    behavior: BehaviorId,
    /// Why a leaf failed in this tick, with its node.
    failure: Option<Failure>,
    /// The recipe the behavior runs with; `None` for one that takes none.
    recipe: Option<&'a RecipeTable>,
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

    /// A threshold or a command's value: written, or a parameter's.
    fn value(&self, value: Value) -> Option<f32> {
        match value {
            Value::Fixed(v) => Some(v),
            Value::Param(param) => self.param(param),
        }
    }

    /// The command `c` sends: with its parameter's value, if it has one.
    fn command_of(&self, c: &NodeCommand) -> DeviceCommand {
        match c.param.and_then(|p| self.param(p)) {
            Some(v) => c.command.with_value(v),
            None => c.command,
        }
    }

    /// A timeout: written, or a parameter's.
    fn timeout(&mut self, time: Time) -> Option<BusDuration> {
        match time {
            Time::Fixed(duration) => Some(duration),
            Time::Param(param) => self.time(param),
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
            Condition::Pressure {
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
                match self.devices.status(device) {
                    Some(DeviceStatus::Gauge(gauge)) => {
                        pressure_holds(&gauge, above.flatten(), below.flatten())
                    }
                    _ => false,
                }
            }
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
                Status::Success
            }
            Leaf::Command { timeout, .. } => {
                let timeout = match timeout.map(|t| self.timeout(t)) {
                    Some(None) => return self.fail(node, FailReason::Node),
                    t => t.flatten(),
                };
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
