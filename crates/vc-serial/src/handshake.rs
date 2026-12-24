//! The handshake of an EL6021 and its relatives with the 22-byte process
//! image, from Beckhoff's EL600x/EL602x documentation, "Control and status
//! word". Checked on the bench in Goal 17 step 17.2, where each answer of
//! the terminal took 4 cycles.

use vc_device::{BusDuration, BusTime};

/// Data bytes in the process image, each way.
pub const CHUNK: usize = 22;

// Control word. The output length is in bits 8 to 15.
const TRANSMIT_REQUEST: u16 = 1 << 0;
const RECEIVE_ACCEPTED: u16 = 1 << 1;
const INIT_REQUEST: u16 = 1 << 2;

// Status word. The input length is in bits 8 to 15.
const TRANSMIT_ACCEPTED: u16 = 1 << 0;
const RECEIVE_REQUEST: u16 = 1 << 1;
const INIT_ACCEPTED: u16 = 1 << 2;
const BUFFER_FULL: u16 = 1 << 3;
const PARITY: u16 = 1 << 4;
const FRAMING: u16 = 1 << 5;
const OVERRUN: u16 = 1 << 6;

/// How long the terminal may take over one step of the handshake before it
/// is initialised again. A send waits for room in the terminal's buffer, of
/// which a few chunks at the lowest baud rate need well under this.
const ANSWER_TIMEOUT: BusDuration = BusDuration::from_millis(1000);

/// Why [`Handshake::send`] did not take the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    #[error("the terminal is being initialised")]
    NotReady,
    #[error("the terminal has not yet taken the bytes before")]
    Busy,
    #[error("nothing to send")]
    Empty,
    #[error("more than {CHUNK} bytes")]
    TooLong,
}

/// What has gone wrong on the port since it was made. An error bit is
/// counted when it comes on, not for every cycle it stays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// Initialisations finished: 1 after a clean start.
    pub inits: u32,
    /// Times the terminal did not answer and was initialised again.
    pub timeouts: u32,
    pub buffer_full: u32,
    pub parity: u32,
    pub framing: u32,
    pub overrun: u32,
    /// Chunks with a length of 0 or more than [`CHUNK`], passed over.
    pub bad_length: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// The control word is 0 until init accepted is off, so that an answer
    /// to an earlier request is not taken for this one's.
    Clear,
    /// Init request on, until init accepted is on. The terminal drops its
    /// buffers and loads its stored settings.
    Request,
    /// Init request off, until the terminal is ready again.
    Release,
    Ready,
}

/// The controller's side of the handshake. In each cycle with valid process
/// data call [`step`](Self::step) with the terminal's inputs, then
/// [`send`](Self::send) if there is something to send, and write
/// [`control`](Self::control) and [`data`](Self::data) to its outputs.
#[derive(Clone, Debug)]
pub struct Handshake {
    state: State,
    /// When the terminal was last asked for something; `None` until the
    /// first step after it.
    asked: Option<BusTime>,
    control: u16,
    data: [u8; CHUNK],
    /// The error bits of the last status word.
    errors: u16,
    counters: Counters,
}

impl Default for Handshake {
    fn default() -> Self {
        Self::new()
    }
}

impl Handshake {
    /// Starts with an initialisation of the terminal.
    pub fn new() -> Self {
        Self {
            state: State::Clear,
            asked: None,
            control: 0,
            data: [0; CHUNK],
            errors: 0,
            counters: Counters::default(),
        }
    }

    /// Initialise the terminal again, dropping what is in its buffers and a
    /// send it has not taken: after a lost bus. The counters are kept.
    pub fn reset(&mut self) {
        self.state = State::Clear;
        self.asked = None;
        self.control = 0;
    }

