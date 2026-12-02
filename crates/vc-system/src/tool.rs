//! The tool at run time: its state, its behaviors, and the one it is
//! running. Its trees run system behaviors and read system states (D72).

use vc_api::RejectReason;
use vc_api::behavior::{
    BehaviorId, Condition, EventKind, FailReason, Failure, Leaf, Mode, OwnerStatus, RunStatus,
    StateId, StopCause, Tree,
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
    stopped_by: Option<StopCause>,
    failure: Option<Failure>,
    run: Box<Run>,
    events: Events,
}

impl Tool {
    /// The tool with its state `unknown` and nothing running. `slots` maps
    /// a system of the device file, as a `run` node or a condition names
    /// it, to its place in the slice given to the other methods.
    /// Allocates; call it before the cyclic task starts.
    pub fn new(states: usize, behaviors: Vec<Tree>, slots: &[Option<usize>]) -> Self {
        Tool {
            states: u8::try_from(states).unwrap_or(u8::MAX),
            behaviors: Slots::new(
                behaviors
                    .into_iter()
                    .map(|tree| Behavior {
                        tree,
                        ignore_device_faults: false,
                        recipe: None,
                    })
                    .collect(),
            ),
            run_version: 0,
            slots: slots.into(),
            state: None,
            status: RunStatus::Idle,
            behavior: None,
            started: BusTime(0),
            stopped_by: None,
            failure: None,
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
        self.status == RunStatus::Running
    }

    /// Start `behavior`. Refused while another is running, and for a
    /// behavior the tool does not have. Its first tick is the next
    /// [`tick`](Self::tick). The state is not changed (D74).
    pub fn start(&mut self, behavior: BehaviorId, now: BusTime) -> Result<(), RejectReason> {
        if self.behaviors.get(behavior).is_none() {
            return Err(RejectReason::UnknownTarget);
        }
        if self.is_running() {
            return Err(RejectReason::Busy);
        }
        self.run.start();
        self.run_version = self.behaviors.version(behavior);
        self.status = RunStatus::Running;
        self.behavior = Some(behavior);
        self.started = now;
        self.stopped_by = None;
        self.failure = None;
        self.events.push(EventKind::Started {
            behavior,
            by_tool: false,
        });
        Ok(())
    }

    /// Stop the running behavior where it is (D76). The system behaviors
    /// its `run` nodes started are stopped with it, devices stay as they
    /// are, and the state becomes `unknown`. Refused when nothing runs.
    pub fn stop(&mut self, cause: StopCause, systems: &mut [System]) -> Result<(), RejectReason> {
        if !self.is_running() {
            return Err(RejectReason::NotRunning);
        }
        self.halt(cause, systems);
        Ok(())
    }

    /// All off, or a lost bus: any behavior stops and the state becomes
    /// `unknown`. Nothing restarts. Release the systems first, so each
    /// records that cause and not the tool's stopping.
    pub fn release(&mut self, cause: StopCause, systems: &mut [System]) {
        self.halt(cause, systems);
        set_state(&mut self.state, None, &mut self.events);
    }

    fn halt(&mut self, cause: StopCause, systems: &mut [System]) {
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
                failure: None,
            };
            self.run.halt(tree, &mut leaves);
        }
        set_state(&mut self.state, None, &mut self.events);
        self.status = RunStatus::Stopped;
        self.stopped_by = Some(cause);
        if let Some(behavior) = self.behavior {
            self.events.push(EventKind::Stopped { behavior, cause });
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
        status.stopped_by = self.stopped_by;
        status.failure = self.failure;
        status.version = self.run_version;
        status.nodes = *self.run.statuses();
        status.node_started = *self.run.starts();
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
                let Some(target) = self.system(system) else {
                    let reason = RejectReason::UnknownTarget;
                    return self.fail(node, FailReason::NotStarted { system, reason });
                };
                if first {
                    // The system ticks after the tool, so the behavior's
                    // first tick is in this cycle.
                    return match target.start_from_tool(behavior, at.now) {
                        Ok(()) => Status::Running,
                        Err(reason) => self.fail(node, FailReason::NotStarted { system, reason }),
                    };
                }
                // The node's result is the behavior's. One a person
                // stopped, or switching the system to Manual, fails it.
                match target.tool_run() {
                    RunStatus::Running => Status::Running,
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
            target.stop_from_tool();
        }
    }
}
