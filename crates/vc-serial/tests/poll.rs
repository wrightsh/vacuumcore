//! A port with the Modbus master, against the scripted terminal with
//! scripted instruments on its line. A cycle is 10 ms, and the terminal
//! answers after 4 of them, as on the bench.

mod common;

use assert_no_alloc::{AllocDisabler, assert_no_alloc, violation_count};
use common::{Terminal, at};
use vc_device::BusDuration;
use vc_serial::rtu::{Function, crc};
use vc_serial::{Instrument, Link, Master, Output, PollError, Port, Read, Timing, Write};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const fn ms(ms: u64) -> BusDuration {
    BusDuration::from_millis(ms)
}

const WRITING_ON: Write = Write {
    register: 0,
    value: 0x0001,
};
const RAM_MODE: Write = Write {
    register: 0,
    value: 0x0401,
};
const PV: u16 = 0x2000;
const SP: u16 = 0x2103;
const COMMAND: u16 = 0;
const RUN: u16 = 0x0100;
const STOP: u16 = 0x0101;

/// The shape of an E5CC: two set-up writes, one read of 5, and a setpoint
/// and run or stop as outputs 0 and 1.
fn controller(address: u8) -> Instrument {
    let output = |register| Output {
        register,
        refresh: ms(5000),
    };
    Instrument {
        address,
        setup: vec![WRITING_ON, RAM_MODE],
        reads: vec![Read {
            function: Function::HoldingRegisters,
            register: PV,
            count: 5,
            every: ms(100),
        }],
        outputs: vec![output(SP), output(COMMAND)],
        floats: Vec::new(),
        stale: ms(1000),
    }
}

/// An instrument on the line: it refuses writes until it is told to take
/// them, and forgets that when it loses power.
struct Slave {
    address: u8,
    powered: bool,
    writing: bool,
    pv: u16,
    /// Every write it took, with the cycle.
    writes: Vec<(u64, u16, u16)>,
    refused: u32,
    /// Requests for it, whether it answered or not.
    asked: u32,
    /// Answer number `n` is spoiled so, while `spoil` says so.
    spoil: fn(u32, &mut Vec<u8>),
}

impl Slave {
    fn new(address: u8) -> Self {
        Self {
            address,
            powered: true,
            writing: false,
            pv: 250,
            writes: Vec::new(),
            refused: 0,
            asked: 0,
            spoil: |_, _| {},
        }
    }

    fn answer(&mut self, cycle: u64, request: &[u8]) -> Option<Vec<u8>> {
        assert_eq!(crc(request), 0, "a bad request: {request:02x?}");
        if request[0] != self.address {
            return None;
        }
        self.asked += 1;
        if !self.powered {
            return None;
        }
        let word = |n: usize| u16::from_be_bytes([request[n], request[n + 1]]);
        let (register, value) = (word(2), word(4));
        let mut answer = match request[1] {
            3 => {
                let mut answer = vec![self.address, 3, (value * 2) as u8];
                for n in 0..value {
                    answer.extend((self.pv + n).to_be_bytes());
                }
                answer
            }
            6 => {
                if (register, value) == (WRITING_ON.register, WRITING_ON.value) {
                    self.writing = true;
                }
                if self.writing {
                    self.writes.push((cycle, register, value));
                    request[..6].to_vec()
                } else {
                    self.refused += 1;
                    vec![self.address, 0x86, 4]
                }
            }
            other => panic!("function {other}"),
        };
        answer.extend(crc(&answer).to_le_bytes());
        (self.spoil)(self.asked, &mut answer);
        Some(answer)
    }

    fn values(&self) -> Vec<(u16, u16)> {
        self.writes.iter().map(|(_, r, v)| (*r, *v)).collect()
    }
}

struct Rig {
    port: Port,
    terminal: Terminal,
    slaves: Vec<Slave>,
    cycle: u64,
    /// Bytes of `terminal.sent` already looked at.
    seen: usize,
    /// When the bytes of an answer reach the terminal.
    line: Vec<(u64, Vec<u8>)>,
    /// Cycles from a request on the wire to the start of its answer, and
    /// between pieces of `piece` bytes of it.
    wait: u64,
    piece: usize,
}

impl Rig {
    fn new(instruments: Vec<Instrument>) -> Self {
        let slaves = instruments.iter().map(|i| Slave::new(i.address)).collect();
        Self {
            port: Port::new(
                Master::new(instruments, Timing::default()).expect("a list that can be polled"),
            ),
            terminal: Terminal::new(4),
            slaves,
            cycle: 0,
            seen: 0,
            line: Vec::new(),
            wait: 4,
            piece: 64,
        }
    }

