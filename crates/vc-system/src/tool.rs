//! The tool at run time: its state, its behaviors, and the one it is
//! running. Its trees run system behaviors and read system states (D72).
//!
//! An abort of the tool's behavior (Goal 11, D121) aborts the system
//! behaviors its `run` nodes started, waits for them to come to rest,
//! and then runs its own `on_abort`. A `hold` node in a tool tree catches
//! a `run` node failing, as when a person aborts the process alone.

use vc_api::RejectReason;
use vc_api::behavior::{
    AbortCause, BehaviorId, Condition, EventKind, FailReason, Failure, HaltCause, HeldStatus, Leaf,
    Mode, OwnerStatus, RecipeKey, RunStatus, StateId,
};
use vc_bt::{Kind, LeafTick, Leaves, NodeId, RetryRefused, Run, Status};
use vc_device::BusTime;

use crate::{
    Behavior, Events, Slots, System, failure_at, failure_of, held_status, set_in_on_hold, set_state,
};

/// What a halted `run` node does to the system behavior it started.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ChildEnd {
    /// The tool was halted: so is the system's behavior.
    Halt,
    /// The tool was aborted, or its tree halted the node: the system's
    /// behavior is aborted, unless it cannot be interrupted (D121, D122).
    Abort,
}

/// The tool as an owner. It has no mode and no devices: it can always be
/// started, and a `run` node fails on a system that is in Manual.
#[derive(Clone, Debug)]
pub struct Tool {
    /// How many states it declares.
    states: u8,
    behaviors: Slots,
    /// The load that filled the slot of the behavior running or last run.
    run_version: u32,
    /// Starts since the task started (Goal 12): the `run` of a `started`
    /// event.
    runs: u32,
    /// For each system of the device file, its place among the systems
    /// handed to [`tick`](Self::tick), if it can run behaviors.
    slots: Box<[Option<usize>]>,
    state: Option<StateId>,
    status: RunStatus,
    /// The behavior that is running, or that ran last.
    behavior: Option<BehaviorId>,
    started: BusTime,
    halted_by: Option<HaltCause>,
    /// Why it failed: before its `on_abort`, for one that runs it.
    failure: Option<Failure>,
    /// Why its `on_abort` runs or ran (Goal 11).
    aborted_by: Option<AbortCause>,
    /// Where its `on_abort` failed.
    abort_failure: Option<Failure>,
    /// The `hold` node that caught something, while Held.
    held: Option<HeldStatus>,
    /// Aborting, and waiting for the system behaviors it started to come
    /// to rest before its own `on_abort`.
    waiting: bool,
    /// The recipe the running or last behavior was started with, for the
    /// system behavior its `run` node passes it to (Goal 9).
    recipe: Option<RecipeKey>,
    run: Box<Run>,
    events: Events,
}

impl Tool {
    /// The tool with its state `unknown` and nothing running. `slots` maps
    /// a system of the device file, as a `run` node or a condition names
    /// it, to its place in the slice given to the other methods.
    /// Allocates; call it before the cyclic task starts.
    pub fn new(states: usize, behaviors: Vec<Behavior>, slots: &[Option<usize>]) -> Self {
        Tool {
            states: u8::try_from(states).unwrap_or(u8::MAX),
            behaviors: Slots::new(behaviors),
            run_version: 0,
            runs: 0,
            slots: slots.into(),
            state: None,
            status: RunStatus::Idle,
            behavior: None,
            started: BusTime(0),
            halted_by: None,
            failure: None,
            aborted_by: None,
            abort_failure: None,
            held: None,
            waiting: false,
            recipe: None,
            run: Box::new(Run::new()),
            events: Events::new(),
        }
    }

    /// Hand what happened since the last call to `take`, oldest first;
    /// how many events did not fit and were lost. Call it once a cycle.
    pub fn drain_events(&mut self, take: impl FnMut(EventKind)) -> u32 {
        self.events.drain(take)
    }

    /// `None`: `unknown`.
    pub fn state(&self) -> Option<StateId> {
        self.state
    }

    pub fn run_status(&self) -> RunStatus {
        self.status
    }

    pub fn is_running(&self) -> bool {
        self.status.is_active()
    }