    /// Take one cycle's inputs. Returns the bytes received in it, which are
    /// acknowledged with the next outputs. Call it only with valid process
    /// data.
    pub fn step<'a>(
        &mut self,
        now: BusTime,
        status: u16,
        input: &'a [u8; CHUNK],
    ) -> Option<&'a [u8]> {
        let accepted = status & INIT_ACCEPTED != 0;
        match self.state {
            State::Clear if !accepted => {
                self.control = INIT_REQUEST;
                self.enter(State::Request, now);
            }
            State::Request if accepted => {
                self.control = 0;
                self.enter(State::Release, now);
            }
            // An initialised terminal has both of its toggles at 0, as the
            // control word has.
            State::Release if !accepted && status & TRANSMIT_ACCEPTED == 0 => {
                self.state = State::Ready;
                self.asked = None;
                self.errors = 0;
                count(&mut self.counters.inits);
            }
            State::Ready => {}
            State::Clear | State::Request | State::Release => {
                self.check_timeout(now);
                return None;
            }
        }
        if self.state != State::Ready {
            return None;
        }

        self.count_errors(status);
        if self.sending(status) {
            self.check_timeout(now);
            if self.state != State::Ready {
                return None;
            }
        } else {
            self.asked = None;
        }

        let news = (status & RECEIVE_REQUEST != 0) != (self.control & RECEIVE_ACCEPTED != 0);
        if !news {
            return None;
        }
        self.control ^= RECEIVE_ACCEPTED;
        let received = input.get(..usize::from(status >> 8));
        match received {
            Some(bytes) if !bytes.is_empty() => Some(bytes),
            _ => {
                count(&mut self.counters.bad_length);
                None
            }
        }
    }

    /// Hand `bytes` to the terminal, 1 to [`CHUNK`] of them. They go out
    /// with this cycle's outputs. Refused until the terminal has taken the
    /// last ones, as [`step`](Self::step) saw it.
    pub fn send(&mut self, now: BusTime, bytes: &[u8]) -> Result<(), SendError> {
        if self.state != State::Ready {
            return Err(SendError::NotReady);
        }
        if self.asked.is_some() {
            return Err(SendError::Busy);
        }
        if bytes.is_empty() {
            return Err(SendError::Empty);
        }
        let Some(room) = self.data.get_mut(..bytes.len()) else {
            return Err(SendError::TooLong);
        };
        room.copy_from_slice(bytes);
        // At most `CHUNK`, so it fits its eight bits.
        self.control = (self.control & 0x00ff) | (bytes.len() as u16) << 8;
        self.control ^= TRANSMIT_REQUEST;
        self.asked = Some(now);
        Ok(())
    }

    /// The terminal is initialised and has taken every byte sent.
    pub fn can_send(&self) -> bool {
        self.state == State::Ready && self.asked.is_none()
    }

    /// The control word to write this cycle.
    pub fn control(&self) -> u16 {
        self.control
    }

    /// The data bytes to write this cycle.
    pub fn data(&self) -> &[u8; CHUNK] {
        &self.data
    }

    pub fn counters(&self) -> Counters {
        self.counters
    }

    fn enter(&mut self, state: State, now: BusTime) {
        self.state = state;
        self.asked = Some(now);
    }

    /// The terminal has not yet taken the last send.
    fn sending(&self, status: u16) -> bool {
        (status & TRANSMIT_ACCEPTED != 0) != (self.control & TRANSMIT_REQUEST != 0)
    }

    /// Start again when the terminal has not answered for too long.
    fn check_timeout(&mut self, now: BusTime) {
        let asked = *self.asked.get_or_insert(now);
        if now.since(asked) >= ANSWER_TIMEOUT {
            count(&mut self.counters.timeouts);
            self.reset();
        }
    }

    fn count_errors(&mut self, status: u16) {
        let new = status & !self.errors;
        self.errors = status;
        let c = &mut self.counters;
        for (bit, counter) in [
            (BUFFER_FULL, &mut c.buffer_full),
            (PARITY, &mut c.parity),
            (FRAMING, &mut c.framing),
            (OVERRUN, &mut c.overrun),
        ] {
            if new & bit != 0 {
                count(counter);
            }
        }
    }
}

fn count(counter: &mut u32) {
    *counter = counter.saturating_add(1);
}
