//! The handshake against a scripted terminal, and against the examples in
//! Beckhoff's "Control and status word".

use std::collections::VecDeque;

use assert_no_alloc::{AllocDisabler, assert_no_alloc, violation_count};
use vc_device::BusTime;
use vc_serial::{CHUNK, Counters, Handshake, SendError};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const NONE: [u8; CHUNK] = [0; CHUNK];

fn at(cycle: u64) -> BusTime {
    BusTime(cycle * 10_000_000)
}

/// The terminal's side: it answers `delay` cycles after it is asked, and
/// `line` is what waits in its receive buffer.
struct Terminal {
    /// Control words and data on their way in, oldest first.
    pipe: VecDeque<(u16, [u8; CHUNK])>,
    control: u16,
    status: u16,
    data: [u8; CHUNK],
    sent: Vec<u8>,
    line: VecDeque<u8>,
    /// Wired back on itself.
    looped: bool,
    deaf: bool,
    inits: u32,
}

impl Terminal {
    fn new(delay: usize) -> Self {
        Self {
            pipe: vec![(0, NONE); delay - 1].into(),
            control: 0,
            status: 0,
            data: NONE,
            sent: Vec::with_capacity(4096),
            line: VecDeque::with_capacity(4096),
            looped: false,
            deaf: false,
            inits: 0,
        }
    }

    fn cycle(&mut self, control: u16, data: &[u8; CHUNK]) {
        self.pipe.push_back((control, *data));
        let Some((control, data)) = self.pipe.pop_front() else {
            return;
        };
        if self.deaf {
            return;
        }
        let before = std::mem::replace(&mut self.control, control);
        if control & 4 != 0 {
            if self.status & 4 == 0 {
                self.inits += 1;
                self.line.clear();
            }
            self.status = 4;
            return;
        }
        if self.status & 4 != 0 {
            self.status = 0;
            return;
        }
        if (control ^ before) & 1 != 0 {
            let bytes = &data[..usize::from(control >> 8)];
            self.sent.extend(bytes);
            if self.looped {
                self.line.extend(bytes);
            }
            self.status ^= 1;
        }
        let taken = (self.status >> 1) & 1 == (control >> 1) & 1;
        if taken && !self.line.is_empty() {
            let n = self.line.len().min(CHUNK);
            for (slot, byte) in self.data.iter_mut().zip(self.line.drain(..n)) {
                *slot = byte;
            }
            self.status = (self.status & 0x00ff) ^ 2 | (n as u16) << 8;
        }
    }
}

struct Rig {
    port: Handshake,
    terminal: Terminal,
    cycle: u64,
    received: Vec<u8>,
}

impl Rig {
    fn new(delay: usize) -> Self {
        Self {
            port: Handshake::new(),
            terminal: Terminal::new(delay),
            cycle: 0,
            received: Vec::with_capacity(4096),
        }
    }

    /// One cycle, sending `bytes` if the port takes them.
    fn step(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        self.cycle += 1;
        let now = at(self.cycle);
        let (status, data) = (self.terminal.status, self.terminal.data);
        if let Some(bytes) = self.port.step(now, status, &data) {
            self.received.extend(bytes);
        }
        let result = self.port.send(now, bytes);
        self.terminal.cycle(self.port.control(), self.port.data());
        result
    }

    fn until_ready(&mut self) {
        for _ in 0..50 {
            if self.port.can_send() {
                return;
            }
            let _ = self.step(&[]);
        }
        panic!("the port did not become ready");
    }
}

#[test]
fn the_words_of_beckhoffs_examples() {
    let mut p = Handshake::new();
    // Initialisation: request, accepted, release, ready.
    assert_eq!(p.step(at(1), 0, &NONE), None);
    assert_eq!(p.control(), 0b0000_0100);
    assert_eq!(p.send(at(1), b"x"), Err(SendError::NotReady));
    p.step(at(2), 0, &NONE);
    assert_eq!(p.control(), 0b0000_0100);
    p.step(at(3), 0b0000_0100, &NONE);
    assert_eq!(p.control(), 0);
    assert!(!p.can_send());
    p.step(at(4), 0b0000_0100, &NONE);
    assert!(!p.can_send());
    p.step(at(5), 0, &NONE);
    assert!(p.can_send());

    // To the terminal: 2 bytes, then 16.
    p.send(at(5), b"ab").unwrap();
    assert_eq!(p.control(), 0x0201);
    assert_eq!(&p.data()[..2], b"ab");
    p.step(at(6), 0, &NONE);
    assert_eq!(p.send(at(6), b"c"), Err(SendError::Busy));
    p.step(at(7), 1, &NONE);
    p.send(at(7), &[7; 16]).unwrap();
    assert_eq!(p.control(), 0x1000);
    p.step(at(8), 0, &NONE);
    assert!(p.can_send());

    // From the terminal: 3 bytes, then 22.
    let mut data = NONE;
    data[..3].copy_from_slice(b"xyz");
    assert_eq!(p.step(at(9), 0x0302, &data), Some(&b"xyz"[..]));
    assert_eq!(p.control() & 0xff, 0b10);
    // The same words again are not new bytes.
    assert_eq!(p.step(at(10), 0x0302, &data), None);
    assert_eq!(p.step(at(11), 0x1600, &data), Some(&data[..]));
    assert_eq!(p.control() & 0xff, 0);
}