    /// Whether `behavior` is the one running, held, or aborting: an
    /// Abort, a Retry, or a Halt names it, and is refused for any other
    /// (Goal 11 step 11.13).
    pub fn is_running_behavior(&self, behavior: BehaviorId) -> bool {
        self.status.is_active() && self.behavior == Some(behavior)
    }

    /// See [`System::version`].
    pub fn version(&self, behavior: BehaviorId) -> u32 {
        self.behaviors.version(behavior)
    }

    /// Start `behavior`. Refused while another is running, and for a
    /// behavior the tool does not have. Its first tick is the next
    /// [`tick`](Self::tick). The state is not changed (D74).
    ///
    /// A behavior that passes a recipe on (Goal 9) needs `recipe`, and
    /// starts only if that table is in the slot of the system it goes to,
    /// compiled for the behavior it goes to. The slot then keeps it until
    /// the tool's run ends: see [`holds_recipe`](Self::holds_recipe). One
    /// that passes none ignores `recipe`.
    pub fn start(
        &mut self,
        behavior: BehaviorId,
        recipe: Option<RecipeKey>,
        now: BusTime,
        systems: &[System],
    ) -> Result<(), RejectReason> {
        let Some(passes) = self.behaviors.get(behavior).map(|b| b.passes) else {
            return Err(RejectReason::UnknownTarget);
        };
        if self.is_running() {
            return Err(RejectReason::Busy);
        }
        let recipe = match passes {
            None => None,
            Some(target) => {
                let key = recipe.ok_or(RejectReason::NeedsRecipe)?;
                let loaded = self
                    .slots
                    .get(usize::from(target.system))
                    .copied()
                    .flatten()
                    .and_then(|s| systems.get(s))
                    .is_some_and(|s| s.has_recipe(target.behavior, key));
                if !loaded {
                    return Err(RejectReason::RecipeNotLoaded);
                }
                Some(key)
            }
        };
        self.recipe = recipe;
        self.run.start();
        self.run_version = self.behaviors.version(behavior);
        self.status = RunStatus::Running;
        self.behavior = Some(behavior);
        self.started = now;
        self.halted_by = None;
        self.failure = None;
        self.aborted_by = None;
        self.abort_failure = None;
        self.held = None;
        self.waiting = false;
        self.runs = self.runs.wrapping_add(1).max(1);
        self.events.push(EventKind::Started {
            behavior,
            by_tool: false,
            run: self.runs,
        });
        Ok(())
    }

    /// Halt the running behavior where it is (D76). The system behaviors
    /// its `run` nodes started are halted with it, devices stay as they
    /// are, and the state becomes `unknown`. Refused when nothing runs.
    pub fn halt(&mut self, cause: HaltCause, systems: &mut [System]) -> Result<(), RejectReason> {
        if !self.is_running() {
            return Err(RejectReason::NotRunning);
        }
        self.halt_now(cause, systems);
        Ok(())
    }

    /// All off, or a lost bus: any behavior is halted and the state
    /// becomes `unknown`. Nothing restarts. Release the systems first, so
    /// each records that cause and not the tool's halt.
    pub fn release(&mut self, cause: HaltCause, systems: &mut [System]) {
        self.halt_now(cause, systems);
        set_state(&mut self.state, None, &mut self.events);
    }

    fn halt_now(&mut self, cause: HaltCause, systems: &mut [System]) {
        if !self.is_running() {
            return;
        }
        self.halt_run(ChildEnd::Halt, systems);
        // While it waits for them to come to rest, its run nodes are
        // halted already: halt the system behaviors it started directly.
        for system in systems.iter_mut() {
            system.halt_from_tool();
        }
        set_state(&mut self.state, None, &mut self.events);
        self.held = None;
        self.waiting = false;
        self.status = RunStatus::Halted;
        self.halted_by = Some(cause);
        if let Some(behavior) = self.behavior {
            self.events.push(EventKind::Halted { behavior, cause });
        }
    }

    /// Halt the run where it is; each `run` node halted ends the system
    /// behavior it started as `end` says.
    fn halt_run(&mut self, end: ChildEnd, systems: &mut [System]) {
        let Some(tree) = self
            .behavior
            .and_then(|b| self.behaviors.get(b))
            .map(|b| &b.tree)
        else {
            return;
        };
        let mut leaves = ToolLeaves {
            systems,
            slots: &self.slots,
            states: self.states,
            state: &mut self.state,
            events: &mut self.events,
            recipe: self.recipe,
            failure: None,
            last_set: None,
            end,
        };
        self.run.halt(tree, &mut leaves);
    }

