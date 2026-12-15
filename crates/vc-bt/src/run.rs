//! Running a tree: tick, halt, and the status of each node.

use vc_device::{BusDuration, BusTime};

use crate::MAX_NODES;
use crate::tree::{Kind, NodeId, ParamId, SettingId, Time, Tree};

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

    /// The value of a time setting of the system (Goal 13, D141). `None`
    /// when there is none to read: the node that needs it fails. A caller
    /// with no settings keeps this.
    fn setting_time(&mut self, _setting: SettingId) -> Option<BusDuration> {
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

/// What [`Run::catch`] did with a fault the caller handed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caught {
    /// A `hold` node's child was running: it is halted, and the node runs
    /// its `on_hold` from the next tick.
    Holding(NodeId),
    /// A `hold` node is already running its `on_hold` or waiting: nothing
    /// changes.
    AlreadyHeld(NodeId),
    /// No `hold` node is running; the fault is the caller's.
    NoHold,
}

/// A `hold` node that has caught a failure or a fault (Goal 11, D118).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    pub node: NodeId,
    /// False while its `on_hold` runs; true once it waits for a retry.
    pub waiting: bool,
    /// Retries it still allows in this run.
    pub retries_left: u8,
    /// Where its child failed; `None` when it caught a fault.
    pub failed_at: Option<NodeId>,
}

/// Why [`Run::retry`] was refused. A refusal does not count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RetryRefused {
    #[error("nothing is held")]
    NotHeld,
    #[error("the hold is still switching off")]
    StillHolding,
    #[error("no retries left")]
    NoRetriesLeft,
}

/// A `hold` node's phase, kept in its `count`.
const CHILD: u32 = 0;
const ON_HOLD: u32 = 1;
const WAITING: u32 = 2;