    fn step(&mut self) {
        self.cycle += 1;
        let now = at(self.cycle);
        let (status, data) = (self.terminal.status, self.terminal.data);
        assert_no_alloc(|| {
            self.port.receive(now, status, &data);
            self.port.send(now);
        });
        let handshake = self.port.handshake();
        self.terminal.cycle(handshake.control(), handshake.data());
        while let Some(request) = self.terminal.sent.get(self.seen..self.seen + 8) {
            self.seen += 8;
            for slave in &mut self.slaves {
                if let Some(answer) = slave.answer(self.cycle, request) {
                    for (n, piece) in answer.chunks(self.piece).enumerate() {
                        let when = self.cycle + self.wait * (1 + n as u64);
                        self.line.push((when, piece.to_vec()));
                    }
                }
            }
        }
        for (when, bytes) in &self.line {
            if *when == self.cycle {
                self.terminal.line.extend(bytes);
            }
        }
        self.line.retain(|(when, _)| *when > self.cycle);
    }

    fn run(&mut self, cycles: u64) {
        for _ in 0..cycles {
            self.step();
        }
    }

    fn set(&mut self, instrument: usize, setpoint: u16, command: u16) {
        self.port.master.set_output(instrument, 0, setpoint);
        self.port.master.set_output(instrument, 1, command);
    }

    fn fresh(&self, instrument: usize) -> bool {
        self.port.master.is_fresh(at(self.cycle), instrument, 0)
    }

    fn link(&self, instrument: usize) -> Link {
        self.port.master.status(instrument).link
    }
}

#[test]
fn set_up_then_outputs_then_reads() {
    let mut rig = Rig::new(vec![controller(1)]);
    rig.set(0, 800, STOP);
    assert_eq!(rig.link(0), Link::Starting);
    assert!(!rig.fresh(0));
    rig.run(100);
    assert_eq!(
        rig.slaves[0].values(),
        [(0, 0x0001), (0, 0x0401), (SP, 800), (COMMAND, STOP)]
    );
    assert!(rig.fresh(0));
    assert_eq!(rig.port.master.values(0, 0), [250, 251, 252, 253, 254]);
    let status = rig.port.master.status(0);
    assert_eq!(status.link, Link::Answering);
    assert_eq!((status.timeouts, status.malformed), (0, 0));
    assert_eq!(status.exceptions, [0; 5]);

    // A new value reaches the device within a round.
    rig.slaves[0].pv = 300;
    rig.run(25);
    assert_eq!(rig.port.master.values(0, 0)[0], 300);
    // Reads come at their period or as fast as the line allows.
    let round = rig.port.master.status(0).round;
    assert!((ms(90)..=ms(130)).contains(&round), "{round:?}");
}

#[test]
fn nothing_is_written_that_nobody_gave() {
    let mut rig = Rig::new(vec![controller(1)]);
    rig.run(200);
    assert_eq!(rig.slaves[0].values(), [(0, 0x0001), (0, 0x0401)]);
    assert!(rig.fresh(0));
}

#[test]
fn an_output_is_written_on_a_change_and_at_its_refresh() {
    let mut rig = Rig::new(vec![controller(1)]);
    rig.set(0, 800, RUN);
    rig.run(100);
    rig.slaves[0].writes.clear();
    rig.run(300);
    assert_eq!(rig.slaves[0].values(), []);
    let changed = rig.cycle;
    rig.set(0, 900, RUN);
    rig.run(50);
    let writes = &rig.slaves[0].writes;
    assert_eq!(rig.slaves[0].values(), [(SP, 900)]);
    assert!(
        writes[0].0 - changed <= 20,
        "after {}",
        writes[0].0 - changed
    );
    rig.run(1000);
    let refreshed = rig.slaves[0].values();
    let of = |value| refreshed.iter().filter(|w| **w == value).count();
    assert!((2..=3).contains(&of((COMMAND, RUN))), "{refreshed:?}");
    assert!((2..=4).contains(&of((SP, 900))), "{refreshed:?}");
}

#[test]
fn a_ramp_stops_neither_the_reads_nor_a_stop() {
    let mut rig = Rig::new(vec![controller(1)]);
    rig.set(0, 0, RUN);
    rig.run(100);
    for n in 0..1000 {
        rig.set(0, n, RUN);
        rig.step();
        assert!(rig.fresh(0), "stale after {n} cycles of the ramp");
        let round = rig.port.master.status(0).round;
        assert!(round <= ms(300), "{round:?}");
    }
    let stopped = rig.cycle;
    for n in 1000..1100 {
        rig.set(0, n, STOP);
        rig.step();
    }
    let stop = rig.slaves[0]
        .writes
        .iter()
        .find(|w| (w.1, w.2) == (COMMAND, STOP))
        .unwrap();
    assert!(stop.0 - stopped <= 50, "after {} cycles", stop.0 - stopped);
}

