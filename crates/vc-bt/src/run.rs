//! Running a tree: tick, halt, and the status of each node.

use vc_device::{BusDuration, BusTime};

use crate::MAX_NODES;
use crate::tree::{Kind, NodeId, ParamId, Time, Tree};

/// What a node, or a whole tree, returns on a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Success,
    Failure,
    Running,
}

/// A node's status as the screens show it. A node keeps its last status
/// after the run ends, so a failure can be read where it happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum NodeStatus {
    /// Not reached in this run, or halted while it was running.
    #[default]
    Idle,
    Running,
    Success,
    Failure,
}

impl From<Status> for NodeStatus {
    fn from(status: Status) -> Self {
        match status {
            Status::Success => NodeStatus::Success,
            Status::Failure => NodeStatus::Failure,
            Status::Running => NodeStatus::Running,
        }
    }
}

/// When a leaf is being ticked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeafTick {
    /// How many times this leaf has been ticked since it was last entered;
    /// 0 on its first tick.
    pub ticks: u32,
    /// The bus time of its first tick.
    pub started: BusTime,
    pub now: BusTime,
}

impl LeafTick {
    pub fn is_first(&self) -> bool {
        self.ticks == 0
    }
}

/// The caller's side of a tree: its conditions and its leaves. Called from
/// the cyclic task, so an implementation obeys the real-time rules.
pub trait Leaves<L, C> {
    /// Whether `condition` holds now. A condition holds only when it is
    /// positively true (D65).
    fn holds(&mut self, condition: &C) -> bool;

    /// Tick leaf `node`. It is ticked again, with `ticks` one higher, for
    /// as long as it returns [`Status::Running`].
    fn tick(&mut self, node: NodeId, leaf: &L, at: LeafTick) -> Status;

    /// Leaf `node` was Running and will not be ticked again: the behavior
    /// was stopped, or a `parallel` node above it failed.
    fn halt(&mut self, node: NodeId, leaf: &L);

    /// The value of a time parameter. `None` when there is none to read:
    /// the node that needs it fails. A caller with no recipes keeps this.
    fn time(&mut self, _param: ParamId) -> Option<BusDuration> {
        None
    }

    /// How many steps the recipe has. `None` or 0: a `steps` node fails.
    fn steps(&mut self) -> Option<u8> {
        None
    }

    /// Step `step` (from 0) begins: step parameters read from now on are
    /// this step's. Told once per step, on the tick it begins.
    fn step(&mut self, _step: u8) {}
}

/// `time` as a duration: fixed, or the caller's parameter.
fn resolve<L, C>(time: Time, leaves: &mut impl Leaves<L, C>) -> Option<BusDuration> {
    match time {
        Time::Fixed(duration) => Some(duration),
        Time::Param(param) => leaves.time(param),
    }
}

/// One execution of a tree. It is of fixed size and holds no reference to
/// its tree, so it is made once (outside the real-time thread, as it is
/// large for a stack) and used for one tree after another: [`start`], then
/// [`tick`] every cycle with the same tree until it stops returning
/// Running.
///
/// [`start`]: Run::start
/// [`tick`]: Run::tick
#[derive(Debug, Clone)]
pub struct Run {
    status: [NodeStatus; MAX_NODES],
    /// Per node, by kind: the running child of a sequence or selector, the
    /// finished rounds of a repeat, the finished steps of a `steps` node,
    /// the ticks of a leaf.
    count: [u32; MAX_NODES],
    /// Per node: the bus time it was last entered.
    started: [BusTime; MAX_NODES],
    /// `None` before the first start and after a halt.
    result: Option<Status>,
    failed: Option<NodeId>,
}

impl Default for Run {
    fn default() -> Self {
        Self::new()
    }
}

impl Run {
    pub fn new() -> Self {
        Run {
            status: [NodeStatus::Idle; MAX_NODES],
            count: [0; MAX_NODES],
            started: [BusTime(0); MAX_NODES],
            result: None,
            failed: None,
        }
    }

    /// Begin a run: every node goes back to Idle. Nothing is ticked until
    /// [`tick`](Self::tick). A run in progress is dropped without halting
    /// its leaves; [`halt`](Self::halt) it first.
    pub fn start(&mut self) {
        self.status = [NodeStatus::Idle; MAX_NODES];
        self.result = Some(Status::Running);
        self.failed = None;
    }

