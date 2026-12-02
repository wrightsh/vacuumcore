//! A scripted outside world for the engine tests.
#![allow(dead_code)]

use vc_bt::{LeafTick, Leaves, NodeId, ParamId, Spec, Status, Tree};
use vc_device::{BusDuration, BusTime};

/// A leaf is a letter. What it returns comes from [`World::script`].
pub type Leaf = char;
/// A condition is an index into [`World::conditions`].
pub type Cond = usize;

pub type S = Spec<Leaf, Cond>;
pub type T = Tree<Leaf, Cond>;

pub const N: usize = 8;

/// Fixed in size, so the no-allocation test can use it too.
pub struct World {
    /// Per leaf `a`..: Running for this many ticks, then `ends`.
    pub running_for: [u32; N],
    pub ends: [Status; N],
    pub conditions: [bool; N],
    /// How often each leaf was ticked and halted.
    pub ticks: [u32; N],
    pub halts: [u32; N],
    /// The `ticks` value each leaf last saw.
    pub last: [Option<LeafTick>; N],
    /// Time parameter `n`'s value; `None` cannot be read.
    pub times: [Option<BusDuration>; N],
    /// How many steps the recipe has.
    pub steps: Option<u8>,
    /// The step each tick of leaf `a` saw, in order.
    pub step: u8,
    pub seen: [u8; N],
    pub seen_len: usize,
    /// How often the engine said a step began.
    pub step_calls: u32,
}

impl Default for World {
    fn default() -> Self {
        World {
            running_for: [0; N],
            ends: [Status::Success; N],
            conditions: [false; N],
            ticks: [0; N],
            halts: [0; N],
            last: [None; N],
            times: [None; N],
            steps: None,
            step: 0,
            seen: [0; N],
            seen_len: 0,
            step_calls: 0,
        }
    }
}

pub fn slot(leaf: Leaf) -> usize {
    (leaf as usize - 'a' as usize) % N
}

impl World {
    /// Leaf `leaf` is Running for `ticks` ticks and then returns `ends`.
    pub fn script(&mut self, leaf: Leaf, ticks: u32, ends: Status) {
        self.running_for[slot(leaf)] = ticks;
        self.ends[slot(leaf)] = ends;
    }

    pub fn ticked(&self, leaf: Leaf) -> u32 {
        self.ticks[slot(leaf)]
    }

    pub fn halted(&self, leaf: Leaf) -> u32 {
        self.halts[slot(leaf)]
    }
}

impl Leaves<Leaf, Cond> for World {
    fn holds(&mut self, condition: &Cond) -> bool {
        self.conditions[*condition % N]
    }

    fn tick(&mut self, _node: NodeId, leaf: &Leaf, at: LeafTick) -> Status {
        let n = slot(*leaf);
        if n == 0 && self.seen_len < N {
            self.seen[self.seen_len] = self.step;
            self.seen_len += 1;
        }
        self.ticks[n] += 1;
        self.last[n] = Some(at);
        if at.ticks < self.running_for[n] {
            Status::Running
        } else {
            self.ends[n]
        }
    }

    fn halt(&mut self, _node: NodeId, leaf: &Leaf) {
        self.halts[slot(*leaf)] += 1;
    }

    fn time(&mut self, param: ParamId) -> Option<BusDuration> {
        self.times[usize::from(param.0) % N]
    }

    fn steps(&mut self) -> Option<u8> {
        self.steps
    }

    fn step(&mut self, step: u8) {
        self.step = step;
        self.step_calls += 1;
    }
}

pub fn ms(n: u64) -> BusTime {
    BusTime(BusDuration::from_millis(n).as_nanos())
}

pub fn build(spec: S) -> T {
    Tree::build(spec).expect("the tree builds")
}

pub fn leaf(c: char) -> S {
    Spec::Leaf(c)
}