/// `time` as a duration: fixed, or the caller's parameter.
fn resolve<L, C>(time: Time, leaves: &mut impl Leaves<L, C>) -> Option<BusDuration> {
    match time {
        Time::Fixed(duration) => Some(duration),
        Time::Param(param) => leaves.time(param),
        Time::Setting(setting) => leaves.setting_time(setting),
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
    /// Per counting `wait`: the time counted, kept across a retry, and the
    /// bus time of its last tick and of the first tick its conditions did
    /// not hold (Goal 11, D119).
    waited: [BusDuration; MAX_NODES],
    last: [BusTime; MAX_NODES],
    lost: [Option<BusTime>; MAX_NODES],
    /// Per `hold` node: the retries used in this run.
    retries: [u8; MAX_NODES],
    /// Where the held child failed: `None` for a fault.
    caught: Option<NodeId>,
    /// A `hold` node's `on_hold` failed: the run fails, whatever is above.
    hold_failed: bool,
    /// `None` before the first start and after a halt.
    result: Option<Status>,
    failed: Option<NodeId>,
    /// The node the run ticks: 0, or the `on_abort` tree's root.
    root: u16,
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
            waited: [BusDuration::ZERO; MAX_NODES],
            last: [BusTime(0); MAX_NODES],
            lost: [None; MAX_NODES],
            retries: [0; MAX_NODES],
            caught: None,
            hold_failed: false,
            result: None,
            failed: None,
            root: 0,
        }
    }

    /// Begin a run: every node goes back to Idle. Nothing is ticked until
    /// [`tick`](Self::tick). A run in progress is dropped without halting
    /// its leaves; [`halt`](Self::halt) it first.
    pub fn start(&mut self) {
        self.status = [NodeStatus::Idle; MAX_NODES];
        self.waited = [BusDuration::ZERO; MAX_NODES];
        self.retries = [0; MAX_NODES];
        self.caught = None;
        self.hold_failed = false;
        self.result = Some(Status::Running);
        self.failed = None;
        self.root = 0;
    }

    /// Begin a run of the sub-tree at `root`, such as the `on_abort` tree
    /// ([`Tree::on_abort`]) once the run of the root has been halted
    /// (Goal 11, D116). Only that sub-tree's nodes go back to Idle; the
    /// others keep their statuses, so a screen still shows where the root
    /// stopped. A `hold` is never in it.
    pub fn start_at<L: Copy, C>(&mut self, tree: &Tree<L, C>, root: NodeId) {
        let end = tree.end(root.index()).min(MAX_NODES);
        for status in self.status.get_mut(root.index()..end).into_iter().flatten() {
            *status = NodeStatus::Idle;
        }
        self.caught = None;
        self.hold_failed = false;
        self.result = Some(Status::Running);
        self.failed = None;
        self.root = root.0;
    }

    /// The node the run ticks: the root, or where [`start_at`](Self::start_at)
    /// began it.
    pub fn root(&self) -> NodeId {
        NodeId(self.root)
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

    /// The time a counting `wait` has counted: kept across a retry, and
    /// cleared when it succeeds, when its `steps` node moves on, and at
    /// the next start. Zero for other nodes.
    pub fn waited(&self, node: NodeId) -> BusDuration {
        self.waited.get(node.index()).copied().unwrap_or_default()
    }

    /// What the run's counting waits have counted: the one in the step
    /// running, as the others are cleared when they succeed (D119).
    pub fn counted(&self) -> BusDuration {
        self.waited.iter().copied().max().unwrap_or_default()
    }

    /// The window of the wait that is running, from 1, or 0 when no wait
    /// that names one runs (Goal 13, D143). In a `parallel`, the first in
    /// the tree's order. Never allocates.
    pub fn window<L: Copy, C>(&self, tree: &Tree<L, C>) -> u8 {
        if !self.is_running() {
            return 0;
        }
        tree.nodes()
            .iter()
            .zip(&self.status)
            .find_map(|(node, status)| {
                (node.window != 0 && *status == NodeStatus::Running).then_some(node.window)
            })
            .unwrap_or(0)
    }

    /// The running `hold` node, if any: one at most, as a `hold` is never
    /// inside a `parallel` or another `hold`.
    fn running_hold<L: Copy, C>(&self, tree: &Tree<L, C>) -> Option<(usize, u8)> {
        tree.nodes()
            .iter()
            .enumerate()
            .take(MAX_NODES)
            .find_map(|(n, node)| match node.kind {
                Kind::Hold { max_retries } if self.status[n] == NodeStatus::Running => {
                    Some((n, max_retries))
                }
                _ => None,
            })
    }

    /// The `hold` node that has caught something and not been retried,
    /// while the run is running.
    pub fn held<L: Copy, C>(&self, tree: &Tree<L, C>) -> Option<Held> {
        if !self.is_running() {
            return None;
        }
        let (n, max) = self.running_hold(tree)?;
        let phase = self.count[n];
        (phase != CHILD).then(|| Held {
            node: NodeId(n as u16),
            waiting: phase == WAITING,
            retries_left: max.saturating_sub(self.retries[n]),
            failed_at: self.caught,
        })
    }

    /// The caller's fault or trip (Goal 11, D117): the running `hold` node,
    /// if its child is running, halts it and runs `on_hold` from the next
    /// tick. See [`Caught`].
    pub fn catch<L: Copy, C>(
        &mut self,
        tree: &Tree<L, C>,
        leaves: &mut impl Leaves<L, C>,
    ) -> Caught {
        if !self.is_running() {
            return Caught::NoHold;
        }
        let Some((n, _)) = self.running_hold(tree) else {
            return Caught::NoHold;
        };
        if self.count[n] != CHILD {
            return Caught::AlreadyHeld(NodeId(n as u16));
        }
        self.halt_node(tree, leaves, n + 1);
        self.count[n] = ON_HOLD;
        self.caught = None;
        Caught::Holding(NodeId(n as u16))
    }

    /// Run the held child again from its start, from the next tick. Its
    /// counting waits keep their count. Refused while nothing waits, and
    /// when the node's `max_retries` are used up in this run.
    pub fn retry<L: Copy, C>(&mut self, tree: &Tree<L, C>) -> Result<(), RetryRefused> {
        let held = self.held(tree).ok_or(RetryRefused::NotHeld)?;
        if !held.waiting {
            return Err(RetryRefused::StillHolding);
        }
        if held.retries_left == 0 {
            return Err(RetryRefused::NoRetriesLeft);
        }
        let n = held.node.index();
        self.retries[n] = self.retries[n].saturating_add(1);
        self.count[n] = CHILD;
        self.caught = None;
        Ok(())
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
        let mut status = self.node(tree, leaves, usize::from(self.root), now);
        if self.hold_failed {
            // Nothing above a `hold` runs alongside it, so nothing is left
            // running.
            status = Status::Failure;
        }
        self.result = Some(status);
        status
    }

    /// Stop the run where it is. Every Running leaf is told through
    /// [`Leaves::halt`], and every Running node becomes Idle; finished
    /// nodes keep their status. Does nothing if the run is not running.
    pub fn halt<L: Copy, C>(&mut self, tree: &Tree<L, C>, leaves: &mut impl Leaves<L, C>) {
        if self.is_running() {
            self.halt_node(tree, leaves, usize::from(self.root));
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
                Kind::Sequence | Kind::Selector | Kind::All => n as u32 + 1,
                _ => 0,
            };
            if let Kind::WaitWhile { .. } = node.kind {
                // Its count is kept: only the gaps start afresh.
                self.last[n] = now;
                self.lost[n] = None;
            }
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
                    if status == Status::Running || status == stop || self.hold_failed {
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
            Kind::All => {
                origin = false;
                let mut child = self.count[n] as usize;
                loop {
                    let status = self.node(tree, leaves, child, now);
                    if status == Status::Running || self.hold_failed {
                        break status;
                    }
                    child = tree.end(child);
                    if child >= end {
                        // Each child keeps its last status until the node
                        // is entered again.
                        let mut failed = false;
                        let mut c = n + 1;
                        while c < end {
                            failed |= self.status[c] == NodeStatus::Failure;
                            c = tree.end(c);
                        }
                        break if failed {
                            Status::Failure
                        } else {
                            Status::Success
                        };
                    }
                    self.count[n] = child as u32;
                }
            }
            Kind::Hold { .. } => {
                origin = false;
                let (child, on_hold) = (n + 1, tree.end(n + 1));
                let mut status = Status::Running;
                if self.count[n] == CHILD {
                    match self.node(tree, leaves, child, now) {
                        Status::Failure => {
                            self.caught = self.failed;
                            self.count[n] = ON_HOLD;
                        }
                        other => status = other,
                    }
                }
                if self.count[n] == ON_HOLD {
                    match self.node(tree, leaves, on_hold, now) {
                        Status::Success => self.count[n] = WAITING,
                        Status::Failure => {
                            self.hold_failed = true;
                            status = Status::Failure;
                        }
                        Status::Running => {}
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
                            // The next step's counting waits start at zero.
                            self.waited[n + 1..end].fill(BusDuration::ZERO);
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
            Kind::WaitWhile {
                time,
                first,
                len,
                grace,
            } => match resolve(time, leaves) {
                None => Status::Failure,
                Some(duration) => {
                    if all_hold(tree, leaves, first, len) {
                        let gap = now.since(self.last[n]);
                        self.waited[n] = BusDuration(self.waited[n].0.saturating_add(gap.0));
                        self.lost[n] = None;
                    } else if self.lost[n].is_none() {
                        self.lost[n] = Some(now);
                    }
                    self.last[n] = now;
                    if self.waited[n] >= duration {
                        self.waited[n] = BusDuration::ZERO;
                        Status::Success
                    } else if self.lost[n].is_some_and(|since| now.since(since) >= grace) {
                        Status::Failure
                    } else {
                        Status::Running
                    }
                }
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
