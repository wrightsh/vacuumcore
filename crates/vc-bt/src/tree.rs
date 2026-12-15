//! A tree as written ([`Spec`]) and as run ([`Tree`]).

use vc_device::BusDuration;

use crate::{MAX_CONDITIONS, MAX_DEPTH, MAX_NODES, MAX_RETRIES, MAX_WINDOWS};

/// A node's place in its tree's array. The root is 0 and the nodes are in
/// the order they are written (parent first, then its children in order),
/// so an index is stable for as long as the tree is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u16);

impl NodeId {
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// One of a recipe's parameters, by its place in the behavior's shape:
/// the run parameters first, then the step parameters (Goal 9, D98). The
/// engine only hands it back to the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParamId(pub u8);

/// One of a system's settings, by its place in the system's declaration
/// (Goal 13, D141). The engine only hands it back to the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SettingId(pub u8);

/// How long a `wait` waits or a timeout runs: a time in the file, or a
/// parameter or a setting the caller looks up when the node needs it
/// ([`Leaves::time`](crate::Leaves::time),
/// [`Leaves::setting_time`](crate::Leaves::setting_time)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Time {
    Fixed(BusDuration),
    Param(ParamId),
    Setting(SettingId),
}

impl From<BusDuration> for Time {
    fn from(duration: BusDuration) -> Self {
        Time::Fixed(duration)
    }
}

/// A tree as it is written: nested, and free to allocate. `L` is the
/// caller's leaf and `C` its condition.
#[derive(Debug, Clone, PartialEq)]
pub enum Spec<L, C> {
    /// Runs its children in order; fails at the first that fails.
    Sequence(Vec<Spec<L, C>>),
    /// Runs its children in order; succeeds at the first that succeeds.
    Selector(Vec<Spec<L, C>>),
    /// Runs its children together; fails when one fails.
    Parallel(Vec<Spec<L, C>>),
    /// Runs its children in order, going on past one that fails; fails at
    /// the end if any did (Goal 11, D118).
    All(Vec<Spec<L, C>>),
    /// Runs `child`. When it fails, or the caller hands the node a fault
    /// through [`Run::catch`](crate::Run::catch), it halts the child, runs
    /// `on_hold`, and waits, Running, for [`Run::retry`](crate::Run::retry)
    /// to run the child again. At most `max_retries` retries in a run.
    /// `on_hold` failing fails the whole run (Goal 11, D118). Never inside
    /// a `parallel` or another `hold`.
    Hold {
        max_retries: u8,
        child: Box<Spec<L, C>>,
        on_hold: Box<Spec<L, C>>,
    },
    /// Runs its child `times` times, or without end when `None`.
    Repeat {
        times: Option<u32>,
        child: Box<Spec<L, C>>,
    },
    /// Success becomes Failure and the reverse.
    Invert(Box<Spec<L, C>>),
    /// Runs its child once for each step of the recipe, in order (Goal 9,
    /// D98); the caller says how many and is told which is running.
    Steps(Box<Spec<L, C>>),
    Success,
    Failure,
    /// Running for this long, then Success.
    Wait(Time),
    /// A wait that counts only in ticks where every condition holds, and
    /// fails once they have not held for `grace` (at once with zero). Its
    /// count is kept when a `hold` above it retries (Goal 11, D119).
    WaitWhile {
        time: Time,
        conditions: Vec<C>,
        grace: BusDuration,
    },
    /// Success if every condition holds now, otherwise Failure.
    Check(Vec<C>),
    /// Running until every condition holds; Failure after `timeout`.
    WaitUntil {
        conditions: Vec<C>,
        timeout: Option<Time>,
    },
    /// The caller's own node.
    Leaf(L),
    /// A `Wait` or a `WaitWhile` that names window `window`, from 1 to
    /// [`MAX_WINDOWS`], while it runs (Goal 13, D143). It adds no node of
    /// its own: the wait carries the number ([`Tree::window`]).
    Window {
        window: u8,
        wait: Box<Spec<L, C>>,
    },
}

