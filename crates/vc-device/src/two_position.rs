//! The generic two-position device: one output, two end-position inputs, a
//! timeout each way, and a fault state.

use crate::time::{BusDuration, BusTime};

/// The output level in `Fault`, from the configuration.
///
/// A fault never switches an output on (D172). `Hold` is equipment
/// protection only: bus loss always forces the output off, also when the
/// device was in `Fault` before it, and the cyclic task writes safe values
/// on shutdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnFault {
    Off,
    /// Left as it was when the fault was detected.
    Hold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TwoPositionConfig {
    pub actuate_timeout: BusDuration,
    pub return_timeout: BusDuration,
    /// How long an anomalous input combination must persist before it is a
    /// fault. Rides out switch bounce.
    pub input_filter: BusDuration,
    pub on_fault: OnFault,
    /// `Some`: there is no actuated input. Moving to actuated completes
    /// after this long and cannot time out.
    pub actuated_travel: Option<BusDuration>,
    /// `Some`: there is no rest input. Likewise for moving to rest.
    pub rest_travel: Option<BusDuration>,
}

impl TwoPositionConfig {
    /// Both inputs present, with the given timeouts and a 50 ms filter.
    pub fn new(
        actuate_timeout: BusDuration,
        return_timeout: BusDuration,
        on_fault: OnFault,
    ) -> Self {
        TwoPositionConfig {
            actuate_timeout,
            return_timeout,
            input_filter: BusDuration::from_millis(50),
            on_fault,
            actuated_travel: None,
            rest_travel: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TwoPositionInputs {
    pub rest: bool,
    pub actuated: bool,
    /// False when the bus is lost or an input is flagged invalid.
    pub valid: bool,
    /// True when the bus itself is lost (as opposed to one flagged input).
    pub bus_lost: bool,
}

impl TwoPositionInputs {
    pub fn good(rest: bool, actuated: bool) -> Self {
        TwoPositionInputs {
            rest,
            actuated,
            valid: true,
            bus_lost: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TwoPositionCommand {
    Actuate,
    Return,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TwoPositionState {
    Rest,
    Actuating,
    Actuated,
    Returning,
    Fault,
}

impl TwoPositionState {
    /// Why this state refuses `command`, or `None` if it accepts it. `step`
    /// uses this rule, so a GUI that asks it cannot disagree with the device.
    pub fn refusal(self, command: TwoPositionCommand) -> Option<&'static str> {
        match (self, command) {
            (Self::Fault, TwoPositionCommand::Actuate | TwoPositionCommand::Return) => {
                Some("in fault: reset it first")
            }
            (Self::Fault, TwoPositionCommand::Reset) => None,
            (_, TwoPositionCommand::Reset) => Some("not in fault"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultCause {
    ActuateTimeout,
    ReturnTimeout,
    BothInputs,
    PositionLost,
    IoInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepResult {
    /// The output level to write.
    pub output: bool,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TwoPositionStatus {
    pub state: TwoPositionState,
    pub fault: Option<FaultCause>,
    pub output: bool,
    /// Time spent so far in the current state, when it is a timed one. After
    /// a timeout fault, the time it had run when it fired.
    pub elapsed: Option<BusDuration>,
    /// The timeout that applies to the current state, when it is a timed one.
    pub timeout: Option<BusDuration>,
    /// How long the last completed move to actuated took.
    pub last_actuate: Option<BusDuration>,
    /// How long the last completed move to rest took.
    pub last_return: Option<BusDuration>,
}

#[derive(Debug, Clone)]
pub struct TwoPosition {
    config: TwoPositionConfig,
    state: TwoPositionState,
    fault: Option<FaultCause>,
    output: bool,
    started: bool,
    /// Bus time at which the current moving state began.
    start: BusTime,
    /// Whether arrival in the current moving state is recorded as a
    /// transition time. False after a reversal, a reset, and at startup.
    timed: bool,
    anomaly_since: Option<BusTime>,
    /// Elapsed and timeout as they were when a timeout fault fired.
    frozen: Option<(BusDuration, BusDuration)>,
    last_actuate: Option<BusDuration>,
    last_return: Option<BusDuration>,
}

impl TwoPosition {
    /// A device with its output off. Before the first step it counts as
    /// `Returning`; the first step moves it to `Rest` if the rest input is on.
    pub fn new(config: TwoPositionConfig) -> Self {
        TwoPosition {
            config,
            state: TwoPositionState::Returning,
            fault: None,
            output: false,
            started: false,
            start: BusTime(0),
            timed: false,
            anomaly_since: None,
            frozen: None,
            last_actuate: None,
            last_return: None,
        }
    }

    /// One cycle. Returns the output level to write.
    pub fn step(
        &mut self,
        now: BusTime,
        inputs: TwoPositionInputs,
        command: Option<TwoPositionCommand>,
    ) -> StepResult {
        use TwoPositionCommand as Cmd;
        use TwoPositionState as S;

        if !self.started {
            self.started = true;
            self.start = now;
            if self.config.rest_travel.is_none() && inputs.rest && !self.actuated_sensed(inputs) {
                self.state = S::Rest;
            }
        }

        // A lost bus switches the output off in every state. In `Fault` too,
        // or an output held on there is driven again when the bus is back.
        if inputs.bus_lost {
            self.output = false;
        }
        // Invalid inputs fault the device before anything else is looked at.
        if !inputs.valid && self.state != S::Fault {
            self.enter_fault(now, FaultCause::IoInvalid);
        }

        let rejected = command.is_some_and(|c| self.state.refusal(c).is_some());
        match command.filter(|_| !rejected) {
            None => {}
            Some(Cmd::Reset) => self.reset(now),
            Some(Cmd::Actuate) => match self.state {
                S::Rest => self.begin_move(now, S::Actuating, true),
                S::Returning => self.begin_move(now, S::Actuating, false),
                S::Actuating | S::Actuated | S::Fault => {}
            },
            Some(Cmd::Return) => match self.state {
                S::Actuated => self.begin_move(now, S::Returning, true),
                S::Actuating => self.begin_move(now, S::Returning, false),
                S::Returning | S::Rest | S::Fault => {}
            },
        }

        // Again, so a `Reset` with the cause still present faults at once.
        if !inputs.valid && self.state != S::Fault {
            self.enter_fault(now, FaultCause::IoInvalid);
        }

        if self.state != S::Fault {
            self.evaluate(now, inputs);
        }

        StepResult {
            output: self.output,
            command_rejected: rejected,
        }
    }

    /// Switch the output off without changing the state. For "all off": a
    /// device in `Fault` with its output held on must not keep driving.
    /// `Reset` afterwards takes the state from the (now off) output.
    pub fn clear_output(&mut self) {
        if self.state == TwoPositionState::Fault {
            self.output = false;
        }
    }

    pub fn status(&self, now: BusTime) -> TwoPositionStatus {
        use TwoPositionState as S;
        let (elapsed, timeout) = match self.state {
            S::Actuating => (
                Some(now.since(self.start)),
                self.moving_timeout(S::Actuating),
            ),
            S::Returning => (
                Some(now.since(self.start)),
                self.moving_timeout(S::Returning),
            ),
            S::Fault => match self.frozen {
                Some((e, t)) => (Some(e), Some(t)),
                None => (None, None),
            },
            _ => (None, None),
        };
        TwoPositionStatus {
            state: self.state,
            fault: self.fault,
            output: self.output,
            elapsed,
            timeout,
            last_actuate: self.last_actuate,
            last_return: self.last_return,
        }
    }

    fn moving_timeout(&self, state: TwoPositionState) -> Option<BusDuration> {
        match state {
            TwoPositionState::Actuating => match self.config.actuated_travel {
                Some(_) => None,
                None => Some(self.config.actuate_timeout),
            },
            _ => match self.config.rest_travel {
                Some(_) => None,
                None => Some(self.config.return_timeout),
            },
        }
    }

    fn rest_sensed(&self, i: TwoPositionInputs) -> bool {
        self.config.rest_travel.is_none() && i.rest
    }

    fn actuated_sensed(&self, i: TwoPositionInputs) -> bool {
        self.config.actuated_travel.is_none() && i.actuated
    }

    fn begin_move(&mut self, now: BusTime, to: TwoPositionState, timed: bool) {
        self.state = to;
        self.output = to == TwoPositionState::Actuating;
        self.start = now;
        self.timed = timed;
        self.anomaly_since = None;
    }

    /// `Reset` moves nothing: the state follows the output as it is.
    fn reset(&mut self, now: BusTime) {
        self.fault = None;
        self.frozen = None;
        self.state = if self.output {
            TwoPositionState::Actuating
        } else {
            TwoPositionState::Returning
        };
        self.start = now;
        self.timed = false;
        self.anomaly_since = None;
    }

    fn enter_fault(&mut self, now: BusTime, cause: FaultCause) {
        self.frozen = match cause {
            FaultCause::ActuateTimeout => {
                Some((now.since(self.start), self.config.actuate_timeout))
            }
            FaultCause::ReturnTimeout => Some((now.since(self.start), self.config.return_timeout)),
            _ => None,
        };
        self.state = TwoPositionState::Fault;
        self.fault = Some(cause);
        self.anomaly_since = None;
        match self.config.on_fault {
            OnFault::Off => self.output = false,
            OnFault::Hold => {}
        }
    }

    /// Arrival, timeouts, and the filtered input checks for the current state.
    fn evaluate(&mut self, now: BusTime, inputs: TwoPositionInputs) {
        use TwoPositionState as S;
        let elapsed = now.since(self.start);

        match self.state {
            S::Actuating => {
                let arrived = match self.config.actuated_travel {
                    Some(travel) => elapsed >= travel,
                    None => inputs.actuated && !self.rest_sensed(inputs),
                };
                if arrived {
                    self.state = S::Actuated;
                    self.anomaly_since = None;
                    if self.timed {
                        self.last_actuate = Some(elapsed);
                    }
                } else if self.config.actuated_travel.is_none()
                    && elapsed >= self.config.actuate_timeout
                {
                    self.enter_fault(now, FaultCause::ActuateTimeout);
                    return;
                }
            }
            S::Returning => {
                let arrived = match self.config.rest_travel {
                    Some(travel) => elapsed >= travel,
                    None => inputs.rest && !self.actuated_sensed(inputs),
                };
                if arrived {
                    self.state = S::Rest;
                    self.anomaly_since = None;
                    if self.timed {
                        self.last_return = Some(elapsed);
                    }
                } else if self.config.rest_travel.is_none() && elapsed >= self.config.return_timeout
                {
                    self.enter_fault(now, FaultCause::ReturnTimeout);
                    return;
                }
            }
            _ => {}
        }

        // Filtered checks: both inputs on, or a settled position lost.
        let both = self.rest_sensed(inputs) && self.actuated_sensed(inputs);
        let anomaly = if both {
            Some(FaultCause::BothInputs)
        } else {
            match self.state {
                S::Rest if self.config.rest_travel.is_none() && !inputs.rest => {
                    Some(FaultCause::PositionLost)
                }
                S::Actuated if self.config.actuated_travel.is_none() && !inputs.actuated => {
                    Some(FaultCause::PositionLost)
                }
                _ => None,
            }
        };
        match anomaly {
            None => self.anomaly_since = None,
            Some(cause) => {
                let since = *self.anomaly_since.get_or_insert(now);
                if now.since(since) > self.config.input_filter {
                    self.enter_fault(now, cause);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TwoPositionCommand as Cmd;
    use TwoPositionState as S;

    const MS: fn(u64) -> BusDuration = BusDuration::from_millis;

    fn cfg(on_fault: OnFault) -> TwoPositionConfig {
        TwoPositionConfig::new(MS(200), MS(300), on_fault)
    }

    fn t(ms: u64) -> BusTime {
        BusTime(MS(ms).as_nanos())
    }

    fn rest_in() -> TwoPositionInputs {
        TwoPositionInputs::good(true, false)
    }
    fn act_in() -> TwoPositionInputs {
        TwoPositionInputs::good(false, true)
    }
    fn mid() -> TwoPositionInputs {
        TwoPositionInputs::good(false, false)
    }

    /// A device at rest at time 0, started with the rest input on.
    fn at_rest(on_fault: OnFault) -> TwoPosition {
        let mut d = TwoPosition::new(cfg(on_fault));
        d.step(t(0), rest_in(), None);
        assert_eq!(d.status(t(0)).state, S::Rest);
        d
    }

    /// A device actuated at time 100 ms (command at 0, arrival at 100).
    fn actuated(on_fault: OnFault) -> TwoPosition {
        let mut d = at_rest(on_fault);
        d.step(t(10), rest_in(), Some(Cmd::Actuate));
        d.step(t(110), act_in(), None);
        assert_eq!(d.status(t(110)).state, S::Actuated);
        d
    }

    fn faulted(cause: FaultCause, on_fault: OnFault) -> TwoPosition {
        let mut d = at_rest(on_fault);
        match cause {
            FaultCause::ActuateTimeout => {
                d.step(t(10), rest_in(), Some(Cmd::Actuate));
                d.step(t(210), mid(), None);
            }
            FaultCause::ReturnTimeout => {
                let mut d2 = actuated(on_fault);
                d2.step(t(120), act_in(), Some(Cmd::Return));
                d2.step(t(420), mid(), None);
                return d2;
            }
            FaultCause::BothInputs => {
                d.step(t(10), TwoPositionInputs::good(true, true), None);
                d.step(t(70), TwoPositionInputs::good(true, true), None);
            }
            FaultCause::PositionLost => {
                d.step(t(10), mid(), None);
                d.step(t(70), mid(), None);
            }
            FaultCause::IoInvalid => {
                d.step(
                    t(10),
                    TwoPositionInputs {
                        rest: true,
                        actuated: false,
                        valid: false,
                        bus_lost: false,
                    },
                    None,
                );
            }
        }
        assert_eq!(d.status(t(210)).fault, Some(cause));
        d
    }

    // --- state table rows ---

    #[test]
    fn starts_at_rest_when_rest_input_on() {
        let mut d = TwoPosition::new(cfg(OnFault::Off));
        let r = d.step(t(0), rest_in(), None);
        assert!(!r.output);
        assert_eq!(d.status(t(0)).state, S::Rest);
    }

    #[test]
    fn starts_returning_otherwise_and_times_out() {
        let mut d = TwoPosition::new(cfg(OnFault::Off));
        d.step(t(0), mid(), None);
        let s = d.status(t(0));
        assert_eq!(s.state, S::Returning);
        assert_eq!(s.timeout, Some(MS(300)));
        d.step(t(300), mid(), None);
        assert_eq!(d.status(t(300)).fault, Some(FaultCause::ReturnTimeout));
    }

    #[test]
    fn startup_arrival_records_no_time() {
        let mut d = TwoPosition::new(cfg(OnFault::Off));
        d.step(t(0), mid(), None);
        d.step(t(50), rest_in(), None);
        let s = d.status(t(50));
        assert_eq!(s.state, S::Rest);
        assert_eq!(s.last_return, None);
    }

    #[test]
    fn rest_actuate_goes_actuating_with_output_on() {
        let mut d = at_rest(OnFault::Off);
        let r = d.step(t(10), rest_in(), Some(Cmd::Actuate));
        assert!(r.output && !r.command_rejected);
        assert_eq!(d.status(t(10)).state, S::Actuating);
    }

    #[test]
    fn rest_lost_is_position_lost_after_filter() {
        let mut d = at_rest(OnFault::Off);
        d.step(t(10), mid(), None);
        d.step(t(60), mid(), None); // exactly the filter: not yet
        assert_eq!(d.status(t(60)).state, S::Rest);
        d.step(t(70), mid(), None);
        assert_eq!(d.status(t(70)).fault, Some(FaultCause::PositionLost));
    }

    #[test]
    fn short_dropout_within_filter_is_ignored() {
        let mut d = at_rest(OnFault::Off);
        d.step(t(10), mid(), None);
        d.step(t(20), mid(), None);
        d.step(t(30), rest_in(), None);
        d.step(t(100), mid(), None); // fresh anomaly: the timer restarted
        assert_eq!(d.status(t(100)).state, S::Rest);
    }

    #[test]
    fn rest_both_inputs_faults() {
        let d = faulted(FaultCause::BothInputs, OnFault::Off);
        assert_eq!(d.status(t(70)).state, S::Fault);
    }

    #[test]
    fn actuating_arrives_at_actuated() {
        let d = actuated(OnFault::Off);
        let s = d.status(t(110));
        assert!(s.output);
        assert_eq!(s.elapsed, None);
        assert_eq!(s.last_actuate, Some(MS(100)));
    }

    #[test]
    fn actuating_needs_rest_input_off() {
        let mut d = at_rest(OnFault::Off);
        d.step(t(10), rest_in(), Some(Cmd::Actuate));
        d.step(t(20), TwoPositionInputs::good(true, true), None);
        assert_eq!(d.status(t(20)).state, S::Actuating);
        d.step(t(30), act_in(), None);
        assert_eq!(d.status(t(30)).state, S::Actuated);
    }

    #[test]
    fn actuating_return_command_reverses() {
        let mut d = at_rest(OnFault::Off);
        d.step(t(10), rest_in(), Some(Cmd::Actuate));
        let r = d.step(t(50), mid(), Some(Cmd::Return));
        assert!(!r.output);
        let s = d.status(t(50));
        assert_eq!(s.state, S::Returning);
        assert_eq!(s.elapsed, Some(MS(0)));
        // Arrival of a reversed move records nothing.
        d.step(t(80), rest_in(), None);
        let s = d.status(t(80));
        assert_eq!(s.state, S::Rest);
        assert_eq!(s.last_return, None);
        assert_eq!(s.last_actuate, None);
    }

    #[test]
    fn actuated_return_goes_returning_and_arrives() {
        let mut d = actuated(OnFault::Off);
        let r = d.step(t(200), act_in(), Some(Cmd::Return));
        assert!(!r.output);
        assert_eq!(d.status(t(200)).state, S::Returning);
        d.step(t(260), rest_in(), None);
        let s = d.status(t(260));
        assert_eq!(s.state, S::Rest);
        assert_eq!(s.last_return, Some(MS(60)));
        assert_eq!(s.last_actuate, Some(MS(100)), "kept from before");
    }

    #[test]
    fn returning_actuate_command_reverses() {
        let mut d = actuated(OnFault::Off);
        d.step(t(200), act_in(), Some(Cmd::Return));
        let r = d.step(t(230), mid(), Some(Cmd::Actuate));
        assert!(r.output);
        assert_eq!(d.status(t(230)).state, S::Actuating);
        d.step(t(250), act_in(), None);
        let s = d.status(t(250));
        assert_eq!(s.state, S::Actuated);
        assert_eq!(
            s.last_actuate,
            Some(MS(100)),
            "reversed move records nothing"
        );
    }

    #[test]
    fn actuated_position_lost() {
        let mut d = actuated(OnFault::Off);
        d.step(t(120), mid(), None);
        d.step(t(180), mid(), None);
        assert_eq!(d.status(t(180)).fault, Some(FaultCause::PositionLost));
    }

    #[test]
    fn io_invalid_faults_from_any_state() {
        let bad = TwoPositionInputs {
            rest: true,
            actuated: false,
            valid: false,
            bus_lost: false,
        };
        for setup in [0, 1, 2, 3] {
            let mut d = at_rest(OnFault::Off);
            match setup {
                1 => {
                    d.step(t(10), rest_in(), Some(Cmd::Actuate));
                }
                2 => {
                    d = actuated(OnFault::Off);
                }
                3 => {
                    d = actuated(OnFault::Off);
                    d.step(t(120), act_in(), Some(Cmd::Return));
                }
                _ => {}
            }
            d.step(t(130), bad, None);
            let s = d.status(t(130));
            assert_eq!((s.state, s.fault), (S::Fault, Some(FaultCause::IoInvalid)));
        }
    }

    // --- timeouts ---

    #[test]
    fn actuate_timeout_fires_on_the_exact_step() {
        let mut d = at_rest(OnFault::Off);
        d.step(t(10), rest_in(), Some(Cmd::Actuate));
        d.step(t(209), mid(), None);
        assert_eq!(d.status(t(209)).state, S::Actuating, "one early");
        d.step(t(210), mid(), None);
        let s = d.status(t(500));
        assert_eq!(s.fault, Some(FaultCause::ActuateTimeout));
        assert_eq!(
            (s.elapsed, s.timeout),
            (Some(MS(200)), Some(MS(200))),
            "frozen"
        );
    }

    #[test]
    fn return_timeout_fires_on_the_exact_step() {
        let mut d = actuated(OnFault::Off);
        d.step(t(120), act_in(), Some(Cmd::Return));
        d.step(t(419), mid(), None);
        assert_eq!(d.status(t(419)).state, S::Returning, "one early");
        d.step(t(420), mid(), None);
        let s = d.status(t(900));
        assert_eq!(s.fault, Some(FaultCause::ReturnTimeout));
        assert_eq!(s.elapsed, Some(MS(300)));
    }

    #[test]
    fn arrival_on_the_timeout_step_wins() {
        let mut d = at_rest(OnFault::Off);
        d.step(t(10), rest_in(), Some(Cmd::Actuate));
        d.step(t(210), act_in(), None);
        assert_eq!(d.status(t(210)).state, S::Actuated);
    }

    #[test]
    fn repeated_command_does_not_restart_timer() {
        let mut d = at_rest(OnFault::Off);
        d.step(t(10), rest_in(), Some(Cmd::Actuate));
        let r = d.step(t(100), mid(), Some(Cmd::Actuate));
        assert!(!r.command_rejected);
        assert_eq!(d.status(t(100)).elapsed, Some(MS(90)));
        d.step(t(210), mid(), None);
        assert_eq!(d.status(t(210)).fault, Some(FaultCause::ActuateTimeout));
    }

    #[test]
    fn command_for_current_position_changes_nothing() {
        let mut d = at_rest(OnFault::Off);
        let r = d.step(t(10), rest_in(), Some(Cmd::Return));
        assert!(!r.command_rejected && !r.output);
        assert_eq!(d.status(t(10)).state, S::Rest);
        let mut d = actuated(OnFault::Off);
        let r = d.step(t(120), act_in(), Some(Cmd::Actuate));
        assert!(!r.command_rejected && r.output);
        assert_eq!(d.status(t(120)).state, S::Actuated);
    }

    // --- transition times at several step sizes ---

    #[test]
    fn transition_time_equals_bus_time_passed() {
        for step_ms in [1u64, 10, 100] {
            let travel = 300;
            let mut c = cfg(OnFault::Off);
            c.actuate_timeout = MS(1000);
            let mut d = TwoPosition::new(c);
            d.step(t(0), rest_in(), None);
            let t0 = 1000;
            d.step(t(t0), rest_in(), Some(Cmd::Actuate));
            let mut now = t0;
            while now < t0 + travel {
                now += step_ms;
                let i = if now - t0 >= travel { act_in() } else { mid() };
                d.step(t(now), i, None);
            }
            // With a 100 ms step the last step lands past the travel time.
            let expected = (now - t0).max(travel);
            assert_eq!(
                d.status(t(now)).last_actuate,
                Some(MS(expected)),
                "step {step_ms} ms"
            );
            assert_eq!(expected, travel.div_ceil(step_ms) * step_ms);
        }
    }

    // --- Fault ---

    #[test]
    fn every_fault_cause_is_reachable() {
        for cause in [
            FaultCause::ActuateTimeout,
            FaultCause::ReturnTimeout,
            FaultCause::BothInputs,
            FaultCause::PositionLost,
            FaultCause::IoInvalid,
        ] {
            let d = faulted(cause, OnFault::Off);
            assert_eq!(d.status(t(1000)).state, S::Fault);
        }
    }

    #[test]
    fn on_fault_output_for_each_setting_and_timed_state() {
        // (setting, output when faulted from Actuating, from Returning)
        for (on_fault, from_act, from_ret) in
            [(OnFault::Off, false, false), (OnFault::Hold, true, false)]
        {
            let d = faulted(FaultCause::ActuateTimeout, on_fault);
            assert_eq!(d.status(t(300)).output, from_act, "{on_fault:?} actuating");
            let d = faulted(FaultCause::ReturnTimeout, on_fault);
            assert_eq!(d.status(t(900)).output, from_ret, "{on_fault:?} returning");
        }
    }

    #[test]
    fn on_fault_hold_keeps_output_for_untimed_faults() {
        let d = faulted(FaultCause::PositionLost, OnFault::Hold);
        assert!(!d.status(t(100)).output);
        let mut d = actuated(OnFault::Hold);
        d.step(t(120), mid(), None);
        d.step(t(180), mid(), None);
        assert!(d.status(t(180)).output);
    }

    #[test]
    fn bus_loss_forces_output_off_whatever_on_fault_says() {
        for on_fault in [OnFault::Off, OnFault::Hold] {
            let mut d = actuated(on_fault);
            let lost = TwoPositionInputs {
                rest: false,
                actuated: false,
                valid: false,
                bus_lost: true,
            };
            let r = d.step(t(120), lost, None);
            assert!(!r.output, "{on_fault:?}");
            assert_eq!(d.status(t(120)).fault, Some(FaultCause::IoInvalid));
        }
    }

    /// A device already in a fault, its output held on, when the bus goes:
    /// nothing drives it when the bus is back (D24).
    #[test]
    fn bus_loss_switches_off_an_output_held_in_a_fault() {
        let mut d = faulted(FaultCause::ActuateTimeout, OnFault::Hold);
        assert!(d.status(t(300)).output);
        let lost = TwoPositionInputs {
            rest: false,
            actuated: false,
            valid: false,
            bus_lost: true,
        };
        assert!(!d.step(t(310), lost, None).output);
        assert!(!d.step(t(320), mid(), None).output, "the bus is back");
        // The fault is still the one that came first.
        assert_eq!(d.status(t(320)).fault, Some(FaultCause::ActuateTimeout));
        // And Reset leaves the output off.
        assert!(!d.step(t(330), mid(), Some(Cmd::Reset)).output);
        assert_eq!(d.status(t(330)).state, S::Returning);
    }

    #[test]
    fn flagged_input_follows_on_fault() {
        let mut d = actuated(OnFault::Hold);
        let bad = TwoPositionInputs {
            rest: false,
            actuated: true,
            valid: false,
            bus_lost: false,
        };
        let r = d.step(t(120), bad, None);
        assert!(r.output);
    }

    #[test]
    fn move_commands_rejected_in_fault() {
        let mut d = faulted(FaultCause::ActuateTimeout, OnFault::Off);
        for c in [Cmd::Actuate, Cmd::Return] {
            let r = d.step(t(300), mid(), Some(c));
            assert!(r.command_rejected);
            assert_eq!(d.status(t(300)).state, S::Fault);
        }
    }

    #[test]
    fn reset_rejected_outside_fault() {
        let mut d = at_rest(OnFault::Off);
        assert!(d.step(t(10), rest_in(), Some(Cmd::Reset)).command_rejected);
        d.step(t(20), rest_in(), Some(Cmd::Actuate));
        assert!(d.step(t(30), mid(), Some(Cmd::Reset)).command_rejected);
        assert_eq!(d.status(t(30)).state, S::Actuating);
    }

    #[test]
    fn reset_with_cause_gone_picks_state_from_output() {
        // Off output, rest input on: Rest.
        let mut d = faulted(FaultCause::PositionLost, OnFault::Off);
        d.step(t(300), rest_in(), Some(Cmd::Reset));
        let s = d.status(t(300));
        assert_eq!((s.state, s.fault, s.output), (S::Rest, None, false));
        assert_eq!(s.last_return, None, "reset arrival records nothing");

        // Output held on, actuated input on: Actuated.
        let mut d = actuated(OnFault::Hold);
        d.step(t(120), mid(), None);
        d.step(t(180), mid(), None);
        d.step(t(200), act_in(), Some(Cmd::Reset));
        let s = d.status(t(200));
        assert_eq!((s.state, s.output), (S::Actuated, true));

        // Output off, rest input not on: Returning with a fresh timer.
        let mut d = faulted(FaultCause::ReturnTimeout, OnFault::Off);
        d.step(t(1000), mid(), Some(Cmd::Reset));
        let s = d.status(t(1000));
        assert_eq!((s.state, s.elapsed), (S::Returning, Some(MS(0))));

        // Output on, actuated input not on: Actuating with a fresh timer.
        let mut d = faulted(FaultCause::ActuateTimeout, OnFault::Hold);
        d.step(t(1000), mid(), Some(Cmd::Reset));
        let s = d.status(t(1000));
        assert_eq!(
            (s.state, s.elapsed, s.output),
            (S::Actuating, Some(MS(0)), true)
        );
    }

    #[test]
    fn reset_with_cause_present_faults_again() {
        let mut d = faulted(FaultCause::ActuateTimeout, OnFault::Hold);
        d.step(t(1000), mid(), Some(Cmd::Reset));
        d.step(t(1200), mid(), None);
        assert_eq!(d.status(t(1200)).fault, Some(FaultCause::ActuateTimeout));

        let mut d = faulted(FaultCause::IoInvalid, OnFault::Off);
        let bad = TwoPositionInputs {
            rest: true,
            actuated: false,
            valid: false,
            bus_lost: false,
        };
        d.step(t(300), bad, Some(Cmd::Reset));
        assert_eq!(d.status(t(300)).fault, Some(FaultCause::IoInvalid));
    }

    #[test]
    fn reset_does_not_move_the_output() {
        let mut d = faulted(FaultCause::ActuateTimeout, OnFault::Hold);
        let before = d.status(t(300)).output;
        let r = d.step(t(300), mid(), Some(Cmd::Reset));
        assert_eq!(r.output, before);
    }

    // --- no inputs / one input (travel time) ---

    #[test]
    fn missing_inputs_use_travel_time_and_never_time_out() {
        let mut c = cfg(OnFault::Off);
        c.actuated_travel = Some(MS(250));
        c.rest_travel = Some(MS(150));
        c.actuate_timeout = MS(1);
        c.return_timeout = MS(1);
        let mut d = TwoPosition::new(c);
        d.step(t(0), mid(), None);
        d.step(t(150), mid(), None);
        assert_eq!(
            d.status(t(150)).state,
            S::Rest,
            "startup return takes its travel time"
        );
        d.step(t(160), mid(), Some(Cmd::Actuate));
        assert_eq!(d.status(t(160)).timeout, None);
        d.step(t(409), mid(), None);
        assert_eq!(d.status(t(409)).state, S::Actuating);
        d.step(t(410), mid(), None);
        let s = d.status(t(410));
        assert_eq!((s.state, s.last_actuate), (S::Actuated, Some(MS(250))));
        // Settled states ignore the (meaningless) inputs.
        d.step(t(1000), mid(), None);
        d.step(t(2000), TwoPositionInputs::good(true, true), None);
        assert_eq!(d.status(t(2000)).state, S::Actuated);
        d.step(t(2010), mid(), Some(Cmd::Return));
        d.step(t(2160), mid(), None);
        let s = d.status(t(2160));
        assert_eq!((s.state, s.last_return), (S::Rest, Some(MS(150))));
    }

    #[test]
    fn one_input_only_checks_that_input() {
        let mut c = cfg(OnFault::Off);
        c.rest_travel = Some(MS(100)); // no rest input
        let mut d = TwoPosition::new(c);
        d.step(t(0), mid(), None);
        d.step(t(100), mid(), None);
        assert_eq!(d.status(t(100)).state, S::Rest);
        d.step(t(110), mid(), Some(Cmd::Actuate));
        d.step(t(500), mid(), None);
        assert_eq!(d.status(t(500)).fault, Some(FaultCause::ActuateTimeout));
    }

    // --- exhaustive invariants ---

    #[test]
    fn invariants_over_every_state_command_and_input() {
        let commands = [
            None,
            Some(Cmd::Actuate),
            Some(Cmd::Return),
            Some(Cmd::Reset),
        ];
        let mut inputs = Vec::new();
        for bits in 0..8u8 {
            let (rest, actuated, valid) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
            inputs.push(TwoPositionInputs {
                rest,
                actuated,
                valid,
                bus_lost: !valid && rest,
            });
        }
        for on_fault in [OnFault::Off, OnFault::Hold] {
            let makers: Vec<Box<dyn Fn() -> TwoPosition>> = vec![
                Box::new(move || at_rest(on_fault)),
                Box::new(move || actuated(on_fault)),
                Box::new(move || {
                    let mut d = at_rest(on_fault);
                    d.step(t(10), rest_in(), Some(Cmd::Actuate));
                    d
                }),
                Box::new(move || {
                    let mut d = actuated(on_fault);
                    d.step(t(120), act_in(), Some(Cmd::Return));
                    d
                }),
                Box::new(move || faulted(FaultCause::ActuateTimeout, on_fault)),
                Box::new(move || faulted(FaultCause::ReturnTimeout, on_fault)),
                Box::new(move || faulted(FaultCause::BothInputs, on_fault)),
                Box::new(move || faulted(FaultCause::PositionLost, on_fault)),
                Box::new(move || faulted(FaultCause::IoInvalid, on_fault)),
            ];
            for make in &makers {
                for cmd in commands {
                    for i in &inputs {
                        // Two consecutive steps, so filtered paths are covered.
                        let mut d = make();
                        let mut now = 5000;
                        for _ in 0..3 {
                            let before = d.status(t(now));
                            let r = d.step(t(now), *i, cmd);
                            let after = d.status(t(now));
                            assert_eq!(r.output, after.output);
                            assert!(!(i.bus_lost && r.output), "on with the bus lost");
                            if i.valid {
                                let refused =
                                    cmd.is_some_and(|c| before.state.refusal(c).is_some());
                                assert_eq!(r.command_rejected, refused, "the rule and step agree");
                            }
                            if r.output != before.output {
                                // Either a transition, or a lost bus switching
                                // off what a fault held on. Never on in `Fault`.
                                assert!(
                                    before.state != after.state || i.bus_lost,
                                    "output changed without a transition"
                                );
                                assert!(!(r.output && after.state == S::Fault));
                            }
                            if before.state == S::Fault && cmd != Some(Cmd::Reset) {
                                assert_eq!(after.state, S::Fault, "left Fault without Reset");
                            }
                            assert_eq!(after.state == S::Fault, after.fault.is_some());
                            now += 10;
                        }
                    }
                }
            }
        }
    }
}
