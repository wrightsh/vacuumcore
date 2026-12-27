//! A rotation drive: a speed output and a sensor that is on once a turn, as
//! the dome of an evaporator has (Goal 21, D206).
//!
//! `Start` sets a speed, and `Running` holds while pulses come in time. How
//! long a turn may take follows the speed. `Park` turns at one slow speed to
//! a pulse and stops there: `Parked` says where the speed was set to zero,
//! not where the dome came to rest.
//!
//! Nothing says that the dome stands still. It counts as stopped a set time
//! after its speed went to zero, unless pulses go on coming.
//!
//! These faults are equipment protection and process correctness, not a
//! safety function.

use crate::{BusDuration, BusTime};

/// No turn is asked to be faster than this.
const SHORTEST_LIMIT: BusDuration = BusDuration::from_millis(1000);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveConfig {
    /// The lowest speed at which the drive turns, and the highest it is
    /// given, in the unit of its output. Above zero.
    pub min_speed: f32,
    pub max_speed: f32,
    /// The longest from a standstill to the first pulse. A whole turn may
    /// pass before it.
    pub start_timeout: BusDuration,
    /// The longest a turn may take at `min_speed`; less in proportion at a
    /// higher speed.
    pub turn_timeout: BusDuration,
    /// How long after its speed went to zero the dome stands still.
    pub stop: BusDuration,
    /// The speed it parks at. `None` for a drive that does not park.
    pub park_speed: Option<f32>,
    /// How long the sensor must be off for its next pulse to count.
    pub input_filter: BusDuration,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DriveCommand {
    /// Turn at this speed.
    Start(f32),
    Park,
    Stop,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveState {
    Stopped,
    /// A speed is set, and no pulse has come yet.
    Starting,
    Running,
    /// The speed is zero, and the dome may still turn.
    Stopping,
    Parking,
    /// Stopped at a pulse.
    Parked,
    Fault,
}

impl DriveState {
    /// It has a speed to turn at.
    fn turning(self) -> bool {
        matches!(self, Self::Starting | Self::Running | Self::Parking)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveFault {
    /// No pulse came after a start.
    StartTimeout,
    /// The pulses stopped coming.
    Stalled,
    /// Pulses go on coming with the speed at zero.
    TurnsWhenStopped,
    /// The input was not valid while turning, or the bus was lost.
    IoInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DriveInputs {
    /// On once a turn.
    pub turn: bool,
    /// False when the bus is lost or a terminal flags the input.
    pub valid: bool,
    pub bus_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveStep {
    /// The speed to write; zero is stopped.
    pub speed: f32,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveStatus {
    pub state: DriveState,
    pub fault: Option<DriveFault>,
    /// The speed it is told, in the unit of its output.
    pub speed: f32,
    /// What the pulses say, in turns a minute. `None` before two of them.
    pub measured: Option<f32>,
    pub min_speed: f32,
    pub max_speed: f32,
    /// It can park.
    pub parks: bool,
    /// How long it has waited for a pulse, or for the dome to stand still.
    pub elapsed: Option<BusDuration>,
    pub timeout: Option<BusDuration>,
}

impl DriveStatus {
    /// Why it refuses `command` now, or `None` if it accepts it.
    pub fn refusal(&self, command: DriveCommand) -> Option<&'static str> {
        use DriveCommand as C;
        match (self.state, command) {
            (DriveState::Fault, C::Reset) => None,
            (DriveState::Fault, _) => Some("in fault: reset it first"),
            (_, C::Reset) => Some("not in fault"),
            (_, C::Park) if !self.parks => Some("it has no park speed"),
            // Not true of a NaN either.
            (_, C::Start(v)) if !(self.min_speed..=self.max_speed).contains(&v) => {
                Some("not a speed it turns at")
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Drive {
    config: DriveConfig,
    state: DriveState,
    fault: Option<DriveFault>,
    speed: f32,
    /// When the speed was last set to zero; `None` before the first step and
    /// after `clear_output`.
    stopped: Option<BusTime>,
    /// It was stopped by a pulse in `Parking`.
    at_pulse: bool,
    /// Pulses still to come before it stops, in `Parking`.
    to_go: u8,
    /// Since when the next pulse is waited for: the last one, or the start.
    since: BusTime,
    /// Pulses since the speed last changed, up to 2.
    pulses: u8,
    /// Its speed was zero when it was started.
    from_rest: bool,
    /// Since when the sensor has been off, and whether that was long enough
    /// for it to come on as a new pulse.
    off_since: Option<BusTime>,
    armed: bool,
    last_pulse: Option<BusTime>,
    turn: Option<BusDuration>,
    failed_after: Option<BusDuration>,
}

impl Drive {
    pub fn new(config: DriveConfig) -> Self {
        Drive {
            config,
            // The dome may still turn from the last run (D174).
            state: DriveState::Stopping,
            fault: None,
            speed: 0.0,
            stopped: None,
            at_pulse: false,
            to_go: 0,
            since: BusTime::default(),
            pulses: 0,
            from_rest: false,
            off_since: None,
            armed: false,
            last_pulse: None,
            turn: None,
            failed_after: None,
        }
    }

    /// Set the speed to zero now, as "All off" does; the state follows at
    /// the next step through [`DriveCommand::Stop`].
    pub fn clear_output(&mut self) {
        if self.speed != 0.0 {
            self.speed = 0.0;
            self.stopped = None;
        }
    }

    fn halt(&mut self, now: BusTime) {
        if self.speed != 0.0 {
            self.speed = 0.0;
            self.stopped = Some(now);
        }
    }

    /// Stop turning, at a pulse or anywhere.
    fn stop(&mut self, now: BusTime, at_pulse: bool) {
        self.halt(now);
        self.state = DriveState::Stopping;
        self.at_pulse = at_pulse;
    }

    fn fail(&mut self, now: BusTime, cause: DriveFault) {
        self.failed_after = self.state.turning().then(|| now.since(self.since));
        self.halt(now);
        self.state = DriveState::Fault;
        self.fault = Some(cause);
        self.at_pulse = false;
    }

    /// Turn at `speed`, waiting for a pulse from now on.
    fn turn_at(&mut self, now: BusTime, speed: f32, state: DriveState) {
        self.from_rest = !self.state.turning();
        self.speed = speed;
        self.state = state;
        self.since = now;
        self.pulses = 0;
        self.at_pulse = false;
    }

    /// How long the pulse now waited for may take.
    fn limit(&self) -> BusDuration {
        let turn = self.config.turn_timeout;
        match self.pulses {
            0 if self.from_rest || self.state == DriveState::Starting => self.config.start_timeout,
            // The dome is still changing its speed.
            0 | 1 => turn,
            _ => {
                let share = f64::from(self.config.min_speed) / f64::from(self.speed);
                let limit = BusDuration((turn.0 as f64 * share).round() as u64);
                limit.min(turn).max(SHORTEST_LIMIT.min(turn))
            }
        }
    }

    /// Whether the sensor has just come on, for a new pulse.
    fn pulse(&mut self, now: BusTime, inputs: DriveInputs) -> bool {
        if !inputs.valid || inputs.bus_lost {
            self.off_since = None;
            self.armed = false;
            // A pulse may have gone by unseen.
            self.last_pulse = None;
            return false;
        }
        if inputs.turn {
            self.off_since = None;
            return std::mem::replace(&mut self.armed, false);
        }
        let since = *self.off_since.get_or_insert(now);
        self.armed |= now.since(since) >= self.config.input_filter;
        false
    }

    pub fn step(
        &mut self,
        now: BusTime,
        inputs: DriveInputs,
        command: Option<DriveCommand>,
    ) -> DriveStep {
        use DriveCommand as C;
        use DriveState as S;
        let stopped = *self.stopped.get_or_insert(now);

        let mut rejected = false;
        match command {
            None => {}
            Some(command) if self.status(now).refusal(command).is_some() => rejected = true,
            Some(C::Start(speed)) => match self.state {
                S::Starting => self.speed = speed,
                S::Running => {
                    if speed != self.speed {
                        self.speed = speed;
                        self.pulses = 0;
                        self.from_rest = false;
                    }
                }
                _ => self.turn_at(now, speed, S::Starting),
            },
            Some(C::Park) => {
                let on_its_way = matches!(self.state, S::Parking | S::Parked)
                    || (self.state == S::Stopping && self.at_pulse);
                if let Some(speed) = self.config.park_speed.filter(|_| !on_its_way) {
                    // One that may be turning slows down for a turn first.
                    self.to_go = if self.state == S::Stopped { 1 } else { 2 };
                    self.turn_at(now, speed, S::Parking);
                }
            }
            Some(C::Stop) if self.state.turning() => self.stop(now, false),
            Some(C::Stop) => {}
            Some(C::Reset) => {
                self.fault = None;
                self.failed_after = None;
                // Counted from now: nothing shows how it turns.
                self.state = S::Stopping;
                self.stopped = Some(now);
            }
        }

        let valid = inputs.valid && !inputs.bus_lost;
        let pulse = self.pulse(now, inputs);
        let gap = self.last_pulse.map(|t| now.since(t));
        if pulse {
            self.turn = gap;
            self.last_pulse = Some(now);
        }
        match self.state {
            S::Fault => {}
            _ if self.state.turning() && !valid => self.fail(now, DriveFault::IoInvalid),
            S::Starting | S::Running | S::Parking => self.follow(now, pulse),
            S::Stopping => {
                let since = self.stopped.unwrap_or(stopped);
                if now.since(since) >= self.config.stop {
                    self.state = if self.at_pulse { S::Parked } else { S::Stopped };
                    // Only what comes from here on says that it turns.
                    self.last_pulse = None;
                    self.turn = None;
                }
            }
            // Two pulses, no further apart than a turn may be: one alone may
            // be the last of its coasting, or a hand on the dome.
            S::Stopped | S::Parked => {
                if pulse && gap.is_some_and(|g| g <= self.config.turn_timeout) {
                    self.fail(now, DriveFault::TurnsWhenStopped);
                }
            }
        }
        if inputs.bus_lost {
            self.halt(now);
        }
        DriveStep {
            speed: self.speed,
            command_rejected: rejected,
        }
    }

    /// One step with a speed set and a valid input.
    fn follow(&mut self, now: BusTime, pulse: bool) {
        if pulse {
            self.since = now;
            self.pulses = (self.pulses + 1).min(2);
            match self.state {
                DriveState::Starting => self.state = DriveState::Running,
                DriveState::Parking => {
                    self.to_go = self.to_go.saturating_sub(1);
                    if self.to_go == 0 {
                        self.stop(now, true);
                    }
                }
                _ => {}
            }
        } else if now.since(self.since) >= self.limit() {
            let started =
                self.pulses > 0 || !(self.from_rest || self.state == DriveState::Starting);
            self.fail(
                now,
                if started {
                    DriveFault::Stalled
                } else {
                    DriveFault::StartTimeout
                },
            );
        }
    }

    /// Turns a minute from the last turn, and less as the next pulse is
    /// late.
    fn measured(&self, now: BusTime) -> Option<f32> {
        let turn = self.turn?.max(now.since(self.last_pulse?));
        (turn > BusDuration::ZERO).then(|| 60.0 / turn.as_secs_f32())
    }

    pub fn status(&self, now: BusTime) -> DriveStatus {
        let (elapsed, timeout) = match self.state {
            DriveState::Starting | DriveState::Parking => {
                (Some(now.since(self.since)), Some(self.limit()))
            }
            DriveState::Stopping => (
                Some(self.stopped.map_or(BusDuration::ZERO, |t| now.since(t))),
                Some(self.config.stop),
            ),
            DriveState::Fault => (self.failed_after, None),
            DriveState::Running | DriveState::Stopped | DriveState::Parked => (None, None),
        };
        DriveStatus {
            state: self.state,
            fault: self.fault,
            speed: self.speed,
            measured: self.measured(now),
            min_speed: self.config.min_speed,
            max_speed: self.config.max_speed,
            parks: self.config.park_speed.is_some(),
            elapsed,
            timeout,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // test helpers

    use DriveCommand as C;
    use DriveFault as F;
    use DriveState as S;

    use super::*;

    const fn dur(ms: u64) -> BusDuration {
        BusDuration::from_millis(ms)
    }

    /// In turns a minute: 6 to 60, a turn in 10 s to 1 s.
    const CONFIG: DriveConfig = DriveConfig {
        min_speed: 6.0,
        max_speed: 60.0,
        start_timeout: dur(20_000),
        turn_timeout: dur(15_000),
        stop: dur(3000),
        park_speed: Some(6.0),
        input_filter: dur(50),
    };

    /// A dome that follows its speed with a lag of half a second, its sensor
    /// on for 10 degrees from 0.
    struct Rig {
        d: Drive,
        turns: f64,
        rpm: f64,
        stuck: bool,
        /// It turns at this, whatever it is told.
        runs_on: Option<f64>,
        sensor: Option<bool>,
        valid: bool,
        bus_lost: bool,
        now: u64,
        last: DriveStep,
    }

    impl Rig {
        fn new(config: DriveConfig) -> Rig {
            let mut r = Rig {
                d: Drive::new(config),
                turns: 0.5,
                rpm: 0.0,
                stuck: false,
                runs_on: None,
                sensor: None,
                valid: true,
                bus_lost: false,
                now: 0,
                last: DriveStep {
                    speed: 0.0,
                    command_rejected: false,
                },
            };
            r.run(3100);
            assert_eq!(r.d.state, S::Stopped);
            r
        }

        fn on(&self) -> bool {
            self.sensor
                .unwrap_or(self.turns.rem_euclid(1.0) < 10.0 / 360.0)
        }

        fn step(&mut self, command: Option<C>) {
            let told = self.runs_on.unwrap_or(f64::from(self.last.speed));
            self.rpm += (told - self.rpm) * 0.02;
            if self.stuck {
                self.rpm = 0.0;
            }
            self.turns += self.rpm / 6000.0;
            self.last = self.d.step(
                BusTime(dur(self.now).as_nanos()),
                DriveInputs {
                    turn: self.on(),
                    valid: self.valid && !self.bus_lost,
                    bus_lost: self.bus_lost,
                },
                command,
            );
            self.now += 10;
        }

        fn run(&mut self, ms: u64) {
            for _ in 0..ms / 10 {
                self.step(None);
            }
        }

        fn send(&mut self, command: C) {
            self.step(Some(command));
            assert!(!self.last.command_rejected, "{command:?}");
        }

        fn status(&self) -> DriveStatus {
            self.d.status(BusTime(dur(self.now - 10).as_nanos()))
        }

        /// Steps until `state`, for at most `ms`; how long it took.
        fn until(&mut self, state: S, ms: u64) -> u64 {
            for n in 0..ms / 10 {
                if self.d.state == state {
                    return n * 10;
                }
                self.step(None);
            }
            panic!("not {state:?} in {ms} ms: {:?}", self.status());
        }

        fn failed(&self, fault: F) {
            let s = self.status();
            assert_eq!((s.state, s.fault, s.speed), (S::Fault, Some(fault), 0.0));
        }
    }

    #[test]
    fn begins_with_the_time_a_dome_takes_to_stand_still() {
        let mut r = Rig::new(CONFIG);
        r.d = Drive::new(CONFIG);
        r.now = 0;
        r.run(3000);
        assert_eq!(r.d.state, S::Stopping);
        r.step(None);
        assert_eq!(r.d.state, S::Stopped);
    }

    #[test]
    fn starts_runs_and_is_measured_at_every_speed() {
        for speed in [6.0, 20.0, 60.0] {
            let mut r = Rig::new(CONFIG);
            r.send(C::Start(speed));
            assert_eq!((r.d.state, r.last.speed), (S::Starting, speed));
            assert_eq!(r.status().measured, None);
            r.until(S::Running, 20_000);
            r.run(60_000);
            let s = r.status();
            assert_eq!((s.state, s.speed), (S::Running, speed));
            let measured = s.measured.unwrap();
            assert!(
                (measured - speed).abs() < speed * 0.02,
                "{speed}: {measured}"
            );
            r.send(C::Stop);
            assert_eq!((r.d.state, r.last.speed), (S::Stopping, 0.0));
            assert_eq!(r.until(S::Stopped, 10_000), 3000);
            r.run(60_000);
            assert_eq!(r.d.state, S::Stopped);
        }
    }

    /// Up and down, the dome needs a turn or two to follow.
    #[test]
    fn a_new_speed_while_running_is_no_stall() {
        let mut r = Rig::new(CONFIG);
        r.send(C::Start(6.0));
        r.until(S::Running, 20_000);
        r.run(9_000);
        for speed in [60.0, 6.0, 60.0, 30.0] {
            r.send(C::Start(speed));
            assert_eq!((r.d.state, r.last.speed), (S::Running, speed));
            r.run(33_330);
            assert_eq!(r.d.state, S::Running, "at {speed}");
        }
    }

    #[test]
    fn a_dome_that_does_not_turn_is_a_start_timeout() {
        for command in [C::Start(60.0), C::Park] {
            let mut r = Rig::new(CONFIG);
            r.stuck = true;
            r.send(command);
            r.run(19_990);
            assert_eq!(r.last.speed, if command == C::Park { 6.0 } else { 60.0 });
            r.run(10);
            r.failed(F::StartTimeout);
            assert_eq!(r.status().elapsed, Some(dur(20_000)));
        }
    }

    /// The faster it is told to turn, the sooner a stall is seen.
    #[test]
    fn a_stall_is_seen_in_a_turns_time_at_its_speed() {
        for (speed, limit) in [(6.0, 15_000), (30.0, 3000), (60.0, 1500)] {
            let mut r = Rig::new(CONFIG);
            r.send(C::Start(speed));
            r.run(60_000);
            assert_eq!(r.d.state, S::Running);
            r.stuck = true;
            let took = r.until(S::Fault, 20_000);
            r.failed(F::Stalled);
            assert!(took <= limit, "{speed}: {took} ms");
            r.send(C::Reset);
            assert_eq!(r.d.state, S::Stopping);
            assert!(r.until(S::Stopped, 10_000) >= 2990);
        }
        // A sensor that is stuck on or off is a stall as well.
        for sensor in [true, false] {
            let mut r = Rig::new(CONFIG);
            r.send(C::Start(60.0));
            r.run(20_000);
            r.sensor = Some(sensor);
            r.run(2000);
            r.failed(F::Stalled);
        }
    }

    #[test]
    fn parks_at_the_first_pulse_from_a_standstill() {
        let mut r = Rig::new(CONFIG);
        r.send(C::Park);
        assert_eq!((r.d.state, r.last.speed), (S::Parking, 6.0));
        while r.d.state == S::Parking {
            r.step(None);
        }
        // Zero in the cycle the sensor is first seen.
        assert_eq!((r.d.state, r.last.speed), (S::Stopping, 0.0));
        assert!((r.turns - 1.0).abs() < 0.001, "{}", r.turns);
        r.until(S::Parked, 3010);
        r.run(20_000);
        assert_eq!(r.d.state, S::Parked);
        assert!((1.0..1.06).contains(&r.turns), "it coasts: {}", r.turns);
        // Again: it is there. After a Start it is not.
        r.send(C::Park);
        assert_eq!((r.d.state, r.last.speed), (S::Parked, 0.0));
        r.send(C::Start(6.0));
        r.send(C::Stop);
        r.run(4000);
        assert_eq!(r.d.state, S::Stopped);
    }

    /// From full speed, whenever it is told: a pulse that comes at once is
    /// passed, and the dome is slow at the next.
    #[test]
    fn parks_from_full_speed_after_slowing_down() {
        for wait in (0..1000).step_by(70) {
            let mut r = Rig::new(CONFIG);
            r.send(C::Start(60.0));
            r.run(20_000 + wait);
            r.send(C::Park);
            assert_eq!((r.d.state, r.last.speed), (S::Parking, 6.0));
            let took = r.until(S::Parked, 40_000);
            assert!(took < 25_000, "{wait}: {took}");
            let past = r.turns.rem_euclid(1.0);
            assert!(past < 0.06, "{wait}: {past} of a turn past");
        }
    }

    #[test]
    fn a_stall_while_parking_and_a_start_that_ends_it() {
        let mut r = Rig::new(CONFIG);
        r.send(C::Start(30.0));
        r.run(20_000);
        r.send(C::Park);
        r.stuck = true;
        r.run(15_010);
        r.failed(F::Stalled);

        let mut r = Rig::new(CONFIG);
        r.send(C::Park);
        r.run(1000);
        r.send(C::Start(30.0));
        assert_eq!((r.d.state, r.last.speed), (S::Starting, 30.0));
        r.until(S::Running, 20_000);
        // And a Stop on the way is stopped, not parked.
        r.send(C::Park);
        r.run(1000);
        r.send(C::Stop);
        r.run(4000);
        assert_eq!(r.d.state, S::Stopped);
    }

    /// Told to park as the program starts, with the dome at rest: it has the
    /// time of a start, and goes past the first pulse, as it may be turning.
    #[test]
    fn parks_while_it_may_still_be_turning() {
        let mut r = Rig::new(DriveConfig {
            turn_timeout: dur(11_000),
            ..CONFIG
        });
        r.d = Drive::new(DriveConfig {
            turn_timeout: dur(11_000),
            ..CONFIG
        });
        r.turns = 0.03;
        r.send(C::Park);
        r.stuck = true;
        r.run(3000);
        r.stuck = false;
        r.until(S::Parked, 40_000);
        assert!((2.0..2.06).contains(&r.turns), "{}", r.turns);
    }

    #[test]
    fn a_dome_that_goes_on_turning_is_a_fault() {
        for park in [false, true] {
            let mut r = Rig::new(CONFIG);
            r.send(C::Start(30.0));
            r.run(20_000);
            r.send(if park { C::Park } else { C::Stop });
            if park {
                r.until(S::Stopping, 40_000);
            }
            r.runs_on = Some(30.0);
            r.run(2900);
            assert_eq!(r.d.state, S::Stopping);
            r.run(5000);
            r.failed(F::TurnsWhenStopped);
        }
        // One pulse, as from a hand on the dome, is none.
        let mut r = Rig::new(CONFIG);
        r.sensor = Some(false);
        r.run(1000);
        r.sensor = Some(true);
        r.run(1000);
        r.sensor = Some(false);
        r.run(20_000);
        r.sensor = Some(true);
        r.run(1000);
        assert_eq!(r.d.state, S::Stopped);
    }

    #[test]
    fn what_is_refused() {
        let mut r = Rig::new(CONFIG);
        for v in [0.0, 5.9, 60.1, -6.0, f32::NAN, f32::INFINITY] {
            r.step(Some(C::Start(v)));
            assert!(r.last.command_rejected, "{v}");
            assert_eq!((r.d.state, r.last.speed), (S::Stopped, 0.0));
        }
        r.step(Some(C::Reset));
        assert!(r.last.command_rejected);
        r.stuck = true;
        r.send(C::Start(6.0));
        r.run(20_010);
        for c in [C::Start(6.0), C::Park, C::Stop] {
            r.step(Some(c));
            assert!(r.last.command_rejected, "{c:?} in a fault");
        }
        let mut r = Rig::new(DriveConfig {
            park_speed: None,
            ..CONFIG
        });
        r.step(Some(C::Park));
        assert!(r.last.command_rejected);
    }

    #[test]
    fn an_invalid_input_faults_only_while_turning() {
        let mut r = Rig::new(CONFIG);
        r.valid = false;
        r.run(1000);
        assert_eq!(r.d.state, S::Stopped);
        // A Start in that cycle sets no speed.
        r.step(Some(C::Start(30.0)));
        r.failed(F::IoInvalid);
        r.valid = true;
        r.send(C::Reset);
        r.run(4000);
        r.send(C::Start(30.0));
        r.run(10_000);
        r.valid = false;
        r.step(None);
        r.failed(F::IoInvalid);
    }

    #[test]
    fn a_lost_bus_and_all_off_set_the_speed_to_zero() {
        let mut r = Rig::new(CONFIG);
        r.send(C::Start(30.0));
        r.run(10_000);
        r.bus_lost = true;
        r.step(None);
        r.failed(F::IoInvalid);
        r.bus_lost = false;
        r.run(10_000);
        assert_eq!(r.last.speed, 0.0, "it does not start by itself");

        let mut r = Rig::new(CONFIG);
        r.send(C::Start(30.0));
        r.run(10_000);
        r.d.clear_output();
        r.send(C::Stop);
        assert_eq!((r.d.state, r.last.speed), (S::Stopping, 0.0));
        r.until(S::Stopped, 3010);
        // At rest neither is anything.
        r.bus_lost = true;
        r.run(1000);
        r.bus_lost = false;
        r.run(1000);
        assert_eq!(r.d.state, S::Stopped);
    }

    /// A contact that bounces as it comes on and goes off is one pulse.
    #[test]
    fn a_bounce_is_one_pulse() {
        let mut r = Rig::new(CONFIG);
        r.send(C::Start(6.0));
        r.until(S::Running, 20_000);
        for n in 0..4000u32 {
            let on = r.turns.rem_euclid(1.0) < 10.0 / 360.0;
            r.sensor = Some(on && n % 3 != 0);
            r.step(None);
        }
        let measured = r.status().measured.unwrap();
        assert!((measured - 6.0).abs() < 0.2, "{measured}");
    }
}