#[test]
fn one_lost_answer_is_asked_for_again() {
    let mut rig = Rig::new(vec![controller(1)]);
    rig.run(100);
    let before = rig.port.master.status(0);
    let asked = rig.slaves[0].asked;
    rig.slaves[0].powered = false;
    while rig.slaves[0].asked == asked {
        rig.step();
    }
    rig.slaves[0].powered = true;
    rig.run(100);
    let after = rig.port.master.status(0);
    assert_eq!(after.timeouts - before.timeouts, 1);
    assert_eq!(after.link, Link::Answering);
    assert!(rig.fresh(0));
}

#[test]
fn a_lost_instrument_is_told_everything_when_it_is_back() {
    let mut rig = Rig::new(vec![controller(1)]);
    rig.set(0, 800, RUN);
    rig.run(200);
    rig.slaves[0].powered = false;
    rig.slaves[0].writing = false;
    let cut = rig.cycle;
    while rig.link(0) != Link::Lost {
        rig.step();
        assert!(rig.cycle - cut <= 120, "not lost within 1.2 s");
    }
    rig.run(10);
    assert!(!rig.fresh(0));

    // Once a second, and not twice.
    rig.run(100);
    let asked = rig.slaves[0].asked;
    rig.run(1000);
    let tries = rig.slaves[0].asked - asked;
    assert!((9..=11).contains(&tries), "{tries} tries in 10 s");

    // Told to stop while it was away.
    rig.set(0, 0, STOP);
    rig.slaves[0].writes.clear();
    rig.slaves[0].powered = true;
    rig.run(200);
    assert_eq!(
        rig.slaves[0].values(),
        [(0, 0x0001), (0, 0x0401), (SP, 0), (COMMAND, STOP)]
    );
    assert_eq!(rig.slaves[0].refused, 0);
    assert_eq!(rig.link(0), Link::Answering);
    assert!(rig.fresh(0));
}

#[test]
fn an_instrument_that_forgot_its_set_up_gets_it_again() {
    let mut rig = Rig::new(vec![controller(1)]);
    rig.set(0, 800, RUN);
    rig.run(200);
    // A blink of its power, too short to be lost.
    rig.slaves[0].writing = false;
    rig.slaves[0].writes.clear();
    rig.set(0, 900, RUN);
    rig.run(100);
    assert_eq!(rig.slaves[0].refused, 1);
    assert_eq!(rig.port.master.status(0).exceptions, [0, 0, 0, 1, 0]);
    assert_eq!(rig.slaves[0].values(), [(0, 0x0001), (0, 0x0401)]);
    // The write itself comes at its refresh.
    rig.run(500);
    assert!(rig.slaves[0].values().contains(&(SP, 900)));
    assert_eq!(rig.slaves[0].refused, 1);
}

#[test]
fn one_bad_crc_in_ten_is_counted_and_nothing_goes_stale() {
    let mut rig = Rig::new(vec![controller(1)]);
    rig.set(0, 800, RUN);
    rig.run(100);
    rig.slaves[0].spoil = |n, answer| {
        if n % 10 == 0 {
            answer[4] ^= 0x10;
        }
    };
    for _ in 0..5000 {
        rig.step();
        assert!(rig.fresh(0));
        assert_eq!(rig.port.master.values(0, 0)[0], 250);
    }
    let status = rig.port.master.status(0);
    let expected = rig.slaves[0].asked / 10;
    assert!(expected > 20, "{expected}");
    assert!(status.crc_errors.abs_diff(expected) <= 2, "{status:?}");
    assert_eq!(status.timeouts, 0);
}

#[test]
fn an_answer_in_pieces_is_whole_and_a_cut_one_is_not() {
    let mut rig = Rig::new(vec![controller(1)]);
    rig.piece = 4;
    rig.run(300);
    assert!(rig.fresh(0));
    assert_eq!(rig.port.master.values(0, 0), [250, 251, 252, 253, 254]);
    let status = rig.port.master.status(0);
    assert_eq!((status.malformed, status.timeouts), (0, 0));

    rig.slaves[0].spoil = |_, answer| answer.truncate(7);
    rig.run(200);
    let status = rig.port.master.status(0);
    assert!(status.malformed >= 2, "{status:?}");
    assert_eq!((status.timeouts, status.link), (0, Link::Lost));
    assert!(!rig.fresh(0));
}

