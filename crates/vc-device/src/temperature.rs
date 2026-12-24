//! A temperature controller, such as an Omron E5CC (Goal 17, D180): a set
//! point and run or stop out, a temperature in, and optionally an alarm and
//! the power it is giving.
//!
//! The instrument closes its own loop; VacuumCore gives it a set point,
//! tells it to run, and reads it back. Off is told to stop, which is not
//! cool, and leaves the set point as it was. `SetTemperature` starts
//! `Settling`, which ends in `AtTemperature` once the temperature has stayed
//! within tolerance for the settle time, or in a settle timeout. In
//! `AtTemperature`, a temperature out of tolerance for longer than the
//! deviation time is a fault. 0 is a temperature like any other.
//!
//! What this device writes reaches an instrument on a serial line late or
//! not at all, and stands there when the line is cut (D177). What must be
//! off is switched by a device with an output of its own, the heater's
//! contactor. These faults are equipment protection and process
//! correctness, not a safety function.

use crate::{BusDuration, BusTime};

/// Whether the controller is told to stop in a fault. The alarm and a lost
/// bus always ask for stop, and so does Reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TemperatureOnFault {
    #[default]
    Off,
    /// It runs on at the set point it had before the cycle of the fault.
    Hold,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemperatureConfig {
    /// A set point is clamped to `min..=max`, in °C as every temperature
    /// here.
    pub min: f32,
    pub max: f32,
    /// How far the temperature may be from the set point and count as on it.
    pub tolerance: f32,
    /// How long the temperature must stay within tolerance to have settled.
    pub settle: BusDuration,
    /// How long `Settling` may last.
    pub settle_timeout: BusDuration,
    /// How long the temperature may be out of tolerance in `AtTemperature`.
    pub deviation: BusDuration,
    /// How long the alarm must be on to be a fault.
    pub input_filter: BusDuration,
    pub on_fault: TemperatureOnFault,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TemperatureCommand {
    /// In °C, and run. Not a finite number: rejected.
    SetTemperature(f32),
    /// Stop. The set point stays.
    Off,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemperatureState {
    /// Told to stop. It may still be hot.
    Off,
    Settling,
    AtTemperature,
    Fault,
}

impl TemperatureState {
    /// Why this state refuses `command`, or `None` if it accepts it.
    pub fn refusal(self, command: TemperatureCommand) -> Option<&'static str> {
        use TemperatureCommand as C;
        match (self, command) {
            (_, C::SetTemperature(v)) if !v.is_finite() => Some("not a number"),
            (Self::Fault, C::Reset) => None,
            (Self::Fault, _) => Some("in fault: reset it first"),
            (_, C::Reset) => Some("not in fault"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemperatureFault {
    SettleTimeout,
    /// Out of tolerance for too long while `AtTemperature`.
    Deviation,
    /// The alarm input is on: stop, whatever `on_fault` says. The one fault
    /// that also comes while `Off`, and that takes the place of one in which
    /// the controller runs on.
    Alarm,
    /// There was no valid temperature while running, or the bus was lost.
    IoInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemperatureInputs {
    pub temperature: f32,
    /// `None` when there is no such input, or it is not valid.
    pub alarm: Option<bool>,
    /// The power it gives, in %. Shown only: `None` is no fault.
    pub power: Option<f32>,
    /// False when the temperature or the alarm cannot be believed: the
    /// instrument does not answer or flags its sensor, or the bus is lost.
    pub valid: bool,
    /// The bus is lost: stop, whatever `on_fault` says.
    pub bus_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemperatureStep {
    /// The set point to write; `None` until one is given.
    pub setpoint: Option<f32>,
    pub run: bool,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemperatureStatus {
    pub state: TemperatureState,
    pub fault: Option<TemperatureFault>,
    /// The last set point asked for, kept while `Off` and in fault; `None`
    /// before the first.
    pub setpoint: Option<f32>,
    /// It is told to run.
    pub run: bool,
    /// The last valid reading; `None` when it is invalid.
    pub temperature: Option<f32>,
    /// In %; `None` when there is no such input or it is invalid.
    pub power: Option<f32>,
    pub alarm: Option<bool>,
    /// Time spent so far in `Settling`. After a settle timeout, the time it
    /// had run when it fired.
    pub elapsed: Option<BusDuration>,
    /// The settle timeout, while settling.
    pub timeout: Option<BusDuration>,
    /// From the last set point to the start of the stretch within tolerance
    /// that completed settling.
    pub last_settle: Option<BusDuration>,
}

#[derive(Debug, Clone)]
pub struct TemperatureController {
    config: TemperatureConfig,
    state: TemperatureState,
    fault: Option<TemperatureFault>,
    setpoint: Option<f32>,
    /// The set point being written.
    output: Option<f32>,
    run: bool,
    temperature: Option<f32>,
    power: Option<f32>,
    alarm: Option<bool>,
    /// When the current set point was given.
    started: BusTime,
    /// Since when the temperature has been within tolerance (`Settling`) or
    /// out of it (`AtTemperature`).
    since: Option<BusTime>,
    alarm_since: Option<BusTime>,
    timed_out_after: Option<BusDuration>,
    last_settle: Option<BusDuration>,
}

/// Track `on` and say whether it has held for `time`.
fn held(since: &mut Option<BusTime>, on: bool, now: BusTime, time: BusDuration) -> bool {
    if !on {
        *since = None;
        return false;
    }
    now.since(*since.get_or_insert(now)) >= time
}

impl TemperatureController {
    pub fn new(config: TemperatureConfig) -> Self {
        TemperatureController {
            config,
            state: TemperatureState::Off,
            fault: None,
            setpoint: None,
            output: None,
            run: false,
            temperature: None,
            power: None,
            alarm: None,
            started: BusTime::default(),
            since: None,
            alarm_since: None,
            timed_out_after: None,
            last_settle: None,
        }
    }

    /// Ask for stop now, as "All off" does; the state follows at the next
    /// step through [`TemperatureCommand::Off`].
    pub fn clear_output(&mut self) {
        self.run = false;
    }

    fn off(&mut self) {
        self.state = TemperatureState::Off;
        self.fault = None;
        self.run = false;
        self.since = None;
        self.alarm_since = None;
        self.timed_out_after = None;
    }

    fn fail(&mut self, cause: TemperatureFault) {
        self.state = TemperatureState::Fault;
        self.fault = Some(cause);
        self.since = None;
        self.alarm_since = None;
    }

    pub fn step(
        &mut self,
        now: BusTime,
        inputs: TemperatureInputs,
        command: Option<TemperatureCommand>,
    ) -> TemperatureStep {
        use TemperatureCommand as C;
        use TemperatureFault as F;
        use TemperatureState as S;
        let before = (self.run, self.output);
        let was_fault = self.state == S::Fault;
        let mut rejected = false;
        match command {
            Some(command) if self.state.refusal(command).is_some() => rejected = true,
            Some(C::Reset | C::Off) => self.off(),
            Some(C::SetTemperature(v)) => {
                let v = v.clamp(self.config.min, self.config.max);
                self.state = S::Settling;
                self.setpoint = Some(v);
                self.output = Some(v);
                self.run = true;
                self.started = now;
                self.since = None;
                self.timed_out_after = None;
            }
            None => {}
        }

        let readable = inputs.valid && inputs.temperature.is_finite();
        self.temperature = readable.then_some(inputs.temperature);
        self.power = inputs.power.filter(|p| p.is_finite());
        self.alarm = inputs.alarm;
        let running = matches!(self.state, S::Settling | S::AtTemperature);
        // In a fault that holds, it is still what stops the controller.
        let watched = self.state != S::Fault || self.run;
        let alarm = watched && inputs.alarm == Some(true) && !inputs.bus_lost;
        let alarm = held(&mut self.alarm_since, alarm, now, self.config.input_filter);
        if inputs.bus_lost {
            if running {
                self.fail(F::IoInvalid);
            }
        } else if alarm {
            self.fail(F::Alarm);
        } else if !readable {
            if running {
                self.fail(F::IoInvalid);
            }
        } else {
            self.follow(now, inputs.temperature);
        }
        if self.state == S::Fault && !was_fault {
            // A set point given in the cycle of the fault is not sent, also
            // with `Hold` (D174).
            let hold = self.config.on_fault == TemperatureOnFault::Hold;
            (self.run, self.output) = (before.0 && hold, before.1);
        }
        if inputs.bus_lost || self.fault == Some(F::Alarm) {
            self.run = false;
        }
        TemperatureStep {
            setpoint: self.output,
            run: self.run,
            command_rejected: rejected,
        }
    }

    /// The state's own rules, with a valid temperature.
    fn follow(&mut self, now: BusTime, temperature: f32) {
        let within = (temperature - self.setpoint.unwrap_or(0.0)).abs() <= self.config.tolerance;
        match self.state {
            TemperatureState::Settling => {
                let elapsed = now.since(self.started);
                if held(&mut self.since, within, now, self.config.settle) {
                    self.state = TemperatureState::AtTemperature;
                    self.last_settle = self.since.map(|t| t.since(self.started));
                    self.since = None;
                } else if elapsed >= self.config.settle_timeout {
                    self.timed_out_after = Some(elapsed);
                    self.fail(TemperatureFault::SettleTimeout);
                }
            }
            TemperatureState::AtTemperature => {
                if held(&mut self.since, !within, now, self.config.deviation) {
                    self.fail(TemperatureFault::Deviation);
                }
            }
            TemperatureState::Off | TemperatureState::Fault => {}
        }
    }

    pub fn status(&self, now: BusTime) -> TemperatureStatus {
        let (elapsed, timeout) = match (self.state, self.fault) {
            (TemperatureState::Settling, _) => (
                Some(now.since(self.started)),
                Some(self.config.settle_timeout),
            ),
            (TemperatureState::Fault, Some(TemperatureFault::SettleTimeout)) => {
                (self.timed_out_after, Some(self.config.settle_timeout))
            }
            _ => (None, None),
        };
        TemperatureStatus {
            state: self.state,
            fault: self.fault,
            setpoint: self.setpoint,
            run: self.run,
            temperature: self.temperature,
            power: self.power,
            alarm: self.alarm,
            elapsed,
            timeout,
            last_settle: self.last_settle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TemperatureCommand as C;
    use TemperatureFault as F;
    use TemperatureState as S;

    const CONFIG: TemperatureConfig = TemperatureConfig {
        min: 10.0,
        max: 200.0,
        tolerance: 2.0,
        settle: BusDuration::from_millis(200),
        settle_timeout: BusDuration::from_millis(5000),
        deviation: BusDuration::from_millis(500),
        input_filter: BusDuration::from_millis(50),
        on_fault: TemperatureOnFault::Off,
    };
    const HOLD: TemperatureConfig = TemperatureConfig {
        on_fault: TemperatureOnFault::Hold,
        ..CONFIG
    };

    fn ms(n: u64) -> BusTime {
        BusTime(BusDuration::from_millis(n).as_nanos())
    }

    fn at(temperature: f32) -> TemperatureInputs {
        TemperatureInputs {
            temperature,
            alarm: Some(false),
            power: Some(12.0),
            valid: true,
            bus_lost: false,
        }
    }

    fn alarm(temperature: f32) -> TemperatureInputs {
        TemperatureInputs {
            alarm: Some(true),
            ..at(temperature)
        }
    }

    fn invalid() -> TemperatureInputs {
        TemperatureInputs {
            valid: false,
            ..at(80.0)
        }
    }

    /// Step every 10 ms from `from` to `until` inclusive, the first step
    /// with `command`.
    fn run(
        c: &mut TemperatureController,
        from: u64,
        until: u64,
        inputs: impl Fn(u64) -> TemperatureInputs,
        mut command: Option<TemperatureCommand>,
    ) -> TemperatureStep {
        let mut last = None;
        for t in (from..=until).step_by(10) {
            last = Some(c.step(ms(t), inputs(t), command.take()));
        }
        last.unwrap()
    }

    /// At 80 °C at 300 ms.
    fn settled(config: TemperatureConfig) -> TemperatureController {
        let mut c = TemperatureController::new(config);
        run(&mut c, 0, 300, |_| at(80.0), Some(C::SetTemperature(80.0)));
        assert_eq!(c.status(ms(300)).state, S::AtTemperature);
        c
    }

    #[test]
    fn starts_off_with_no_set_point() {
        let mut c = TemperatureController::new(CONFIG);
        let r = c.step(ms(0), at(22.0), None);
        assert_eq!((r.run, r.setpoint), (false, None));
        let s = c.status(ms(0));
        assert_eq!((s.state, s.setpoint), (S::Off, None));
        assert_eq!((s.temperature, s.power), (Some(22.0), Some(12.0)));
    }

    #[test]
    fn settles_and_reports_the_settling_time() {
        let mut c = TemperatureController::new(CONFIG);
        // In the band from 1000 ms on, but for a dip at 1100.
        let warming = |t: u64| at(if t < 1000 || t == 1100 { 60.0 } else { 79.0 });
        let r = run(&mut c, 0, 1300, warming, Some(C::SetTemperature(80.0)));
        assert_eq!((r.run, r.setpoint), (true, Some(80.0)));
        let s = c.status(ms(1300));
        assert_eq!(s.state, S::Settling);
        assert_eq!(s.elapsed, Some(BusDuration::from_millis(1300)));
        assert_eq!(s.timeout, Some(CONFIG.settle_timeout));
        run(&mut c, 1310, 1310, warming, None);
        let s = c.status(ms(1310));
        assert_eq!(s.state, S::AtTemperature);
        assert_eq!(s.last_settle, Some(BusDuration::from_millis(1110)));
        assert_eq!(s.elapsed, None);
    }

    #[test]
    fn a_set_point_is_clamped_and_settles_again() {
        let mut c = settled(CONFIG);
        let r = c.step(ms(310), at(80.0), Some(C::SetTemperature(500.0)));
        assert_eq!(r.setpoint, Some(200.0));
        assert_eq!(c.status(ms(310)).state, S::Settling);
        // Zero is a temperature, below this one's range; it is not off.
        let r = c.step(ms(320), at(80.0), Some(C::SetTemperature(0.0)));
        assert_eq!((r.setpoint, r.run), (Some(10.0), true));
        // The same one again settles again too.
        let mut c = settled(CONFIG);
        c.step(ms(310), at(80.0), Some(C::SetTemperature(80.0)));
        assert_eq!(c.status(ms(310)).state, S::Settling);
    }

    #[test]
    fn off_stops_and_leaves_the_set_point() {
        let mut c = settled(CONFIG);
        let r = c.step(ms(310), at(80.0), Some(C::Off));
        assert_eq!((r.run, r.setpoint), (false, Some(80.0)));
        let s = c.status(ms(310));
        assert_eq!((s.state, s.setpoint), (S::Off, Some(80.0)));
        // Off already: taken, and nothing changes.
        let r = c.step(ms(320), at(80.0), Some(C::Off));
        assert!(!r.command_rejected && !r.run);
        // Nothing but the alarm is watched while off.
        run(&mut c, 330, 2000, |_| invalid(), None);
        assert_eq!(c.status(ms(2000)).state, S::Off);
        assert_eq!(c.status(ms(2000)).temperature, None);
    }

    #[test]
    fn settling_can_time_out() {
        let mut c = TemperatureController::new(CONFIG);
        let r = run(&mut c, 0, 4990, |_| at(60.0), Some(C::SetTemperature(80.0)));
        assert!(r.run);
        let r = c.step(ms(5000), at(60.0), None);
        assert!(!r.run);
        let s = c.status(ms(9000));
        assert_eq!((s.state, s.fault), (S::Fault, Some(F::SettleTimeout)));
        assert_eq!(s.elapsed, Some(BusDuration::from_millis(5000)));
        assert_eq!(s.setpoint, Some(80.0));
    }

    #[test]
    fn a_deviation_is_ridden_out_until_its_time() {
        let mut c = settled(CONFIG);
        run(&mut c, 310, 790, |_| at(83.0), None);
        assert_eq!(c.status(ms(790)).state, S::AtTemperature);
        c.step(ms(800), at(80.0), None);
        let r = run(&mut c, 810, 1300, |_| at(77.0), None);
        assert!(r.run);
        let r = c.step(ms(1310), at(77.0), None);
        assert!(!r.run);
        assert_eq!(c.status(ms(1310)).fault, Some(F::Deviation));
    }

    #[test]
    fn no_valid_temperature_is_a_fault_while_running() {
        for state in [S::Settling, S::AtTemperature] {
            let mut c = settled(CONFIG);
            let command = (state == S::Settling).then_some(C::SetTemperature(90.0));
            c.step(ms(310), at(80.0), command);
            assert_eq!(c.status(ms(310)).state, state);
            let r = c.step(ms(320), invalid(), None);
            assert!(!r.run);
            assert_eq!(c.status(ms(320)).fault, Some(F::IoInvalid));
        }
        let mut c = settled(CONFIG);
        c.step(ms(310), at(f32::NAN), None);
        assert_eq!(c.status(ms(310)).fault, Some(F::IoInvalid));
        // The power is only shown.
        let mut c = settled(CONFIG);
        let no_power = TemperatureInputs {
            power: None,
            ..at(80.0)
        };
        c.step(ms(310), no_power, None);
        assert_eq!(c.status(ms(310)).state, S::AtTemperature);
    }

    #[test]
    fn an_alarm_is_a_fault_in_every_state() {
        // A glitch is not one.
        let mut c = settled(CONFIG);
        run(&mut c, 310, 350, |_| alarm(80.0), None);
        c.step(ms(360), at(80.0), None);
        run(&mut c, 370, 410, |_| alarm(80.0), None);
        assert_eq!(c.status(ms(410)).state, S::AtTemperature);
        let r = c.step(ms(420), alarm(80.0), None);
        assert!(!r.run);
        assert_eq!(c.status(ms(420)).fault, Some(F::Alarm));

        let mut c = TemperatureController::new(CONFIG);
        run(&mut c, 0, 50, |_| alarm(22.0), None);
        assert_eq!(c.status(ms(50)).fault, Some(F::Alarm));
        // Reset starts the filter again, and it faults again while it is on.
        c.step(ms(60), alarm(22.0), Some(C::Reset));
        assert_eq!(c.status(ms(60)).state, S::Off);
        run(&mut c, 70, 110, |_| alarm(22.0), None);
        assert_eq!(c.status(ms(110)).state, S::Fault);
        c.step(ms(120), at(22.0), Some(C::Reset));
        run(&mut c, 130, 400, |_| at(22.0), None);
        assert_eq!(c.status(ms(400)).state, S::Off);
    }

    #[test]
    fn an_alarm_stops_it_even_when_holding() {
        let mut c = settled(HOLD);
        let r = run(&mut c, 310, 350, |_| alarm(80.0), None);
        assert!(r.run);
        let r = c.step(ms(360), alarm(80.0), None);
        assert_eq!((r.run, r.setpoint), (false, Some(80.0)));
        assert_eq!(c.status(ms(360)).fault, Some(F::Alarm));

        // It comes on in a fault that holds, also after a flicker.
        let mut c = settled(HOLD);
        run(&mut c, 310, 810, |_| at(70.0), None);
        assert_eq!(c.status(ms(810)).fault, Some(F::Deviation));
        run(&mut c, 820, 860, |_| alarm(70.0), None);
        let r = c.step(ms(870), at(70.0), None);
        assert!(r.run);
        run(&mut c, 880, 920, |_| alarm(70.0), None);
        let r = c.step(ms(930), alarm(70.0), None);
        assert!(!r.run);
        assert_eq!(c.status(ms(930)).fault, Some(F::Alarm));
        // Its going off starts nothing.
        assert!(!run(&mut c, 940, 2000, |_| at(70.0), None).run);

        // One that is stopped already keeps the fault it had.
        let mut c = settled(CONFIG);
        run(&mut c, 310, 810, |_| at(70.0), None);
        run(&mut c, 820, 2000, |_| alarm(70.0), None);
        assert_eq!(c.status(ms(2000)).fault, Some(F::Deviation));
    }

    #[test]
    fn hold_runs_on_in_a_fault_but_not_without_the_bus() {
        let mut c = settled(HOLD);
        let r = c.step(ms(310), invalid(), None);
        assert_eq!((r.run, r.setpoint), (true, Some(80.0)));
        assert_eq!(c.status(ms(310)).state, S::Fault);
        // "All off" stops it, and it stays stopped.
        c.clear_output();
        assert!(!c.step(ms(320), at(80.0), Some(C::Off)).run);
        assert_eq!(c.status(ms(320)).state, S::Fault);

        // A set point in the cycle of the fault is not sent.
        let mut c = settled(HOLD);
        let r = c.step(ms(310), invalid(), Some(C::SetTemperature(150.0)));
        assert_eq!((r.run, r.setpoint), (true, Some(80.0)));
        // From off, it does not start it.
        let mut c = TemperatureController::new(HOLD);
        let r = c.step(ms(0), invalid(), Some(C::SetTemperature(150.0)));
        assert_eq!((r.run, r.setpoint), (false, None));

        // Reset always leaves it off.
        let mut c = settled(HOLD);
        c.step(ms(310), invalid(), None);
        let r = c.step(ms(320), at(80.0), Some(C::Reset));
        assert!(!r.run);
        assert_eq!(c.status(ms(320)).state, S::Off);
    }

    #[test]
    fn a_lost_bus_stops_it_whatever_on_fault_says() {
        let lost = TemperatureInputs {
            bus_lost: true,
            ..invalid()
        };
        for config in [CONFIG, HOLD] {
            let mut c = settled(config);
            let r = c.step(ms(310), lost, None);
            assert!(!r.run);
            assert_eq!(c.status(ms(310)).fault, Some(F::IoInvalid));
            // Holding in fault already: it stops too.
            let mut c = settled(config);
            c.step(ms(310), invalid(), None);
            assert!(!c.step(ms(320), lost, None).run);
            assert!(!c.step(ms(330), at(80.0), None).run);
            // Off, it is not a fault.
            let mut c = TemperatureController::new(config);
            c.step(ms(0), lost, None);
            assert_eq!(c.status(ms(0)).state, S::Off);
        }
    }

    #[test]
    fn refusals() {
        let mut c = settled(CONFIG);
        assert!(c.step(ms(310), at(80.0), Some(C::Reset)).command_rejected);
        for v in [f32::NAN, f32::INFINITY] {
            let r = c.step(ms(320), at(80.0), Some(C::SetTemperature(v)));
            assert!(r.command_rejected);
            assert_eq!((r.run, r.setpoint), (true, Some(80.0)));
        }
        c.step(ms(330), invalid(), None);
        for command in [C::Off, C::SetTemperature(50.0)] {
            assert!(c.step(ms(340), at(80.0), Some(command)).command_rejected);
        }
        let r = c.step(ms(350), at(80.0), Some(C::Reset));
        assert!(!r.command_rejected && !r.run);
        assert_eq!(r.setpoint, Some(80.0));
    }
}
