//! A valve: a two-position device plus the knowledge of which way round it
//! is plumbed. It adds no states and no timers of its own.

use crate::time::{BusDuration, BusTime};
use crate::two_position::{
    FaultCause, OnFault, TwoPosition, TwoPositionCommand, TwoPositionConfig, TwoPositionInputs,
    TwoPositionState, TwoPositionStatus,
};

/// The valve's position with its output off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Normally {
    Closed,
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValveConfig {
    pub normally: Normally,
    pub open_timeout: BusDuration,
    pub close_timeout: BusDuration,
    pub input_filter: BusDuration,
    pub on_fault: OnFault,
    /// `Some`: no open switch. Opening completes after this long and cannot
    /// time out.
    pub open_travel: Option<BusDuration>,
    /// `Some`: no closed switch.
    pub close_travel: Option<BusDuration>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValveInputs {
    pub open: bool,
    pub closed: bool,
    pub valid: bool,
    pub bus_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValveCommand {
    Open,
    Close,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValveState {
    Open,
    Closed,
    Opening,
    Closing,
    Fault,
}

impl ValveState {
    /// Why this state refuses `command`, or `None` if it accepts it. The
    /// rule is the two-position device's; which way round the valve is
    /// plumbed makes no difference to it.
    pub fn refusal(self, command: ValveCommand) -> Option<&'static str> {
        let state = match self {
            ValveState::Open => TwoPositionState::Actuated,
            ValveState::Closed => TwoPositionState::Rest,
            ValveState::Opening => TwoPositionState::Actuating,
            ValveState::Closing => TwoPositionState::Returning,
            ValveState::Fault => TwoPositionState::Fault,
        };
        let command = match command {
            ValveCommand::Open => TwoPositionCommand::Actuate,
            ValveCommand::Close => TwoPositionCommand::Return,
            ValveCommand::Reset => TwoPositionCommand::Reset,
        };
        state.refusal(command)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValveFault {
    OpenTimeout,
    CloseTimeout,
    BothInputs,
    PositionLost,
    IoInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValveStep {
    pub output: bool,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValveStatus {
    pub state: ValveState,
    pub fault: Option<ValveFault>,
    pub output: bool,
    pub elapsed: Option<BusDuration>,
    pub timeout: Option<BusDuration>,
    pub last_open: Option<BusDuration>,
    pub last_close: Option<BusDuration>,
}

#[derive(Debug, Clone)]
pub struct Valve {
    normally: Normally,
    inner: TwoPosition,
}

impl Valve {
    pub fn new(config: ValveConfig) -> Self {
        let (actuate_timeout, return_timeout, actuated_travel, rest_travel) = match config.normally
        {
            Normally::Closed => (
                config.open_timeout,
                config.close_timeout,
                config.open_travel,
                config.close_travel,
            ),
            Normally::Open => (
                config.close_timeout,
                config.open_timeout,
                config.close_travel,
                config.open_travel,
            ),
        };
        Valve {
            normally: config.normally,
            inner: TwoPosition::new(TwoPositionConfig {
                actuate_timeout,
                return_timeout,
                input_filter: config.input_filter,
                on_fault: config.on_fault,
                actuated_travel,
                rest_travel,
            }),
        }
    }

    /// One cycle. Returns the output level to write.
    pub fn step(
        &mut self,
        now: BusTime,
        inputs: ValveInputs,
        command: Option<ValveCommand>,
    ) -> ValveStep {
        let (rest, actuated) = match self.normally {
            Normally::Closed => (inputs.closed, inputs.open),
            Normally::Open => (inputs.open, inputs.closed),
        };
        let command = command.map(|c| match (c, self.normally) {
            (ValveCommand::Reset, _) => TwoPositionCommand::Reset,
            (ValveCommand::Open, Normally::Closed) | (ValveCommand::Close, Normally::Open) => {
                TwoPositionCommand::Actuate
            }
            (ValveCommand::Close, Normally::Closed) | (ValveCommand::Open, Normally::Open) => {
                TwoPositionCommand::Return
            }
        });
        let r = self.inner.step(
            now,
            TwoPositionInputs {
                rest,
                actuated,
                valid: inputs.valid,
                bus_lost: inputs.bus_lost,
            },
            command,
        );
        ValveStep {
            output: r.output,
            command_rejected: r.command_rejected,
        }
    }

    /// The command that leaves the output off: `Close` for a normally
    /// closed valve, `Open` for a normally open one.
    pub fn rest_command(&self) -> ValveCommand {
        match self.normally {
            Normally::Closed => ValveCommand::Close,
            Normally::Open => ValveCommand::Open,
        }
    }

    /// See [`TwoPosition::clear_output`].
    pub fn clear_output(&mut self) {
        self.inner.clear_output();
    }

    pub fn status(&self, now: BusTime) -> ValveStatus {
        let s: TwoPositionStatus = self.inner.status(now);
        let closed_normally = self.normally == Normally::Closed;
        // `actuated` is open for a normally-closed valve, closed otherwise.
        let (last_open, last_close) = if closed_normally {
            (s.last_actuate, s.last_return)
        } else {
            (s.last_return, s.last_actuate)
        };
        let state = match (s.state, closed_normally) {
            (TwoPositionState::Fault, _) => ValveState::Fault,
            (TwoPositionState::Rest, true) | (TwoPositionState::Actuated, false) => {
                ValveState::Closed
            }
            (TwoPositionState::Actuated, true) | (TwoPositionState::Rest, false) => {
                ValveState::Open
            }
            (TwoPositionState::Actuating, true) | (TwoPositionState::Returning, false) => {
                ValveState::Opening
            }
            (TwoPositionState::Returning, true) | (TwoPositionState::Actuating, false) => {
                ValveState::Closing
            }
        };
        let fault = s.fault.map(|f| match (f, closed_normally) {
            (FaultCause::ActuateTimeout, true) | (FaultCause::ReturnTimeout, false) => {
                ValveFault::OpenTimeout
            }
            (FaultCause::ReturnTimeout, true) | (FaultCause::ActuateTimeout, false) => {
                ValveFault::CloseTimeout
            }
            (FaultCause::BothInputs, _) => ValveFault::BothInputs,
            (FaultCause::PositionLost, _) => ValveFault::PositionLost,
            (FaultCause::IoInvalid, _) => ValveFault::IoInvalid,
        });
        ValveStatus {
            state,
            fault,
            output: s.output,
            elapsed: s.elapsed,
            timeout: s.timeout,
            last_open,
            last_close,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> BusDuration = BusDuration::from_millis;
    fn t(ms: u64) -> BusTime {
        BusTime(MS(ms).as_nanos())
    }
    fn cfg(normally: Normally) -> ValveConfig {
        ValveConfig {
            normally,
            open_timeout: MS(200),
            close_timeout: MS(300),
            input_filter: MS(50),
            on_fault: OnFault::Off,
            open_travel: None,
            close_travel: None,
        }
    }
    fn closed_in() -> ValveInputs {
        ValveInputs {
            open: false,
            closed: true,
            valid: true,
            bus_lost: false,
        }
    }
    fn open_in() -> ValveInputs {
        ValveInputs {
            open: true,
            closed: false,
            valid: true,
            bus_lost: false,
        }
    }
    fn mid() -> ValveInputs {
        ValveInputs {
            open: false,
            closed: false,
            valid: true,
            bus_lost: false,
        }
    }

    #[test]
    fn the_refusal_rule_matches_step_in_every_state() {
        for normally in [Normally::Closed, Normally::Open] {
            let (rest, far, to_far, back) = match normally {
                Normally::Closed => (
                    closed_in(),
                    open_in(),
                    ValveCommand::Open,
                    ValveCommand::Close,
                ),
                Normally::Open => (
                    open_in(),
                    closed_in(),
                    ValveCommand::Close,
                    ValveCommand::Open,
                ),
            };
            // Each maker leaves the valve in one state.
            let makers: [&dyn Fn(&mut Valve); 5] = [
                &|v| {
                    v.step(t(100), rest, None);
                },
                &|v| {
                    v.step(t(100), rest, Some(to_far));
                },
                &|v| {
                    v.step(t(50), rest, Some(to_far));
                    v.step(t(100), far, None);
                },
                &|v| {
                    v.step(t(50), rest, Some(to_far));
                    v.step(t(60), far, None);
                    v.step(t(100), far, Some(back));
                },
                &|v| {
                    v.step(t(50), rest, Some(to_far));
                    v.step(t(1000), mid(), None);
                },
            ];
            for make in makers {
                for command in [ValveCommand::Open, ValveCommand::Close, ValveCommand::Reset] {
                    let mut v = Valve::new(cfg(normally));
                    v.step(t(0), rest, None);
                    make(&mut v);
                    let state = v.status(t(1000)).state;
                    let r = v.step(t(1001), mid(), Some(command));
                    assert_eq!(
                        r.command_rejected,
                        state.refusal(command).is_some(),
                        "{normally:?} {state:?} {command:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn normally_closed_cycle() {
        let mut v = Valve::new(cfg(Normally::Closed));
        v.step(t(0), closed_in(), None);
        assert_eq!(v.status(t(0)).state, ValveState::Closed);

        let r = v.step(t(10), closed_in(), Some(ValveCommand::Open));
        assert!(r.output, "open energises a normally-closed valve");
        let s = v.status(t(10));
        assert_eq!((s.state, s.timeout), (ValveState::Opening, Some(MS(200))));

        v.step(t(70), open_in(), None);
        let s = v.status(t(70));
        assert_eq!((s.state, s.last_open), (ValveState::Open, Some(MS(60))));

        let r = v.step(t(100), open_in(), Some(ValveCommand::Close));
        assert!(!r.output);
        let s = v.status(t(100));
        assert_eq!((s.state, s.timeout), (ValveState::Closing, Some(MS(300))));
        v.step(t(180), closed_in(), None);
        let s = v.status(t(180));
        assert_eq!(
            (s.state, s.last_close, s.last_open),
            (ValveState::Closed, Some(MS(80)), Some(MS(60)))
        );
    }

    #[test]
    fn normally_open_cycle() {
        let mut v = Valve::new(cfg(Normally::Open));
        v.step(t(0), open_in(), None);
        assert_eq!(v.status(t(0)).state, ValveState::Open);

        let r = v.step(t(10), open_in(), Some(ValveCommand::Close));
        assert!(r.output, "close energises a normally-open valve");
        let s = v.status(t(10));
        assert_eq!((s.state, s.timeout), (ValveState::Closing, Some(MS(300))));

        v.step(t(110), closed_in(), None);
        let s = v.status(t(110));
        assert_eq!((s.state, s.last_close), (ValveState::Closed, Some(MS(100))));

        let r = v.step(t(200), closed_in(), Some(ValveCommand::Open));
        assert!(!r.output);
        let s = v.status(t(200));
        assert_eq!((s.state, s.timeout), (ValveState::Opening, Some(MS(200))));
        v.step(t(250), open_in(), None);
        let s = v.status(t(250));
        assert_eq!((s.state, s.last_open), (ValveState::Open, Some(MS(50))));
    }

    #[test]
    fn timeout_causes_are_named_for_the_valve() {
        for (normally, first_cmd, second_cmd) in [
            (Normally::Closed, ValveCommand::Open, ValveCommand::Close),
            (Normally::Open, ValveCommand::Close, ValveCommand::Open),
        ] {
            // Fault while moving to the actuated position.
            let mut v = Valve::new(cfg(normally));
            let rest = if normally == Normally::Closed {
                closed_in()
            } else {
                open_in()
            };
            v.step(t(0), rest, None);
            v.step(t(10), rest, Some(first_cmd));
            v.step(t(500), mid(), None);
            let want = if first_cmd == ValveCommand::Open {
                ValveFault::OpenTimeout
            } else {
                ValveFault::CloseTimeout
            };
            assert_eq!(v.status(t(500)).fault, Some(want));

            // Fault while moving back to rest.
            let mut v = Valve::new(cfg(normally));
            v.step(t(0), rest, None);
            v.step(t(10), rest, Some(first_cmd));
            let actuated = if normally == Normally::Closed {
                open_in()
            } else {
                closed_in()
            };
            v.step(t(50), actuated, None);
            v.step(t(60), actuated, Some(second_cmd));
            v.step(t(900), mid(), None);
            let want = if second_cmd == ValveCommand::Open {
                ValveFault::OpenTimeout
            } else {
                ValveFault::CloseTimeout
            };
            assert_eq!(v.status(t(900)).fault, Some(want));
        }
    }

    #[test]
    fn commands_rejected_in_fault_and_reset_recovers() {
        let mut v = Valve::new(cfg(Normally::Closed));
        v.step(t(0), closed_in(), None);
        v.step(t(10), closed_in(), Some(ValveCommand::Open));
        v.step(t(210), closed_in(), None);
        assert_eq!(v.status(t(210)).state, ValveState::Fault);
        assert!(
            v.step(t(220), closed_in(), Some(ValveCommand::Open))
                .command_rejected
        );
        assert!(
            v.step(t(220), closed_in(), Some(ValveCommand::Close))
                .command_rejected
        );
        // Output is off after the fault, rest input on: back in service.
        v.step(t(230), closed_in(), Some(ValveCommand::Reset));
        assert_eq!(v.status(t(230)).state, ValveState::Closed);
        assert!(
            v.step(t(240), closed_in(), Some(ValveCommand::Reset))
                .command_rejected
        );
    }

    #[test]
    fn valve_with_no_inputs_takes_exactly_its_travel_time() {
        for normally in [Normally::Closed, Normally::Open] {
            let mut c = cfg(normally);
            c.open_travel = Some(MS(400));
            c.close_travel = Some(MS(250));
            c.open_timeout = MS(1);
            c.close_timeout = MS(1);
            let mut v = Valve::new(c);
            // With no switches, inputs carry nothing.
            let none = mid();
            let mut now = 0;
            // Startup: the return move completes after its travel time.
            let rest_travel = if normally == Normally::Closed {
                250
            } else {
                400
            };
            while v.status(t(now)).state != ValveState::Closed
                && v.status(t(now)).state != ValveState::Open
            {
                v.step(t(now), none, None);
                now += 10;
                assert!(now < 2000);
            }
            assert_eq!(now - 10, rest_travel);

            let (cmd, travel) = if normally == Normally::Closed {
                (ValveCommand::Open, 400)
            } else {
                (ValveCommand::Close, 250)
            };
            let t0 = now;
            v.step(t(t0), none, Some(cmd));
            for k in 1..=60 {
                let s = v.status(t(t0 + k * 10));
                assert_ne!(s.state, ValveState::Fault, "never times out");
                v.step(t(t0 + k * 10), none, None);
                if k * 10 < travel {
                    assert!(matches!(
                        v.status(t(t0 + k * 10)).state,
                        ValveState::Opening | ValveState::Closing
                    ));
                }
            }
            let s = v.status(t(t0 + 600));
            let last = if normally == Normally::Closed {
                s.last_open
            } else {
                s.last_close
            };
            assert_eq!(last, Some(MS(travel)));
        }
    }
}