    /// Abort the tool's behavior (D121): abort the system behaviors its
    /// `run` nodes started, wait for them to come to rest, then run its
    /// `on_abort`. Refused when nothing runs, while it already aborts, and
    /// while it, or a system behavior it started, cannot be interrupted and
    /// is not Held (D122).
    pub fn abort(&mut self, cause: AbortCause, systems: &mut [System]) -> Result<(), RejectReason> {
        let fixed = self
            .behavior
            .and_then(|b| self.behaviors.get(b))
            .is_some_and(|b| !b.interruptible)
            || systems.iter().any(System::tool_cannot_be_interrupted);
        match self.status {
            RunStatus::Aborting => return Err(RejectReason::AlreadyAborting),
            RunStatus::Running if fixed => return Err(RejectReason::NotInterruptible),
            RunStatus::Running | RunStatus::Held => {}
            _ => return Err(RejectReason::NotRunning),
        }
        self.begin_abort(cause, None, systems);
        Ok(())
    }

    /// Answer the tool's hold with Retry: its child runs again from its
    /// start. The tool has no devices to reset.
    pub fn retry(&mut self) -> Result<(), RejectReason> {
        if self.status != RunStatus::Held {
            return Err(RejectReason::NotHeld);
        }
        let tree = self
            .behavior
            .and_then(|b| self.behaviors.get(b))
            .map(|b| &b.tree)
            .ok_or(RejectReason::NotHeld)?;
        let held = self.run.held(tree);
        let max_retries = held
            .and_then(|h| tree.node(h.node))
            .map_or(0, |n| match n.kind {
                Kind::Hold { max_retries } => max_retries,
                _ => 0,
            });
        self.run.retry(tree).map_err(|refused| match refused {
            RetryRefused::NotHeld => RejectReason::NotHeld,
            RetryRefused::StillHolding => RejectReason::StillHolding,
            RetryRefused::NoRetriesLeft => RejectReason::NoRetriesLeft,
        })?;
        self.held = None;
        self.status = RunStatus::Running;
        if let (Some(behavior), Some(held)) = (self.behavior, held) {
            self.events.push(EventKind::Retried {
                behavior,
                node: held.node.0,
                retry: max_retries.saturating_sub(held.retries_left) + 1,
                max_retries,
            });
        }
        Ok(())
    }

    /// Halt the run, aborting the system behaviors it started, and wait
    /// for them before `on_abort`. A failure with no `on_abort` fails at
    /// once, as before Goal 11.
    fn begin_abort(&mut self, cause: AbortCause, failure: Option<Failure>, systems: &mut [System]) {
        let Some(on_abort) = self
            .behavior
            .and_then(|b| self.behaviors.get(b))
            .map(|b| b.tree.on_abort())
        else {
            return;
        };
        self.halt_run(ChildEnd::Abort, systems);
        set_state(&mut self.state, None, &mut self.events);
        self.held = None;
        self.failure = failure;
        let Some(behavior) = self.behavior else {
            return;
        };
        if on_abort.is_none() && !cause.is_asked() {
            let failure = failure.unwrap_or(Failure {
                node: 0,
                reason: FailReason::Node,
            });
            self.status = RunStatus::Failed;
            self.events.push(EventKind::Failed { behavior, failure });
            return;
        }
        self.aborted_by = Some(cause);
        self.waiting = true;
        self.status = RunStatus::Aborting;
        self.events.push(EventKind::Aborting {
            behavior,
            cause,
            failure,
        });
    }

    /// `on_abort` succeeded, or there was none: Aborted after an abort,
    /// Failed otherwise.
    fn end_abort(&mut self) {
        let Some(behavior) = self.behavior else {
            return;
        };
        match (self.aborted_by, self.failure) {
            (Some(cause), _) if cause.is_asked() => {
                self.status = RunStatus::Aborted;
                self.events.push(EventKind::Aborted { behavior });
            }
            (_, failure) => {
                let failure = failure.unwrap_or(Failure {
                    node: 0,
                    reason: FailReason::Node,
                });
                self.status = RunStatus::Failed;
                self.events.push(EventKind::Failed { behavior, failure });
            }
        }
    }

