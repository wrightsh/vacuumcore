//! A Geneva indexer: a motor that turns a Geneva mechanism one pocket for
//! each turn of its input, an index sensor on that input, and sensors that
//! give the pocket as a code (Goal 21, D205).
//!
//! `Go` runs the motor and switches it off in the cycle the index of the
//! wanted pocket comes on. A move is a count of index pulses, and at each
//! one the code must be the pocket the count says. Between pockets the code
//! means nothing and is not read.
//!
//! At rest the state is what the inputs show: `AtPosition`, or `Unknown`
//! between pockets, from which `Go` runs forward to the next index first.
//!
//! These faults are equipment protection and process correctness, not a
//! safety function.

use crate::{BusDuration, BusTime};

/// The most pockets an indexer has.
pub const MAX_POCKETS: usize = 16;

/// The codes of the pockets, pocket 1 first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PocketCodes {
    codes: [u8; MAX_POCKETS],
    count: u8,
}

impl PocketCodes {
    /// `None` unless there are 2 to [`MAX_POCKETS`] codes, each used once.
    pub fn new(codes: &[u8]) -> Option<Self> {
        let count = u8::try_from(codes.len()).ok()?;
        let mut own = [0; MAX_POCKETS];
        own.get_mut(..codes.len())?.copy_from_slice(codes);
        let twice = codes
            .iter()
            .enumerate()
            .any(|(n, c)| codes[..n].contains(c));
        (count >= 2 && !twice).then_some(PocketCodes { codes: own, count })
    }

    /// How many pockets there are.
    pub fn count(&self) -> u8 {
        self.count
    }

    /// The code of `pocket`, numbered from 1.
    pub fn code(&self, pocket: u8) -> Option<u8> {
        let n = usize::from(pocket).checked_sub(1)?;
        self.codes[..usize::from(self.count)].get(n).copied()
    }

    /// The pocket with this code, numbered from 1.
    pub fn pocket(&self, code: u8) -> Option<u8> {
        (1..=self.count)
            .zip(&self.codes)
            .find(|(_, c)| **c == code)
            .map(|(pocket, _)| pocket)
    }
}

/// How the pocket numbers go while the motor turns forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GenevaCount {
    #[default]
    Up,
    Down,
}

