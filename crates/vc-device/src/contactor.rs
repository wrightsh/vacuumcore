//! A contactor: a switch for power, moved by one digital output, with an
//! optional auxiliary contact that says whether it is closed (Goal 17,
//! D182). It is a two-position device under its own words, and adds no
//! states and no timers of its own.
//!
//! With the auxiliary contact, one that does not close, does not open (a
//! welded contact), or moves by itself is a fault. Without it, on and off
//! are assumed a set time after the output.
//!
//! Every fault and a lost bus switch the output off. That is equipment
//! protection, not a safety function.

use crate::time::{BusDuration, BusTime};
use crate::two_position::{
    FaultCause, OnFault, TwoPosition, TwoPositionCommand, TwoPositionConfig, TwoPositionInputs,
    TwoPositionState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContactorConfig {
    pub sensing: ContactorSensing,
    /// How long the auxiliary contact may be wrong at rest before it is a
    /// fault. Rides out bounce.
    pub input_filter: BusDuration,
}

/// How it is known to have switched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactorSensing {
    /// By its auxiliary contact, which must follow within this time.
    Contact { timeout: BusDuration },
    /// It is not: it counts as switched after this time.
    Assumed { after: BusDuration },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactorCommand {
    On,
    Off,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactorState {
    Off,
    SwitchingOn,
    On,
    SwitchingOff,
    Fault,
}

impl ContactorState {
    /// Why this state refuses `command`, or `None` if it accepts it.
    pub fn refusal(self, command: ContactorCommand) -> Option<&'static str> {
        let state = match self {
            Self::Off => TwoPositionState::Rest,
            Self::SwitchingOn => TwoPositionState::Actuating,
            Self::On => TwoPositionState::Actuated,
            Self::SwitchingOff => TwoPositionState::Returning,
            Self::Fault => TwoPositionState::Fault,
        };
        state.refusal(command.into())
    }
}

impl From<ContactorCommand> for TwoPositionCommand {
    fn from(command: ContactorCommand) -> Self {
        match command {
            ContactorCommand::On => Self::Actuate,
            ContactorCommand::Off => Self::Return,
            ContactorCommand::Reset => Self::Reset,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactorFault {
    /// It was switched on and its contact did not close.
    OnTimeout,
    /// It was switched off and its contact did not open: it may be welded,
    /// and the power still on.
    OffTimeout,
    /// The contact changed with no command.
    ContactLost,
    /// The input was invalid, or the bus was lost.
    IoInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContactorInputs {
    /// The auxiliary contact is closed. Not looked at without one.
    pub contact: bool,
    pub valid: bool,
    pub bus_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContactorStep {
    pub output: bool,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContactorStatus {
    pub state: ContactorState,
    pub fault: Option<ContactorFault>,
    pub output: bool,
    /// Time spent so far switching. After a timeout, the time it had run.
    pub elapsed: Option<BusDuration>,
    pub timeout: Option<BusDuration>,
    /// How long it last took to switch on, and off.
    pub last_on: Option<BusDuration>,
    pub last_off: Option<BusDuration>,
}

#[derive(Debug, Clone)]
pub struct Contactor {
    inner: TwoPosition,
}

impl Contactor {
    pub fn new(config: ContactorConfig) -> Self {
        let (timeout, travel) = match config.sensing {
            ContactorSensing::Contact { timeout } => (timeout, None),
            // A timeout that never applies is never read.
            ContactorSensing::Assumed { after } => (after, Some(after)),
        };
        Contactor {
            inner: TwoPosition::new(TwoPositionConfig {
                actuate_timeout: timeout,
                return_timeout: timeout,
                input_filter: config.input_filter,
                on_fault: OnFault::Off,
                actuated_travel: travel,
                rest_travel: travel,
            }),
        }
    }

    /// One cycle. Returns the output level to write.
    pub fn step(
        &mut self,
        now: BusTime,
        inputs: ContactorInputs,
        command: Option<ContactorCommand>,
    ) -> ContactorStep {
        // The one contact is the sign of both ends.
        let inputs = TwoPositionInputs {
            rest: !inputs.contact,
            actuated: inputs.contact,
            valid: inputs.valid,
            bus_lost: inputs.bus_lost,
        };
        let r = self.inner.step(now, inputs, command.map(Into::into));
        ContactorStep {
            output: r.output,
            command_rejected: r.command_rejected,
        }
    }

    /// See [`TwoPosition::clear_output`].
    pub fn clear_output(&mut self) {
        self.inner.clear_output();
    }

    pub fn status(&self, now: BusTime) -> ContactorStatus {
        let s = self.inner.status(now);
        ContactorStatus {
            state: match s.state {
                TwoPositionState::Rest => ContactorState::Off,
                TwoPositionState::Actuating => ContactorState::SwitchingOn,
                TwoPositionState::Actuated => ContactorState::On,
                TwoPositionState::Returning => ContactorState::SwitchingOff,
                TwoPositionState::Fault => ContactorState::Fault,
            },
            fault: s.fault.map(|f| match f {
                FaultCause::ActuateTimeout => ContactorFault::OnTimeout,
                FaultCause::ReturnTimeout => ContactorFault::OffTimeout,
                // One contact is never at both ends.
                FaultCause::PositionLost | FaultCause::BothInputs => ContactorFault::ContactLost,
                FaultCause::IoInvalid => ContactorFault::IoInvalid,
            }),
            output: s.output,
            elapsed: s.elapsed,
            timeout: s.timeout,
            last_on: s.last_actuate,
            last_off: s.last_return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ContactorCommand as C;
    use ContactorFault as F;
    use ContactorState as S;

    const MS: fn(u64) -> BusDuration = BusDuration::from_millis;

    fn sensed() -> Contactor {
        Contactor::new(ContactorConfig {
            sensing: ContactorSensing::Contact { timeout: MS(200) },
            input_filter: MS(50),
        })
    }

    fn assumed() -> Contactor {
        Contactor::new(ContactorConfig {
            sensing: ContactorSensing::Assumed { after: MS(100) },
            input_filter: MS(50),
        })
    }

    fn contact(contact: bool) -> ContactorInputs {
        ContactorInputs {
            contact,
            valid: true,
            bus_lost: false,
        }
    }

    /// Steps every 10 ms from `from` to `until` inclusive, the first with
    /// `command`; returns the last output, the state, and the fault.
    fn run(
        k: &mut Contactor,
        from: u64,
        until: u64,
        inputs: ContactorInputs,
        mut command: Option<ContactorCommand>,
    ) -> (bool, S, Option<F>) {
        let mut out = false;
        for t in (from..=until).step_by(10) {
            let now = BusTime(MS(t).as_nanos());
            out = k.step(now, inputs, command.take()).output;
        }
        let s = k.status(BusTime(MS(until).as_nanos()));
        assert_eq!(s.output, out);
        (out, s.state, s.fault)
    }

    fn on() -> Contactor {
        let mut k = sensed();
        assert_eq!(run(&mut k, 0, 0, contact(false), None).1, S::Off);
        run(&mut k, 10, 30, contact(false), Some(C::On));
        assert_eq!(
            run(&mut k, 40, 100, contact(true), None),
            (true, S::On, None)
        );
        k
    }

    #[test]
    fn follows_its_contact_on_and_off() {
        let mut k = on();
        let s = k.status(BusTime(MS(100).as_nanos()));
        assert_eq!(s.last_on, Some(MS(30)));
        assert_eq!(
            run(&mut k, 110, 120, contact(true), Some(C::Off)),
            (false, S::SwitchingOff, None)
        );
        assert_eq!(
            run(&mut k, 130, 200, contact(false), None),
            (false, S::Off, None)
        );
    }

    #[test]
    fn a_contact_that_does_not_close_is_a_fault() {
        let mut k = sensed();
        let open = contact(false);
        assert_eq!(
            run(&mut k, 0, 190, open, Some(C::On)),
            (true, S::SwitchingOn, None)
        );
        assert_eq!(
            run(&mut k, 200, 200, open, None),
            (false, S::Fault, Some(F::OnTimeout))
        );
        assert_eq!(
            run(&mut k, 210, 210, open, Some(C::Reset)),
            (false, S::Off, None)
        );
    }

    /// Welded: the output is off, and the contact stays closed.
    #[test]
    fn a_contact_that_does_not_open_is_a_fault() {
        let mut k = on();
        let closed = contact(true);
        let welded = (false, S::Fault, Some(F::OffTimeout));
        assert_eq!(run(&mut k, 110, 400, closed, Some(C::Off)), welded);
        // Reset does not hide it, and nor does starting the program again.
        assert_eq!(run(&mut k, 410, 700, closed, Some(C::Reset)), welded);
        assert_eq!(run(&mut sensed(), 0, 300, closed, None), welded);
    }

    #[test]
    fn a_contact_that_changes_by_itself_is_a_fault_after_the_filter() {
        let mut k = on();
        assert_eq!(
            run(&mut k, 110, 150, contact(false), None),
            (true, S::On, None)
        );
        run(&mut k, 160, 160, contact(true), None);
        let lost = (false, S::Fault, Some(F::ContactLost));
        assert_eq!(run(&mut k, 170, 300, contact(false), None), lost);
        // Closed by hand, or by a fault in its wiring, while off.
        let mut k = sensed();
        run(&mut k, 0, 0, contact(false), None);
        assert_eq!(run(&mut k, 10, 200, contact(true), None), lost);
    }

    #[test]
    fn without_a_contact_it_is_assumed_after_a_time() {
        let mut k = assumed();
        // Off is assumed too, after the start.
        assert_eq!(run(&mut k, 0, 90, contact(false), None).1, S::SwitchingOff);
        assert_eq!(run(&mut k, 100, 100, contact(false), None).1, S::Off);
        assert_eq!(
            run(&mut k, 200, 290, contact(false), Some(C::On)).1,
            S::SwitchingOn
        );
        assert_eq!(
            run(&mut k, 300, 900, contact(false), None),
            (true, S::On, None)
        );
        assert_eq!(
            run(&mut k, 1000, 1100, contact(false), Some(C::Off)),
            (false, S::Off, None)
        );
    }

    #[test]
    fn a_lost_bus_or_an_invalid_input_switches_it_off() {
        let invalid = ContactorInputs {
            valid: false,
            ..contact(true)
        };
        let lost = ContactorInputs {
            bus_lost: true,
            ..invalid
        };
        for inputs in [invalid, lost] {
            let mut k = on();
            let faulted = (false, S::Fault, Some(F::IoInvalid));
            assert_eq!(run(&mut k, 110, 110, inputs, None), faulted);
            // It does not come on again by itself.
            assert_eq!(run(&mut k, 120, 400, contact(false), None), faulted);
            assert_eq!(
                run(&mut k, 410, 600, contact(false), Some(C::Reset)),
                (false, S::Off, None)
            );
        }
    }

    #[test]
    fn refusals() {
        assert_eq!(S::Fault.refusal(C::Reset), None);
        for command in [C::On, C::Off] {
            assert!(S::Fault.refusal(command).is_some());
            for state in [S::Off, S::SwitchingOn, S::On, S::SwitchingOff] {
                assert_eq!(state.refusal(command), None);
                assert!(state.refusal(C::Reset).is_some());
            }
        }
    }
}
