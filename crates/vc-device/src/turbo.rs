//! A turbo pump: one digital output (start), an "at speed" input, and an
//! optional "accelerating" input.
//!
//! Start runs it `Accelerating` until at speed is on, or faults it after
//! the acceleration timeout. There is no input for "stopped", so stopping
//! is `Decelerating` for the configured rundown, as a valve with no switch
//! travels. For the same reason a program start counts a rundown before
//! `Stopped`: the pump may still turn from the last run (D174). The
//! accelerating input is shown and checked against at speed,
//! but only at speed ends `Accelerating`.

use crate::{BusDuration, BusTime};

/// What the start output does in fault. Bus loss always switches it off,
/// and Reset always switches it off and runs down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TurboOnFault {
    #[default]
    Off,
    /// Left as it was before the cycle of the fault: a Start in that cycle
    /// does not switch it on (D174).
    Hold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurboConfig {
    /// How long `Accelerating` may last before at speed comes on.
    pub accel_timeout: BusDuration,
    /// How long `Decelerating` lasts.
    pub rundown: BusDuration,
    /// How long at speed may drop, or both inputs be on, before it is a
    /// fault. Rides out contact bounce.
    pub input_filter: BusDuration,
    pub on_fault: TurboOnFault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurboCommand {
    Start,
    Stop,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurboState {
    Stopped,
    Accelerating,
    AtSpeed,
    Decelerating,
    Fault,
}

impl TurboState {
    /// Why this state refuses `command`, or `None` if it accepts it.
    pub fn refusal(self, command: TurboCommand) -> Option<&'static str> {
        match (self, command) {
            (Self::Fault, TurboCommand::Start | TurboCommand::Stop) => {
                Some("in fault: reset it first")
            }
            (Self::Fault, TurboCommand::Reset) => None,
            (_, TurboCommand::Reset) => Some("not in fault"),
            _ => None,
        }
    }

    /// The start output is on in this state, outside a fault.
    fn running(self) -> bool {
        matches!(self, Self::Accelerating | Self::AtSpeed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurboFault {
    AccelTimeout,
    /// At speed went off while at speed.
    SpeedLost,
    /// At speed and accelerating both on.
    InputConflict,
    /// The inputs were invalid while running, or the bus was lost.
    IoInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurboInputs {
    pub at_speed: bool,
    /// `None` for a pump with no accelerating input.
    pub accelerating: Option<bool>,
    /// False when the bus is lost or a terminal flags an input.
    pub valid: bool,
    /// The bus is lost: the output goes off whatever `on_fault` says.
    pub bus_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurboStep {
    /// The start output level to write.
    pub output: bool,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurboStatus {
    pub state: TurboState,
    pub fault: Option<TurboFault>,
    pub output: bool,
    /// The inputs as last read; `None` when invalid or absent.
    pub at_speed: Option<bool>,
    pub accelerating: Option<bool>,
    /// Time so far in `Accelerating` or `Decelerating`. After an
    /// acceleration timeout, the time it had run when it fired.
    pub elapsed: Option<BusDuration>,
    /// The acceleration timeout or the rundown, while timed.
    pub timeout: Option<BusDuration>,
    /// How long the last completed acceleration took.
    pub last_accel: Option<BusDuration>,
}

#[derive(Debug, Clone)]
pub struct Turbo {
    config: TurboConfig,
    state: TurboState,
    fault: Option<TurboFault>,
    output: bool,
    at_speed: Option<bool>,
    accelerating: Option<bool>,
    /// False until the first step, which begins the first rundown.
    stepped: bool,
    /// When the current timed state began.
    started: BusTime,
    /// Since when at speed has been off (`AtSpeed`).
    dropped: Option<BusTime>,
    /// Since when both inputs have been on.
    conflict: Option<BusTime>,
    timed_out_after: Option<BusDuration>,
    last_accel: Option<BusDuration>,
}

impl Turbo {
    /// A pump that begins with a rundown: it may still turn from the last
    /// run, and no input says that it has stopped.
    pub fn new(config: TurboConfig) -> Self {
        Turbo {
            config,
            state: TurboState::Decelerating,
            fault: None,
            output: false,
            at_speed: None,
            accelerating: None,
            stepped: false,
            started: BusTime::default(),
            dropped: None,
            conflict: None,
            timed_out_after: None,
            last_accel: None,
        }
    }

    /// Switch the output off now, as "All off" does; the state follows at
    /// the next step through [`TurboCommand::Stop`].
    pub fn clear_output(&mut self) {
        self.output = false;
    }

    fn enter(&mut self, state: TurboState, now: BusTime) {
        self.state = state;
        self.started = now;
        self.dropped = None;
        self.timed_out_after = None;
        self.output = state.running();
    }

    fn fail(&mut self, cause: TurboFault, bus_lost: bool) {
        self.state = TurboState::Fault;
        self.fault = Some(cause);
        self.dropped = None;
        if bus_lost || self.config.on_fault == TurboOnFault::Off {
            self.output = false;
        }
    }

    pub fn step(
        &mut self,
        now: BusTime,
        inputs: TurboInputs,
        command: Option<TurboCommand>,
    ) -> TurboStep {
        if !self.stepped {
            self.stepped = true;
            self.started = now;
        }
        let before = self.output;
        let was_fault = self.state == TurboState::Fault;
        let mut rejected = false;
        if let Some(command) = command {
            if self.state.refusal(command).is_some() {
                rejected = true;
            } else {
                match (command, self.state) {
                    (TurboCommand::Reset, _) => {
                        self.fault = None;
                        // A conflict still present must last a whole filter
                        // again: contacts released with the Reset take a
                        // few cycles to open.
                        self.conflict = None;
                        self.enter(TurboState::Decelerating, now);
                    }
                    (TurboCommand::Start, TurboState::Stopped | TurboState::Decelerating) => {
                        self.enter(TurboState::Accelerating, now);
                    }
                    (TurboCommand::Stop, TurboState::Accelerating | TurboState::AtSpeed) => {
                        self.enter(TurboState::Decelerating, now);
                    }
                    // Start while running, or Stop while stopping or
                    // stopped: nothing to do.
                    _ => {}
                }
            }
        }

        let readable = inputs.valid && !inputs.bus_lost;
        self.at_speed = readable.then_some(inputs.at_speed);
        self.accelerating = inputs.accelerating.filter(|_| readable);
        if inputs.bus_lost {
            if self.state.running() {
                self.fail(TurboFault::IoInvalid, true);
            }
            self.output = false;
        } else if !readable {
            if self.state.running() {
                self.fail(TurboFault::IoInvalid, false);
            }
        } else {
            self.follow(now, inputs);
        }
        if self.state == TurboState::Fault && !was_fault {
            // A Start in the cycle of the fault switches nothing on.
            self.output &= before;
        }
        // A rundown is timed, so it ends whatever the inputs say.
        if self.state == TurboState::Decelerating && now.since(self.started) >= self.config.rundown
        {
            self.enter(TurboState::Stopped, now);
        }
        TurboStep {
            output: self.output,
            command_rejected: rejected,
        }
    }

    /// One step with valid inputs.
    fn follow(&mut self, now: BusTime, inputs: TurboInputs) {
        let filter = self.config.input_filter;
        if inputs.at_speed && inputs.accelerating == Some(true) {
            let since = *self.conflict.get_or_insert(now);
            if now.since(since) >= filter && self.state != TurboState::Fault {
                self.fail(TurboFault::InputConflict, false);
                return;
            }
        } else {
            self.conflict = None;
        }
        match self.state {
            TurboState::Accelerating => {
                let elapsed = now.since(self.started);
                if inputs.at_speed && self.conflict.is_none() {
                    self.last_accel = Some(elapsed);
                    self.enter(TurboState::AtSpeed, now);
                } else if elapsed >= self.config.accel_timeout {
                    self.timed_out_after = Some(elapsed);
                    self.fail(TurboFault::AccelTimeout, false);
                }
            }
            TurboState::AtSpeed => {
                if inputs.at_speed {
                    self.dropped = None;
                } else {
                    let since = *self.dropped.get_or_insert(now);
                    if now.since(since) >= filter {
                        self.fail(TurboFault::SpeedLost, false);
                    }
                }
            }
            TurboState::Stopped | TurboState::Decelerating | TurboState::Fault => {}
        }
    }

    pub fn status(&self, now: BusTime) -> TurboStatus {
        let (elapsed, timeout) = match (self.state, self.fault) {
            (TurboState::Accelerating, _) => (
                Some(now.since(self.started)),
                Some(self.config.accel_timeout),
            ),
            (TurboState::Decelerating, _) => {
                (Some(now.since(self.started)), Some(self.config.rundown))
            }
            (TurboState::Fault, Some(TurboFault::AccelTimeout)) => {
                (self.timed_out_after, Some(self.config.accel_timeout))
            }
            _ => (None, None),
        };
        TurboStatus {
            state: self.state,
            fault: self.fault,
            output: self.output,
            at_speed: self.at_speed,
            accelerating: self.accelerating,
            elapsed,
            timeout,
            last_accel: self.last_accel,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: TurboConfig = TurboConfig {
        accel_timeout: BusDuration::from_millis(1000),
        rundown: BusDuration::from_millis(500),
        input_filter: BusDuration::from_millis(50),
        on_fault: TurboOnFault::Off,
    };

    fn ms(n: u64) -> BusTime {
        BusTime(BusDuration::from_millis(n).as_nanos())
    }

    fn inputs(at_speed: bool, accelerating: bool) -> TurboInputs {
        TurboInputs {
            at_speed,
            accelerating: Some(accelerating),
            valid: true,
            bus_lost: false,
        }
    }

    /// Step every 10 ms from `from` to `until` inclusive with `input(t)`,
    /// sending `command` on the first step.
    fn run(
        pump: &mut Turbo,
        from: u64,
        until: u64,
        input: impl Fn(u64) -> TurboInputs,
        mut command: Option<TurboCommand>,
    ) -> TurboStep {
        let mut last = None;
        let mut t = from;
        while t <= until {
            last = Some(pump.step(ms(t), input(t), command.take()));
            t += 10;
        }
        last.unwrap()
    }

    /// Accelerating from 0 ms, at speed from 300 ms.
    fn spin_up(t: u64) -> TurboInputs {
        inputs(t >= 300, t < 300)
    }

    fn at_speed(config: TurboConfig) -> Turbo {
        let mut pump = Turbo::new(config);
        run(&mut pump, 0, 300, spin_up, Some(TurboCommand::Start));
        assert_eq!(pump.status(ms(300)).state, TurboState::AtSpeed);
        pump
    }

    /// A pump at rest at 0 ms: its first rundown is over.
    fn stopped(config: TurboConfig) -> Turbo {
        let mut pump = Turbo::new(config);
        pump.enter(TurboState::Stopped, ms(0));
        pump.stepped = true;
        pump
    }

    #[test]
    fn begins_with_a_whole_rundown_and_the_output_off() {
        // Bus time need not be zero at the first step. The pump still
        // turns from the last run, with its at-speed input on at first.
        let mut pump = Turbo::new(CONFIG);
        let r = run(&mut pump, 2000, 2490, |t| inputs(t < 2200, false), None);
        let s = pump.status(ms(2490));
        assert_eq!((s.state, r.output), (TurboState::Decelerating, false));
        assert_eq!((s.at_speed, s.accelerating), (Some(false), Some(false)));
        assert_eq!(s.elapsed, Some(BusDuration::from_millis(490)));
        let r = run(&mut pump, 2500, 2500, |_| inputs(false, false), None);
        let s = pump.status(ms(2500));
        assert_eq!((s.state, r.output), (TurboState::Stopped, false));
    }

    #[test]
    fn may_be_started_in_the_first_cycle() {
        let mut pump = Turbo::new(CONFIG);
        let r = pump.step(ms(2000), inputs(false, false), Some(TurboCommand::Start));
        let s = pump.status(ms(2000));
        assert_eq!((s.state, r.output), (TurboState::Accelerating, true));
        assert_eq!(s.elapsed, Some(BusDuration::ZERO));
    }

    #[test]
    fn a_start_in_the_cycle_of_a_fault_does_not_switch_the_output_on() {
        let invalid = TurboInputs {
            valid: false,
            ..inputs(false, false)
        };
        for on_fault in [TurboOnFault::Off, TurboOnFault::Hold] {
            let mut pump = stopped(TurboConfig { on_fault, ..CONFIG });
            let r = pump.step(ms(10), invalid, Some(TurboCommand::Start));
            let s = pump.status(ms(10));
            assert_eq!(
                (s.state, s.fault, r.output),
                (TurboState::Fault, Some(TurboFault::IoInvalid), false),
                "{on_fault:?}"
            );
            assert!(!pump.step(ms(20), inputs(true, false), None).output);
            // A conflict whose filter ends with the Start.
            let mut pump = stopped(TurboConfig { on_fault, ..CONFIG });
            run(&mut pump, 0, 40, |_| inputs(true, true), None);
            let r = pump.step(ms(50), inputs(true, true), Some(TurboCommand::Start));
            assert_eq!(
                pump.status(ms(50)).fault,
                Some(TurboFault::InputConflict),
                "{on_fault:?}"
            );
            assert!(!r.output, "{on_fault:?}");
        }
    }

    #[test]
    fn start_accelerates_and_reports_the_time_to_speed() {
        let mut pump = Turbo::new(CONFIG);
        let r = run(&mut pump, 0, 290, spin_up, Some(TurboCommand::Start));
        assert!(r.output);
        let s = pump.status(ms(290));
        assert_eq!(s.state, TurboState::Accelerating);
        assert_eq!(s.elapsed, Some(BusDuration::from_millis(290)));
        assert_eq!(s.timeout, Some(CONFIG.accel_timeout));
        assert_eq!(s.accelerating, Some(true));
        run(&mut pump, 300, 300, spin_up, None);
        let s = pump.status(ms(300));
        assert_eq!((s.state, s.output), (TurboState::AtSpeed, true));
        assert_eq!(s.last_accel, Some(BusDuration::from_millis(300)));
        assert_eq!((s.elapsed, s.timeout), (None, None));
    }

    #[test]
    fn the_accelerating_input_is_not_needed() {
        let mut pump = Turbo::new(CONFIG);
        let silent = |t: u64| TurboInputs {
            at_speed: t >= 200,
            accelerating: None,
            valid: true,
            bus_lost: false,
        };
        run(&mut pump, 0, 200, silent, Some(TurboCommand::Start));
        let s = pump.status(ms(200));
        assert_eq!((s.state, s.accelerating), (TurboState::AtSpeed, None));
        // Nor does it have to come on: a controller that only raises at
        // speed works.
        let mut pump = Turbo::new(CONFIG);
        run(
            &mut pump,
            0,
            200,
            |t| inputs(t >= 200, false),
            Some(TurboCommand::Start),
        );
        assert_eq!(pump.status(ms(200)).state, TurboState::AtSpeed);
    }

    #[test]
    fn never_reaching_speed_is_an_accel_timeout() {
        for (on_fault, output) in [(TurboOnFault::Off, false), (TurboOnFault::Hold, true)] {
            let mut pump = Turbo::new(TurboConfig { on_fault, ..CONFIG });
            let slow = |_| inputs(false, true);
            run(&mut pump, 0, 990, slow, Some(TurboCommand::Start));
            assert_eq!(pump.status(ms(990)).state, TurboState::Accelerating);
            let r = run(&mut pump, 1000, 1000, slow, None);
            let s = pump.status(ms(1100));
            assert_eq!(
                (s.state, s.fault),
                (TurboState::Fault, Some(TurboFault::AccelTimeout))
            );
            assert_eq!(r.output, output, "{on_fault:?}");
            assert_eq!(s.elapsed, Some(BusDuration::from_millis(1000)));
            assert_eq!(s.timeout, Some(CONFIG.accel_timeout));
        }
    }

    #[test]
    fn losing_speed_while_at_speed_is_speed_lost_after_the_filter() {
        for (on_fault, output) in [(TurboOnFault::Off, false), (TurboOnFault::Hold, true)] {
            let mut pump = at_speed(TurboConfig { on_fault, ..CONFIG });
            // A 40 ms drop is ridden out.
            run(&mut pump, 310, 340, |_| inputs(false, false), None);
            run(&mut pump, 350, 400, |_| inputs(true, false), None);
            assert_eq!(pump.status(ms(400)).state, TurboState::AtSpeed);
            // A 50 ms one is not.
            let r = run(&mut pump, 410, 460, |_| inputs(false, false), None);
            let s = pump.status(ms(460));
            assert_eq!(
                (s.state, s.fault),
                (TurboState::Fault, Some(TurboFault::SpeedLost))
            );
            assert_eq!(r.output, output, "{on_fault:?}");
        }
    }

    #[test]
    fn both_inputs_on_is_an_input_conflict_in_any_state() {
        // Stopped.
        let mut pump = stopped(CONFIG);
        run(&mut pump, 0, 40, |_| inputs(true, true), None);
        assert_eq!(pump.status(ms(40)).state, TurboState::Stopped, "filtered");
        run(&mut pump, 50, 50, |_| inputs(true, true), None);
        let s = pump.status(ms(50));
        assert_eq!(
            (s.state, s.fault),
            (TurboState::Fault, Some(TurboFault::InputConflict))
        );
        // Accelerating: both on does not count as at speed.
        let mut pump = Turbo::new(CONFIG);
        let r = run(
            &mut pump,
            0,
            50,
            |_| inputs(true, true),
            Some(TurboCommand::Start),
        );
        let s = pump.status(ms(50));
        assert_eq!(
            (s.state, s.fault),
            (TurboState::Fault, Some(TurboFault::InputConflict))
        );
        assert!(!r.output);
    }

    #[test]
    fn after_reset_a_conflict_must_last_a_whole_filter_again() {
        let mut pump = Turbo::new(CONFIG);
        run(&mut pump, 0, 50, |_| inputs(true, true), None);
        assert_eq!(pump.status(ms(50)).fault, Some(TurboFault::InputConflict));
        // Reset while the contacts are still opening.
        let opening = |t: u64| inputs(t < 90, t < 90);
        run(&mut pump, 60, 80, opening, Some(TurboCommand::Reset));
        run(&mut pump, 90, 100, opening, None);
        assert_eq!(pump.status(ms(100)).state, TurboState::Decelerating);
        // A conflict that stays on faults again, after the filter.
        let mut pump = Turbo::new(CONFIG);
        run(&mut pump, 0, 50, |_| inputs(true, true), None);
        run(
            &mut pump,
            60,
            100,
            |_| inputs(true, true),
            Some(TurboCommand::Reset),
        );
        assert_eq!(pump.status(ms(100)).state, TurboState::Decelerating);
        run(&mut pump, 110, 110, |_| inputs(true, true), None);
        assert_eq!(pump.status(ms(110)).fault, Some(TurboFault::InputConflict));
    }

    #[test]
    fn stop_runs_down_for_the_whole_rundown_even_from_accelerating() {
        let mut pump = Turbo::new(CONFIG);
        run(&mut pump, 0, 100, spin_up, Some(TurboCommand::Start));
        let r = run(&mut pump, 110, 600, spin_up, Some(TurboCommand::Stop));
        assert!(!r.output);
        let s = pump.status(ms(600));
        assert_eq!(s.state, TurboState::Decelerating);
        assert_eq!(s.elapsed, Some(BusDuration::from_millis(490)));
        assert_eq!(s.timeout, Some(CONFIG.rundown));
        run(&mut pump, 610, 610, spin_up, None);
        assert_eq!(pump.status(ms(610)).state, TurboState::Stopped);
    }

    #[test]
    fn start_during_rundown_accelerates_again() {
        let mut pump = at_speed(CONFIG);
        run(
            &mut pump,
            310,
            400,
            |_| inputs(false, false),
            Some(TurboCommand::Stop),
        );
        assert_eq!(pump.status(ms(400)).state, TurboState::Decelerating);
        let r = run(
            &mut pump,
            410,
            410,
            |_| inputs(false, true),
            Some(TurboCommand::Start),
        );
        let s = pump.status(ms(410));
        assert_eq!((s.state, r.output), (TurboState::Accelerating, true));
        assert_eq!(s.elapsed, Some(BusDuration::ZERO), "a fresh timeout");
    }

    #[test]
    fn repeated_commands_change_nothing() {
        let mut pump = at_speed(CONFIG);
        let r = run(
            &mut pump,
            310,
            310,
            |_| inputs(true, false),
            Some(TurboCommand::Start),
        );
        assert!(!r.command_rejected);
        assert_eq!(pump.status(ms(310)).state, TurboState::AtSpeed);
        let mut pump = stopped(CONFIG);
        let r = run(
            &mut pump,
            0,
            0,
            |_| inputs(false, false),
            Some(TurboCommand::Stop),
        );
        assert!(!r.command_rejected);
        assert_eq!(pump.status(ms(0)).state, TurboState::Stopped);
    }

    #[test]
    fn in_fault_only_reset_is_accepted_and_it_switches_off_and_runs_down() {
        let mut pump = at_speed(TurboConfig {
            on_fault: TurboOnFault::Hold,
            ..CONFIG
        });
        run(&mut pump, 310, 360, |_| inputs(false, false), None);
        assert_eq!(pump.status(ms(360)).state, TurboState::Fault);
        for command in [TurboCommand::Start, TurboCommand::Stop] {
            let r = run(&mut pump, 370, 370, |_| inputs(false, false), Some(command));
            assert!(r.command_rejected, "{command:?}");
            assert!(r.output, "held");
        }
        let r = run(
            &mut pump,
            380,
            380,
            |_| inputs(false, false),
            Some(TurboCommand::Reset),
        );
        assert!(!r.command_rejected);
        let s = pump.status(ms(380));
        assert_eq!(
            (s.state, s.fault, r.output),
            (TurboState::Decelerating, None, false)
        );
        run(&mut pump, 390, 880, |_| inputs(false, false), None);
        assert_eq!(pump.status(ms(880)).state, TurboState::Stopped);
        let r = run(
            &mut pump,
            890,
            890,
            |_| inputs(false, false),
            Some(TurboCommand::Reset),
        );
        assert!(r.command_rejected, "not in fault");
    }

    #[test]
    fn invalid_inputs_fault_only_while_running() {
        let invalid = TurboInputs {
            at_speed: false,
            accelerating: Some(false),
            valid: false,
            bus_lost: false,
        };
        let mut pump = stopped(CONFIG);
        pump.step(ms(0), invalid, None);
        let s = pump.status(ms(0));
        assert_eq!(
            (s.state, s.at_speed, s.accelerating),
            (TurboState::Stopped, None, None)
        );

        for (on_fault, output) in [(TurboOnFault::Off, false), (TurboOnFault::Hold, true)] {
            let mut pump = at_speed(TurboConfig { on_fault, ..CONFIG });
            let r = pump.step(ms(310), invalid, None);
            let s = pump.status(ms(310));
            assert_eq!(
                (s.state, s.fault),
                (TurboState::Fault, Some(TurboFault::IoInvalid))
            );
            assert_eq!(r.output, output, "{on_fault:?}");
            // Switched off in the fault, by All off or a trip, it stays off.
            pump.clear_output();
            assert!(!pump.step(ms(320), invalid, None).output);
            assert!(!pump.step(ms(330), inputs(true, false), None).output);
            assert_eq!(pump.status(ms(330)).state, TurboState::Fault);
        }
        // A rundown is timed, so it carries on without inputs.
        let mut pump = at_speed(CONFIG);
        run(
            &mut pump,
            310,
            310,
            |_| inputs(true, false),
            Some(TurboCommand::Stop),
        );
        run(&mut pump, 320, 810, |_| invalid, None);
        assert_eq!(pump.status(ms(810)).state, TurboState::Stopped);
    }

    #[test]
    fn bus_loss_switches_off_even_when_holding() {
        let lost = TurboInputs {
            at_speed: false,
            accelerating: None,
            valid: false,
            bus_lost: true,
        };
        let mut pump = at_speed(TurboConfig {
            on_fault: TurboOnFault::Hold,
            ..CONFIG
        });
        let r = pump.step(ms(310), lost, None);
        let s = pump.status(ms(310));
        assert_eq!(
            (s.state, s.fault, r.output),
            (TurboState::Fault, Some(TurboFault::IoInvalid), false)
        );
    }

    #[test]
    fn clear_output_switches_off_now_and_stop_follows() {
        let mut pump = at_speed(CONFIG);
        pump.clear_output();
        assert!(!pump.status(ms(305)).output);
        run(
            &mut pump,
            310,
            310,
            |_| inputs(true, false),
            Some(TurboCommand::Stop),
        );
        assert_eq!(pump.status(ms(310)).state, TurboState::Decelerating);
    }
}