/// The longest time between two good reads of `instrument` over `cycles`.
fn longest_round(rig: &mut Rig, instrument: usize, cycles: u64) -> BusDuration {
    let mut longest = BusDuration::ZERO;
    for _ in 0..cycles {
        rig.step();
        longest = longest.max(rig.port.master.status(instrument).round);
    }
    longest
}

#[test]
fn a_lost_instrument_does_not_slow_the_other() {
    let mut rig = Rig::new(vec![controller(1), controller(2)]);
    rig.slaves[1].pv = 700;
    rig.set(0, 800, RUN);
    rig.set(1, 900, RUN);
    rig.run(200);
    assert_eq!(rig.port.master.values(0, 0)[0], 250);
    assert_eq!(rig.port.master.values(1, 0)[0], 700);
    let both = longest_round(&mut rig, 1, 1000);
    rig.slaves[0].powered = false;
    rig.run(200);
    assert_eq!((rig.link(0), rig.link(1)), (Link::Lost, Link::Answering));
    let alone = longest_round(&mut rig, 1, 1000);
    // One try, and its timeout, now and then.
    assert!(alone.0 <= both.0 + ms(250).0, "{both:?}, then {alone:?}");
    assert_eq!(rig.port.master.status(1).timeouts, 0);
}

#[test]
fn an_instrument_that_is_not_there_does_not_hold_up_the_start() {
    let mut rig = Rig::new(vec![controller(1), controller(2)]);
    rig.slaves[0].powered = false;
    rig.set(1, 0, STOP);
    rig.run(200);
    assert_eq!((rig.link(0), rig.link(1)), (Link::Lost, Link::Answering));
    let stop = rig.slaves[1].writes.last().unwrap();
    assert_eq!((stop.1, stop.2), (COMMAND, STOP));
    assert!(stop.0 <= 150, "stopped after {} cycles", stop.0);
}

#[test]
fn a_dead_terminal_loses_everyone_and_a_live_one_brings_them_back() {
    let mut rig = Rig::new(vec![controller(1), controller(2)]);
    rig.run(200);
    rig.terminal.deaf = true;
    rig.run(200);
    assert_eq!((rig.link(0), rig.link(1)), (Link::Lost, Link::Lost));
    assert!(!rig.fresh(0) && !rig.fresh(1));
    assert!(rig.port.handshake().counters().timeouts >= 1);
    rig.terminal.deaf = false;
    // What the terminal had is gone; look for requests from here on.
    rig.seen = rig.terminal.sent.len();
    rig.run(400);
    assert_eq!(rig.link(0), Link::Answering);
    assert_eq!(rig.link(1), Link::Answering);
    assert!(rig.fresh(0) && rig.fresh(1));
}

#[test]
fn a_reset_starts_from_the_set_up() {
    let mut rig = Rig::new(vec![controller(1)]);
    rig.set(0, 800, RUN);
    rig.run(205);
    let polls = rig.port.master.status(0).polls;
    rig.port.reset();
    assert_eq!(rig.link(0), Link::Starting);
    assert!(!rig.fresh(0));
    rig.set(0, 0, STOP);
    rig.slaves[0].writes.clear();
    rig.run(150);
    let writes = rig.slaves[0].values();
    // A request already in the terminal may still have gone out.
    assert!(
        writes.ends_with(&[(0, 0x0001), (0, 0x0401), (SP, 0), (COMMAND, STOP)]),
        "{writes:x?}"
    );
    assert!(rig.fresh(0));
    assert!(rig.port.master.status(0).polls > polls);
}

#[test]
fn a_list_that_cannot_be_polled_is_refused() {
    let problem = |change: fn(&mut Vec<Instrument>)| {
        let mut list = vec![controller(1), controller(2)];
        change(&mut list);
        Master::new(list, Timing::default()).unwrap_err()
    };
    assert_eq!(problem(|l| l[1].address = 1), PollError::AddressTwice(1));
    assert_eq!(problem(|l| l[0].address = 0), PollError::Address(0));
    assert_eq!(problem(|l| l[0].address = 248), PollError::Address(248));
    // An answer longer than the port takes.
    assert_eq!(
        problem(|l| l[0].reads[0].count = 30).to_string(),
        "address 1: a read of 30 values at 0x2000: 1 to 29 fit"
    );
    assert!(matches!(
        problem(|l| l[1].reads[0].count = 0),
        PollError::ReadCount { address: 2, .. }
    ));
    assert!(matches!(
        problem(|l| l[0].reads[0].register = 0xfffe),
        PollError::ReadEnd { address: 1, .. }
    ));
    // A port with nobody on it is only quiet.
    let mut rig = Rig::new(Vec::new());
    rig.run(100);
    assert!(rig.terminal.sent.is_empty());
}