#[test]
fn bytes_go_round_a_loop_in_order() {
    // 1 cycle, and the 4 the bench terminal takes.
    for delay in [1, 4] {
        let mut rig = Rig::new(delay);
        rig.terminal.looped = true;
        rig.until_ready();
        let message: Vec<u8> = (0..200).map(|n| n as u8).collect();
        let mut chunks = message.chunks(CHUNK).peekable();
        for _ in 0..200 {
            let next = chunks.peek().copied().unwrap_or(&[]);
            if rig.step(next).is_ok() {
                chunks.next();
            }
        }
        assert_eq!(rig.terminal.sent, message, "delay {delay}");
        assert_eq!(rig.received, message, "delay {delay}");
        let clean = Counters {
            inits: 1,
            ..Counters::default()
        };
        assert_eq!(rig.port.counters(), clean);
        assert_eq!(rig.terminal.inits, 1);
    }
}

#[test]
fn a_send_of_no_bytes_or_too_many_is_refused() {
    let mut rig = Rig::new(1);
    rig.until_ready();
    let before = rig.port.control();
    assert_eq!(rig.port.send(at(99), &[]), Err(SendError::Empty));
    assert_eq!(
        rig.port.send(at(99), &[0; CHUNK + 1]),
        Err(SendError::TooLong)
    );
    assert_eq!(rig.port.control(), before);
    assert!(rig.port.can_send());
    rig.port.send(at(99), &[0; CHUNK]).unwrap();
}

#[test]
fn a_silent_terminal_is_initialised_again() {
    let mut rig = Rig::new(4);
    rig.until_ready();
    rig.terminal.deaf = true;
    rig.step(b"lost").unwrap();
    for _ in 0..99 {
        assert!(rig.step(&[]).is_err());
    }
    assert_eq!(rig.port.counters().timeouts, 0);
    let _ = rig.step(&[]);
    assert_eq!(rig.port.counters().timeouts, 1);
    assert!(!rig.port.can_send());
    // It is asked again and again, and works once it answers.
    for _ in 0..350 {
        let _ = rig.step(&[]);
    }
    assert!(rig.port.counters().timeouts >= 4);
    rig.terminal.deaf = false;
    rig.until_ready();
    assert_eq!(rig.port.counters().inits, 2);
    rig.step(b"ok").unwrap();
    for _ in 0..5 {
        let _ = rig.step(&[]);
    }
    assert!(rig.terminal.sent.ends_with(b"ok"));
}

#[test]
fn a_reset_drops_a_send_and_starts_clean() {
    let mut rig = Rig::new(4);
    rig.until_ready();
    // Both toggles on at the time of the reset.
    rig.terminal.line.extend(b"in");
    rig.step(b"out").unwrap();
    for _ in 0..12 {
        let _ = rig.step(&[]);
    }
    assert_eq!(rig.received, b"in");
    rig.step(b"never").unwrap();
    rig.port.reset();
    assert!(!rig.port.can_send());
    assert_eq!(rig.port.control(), 0);
    rig.until_ready();
    assert_eq!(rig.terminal.inits, 2);
    assert_eq!(rig.port.counters().timeouts, 0);

    rig.received.clear();
    rig.terminal.line.extend(b"again");
    rig.step(b"more").unwrap();
    for _ in 0..12 {
        let _ = rig.step(&[]);
    }
    assert_eq!(rig.received, b"again");
    assert!(rig.terminal.sent.ends_with(b"more"));
}

#[test]
fn an_old_init_accepted_is_not_taken_for_a_new_one() {
    let mut p = Handshake::new();
    for cycle in 1..5 {
        p.step(at(cycle), 0b100, &NONE);
        assert_eq!(p.control(), 0);
    }
    p.step(at(5), 0, &NONE);
    assert_eq!(p.control(), 0b100);
}

#[test]
fn error_bits_are_counted_when_they_come_on() {
    let mut rig = Rig::new(1);
    rig.until_ready();
    for (cycle, status) in [
        0b0001_0000, // parity
        0b0001_0000, // still
        0b0011_0000, // and framing
        0,
        0b0101_0000, // parity again, and overrun
        0b0000_1000, // buffer full
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(rig.port.step(at(100 + cycle as u64), status, &NONE), None);
    }
    let expected = Counters {
        inits: 1,
        parity: 2,
        framing: 1,
        overrun: 1,
        buffer_full: 1,
        ..Counters::default()
    };
    assert_eq!(rig.port.counters(), expected);
}

#[test]
fn a_length_that_cannot_be_is_passed_over() {
    let mut rig = Rig::new(1);
    rig.until_ready();
    assert_eq!(rig.port.step(at(100), 0x1702, &NONE), None);
    assert_eq!(rig.port.step(at(101), 0x0000, &NONE), None);
    assert_eq!(rig.port.counters().bad_length, 2);
    // Both were acknowledged, so the port goes on.
    assert_eq!(rig.port.step(at(102), 0x0102, &NONE), Some(&[0][..]));
}

#[test]
fn nothing_allocates() {
    let mut port = Handshake::new();
    let mut status = 0u16;
    let before = violation_count();
    let mut received = 0usize;
    for cycle in 0..20_000u64 {
        assert_no_alloc(|| {
            let now = at(cycle);
            let input = [cycle as u8; CHUNK];
            received += port.step(now, status, &input).map_or(0, <[u8]>::len);
            let _ = port.send(now, &input[..1 + cycle as usize % CHUNK]);
            if cycle % 5_000 == 4_999 {
                port.reset();
            }
        });
        // An echo of the control word answers every request; a byte comes
        // in now and then, and the terminal goes silent for a while.
        if cycle % 7_000 < 6_500 {
            let control = port.control();
            status = control & 0b111;
            if control & 4 == 0 && cycle % 3 == 0 {
                status ^= 0x0102;
            }
        }
    }
    assert_eq!(violation_count(), before, "the handshake allocated");
    assert!(received > 1_000, "{received}");
    assert!(port.counters().timeouts > 0);
}