    /// One cycle: tick the running behavior. Call it every cycle, before
    /// the systems tick, so a behavior a `run` node starts has its first
    /// tick in the same cycle.
    pub fn tick(&mut self, now: BusTime, systems: &mut [System]) {
        if !self.is_running() {
            return;
        }
        // Aborting: the system behaviors it started come to rest first,
        // through their own `on_abort` (D121).
        if self.waiting {
            if systems.iter().any(System::is_tool_running) {
                return;
            }
            self.waiting = false;
            let on_abort = self
                .behavior
                .and_then(|b| self.behaviors.get(b))
                .and_then(|b| b.tree.on_abort());
            match on_abort {
                Some(root) => {
                    if let Some(tree) = self
                        .behavior
                        .and_then(|b| self.behaviors.get(b))
                        .map(|b| &b.tree)
                    {
                        self.run.start_at(tree, root);
                    }
                }
                None => {
                    self.end_abort();
                    return;
                }
            }
        }
        let Some(tree) = self
            .behavior
            .and_then(|b| self.behaviors.get(b))
            .map(|b| &b.tree)
        else {
            return;
        };
        let mut leaves = ToolLeaves {
            systems,
            slots: &self.slots,
            states: self.states,
            state: &mut self.state,
            events: &mut self.events,
            recipe: self.recipe,
            failure: None,
            last_set: None,
            end: ChildEnd::Abort,
        };
        let status = self.run.tick(tree, &mut leaves, now);
        let (reported, last_set) = (leaves.failure, leaves.last_set);
        let Some(behavior) = self.behavior else {
            return;
        };
        match (self.status, status) {
            (_, Status::Running) => {
                let Some(now_held) = self.run.held(tree) else {
                    return;
                };
                if self.status == RunStatus::Running {
                    // A `run` node failed, and the `hold` node caught it.
                    let failure = failure_at(now_held.failed_at, tree, reported);
                    let held = held_status(&self.run, tree, now_held.node, failure);
                    // `on_hold` started in this tick: a state it set stands.
                    if !set_in_on_hold(tree, now_held.node, last_set) {
                        set_state(&mut self.state, None, &mut self.events);
                    }
                    self.held = Some(held);
                    self.status = RunStatus::Held;
                    self.events.push(EventKind::Held {
                        behavior,
                        held,
                        step: None,
                    });
                } else if let Some(held) = &mut self.held {
                    held.waiting = now_held.waiting;
                }
            }
            (RunStatus::Aborting, Status::Success) => self.end_abort(),
            (RunStatus::Aborting, Status::Failure) => {
                // `on_abort` failed: the state it set does not stand.
                let failure = failure_of(&self.run, tree, reported);
                set_state(&mut self.state, None, &mut self.events);
                self.abort_failure = Some(failure);
                self.status = RunStatus::Failed;
                self.events
                    .push(EventKind::AbortFailed { behavior, failure });
            }
            (_, Status::Success) => {
                self.status = RunStatus::Succeeded;
                self.events.push(EventKind::Succeeded { behavior });
            }
            // The root failed, or an `on_hold` did.
            (_, Status::Failure) => {
                let failure = failure_of(&self.run, tree, reported);
                self.begin_abort(AbortCause::Failure, Some(failure), systems);
            }
        }
    }

    /// Write the tool's part of the snapshot.
    pub fn fill(&self, status: &mut OwnerStatus) {
        status.mode = Mode::Behavior;
        status.state = self.state;
        status.run = self.status;
        status.behavior = self.behavior;
        status.started = self.started;
        status.halted_by = self.halted_by;
        status.failure = self.failure;
        status.aborted_by = self.aborted_by;
        status.abort_failure = self.abort_failure;
        status.held = self.held;
        status.recipe = self.recipe;
        status.version = self.run_version;
        status.nodes = *self.run.statuses();
        status.node_started = *self.run.starts();
    }

    /// Whether the running behavior passes its recipe to system `system`
    /// (as the device file numbers it): that system's slot must not take
    /// another table until the tool's run ends (D99).
    pub fn holds_recipe(&self, system: u16) -> bool {
        self.is_running()
            && self.recipe.is_some()
            && self
                .behavior
                .and_then(|b| self.behaviors.get(b))
                .and_then(|b| b.passes)
                .is_some_and(|t| t.system == system)
    }