#[test]
fn nothing_allocates() {
    let before = violation_count();
    let mut rig = Rig::new(vec![controller(1), controller(2)]);
    rig.slaves[1].spoil = |n, answer| {
        if n % 7 == 0 {
            answer[1] ^= 1;
        }
    };
    // Polls, writes, refusals, timeouts, a loss, and a return; `step` does
    // the port's part under the check.
    for n in 0..3000u64 {
        rig.slaves[0].powered = !(800..1500).contains(&n);
        if n == 2000 {
            rig.slaves[0].writing = false;
        }
        rig.set(0, (n / 10) as u16, RUN);
        rig.step();
        if n == 2500 {
            assert_no_alloc(|| rig.port.reset());
        }
    }
    let (a, b) = (rig.port.master.status(0), rig.port.master.status(1));
    assert!(a.timeouts > 0 && a.exceptions[3] > 0, "{a:?}");
    assert!(b.malformed > 0, "{b:?}");
    assert_eq!(violation_count(), before, "the port allocated");
}

/// An instrument with several reads goes silent: the others on the line are
/// neither lost nor stale at any time.
#[test]
fn a_silent_instrument_does_not_starve_its_neighbours() {
    let several = |address| {
        let mut i = controller(address);
        for (register, every) in [(0x2407, 1000), (0x2410, 5000)] {
            i.reads.push(Read {
                function: Function::HoldingRegisters,
                register,
                count: 1,
                every: ms(every),
            });
        }
        i
    };
    // Cut at every place in the round.
    for cut in (0..40).map(|n| 400 + n * 3) {
        let mut rig = Rig::new(vec![several(1), several(2)]);
        rig.set(0, 800, RUN);
        rig.set(1, 800, RUN);
        rig.run(cut);
        rig.slaves[0].powered = false;
        for n in 0..300 {
            rig.step();
            assert_eq!(rig.link(1), Link::Answering, "cut {cut}, cycle {n}");
            assert!(rig.fresh(1), "cut {cut}, stale at cycle {n}");
        }
        assert_eq!(rig.link(0), Link::Lost);
    }
}

/// Six instruments ask for more than the line can carry. Their first reads
/// stay fresh, a stop goes out ahead of every refresh, and the refreshes
/// and the other reads get slower but never stop.
#[test]
fn on_a_full_line_the_first_reads_and_news_go_first() {
    let slow = Read {
        function: Function::HoldingRegisters,
        register: 0x2407,
        count: 1,
        every: ms(1000),
    };
    // Its values are fresh for three periods: 45 s.
    let slower = Read {
        register: 0x2410,
        every: ms(15_000),
        ..slow
    };
    let instruments = (1..=6).map(|address| {
        let mut i = controller(address);
        i.reads.extend([slow, slower]);
        i
    });
    let mut rig = Rig::new(instruments.collect());
    for n in 0..6 {
        rig.set(n, 800, RUN);
    }
    // Everything has been read once.
    rig.run(3000);
    for _ in 0..12_000 {
        rig.run(1);
        for n in 0..6 {
            assert!(rig.fresh(n), "{n} at {}", rig.cycle);
            assert!(rig.port.master.is_fresh(at(rig.cycle), n, 2), "{n}");
        }
    }
    for slave in &rig.slaves {
        for register in [SP, COMMAND] {
            let writes = slave.writes.iter().filter(|w| w.1 == register);
            let at: Vec<u64> = writes.map(|w| w.0).collect();
            let longest = at.windows(2).map(|w| w[1] - w[0]).max();
            assert!(longest.is_some_and(|l| l <= 2000), "{longest:?} cycles");
            assert!(at.last().is_some_and(|l| rig.cycle - l <= 2000));
        }
    }
    // A stop, for each instrument and at any point of the round.
    for n in 0..24 {
        rig.run(7 * n as u64 % 60);
        let instrument = n % 6;
        let command = if n / 6 % 2 == 0 { STOP } else { RUN };
        rig.slaves[instrument].writes.clear();
        rig.set(instrument, 800, command);
        rig.run(40);
        let values = rig.slaves[instrument].values();
        assert!(values.contains(&(COMMAND, command)), "{n}: {values:?}");
    }
}