    /// The run has been started and its root has not finished.
    pub fn is_running(&self) -> bool {
        self.result == Some(Status::Running)
    }

    /// How the run stands: `None` before the first start and after a halt.
    pub fn result(&self) -> Option<Status> {
        self.result
    }

    /// The status of each node, indexed like the tree's nodes. Entries
    /// past the tree's length are Idle.
    pub fn statuses(&self) -> &[NodeStatus; MAX_NODES] {
        &self.status
    }

    /// The node the last failure came from: a leaf, a `check`, a
    /// `wait_until` that timed out, a `failure` node, or an `invert` whose
    /// child succeeded. When the root has failed, this is where.
    pub fn failed_at(&self) -> Option<NodeId> {
        self.failed
    }

    /// The bus time each node was last entered, indexed like the tree.
    pub fn starts(&self) -> &[BusTime; MAX_NODES] {
        &self.started
    }

    /// The bus time `node` was last entered, for elapsed times on screen.
    pub fn started(&self, node: NodeId) -> BusTime {
        self.started.get(node.index()).copied().unwrap_or_default()
    }

    /// Tick the tree once. Visits only the path to the running nodes; a
    /// `repeat` starts at most one round per tick, so the work of a tick
    /// is bounded by the size of the tree. Once the root has finished,
    /// further ticks do nothing and return the same result. Returns
    /// Failure if the run was never started.
    pub fn tick<L: Copy, C>(
        &mut self,
        tree: &Tree<L, C>,
        leaves: &mut impl Leaves<L, C>,
        now: BusTime,
    ) -> Status {
        if self.result != Some(Status::Running) {
            return self.result.unwrap_or(Status::Failure);
        }
        let status = self.node(tree, leaves, 0, now);
        self.result = Some(status);
        status
    }

    /// Stop the run where it is. Every Running leaf is told through
    /// [`Leaves::halt`], and every Running node becomes Idle; finished
    /// nodes keep their status. Does nothing if the run is not running.
    pub fn halt<L: Copy, C>(&mut self, tree: &Tree<L, C>, leaves: &mut impl Leaves<L, C>) {
        if self.is_running() {
            self.halt_node(tree, leaves, 0);
            self.result = None;
        }
    }

