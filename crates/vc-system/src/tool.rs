//! The tool at run time: its state, its behaviors, and the one it is
//! running. Its trees run system behaviors and read system states (D72).

use vc_api::RejectReason;
use vc_api::behavior::{
    BehaviorId, Condition, FailReason, Failure, Leaf, Mode, OwnerStatus, RunStatus, StateId,
    StopCause, Tree,
};
use vc_bt::{LeafTick, Leaves, NodeId, Run, Status};
use vc_device::BusTime;

use crate::{System, failure_of};

/// The tool as an owner. It has no mode and no devices: it can always be
/// started, and a `run` node fails on a system that is in Manual.
#[derive(Debug)]
pub struct Tool {
    /// How many states it declares.
    states: u8,
    behaviors: Box<[Tree]>,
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
}

impl Tool {
    /// The tool with its state `unknown` and nothing running. `slots` maps
    /// a system of the device file, as a `run` node or a condition names
    /// it, to its place in the slice given to the other methods.
    /// Allocates; call it before the cyclic task starts.
    pub fn new(states: usize, behaviors: Vec<Tree>, slots: &[Option<usize>]) -> Self {
        Tool {
            states: u8::try_from(states).unwrap_or(u8::MAX),
            behaviors: behaviors.into(),
            slots: slots.into(),
            state: None,
            status: RunStatus::Idle,
            behavior: None,
            started: BusTime(0),
            stopped_by: None,
            failure: None,
            run: Box::new(Run::new()),
        }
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
        if usize::from(behavior.0) >= self.behaviors.len() {
            return Err(RejectReason::UnknownTarget);
        }
        if self.is_running() {
            return Err(RejectReason::Busy);
        }
        self.run.start();
        self.status = RunStatus::Running;
        self.behavior = Some(behavior);
        self.started = now;
        self.stopped_by = None;
        self.failure = None;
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
        self.state = None;
    }

    fn halt(&mut self, cause: StopCause, systems: &mut [System]) {
        if !self.is_running() {
            return;
        }
        if let Some(tree) = self
            .behavior
            .and_then(|b| self.behaviors.get(usize::from(b.0)))
        {
            let mut leaves = ToolLeaves {
                systems,
                slots: &self.slots,
                states: self.states,
                state: &mut self.state,
                failure: None,
            };
            self.run.halt(tree, &mut leaves);
        }
        self.status = RunStatus::Stopped;
        self.stopped_by = Some(cause);
        self.state = None;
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
            .and_then(|b| self.behaviors.get(usize::from(b.0)))
        else {
            return;
        };
        let mut leaves = ToolLeaves {
            systems,
            slots: &self.slots,
            states: self.states,
            state: &mut self.state,
            failure: None,
        };
        let status = self.run.tick(tree, &mut leaves, now);
        let reported = leaves.failure;
        match status {
            Status::Running => {}
            Status::Success => self.status = RunStatus::Succeeded,
            Status::Failure => {
                self.status = RunStatus::Failed;
                self.failure = Some(failure_of(&self.run, tree, reported));
                self.state = None;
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
        status.nodes = *self.run.statuses();
    }
}

/// A tool tree's leaves and conditions, for one tick or one halt.
struct ToolLeaves<'a> {
    systems: &'a mut [System],
    slots: &'a [Option<usize>],
    states: u8,
    state: &'a mut Option<StateId>,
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
            // The tool reads system states, never a device or a signal.
            Condition::State { .. } | Condition::Pressure { .. } | Condition::Signal { .. } => {
                false
            }
        }
    }

    fn tick(&mut self, node: NodeId, leaf: &Leaf, at: LeafTick) -> Status {
        match *leaf {
            Leaf::SetState(state) => {
                if state.0 >= self.states {
                    return self.fail(node, FailReason::Node);
                }
                *self.state = Some(state);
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
