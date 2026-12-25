//! An RF matching network that tunes by itself, on analog and digital lines
//! (D192 to D195): a hold output, its two capacitor positions in, and
//! optionally the two positions to hold out.
//!
//! The match closes its own loop on magnitude and phase. With `hold` off it
//! is left to that: `Auto`, where it starts, and where Reset, All off, every
//! fault, and a lost bus leave it. In `Auto` no position is judged.
//!
//! `Hold` stops it from tuning. With set positions wired it is `Moving` until
//! both capacitors are within tolerance of theirs, and then `Holding`, or it
//! ends in a move timeout; in `Holding` a capacitor out of tolerance for
//! longer than the deviation time is a fault. Without them the capacitors
//! stay where they are: it is `Holding` at once, with nothing to judge a
//! position against.
//!
//! The DC bias and the magnitude and phase errors are readings only: nothing
//! here acts on them (D194). These faults are equipment protection and
//! process correctness, not a safety function.

use crate::{BusDuration, BusTime};

/// The two set position outputs, for a match that has them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RfMatchPositioning {
    /// The set positions it starts with, in % of travel.
    pub load_preset: f32,
    pub tune_preset: f32,
    /// How far a capacitor may be from its set position, in % of travel.
    pub tolerance: f32,
    /// How long `Moving` may last.
    pub move_timeout: BusDuration,
    /// How long a capacitor may be out of tolerance in `Holding`.
    pub deviation: BusDuration,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RfMatchConfig {
    /// `None` for a match without set position outputs, which holds where
    /// it is.
    pub positioning: Option<RfMatchPositioning>,
    /// How long `failed` must be on, or the inputs invalid, to be a fault.
    pub input_filter: BusDuration,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RfMatchCommand {
    /// Let go: the match tunes by itself.
    Auto,
    Hold,
    /// In % of travel, clamped to `0..=100`. In `Auto` it is kept for the
    /// next hold. Not a finite number: rejected.
    SetLoad(f32),
    SetTune(f32),
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RfMatchState {
    /// The hold output is off: the match is left to itself.
    Auto,
    Moving,
    Holding,
    Fault,
}

impl RfMatchState {
    /// Why this state refuses `command`, for a match that is `positioned`
    /// (has set position outputs) or not, or `None` if it accepts it.
    pub fn refusal(self, command: RfMatchCommand, positioned: bool) -> Option<&'static str> {
        use RfMatchCommand as C;
        match (self, command) {
            (_, C::SetLoad(v) | C::SetTune(v)) if !v.is_finite() => Some("not a number"),
            (_, C::SetLoad(_) | C::SetTune(_)) if !positioned => {
                Some("this match has no set positions")
            }
            (Self::Fault, C::Reset) => None,
            (Self::Fault, _) => Some("in fault: reset it first"),
            (_, C::Reset) => Some("not in fault"),
            _ => None,
        }
    }

    /// Ready for RF: tuning by itself, or held where it was told (D195).
    pub fn is_ready(self) -> bool {
        matches!(self, Self::Auto | Self::Holding)
    }

    /// The hold output is on.
    fn held(self) -> bool {
        matches!(self, Self::Moving | Self::Holding)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RfMatchFault {
    /// A capacitor did not reach its set position in time.
    MoveTimeout,
    /// A capacitor out of tolerance for too long while `Holding`.
    PositionLost,
    /// The match reports a failure.
    MatchFailed,
    /// The inputs were invalid while the match was held, or the bus was
    /// lost then.
    IoInvalid,
}

/// Digital inputs are already corrected for `active_low`: `true` is
/// asserted. `None` for an input that is not wired.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RfMatchInputs {
    /// In % of travel.
    pub load_position: f32,
    pub tune_position: f32,
    /// The motors run. Shown only: off does not say that it is matched.
    pub tuning: Option<bool>,
    pub failed: Option<bool>,
    /// The readings that nothing acts on, in their signals' units; `None`
    /// also when one is not valid, which is no fault.
    pub dc_bias: Option<f32>,
    pub mag_error: Option<f32>,
    pub phase_error: Option<f32>,
    /// False when the terminal flags a position or a digital input, or the
    /// bus is lost.
    pub valid: bool,
    /// The bus is lost: every output goes off.
    pub bus_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RfMatchStep {
    pub hold: bool,
    /// The set positions to write, in % of travel. Zero until the first
    /// hold; kept in `Auto` after it, so that letting go does not pull a
    /// capacitor towards 0.
    pub load_setpoint: f32,
    pub tune_setpoint: f32,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RfMatchStatus {
    pub state: RfMatchState,
    pub fault: Option<RfMatchFault>,
    pub hold: bool,
    /// It has set position outputs.
    pub positioned: bool,
    /// The positions to hold, also in `Auto` and in fault, where they wait
    /// for the next hold; `None` without set position outputs.
    pub load_setpoint: Option<f32>,
    pub tune_setpoint: Option<f32>,
    /// The inputs as last read; `None` when invalid or not wired.
    pub load_position: Option<f32>,
    pub tune_position: Option<f32>,
    pub tuning: Option<bool>,
    pub failed: Option<bool>,
    pub dc_bias: Option<f32>,
    pub mag_error: Option<f32>,
    pub phase_error: Option<f32>,
    /// Time so far in `Moving`. After a move timeout, the time it had run.
    pub elapsed: Option<BusDuration>,
    pub timeout: Option<BusDuration>,
    /// How long the last completed move took.
    pub last_move: Option<BusDuration>,
}

/// Since when a condition has held, for a filter.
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
}

#[derive(Debug, Clone)]
pub struct RfMatch {
    config: RfMatchConfig,
    state: RfMatchState,
    fault: Option<RfMatchFault>,
    load: f32,
    tune: f32,
    hold: bool,
    /// The set position outputs carry their values rather than zero.
    driven: bool,
    inputs: Option<RfMatchInputs>,
    /// When the current move began.
    started: BusTime,
    out_of_band: Since,
    failed: Since,
    invalid: Since,
    timed_out_after: Option<BusDuration>,
    last_move: Option<BusDuration>,
}

impl RfMatch {
    pub fn new(config: RfMatchConfig) -> Self {
        let (load, tune) = config
            .positioning
            .map_or((0.0, 0.0), |p| (p.load_preset, p.tune_preset));
        RfMatch {
            config,
            state: RfMatchState::Auto,
            fault: None,
            load,
            tune,
            hold: false,
            driven: false,
            inputs: None,
            started: BusTime::default(),
            out_of_band: Since::default(),
            failed: Since::default(),
            invalid: Since::default(),
            timed_out_after: None,
            last_move: None,
        }
    }

    fn positioned(&self) -> bool {
        self.config.positioning.is_some()
    }

    /// Turn every output off now, as "All off" does; the state follows at
    /// the next step through [`RfMatch::rest`].
    pub fn clear_output(&mut self) {
        self.hold = false;
        self.driven = false;
    }

    /// All off at a step: `Auto` with every output off. A match in fault
    /// stays in fault, its outputs already off, until Reset.
    pub fn rest(&mut self) {
        if self.state != RfMatchState::Fault {
            self.let_go();
        }
        self.clear_output();
    }

    /// To `Auto`. The set positions, and their outputs, stay as they are.
    fn let_go(&mut self) {
        self.state = RfMatchState::Auto;
        self.hold = false;
        self.out_of_band = Since::default();
        self.invalid = Since::default();
    }

    /// Every fault lets go, with every output off.
    fn fail(&mut self, cause: RfMatchFault) {
        self.let_go();
        self.clear_output();
        self.state = RfMatchState::Fault;
        self.fault = Some(cause);
    }

    /// Hold, at the set positions if there are any.
    fn begin_hold(&mut self, now: BusTime) {
        self.hold = true;
        self.driven = self.positioned();
        self.started = now;
        self.timed_out_after = None;
        self.out_of_band = Since::default();
        self.state = if self.positioned() {
            RfMatchState::Moving
        } else {
            RfMatchState::Holding
        };
    }

    fn command(&mut self, now: BusTime, command: RfMatchCommand) {
        use RfMatchCommand as C;
        match command {
            C::Auto => self.let_go(),
            // Asked again while held: nothing restarts.
            C::Hold if self.state.held() => {}
            C::Hold => self.begin_hold(now),
            C::SetLoad(v) | C::SetTune(v) => {
                let v = v.clamp(0.0, 100.0);
                if matches!(command, C::SetLoad(_)) {
                    self.load = v;
                } else {
                    self.tune = v;
                }
                if self.state.held() {
                    self.begin_hold(now);
                }
            }
            C::Reset => {
                self.fault = None;
                self.failed = Since::default();
                self.timed_out_after = None;
                self.let_go();
            }
        }
    }

    pub fn step(
        &mut self,
        now: BusTime,
        inputs: RfMatchInputs,
        command: Option<RfMatchCommand>,
    ) -> RfMatchStep {
        let mut rejected = false;
        if let Some(command) = command {
            if self.state.refusal(command, self.positioned()).is_some() {
                rejected = true;
            } else {
                self.command(now, command);
            }
        }

        let readable = inputs.valid
            && !inputs.bus_lost
            && inputs.load_position.is_finite()
            && inputs.tune_position.is_finite();
        self.inputs = readable.then_some(inputs);
        let invalid = self.invalid.held(!readable, now, self.config.input_filter);
        if self.state.held() && (inputs.bus_lost || invalid) {
            self.fail(RfMatchFault::IoInvalid);
        }
        if inputs.bus_lost {
            // Every output goes off and stays there (D24).
            self.clear_output();
        }
        if readable {
            self.follow(now, inputs);
        }
        let output = |set: f32| if self.driven { set } else { 0.0 };
        RfMatchStep {
            hold: self.hold,
            load_setpoint: output(self.load),
            tune_setpoint: output(self.tune),
            command_rejected: rejected,
        }
    }

    /// One step with valid inputs.
    fn follow(&mut self, now: BusTime, inputs: RfMatchInputs) {
        // A failure faults in any state, so it is seen before RF is asked
        // for.
        if self
            .failed
            .held(inputs.failed == Some(true), now, self.config.input_filter)
            && self.state != RfMatchState::Fault
        {
            self.fail(RfMatchFault::MatchFailed);
            return;
        }
        let Some(p) = self.config.positioning else {
            return;
        };
        let within = (inputs.load_position - self.load).abs() <= p.tolerance
            && (inputs.tune_position - self.tune).abs() <= p.tolerance;
        match self.state {
            RfMatchState::Moving => {
                let elapsed = now.since(self.started);
                if within {
                    self.state = RfMatchState::Holding;
                    self.last_move = Some(elapsed);
                } else if elapsed >= p.move_timeout {
                    self.timed_out_after = Some(elapsed);
                    self.fail(RfMatchFault::MoveTimeout);
                }
            }
            RfMatchState::Holding => {
                if self.out_of_band.held(!within, now, p.deviation) {
                    self.fail(RfMatchFault::PositionLost);
                }
            }
            RfMatchState::Auto | RfMatchState::Fault => {}
        }
    }

    pub fn status(&self, now: BusTime) -> RfMatchStatus {
        let timeout = self.config.positioning.map(|p| p.move_timeout);
        let (elapsed, timeout) = match (self.state, self.fault) {
            (RfMatchState::Moving, _) => (Some(now.since(self.started)), timeout),
            (RfMatchState::Fault, Some(RfMatchFault::MoveTimeout)) => {
                (self.timed_out_after, timeout)
            }
            _ => (None, None),
        };
        let i = self.inputs;
        let finite = |v: Option<f32>| v.filter(|v| v.is_finite());
        RfMatchStatus {
            state: self.state,
            fault: self.fault,
            hold: self.hold,
            positioned: self.positioned(),
            load_setpoint: self.positioned().then_some(self.load),
            tune_setpoint: self.positioned().then_some(self.tune),
            load_position: i.map(|i| i.load_position),
            tune_position: i.map(|i| i.tune_position),
            tuning: i.and_then(|i| i.tuning),
            failed: i.and_then(|i| i.failed),
            dc_bias: finite(i.and_then(|i| i.dc_bias)),
            mag_error: finite(i.and_then(|i| i.mag_error)),
            phase_error: finite(i.and_then(|i| i.phase_error)),
            elapsed,
            timeout,
            last_move: self.last_move,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RfMatchCommand as C;
    use RfMatchFault as F;
    use RfMatchState as S;

    const POSITIONING: RfMatchPositioning = RfMatchPositioning {
        load_preset: 40.0,
        tune_preset: 60.0,
        tolerance: 2.0,
        move_timeout: BusDuration::from_millis(5000),
        deviation: BusDuration::from_millis(500),
    };
    const CONFIG: RfMatchConfig = RfMatchConfig {
        positioning: Some(POSITIONING),
        input_filter: BusDuration::from_millis(50),
    };
    /// A match without set position outputs, as a Navio.
    const FREEZES: RfMatchConfig = RfMatchConfig {
        positioning: None,
        ..CONFIG
    };

    fn ms(n: u64) -> BusTime {
        BusTime(BusDuration::from_millis(n).as_nanos())
    }

    /// Valid inputs with everything wired and healthy.
    fn at(load: f32, tune: f32) -> RfMatchInputs {
        RfMatchInputs {
            load_position: load,
            tune_position: tune,
            tuning: Some(false),
            failed: Some(false),
            dc_bias: Some(0.5),
            mag_error: Some(-0.1),
            phase_error: Some(0.2),
            valid: true,
            bus_lost: false,
        }
    }

    fn failed(load: f32, tune: f32) -> RfMatchInputs {
        RfMatchInputs {
            failed: Some(true),
            ..at(load, tune)
        }
    }

    fn invalid() -> RfMatchInputs {
        RfMatchInputs {
            valid: false,
            ..at(40.0, 60.0)
        }
    }

    fn bus_lost() -> RfMatchInputs {
        RfMatchInputs {
            bus_lost: true,
            ..invalid()
        }
    }

    /// Step every 10 ms from `from` to `until` inclusive, the first step
    /// with `command`.
    fn run(
        m: &mut RfMatch,
        from: u64,
        until: u64,
        inputs: impl Fn(u64) -> RfMatchInputs,
        mut command: Option<RfMatchCommand>,
    ) -> RfMatchStep {
        let mut last = None;
        let mut t = from;
        while t <= until {
            last = Some(m.step(ms(t), inputs(t), command.take()));
            t += 10;
        }
        last.unwrap()
    }

    fn outputs(r: RfMatchStep) -> (bool, f32, f32) {
        (r.hold, r.load_setpoint, r.tune_setpoint)
    }

    const OFF: (bool, f32, f32) = (false, 0.0, 0.0);
    const HELD: (bool, f32, f32) = (true, 40.0, 60.0);

    /// Holding at its presets from 0 ms.
    fn holding() -> RfMatch {
        let mut m = RfMatch::new(CONFIG);
        let r = m.step(ms(0), at(40.0, 60.0), Some(C::Hold));
        assert_eq!(outputs(r), HELD);
        assert_eq!(m.status(ms(0)).state, S::Holding);
        m
    }

    fn assert_fault(m: &RfMatch, r: RfMatchStep, cause: F) {
        let s = m.status(ms(0));
        assert_eq!((s.state, s.fault), (S::Fault, Some(cause)));
        assert_eq!(outputs(r), OFF, "every output is off in {cause:?}");
        assert!(!s.hold);
    }

    #[test]
    fn starts_in_auto_with_every_output_off() {
        let mut m = RfMatch::new(CONFIG);
        let r = m.step(ms(0), at(10.0, 90.0), None);
        assert_eq!(outputs(r), OFF);
        let s = m.status(ms(0));
        assert_eq!((s.state, s.fault), (S::Auto, None));
        assert_eq!((s.load_setpoint, s.tune_setpoint), (Some(40.0), Some(60.0)));
        assert_eq!((s.load_position, s.tune_position), (Some(10.0), Some(90.0)));
        assert_eq!(s.dc_bias, Some(0.5));
        assert_eq!((s.mag_error, s.phase_error), (Some(-0.1), Some(0.2)));
    }

    #[test]
    fn no_position_is_judged_in_auto() {
        let mut m = RfMatch::new(CONFIG);
        let wanders = |t: u64| RfMatchInputs {
            tuning: Some(true),
            ..at((t / 100) as f32, 100.0)
        };
        run(&mut m, 0, 10_000, wanders, None);
        let s = m.status(ms(10_000));
        assert_eq!((s.state, s.tuning), (S::Auto, Some(true)));
    }

    #[test]
    fn hold_moves_until_both_capacitors_are_there() {
        let mut m = RfMatch::new(CONFIG);
        let r = run(&mut m, 0, 990, |_| at(10.0, 60.0), Some(C::Hold));
        assert_eq!(outputs(r), HELD);
        let s = m.status(ms(990));
        assert_eq!(s.state, S::Moving);
        assert_eq!(s.elapsed, Some(BusDuration::from_millis(990)));
        assert_eq!(s.timeout, Some(POSITIONING.move_timeout));
        // One of the two is not enough, and the edge of the tolerance is
        // within it.
        run(&mut m, 1000, 1000, |_| at(40.0, 57.9), None);
        assert_eq!(m.status(ms(1000)).state, S::Moving);
        run(&mut m, 1010, 1010, |_| at(42.0, 58.0), None);
        let s = m.status(ms(1010));
        assert_eq!(s.state, S::Holding);
        assert_eq!(s.last_move, Some(BusDuration::from_millis(1010)));
        assert_eq!((s.elapsed, s.timeout), (None, None));
    }

    #[test]
    fn a_capacitor_that_does_not_arrive_is_a_move_timeout() {
        for stuck in [at(10.0, 60.0), at(40.0, 10.0)] {
            let mut m = RfMatch::new(CONFIG);
            run(&mut m, 0, 4990, |_| stuck, Some(C::Hold));
            assert_eq!(m.status(ms(4990)).state, S::Moving);
            let r = run(&mut m, 5000, 5000, |_| stuck, None);
            assert_fault(&m, r, F::MoveTimeout);
            let s = m.status(ms(9000));
            assert_eq!(s.elapsed, Some(BusDuration::from_millis(5000)));
            assert_eq!(s.timeout, Some(POSITIONING.move_timeout));
        }
    }

    #[test]
    fn asking_to_hold_again_does_not_restart_the_move_time() {
        let mut m = RfMatch::new(CONFIG);
        run(&mut m, 0, 3000, |_| at(10.0, 60.0), Some(C::Hold));
        let r = run(&mut m, 3010, 4990, |_| at(10.0, 60.0), Some(C::Hold));
        assert!(!r.command_rejected);
        let r = run(&mut m, 5000, 5000, |_| at(10.0, 60.0), None);
        assert_fault(&m, r, F::MoveTimeout);
    }

    #[test]
    fn a_new_set_position_while_held_moves_and_starts_the_time_again() {
        let mut m = holding();
        let r = run(
            &mut m,
            3000,
            3000,
            |_| at(40.0, 60.0),
            Some(C::SetLoad(70.0)),
        );
        assert_eq!(outputs(r), (true, 70.0, 60.0));
        assert_eq!(m.status(ms(3000)).state, S::Moving);
        run(&mut m, 3010, 6000, |_| at(50.0, 60.0), None);
        // Again on the way: the time runs from here.
        let r = run(
            &mut m,
            6010,
            10_000,
            |_| at(50.0, 60.0),
            Some(C::SetTune(20.0)),
        );
        assert_eq!(outputs(r), (true, 70.0, 20.0));
        assert_eq!(m.status(ms(10_000)).state, S::Moving);
        run(&mut m, 10_010, 10_010, |_| at(70.0, 20.0), None);
        assert_eq!(m.status(ms(10_010)).state, S::Holding);
    }

    #[test]
    fn a_set_position_in_auto_is_kept_for_the_next_hold() {
        let mut m = RfMatch::new(CONFIG);
        let r = run(&mut m, 0, 0, |_| at(10.0, 10.0), Some(C::SetLoad(25.0)));
        assert_eq!(outputs(r), OFF, "nothing is written before a hold");
        assert_eq!(m.status(ms(0)).load_setpoint, Some(25.0));
        let r = run(&mut m, 10, 10, |_| at(25.0, 60.0), Some(C::Hold));
        assert_eq!(outputs(r), (true, 25.0, 60.0));
        assert_eq!(m.status(ms(10)).state, S::Holding);
    }

    #[test]
    fn letting_go_keeps_the_set_position_outputs() {
        let mut m = holding();
        let r = run(&mut m, 10, 5000, |_| at(80.0, 5.0), Some(C::Auto));
        assert_eq!(m.status(ms(5000)).state, S::Auto);
        assert_eq!(outputs(r), (false, 40.0, 60.0));
        // Again in auto: taken, and nothing changes.
        let r = run(&mut m, 5010, 5010, |_| at(80.0, 5.0), Some(C::Auto));
        assert_eq!(
            (r.command_rejected, outputs(r)),
            (false, (false, 40.0, 60.0))
        );
    }

    #[test]
    fn auto_ends_a_move() {
        let mut m = RfMatch::new(CONFIG);
        run(&mut m, 0, 1000, |_| at(10.0, 10.0), Some(C::Hold));
        run(&mut m, 1010, 9000, |_| at(10.0, 10.0), Some(C::Auto));
        let s = m.status(ms(9000));
        assert_eq!((s.state, s.elapsed), (S::Auto, None));
    }

    #[test]
    fn a_capacitor_that_leaves_is_position_lost_after_the_deviation_time() {
        let mut m = holding();
        // A short excursion stays in `Holding`, and coming back starts the
        // time again.
        let away = |_| at(40.0, 70.0);
        run(&mut m, 1000, 1490, away, None);
        run(&mut m, 1500, 1500, |_| at(40.0, 60.0), None);
        run(&mut m, 1510, 2000, away, None);
        assert_eq!(m.status(ms(2000)).state, S::Holding);
        let r = run(&mut m, 2010, 2010, away, None);
        assert_fault(&m, r, F::PositionLost);
    }

    #[test]
    fn a_failure_faults_in_every_state_after_the_filter() {
        let holds = Some(C::Hold);
        for (command, position) in [(None, 40.0), (holds, 40.0), (holds, 10.0)] {
            let mut m = RfMatch::new(CONFIG);
            run(&mut m, 0, 100, |_| at(position, 60.0), command);
            run(&mut m, 110, 150, |_| failed(position, 60.0), None);
            assert_ne!(m.status(ms(150)).state, S::Fault, "{command:?}");
            let r = run(&mut m, 160, 160, |_| failed(position, 60.0), None);
            assert_fault(&m, r, F::MatchFailed);
        }
    }

    #[test]
    fn a_short_failure_is_ridden_out() {
        let mut m = holding();
        for t in [100, 200, 300] {
            run(&mut m, t, t + 40, |_| failed(40.0, 60.0), None);
            run(&mut m, t + 50, t + 90, |_| at(40.0, 60.0), None);
        }
        assert_eq!(m.status(ms(390)).state, S::Holding);
    }

    #[test]
    fn reset_goes_to_auto_and_keeps_the_set_positions() {
        let mut m = holding();
        run(&mut m, 10, 10, |_| at(40.0, 60.0), Some(C::SetLoad(70.0)));
        run(&mut m, 20, 6000, |_| at(40.0, 60.0), None);
        assert_eq!(m.status(ms(6000)).fault, Some(F::MoveTimeout));
        let r = run(&mut m, 6010, 6010, |_| at(40.0, 60.0), Some(C::Reset));
        assert_eq!((r.command_rejected, outputs(r)), (false, OFF));
        let s = m.status(ms(6010));
        assert_eq!((s.state, s.fault, s.elapsed), (S::Auto, None, None));
        assert_eq!((s.load_setpoint, s.tune_setpoint), (Some(70.0), Some(60.0)));
    }

    #[test]
    fn a_failure_still_there_faults_again_after_a_whole_filter() {
        let mut m = RfMatch::new(CONFIG);
        run(&mut m, 0, 1000, |_| failed(40.0, 60.0), None);
        assert_eq!(m.status(ms(1000)).fault, Some(F::MatchFailed));
        run(&mut m, 1010, 1050, |_| failed(40.0, 60.0), Some(C::Reset));
        assert_eq!(m.status(ms(1050)).state, S::Auto);
        let r = run(&mut m, 1060, 1060, |_| failed(40.0, 60.0), None);
        assert_fault(&m, r, F::MatchFailed);
    }

    #[test]
    fn invalid_inputs_fault_while_held_after_the_filter() {
        let mut m = holding();
        run(&mut m, 10, 50, |_| invalid(), None);
        assert_eq!(m.status(ms(50)).state, S::Holding);
        run(&mut m, 60, 60, |_| at(40.0, 60.0), None);
        run(&mut m, 70, 110, |_| invalid(), None);
        assert_eq!(m.status(ms(110)).state, S::Holding);
        assert_eq!(m.status(ms(110)).load_position, None);
        let r = run(&mut m, 120, 120, |_| invalid(), None);
        assert_fault(&m, r, F::IoInvalid);
        // A position that is not a number is not a position.
        let mut m = holding();
        let r = run(&mut m, 10, 60, |_| at(f32::NAN, 60.0), None);
        assert_fault(&m, r, F::IoInvalid);
    }

    #[test]
    fn invalid_inputs_are_no_fault_in_auto() {
        let mut m = RfMatch::new(CONFIG);
        run(&mut m, 0, 5000, |_| invalid(), None);
        let s = m.status(ms(5000));
        assert_eq!((s.state, s.load_position, s.tuning), (S::Auto, None, None));
    }

    #[test]
    fn a_lost_bus_faults_at_once_while_held_and_turns_every_output_off() {
        let mut m = holding();
        let r = run(&mut m, 10, 10, |_| bus_lost(), None);
        assert_fault(&m, r, F::IoInvalid);
        // In auto it is no fault, but the set position outputs go to zero
        // and stay there when the bus is back.
        let mut m = holding();
        run(&mut m, 10, 10, |_| at(40.0, 60.0), Some(C::Auto));
        let r = run(&mut m, 20, 20, |_| bus_lost(), None);
        assert_eq!((m.status(ms(20)).state, outputs(r)), (S::Auto, OFF));
        let r = run(&mut m, 30, 30, |_| at(40.0, 60.0), None);
        assert_eq!(outputs(r), OFF);
    }

    #[test]
    fn all_off_lets_go_and_leaves_a_fault_in_fault() {
        let mut m = holding();
        m.clear_output();
        m.rest();
        let r = run(&mut m, 10, 10, |_| at(40.0, 60.0), None);
        assert_eq!((m.status(ms(10)).state, outputs(r)), (S::Auto, OFF));
        let mut m = holding();
        run(&mut m, 10, 10, |_| bus_lost(), None);
        m.rest();
        let r = run(&mut m, 20, 20, |_| at(40.0, 60.0), None);
        assert_fault(&m, r, F::IoInvalid);
    }

    #[test]
    fn a_match_without_set_positions_holds_where_it_is() {
        let mut m = RfMatch::new(FREEZES);
        let r = run(&mut m, 0, 0, |_| at(33.0, 71.0), Some(C::Hold));
        assert_eq!(outputs(r), (true, 0.0, 0.0));
        let s = m.status(ms(0));
        assert_eq!((s.state, s.positioned), (S::Holding, false));
        assert_eq!((s.load_setpoint, s.tune_setpoint), (None, None));
        // Nothing to judge a position against.
        let r = run(&mut m, 10, 20_000, |_| at(90.0, 5.0), None);
        assert_eq!(m.status(ms(20_000)).state, S::Holding);
        assert!(r.hold);
        for c in [C::SetLoad(50.0), C::SetTune(50.0)] {
            let r = run(&mut m, 20_010, 20_010, |_| at(90.0, 5.0), Some(c));
            assert!(r.command_rejected, "{c:?}");
        }
        let r = run(&mut m, 20_020, 20_080, |_| failed(90.0, 5.0), None);
        assert_fault(&m, r, F::MatchFailed);
    }

    #[test]
    fn refusals() {
        for state in [S::Auto, S::Moving, S::Holding, S::Fault] {
            let fault = state == S::Fault;
            for c in [C::Auto, C::Hold, C::SetLoad(1.0), C::SetTune(1.0)] {
                assert_eq!(state.refusal(c, true).is_some(), fault, "{state:?} {c:?}");
            }
            assert_eq!(state.refusal(C::Reset, true).is_some(), !fault, "{state:?}");
            for v in [f32::NAN, f32::INFINITY] {
                assert_eq!(state.refusal(C::SetLoad(v), true), Some("not a number"));
                assert_eq!(state.refusal(C::SetTune(v), true), Some("not a number"));
            }
            assert!(state.refusal(C::SetLoad(1.0), false).is_some());
        }
        let mut m = holding();
        let r = run(
            &mut m,
            10,
            10,
            |_| at(40.0, 60.0),
            Some(C::SetLoad(f32::NAN)),
        );
        assert!(r.command_rejected);
        assert_eq!(outputs(r), HELD);
    }

    #[test]
    fn set_positions_are_held_to_the_travel() {
        let mut m = RfMatch::new(CONFIG);
        run(&mut m, 0, 0, |_| at(0.0, 0.0), Some(C::SetLoad(-5.0)));
        run(&mut m, 10, 10, |_| at(0.0, 0.0), Some(C::SetTune(120.0)));
        let s = m.status(ms(10));
        assert_eq!((s.load_setpoint, s.tune_setpoint), (Some(0.0), Some(100.0)));
    }

    #[test]
    fn ready_is_auto_or_holding() {
        let ready = [S::Auto, S::Moving, S::Holding, S::Fault].map(S::is_ready);
        assert_eq!(ready, [true, false, true, false]);
    }

    #[test]
    fn the_readings_nothing_acts_on_never_fault() {
        let mut m = holding();
        let odd = |_| RfMatchInputs {
            dc_bias: Some(f32::NAN),
            mag_error: None,
            phase_error: Some(1e9),
            ..at(40.0, 60.0)
        };
        run(&mut m, 10, 5000, odd, None);
        let s = m.status(ms(5000));
        assert_eq!((s.state, s.dc_bias, s.mag_error), (S::Holding, None, None));
        assert_eq!(s.phase_error, Some(1e9));
    }
}