/// What a node is, in the compiled tree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind<L> {
    Sequence,
    Selector,
    Parallel,
    All,
    /// Its child is the next node and its `on_hold` the child's next
    /// sibling.
    Hold {
        max_retries: u8,
    },
    Repeat {
        /// `None`: without end.
        times: Option<u32>,
    },
    Invert,
    Steps,
    Success,
    Failure,
    Wait(Time),
    /// Conditions `first .. first + len` of [`Tree::conditions`].
    WaitWhile {
        time: Time,
        first: u16,
        len: u8,
        grace: BusDuration,
    },
    /// Conditions `first .. first + len` of [`Tree::conditions`].
    Check {
        first: u16,
        len: u8,
    },
    WaitUntil {
        first: u16,
        len: u8,
        timeout: Option<Time>,
    },
    Leaf(L),
}

/// One node of a compiled tree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Node<L> {
    pub kind: Kind<L>,
    /// One past the last node of this node's sub-tree. Its first child, if
    /// it has one, is the next node; a child's next sibling is at the
    /// child's own `end`.
    pub(crate) end: u16,
    /// The window a wait names, from 1; 0 for none (Goal 13).
    pub(crate) window: u8,
}

/// Why a [`Spec`] cannot be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("more than {MAX_NODES} nodes")]
    TooManyNodes,
    #[error("deeper than {MAX_DEPTH} levels")]
    TooDeep,
    #[error("needs at least one child")]
    NoChildren,
    #[error("needs at least two children")]
    OneChild,
    #[error("`times` must be at least 1")]
    ZeroTimes,
    #[error("needs at least one condition")]
    NoConditions,
    #[error("more than {MAX_CONDITIONS} conditions")]
    TooManyConditions,
    #[error("`max_retries` must be at most {MAX_RETRIES}")]
    TooManyRetries,
    #[error("a `hold` cannot be inside a `parallel`")]
    HoldInParallel,
    #[error("a `hold` cannot be inside another `hold`")]
    HoldInHold,
    #[error("a `hold` cannot be inside `on_abort`")]
    HoldInAbort,
    #[error("only a `wait` names a window")]
    WindowNotWait,
    #[error("a window is numbered from 1 to {MAX_WINDOWS}")]
    BadWindow,
}

/// A [`Problem`] and the node it is at: the child numbers from the root
/// down, empty for the root. A `hold` node's child is its child 0 and its
/// `on_hold` its child 1.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{problem} (at {})", path_text(*on_abort, path))]
pub struct BuildError {
    pub problem: Problem,
    pub path: Vec<usize>,
    /// The node is in the `on_abort` tree, and `path` is from its root.
    pub on_abort: bool,
}

fn path_text(on_abort: bool, path: &[usize]) -> String {
    let root = if on_abort { "on_abort" } else { "root" };
    path.iter().fold(String::from(root), |mut text, n| {
        text.push_str(&format!(".children[{n}]"));
        text
    })
}

/// A compiled tree: every node in one array, never changed after it is
/// built. It is handed to the cyclic task whole. It may carry a second
/// root, the `on_abort` tree, in the same array after the first root's
/// nodes (Goal 11, D116).
#[derive(Debug, Clone, PartialEq)]
pub struct Tree<L, C> {
    nodes: Box<[Node<L>]>,
    conditions: Box<[C]>,
}

impl<L: Copy, C> Tree<L, C> {
    /// Compile `spec`, checking the limits and the child counts. Allocates;
    /// call it outside the real-time thread.
    pub fn build(spec: Spec<L, C>) -> Result<Self, BuildError> {
        Self::build_with(spec, None)
    }

    /// Compile `spec` and, after it in the same array, the `on_abort`
    /// tree, which may hold no `hold` node. Both count towards
    /// [`MAX_NODES`].
    pub fn build_with(spec: Spec<L, C>, on_abort: Option<Spec<L, C>>) -> Result<Self, BuildError> {
        let mut builder = Builder {
            nodes: Vec::new(),
            conditions: Vec::new(),
            path: Vec::new(),
            parallels: 0,
            holds: 0,
            on_abort: false,
        };
        builder.add(spec)?;
        if let Some(on_abort) = on_abort {
            builder.on_abort = true;
            builder.add(on_abort)?;
        }
        Ok(Tree {
            nodes: builder.nodes.into(),
            conditions: builder.conditions.into(),
        })
    }