/// What an indexer that can turn both ways does with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenevaReverse {
    /// How long the motor is off before and after the direction changes.
    pub wait: BusDuration,
    /// Go the shorter way round. Without it, always forward.
    pub shortest: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenevaConfig {
    pub codes: PocketCodes,
    pub forward: GenevaCount,
    /// `None` for one that turns forward only.
    pub reverse: Option<GenevaReverse>,
    /// The longest one pocket may take, from the motor's start or the last
    /// index to the next.
    pub step_timeout: BusDuration,
    /// The longest the index may stay on after the motor starts. Without it
    /// `step_timeout` is the limit.
    pub leave: Option<BusDuration>,
    /// How long the index must be off to have left it, and how long the
    /// inputs must be the same at rest to be believed.
    pub input_filter: BusDuration,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GenevaCommand {
    /// Go to this pocket, a whole number from 1.
    Go(f32),
    Stop,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenevaState {
    /// The motor is off and the inputs do not show a pocket: it is between
    /// two, or they are not valid.
    Unknown,
    Moving,
    AtPosition,
    Fault,
}

impl GenevaState {
    /// Why this state refuses `command`, or `None` if it accepts it.
    pub fn refusal(self, command: GenevaCommand) -> Option<&'static str> {
        use GenevaCommand as C;
        match (self, command) {
            (Self::Fault, C::Reset) => None,
            (Self::Fault, _) => Some("in fault: reset it first"),
            (_, C::Reset) => Some("not in fault"),
            (Self::Moving, C::Go(_)) => Some("moving: wait for it, or stop it first"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenevaFault {
    /// The index did not go off, or did not come on, in time.
    MoveTimeout,
    /// At an index, the code is another pocket's than the count says.
    WrongPosition,
    /// At an index, the code is no pocket's.
    NoPosition,
    /// The motor was switched off, and it went on past an index.
    Overran,
    /// At rest in a pocket, the index went off or the code changed.
    PositionLost,
    /// An input was not valid during a move, or the bus was lost.
    IoInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenevaInputs {
    /// On when the input is at rest in a pocket.
    pub index: bool,
    /// The pocket sensors as a number, the first one lowest.
    pub code: u8,
    /// False when the bus is lost or a terminal flags an input.
    pub valid: bool,
    /// The bus is lost: both outputs go off.
    pub bus_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenevaStep {
    /// The motor's output level to write.
    pub run: bool,
    /// The direction's: on, the motor turns the other way.
    pub reverse: bool,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenevaStatus {
    pub state: GenevaState,
    pub fault: Option<GenevaFault>,
    /// The motor is told to run.
    pub run: bool,
    pub reverse: bool,
    /// The pocket it is at, only in `AtPosition`.
    pub pocket: Option<u8>,
    /// The pocket last asked for; Stop and All off take it back.
    pub wanted: Option<u8>,
    /// How many pockets there are.
    pub pockets: u8,
    /// How long the move has lasted; in a fault that ended one, how long it
    /// had.
    pub elapsed: Option<BusDuration>,
    /// How long the last move that ended took.
    pub last_move: Option<BusDuration>,
}

impl GenevaStatus {
    /// Why it refuses `command` now, or `None` if it accepts it.
    pub fn refusal(&self, command: GenevaCommand) -> Option<&'static str> {
        let refusal = self.state.refusal(command);
        match command {
            GenevaCommand::Go(v) if pocket_of(v, self.pockets).is_none() => {
                refusal.or(Some("not one of its pockets"))
            }
            _ => refusal,
        }
    }
}

/// `v` as one of `count` pockets: a whole number from 1.
fn pocket_of(v: f32, count: u8) -> Option<u8> {
    (1..=count).find(|p| f32::from(*p) == v)
}

/// What a move is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The motor is off until the direction is right.
    Turning,
    /// The motor runs. `left`: the last index has gone off.
    Running {
        since: BusTime,
        first: bool,
        left: bool,
    },
    /// The motor was switched off at the wanted index.
    Stopping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Move {
    wanted: u8,
    backward: bool,
    /// The pocket of the next index; `None` until the first index of a move
    /// that began between pockets.
    next: Option<u8>,
    started: BusTime,
    phase: Phase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Rest { pocket: Option<u8> },
    Moving(Move),
    Fault(GenevaFault),
}

#[derive(Debug, Clone)]
pub struct Geneva {
    config: GenevaConfig,
    mode: Mode,
    run: bool,
    reverse: bool,
    wanted: Option<u8>,
    /// When the motor was last switched off, and when the direction last
    /// changed; both count from the first step after a start.
    stopped: Option<BusTime>,
    turned: Option<BusTime>,
    /// What the inputs show, and since when: the code at an index, `None`
    /// between two.
    shown: Option<(Option<u8>, BusTime)>,
    /// Since when the index has been off while the motor runs.
    off_since: Option<BusTime>,
    failed_after: Option<BusDuration>,
    last_move: Option<BusDuration>,
}

impl Geneva {
    pub fn new(config: GenevaConfig) -> Self {
        Geneva {
            config,
            mode: Mode::Rest { pocket: None },
            run: false,
            reverse: false,
            wanted: None,
            stopped: None,
            turned: None,
            shown: None,
            off_since: None,
            failed_after: None,
            last_move: None,
        }
    }

    /// Switch both outputs off now, as "All off" does; the state follows at
    /// the next step through [`GenevaCommand::Stop`].
    pub fn clear_output(&mut self) {
        if self.run {
            self.run = false;
            self.stopped = None;
        }
        if self.reverse {
            self.reverse = false;
            self.turned = None;
        }
    }

    pub fn state(&self) -> GenevaState {
        match self.mode {
            Mode::Rest { pocket: None } => GenevaState::Unknown,
            Mode::Rest { pocket: Some(_) } => GenevaState::AtPosition,
            Mode::Moving(_) => GenevaState::Moving,
            Mode::Fault(_) => GenevaState::Fault,
        }
    }

    /// The pocket after `from`, forward or backward.
    fn after(&self, from: u8, backward: bool) -> u8 {
        let count = self.config.codes.count();
        let up = (self.config.forward == GenevaCount::Up) != backward;
        match (up, from) {
            (true, p) if p >= count => 1,
            (true, p) => p + 1,
            (false, p) if p <= 1 => count,
            (false, p) => p - 1,
        }
    }

    /// Whether the way to `to` is shorter backward, if that may be asked.
    fn backward(&self, from: u8, to: u8) -> bool {
        if !self.config.reverse.is_some_and(|r| r.shortest) {
            return false;
        }
        let count = self.config.codes.count();
        let mut forward = 0;
        let mut at = from;
        while at != to && forward < count {
            at = self.after(at, false);
            forward += 1;
        }
        count - forward < forward
    }

    fn stop_motor(&mut self, now: BusTime) {
        if self.run {
            self.run = false;
            self.stopped = Some(now);
        }
    }

    /// At rest, with what the inputs show still to be seen.
    fn rest(&mut self, now: BusTime) {
        self.stop_motor(now);
        self.mode = Mode::Rest { pocket: None };
        self.shown = None;
    }

    fn fail(&mut self, now: BusTime, cause: GenevaFault) {
        self.stop_motor(now);
        self.failed_after = match self.mode {
            Mode::Moving(m) => Some(now.since(m.started)),
            _ => None,
        };
        self.mode = Mode::Fault(cause);
        self.shown = None;
    }

    fn go(&mut self, now: BusTime, wanted: u8) {
        let at = match self.mode {
            Mode::Rest { pocket } => pocket,
            _ => None,
        };
        self.wanted = Some(wanted);
        if at == Some(wanted) {
            return;
        }
        let backward = at.is_some_and(|at| self.backward(at, wanted));
        self.mode = Mode::Moving(Move {
            wanted,
            backward,
            next: at.map(|at| self.after(at, backward)),
            started: now,
            phase: Phase::Turning,
        });
    }

    pub fn step(
        &mut self,
        now: BusTime,
        inputs: GenevaInputs,
        command: Option<GenevaCommand>,
    ) -> GenevaStep {
        use GenevaCommand as C;
        self.stopped.get_or_insert(now);
        self.turned.get_or_insert(now);

        let mut rejected = false;
        match command {
            None => {}
            Some(command) if self.state().refusal(command).is_some() => rejected = true,
            Some(C::Go(v)) => match pocket_of(v, self.config.codes.count()) {
                Some(wanted) => self.go(now, wanted),
                None => rejected = true,
            },
            Some(C::Stop) => {
                self.wanted = None;
                if matches!(self.mode, Mode::Moving(_)) {
                    self.rest(now);
                }
            }
            Some(C::Reset) => {
                self.wanted = None;
                self.rest(now);
            }
        }

        let valid = inputs.valid && !inputs.bus_lost;
        match self.mode {
            Mode::Moving(_) if !valid => self.fail(now, GenevaFault::IoInvalid),
            Mode::Moving(m) => self.follow(now, m, inputs),
            // Nothing is judged at rest without its inputs, and nothing is
            // known either.
            Mode::Rest { .. } if !valid => {
                self.mode = Mode::Rest { pocket: None };
                self.shown = None;
            }
            Mode::Rest { pocket } => self.watch(now, pocket, inputs),
            Mode::Fault(_) => {}
        }

        if inputs.bus_lost {
            self.stop_motor(now);
            if self.reverse {
                self.reverse = false;
                self.turned = Some(now);
            }
        } else {
            self.turn(now);
        }
        GenevaStep {
            run: self.run,
            reverse: self.reverse,
            command_rejected: rejected,
        }
    }

    /// Change the direction while the motor is off, and start the motor when
    /// the direction is right. At rest the direction's output is off.
    fn turn(&mut self, now: BusTime) {
        let starting = match self.mode {
            Mode::Moving(m) if m.phase == Phase::Turning => Some(m),
            _ => None,
        };
        let backward = match self.mode {
            Mode::Moving(m) => m.backward,
            _ => false,
        };
        let wait = self.config.reverse.map_or(BusDuration::ZERO, |r| r.wait);
        let over = |since: Option<BusTime>| since.is_none_or(|t| now.since(t) >= wait);
        if !self.run && self.reverse != backward && over(self.stopped) {
            self.reverse = backward;
            self.turned = Some(now);
        }
        let Some(m) = starting else { return };
        if self.reverse == backward && over(self.turned) {
            self.run = true;
            self.off_since = None;
            let phase = Phase::Running {
                since: now,
                first: true,
                left: false,
            };
            self.mode = Mode::Moving(Move { phase, ..m });
        }
    }

    /// One step of a move, with valid inputs.
    fn follow(&mut self, now: BusTime, m: Move, inputs: GenevaInputs) {
        match m.phase {
            Phase::Turning => {}
            Phase::Running { since, first, left } => {
                let off = if inputs.index {
                    if left {
                        self.at_index(now, m, inputs.code);
                        return;
                    }
                    self.off_since = None;
                    false
                } else {
                    now.since(*self.off_since.get_or_insert(now)) >= self.config.input_filter
                };
                let left = left || off;
                let spent = now.since(since);
                let stuck = first && !left && self.config.leave.is_some_and(|l| spent >= l);
                if stuck || spent >= self.config.step_timeout {
                    self.fail(now, GenevaFault::MoveTimeout);
                    return;
                }
                let phase = Phase::Running { since, first, left };
                self.mode = Mode::Moving(Move { phase, ..m });
            }
            Phase::Stopping => match self.steady(now, inputs) {
                Some(Some(code)) => match self.config.codes.pocket(code) {
                    Some(pocket) if pocket == m.wanted => {
                        self.last_move = Some(now.since(m.started));
                        self.mode = Mode::Rest {
                            pocket: Some(pocket),
                        };
                    }
                    Some(_) => self.fail(now, GenevaFault::WrongPosition),
                    None => self.fail(now, GenevaFault::NoPosition),
                },
                Some(None) => self.fail(now, GenevaFault::Overran),
                // Inputs that never come to rest.
                None if self.long_stopped(now) => self.fail(now, GenevaFault::MoveTimeout),
                None => {}
            },
        }
    }

    /// The index came on with the motor running.
    fn at_index(&mut self, now: BusTime, m: Move, code: u8) {
        let Some(pocket) = self.config.codes.pocket(code) else {
            self.fail(now, GenevaFault::NoPosition);
            return;
        };
        if m.next.is_some_and(|next| next != pocket) {
            self.fail(now, GenevaFault::WrongPosition);
            return;
        }
        let phase = if pocket == m.wanted {
            self.stop_motor(now);
            // This cycle counts: the index is on now.
            self.shown = Some((Some(code), now));
            Phase::Stopping
        } else {
            Phase::Running {
                since: now,
                first: false,
                left: false,
            }
        };
        self.mode = Mode::Moving(Move {
            next: Some(self.after(pocket, m.backward)),
            phase,
            ..m
        });
    }

    /// What the inputs have shown for the filter: `Some(Some(code))` at an
    /// index, `Some(None)` between two, `None` while they change.
    fn steady(&mut self, now: BusTime, inputs: GenevaInputs) -> Option<Option<u8>> {
        let shows = inputs.index.then_some(inputs.code);
        let since = match self.shown {
            Some((same, since)) if same == shows => since,
            _ => {
                self.shown = Some((shows, now));
                now
            }
        };
        (now.since(since) >= self.config.input_filter).then_some(shows)
    }

    /// The motor has been off for as long as a pocket may take.
    fn long_stopped(&self, now: BusTime) -> bool {
        self.stopped
            .is_none_or(|t| now.since(t) >= self.config.step_timeout)
    }

    /// One step at rest, with valid inputs.
    fn watch(&mut self, now: BusTime, pocket: Option<u8>, inputs: GenevaInputs) {
        let Some(shows) = self.steady(now, inputs) else {
            return;
        };
        let found = shows.map(|code| self.config.codes.pocket(code));
        match (pocket, found) {
            (Some(at), Some(Some(now_at))) if at == now_at => {}
            // Past an index soon after the motor was switched off: it did
            // not stop.
            (Some(_), _) if !self.long_stopped(now) => self.fail(now, GenevaFault::Overran),
            (Some(_), _) => self.fail(now, GenevaFault::PositionLost),
            (None, Some(None)) => self.fail(now, GenevaFault::NoPosition),
            (None, Some(at)) => self.mode = Mode::Rest { pocket: at },
            (None, None) => {}
        }
    }

    pub fn status(&self, now: BusTime) -> GenevaStatus {
        GenevaStatus {
            state: self.state(),
            fault: match self.mode {
                Mode::Fault(cause) => Some(cause),
                _ => None,
            },
            run: self.run,
            reverse: self.reverse,
            pocket: match self.mode {
                Mode::Rest { pocket } => pocket,
                _ => None,
            },
            wanted: self.wanted,
            pockets: self.config.codes.count(),
            elapsed: match self.mode {
                Mode::Moving(m) => Some(now.since(m.started)),
                Mode::Fault(_) => self.failed_after,
                Mode::Rest { .. } => None,
            },
            last_move: self.last_move,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // test helpers

    use GenevaCommand as C;
    use GenevaFault as F;
    use GenevaState as S;

    use super::*;

    const fn dur(ms: u64) -> BusDuration {
        BusDuration::from_millis(ms)
    }

    fn config(reverse: Option<bool>) -> GenevaConfig {
        GenevaConfig {
            codes: PocketCodes::new(&[1, 2, 3, 4, 5, 6]).unwrap(),
            forward: GenevaCount::Up,
            reverse: reverse.map(|shortest| GenevaReverse {
                wait: dur(200),
                shortest,
            }),
            step_timeout: dur(1500),
            leave: Some(dur(400)),
            input_filter: dur(30),
        }
    }

    const TURN: i64 = 1000;

    /// The mechanism: one turn of the input is `TURN` ms of the motor, the
    /// index is on for 50 ms either side of rest, and the pocket changes in
    /// the middle of a turn.
    struct Rig {
        m: Geneva,
        /// Where the input is, in ms of the motor from pocket 1.
        at: i64,
        pockets: i64,
        /// The motor turns, whatever the output says.
        welded: bool,
        dead: bool,
        no_reverse: bool,
        /// The index or a code bit is stuck here.
        index: Option<bool>,
        code: Option<u8>,
        valid: bool,
        bus_lost: bool,
        now: u64,
        last: GenevaStep,
        /// The largest number of cycles the motor ran past an index's edge
        /// is seen from these.
        starts: u32,
    }

    impl Rig {
        fn new(config: GenevaConfig, pocket: i64) -> Rig {
            let off = GenevaStep {
                run: false,
                reverse: false,
                command_rejected: false,
            };
            let mut r = Rig {
                m: Geneva::new(config),
                at: (pocket - 1) * TURN,
                pockets: i64::from(config.codes.count()),
                welded: false,
                dead: false,
                no_reverse: false,
                index: None,
                code: None,
                valid: true,
                bus_lost: false,
                now: 0,
                last: off,
                starts: 0,
            };
            r.run(100);
            r
        }

        fn pocket(&self) -> u8 {
            let turns = (self.at + TURN / 2).div_euclid(TURN);
            u8::try_from(turns.rem_euclid(self.pockets) + 1).unwrap()
        }

        fn on_index(&self) -> bool {
            let off = self.at.rem_euclid(TURN);
            off <= 50 || off >= TURN - 50
        }

        fn step(&mut self, command: Option<C>) {
            let way = if self.last.reverse && !self.no_reverse {
                -1
            } else {
                1
            };
            if (self.last.run || self.welded) && !self.dead {
                self.at += 10 * way;
            }
            let index = self.index.unwrap_or(self.on_index());
            // Between pockets the sensors show nothing a pocket has.
            let code = if self.on_index() { self.pocket() } else { 7 };
            let was = self.last.run;
            self.last = self.m.step(
                BusTime(dur(self.now).as_nanos()),
                GenevaInputs {
                    index,
                    code: self.code.unwrap_or(code),
                    valid: self.valid && !self.bus_lost,
                    bus_lost: self.bus_lost,
                },
                command,
            );
            self.starts += u32::from(self.last.run && !was);
            self.now += 10;
        }

        fn run(&mut self, ms: u64) {
            for _ in 0..ms / 10 {
                self.step(None);
            }
        }

        fn status(&self) -> GenevaStatus {
            self.m.status(BusTime(dur(self.now - 10).as_nanos()))
        }

        /// Until it is no longer moving, for at most 20 s.
        fn settle(&mut self) {
            for _ in 0..2000 {
                if self.m.state() != S::Moving {
                    return;
                }
                self.step(None);
            }
            panic!("still moving: {:?}", self.status());
        }

        fn go(&mut self, pocket: u8) -> GenevaStatus {
            self.step(Some(C::Go(f32::from(pocket))));
            self.settle();
            self.status()
        }

        fn failed(&self, fault: F) {
            let s = self.status();
            assert_eq!((s.state, s.fault), (S::Fault, Some(fault)));
            assert!(!self.last.run, "the motor is off in a fault");
            assert_eq!(s.pocket, None);
        }
    }

    #[test]
    fn codes_are_two_or_more_and_each_once() {
        assert!(PocketCodes::new(&[1]).is_none());
        assert!(PocketCodes::new(&[1, 2, 1]).is_none());
        assert!(PocketCodes::new(&[0; MAX_POCKETS + 1]).is_none());
        let codes = PocketCodes::new(&[5, 0, 3]).unwrap();
        assert_eq!(codes.count(), 3);
        let of = |c| codes.pocket(c);
        assert_eq!(
            [of(5), of(0), of(3), of(1)],
            [Some(1), Some(2), Some(3), None]
        );
    }

    #[test]
    fn at_the_start_it_is_what_the_inputs_show() {
        let r = Rig::new(config(None), 4);
        assert_eq!(
            (r.status().state, r.status().pocket),
            (S::AtPosition, Some(4))
        );
        assert_eq!(r.status().wanted, None);
        let mut r = Rig::new(config(None), 1);
        r.m = Geneva::new(config(None));
        r.at = 300;
        r.run(500);
        assert_eq!((r.status().state, r.status().pocket), (S::Unknown, None));
        // An index with a code that is no pocket's.
        let mut r = Rig::new(config(None), 1);
        r.m = Geneva::new(config(None));
        r.code = Some(7);
        r.run(20);
        assert_eq!(r.m.state(), S::Unknown, "within the filter");
        r.run(30);
        r.failed(F::NoPosition);
    }

    #[test]
    fn every_pocket_from_every_pocket() {
        for (reverse, longest) in [(None, 5), (Some(false), 5), (Some(true), 3)] {
            for from in 1..=6u8 {
                for to in 1..=6u8 {
                    let mut r = Rig::new(config(reverse), i64::from(from));
                    let began = r.at;
                    let s = r.go(to);
                    let what = format!("{reverse:?}: {from} to {to}: {s:?}");
                    assert_eq!((s.state, s.pocket), (S::AtPosition, Some(to)), "{what}");
                    assert_eq!((r.pocket(), s.wanted), (to, Some(to)), "{what}");
                    let turns = (r.at - began).abs() / TURN;
                    assert!(turns <= longest, "{what}: {turns} turns");
                    assert_eq!(r.starts, u32::from(from != to), "{what}");
                    r.run(3000);
                    assert_eq!(r.status().pocket, Some(to), "{what}");
                    assert!(!r.last.reverse, "the direction's output rests off");
                }
            }
        }
    }

    /// The motor goes off in the cycle in which the wanted index comes on,
    /// and not at one before it.
    #[test]
    fn the_motor_is_off_in_the_cycle_of_the_index() {
        let mut r = Rig::new(config(None), 1);
        r.step(Some(C::Go(3.0)));
        assert!(r.last.run, "in the cycle of the command");
        while r.last.run {
            r.step(None);
        }
        // The first cycle at which the index of pocket 3 is on.
        assert_eq!(r.at, 2 * TURN - 50);
        assert_eq!(r.m.state(), S::Moving, "until it has stayed there");
        r.run(30);
        assert_eq!(r.status().pocket, Some(3));
        assert!(r.status().last_move.unwrap() > dur(1900));
    }

    #[test]
    fn numbers_may_go_down_forward() {
        let down = GenevaConfig {
            forward: GenevaCount::Down,
            // The codes met going forward from pocket 1.
            codes: PocketCodes::new(&[1, 6, 5, 4, 3, 2]).unwrap(),
            ..config(None)
        };
        // Forward from code 1 comes code 2, which is pocket 6.
        let mut r = Rig::new(down, 1);
        let s = r.go(6);
        assert_eq!((s.state, s.pocket), (S::AtPosition, Some(6)));
        assert_eq!(r.at, TURN - 50, "one turn");
        // With the count the other way that is the wrong pocket.
        let up = GenevaConfig {
            forward: GenevaCount::Up,
            ..down
        };
        let mut r = Rig::new(up, 1);
        r.go(6);
        r.failed(F::WrongPosition);
    }

    #[test]
    fn the_direction_changes_only_with_the_motor_off_long_enough() {
        let mut r = Rig::new(config(Some(true)), 1);
        r.run(1000);
        r.step(Some(C::Go(6.0)));
        assert_eq!((r.last.run, r.last.reverse), (false, true));
        r.run(190);
        assert!(!r.last.run);
        r.run(10);
        assert!(r.last.run);
        while r.last.run {
            r.step(None);
        }
        assert!(r.last.reverse, "it does not change as the motor stops");
        r.run(190);
        assert!(r.last.reverse);
        r.run(10);
        assert!(!r.last.reverse);
        assert_eq!(r.status().pocket, Some(6));
        // Forward at once waits for the direction to have rested.
        r.step(Some(C::Go(1.0)));
        assert!(!r.last.run);
        r.settle();
        assert_eq!(r.status().pocket, Some(1));
    }

    #[test]
    fn a_stop_in_a_move_is_unknown_and_go_recovers() {
        for reverse in [None, Some(true)] {
            let mut r = Rig::new(config(reverse), 2);
            r.step(Some(C::Go(3.0)));
            r.run(700);
            r.step(Some(C::Stop));
            assert!(!r.last.run, "in the cycle of the command");
            r.run(2000);
            let s = r.status();
            assert_eq!((s.state, s.pocket, s.wanted), (S::Unknown, None, None));
            // Forward to the next index, which tells it where it is.
            let s = r.go(2);
            assert_eq!((s.state, s.pocket), (S::AtPosition, Some(2)));
            assert_eq!(r.pocket(), 2);
        }
    }

    #[test]
    fn what_is_refused() {
        let mut r = Rig::new(config(None), 1);
        for v in [2.5, 0.0, 7.0, -1.0, f32::NAN, f32::INFINITY] {
            r.step(Some(C::Go(v)));
            assert!(r.last.command_rejected, "{v}");
            assert_eq!(r.m.state(), S::AtPosition, "{v}");
        }
        r.step(Some(C::Reset));
        assert!(r.last.command_rejected);
        r.step(Some(C::Go(3.0)));
        for c in [C::Go(5.0), C::Reset] {
            r.step(Some(c));
            assert!(r.last.command_rejected, "{c:?} in a move");
        }
        assert_eq!(r.status().wanted, Some(3));
        r.dead = true;
        r.settle();
        for c in [C::Go(5.0), C::Stop] {
            r.step(Some(c));
            assert!(r.last.command_rejected, "{c:?} in a fault");
        }
        r.step(Some(C::Reset));
        assert!(!r.last.command_rejected);
        assert_eq!(r.m.state(), S::Unknown);
    }

    #[test]
    fn a_motor_that_does_not_turn_times_out() {
        let mut r = Rig::new(config(None), 1);
        r.dead = true;
        r.step(Some(C::Go(2.0)));
        r.run(390);
        assert_eq!(r.m.state(), S::Moving);
        r.run(10);
        r.failed(F::MoveTimeout);
        assert_eq!(r.status().elapsed, Some(dur(400)));
        // It stops turning between two pockets, or without a `leave` limit.
        let without = GenevaConfig {
            leave: None,
            ..config(None)
        };
        for stops_after in [0, 500] {
            let mut r = Rig::new(without, 1);
            r.step(Some(C::Go(3.0)));
            r.run(stops_after);
            r.dead = true;
            r.run(1490 - stops_after);
            assert_eq!(r.m.state(), S::Moving);
            r.run(10);
            r.failed(F::MoveTimeout);
        }
    }

    /// Each pocket has the whole time.
    #[test]
    fn the_time_out_is_for_one_pocket() {
        let mut r = Rig::new(config(None), 1);
        assert_eq!(r.go(6).pocket, Some(6));
        assert!(r.status().last_move.unwrap() > dur(3 * 1500));
    }

    #[test]
    fn a_dead_index_times_out_and_a_stuck_one_too() {
        let mut r = Rig::new(config(None), 1);
        r.step(Some(C::Go(2.0)));
        r.run(300);
        r.index = Some(false);
        r.settle();
        r.failed(F::MoveTimeout);
        let mut r = Rig::new(config(None), 1);
        r.index = Some(true);
        r.go(2);
        r.failed(F::MoveTimeout);
    }

    #[test]
    fn a_code_that_is_not_the_next_pockets_is_a_fault() {
        for (code, fault) in [(5, F::WrongPosition), (0, F::NoPosition)] {
            let mut r = Rig::new(config(None), 1);
            r.step(Some(C::Go(5.0)));
            r.run(500);
            r.code = Some(code);
            r.settle();
            r.failed(fault);
        }
        // A direction that does not change is seen at the first index.
        let mut r = Rig::new(config(Some(true)), 1);
        r.no_reverse = true;
        r.go(5);
        r.failed(F::WrongPosition);
        assert_eq!(r.pocket(), 2);
    }

    /// A welded relay: past the index it was switched off at.
    #[test]
    fn a_motor_that_runs_on_overran() {
        let mut r = Rig::new(config(None), 1);
        r.step(Some(C::Go(2.0)));
        r.run(500);
        r.welded = true;
        r.run(1000);
        r.failed(F::Overran);
        // Also after Stop, when it passes the next index.
        let mut r = Rig::new(config(None), 1);
        r.step(Some(C::Go(4.0)));
        r.run(500);
        r.welded = true;
        r.step(Some(C::Stop));
        r.run(800);
        r.failed(F::Overran);
    }

    #[test]
    fn a_pocket_that_is_lost_at_rest_is_a_fault_after_the_filter() {
        let changes: [fn(&mut Rig); 3] = [
            |r| r.index = Some(false),
            |r| r.code = Some(3),
            |r| r.code = Some(7),
        ];
        for change in changes {
            let mut r = Rig::new(config(None), 2);
            r.run(3000);
            change(&mut r);
            r.run(30);
            assert_eq!(r.status().pocket, Some(2), "within the filter");
            (r.index, r.code) = (None, None);
            r.run(100);
            change(&mut r);
            r.run(40);
            r.failed(F::PositionLost);
            // Reset, and it is what the inputs show.
            (r.index, r.code) = (None, None);
            r.step(Some(C::Reset));
            r.run(50);
            assert_eq!(r.status().pocket, Some(2));
        }
    }

    #[test]
    fn invalid_inputs_fault_a_move_and_are_unknown_at_rest() {
        let mut r = Rig::new(config(None), 1);
        r.valid = false;
        r.step(None);
        assert_eq!((r.status().state, r.status().pocket), (S::Unknown, None));
        // A Go in that cycle never runs the motor.
        r.step(Some(C::Go(2.0)));
        r.failed(F::IoInvalid);
        assert_eq!(r.starts, 0);
        r.valid = true;
        r.step(Some(C::Reset));
        r.run(50);
        assert_eq!(r.status().pocket, Some(1));
        r.step(Some(C::Go(3.0)));
        r.run(500);
        r.valid = false;
        r.step(None);
        r.failed(F::IoInvalid);
    }

    #[test]
    fn a_lost_bus_and_all_off_switch_both_outputs_off() {
        let moving = || {
            let mut r = Rig::new(config(Some(true)), 1);
            r.run(1000);
            r.step(Some(C::Go(6.0)));
            r.run(600);
            assert_eq!((r.last.run, r.last.reverse), (true, true));
            r
        };
        let mut r = moving();
        r.bus_lost = true;
        r.step(None);
        r.failed(F::IoInvalid);
        assert!(!r.last.reverse);
        r.bus_lost = false;
        r.run(3000);
        assert_eq!((r.last.run, r.last.reverse), (false, false));

        let mut r = moving();
        r.m.clear_output();
        r.step(Some(C::Stop));
        assert_eq!((r.last.run, r.last.reverse), (false, false));
        assert_eq!(r.m.state(), S::Unknown);
        // The direction has only just changed: the motor waits for it.
        r.step(Some(C::Go(3.0)));
        r.run(180);
        assert!(!r.last.run);
        r.run(10);
        assert!(r.last.run);
    }

    /// Contacts that bounce at an index are one index.
    #[test]
    fn a_bounce_is_not_counted_twice() {
        let mut r = Rig::new(config(None), 1);
        r.step(Some(C::Go(4.0)));
        while r.m.state() == S::Moving {
            // Off again for 20 ms after each edge.
            let into = (r.at + 60).rem_euclid(TURN);
            r.index = matches!(into, 20..=30).then_some(false);
            r.step(None);
        }
        assert_eq!(r.status().pocket, Some(4));
        assert_eq!(r.pocket(), 4);
    }
}
