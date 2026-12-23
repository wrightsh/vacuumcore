//! An RF generator with an analog interface, after the Advanced Energy RFG
//! "RFG type" 25-pin interface: an RF on output, an analog setpoint, and
//! analog forward and reflected power, plus optional status inputs.
//!
//! `SetPower` only stores a setpoint while RF is off; `RfOn` ramps to it.
//! A setpoint of 0 W is a real one: RF on at 0 W is `On` at zero output.
//! `Ramping` ends in `On` once forward power is within tolerance (and RF
//! status, if wired, is asserted), or in a `RampTimeout` fault. Every fault
//! switches RF off and zeroes the setpoint: there is no "hold" for this
//! device. This is equipment protection; the generator's own interlock and
//! the machine's safety circuit are the safety functions.

use crate::{BusDuration, BusTime};

/// What the generator regulates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RfMode {
    /// Forward power, the generator's default.
    #[default]
    Forward,
    /// Load (delivered) power: forward less reflected, as the generator
    /// measures it.
    Load,
}

/// How the regulation mode is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regulation {
    /// Wired at the generator; VacuumCore only labels the reading.
    Fixed(RfMode),
    /// A digital output selects it, and the operator may switch it while
    /// RF is off. It starts, and returns after a fault or Reset, at
    /// forward.
    Selectable,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RfConfig {
    /// A setpoint is 0 W or clamped to `min_power..=max_power`, in watts.
    pub min_power: f32,
    pub max_power: f32,
    /// How far forward power may be from the setpoint, in % of the setpoint.
    pub tolerance_pct: f32,
    /// The tolerance is never tighter than this, in watts.
    pub min_tolerance: f32,
    /// How long `Ramping` may last.
    pub ramp_timeout: BusDuration,
    /// How long forward power may be out of tolerance while `On`.
    pub deviation: BusDuration,
    /// Reflected power above this, in watts, for `reflected_time` is a fault.
    pub reflected_limit: f32,
    pub reflected_time: BusDuration,
    /// How long a status input must disagree before it is a fault (RF
    /// status lost, overtemperature, ac not on). Rides out contact bounce.
    pub input_filter: BusDuration,
    pub regulation: Regulation,
}