    /// The number of nodes; at least 1 and at most [`MAX_NODES`].
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// The root of the `on_abort` tree, if it was built with one.
    pub fn on_abort(&self) -> Option<NodeId> {
        let at = self.end(0);
        // At most MAX_NODES nodes, so it fits.
        (at < self.nodes.len()).then_some(NodeId(at as u16))
    }

    /// Never true: a tree has a root.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn nodes(&self) -> &[Node<L>] {
        &self.nodes
    }

    pub fn node(&self, id: NodeId) -> Option<&Node<L>> {
        self.nodes.get(id.index())
    }

    /// The window node `id` names while it runs, from 1; 0 for none
    /// (Goal 13, D143).
    pub fn window(&self, id: NodeId) -> u8 {
        self.node(id).map_or(0, |n| n.window)
    }

    /// The children of `id`, in order.
    pub fn children(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let end = self.end(id.index());
        let mut next = id.index() + 1;
        std::iter::from_fn(move || {
            (next < end).then(|| {
                let child = next;
                next = self.end(child);
                NodeId(child as u16)
            })
        })
    }

    /// The conditions of a `check` or `wait_until` node; empty for others.
    pub fn conditions(&self, id: NodeId) -> &[C] {
        match self.node(id).map(|n| n.kind) {
            Some(
                Kind::Check { first, len }
                | Kind::WaitUntil { first, len, .. }
                | Kind::WaitWhile { first, len, .. },
            ) => self.condition_range(first, len),
            _ => &[],
        }
    }

    pub(crate) fn condition_range(&self, first: u16, len: u8) -> &[C] {
        let first = usize::from(first);
        self.conditions
            .get(first..first + usize::from(len))
            .unwrap_or(&[])
    }

    /// The child and the `on_hold` of a `hold` node; `None` for others.
    pub fn hold_parts(&self, id: NodeId) -> Option<(NodeId, NodeId)> {
        match self.node(id)?.kind {
            Kind::Hold { .. } => {
                let child = id.index() + 1;
                // Built with both, and at most MAX_NODES nodes.
                Some((NodeId(child as u16), NodeId(self.end(child) as u16)))
            }
            _ => None,
        }
    }

    /// Whether `node` is in the sub-tree of `root`, `root` included.
    pub fn contains(&self, root: NodeId, node: NodeId) -> bool {
        node >= root && node.index() < self.end(root.index())
    }

    /// One past node `n`'s sub-tree; `n` itself if there is no such node,
    /// so a loop over its children ends at once.
    pub(crate) fn end(&self, n: usize) -> usize {
        self.nodes.get(n).map_or(n, |node| usize::from(node.end))
    }
}

struct Builder<L, C> {
    nodes: Vec<Node<L>>,
    conditions: Vec<C>,
    path: Vec<usize>,
    /// How many `parallel` and `hold` nodes are above the node being added.
    parallels: usize,
    holds: usize,
    /// Adding the `on_abort` tree.
    on_abort: bool,
}

impl<L: Copy, C> Builder<L, C> {
    fn fail<T>(&self, problem: Problem) -> Result<T, BuildError> {
        Err(BuildError {
            problem,
            path: self.path.clone(),
            on_abort: self.on_abort,
        })
    }

