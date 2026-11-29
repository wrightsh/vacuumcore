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
}

impl Request {
    pub fn new(seq: u32, command: Command) -> Self {
        Self { seq, command }
    }
}

/// A request numbered 0, for a client that does not match outcomes to
/// requests (tests, examples).
impl From<Command> for Request {
    fn from(command: Command) -> Self {
        Self { seq: 0, command }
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
    /// A Stop for an owner that is running nothing.
    NotRunning,
    /// A load would change a behavior that is running, or the states of
    /// an owner that is running one.
    BehaviorRunning,
}

impl RejectReason {
    /// Short text for the command log and the screen.
    pub fn text(self) -> &'static str {
        match self {
            RejectReason::UnknownTarget => "unknown target",
            RejectReason::WrongKind => "wrong kind",
            RejectReason::OwnedByDevice => "owned by a device",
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
