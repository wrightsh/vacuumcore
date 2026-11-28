//! A scripted outside world for the engine tests.
#![allow(dead_code)]

use vc_bt::{LeafTick, Leaves, NodeId, Spec, Status, Tree};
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
