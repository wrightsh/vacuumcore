//! The tool at run time: its state, its behaviors, and the one it is
//! running. Its trees run system behaviors and read system states (D72).

use vc_api::RejectReason;
use vc_api::behavior::{
    BehaviorId, Condition, EventKind, FailReason, Failure, HaltCause, Leaf, Mode, OwnerStatus,
    RecipeKey, RunStatus, StateId,
};
use vc_bt::{LeafTick, Leaves, NodeId, Run, Status};
use vc_device::BusTime;

use crate::{Behavior, Events, Slots, System, failure_of, set_state};

/// The tool as an owner. It has no mode and no devices: it can always be
/// started, and a `run` node fails on a system that is in Manual.
#[derive(Debug)]
pub struct Tool {
    /// How many states it declares.
    states: u8,
    behaviors: Slots,
    /// The load that filled the slot of the behavior running or last run.
    run_version: u32,
    /// For each system of the device file, its place among the systems
    /// handed to [`tick`](Self::tick), if it can run behaviors.
    slots: Box<[Option<usize>]>,
    state: Option<StateId>,
    status: RunStatus,
    /// The behavior that is running, or that ran last.
    behavior: Option<BehaviorId>,
    started: BusTime,
    halted_by: Option<HaltCause>,
    failure: Option<Failure>,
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
            slots: slots.into(),
            state: None,
            status: RunStatus::Idle,
            behavior: None,
            started: BusTime(0),
            halted_by: None,
            failure: None,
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
        self.events.push(EventKind::Started {
            behavior,
            by_tool: false,
        });
        Ok(())
    }

    /// Halt the running behavior where it is (D76). The system behaviors
    /// its `run` nodes started are halted with it, devices stay as they
    /// are, and the state becomes `unknown`. Refused when nothing runs.
    /// Until step 11.8 an Abort of the tool's behavior is this too.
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
        if let Some(tree) = self
            .behavior
            .and_then(|b| self.behaviors.get(b))
            .map(|b| &b.tree)
        {
            let mut leaves = ToolLeaves {
                systems,
                slots: &self.slots,
                states: self.states,
                state: &mut self.state,
                events: &mut self.events,
                recipe: self.recipe,
                failure: None,
            };
            self.run.halt(tree, &mut leaves);
        }
        set_state(&mut self.state, None, &mut self.events);
        self.status = RunStatus::Halted;
        self.halted_by = Some(cause);
        if let Some(behavior) = self.behavior {
            self.events.push(EventKind::Halted { behavior, cause });
        }
    }

    /// One cycle: tick the running behavior. Call it every cycle, before
    /// the systems tick, so a behavior a `run` node starts has its first
    /// tick in the same cycle.
    pub fn tick(&mut self, now: BusTime, systems: &mut [System]) {
        if !self.is_running() {
            return;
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
        };
        let status = self.run.tick(tree, &mut leaves, now);
        let reported = leaves.failure;
        let Some(behavior) = self.behavior else {
            return;
        };
        match status {
            Status::Running => {}
            Status::Success => {
                self.status = RunStatus::Succeeded;
                self.events.push(EventKind::Succeeded { behavior });
            }
            Status::Failure => {
                let failure = failure_of(&self.run, tree, reported);
                set_state(&mut self.state, None, &mut self.events);
                self.status = RunStatus::Failed;
                self.failure = Some(failure);
                self.events.push(EventKind::Failed { behavior, failure });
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
            | Condition::Pressure { .. }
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
        if let Leaf::Run { system, .. } = *leaf
            && let Some(target) = self.system(system)
        {
            target.halt_from_tool();
        }
    }
}
