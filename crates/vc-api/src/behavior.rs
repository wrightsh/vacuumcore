//! What a behavior tree's own nodes and conditions are, once a behavior
//! file has been checked and compiled (Goal 7, D72 to D74).
//!
//! The engine in `vc-bt` knows the standard nodes. A [`Leaf`] is one of
//! ours: set the owner's state, send device commands, or run a system's
//! behavior. A [`Condition`] is what a `check` or a `wait_until` reads.
//! Both are `Copy` and name things by index, so a compiled tree can be
//! handed to the cyclic task whole and ticked without allocating.

use vc_device::BusDuration;

use crate::{ConditionState, DeviceCommand, DeviceId, SignalId};

/// The most commands in one `command` node.
pub const MAX_COMMANDS: usize = 8;
/// The most behaviors one owner can have.
pub const MAX_BEHAVIORS: usize = 32;
/// The most states one owner can declare, `unknown` not counted.
pub const MAX_STATES: usize = 16;

/// The name of the tool as an owner. No system can have it.
pub const TOOL: &str = "tool";
/// The state every owner starts in and returns to when what a behavior
/// claimed can no longer be trusted (D74). No file can name it.
pub const UNKNOWN: &str = "unknown";

/// Who a behavior belongs to: the tool, or one declared system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Tool,
    /// An index into the device file's systems.
    System(u16),
}

/// One of an owner's declared states, by its place in the owner's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StateId(pub u8);

/// One of an owner's behaviors, by its place in the owner's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BehaviorId(pub u8);

/// One command of a `command` node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeCommand {
    /// A device of the tree's own system.
    pub device: DeviceId,
    pub command: DeviceCommand,
    /// The settled state to wait for after the command is taken.
    pub until: Option<ConditionState>,
}

/// A node of ours in a compiled tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leaf {
    /// Set the owner's state.
    SetState(StateId),
    /// System trees only: send every command in one cycle, then wait for
    /// each `until`.
    Command {
        /// The commands, in file order, then `None`s.
        commands: [Option<NodeCommand>; MAX_COMMANDS],
        timeout: Option<BusDuration>,
    },
    /// Tool trees only: run one behavior of one system.
    Run { system: u16, behavior: BehaviorId },
}

impl Leaf {
    /// The commands of a `command` node, in file order; none for others.
    pub fn commands(&self) -> impl Iterator<Item = &NodeCommand> {
        let commands: &[Option<NodeCommand>] = match self {
            Leaf::Command { commands, .. } => commands,
            _ => &[],
        };
        commands.iter().flatten()
    }
}

/// What a `check` or a `wait_until` reads. It holds only when positively
/// true (D65): the rules are [`ConditionState::holds`] and
/// [`pressure_holds`](crate::interlock::pressure_holds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Condition {
    /// System trees: the device is in this settled state.
    State {
        device: DeviceId,
        state: ConditionState,
    },
    /// System trees: the gauge has a valid reading on that side of the
    /// thresholds, in its own unit.
    Pressure {
        device: DeviceId,
        above: Option<f32>,
        below: Option<f32>,
    },
    /// System trees: the digital input is valid and reads `on`.
    Signal { signal: SignalId, on: bool },
    /// Tool trees: the system is in this declared state.
    SystemState { system: u16, state: StateId },
}

/// A compiled behavior.
pub type Tree = vc_bt::Tree<Leaf, Condition>;