    fn add(&mut self, spec: Spec<L, C>) -> Result<(), BuildError> {
        if self.path.len() >= MAX_DEPTH {
            return self.fail(Problem::TooDeep);
        }
        if self.nodes.len() >= MAX_NODES {
            return self.fail(Problem::TooManyNodes);
        }
        let (window, spec) = match spec {
            Spec::Window { window, wait } => (window, *wait),
            spec => (0, spec),
        };
        if window > MAX_WINDOWS || matches!(spec, Spec::Window { window: 0, .. }) {
            return self.fail(Problem::BadWindow);
        }
        let (kind, children) = match spec {
            Spec::Sequence(c) => (Kind::Sequence, c),
            Spec::Selector(c) => (Kind::Selector, c),
            Spec::Parallel(c) => (Kind::Parallel, c),
            Spec::All(c) => (Kind::All, c),
            Spec::Hold {
                max_retries,
                child,
                on_hold,
            } => (Kind::Hold { max_retries }, vec![*child, *on_hold]),
            Spec::Repeat { times, child } => (Kind::Repeat { times }, vec![*child]),
            Spec::Invert(child) => (Kind::Invert, vec![*child]),
            Spec::Steps(child) => (Kind::Steps, vec![*child]),
            Spec::Success => (Kind::Success, Vec::new()),
            Spec::Failure => (Kind::Failure, Vec::new()),
            Spec::Wait(duration) => (Kind::Wait(duration), Vec::new()),
            Spec::WaitWhile {
                time,
                conditions,
                grace,
            } => {
                let (first, len) = self.add_conditions(conditions)?;
                let kind = Kind::WaitWhile {
                    time,
                    first,
                    len,
                    grace,
                };
                (kind, Vec::new())
            }
            Spec::Check(conditions) => {
                let (first, len) = self.add_conditions(conditions)?;
                (Kind::Check { first, len }, Vec::new())
            }
            Spec::WaitUntil {
                conditions,
                timeout,
            } => {
                let (first, len) = self.add_conditions(conditions)?;
                let kind = Kind::WaitUntil {
                    first,
                    len,
                    timeout,
                };
                (kind, Vec::new())
            }
            Spec::Leaf(leaf) => (Kind::Leaf(leaf), Vec::new()),
            // A window around a window.
            Spec::Window { .. } => return self.fail(Problem::WindowNotWait),
        };
        if window != 0 && !matches!(kind, Kind::Wait(_) | Kind::WaitWhile { .. }) {
            return self.fail(Problem::WindowNotWait);
        }
        match kind {
            Kind::Sequence | Kind::Selector | Kind::All if children.is_empty() => {
                return self.fail(Problem::NoChildren);
            }
            Kind::Parallel if children.len() < 2 => return self.fail(Problem::OneChild),
            Kind::Repeat { times: Some(0) } => return self.fail(Problem::ZeroTimes),
            Kind::Hold { .. } if self.parallels > 0 => return self.fail(Problem::HoldInParallel),
            Kind::Hold { .. } if self.holds > 0 => return self.fail(Problem::HoldInHold),
            Kind::Hold { .. } if self.on_abort => return self.fail(Problem::HoldInAbort),
            Kind::Hold { max_retries } if max_retries > MAX_RETRIES => {
                return self.fail(Problem::TooManyRetries);
            }
            _ => {}
        }
        let at = self.nodes.len();
        self.nodes.push(Node {
            kind,
            end: 0,
            window,
        });
        let (parallel, hold) = (
            matches!(kind, Kind::Parallel),
            matches!(kind, Kind::Hold { .. }),
        );
        self.parallels += usize::from(parallel);
        self.holds += usize::from(hold);
        for (n, child) in children.into_iter().enumerate() {
            self.path.push(n);
            self.add(child)?;
            self.path.pop();
        }
        self.parallels -= usize::from(parallel);
        self.holds -= usize::from(hold);
        // At most MAX_NODES, so it fits.
        self.nodes[at].end = self.nodes.len() as u16;
        Ok(())
    }

    fn add_conditions(&mut self, conditions: Vec<C>) -> Result<(u16, u8), BuildError> {
        if conditions.is_empty() {
            return self.fail(Problem::NoConditions);
        }
        if conditions.len() > MAX_CONDITIONS {
            return self.fail(Problem::TooManyConditions);
        }
        // At most MAX_NODES * MAX_CONDITIONS conditions, so both fit.
        let first = self.conditions.len() as u16;
        let len = conditions.len() as u8;
        self.conditions.extend(conditions);
        Ok((first, len))
    }
}
