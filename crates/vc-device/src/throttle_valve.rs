//! A throttle valve on the analog and TTL interface of the MKS 153E (D124):
//! a pressure set point out, pressure and position in, the manual open and
//! close lines out, and the two limit switches in.
//!
//! The valve closes its own pressure loop from a transducer wired to it;
//! VacuumCore gives it a set point and reads it back. With every output off
//! (0 V set point, both lines released) the valve is left to itself: that is
//! `Idle`, where it starts and where Reset and All off leave it.
//!
//! `Open` and `Close` drive their line and hold it; `Opening` and `Closing`
//! end at the limit switch or in a travel timeout. `SetPressure` releases
//! both lines and writes the set point: `Settling` ends in `Controlling`
//! once the pressure has stayed within tolerance for the settle time, or in
//! a settle timeout. In `Controlling` a pressure out of tolerance for longer
//! than the deviation time is a fault. A set point of 0 is accepted
//! and opens the valve: the open line is driven as well, `Settling` ends at
//! the open limit switch, and `Controlling` at zero has no deviation (a
//! transducer reads too coarsely there to control, and may read slightly
//! below zero).
//!
//! Every fault and bus loss turn every output off, which leaves the valve
//! to itself. These faults are equipment protection and process
//! correctness, not a safety function.

use crate::{BusDuration, BusTime};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThrottleValveConfig {
    /// The transducer's full scale, in the device's pressure unit; a set
    /// point is clamped to `0..=full_scale` and written as a share of it.
    pub full_scale: f32,
    /// How far the pressure may be from the set point, in % of the set
    /// point.
    pub tolerance_pct: f32,
    /// The tolerance is never tighter than this, in that unit.
    pub min_tolerance: f32,
    /// How long the pressure must stay within tolerance to have settled.
    pub settle: BusDuration,
    /// How long `Settling` may last.
    pub settle_timeout: BusDuration,
    /// How long the pressure may be out of tolerance in `Controlling`.
    pub deviation: BusDuration,
    /// How long `Opening` and `Closing` may last, and `Settling` at 0.
    pub travel_timeout: BusDuration,
    /// How long both limit switches must be made together to be a fault.
    /// Rides out switch bounce.
    pub input_filter: BusDuration,
}

