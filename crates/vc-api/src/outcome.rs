//! Requests on the command queue and the outcomes the cyclic task reports
//! for them (D53).

use crate::Command;

/// A command with the sequence number its client gave it. This is what the
/// command queue carries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Request {
    /// Chosen by the client and returned in the [`Outcome`]. The cyclic
    /// task does not check it for order or uniqueness.
    pub seq: u32,
    pub command: Command,
    /// For a start, the version of the behavior it was checked against: the
    /// [`Load::version`](crate::behavior::Load::version) that filled its slot,
    /// 0 since startup. The task refuses the start when the slot holds another
    /// by then (Goal 25). The gateway sets it on every start. `None` is not
    /// checked: for a task with no gateway (tests, trials).
    pub behavior_version: Option<u32>,
}

impl Request {
    pub fn new(seq: u32, command: Command) -> Self {
        Self {
            seq,
            command,
            behavior_version: None,
        }
    }
}

/// A request numbered 0, for a client that does not match outcomes to
/// requests (tests, examples).
impl From<Command> for Request {
    fn from(command: Command) -> Self {
        Self::new(0, command)
    }
}

/// What the cyclic task did with one request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The request's [`Request::seq`].
    pub seq: u32,
    /// The cycle that handled it.
    pub cycle: u64,
    pub result: CommandResult,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandResult {
    Applied,
    Rejected(RejectReason),
}

/// Why the cyclic task rejected a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    /// No such signal or device.
    UnknownTarget,
    /// The signal is not an output of the command's kind, or the device
    /// does not have the command.
    WrongKind,
    /// The output belongs to a device; only the device writes it.
    OwnedByDevice,
    /// The output is part of a serial port's handshake; only the port
    /// writes it (Goal 17).
    OwnedByPort,
    /// Process data was not being exchanged.
    NotExchanging,
    /// The device already had a command waiting this cycle.
    AlreadyPending,
    /// The value was not a number.
    NotANumber,
    /// The device's state machine refused it in its current state.
    RefusedByDevice,
    /// An All off in the same cycle replaced it before the device ran.
    OverriddenByAllOff,
    /// An interlock of the device blocks it: its conditions did not hold
    /// when the device was about to take it (Goal 6).
    Interlocked,
    /// An interlock override for a device with no interlock that can be
    /// overridden.
    NothingToOverride,
    /// A person's command to a device whose system is in Behavior mode
    /// (Goal 7, D75).
    SystemInBehavior,
    /// A behavior was started on a system in Manual.
    SystemInManual,
    /// The owner is already running a behavior.
    Busy,
    /// A system was switched to Behavior while one of its devices has an
    /// interlock override on.
    OverrideOn,
    /// An Abort, a Retry, or a Halt for an owner that is running
    /// nothing.
    NotRunning,
    /// A load would change a behavior that is running, or the states of
    /// an owner that is running one, or the recipe of a system running a
    /// behavior that needs one.
    BehaviorRunning,
    /// A behavior that needs a recipe was started without one (Goal 9).
    NeedsRecipe,
    /// The recipe a start names is not the table in the system's slot, or
    /// does not fit the behavior (Goal 9).
    RecipeNotLoaded,
    /// The behavior a start names was saved again, deleted, or moved after the
    /// gateway checked the start (Goal 25).
    BehaviorChanged,
    /// An Abort of a behavior marked `"interruptible": false` while it
    /// runs (Goal 11, D122).
    NotInterruptible,
    /// A second Abort while `on_abort` runs (Goal 11).
    AlreadyAborting,
    /// A Retry when no `hold` node holds (Goal 11).
    NotHeld,
    /// A Retry while `on_hold` is still running (Goal 11).
    StillHolding,
    /// A Retry when the `hold` node's `max_retries` are used up (Goal 11).
    NoRetriesLeft,
    /// A Retry while a trip of the system's devices still has its
    /// conditions lost (Goal 11, D117).
    TripLost,
}

impl RejectReason {
    /// Short text for the command log and the screen.
    pub fn text(self) -> &'static str {
        match self {
            RejectReason::UnknownTarget => "unknown target",
            RejectReason::WrongKind => "wrong kind",
            RejectReason::OwnedByDevice => "owned by a device",
            RejectReason::OwnedByPort => "owned by a serial port",
            RejectReason::NotExchanging => "bus not exchanging",
            RejectReason::AlreadyPending => "already pending",
            RejectReason::NotANumber => "not a number",
            RejectReason::RefusedByDevice => "refused by device",
            RejectReason::OverriddenByAllOff => "overridden by all off",
            RejectReason::Interlocked => "interlocked",
            RejectReason::NothingToOverride => "nothing to override",
            RejectReason::SystemInBehavior => "system in behavior mode",
            RejectReason::SystemInManual => "system in manual",
            RejectReason::Busy => "busy",
            RejectReason::OverrideOn => "an interlock override is on",
            RejectReason::NotRunning => "not running",
            RejectReason::BehaviorRunning => "the behavior is running",
            RejectReason::NeedsRecipe => "needs a recipe",
            RejectReason::RecipeNotLoaded => "the recipe is not loaded",
            RejectReason::BehaviorChanged => "the behavior has been changed",
            RejectReason::NotInterruptible => "cannot be interrupted",
            RejectReason::AlreadyAborting => "already aborting",
            RejectReason::NotHeld => "not held",
            RejectReason::StillHolding => "still bringing to rest",
            RejectReason::NoRetriesLeft => "no retries left",
            RejectReason::TripLost => "a trip's conditions are still lost",
        }
    }
}

/// Where the cyclic task puts outcomes.
pub trait OutcomeSink {
    /// Store `outcome`; false if there was no room and it was dropped.
    /// Never blocks.
    fn push(&mut self, outcome: Outcome) -> bool;
}

/// Allocates; for tests, never for the cyclic task.
impl OutcomeSink for Vec<Outcome> {
    fn push(&mut self, outcome: Outcome) -> bool {
        Vec::push(self, outcome);
        true
    }
}

/// Throws outcomes away, for a caller that does not want them. Nothing
/// counts as lost.
#[derive(Clone, Copy, Debug, Default)]
pub struct Discard;

impl OutcomeSink for Discard {
    fn push(&mut self, _: Outcome) -> bool {
        true
    }
}
