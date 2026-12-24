//! A scripted EL6021, shared by the tests.

use std::collections::VecDeque;

use vc_device::BusTime;
use vc_serial::CHUNK;

pub const NONE: [u8; CHUNK] = [0; CHUNK];

/// The bus time of a 10 ms cycle.
pub fn at(cycle: u64) -> BusTime {
    BusTime(cycle * 10_000_000)
}

/// The terminal's side: it answers `delay` cycles after it is asked, and
/// `line` is what waits in its receive buffer.
pub struct Terminal {
    /// Control words and data on their way in, oldest first.
    pub pipe: VecDeque<(u16, [u8; CHUNK])>,
    pub control: u16,
    pub status: u16,
    pub data: [u8; CHUNK],
    pub sent: Vec<u8>,
    pub line: VecDeque<u8>,
    /// Wired back on itself.
    pub looped: bool,
    pub deaf: bool,
    pub inits: u32,
}

impl Terminal {
    pub fn new(delay: usize) -> Self {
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

    pub fn cycle(&mut self, control: u16, data: &[u8; CHUNK]) {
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