impl ThrottleValveConfig {
    /// The tolerance band, in that unit, for `setpoint`.
    pub fn tolerance(&self, setpoint: f32) -> f32 {
        (setpoint * self.tolerance_pct / 100.0).max(self.min_tolerance)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThrottleValveCommand {
    Open,
    Close,
    /// In the device's unit. Zero opens the valve. Not a finite number: rejected.
    SetPressure(f32),
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThrottleValveState {
    /// Every output off: the valve is left to itself.
    Idle,
    Opening,
    Open,
    Closing,
    Closed,
    Settling,
    Controlling,
    Fault,
}

impl ThrottleValveState {
    /// Why this state refuses `command`, or `None` if it accepts it.
    pub fn refusal(self, command: ThrottleValveCommand) -> Option<&'static str> {
        use ThrottleValveCommand as C;
        match (self, command) {
            (_, C::SetPressure(v)) if !v.is_finite() => Some("not a number"),
            (Self::Fault, C::Reset) => None,
            (Self::Fault, _) => Some("in fault: reset it first"),
            (_, C::Reset) => Some("not in fault"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThrottleValveFault {
    /// The limit switch was not reached in the travel time.
    TravelTimeout,
    SettleTimeout,
    /// The pressure out of tolerance for too long while `Controlling`.
    Deviation,
    /// Both limit switches made at once.
    BothLimits,
    /// The inputs were invalid while the valve was commanded, or the bus
    /// was lost.
    IoInvalid,
}

/// Digital inputs are already corrected for `active_low`: `true` is made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThrottleValveInputs {
    /// In the device's unit.
    pub pressure: f32,
    /// % open.
    pub position: f32,
    pub open: bool,
    pub closed: bool,
    /// False when the bus is lost or the terminal flags a channel.
    pub valid: bool,
    /// The bus is lost: every output goes off.
    pub bus_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThrottleValveStep {
    /// The set point to write, in the device's unit.
    pub setpoint: f32,
    pub open: bool,
    pub close: bool,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThrottleValveStatus {
    pub state: ThrottleValveState,
    pub fault: Option<ThrottleValveFault>,
    /// The set point asked for, in the device's unit; `None` unless one was given since
    /// the last open, close, Reset, or All off. Kept in fault, to show what
    /// was asked.
    pub setpoint: Option<f32>,
    /// The set point being written; zero in every state but `Settling` and
    /// `Controlling`.
    pub output: f32,
    pub open_output: bool,
    pub close_output: bool,
    /// The last valid readings; `None` when they are invalid.
    pub pressure: Option<f32>,
    pub position: Option<f32>,
    /// Time spent so far in a timed state (`Opening`, `Closing`,
    /// `Settling`). After a timeout, the time it had run when it fired.
    pub elapsed: Option<BusDuration>,
    /// That state's timeout.
    pub timeout: Option<BusDuration>,
    /// The last completed travel, from the command to the limit switch.
    pub last_travel: Option<BusDuration>,
    /// From the last set point to the start of the stretch within tolerance
    /// that completed settling.
    pub last_settle: Option<BusDuration>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Since(Option<BusTime>);

impl Since {
    /// Track `on` and say whether it has held for `time`.
    fn held(&mut self, on: bool, now: BusTime, time: BusDuration) -> bool {
        if !on {
            self.0 = None;
            return false;
        }
        now.since(*self.0.get_or_insert(now)) >= time
    }

    fn start(&self) -> Option<BusTime> {
        self.0
    }
}

#[derive(Debug, Clone)]
pub struct ThrottleValve {
    config: ThrottleValveConfig,
    state: ThrottleValveState,
    fault: Option<ThrottleValveFault>,
    setpoint: Option<f32>,
    output: f32,
    open_output: bool,
    close_output: bool,
    pressure: Option<f32>,
    position: Option<f32>,
    /// When the current command was given.
    started: BusTime,
    /// Within tolerance (`Settling`) or out of it (`Controlling`).
    band: Since,
    both_limits: Since,
    timed_out_after: Option<BusDuration>,
    last_travel: Option<BusDuration>,
    last_settle: Option<BusDuration>,
}

impl ThrottleValve {
    pub fn new(config: ThrottleValveConfig) -> Self {
        ThrottleValve {
            config,
            state: ThrottleValveState::Idle,
            fault: None,
            setpoint: None,
            output: 0.0,
            open_output: false,
            close_output: false,
            pressure: None,
            position: None,
            started: BusTime::default(),
            band: Since::default(),
            both_limits: Since::default(),
            timed_out_after: None,
            last_travel: None,
            last_settle: None,
        }
    }

    /// Turn every output off now, as "All off" does; the state follows at
    /// the next step through [`ThrottleValve::rest`].
    pub fn clear_output(&mut self) {
        self.output = 0.0;
        self.open_output = false;
        self.close_output = false;
    }

    /// All off at a step: `Idle` with every output off. A valve in fault
    /// stays in fault, its outputs already off, until Reset.
    pub fn rest(&mut self) {
        if self.state == ThrottleValveState::Fault {
            self.clear_output();
        } else {
            self.idle();
        }
    }

    /// Leave the valve to itself, as Reset does.
    fn idle(&mut self) {
        self.state = ThrottleValveState::Idle;
        self.fault = None;
        self.setpoint = None;
        self.clear_output();
        self.band = Since::default();
        self.both_limits = Since::default();
        self.timed_out_after = None;
    }

    fn fail(&mut self, cause: ThrottleValveFault) {
        self.state = ThrottleValveState::Fault;
        self.fault = Some(cause);
        self.clear_output();
        self.band = Since::default();
    }

    fn time_out(&mut self, now: BusTime, cause: ThrottleValveFault) {
        self.timed_out_after = Some(now.since(self.started));
        self.fail(cause);
    }

    fn begin(&mut self, now: BusTime, state: ThrottleValveState) {
        self.state = state;
        self.started = now;
        self.band = Since::default();
        self.timed_out_after = None;
    }

    fn command(&mut self, now: BusTime, command: ThrottleValveCommand) {
        use ThrottleValveCommand as C;
        use ThrottleValveState as S;
        match command {
            C::Reset => self.idle(),
            C::Open => {
                self.setpoint = None;
                self.output = 0.0;
                self.open_output = true;
                self.close_output = false;
                // Asked again on the way or there: nothing restarts.
                if !matches!(self.state, S::Opening | S::Open) {
                    self.begin(now, S::Opening);
                }
            }
            C::Close => {
                self.setpoint = None;
                self.output = 0.0;
                self.open_output = false;
                self.close_output = true;
                if !matches!(self.state, S::Closing | S::Closed) {
                    self.begin(now, S::Closing);
                }
            }
            C::SetPressure(v) => {
                let v = v.clamp(0.0, self.config.full_scale);
                self.setpoint = Some(v);
                self.output = v;
                // Zero opens the valve: the open line as well as 0 V.
                self.open_output = v == 0.0;
                self.close_output = false;
                self.begin(now, S::Settling);
            }
        }
    }

    pub fn step(
        &mut self,
        now: BusTime,
        inputs: ThrottleValveInputs,
        command: Option<ThrottleValveCommand>,
    ) -> ThrottleValveStep {
        use ThrottleValveFault as F;
        use ThrottleValveState as S;
        let mut rejected = false;
        if let Some(command) = command {
            if self.state.refusal(command).is_some() {
                rejected = true;
            } else {
                self.command(now, command);
            }
        }

        let readable = inputs.valid && inputs.pressure.is_finite() && inputs.position.is_finite();
        self.pressure = readable.then_some(inputs.pressure);
        self.position = readable.then_some(inputs.position);
        let commanded = !matches!(self.state, S::Idle | S::Fault);
        if inputs.bus_lost {
            if commanded {
                self.fail(F::IoInvalid);
            }
            self.clear_output();
        } else if !readable {
            if commanded {
                self.fail(F::IoInvalid);
            }
        } else if commanded
            && self
                .both_limits
                .held(inputs.open && inputs.closed, now, self.config.input_filter)
        {
            self.fail(F::BothLimits);
        } else {
            if !commanded {
                self.both_limits = Since::default();
            }
            self.follow(now, inputs);
        }
        ThrottleValveStep {
            setpoint: self.output,
            open: self.open_output,
            close: self.close_output,
            command_rejected: rejected,
        }
    }

    /// The state's own rules, with valid inputs.
    fn follow(&mut self, now: BusTime, inputs: ThrottleValveInputs) {
        use ThrottleValveFault as F;
        use ThrottleValveState as S;
        let elapsed = now.since(self.started);
        let at_zero = self.setpoint == Some(0.0);
        match self.state {
            S::Opening | S::Closing => {
                let (reached, done) = if self.state == S::Opening {
                    (inputs.open, S::Open)
                } else {
                    (inputs.closed, S::Closed)
                };
                if reached {
                    self.state = done;
                    self.last_travel = Some(elapsed);
                } else if elapsed >= self.config.travel_timeout {
                    self.time_out(now, F::TravelTimeout);
                }
            }
            S::Settling if at_zero => {
                if inputs.open {
                    self.state = S::Controlling;
                    self.last_settle = Some(elapsed);
                } else if elapsed >= self.config.travel_timeout {
                    self.time_out(now, F::TravelTimeout);
                }
            }
            S::Settling => {
                let setpoint = self.setpoint.unwrap_or(0.0);
                let within = (inputs.pressure - setpoint).abs() <= self.config.tolerance(setpoint);
                if self.band.held(within, now, self.config.settle) {
                    self.state = S::Controlling;
                    self.last_settle = self.band.start().map(|t| t.since(self.started));
                    self.band = Since::default();
                } else if elapsed >= self.config.settle_timeout {
                    self.time_out(now, F::SettleTimeout);
                }
            }
            S::Controlling if at_zero => {}
            S::Controlling => {
                let setpoint = self.setpoint.unwrap_or(0.0);
                let out = (inputs.pressure - setpoint).abs() > self.config.tolerance(setpoint);
                if self.band.held(out, now, self.config.deviation) {
                    self.fail(F::Deviation);
                }
            }
            S::Idle | S::Open | S::Closed | S::Fault => {}
        }
    }

    pub fn status(&self, now: BusTime) -> ThrottleValveStatus {
        use ThrottleValveFault as F;
        use ThrottleValveState as S;
        let at_zero = self.setpoint == Some(0.0);
        let (elapsed, timeout) = match (self.state, self.fault) {
            (S::Opening | S::Closing, _) => (
                Some(now.since(self.started)),
                Some(self.config.travel_timeout),
            ),
            (S::Settling, _) => (
                Some(now.since(self.started)),
                Some(if at_zero {
                    self.config.travel_timeout
                } else {
                    self.config.settle_timeout
                }),
            ),
            (S::Fault, Some(F::TravelTimeout)) => {
                (self.timed_out_after, Some(self.config.travel_timeout))
            }
            (S::Fault, Some(F::SettleTimeout)) => {
                (self.timed_out_after, Some(self.config.settle_timeout))
            }
            _ => (None, None),
        };
        ThrottleValveStatus {
            state: self.state,
            fault: self.fault,
            setpoint: self.setpoint,
            output: self.output,
            open_output: self.open_output,
            close_output: self.close_output,
            pressure: self.pressure,
            position: self.position,
            elapsed,
            timeout,
            last_travel: self.last_travel,
            last_settle: self.last_settle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ThrottleValveCommand as C;
    use ThrottleValveFault as F;
    use ThrottleValveState as S;

    const CONFIG: ThrottleValveConfig = ThrottleValveConfig {
        full_scale: 1.0,
        tolerance_pct: 10.0,
        min_tolerance: 0.002,
        settle: BusDuration::from_millis(200),
        settle_timeout: BusDuration::from_millis(5000),
        deviation: BusDuration::from_millis(500),
        travel_timeout: BusDuration::from_millis(3000),
        input_filter: BusDuration::from_millis(50),
    };

    fn ms(n: u64) -> BusTime {
        BusTime(BusDuration::from_millis(n).as_nanos())
    }

    /// Inputs: pressure in Torr, and the limit switches.
    fn at(pressure: f32, open: bool, closed: bool) -> ThrottleValveInputs {
        ThrottleValveInputs {
            pressure,
            position: if open {
                100.0
            } else if closed {
                0.0
            } else {
                50.0
            },
            open,
            closed,
            valid: true,
            bus_lost: false,
        }
    }

    fn mid(pressure: f32) -> ThrottleValveInputs {
        at(pressure, false, false)
    }

    /// Step every 10 ms from `from` to `until` inclusive, the first step
    /// with `command`.
    fn run(
        v: &mut ThrottleValve,
        from: u64,
        until: u64,
        inputs: impl Fn(u64) -> ThrottleValveInputs,
        mut command: Option<ThrottleValveCommand>,
    ) -> ThrottleValveStep {
        let mut last = None;
        let mut t = from;
        while t <= until {
            last = Some(v.step(ms(t), inputs(t), command.take()));
            t += 10;
        }
        last.unwrap()
    }

    fn controlling_at(setpoint: f32) -> ThrottleValve {
        let mut v = ThrottleValve::new(CONFIG);
        run(
            &mut v,
            0,
            300,
            |_| mid(setpoint),
            Some(C::SetPressure(setpoint)),
        );
        assert_eq!(v.status(ms(300)).state, S::Controlling);
        v
    }

    fn outputs(r: ThrottleValveStep) -> (f32, bool, bool) {
        (r.setpoint, r.open, r.close)
    }

    #[test]
    fn starts_idle_with_every_output_off() {
        let mut v = ThrottleValve::new(CONFIG);
        let r = v.step(ms(0), mid(0.5), None);
        let s = v.status(ms(0));
        assert_eq!((s.state, s.setpoint), (S::Idle, None));
        assert_eq!(outputs(r), (0.0, false, false));
        assert_eq!((s.pressure, s.position), (Some(0.5), Some(50.0)));
    }

    #[test]
    fn open_drives_the_open_line_until_the_limit_switch() {
        let mut v = ThrottleValve::new(CONFIG);
        let r = run(&mut v, 0, 390, |_| mid(0.1), Some(C::Open));
        assert_eq!(outputs(r), (0.0, true, false));
        let s = v.status(ms(390));
        assert_eq!(s.state, S::Opening);
        assert_eq!(s.elapsed, Some(BusDuration::from_millis(390)));
        assert_eq!(s.timeout, Some(CONFIG.travel_timeout));
        let r = run(&mut v, 400, 400, |_| at(0.1, true, false), None);
        let s = v.status(ms(400));
        assert_eq!(s.state, S::Open);
        assert_eq!(outputs(r), (0.0, true, false), "the line stays driven");
        assert_eq!(s.last_travel, Some(BusDuration::from_millis(400)));
        assert_eq!((s.elapsed, s.timeout), (None, None));
    }

    #[test]
    fn close_drives_the_close_line_until_the_limit_switch() {
        let mut v = ThrottleValve::new(CONFIG);
        let r = run(&mut v, 0, 100, |_| mid(0.1), Some(C::Close));
        assert_eq!(
            (v.status(ms(100)).state, outputs(r)),
            (S::Closing, (0.0, false, true))
        );
        run(&mut v, 110, 110, |_| at(0.1, false, true), None);
        assert_eq!(v.status(ms(110)).state, S::Closed);
    }

    #[test]
    fn asking_again_on_the_way_does_not_restart_the_travel_time() {
        let mut v = ThrottleValve::new(CONFIG);
        run(&mut v, 0, 1000, |_| mid(0.1), Some(C::Open));
        run(&mut v, 1010, 1010, |_| mid(0.1), Some(C::Open));
        assert_eq!(
            v.status(ms(1010)).elapsed,
            Some(BusDuration::from_millis(1010))
        );
    }

    #[test]
    fn not_reaching_the_limit_switch_is_a_travel_timeout() {
        for command in [C::Open, C::Close] {
            let mut v = ThrottleValve::new(CONFIG);
            run(&mut v, 0, 2990, |_| mid(0.1), Some(command));
            assert_ne!(v.status(ms(2990)).state, S::Fault);
            let r = run(&mut v, 3000, 3000, |_| mid(0.1), None);
            let s = v.status(ms(3100));
            assert_eq!((s.state, s.fault), (S::Fault, Some(F::TravelTimeout)));
            assert_eq!(outputs(r), (0.0, false, false), "{command:?}");
            assert_eq!(s.elapsed, Some(BusDuration::from_millis(3000)));
            assert_eq!(s.timeout, Some(CONFIG.travel_timeout));
        }
    }

    #[test]
    fn a_set_point_releases_the_lines_and_settles() {
        let mut v = ThrottleValve::new(CONFIG);
        run(&mut v, 0, 500, |_| at(0.5, true, false), Some(C::Open));
        // Falls into the band (0.1 ± 0.01) at 300 ms past the set point.
        let p = |t: u64| mid(if t < 810 { 0.5 } else { 0.105 });
        let r = run(&mut v, 510, 1000, p, Some(C::SetPressure(0.1)));
        assert_eq!(outputs(r), (0.1, false, false));
        let s = v.status(ms(1000));
        assert_eq!((s.state, s.setpoint), (S::Settling, Some(0.1)));
        assert_eq!(s.timeout, Some(CONFIG.settle_timeout));
        run(&mut v, 1010, 1010, p, None);
        let s = v.status(ms(1010));
        assert_eq!(s.state, S::Controlling);
        assert_eq!(s.last_settle, Some(BusDuration::from_millis(300)));
    }

    #[test]
    fn the_tolerance_is_a_share_of_the_set_point_with_a_floor() {
        assert!((CONFIG.tolerance(0.5) - 0.05).abs() < 1e-6);
        assert_eq!(CONFIG.tolerance(0.01), 0.002);
        // 10 mTorr: 11.9 mTorr is within the 2 mTorr floor, 12.5 is not.
        let mut v = ThrottleValve::new(CONFIG);
        run(&mut v, 0, 300, |_| mid(0.0119), Some(C::SetPressure(0.01)));
        assert_eq!(v.status(ms(300)).state, S::Controlling);
        let mut v = ThrottleValve::new(CONFIG);
        run(&mut v, 0, 300, |_| mid(0.0125), Some(C::SetPressure(0.01)));
        assert_eq!(v.status(ms(300)).state, S::Settling);
    }

    #[test]
    fn never_settling_is_a_settle_timeout() {
        let mut v = ThrottleValve::new(CONFIG);
        run(&mut v, 0, 4990, |_| mid(0.5), Some(C::SetPressure(0.1)));
        let r = run(&mut v, 5000, 5000, |_| mid(0.5), None);
        let s = v.status(ms(5100));
        assert_eq!((s.state, s.fault), (S::Fault, Some(F::SettleTimeout)));
        assert_eq!(outputs(r), (0.0, false, false));
        assert_eq!(s.elapsed, Some(BusDuration::from_millis(5000)));
        assert_eq!(s.setpoint, Some(0.1), "what was asked is still shown");
    }

    #[test]
    fn drifting_out_while_controlling_is_a_deviation() {
        let mut v = controlling_at(0.1);
        // A short excursion is ridden out.
        run(&mut v, 310, 700, |_| mid(0.2), None);
        run(&mut v, 710, 1000, |_| mid(0.1), None);
        assert_eq!(v.status(ms(1000)).state, S::Controlling);
        run(&mut v, 1010, 1500, |_| mid(0.2), None);
        assert_eq!(v.status(ms(1500)).state, S::Controlling);
        let r = run(&mut v, 1510, 1510, |_| mid(0.2), None);
        let s = v.status(ms(1510));
        assert_eq!((s.state, s.fault), (S::Fault, Some(F::Deviation)));
        assert_eq!(outputs(r), (0.0, false, false));
    }

    #[test]
    fn a_new_set_point_while_controlling_settles_again() {
        let mut v = controlling_at(0.1);
        run(&mut v, 310, 310, |_| mid(0.1), Some(C::SetPressure(0.2)));
        let s = v.status(ms(310));
        assert_eq!(
            (s.state, s.setpoint, s.output),
            (S::Settling, Some(0.2), 0.2)
        );
        assert_eq!(s.elapsed, Some(BusDuration::ZERO));
    }

    #[test]
    fn zero_opens_the_valve_and_controls_there_without_a_deviation() {
        let mut v = controlling_at(0.1);
        let r = run(&mut v, 310, 600, |_| mid(0.05), Some(C::SetPressure(0.0)));
        assert_eq!(outputs(r), (0.0, true, false));
        let s = v.status(ms(600));
        assert_eq!(
            (s.state, s.timeout),
            (S::Settling, Some(CONFIG.travel_timeout))
        );
        run(&mut v, 610, 610, |_| at(-0.0005, true, false), None);
        assert_eq!(v.status(ms(610)).state, S::Controlling);
        // Any pressure, slightly negative included, for as long as it likes.
        let r = run(
            &mut v,
            620,
            5000,
            |t| at(t as f32 * 1e-4 - 0.001, true, false),
            None,
        );
        assert_eq!(v.status(ms(5000)).state, S::Controlling);
        assert_eq!(outputs(r), (0.0, true, false));
    }

    #[test]
    fn zero_that_never_opens_is_a_travel_timeout() {
        let mut v = ThrottleValve::new(CONFIG);
        run(&mut v, 0, 3000, |_| mid(0.1), Some(C::SetPressure(0.0)));
        let s = v.status(ms(3000));
        assert_eq!((s.state, s.fault), (S::Fault, Some(F::TravelTimeout)));
    }

    #[test]
    fn set_points_are_clamped_and_not_a_number_is_rejected() {
        let mut v = ThrottleValve::new(CONFIG);
        let r = run(&mut v, 0, 0, |_| mid(0.1), Some(C::SetPressure(7.0)));
        assert_eq!(r.setpoint, 1.0);
        let r = run(&mut v, 10, 10, |_| mid(0.1), Some(C::SetPressure(-1.0)));
        assert_eq!(outputs(r), (0.0, true, false), "below zero is zero: open");
        let mut v = controlling_at(0.1);
        for x in [f32::NAN, f32::INFINITY] {
            let r = run(&mut v, 310, 310, |_| mid(0.1), Some(C::SetPressure(x)));
            assert!(r.command_rejected);
            assert_eq!(r.setpoint, 0.1);
            assert_eq!(v.status(ms(310)).state, S::Controlling);
        }
    }

    #[test]
    fn open_or_close_while_controlling_gives_up_control() {
        let mut v = controlling_at(0.1);
        let r = run(&mut v, 310, 310, |_| mid(0.1), Some(C::Close));
        let s = v.status(ms(310));
        assert_eq!((s.state, s.setpoint), (S::Closing, None));
        assert_eq!(outputs(r), (0.0, false, true));
    }

    #[test]
    fn both_limit_switches_made_is_a_fault_after_the_filter() {
        let mut v = ThrottleValve::new(CONFIG);
        run(&mut v, 0, 100, |_| at(0.1, true, false), Some(C::Open));
        // A bounce shorter than the filter is ridden out.
        run(&mut v, 110, 140, |_| at(0.1, true, true), None);
        run(&mut v, 150, 200, |_| at(0.1, true, false), None);
        assert_eq!(v.status(ms(200)).state, S::Open);
        let r = run(&mut v, 210, 260, |_| at(0.1, true, true), None);
        let s = v.status(ms(260));
        assert_eq!((s.state, s.fault), (S::Fault, Some(F::BothLimits)));
        assert_eq!(outputs(r), (0.0, false, false));
        // Idle does not watch them.
        let mut v = ThrottleValve::new(CONFIG);
        run(&mut v, 0, 1000, |_| at(0.1, true, true), None);
        assert_eq!(v.status(ms(1000)).state, S::Idle);
    }

    #[test]
    fn in_fault_only_reset_is_accepted_and_it_leaves_the_valve_idle() {
        let mut v = ThrottleValve::new(CONFIG);
        run(&mut v, 0, 3000, |_| mid(0.1), Some(C::Open));
        assert_eq!(v.status(ms(3000)).state, S::Fault);
        for command in [C::Open, C::Close, C::SetPressure(0.1)] {
            let r = run(&mut v, 3010, 3010, |_| mid(0.1), Some(command));
            assert!(r.command_rejected);
            assert_eq!(outputs(r), (0.0, false, false));
        }
        let r = run(&mut v, 3020, 3020, |_| mid(0.1), Some(C::Reset));
        assert!(!r.command_rejected);
        let s = v.status(ms(3020));
        assert_eq!(
            (s.state, s.fault, s.setpoint, s.elapsed),
            (S::Idle, None, None, None)
        );
        let r = run(&mut v, 3030, 3030, |_| mid(0.1), Some(C::Reset));
        assert!(r.command_rejected, "reset outside fault");
        // After Reset the filter starts again: one bounce is not a fault.
        run(&mut v, 3040, 3040, |_| at(0.1, true, false), Some(C::Open));
        run(&mut v, 3050, 3080, |_| at(0.1, true, true), None);
        assert_eq!(v.status(ms(3080)).state, S::Open);
    }

    #[test]
    fn invalid_inputs_fault_only_while_commanded() {
        let invalid = ThrottleValveInputs {
            valid: false,
            ..mid(0.1)
        };
        let mut v = ThrottleValve::new(CONFIG);
        v.step(ms(0), invalid, None);
        let s = v.status(ms(0));
        assert_eq!((s.state, s.pressure, s.position), (S::Idle, None, None));
        let not_finite = ThrottleValveInputs {
            pressure: f32::NAN,
            ..mid(0.1)
        };
        for inputs in [invalid, not_finite] {
            let mut v = controlling_at(0.1);
            let r = v.step(ms(310), inputs, None);
            let s = v.status(ms(310));
            assert_eq!((s.state, s.fault), (S::Fault, Some(F::IoInvalid)));
            assert_eq!(outputs(r), (0.0, false, false));
        }
    }

    #[test]
    fn bus_loss_turns_every_output_off() {
        let lost = ThrottleValveInputs {
            valid: false,
            bus_lost: true,
            ..mid(0.0)
        };
        for command in [C::Open, C::Close, C::SetPressure(0.1)] {
            let mut v = ThrottleValve::new(CONFIG);
            run(&mut v, 0, 0, |_| mid(0.1), Some(command));
            let r = v.step(ms(10), lost, None);
            let s = v.status(ms(10));
            assert_eq!((s.state, s.fault), (S::Fault, Some(F::IoInvalid)));
            assert_eq!(outputs(r), (0.0, false, false), "{command:?}");
        }
        let mut idle = ThrottleValve::new(CONFIG);
        let r = idle.step(ms(0), lost, None);
        assert_eq!(
            (idle.status(ms(0)).state, outputs(r)),
            (S::Idle, (0.0, false, false))
        );
    }

    #[test]
    fn clear_output_turns_everything_off_now() {
        let mut v = ThrottleValve::new(CONFIG);
        run(&mut v, 0, 100, |_| at(0.1, true, false), Some(C::Open));
        v.clear_output();
        let s = v.status(ms(105));
        assert_eq!(
            (s.output, s.open_output, s.close_output),
            (0.0, false, false)
        );
        v.rest();
        assert_eq!(v.status(ms(110)).state, S::Idle);
    }

    #[test]
    fn rest_leaves_a_fault_for_reset() {
        let mut v = ThrottleValve::new(CONFIG);
        run(&mut v, 0, 3000, |_| mid(0.1), Some(C::Close));
        v.rest();
        let s = v.status(ms(3000));
        assert_eq!((s.state, s.fault), (S::Fault, Some(F::TravelTimeout)));
        assert_eq!(
            (s.output, s.open_output, s.close_output),
            (0.0, false, false)
        );
    }
}
