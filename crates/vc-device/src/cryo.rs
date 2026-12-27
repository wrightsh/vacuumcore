//! A cryo pump: a compressor and the temperature of its cold head (Goal 21,
//! D202).
//!
//! `Start` runs the compressor and begins `Cooling`, which ends in `Cold` at
//! or below one temperature, or in a time-out. In `Cold`, a temperature
//! above a second, higher one for longer than a set time is a fault. Warming
//! the pump to regenerate it is a behavior's work, not this device's.
//!
//! All off, a lost bus, and any exit stop the compressor, and the pump then
//! warms. `Reset` does not: a compressor that a held fault left running runs
//! on, and the pump is `Cooling` again. That is unlike every other kind,
//! since a Reset that warmed the pump would cost hours.
//!
//! These faults are equipment protection and process correctness, not a
//! safety function.

use crate::{BusDuration, BusTime};

/// Below this a reading is not a temperature, in K. No cryo pump gets this
/// cold, and an input in kelvin whose wire is off reads about 0 K.
pub const COLDEST_KELVIN: f32 = 1.0;

/// Whether the compressor runs on in a fault. A lost bus always stops it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CryoOnFault {
    Off,
    /// It stays as it was. A pump that is too warm is not helped by
    /// stopping it.
    #[default]
    Hold,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CryoConfig {
    /// At or below this the pump is cold, in K as every temperature here.
    pub cold_below: f32,
    /// Above this a cold pump is too warm. Higher than `cold_below`, so that
    /// a pump at the edge does not go in and out of `Cold`.
    pub warm_above: f32,
    /// How long `Cooling` may last.
    pub cooldown_timeout: BusDuration,
    /// How long a cold pump may be above `warm_above`.
    pub warm: BusDuration,
    /// How long the running input may be off while the compressor is told to
    /// run: longer than its contactor takes to close.
    pub input_filter: BusDuration,
    pub on_fault: CryoOnFault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryoCommand {
    Start,
    Stop,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryoState {
    /// The compressor is off. The temperature is read and not judged.
    Off,
    Cooling,
    Cold,
    Fault,
}

impl CryoState {
    /// Why this state refuses `command`, or `None` if it accepts it.
    pub fn refusal(self, command: CryoCommand) -> Option<&'static str> {
        match (self, command) {
            (Self::Fault, CryoCommand::Reset) => None,
            (Self::Fault, _) => Some("in fault: reset it first"),
            (_, CryoCommand::Reset) => Some("not in fault"),
            _ => None,
        }
    }

    /// The compressor runs in this state, outside a fault.
    fn running(self) -> bool {
        matches!(self, Self::Cooling | Self::Cold)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryoFault {
    /// Not cold in time.
    CooldownTimeout,
    /// A cold pump was too warm for too long.
    Warm,
    /// The running input went off, or never came on, with the compressor
    /// told to run.
    CompressorLost,
    /// There was no valid temperature while running, or the bus was lost.
    IoInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CryoInputs {
    /// `None` when it cannot be believed: a terminal flags it, or its volts
    /// are off the sensor's curve. One below [`COLDEST_KELVIN`] is not
    /// believed either.
    pub temperature: Option<f32>,
    /// `None` for a pump with no running input.
    pub running: Option<bool>,
    /// False when the bus is lost or a terminal flags an input.
    pub valid: bool,
    /// The bus is lost: the compressor stops, whatever `on_fault` says.
    pub bus_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CryoStep {
    /// The compressor output level to write.
    pub compressor: bool,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CryoStatus {
    pub state: CryoState,
    pub fault: Option<CryoFault>,
    /// The compressor is told to run.
    pub compressor: bool,
    /// The last reading; `None` when it is not valid.
    pub temperature: Option<f32>,
    /// The running input; `None` when there is none or it is not valid.
    pub running: Option<bool>,
    /// Time spent so far in `Cooling`. After a cool-down timeout, the time
    /// it had run when it fired.
    pub elapsed: Option<BusDuration>,
    /// The cool-down timeout, while cooling.
    pub timeout: Option<BusDuration>,
    /// How long the last completed cool-down took.
    pub last_cooldown: Option<BusDuration>,
}

#[derive(Debug, Clone)]
pub struct CryoPump {
    config: CryoConfig,
    state: CryoState,
    fault: Option<CryoFault>,
    compressor: bool,
    temperature: Option<f32>,
    running: Option<bool>,
    /// When `Cooling` began.
    started: BusTime,
    /// Since when a cold pump has been too warm.
    warm_since: Option<BusTime>,
    /// Since when the running input has been off with the compressor on.
    lost_since: Option<BusTime>,
    timed_out_after: Option<BusDuration>,
    last_cooldown: Option<BusDuration>,
}

/// Track `on` and say whether it has held for `time`.
fn held(since: &mut Option<BusTime>, on: bool, now: BusTime, time: BusDuration) -> bool {
    if !on {
        *since = None;
        return false;
    }
    now.since(*since.get_or_insert(now)) >= time
}

impl CryoPump {
    pub fn new(config: CryoConfig) -> Self {
        CryoPump {
            config,
            state: CryoState::Off,
            fault: None,
            compressor: false,
            temperature: None,
            running: None,
            started: BusTime::default(),
            warm_since: None,
            lost_since: None,
            timed_out_after: None,
            last_cooldown: None,
        }
    }

    /// Stop the compressor now, as "All off" does; the state follows at the
    /// next step through [`CryoCommand::Stop`].
    pub fn clear_output(&mut self) {
        self.compressor = false;
    }

    /// `Off` or `Cooling`, with every time started again.
    fn enter(&mut self, state: CryoState, now: BusTime) {
        self.state = state;
        self.compressor = state.running();
        self.fault = None;
        self.started = now;
        self.warm_since = None;
        self.lost_since = None;
        self.timed_out_after = None;
    }

    fn fail(&mut self, cause: CryoFault) {
        self.state = CryoState::Fault;
        self.fault = Some(cause);
        self.warm_since = None;
        self.lost_since = None;
    }

    pub fn step(
        &mut self,
        now: BusTime,
        inputs: CryoInputs,
        command: Option<CryoCommand>,
    ) -> CryoStep {
        use CryoCommand as C;
        use CryoState as S;
        let before = self.compressor;
        let was_fault = self.state == S::Fault;
        let mut rejected = false;
        match command {
            Some(command) if self.state.refusal(command).is_some() => rejected = true,
            Some(C::Start) if self.state == S::Off => self.enter(S::Cooling, now),
            // Running already: nothing to do.
            Some(C::Start) | None => {}
            Some(C::Stop) => self.enter(S::Off, now),
            // One that runs on in the fault is not stopped.
            Some(C::Reset) if self.compressor => self.enter(S::Cooling, now),
            Some(C::Reset) => self.enter(S::Off, now),
        }

        let readable = inputs.valid && !inputs.bus_lost;
        self.temperature = inputs
            .temperature
            .filter(|t| readable && t.is_finite() && *t >= COLDEST_KELVIN);
        self.running = inputs.running.filter(|_| readable);
        if self.state.running() {
            match self.temperature {
                Some(t) => self.follow(now, t),
                None => self.fail(CryoFault::IoInvalid),
            }
        }
        if self.state == S::Fault && !was_fault {
            // A Start in the cycle of the fault switches nothing on.
            self.compressor = before && self.config.on_fault == CryoOnFault::Hold;
        }
        if inputs.bus_lost {
            self.compressor = false;
        }
        CryoStep {
            compressor: self.compressor,
            command_rejected: rejected,
        }
    }

    /// One step while running, with a valid temperature.
    fn follow(&mut self, now: BusTime, temperature: f32) {
        let lost = self.running == Some(false);
        if held(&mut self.lost_since, lost, now, self.config.input_filter) {
            self.fail(CryoFault::CompressorLost);
            return;
        }
        if self.state == CryoState::Cooling {
            let elapsed = now.since(self.started);
            if temperature <= self.config.cold_below {
                self.state = CryoState::Cold;
                self.last_cooldown = Some(elapsed);
            } else if elapsed >= self.config.cooldown_timeout {
                self.timed_out_after = Some(elapsed);
                self.fail(CryoFault::CooldownTimeout);
            }
        } else {
            let warm = temperature > self.config.warm_above;
            if held(&mut self.warm_since, warm, now, self.config.warm) {
                self.fail(CryoFault::Warm);
            }
        }
    }

    pub fn status(&self, now: BusTime) -> CryoStatus {
        let (elapsed, timeout) = match (self.state, self.fault) {
            (CryoState::Cooling, _) => (
                Some(now.since(self.started)),
                Some(self.config.cooldown_timeout),
            ),
            (CryoState::Fault, Some(CryoFault::CooldownTimeout)) => {
                (self.timed_out_after, Some(self.config.cooldown_timeout))
            }
            _ => (None, None),
        };
        CryoStatus {
            state: self.state,
            fault: self.fault,
            compressor: self.compressor,
            temperature: self.temperature,
            running: self.running,
            elapsed,
            timeout,
            last_cooldown: self.last_cooldown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CryoCommand as C;
    use CryoFault as F;
    use CryoState as S;

    const fn dur(ms: u64) -> BusDuration {
        BusDuration::from_millis(ms)
    }

    const CONFIG: CryoConfig = CryoConfig {
        cold_below: 20.0,
        warm_above: 25.0,
        cooldown_timeout: dur(5000),
        warm: dur(300),
        input_filter: dur(100),
        on_fault: CryoOnFault::Hold,
    };
    const OFF: CryoConfig = CryoConfig {
        on_fault: CryoOnFault::Off,
        ..CONFIG
    };

    fn ms(t: u64) -> BusTime {
        BusTime(t * 1_000_000)
    }

    fn at(k: f32) -> CryoInputs {
        CryoInputs {
            temperature: Some(k),
            running: None,
            valid: true,
            bus_lost: false,
        }
    }

    fn contact(k: f32, running: bool) -> CryoInputs {
        CryoInputs {
            running: Some(running),
            ..at(k)
        }
    }

    fn no_reading() -> CryoInputs {
        CryoInputs {
            temperature: None,
            ..at(0.0)
        }
    }

    fn bus_lost() -> CryoInputs {
        CryoInputs {
            valid: false,
            bus_lost: true,
            ..no_reading()
        }
    }

    /// Steps every 10 ms from `from` to `until` inclusive, the first with
    /// `command`; returns the last output, the state, and the fault.
    fn run(
        p: &mut CryoPump,
        from: u64,
        until: u64,
        inputs: CryoInputs,
        mut command: Option<C>,
    ) -> (bool, S, Option<F>) {
        let mut on = false;
        for t in (from..=until).step_by(10) {
            on = p.step(ms(t), inputs, command.take()).compressor;
        }
        let s = p.status(ms(until));
        assert_eq!(s.compressor, on);
        (on, s.state, s.fault)
    }

    /// Cold at 100 ms.
    fn cold(config: CryoConfig) -> CryoPump {
        let mut p = CryoPump::new(config);
        run(&mut p, 0, 90, at(100.0), Some(C::Start));
        assert_eq!(run(&mut p, 100, 100, at(15.0), None), (true, S::Cold, None));
        p
    }

    #[test]
    fn starts_off_and_does_not_judge_the_temperature() {
        let mut p = CryoPump::new(CONFIG);
        for inputs in [at(295.0), at(12.0), no_reading()] {
            assert_eq!(run(&mut p, 0, 10_000, inputs, None), (false, S::Off, None));
            assert_eq!(p.status(ms(10_000)).temperature, inputs.temperature);
        }
        assert_eq!(p.status(ms(10_000)).elapsed, None);
    }

    #[test]
    fn cools_and_is_cold_at_the_limit() {
        let mut p = CryoPump::new(CONFIG);
        assert_eq!(
            run(&mut p, 0, 1000, at(20.1), Some(C::Start)),
            (true, S::Cooling, None)
        );
        let s = p.status(ms(1000));
        assert_eq!((s.elapsed, s.timeout), (Some(dur(1000)), Some(dur(5000))));
        assert_eq!(run(&mut p, 1010, 1010, at(20.0), None).1, S::Cold);
        let s = p.status(ms(1010));
        assert_eq!((s.elapsed, s.last_cooldown), (None, Some(dur(1010))));
        // A second Start is nothing to do, and does not begin again.
        let r = p.step(ms(1020), at(20.0), Some(C::Start));
        assert!(!r.command_rejected && r.compressor);
        assert_eq!(p.status(ms(1020)).state, S::Cold);
        assert_eq!(
            run(&mut p, 1030, 1030, at(20.0), Some(C::Stop)),
            (false, S::Off, None)
        );
    }

    #[test]
    fn a_pump_still_cold_is_cold_at_once() {
        let mut p = CryoPump::new(CONFIG);
        assert_eq!(
            run(&mut p, 0, 0, at(14.0), Some(C::Start)),
            (true, S::Cold, None)
        );
    }

    #[test]
    fn a_pump_that_does_not_get_cold_times_out() {
        for (config, runs_on) in [(CONFIG, true), (OFF, false)] {
            let mut p = CryoPump::new(config);
            let r = run(&mut p, 0, 4990, at(30.0), Some(C::Start));
            assert_eq!(r, (true, S::Cooling, None));
            let r = run(&mut p, 5000, 9000, at(30.0), None);
            assert_eq!(r, (runs_on, S::Fault, Some(F::CooldownTimeout)));
            let s = p.status(ms(9000));
            assert_eq!((s.elapsed, s.timeout), (Some(dur(5000)), Some(dur(5000))));
            // Cold later: the fault stays until Reset.
            assert_eq!(run(&mut p, 9010, 9500, at(15.0), None).1, S::Fault);
        }
    }

    #[test]
    fn warm_is_above_the_higher_limit_for_longer_than_its_time() {
        for (config, runs_on) in [(CONFIG, true), (OFF, false)] {
            let mut p = cold(config);
            // Between the two limits it stays cold.
            assert_eq!(run(&mut p, 110, 5000, at(25.0), None).1, S::Cold);
            // A short excursion does too, and starts the time again.
            assert_eq!(run(&mut p, 5010, 5300, at(40.0), None).1, S::Cold);
            assert_eq!(run(&mut p, 5310, 5310, at(20.0), None).1, S::Cold);
            assert_eq!(run(&mut p, 5320, 5610, at(40.0), None).1, S::Cold);
            assert_eq!(
                run(&mut p, 5620, 5620, at(40.0), None),
                (runs_on, S::Fault, Some(F::Warm))
            );
        }
    }

    /// The one kind whose Reset can leave its output on (D202).
    #[test]
    fn reset_leaves_a_running_compressor_running() {
        let mut p = cold(CONFIG);
        run(&mut p, 110, 500, at(40.0), None);
        assert_eq!(p.status(ms(500)).fault, Some(F::Warm));
        assert_eq!(
            run(&mut p, 510, 5000, at(40.0), Some(C::Reset)),
            (true, S::Cooling, None)
        );
        // With a whole cool-down time of its own.
        assert_eq!(p.status(ms(5000)).elapsed, Some(dur(4490)));
        assert_eq!(run(&mut p, 5010, 5010, at(15.0), None).1, S::Cold);

        // One that was stopped stays so.
        let mut p = cold(OFF);
        run(&mut p, 110, 500, at(40.0), None);
        assert_eq!(
            run(&mut p, 510, 600, at(40.0), Some(C::Reset)),
            (false, S::Off, None)
        );
        // All off in a held fault stops it, so Reset is off too.
        let mut p = cold(CONFIG);
        run(&mut p, 110, 500, at(40.0), None);
        p.clear_output();
        assert_eq!(
            run(&mut p, 510, 510, at(40.0), Some(C::Stop)),
            (false, S::Fault, Some(F::Warm))
        );
        assert_eq!(
            run(&mut p, 520, 520, at(40.0), Some(C::Reset)),
            (false, S::Off, None)
        );
    }

    #[test]
    fn no_valid_temperature_is_a_fault_while_running() {
        let invalid = CryoInputs {
            valid: false,
            ..at(15.0)
        };
        for inputs in [no_reading(), at(f32::NAN), invalid] {
            for (config, runs_on) in [(CONFIG, true), (OFF, false)] {
                let mut p = cold(config);
                assert_eq!(
                    run(&mut p, 110, 110, inputs, None),
                    (runs_on, S::Fault, Some(F::IoInvalid))
                );
                assert_eq!(p.status(ms(110)).temperature, None);
            }
            // A Start with no reading switches nothing on, held or not.
            let mut p = CryoPump::new(CONFIG);
            assert_eq!(
                run(&mut p, 0, 50, inputs, Some(C::Start)),
                (false, S::Fault, Some(F::IoInvalid))
            );
        }
    }

    /// An input in kelvin with its wire off reads about 0 K, which must not
    /// pass for cold (Goal 21 step 21.4).
    #[test]
    fn a_reading_near_0_k_is_no_temperature() {
        for t in [-0.1, 0.0, 0.9] {
            let mut p = CryoPump::new(CONFIG);
            assert_eq!(
                run(&mut p, 0, 0, at(t), Some(C::Start)),
                (false, S::Fault, Some(F::IoInvalid)),
                "{t} K"
            );
            let mut p = cold(CONFIG);
            assert_eq!(
                run(&mut p, 110, 110, at(t), None),
                (true, S::Fault, Some(F::IoInvalid)),
                "{t} K"
            );
        }
        let mut p = CryoPump::new(CONFIG);
        let (_, state, _) = run(&mut p, 0, 0, at(COLDEST_KELVIN), Some(C::Start));
        assert_eq!(state, S::Cold);
    }

    #[test]
    fn a_lost_bus_stops_the_compressor_whatever_on_fault_says() {
        let mut p = cold(CONFIG);
        assert_eq!(
            run(&mut p, 110, 110, bus_lost(), None),
            (false, S::Fault, Some(F::IoInvalid))
        );
        // It does not come back with the bus, nor with Reset.
        assert!(!run(&mut p, 120, 200, at(15.0), None).0);
        assert_eq!(
            run(&mut p, 210, 300, at(15.0), Some(C::Reset)),
            (false, S::Off, None)
        );
        // In a held fault too.
        let mut p = cold(CONFIG);
        assert!(run(&mut p, 110, 500, at(40.0), None).0);
        assert!(!run(&mut p, 510, 510, bus_lost(), None).0);
        assert!(!run(&mut p, 520, 600, at(40.0), None).0);
        // At rest it is no fault.
        let mut p = CryoPump::new(CONFIG);
        assert_eq!(run(&mut p, 0, 100, bus_lost(), None), (false, S::Off, None));
    }

    #[test]
    fn the_running_input_must_follow_the_compressor() {
        // The contact comes on late, within the filter.
        let mut p = CryoPump::new(CONFIG);
        run(&mut p, 0, 90, contact(100.0, false), Some(C::Start));
        assert_eq!(run(&mut p, 100, 900, contact(15.0, true), None).1, S::Cold);
        // A dropout shorter than the filter, then one as long.
        assert_eq!(
            run(&mut p, 910, 1000, contact(15.0, false), None).1,
            S::Cold
        );
        run(&mut p, 1010, 1010, contact(15.0, true), None);
        assert_eq!(
            run(&mut p, 1020, 1110, contact(15.0, false), None).1,
            S::Cold
        );
        assert_eq!(
            run(&mut p, 1120, 1120, contact(15.0, false), None),
            (true, S::Fault, Some(F::CompressorLost))
        );
        // Reset gives it a whole filter again.
        let r = run(&mut p, 1130, 1220, contact(30.0, false), Some(C::Reset));
        assert_eq!(r, (true, S::Cooling, None));
        assert_eq!(
            run(&mut p, 1230, 1230, contact(30.0, false), None).2,
            Some(F::CompressorLost)
        );
        // Off, the contact is not judged.
        let mut p = CryoPump::new(CONFIG);
        for on in [true, false] {
            assert_eq!(run(&mut p, 0, 900, contact(290.0, on), None).1, S::Off);
        }
    }

    #[test]
    fn refusals() {
        let mut p = CryoPump::new(CONFIG);
        assert!(p.step(ms(0), at(290.0), Some(C::Reset)).command_rejected);
        assert!(!p.step(ms(10), at(290.0), Some(C::Stop)).command_rejected);
        for s in [S::Off, S::Cooling, S::Cold] {
            assert_eq!(s.refusal(C::Start), None);
            assert_eq!(s.refusal(C::Stop), None);
            assert_eq!(s.refusal(C::Reset), Some("not in fault"));
        }
        for c in [C::Start, C::Stop] {
            assert_eq!(S::Fault.refusal(c), Some("in fault: reset it first"));
        }
        assert_eq!(S::Fault.refusal(C::Reset), None);
    }
}
