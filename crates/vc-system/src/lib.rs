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
    BehaviorId, Condition, FailReason, Failure, Leaf, Mode, OwnerStatus, RunStatus, StateId,
    StopCause, Tree,
};
use vc_api::interlock::pressure_holds;
use vc_api::{DeviceCommand, DeviceId, DeviceStatus, RejectReason, SignalId};
use vc_bt::{Kind, LeafTick, Leaves, NodeId, Run, Status};
use vc_device::BusTime;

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
}

/// One behavior, ready to run.
#[derive(Clone, Debug, PartialEq)]
pub struct Behavior {
    pub tree: Tree,
    /// A device of the system going to Fault does not fail it (D76).
    pub ignore_device_faults: bool,
}

/// One declared system.
#[derive(Debug)]
pub struct System {
    /// The system's own devices.
    devices: Box<[DeviceId]>,
    /// Per device: it was in Fault at the last tick, to see it go there.
    faulted: Box<[bool]>,
    /// How many states it declares.
    states: u8,
    behaviors: Box<[Behavior]>,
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
}

impl System {
    /// A system in Manual with its state `unknown`. Allocates; call it
    /// before the cyclic task starts.
    pub fn new(devices: &[DeviceId], states: usize, behaviors: Vec<Behavior>) -> Self {
        System {
            devices: devices.into(),
            faulted: vec![false; devices.len()].into(),
            states: u8::try_from(states).unwrap_or(u8::MAX),
            behaviors: behaviors.into(),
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
                self.mode = Mode::Manual;
                self.state = None;
            }
            Mode::Behavior => {
                if self.devices.iter().any(|d| overridden(*d)) {
                    return Err(RejectReason::OverrideOn);
                }
                self.mode = Mode::Behavior;
            }
        }
        Ok(())
    }

    /// Start `behavior`. Refused in Manual, while another is running, and
    /// for a behavior the system does not have. Its first tick is the next
    /// [`tick`](Self::tick). The state is not changed (D74).
    pub fn start(&mut self, behavior: BehaviorId, now: BusTime) -> Result<(), RejectReason> {
        self.begin(behavior, now, false)
    }

    /// [`start`](Self::start), for a `run` node of the tool. How that
    /// behavior stands is then [`tool_run`](Self::tool_run).
    pub fn start_from_tool(
        &mut self,
        behavior: BehaviorId,
        now: BusTime,
    ) -> Result<(), RejectReason> {
        self.begin(behavior, now, true)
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
        now: BusTime,
        from_tool: bool,
    ) -> Result<(), RejectReason> {
        if usize::from(behavior.0) >= self.behaviors.len() {
            return Err(RejectReason::UnknownTarget);
        }
        if self.mode == Mode::Manual {
            return Err(RejectReason::SystemInManual);
        }
        if self.is_running() {
            return Err(RejectReason::Busy);
        }
        self.run.start();
        self.from_tool = from_tool;
        self.set_status(RunStatus::Running);
        self.behavior = Some(behavior);
        self.started = now;
        self.stopped_by = None;
        self.failure = None;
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
        self.mode = Mode::Manual;
        self.state = None;
    }

    /// Halt the running behavior, if any, and forget what it claimed.
    fn halt(&mut self, cause: StopCause) {
        if !self.is_running() {
            return;
        }
        if let Some(behavior) = self
            .behavior
            .and_then(|b| self.behaviors.get(usize::from(b.0)))
        {
            // A halted `command` node sends nothing and leaves its devices
            // as they are, so the halt needs nothing from the devices.
            self.run.halt(&behavior.tree, &mut Halting);
        }
        self.set_status(RunStatus::Stopped);
        self.stopped_by = Some(cause);
        self.state = None;
    }

    fn current(&self) -> Option<&Behavior> {
        self.behaviors.get(usize::from(self.behavior?.0))
    }

    /// One cycle: see which devices have gone to Fault, then tick the
    /// running behavior. Call it every cycle, running or not, before the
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
        if let Some(device) = fault {
            self.state = None;
            let ignore = self.current().is_some_and(|b| b.ignore_device_faults);
            if self.is_running() && !ignore {
                if let Some(behavior) = self
                    .behavior
                    .and_then(|b| self.behaviors.get(usize::from(b.0)))
                {
                    self.run.halt(&behavior.tree, &mut Halting);
                }
                self.fail(Failure {
                    node: 0,
                    reason: FailReason::DeviceFault { device },
                });
                return;
            }
        }
        if !self.is_running() {
            return;
        }
        let Some(behavior) = self
            .behavior
            .and_then(|b| self.behaviors.get(usize::from(b.0)))
        else {
            return;
        };
        let mut leaves = SystemLeaves {
            devices,
            states: self.states,
            state: &mut self.state,
            failure: None,
        };
        let status = self.run.tick(&behavior.tree, &mut leaves, now);
        let reported = leaves.failure;
        match status {
            Status::Running => {}
            Status::Success => self.set_status(RunStatus::Succeeded),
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
        self.set_status(RunStatus::Failed);
        self.failure = Some(failure);
        self.state = None;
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
        status.nodes = *self.run.statuses();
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
    /// Why a leaf failed in this tick, with its node.
    failure: Option<Failure>,
}

impl<D: Devices> SystemLeaves<'_, D> {
    fn fail(&mut self, node: NodeId, reason: FailReason) -> Status {
        self.failure = Some(Failure {
            node: node.0,
            reason,
        });
        Status::Failure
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
            } => match self.devices.status(device) {
                Some(DeviceStatus::Gauge(gauge)) => pressure_holds(&gauge, above, below),
                _ => false,
            },
            Condition::Signal { signal, on } => self.devices.input(signal) == Some(on),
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
                *self.state = Some(*state);
                Status::Success
            }
            Leaf::Command { timeout, .. } => {
                if at.is_first() {
                    // Every command is handed over in this one cycle. One
                    // that cannot be fails the node; the others have been
                    // taken and are not undone (D73).
                    let mut refused = None;
                    for c in leaf.commands() {
                        if let Err(reason) = self.devices.command(c.device, c.command) {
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
                    for c in leaf.commands() {
                        if let Some(Taken::Rejected { reason, interlock }) =
                            self.devices.taken(c.device)
                        {
                            let reason = FailReason::Rejected {
                                device: c.device,
                                reason,
                                interlock,
                            };
                            return self.fail(node, reason);
                        }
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
}