    /// As [`System::can_load`].
    pub fn can_load(&self, slot: BehaviorId, states: bool) -> bool {
        self.behaviors.has_slot(slot)
            && !(self.is_running() && (states || self.behavior == Some(slot)))
    }

    /// As [`System::load`].
    pub fn load(&mut self, slot: BehaviorId, behavior: &mut Option<Box<Behavior>>, version: u32) {
        self.behaviors.swap(slot, behavior, version);
    }

    /// As [`System::set_states`].
    pub fn set_states(&mut self, states: u8) {
        self.states = states;
        set_state(&mut self.state, None, &mut self.events);
    }
}

/// A tool tree's leaves and conditions, for one tick or one halt.
struct ToolLeaves<'a> {
    systems: &'a mut [System],
    slots: &'a [Option<usize>],
    states: u8,
    state: &'a mut Option<StateId>,
    events: &'a mut Events,
    /// The recipe the run was started with, for a `run` node.
    recipe: Option<RecipeKey>,
    /// Why a leaf failed in this tick, with its node.
    failure: Option<Failure>,
    /// The last `set_state` node ticked in this tick.
    last_set: Option<NodeId>,
    /// What a halted `run` node does to its system's behavior.
    end: ChildEnd,
}

impl ToolLeaves<'_> {
    fn system(&mut self, system: u16) -> Option<&mut System> {
        let slot = self.slots.get(usize::from(system)).copied().flatten()?;
        self.systems.get_mut(slot)
    }

    fn fail(&mut self, node: NodeId, reason: FailReason) -> Status {
        self.failure = Some(Failure {
            node: node.0,
            reason,
        });
        Status::Failure
    }
}

impl Leaves<Leaf, Condition> for ToolLeaves<'_> {
    fn holds(&mut self, condition: &Condition) -> bool {
        match *condition {
            // `unknown` is `None` and never equal to a declared state, so
            // the condition holds only when positively true (D65).
            Condition::SystemState { system, state } => self
                .system(system)
                .is_some_and(|s| s.state() == Some(state)),
            // The tool reads system states, never a device or a signal,
            // and has no recipe (D97).
            Condition::State { .. }
            | Condition::Threshold { .. }
            | Condition::Position { .. }
            | Condition::Signal { .. }
            | Condition::Param { .. } => false,
        }
    }

    fn tick(&mut self, node: NodeId, leaf: &Leaf, at: LeafTick) -> Status {
        match *leaf {
            Leaf::SetState(state) => {
                if state.0 >= self.states {
                    return self.fail(node, FailReason::Node);
                }
                set_state(self.state, Some(state), self.events);
                self.last_set = Some(node);
                Status::Success
            }
            Leaf::Run { system, behavior } => {
                let first = at.is_first();
                // A behavior that takes no recipe ignores it.
                let recipe = self.recipe;
                let Some(target) = self.system(system) else {
                    let reason = RejectReason::UnknownTarget;
                    return self.fail(node, FailReason::NotStarted { system, reason });
                };
                if first {
                    // The system ticks after the tool, so the behavior's
                    // first tick is in this cycle.
                    return match target.start_from_tool(behavior, recipe, at.now) {
                        Ok(()) => Status::Running,
                        Err(reason) => self.fail(node, FailReason::NotStarted { system, reason }),
                    };
                }
                // The node's result is the behavior's. One a person
                // halted or aborted, or switching the system to Manual,
                // fails it. A held one, or one running its `on_abort`, has
                // not ended (Goal 11).
                match target.tool_run() {
                    RunStatus::Running | RunStatus::Held | RunStatus::Aborting => Status::Running,
                    RunStatus::Succeeded => Status::Success,
                    _ => self.fail(node, FailReason::Child { system }),
                }
            }
            // Only a system commands devices; a tool file cannot have one.
            Leaf::Command { .. } => self.fail(node, FailReason::Node),
        }
    }

    fn halt(&mut self, _: NodeId, leaf: &Leaf) {
        let end = self.end;
        if let Leaf::Run { system, .. } = *leaf
            && let Some(target) = self.system(system)
        {
            match end {
                ChildEnd::Halt => target.halt_from_tool(),
                ChildEnd::Abort => target.abort_from_tool(),
            }
        }
    }
}