impl RfConfig {
    /// The tolerance band, in watts, for `setpoint`.
    pub fn tolerance(&self, setpoint: f32) -> f32 {
        (setpoint * self.tolerance_pct / 100.0).max(self.min_tolerance)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RfCommand {
    /// Watts. Stored while RF is off; ramps again while it is on. Not a
    /// finite number: rejected.
    SetPower(f32),
    RfOn,
    RfOff,
    /// Only with a selectable regulation, and only while RF is off.
    SetMode(RfMode),
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RfState {
    Off,
    Ramping,
    On,
    Fault,
}

impl RfState {
    /// Why this state refuses `command`, with regulation `selectable`, or
    /// `None` if it accepts it.
    pub fn refusal(self, command: RfCommand, selectable: bool) -> Option<&'static str> {
        match (self, command) {
            (_, RfCommand::SetPower(v)) if !v.is_finite() => Some("not a number"),
            (_, RfCommand::SetMode(_)) if !selectable => Some("the regulation mode is fixed"),
            (Self::Fault, RfCommand::Reset) => None,
            (Self::Fault, _) => Some("in fault: reset it first"),
            (_, RfCommand::Reset) => Some("not in fault"),
            (Self::Ramping | Self::On, RfCommand::SetMode(_)) => Some("switch RF off first"),
            // The mode it is already in, with RF off: accepted, and nothing
            // changes (D103). A tree cannot read the mode to avoid asking.
            _ => None,
        }
    }

    fn rf(self) -> bool {
        matches!(self, Self::Ramping | Self::On)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RfFault {
    RampTimeout,
    /// Forward power out of tolerance for too long while `On`.
    PowerDeviation,
    ReflectedHigh,
    Overtemp,
    /// AC on released while RF was commanded on.
    NotReady,
    /// RF status released while `On`.
    RfLost,
    /// The inputs were invalid while RF was on, or the bus was lost.
    IoInvalid,
}

/// Digital inputs are already corrected for `active_low`: `true` is
/// asserted. `None` for an input that is not wired.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RfInputs {
    pub forward: f32,
    pub reflected: f32,
    pub rf_status: Option<bool>,
    pub ac_on: Option<bool>,
    pub overtemp: Option<bool>,
    pub at_limit: Option<bool>,
    pub valid: bool,
    pub bus_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RfStep {
    pub rf_on: bool,
    /// The regulation mode output: on selects load.
    pub load_mode: bool,
    /// The setpoint to write, in watts; zero while RF is off.
    pub setpoint: f32,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RfStatus {
    pub state: RfState,
    pub fault: Option<RfFault>,
    pub rf_on: bool,
    /// The setpoint stored; zero after a fault or Reset.
    pub setpoint: f32,
    /// What the generator regulates, and so what `forward` reads: forward
    /// power, or load power in load mode.
    pub mode: RfMode,
    /// The operator may switch `mode`.
    pub selectable: bool,
    /// The inputs as last read; `None` when invalid or not wired.
    pub forward: Option<f32>,
    pub reflected: Option<f32>,
    pub rf_status: Option<bool>,
    pub ac_on: Option<bool>,
    pub overtemp: Option<bool>,
    pub at_limit: Option<bool>,
    /// Time so far in `Ramping`. After a ramp timeout, the time it had run.
    pub elapsed: Option<BusDuration>,
    pub timeout: Option<BusDuration>,
    /// How long the last completed ramp took.
    pub last_ramp: Option<BusDuration>,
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
pub struct RfGenerator {
    config: RfConfig,
    state: RfState,
    fault: Option<RfFault>,
    setpoint: f32,
    rf_on: bool,
    mode: RfMode,
    inputs: Option<RfInputs>,
    started: BusTime,
    out_of_band: Since,
    reflected_high: Since,
    status_lost: Since,
    hot: Since,
    no_ac: Since,
    timed_out_after: Option<BusDuration>,
    last_ramp: Option<BusDuration>,
}

impl RfGenerator {
    pub fn new(config: RfConfig) -> Self {
        RfGenerator {
            config,
            state: RfState::Off,
            fault: None,
            setpoint: 0.0,
            rf_on: false,
            mode: Self::start_mode(config),
            inputs: None,
            started: BusTime::default(),
            out_of_band: Since::default(),
            reflected_high: Since::default(),
            status_lost: Since::default(),
            hot: Since::default(),
            no_ac: Since::default(),
            timed_out_after: None,
            last_ramp: None,
        }
    }

    fn start_mode(config: RfConfig) -> RfMode {
        match config.regulation {
            Regulation::Fixed(mode) => mode,
            Regulation::Selectable => RfMode::Forward,
        }
    }

    fn selectable(&self) -> bool {
        self.config.regulation == Regulation::Selectable
    }

    /// RF status is expected only above 0 W: a generator at 0 W does not
    /// report RF power present.
    fn expects_status(&self) -> bool {
        self.setpoint > 0.0
    }

    /// Switch RF off now, as "All off" does, and a selectable regulation
    /// back to its start (D175); the state follows at the next step through
    /// [`RfCommand::RfOff`].
    pub fn clear_output(&mut self) {
        self.rf_on = false;
        self.mode = Self::start_mode(self.config);
    }

    /// Start the times that a new setpoint starts again. That of
    /// `reflected_high` is not one of them: it runs on for as long as RF is
    /// on and the power is above its limit (D175).
    fn clear_filters(&mut self) {
        self.out_of_band = Since::default();
        self.status_lost = Since::default();
        self.no_ac = Since::default();
    }

    fn ramp(&mut self, now: BusTime) {
        self.state = RfState::Ramping;
        self.rf_on = true;
        self.started = now;
        self.timed_out_after = None;
        self.clear_filters();
    }

    fn off(&mut self) {
        self.state = RfState::Off;
        self.rf_on = false;
        self.reflected_high = Since::default();
        self.clear_filters();
    }

    /// Every fault: RF off, setpoint zero, regulation back to its start.
    fn fail(&mut self, cause: RfFault) {
        self.state = RfState::Fault;
        self.fault = Some(cause);
        self.rf_on = false;
        self.setpoint = 0.0;
        self.mode = Self::start_mode(self.config);
        self.reflected_high = Since::default();
        self.clear_filters();
    }

    fn within(&self, forward: f32) -> bool {
        (forward - self.setpoint).abs() <= self.config.tolerance(self.setpoint)
    }

    pub fn step(&mut self, now: BusTime, inputs: RfInputs, command: Option<RfCommand>) -> RfStep {
        let mut rejected = false;
        if let Some(command) = command {
            if self.state.refusal(command, self.selectable()).is_some() {
                rejected = true;
            } else {
                match command {
                    RfCommand::SetPower(v) => {
                        self.setpoint = if v <= 0.0 {
                            0.0
                        } else {
                            v.clamp(self.config.min_power, self.config.max_power)
                        };
                        if self.state.rf() {
                            self.ramp(now);
                        }
                    }
                    RfCommand::RfOn => {
                        if !self.state.rf() {
                            self.ramp(now);
                        }
                    }
                    RfCommand::RfOff => self.off(),
                    RfCommand::SetMode(mode) => self.mode = mode,
                    RfCommand::Reset => {
                        self.fault = None;
                        self.setpoint = 0.0;
                        self.mode = Self::start_mode(self.config);
                        self.hot = Since::default();
                        self.off();
                    }
                }
            }
        }

        let readable = inputs.valid
            && !inputs.bus_lost
            && inputs.forward.is_finite()
            && inputs.reflected.is_finite();
        self.inputs = readable.then_some(inputs);
        if inputs.bus_lost {
            // Every output goes to its safe value and stays there (D24).
            self.mode = Self::start_mode(self.config);
        }
        if !readable {
            if self.state.rf() {
                self.fail(RfFault::IoInvalid);
            }
        } else {
            self.follow(now, inputs);
        }
        // Belt and braces: nothing but `Ramping` and `On` has RF on.
        if !self.state.rf() {
            self.rf_on = false;
        }
        RfStep {
            rf_on: self.rf_on,
            load_mode: self.selectable() && self.mode == RfMode::Load,
            setpoint: if self.rf_on { self.setpoint } else { 0.0 },
            command_rejected: rejected,
        }
    }

    /// One step with valid inputs.
    fn follow(&mut self, now: BusTime, inputs: RfInputs) {
        let c = self.config;
        // Overtemperature faults in any state, so it is seen before RF is
        // asked for.
        if self
            .hot
            .held(inputs.overtemp == Some(true), now, c.input_filter)
            && self.state != RfState::Fault
        {
            self.fail(RfFault::Overtemp);
            return;
        }
        if !self.state.rf() {
            return;
        }
        if self
            .no_ac
            .held(inputs.ac_on == Some(false), now, c.input_filter)
        {
            self.fail(RfFault::NotReady);
            return;
        }
        if self
            .reflected_high
            .held(inputs.reflected > c.reflected_limit, now, c.reflected_time)
        {
            self.fail(RfFault::ReflectedHigh);
            return;
        }
        let within = self.within(inputs.forward);
        match self.state {
            RfState::Ramping => {
                let elapsed = now.since(self.started);
                let status_ok = inputs.rf_status != Some(false) || !self.expects_status();
                if within && status_ok {
                    self.state = RfState::On;
                    self.last_ramp = Some(elapsed);
                    self.clear_filters();
                } else if elapsed >= c.ramp_timeout {
                    self.timed_out_after = Some(elapsed);
                    self.fail(RfFault::RampTimeout);
                }
            }
            RfState::On => {
                let lost = inputs.rf_status == Some(false) && self.expects_status();
                if self.status_lost.held(lost, now, c.input_filter) {
                    self.fail(RfFault::RfLost);
                } else if self.out_of_band.held(!within, now, c.deviation) {
                    self.fail(RfFault::PowerDeviation);
                }
            }
            RfState::Off | RfState::Fault => {}
        }
    }

    pub fn status(&self, now: BusTime) -> RfStatus {
        let (elapsed, timeout) = match (self.state, self.fault) {
            (RfState::Ramping, _) => (
                Some(now.since(self.started)),
                Some(self.config.ramp_timeout),
            ),
            (RfState::Fault, Some(RfFault::RampTimeout)) => {
                (self.timed_out_after, Some(self.config.ramp_timeout))
            }
            _ => (None, None),
        };
        let i = self.inputs;
        RfStatus {
            state: self.state,
            fault: self.fault,
            rf_on: self.rf_on,
            setpoint: self.setpoint,
            mode: self.mode,
            selectable: self.selectable(),
            forward: i.map(|i| i.forward),
            reflected: i.map(|i| i.reflected),
            rf_status: i.and_then(|i| i.rf_status),
            ac_on: i.and_then(|i| i.ac_on),
            overtemp: i.and_then(|i| i.overtemp),
            at_limit: i.and_then(|i| i.at_limit),
            elapsed,
            timeout,
            last_ramp: self.last_ramp,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: RfConfig = RfConfig {
        min_power: 6.25,
        max_power: 1250.0,
        tolerance_pct: 2.0,
        min_tolerance: 5.0,
        ramp_timeout: BusDuration::from_millis(1000),
        deviation: BusDuration::from_millis(500),
        reflected_limit: 100.0,
        reflected_time: BusDuration::from_millis(200),
        input_filter: BusDuration::from_millis(50),
        regulation: Regulation::Fixed(RfMode::Forward),
    };

    fn ms(n: u64) -> BusTime {
        BusTime(BusDuration::from_millis(n).as_nanos())
    }

    /// Valid inputs with every status input wired and healthy.
    fn healthy(forward: f32, rf_status: bool) -> RfInputs {
        RfInputs {
            forward,
            reflected: 0.0,
            rf_status: Some(rf_status),
            ac_on: Some(true),
            overtemp: Some(false),
            at_limit: Some(false),
            valid: true,
            bus_lost: false,
        }
    }

    fn run(
        rf: &mut RfGenerator,
        from: u64,
        until: u64,
        input: impl Fn(u64) -> RfInputs,
        mut command: Option<RfCommand>,
    ) -> RfStep {
        let mut last = None;
        let mut t = from;
        while t <= until {
            last = Some(rf.step(ms(t), input(t), command.take()));
            t += 10;
        }
        last.unwrap()
    }

    /// RF on at 500 W from 0 ms; forward and RF status arrive at 200 ms.
    fn ramp_up(t: u64) -> RfInputs {
        if t < 200 {
            healthy(0.0, false)
        } else {
            healthy(500.0, true)
        }
    }

    fn on_at_500() -> RfGenerator {
        let mut rf = RfGenerator::new(CONFIG);
        rf.step(ms(0), healthy(0.0, false), Some(RfCommand::SetPower(500.0)));
        run(&mut rf, 0, 200, ramp_up, Some(RfCommand::RfOn));
        assert_eq!(rf.status(ms(200)).state, RfState::On);
        rf
    }

    fn assert_fault(rf: &RfGenerator, r: RfStep, cause: RfFault) {
        let s = rf.status(ms(0));
        assert_eq!((s.state, s.fault), (RfState::Fault, Some(cause)));
        assert!(!r.rf_on && !s.rf_on, "RF is off in {cause:?}");
        assert_eq!(
            (r.setpoint, s.setpoint),
            (0.0, 0.0),
            "setpoint zero in {cause:?}"
        );
    }

    #[test]
    fn the_tolerance_is_a_share_of_the_setpoint_with_a_floor() {
        assert_eq!(CONFIG.tolerance(1000.0), 20.0);
        assert_eq!(CONFIG.tolerance(100.0), 5.0, "the floor");
        assert_eq!(CONFIG.tolerance(6.25), 5.0);
    }

    #[test]
    fn set_power_while_off_only_stores_it() {
        let mut rf = RfGenerator::new(CONFIG);
        let r = rf.step(
            ms(10),
            healthy(0.0, false),
            Some(RfCommand::SetPower(500.0)),
        );
        assert!(!r.command_rejected);
        assert_eq!((r.rf_on, r.setpoint), (false, 0.0), "stored, not written");
        assert_eq!(rf.status(ms(10)).setpoint, 500.0);
        // Clamped to the generator's range, with 0 W allowed.
        rf.step(ms(20), healthy(0.0, false), Some(RfCommand::SetPower(1.0)));
        assert_eq!(rf.status(ms(20)).setpoint, 6.25);
        rf.step(ms(25), healthy(0.0, false), Some(RfCommand::SetPower(0.0)));
        assert_eq!(rf.status(ms(25)).setpoint, 0.0);
        rf.step(ms(26), healthy(0.0, false), Some(RfCommand::SetPower(-3.0)));
        assert_eq!(rf.status(ms(26)).setpoint, 0.0);
        rf.step(
            ms(30),
            healthy(0.0, false),
            Some(RfCommand::SetPower(5000.0)),
        );
        assert_eq!(rf.status(ms(30)).setpoint, 1250.0);
        let r = rf.step(
            ms(40),
            healthy(0.0, false),
            Some(RfCommand::SetPower(f32::NAN)),
        );
        assert!(r.command_rejected);
        assert_eq!(rf.status(ms(40)).setpoint, 1250.0);
    }

    #[test]
    fn rf_on_ramps_and_reports_the_ramp_time() {
        let mut rf = RfGenerator::new(CONFIG);
        rf.step(ms(0), healthy(0.0, false), Some(RfCommand::SetPower(500.0)));
        let r = run(&mut rf, 0, 190, ramp_up, Some(RfCommand::RfOn));
        assert_eq!((r.rf_on, r.setpoint), (true, 500.0));
        let s = rf.status(ms(190));
        assert_eq!(s.state, RfState::Ramping);
        assert_eq!(s.elapsed, Some(BusDuration::from_millis(190)));
        assert_eq!(s.timeout, Some(CONFIG.ramp_timeout));
        run(&mut rf, 200, 200, ramp_up, None);
        let s = rf.status(ms(200));
        assert_eq!(s.state, RfState::On);
        assert_eq!(s.last_ramp, Some(BusDuration::from_millis(200)));
        assert_eq!(s.forward, Some(500.0));
    }

    #[test]
    fn forward_in_tolerance_is_not_enough_without_rf_status() {
        let mut rf = RfGenerator::new(CONFIG);
        rf.step(ms(0), healthy(0.0, false), Some(RfCommand::SetPower(500.0)));
        run(
            &mut rf,
            0,
            500,
            |_| healthy(500.0, false),
            Some(RfCommand::RfOn),
        );
        assert_eq!(rf.status(ms(500)).state, RfState::Ramping);
        // With RF status not wired, forward power alone completes the ramp.
        let mut rf = RfGenerator::new(CONFIG);
        rf.step(ms(0), healthy(0.0, false), Some(RfCommand::SetPower(500.0)));
        let unwired = |_| RfInputs {
            rf_status: None,
            ac_on: None,
            overtemp: None,
            at_limit: None,
            ..healthy(495.0, false)
        };
        run(&mut rf, 0, 0, unwired, Some(RfCommand::RfOn));
        assert_eq!(rf.status(ms(0)).state, RfState::On);
    }

    #[test]
    fn never_reaching_power_is_a_ramp_timeout() {
        let mut rf = RfGenerator::new(CONFIG);
        rf.step(ms(0), healthy(0.0, false), Some(RfCommand::SetPower(500.0)));
        run(
            &mut rf,
            0,
            990,
            |_| healthy(400.0, true),
            Some(RfCommand::RfOn),
        );
        assert_eq!(rf.status(ms(990)).state, RfState::Ramping);
        let r = run(&mut rf, 1000, 1000, |_| healthy(400.0, true), None);
        assert_fault(&rf, r, RfFault::RampTimeout);
        let s = rf.status(ms(1100));
        assert_eq!(s.elapsed, Some(BusDuration::from_millis(1000)));
    }

    #[test]
    fn drifting_while_on_is_a_power_deviation() {
        let mut rf = on_at_500();
        // A short dip is ridden out.
        run(&mut rf, 210, 600, |_| healthy(450.0, true), None);
        run(&mut rf, 610, 700, |_| healthy(500.0, true), None);
        assert_eq!(rf.status(ms(700)).state, RfState::On);
        let r = run(&mut rf, 710, 1210, |_| healthy(450.0, true), None);
        assert_fault(&rf, r, RfFault::PowerDeviation);
    }

    #[test]
    fn a_new_setpoint_while_on_ramps_again() {
        let mut rf = on_at_500();
        let r = run(
            &mut rf,
            210,
            210,
            |_| healthy(500.0, true),
            Some(RfCommand::SetPower(800.0)),
        );
        let s = rf.status(ms(210));
        assert_eq!((s.state, r.setpoint), (RfState::Ramping, 800.0));
        assert_eq!(s.elapsed, Some(BusDuration::ZERO));
        run(
            &mut rf,
            220,
            300,
            |t| healthy(if t < 300 { 500.0 } else { 800.0 }, true),
            None,
        );
        let s = rf.status(ms(300));
        assert_eq!(
            (s.state, s.last_ramp),
            (RfState::On, Some(BusDuration::from_millis(90)))
        );
    }

    #[test]
    fn high_reflected_power_faults_after_its_time() {
        let mut rf = on_at_500();
        let reflecting = |_| RfInputs {
            reflected: 150.0,
            ..healthy(500.0, true)
        };
        run(&mut rf, 210, 400, reflecting, None);
        assert_eq!(rf.status(ms(400)).state, RfState::On);
        let r = run(&mut rf, 410, 410, reflecting, None);
        assert_fault(&rf, r, RfFault::ReflectedHigh);
    }

    #[test]
    fn the_time_of_reflected_power_runs_on_through_the_ramp_and_new_setpoints() {
        let reflecting = |input: RfInputs| RfInputs {
            reflected: 150.0,
            ..input
        };
        // From 100 ms, half way up the ramp that ends at 200 ms.
        let mut rf = RfGenerator::new(CONFIG);
        rf.step(ms(0), healthy(0.0, false), Some(RfCommand::SetPower(500.0)));
        run(&mut rf, 0, 90, ramp_up, Some(RfCommand::RfOn));
        run(&mut rf, 100, 290, |t| reflecting(ramp_up(t)), None);
        assert_eq!(rf.status(ms(290)).state, RfState::On);
        let r = run(&mut rf, 300, 300, |t| reflecting(ramp_up(t)), None);
        assert_fault(&rf, r, RfFault::ReflectedHigh);

        // A power set every 50 ms does not put it off.
        let mut rf = on_at_500();
        let on = |_| reflecting(healthy(500.0, true));
        for t in [210, 260, 310, 360] {
            let set = Some(RfCommand::SetPower(500.0));
            run(&mut rf, t, t + 40, on, set);
            assert_eq!(rf.status(ms(t)).state, RfState::On, "{t}");
        }
        let r = run(&mut rf, 410, 410, on, Some(RfCommand::SetPower(500.0)));
        assert_fault(&rf, r, RfFault::ReflectedHigh);

        // Falling back to the limit starts it again, and so does RF off.
        let mut rf = on_at_500();
        run(&mut rf, 210, 350, on, None);
        run(&mut rf, 360, 360, |_| healthy(500.0, true), None);
        run(&mut rf, 370, 560, on, None);
        assert_eq!(rf.status(ms(560)).state, RfState::On);
        rf.step(ms(565), on(565), Some(RfCommand::RfOff));
        run(&mut rf, 570, 760, on, Some(RfCommand::RfOn));
        assert_eq!(rf.status(ms(760)).state, RfState::On);
        let r = run(&mut rf, 770, 770, on, None);
        assert_fault(&rf, r, RfFault::ReflectedHigh);
    }

    #[test]
    fn rf_status_released_while_on_is_rf_lost() {
        let mut rf = on_at_500();
        run(&mut rf, 210, 250, |_| healthy(500.0, false), None);
        assert_eq!(rf.status(ms(250)).state, RfState::On, "filtered");
        let r = run(&mut rf, 260, 260, |_| healthy(500.0, false), None);
        assert_fault(&rf, r, RfFault::RfLost);
    }

    #[test]
    fn overtemperature_faults_in_any_state() {
        let hot = |_| RfInputs {
            overtemp: Some(true),
            ..healthy(0.0, false)
        };
        let mut rf = RfGenerator::new(CONFIG);
        let r = run(&mut rf, 0, 50, hot, None);
        assert_fault(&rf, r, RfFault::Overtemp);
        let mut rf = on_at_500();
        let r = run(
            &mut rf,
            210,
            260,
            |_| RfInputs {
                overtemp: Some(true),
                ..healthy(500.0, true)
            },
            None,
        );
        assert_fault(&rf, r, RfFault::Overtemp);
    }

    #[test]
    fn ac_not_on_with_rf_commanded_is_not_ready() {
        let no_ac = |_| RfInputs {
            ac_on: Some(false),
            ..healthy(0.0, false)
        };
        // Not a fault while off.
        let mut rf = RfGenerator::new(CONFIG);
        run(&mut rf, 0, 200, no_ac, Some(RfCommand::SetPower(500.0)));
        assert_eq!(rf.status(ms(200)).state, RfState::Off);
        let r = run(&mut rf, 210, 260, no_ac, Some(RfCommand::RfOn));
        assert_fault(&rf, r, RfFault::NotReady);
    }

    #[test]
    fn invalid_inputs_fault_only_with_rf_on_and_bus_loss_too() {
        let invalid = RfInputs {
            valid: false,
            ..healthy(0.0, false)
        };
        let mut rf = RfGenerator::new(CONFIG);
        rf.step(ms(0), invalid, None);
        let s = rf.status(ms(0));
        assert_eq!((s.state, s.forward), (RfState::Off, None));
        let mut rf = on_at_500();
        let r = rf.step(ms(210), invalid, None);
        assert_fault(&rf, r, RfFault::IoInvalid);
        let mut rf = on_at_500();
        let lost = RfInputs {
            bus_lost: true,
            ..invalid
        };
        let r = rf.step(ms(210), lost, None);
        assert_fault(&rf, r, RfFault::IoInvalid);
        let mut rf = on_at_500();
        let r = rf.step(ms(210), healthy(f32::NAN, true), None);
        assert_fault(&rf, r, RfFault::IoInvalid);
    }

    #[test]
    fn in_fault_only_reset_is_accepted_and_it_leaves_rf_off_with_no_setpoint() {
        let mut rf = on_at_500();
        run(&mut rf, 210, 260, |_| healthy(500.0, false), None);
        for command in [
            RfCommand::RfOn,
            RfCommand::RfOff,
            RfCommand::SetPower(100.0),
        ] {
            let r = rf.step(ms(270), healthy(0.0, false), Some(command));
            assert!(r.command_rejected, "{command:?}");
            assert!(!r.rf_on);
        }
        let r = rf.step(ms(280), healthy(0.0, false), Some(RfCommand::Reset));
        assert!(!r.command_rejected);
        let s = rf.status(ms(280));
        assert_eq!(
            (s.state, s.fault, s.setpoint, s.rf_on),
            (RfState::Off, None, 0.0, false)
        );
        let r = rf.step(ms(300), healthy(0.0, false), Some(RfCommand::Reset));
        assert!(r.command_rejected, "not in fault");
    }

    #[test]
    fn zero_watts_is_a_real_setpoint_and_needs_no_rf_status() {
        // From startup, with nothing set: RF on at 0 W.
        let mut rf = RfGenerator::new(CONFIG);
        let r = rf.step(ms(0), healthy(0.0, false), Some(RfCommand::RfOn));
        assert!(!r.command_rejected);
        let s = rf.status(ms(0));
        assert_eq!((s.state, s.setpoint, r.rf_on), (RfState::On, 0.0, true));
        // No RF status at 0 W is not RF lost.
        run(&mut rf, 10, 200, |_| healthy(0.0, false), None);
        assert_eq!(rf.status(ms(200)).state, RfState::On);
        // Raising the power ramps, and now RF status is needed.
        let power = Some(RfCommand::SetPower(300.0));
        run(&mut rf, 210, 210, |_| healthy(0.0, false), power);
        run(&mut rf, 220, 400, |_| healthy(300.0, false), None);
        assert_eq!(rf.status(ms(400)).state, RfState::Ramping);
        run(&mut rf, 410, 410, |_| healthy(300.0, true), None);
        assert_eq!(rf.status(ms(410)).state, RfState::On);
        // Back down to 0 W while on: on at zero.
        let zero = Some(RfCommand::SetPower(0.0));
        run(&mut rf, 420, 420, |_| healthy(300.0, true), zero);
        run(&mut rf, 430, 500, |_| healthy(0.0, false), None);
        let s = rf.status(ms(500));
        assert_eq!((s.state, s.setpoint, s.rf_on), (RfState::On, 0.0, true));
    }

    const SELECTABLE: RfConfig = RfConfig {
        regulation: Regulation::Selectable,
        ..CONFIG
    };

    #[test]
    fn a_selectable_mode_switches_only_with_rf_off_and_starts_at_forward() {
        let mut rf = RfGenerator::new(SELECTABLE);
        let s = rf.status(ms(0));
        assert_eq!((s.mode, s.selectable), (RfMode::Forward, true));
        let forward = Some(RfCommand::SetMode(RfMode::Forward));
        let load = Some(RfCommand::SetMode(RfMode::Load));
        // The mode it is in, with RF off: accepted, nothing changes (D103).
        let r = rf.step(ms(0), healthy(0.0, false), forward);
        assert!(!r.command_rejected, "already forward, and RF off");
        assert!(!r.load_mode);
        assert_eq!(rf.status(ms(0)).mode, RfMode::Forward);
        let r = rf.step(ms(10), healthy(0.0, false), load);
        assert!(!r.command_rejected);
        assert!(r.load_mode && !r.rf_on);
        assert_eq!(rf.status(ms(10)).mode, RfMode::Load);
        // Not while RF is on.
        rf.step(
            ms(20),
            healthy(0.0, false),
            Some(RfCommand::SetPower(500.0)),
        );
        run(
            &mut rf,
            30,
            30,
            |_| healthy(500.0, true),
            Some(RfCommand::RfOn),
        );
        assert_eq!(rf.status(ms(30)).state, RfState::On);
        let r = rf.step(ms(40), healthy(500.0, true), forward);
        assert!(r.command_rejected);
        let r = rf.step(ms(45), healthy(500.0, true), load);
        assert!(r.command_rejected, "not even the mode it is in, with RF on");
        assert!(r.load_mode, "still load: no switching under power");
        // A fault returns it to forward.
        let r = run(&mut rf, 50, 100, |_| healthy(500.0, false), None);
        assert_eq!(rf.status(ms(100)).state, RfState::Fault);
        assert!(!r.load_mode);
        assert_eq!(rf.status(ms(100)).mode, RfMode::Forward);
    }

    #[test]
    fn all_off_and_a_lost_bus_return_the_mode_to_forward() {
        let load = Some(RfCommand::SetMode(RfMode::Load));
        let mut rf = RfGenerator::new(SELECTABLE);
        assert!(rf.step(ms(0), healthy(0.0, false), load).load_mode);
        rf.clear_output();
        let off = Some(RfCommand::RfOff);
        assert!(!rf.step(ms(10), healthy(0.0, false), off).load_mode);

        assert!(rf.step(ms(20), healthy(0.0, false), load).load_mode);
        // An input that is only invalid changes nothing with RF off.
        let invalid = RfInputs {
            valid: false,
            ..healthy(0.0, false)
        };
        assert!(rf.step(ms(30), invalid, None).load_mode);
        let lost = RfInputs {
            bus_lost: true,
            ..invalid
        };
        assert!(!rf.step(ms(40), lost, None).load_mode);
        let r = rf.step(ms(50), healthy(0.0, false), None);
        assert!(!r.load_mode, "and it stays there when the bus is back");
        let s = rf.status(ms(50));
        assert_eq!((s.state, s.mode), (RfState::Off, RfMode::Forward));
        // RF off alone keeps it.
        rf.step(ms(60), healthy(0.0, false), load);
        assert!(rf.step(ms(70), healthy(0.0, false), off).load_mode);
    }

    #[test]
    fn a_fixed_mode_cannot_be_switched_and_drives_no_output() {
        let mut rf = RfGenerator::new(RfConfig {
            regulation: Regulation::Fixed(RfMode::Load),
            ..CONFIG
        });
        let s = rf.status(ms(0));
        assert_eq!((s.mode, s.selectable), (RfMode::Load, false));
        let forward = Some(RfCommand::SetMode(RfMode::Forward));
        let r = rf.step(ms(0), healthy(0.0, false), forward);
        assert!(r.command_rejected);
        assert!(!r.load_mode, "a fixed mode is wired at the generator");
    }

    #[test]
    fn rf_off_keeps_the_setpoint_and_rf_on_ramps_to_it_again() {
        let mut rf = on_at_500();
        let r = rf.step(ms(210), healthy(500.0, true), Some(RfCommand::RfOff));
        let s = rf.status(ms(210));
        assert_eq!(
            (s.state, r.rf_on, r.setpoint, s.setpoint),
            (RfState::Off, false, 0.0, 500.0)
        );
        let r = rf.step(ms(220), healthy(0.0, false), Some(RfCommand::RfOn));
        assert_eq!(
            (rf.status(ms(220)).state, r.setpoint),
            (RfState::Ramping, 500.0)
        );
    }

    #[test]
    fn clear_output_switches_rf_off_now_and_rf_off_follows() {
        let mut rf = on_at_500();
        rf.clear_output();
        assert!(!rf.status(ms(205)).rf_on);
        rf.step(ms(210), healthy(500.0, true), Some(RfCommand::RfOff));
        assert_eq!(rf.status(ms(210)).state, RfState::Off);
    }
}