    fn node<L: Copy, C>(
        &mut self,
        tree: &Tree<L, C>,
        leaves: &mut impl Leaves<L, C>,
        n: usize,
        now: BusTime,
    ) -> Status {
        // A tree has at most MAX_NODES nodes, so `n` is in the arrays
        // whenever it is in the tree.
        let Some(node) = tree.nodes().get(n).copied().filter(|_| n < MAX_NODES) else {
            return Status::Failure;
        };
        let end = tree.end(n).min(MAX_NODES);
        if self.status[n] != NodeStatus::Running {
            // Entering: its sub-tree starts afresh.
            self.status[n..end].fill(NodeStatus::Idle);
            self.status[n] = NodeStatus::Running;
            self.started[n] = now;
            self.count[n] = match node.kind {
                Kind::Sequence | Kind::Selector => n as u32 + 1,
                _ => 0,
            };
        }
        // Whether a failure starts at this node rather than below it.
        let mut origin = true;
        let status = match node.kind {
            Kind::Sequence | Kind::Selector => {
                origin = false;
                // What ends the node early: a sequence stops at a failure,
                // a selector at a success.
                let stop = if matches!(node.kind, Kind::Sequence) {
                    Status::Failure
                } else {
                    Status::Success
                };
                let mut child = self.count[n] as usize;
                loop {
                    let status = self.node(tree, leaves, child, now);
                    if status == Status::Running || status == stop {
                        break status;
                    }
                    child = tree.end(child);
                    if child >= end {
                        break status;
                    }
                    self.count[n] = child as u32;
                }
            }
            Kind::Parallel => {
                origin = false;
                let mut status = Status::Success;
                let mut child = n + 1;
                while child < end {
                    if self.status[child] != NodeStatus::Success {
                        match self.node(tree, leaves, child, now) {
                            Status::Failure => {
                                status = Status::Failure;
                                break;
                            }
                            Status::Running => status = Status::Running,
                            Status::Success => {}
                        }
                    }
                    child = tree.end(child);
                }
                if status == Status::Failure {
                    let mut child = n + 1;
                    while child < end {
                        self.halt_node(tree, leaves, child);
                        child = tree.end(child);
                    }
                }
                status
            }
            Kind::Repeat { times } => {
                origin = false;
                match self.node(tree, leaves, n + 1, now) {
                    Status::Success => {
                        self.count[n] = self.count[n].saturating_add(1);
                        if times.is_some_and(|times| self.count[n] >= times) {
                            Status::Success
                        } else {
                            // The next round starts on the next tick.
                            Status::Running
                        }
                    }
                    status => status,
                }
            }
            Kind::Steps => match leaves.steps() {
                None | Some(0) => Status::Failure,
                Some(steps) => {
                    origin = false;
                    // A step begins when its child is not already running.
                    if self.status.get(n + 1) != Some(&NodeStatus::Running) {
                        // At most 255 steps: the count fits.
                        let step = self.count[n].min(u32::from(u8::MAX)) as u8;
                        leaves.step(step);
                    }
                    match self.node(tree, leaves, n + 1, now) {
                        Status::Success => {
                            self.count[n] = self.count[n].saturating_add(1);
                            if self.count[n] >= u32::from(steps) {
                                Status::Success
                            } else {
                                // The next step starts on the next tick.
                                Status::Running
                            }
                        }
                        status => status,
                    }
                }
            },
            Kind::Invert => match self.node(tree, leaves, n + 1, now) {
                Status::Success => Status::Failure,
                Status::Failure => {
                    origin = false;
                    Status::Success
                }
                Status::Running => Status::Running,
            },
            Kind::Success => Status::Success,
            Kind::Failure => Status::Failure,
            Kind::Wait(time) => match resolve(time, leaves) {
                None => Status::Failure,
                Some(duration) if now.since(self.started[n]) >= duration => Status::Success,
                Some(_) => Status::Running,
            },
            Kind::Check { first, len } => {
                if all_hold(tree, leaves, first, len) {
                    Status::Success
                } else {
                    Status::Failure
                }
            }
            Kind::WaitUntil {
                first,
                len,
                timeout,
            } => {
                // A timeout that cannot be read fails the node at once.
                let timeout = timeout.map(|t| resolve(t, leaves));
                if timeout == Some(None) {
                    Status::Failure
                } else if all_hold(tree, leaves, first, len) {
                    Status::Success
                } else if timeout
                    .flatten()
                    .is_some_and(|t| now.since(self.started[n]) >= t)
                {
                    Status::Failure
                } else {
                    Status::Running
                }
            }
            Kind::Leaf(leaf) => {
                let at = LeafTick {
                    ticks: self.count[n],
                    started: self.started[n],
                    now,
                };
                self.count[n] = self.count[n].saturating_add(1);
                leaves.tick(NodeId(n as u16), &leaf, at)
            }
        };
        if status == Status::Failure && origin {
            self.failed = Some(NodeId(n as u16));
        }
        self.status[n] = status.into();
        status
    }

    fn halt_node<L: Copy, C>(
        &mut self,
        tree: &Tree<L, C>,
        leaves: &mut impl Leaves<L, C>,
        n: usize,
    ) {
        let Some(node) = tree.nodes().get(n).filter(|_| n < MAX_NODES) else {
            return;
        };
        if self.status[n] != NodeStatus::Running {
            return;
        }
        if let Kind::Leaf(leaf) = &node.kind {
            leaves.halt(NodeId(n as u16), leaf);
        }
        let end = tree.end(n).min(MAX_NODES);
        let mut child = n + 1;
        while child < end {
            self.halt_node(tree, leaves, child);
            child = tree.end(child);
        }
        self.status[n] = NodeStatus::Idle;
    }
}

/// Every condition is asked, in order, until one does not hold.
fn all_hold<L: Copy, C>(
    tree: &Tree<L, C>,
    leaves: &mut impl Leaves<L, C>,
    first: u16,
    len: u8,
) -> bool {
    tree.condition_range(first, len)
        .iter()
        .all(|condition| leaves.holds(condition))
}
