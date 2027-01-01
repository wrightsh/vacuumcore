//! The Modbus master of one port: which request is next, the one that is on
//! the line, and what came of it. One request at a time.
//!
//! What is asked, in order:
//! - An instrument that has not answered yet, or was lost, gets its set-up
//!   writes, then every output register, then is read.
//! - An output register is written when its value differs from the last one
//!   the instrument was given, and again every `refresh`.
//! - A new value, of any instrument, goes before every refresh.
//! - A write goes before the next read, but not twice in a row while a read
//!   is due: a value that changes all the time cannot stop the reads.
//! - Reads, and writes, go round the instruments in turn, one read at a
//!   time: an instrument that does not answer cannot hold the line until the
//!   others are stale. Of its reads that are due, the one asked for longest
//!   ago goes first.
//! - The first read of an instrument is the one that matters. When it has
//!   waited for half of the instrument's stale limit it goes before the
//!   other reads and the refreshes, of which one still gets a turn after
//!   each round of first reads. A new value is not held up by this.
//! - A request with no good answer is sent once more, unless the one before
//!   it to that instrument had none either. Then that instrument rests for
//!   one timeout, which leaves the line to the others.
//! - A lost instrument is tried once a second, without a retry, so that it
//!   does not slow the others.

use vc_device::{BusDuration, BusTime};

use crate::rtu::{ANSWER, Answer, Function, Message, Request, Value};

/// How often a lost instrument is tried.
const LOST_RETRY: BusDuration = BusDuration::from_millis(1000);

/// A write of one register, always of the same value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Write {
    pub register: u16,
    pub value: u16,
}

/// Registers read in one request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read {
    pub function: Function,
    pub register: u16,
    pub count: u16,
    /// From the start of one read to the start of the next, at best.
    pub every: BusDuration,
}

/// A register that follows a value of the process image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Output {
    pub register: u16,
    /// How often it is written when it does not change.
    pub refresh: BusDuration,
}

/// A 32-bit floating point value over two registers of a read, the upper
/// half first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Float {
    pub read: usize,
    /// Its first register, counted from the read's.
    pub index: usize,
    /// The largest it may be, either side of 0.
    pub limit: f32,
}

impl Float {
    /// The value in `words`, the registers of its read.
    pub fn of(words: &[u16], index: usize) -> Option<f32> {
        let high = u32::from(*words.get(index)?);
        let low = u32::from(*words.get(index + 1)?);
        Some(f32::from_bits(high << 16 | low))
    }
}

/// One instrument on the line.
#[derive(Clone, Debug, PartialEq)]
pub struct Instrument {
    /// 1 to 247.
    pub address: u8,
    /// Sent first, at the start and whenever the instrument comes back.
    pub setup: Vec<Write>,
    pub reads: Vec<Read>,
    pub outputs: Vec<Output>,
    /// An answer in which one of these is no number, or is past its limit,
    /// is not taken.
    pub floats: Vec<Float>,
    /// How long it may go without a good answer before it is lost and what
    /// was read is stale. A read is never stale before three of its
    /// periods.
    pub stale: BusDuration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// How long an instrument may be silent, from when the terminal took
    /// the request and again from each piece of the answer. It must be
    /// longer than any instrument on the line takes, or a late answer meets
    /// the next request.
    pub timeout: BusDuration,
    /// Silence kept after an answer before the next request.
    pub gap: BusDuration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            timeout: BusDuration::from_millis(200),
            gap: BusDuration::from_millis(5),
        }
    }
}

/// Why a list of instruments cannot be polled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PollError {
    #[error("address {0} is not 1 to 247")]
    Address(u8),
    #[error("address {0} is used twice")]
    AddressTwice(u8),
    #[error("address {address}: a read of {count} values at {register:#06x}: 1 to {max} fit")]
    ReadCount {
        address: u8,
        register: u16,
        count: u16,
        max: u16,
    },
    #[error("address {address}: a read of {count} values at {register:#06x} goes past 0xffff")]
    ReadEnd {
        address: u8,
        register: u16,
        count: u16,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    /// Nothing has been heard since the start or the last reset.
    #[default]
    Starting,
    Answering,
    /// No good answer for the stale limit.
    Lost,
}

/// What has happened with one instrument since the start. A request that
/// was sent again counts again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InstrumentStatus {
    pub link: Link,
    /// Requests sent.
    pub polls: u32,
    /// Requests with no answer at all.
    pub timeouts: u32,
    pub crc_errors: u32,
    /// Answers cut short, or not to the request, or with a value that is no
    /// number.
    pub malformed: u32,
    /// Requests the instrument refused, by exception code: 1 (function), 2
    /// (address), 3 (value), 4 (failure), and every other code.
    pub exceptions: [u32; 5],
    /// Between the last two good answers to its first read.
    pub round: BusDuration,
}

#[derive(Clone, Debug)]
struct ReadState {
    read: Read,
    values: Box<[u16]>,
    /// When it was last asked for.
    asked: Option<BusTime>,
    /// When it was last answered.
    good: Option<BusTime>,
}

#[derive(Clone, Copy, Debug)]
struct OutputState {
    output: Output,
    /// `None` until the caller gives one: nothing is written before that.
    wanted: Option<Value>,
    /// The last value the instrument took or refused, and when.
    given: Option<(Value, BusTime)>,
}

#[derive(Clone, Debug)]
struct State {
    address: u8,
    setup: Box<[Write]>,
    /// Set-up writes already done.
    setup_done: usize,
    reads: Box<[ReadState]>,
    outputs: Box<[OutputState]>,
    floats: Box<[Float]>,
    /// The output to look at first, so that one that changes all the time
    /// does not hold off the others.
    next_output: usize,
    stale: BusDuration,
    /// When the first request since the last answer went out.
    unanswered: Option<BusTime>,
    /// When it was last tried while lost.
    tried: Option<BusTime>,
    /// It is not asked before this, after a request with no good answer.
    rests: BusTime,
    status: InstrumentStatus,
}

/// What a request is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    /// Set-up write `n`.
    Setup(usize),
    Output {
        index: usize,
        value: Value,
    },
    Read(usize),
}

/// The request on the line.
#[derive(Clone, Copy, Debug)]
struct Poll {
    instrument: usize,
    job: Job,
    request: Request,
    asked: BusTime,
    /// It has been sent again already, or is not to be.
    last: bool,
}

#[derive(Clone, Copy, Debug)]
enum Phase {
    /// The line is free from this time on.
    Free(BusTime),
    /// The terminal has not yet taken the request it was given at this time.
    Sending(Poll, BusTime),
    /// Waiting for the answer since this time.
    Waiting(Poll, BusTime),
    /// The answer was bad: what is left of it is thrown away until this
    /// time. Then the poll, if there is one, is sent again.
    Draining(Option<Poll>, BusTime),
    /// To be sent again.
    Again(Poll),
}

/// The master. In each cycle call [`receive`](Self::receive), then, if the
/// port can send, [`request`](Self::request).
#[derive(Clone, Debug)]
pub struct Master {
    instruments: Box<[State]>,
    timing: Timing,
    phase: Phase,
    answer: [u8; ANSWER],
    length: usize,
    /// The instrument whose writes are looked at first.
    next_write: usize,
    /// The instrument whose reads are looked at first.
    next_read: usize,
    /// The last request was an output's write: a read that is due is next.
    wrote: bool,
    /// First reads sent since the last refresh or other read.
    firsts: usize,
    /// The last of those two was a refresh: the other has its turn.
    refreshed: bool,
}

impl Master {
    /// Everything is allocated here.
    pub fn new(instruments: Vec<Instrument>, timing: Timing) -> Result<Self, PollError> {
        for (n, i) in instruments.iter().enumerate() {
            let address = i.address;
            if !(1..=247).contains(&address) {
                return Err(PollError::Address(address));
            }
            if instruments[..n]
                .iter()
                .any(|other| other.address == address)
            {
                return Err(PollError::AddressTwice(address));
            }
            for read in &i.reads {
                let (register, count, max) = (read.register, read.count, read.function.max_count());
                if !(1..=max).contains(&count) {
                    return Err(PollError::ReadCount {
                        address,
                        register,
                        count,
                        max,
                    });
                }
                if register.checked_add(count - 1).is_none() {
                    return Err(PollError::ReadEnd {
                        address,
                        register,
                        count,
                    });
                }
            }
        }
        let instruments = instruments
            .into_iter()
            .map(|i| State {
                address: i.address,
                setup: i.setup.into(),
                setup_done: 0,
                reads: i
                    .reads
                    .into_iter()
                    .map(|read| ReadState {
                        read,
                        values: vec![0; usize::from(read.count)].into(),
                        asked: None,
                        good: None,
                    })
                    .collect(),
                outputs: i
                    .outputs
                    .into_iter()
                    .map(|output| OutputState {
                        output,
                        wanted: None,
                        given: None,
                    })
                    .collect(),
                floats: i.floats.into(),
                next_output: 0,
                stale: i.stale,
                unanswered: None,
                tried: None,
                rests: BusTime(0),
                status: InstrumentStatus::default(),
            })
            .collect();
        Ok(Self {
            instruments,
            timing,
            phase: Phase::Free(BusTime(0)),
            answer: [0; ANSWER],
            length: 0,
            next_write: 0,
            next_read: 0,
            wrote: false,
            firsts: 0,
            refreshed: false,
        })
    }

    /// Start again after a lost bus: every instrument gets its set-up and
    /// its outputs, and what was read is stale. The counters are kept.
    pub fn reset(&mut self) {
        self.phase = Phase::Free(BusTime(0));
        self.length = 0;
        self.wrote = false;
        for i in &mut self.instruments {
            i.start_again();
            i.unanswered = None;
            i.tried = None;
            i.rests = BusTime(0);
            i.status.link = Link::Starting;
            for read in &mut i.reads {
                read.asked = None;
                read.good = None;
            }
        }
    }

    /// Take this cycle's bytes. `accepted` says that the terminal has taken
    /// everything it was given to send.
    pub fn receive(&mut self, now: BusTime, bytes: Option<&[u8]>, accepted: bool) {
        self.find_lost(now);
        // An answer can come in the cycle in which the terminal is seen to
        // have taken the request, or before it.
        let poll = match self.phase {
            Phase::Sending(poll, _) | Phase::Waiting(poll, _) => poll,
            Phase::Draining(poll, until) => {
                if now >= until {
                    self.phase = match poll {
                        Some(poll) => Phase::Again(poll),
                        None => Phase::Free(now),
                    };
                }
                return;
            }
            // Bytes nobody asked for, or that come too late.
            Phase::Free(_) | Phase::Again(_) => return,
        };
        match self.phase {
            Phase::Sending(..) if accepted => self.phase = Phase::Waiting(poll, now),
            // The terminal does not take the request: nobody on the line
            // can be heard, whoever it is for.
            Phase::Sending(_, since) if now.since(since) >= self.timing.timeout => {
                for i in &mut self.instruments {
                    i.unanswered.get_or_insert(since);
                }
            }
            Phase::Waiting(_, since) if bytes.is_none() => {
                if now.since(since) >= self.timing.timeout {
                    let status = &mut self.instruments[poll.instrument].status;
                    count(if self.length == 0 {
                        &mut status.timeouts
                    } else {
                        &mut status.malformed
                    });
                    self.phase = match self.failed(now, poll) {
                        Some(poll) => Phase::Again(poll),
                        None => Phase::Free(now),
                    };
                }
                return;
            }
            _ => {}
        }
        let Some(bytes) = bytes else { return };
        if let Phase::Waiting(_, since) = &mut self.phase {
            *since = now;
        }
        let instrument = &mut self.instruments[poll.instrument];
        let end = self.length + bytes.len();
        let answer = match self.answer.get_mut(self.length..end) {
            Some(room) => {
                room.copy_from_slice(bytes);
                self.length = end;
                poll.request.answer(instrument.address, &self.answer[..end])
            }
            None => Answer::Malformed,
        };
        match answer {
            Answer::More => return,
            Answer::Good => instrument.good(now, &poll, &self.answer[..self.length]),
            Answer::Exception(code) => instrument.refused(now, &poll, code),
            Answer::BadCrc | Answer::Malformed => {
                count(if answer == Answer::BadCrc {
                    &mut instrument.status.crc_errors
                } else {
                    &mut instrument.status.malformed
                });
                let again = self.failed(now, poll);
                let until = BusTime(now.0.saturating_add(self.timing.timeout.0));
                self.phase = Phase::Draining(again, until);
                return;
            }
        }
        self.phase = Phase::Free(BusTime(now.0.saturating_add(self.timing.gap.0)));
    }

    /// The next request, if there is one to send in this cycle. The caller
    /// must send it. Call it only when the port can send.
    pub fn request(&mut self, now: BusTime) -> Option<Message> {
        let poll = match self.phase {
            Phase::Free(from) if now >= from => self.next(now)?,
            Phase::Again(poll) => Poll { last: true, ..poll },
            _ => return None,
        };
        let instrument = &mut self.instruments[poll.instrument];
        count(&mut instrument.status.polls);
        self.length = 0;
        self.phase = Phase::Sending(poll, now);
        Some(poll.request.encode(instrument.address))
    }

    /// Give output `output` of `instrument` its value for this cycle.
    pub fn set_output(&mut self, instrument: usize, output: usize, value: impl Into<Value>) {
        let outputs = self.instruments.get_mut(instrument).map(|i| &mut i.outputs);
        if let Some(o) = outputs.and_then(|o| o.get_mut(output)) {
            o.wanted = Some(value.into());
        }
    }

    /// Forget output `output`'s value: it is not written again until it is
    /// given one.
    pub fn withdraw_output(&mut self, instrument: usize, output: usize) {
        let outputs = self.instruments.get_mut(instrument).map(|i| &mut i.outputs);
        if let Some(o) = outputs.and_then(|o| o.get_mut(output)) {
            o.wanted = None;
        }
    }

    /// The values of the last good answer to `read` of `instrument`, 0
    /// before the first: registers, or bits as 0 and 1.
    pub fn values(&self, instrument: usize, read: usize) -> &[u16] {
        self.read(instrument, read).map_or(&[], |(_, r)| &r.values)
    }

    /// Those values are no older than the instrument's stale limit.
    pub fn is_fresh(&self, now: BusTime, instrument: usize, read: usize) -> bool {
        self.read(instrument, read).is_some_and(|(i, r)| {
            let limit = i.stale.max(BusDuration(r.read.every.0.saturating_mul(3)));
            r.good.is_some_and(|good| now.since(good) <= limit)
        })
    }

    /// The state and counters of `instrument`.
    pub fn status(&self, instrument: usize) -> InstrumentStatus {
        self.instruments
            .get(instrument)
            .map_or_else(InstrumentStatus::default, |i| i.status)
    }

    fn read(&self, instrument: usize, read: usize) -> Option<(&State, &ReadState)> {
        let i = self.instruments.get(instrument)?;
        Some((i, i.reads.get(read)?))
    }

    /// The poll had no good answer. Returns it if it is to be sent again.
    fn failed(&mut self, now: BusTime, poll: Poll) -> Option<Poll> {
        let i = &mut self.instruments[poll.instrument];
        i.unanswered.get_or_insert(poll.asked);
        if !poll.last && i.status.link != Link::Lost {
            return Some(poll);
        }
        i.rests = BusTime(now.0.saturating_add(self.timing.timeout.0));
        if self.next_write == poll.instrument {
            self.next_write = (poll.instrument + 1) % self.instruments.len();
        }
        None
    }

    fn find_lost(&mut self, now: BusTime) {
        for i in &mut self.instruments {
            let silent = i.unanswered.is_some_and(|at| now.since(at) >= i.stale);
            if silent && i.status.link != Link::Lost {
                i.status.link = Link::Lost;
                i.tried = i.unanswered;
                i.start_again();
            }
        }
    }

    /// Choose the next poll and move the turns on.
    fn next(&mut self, now: BusTime) -> Option<Poll> {
        let count = self.instruments.len();
        let mut write = self.next_write(now);
        let mut read = self.next_read(now);
        let mut refresh = write.is_some_and(|(n, job)| self.is_refresh(n, job));
        if let Some(waiting) = self.waiting_first(now) {
            // Until there has been a round of first reads, nothing but
            // them and news. Then one refresh or other read, by turns.
            let only_firsts = self.firsts < count;
            read = if only_firsts || (refresh && !self.refreshed) {
                Some(waiting)
            } else {
                self.overdue_other(now).or(Some(waiting))
            };
            if refresh && (only_firsts || self.refreshed) {
                (write, refresh) = (None, false);
            }
        }
        let (instrument, job) = match (write, read) {
            (Some((_, Job::Output { .. })), Some(read)) if self.wrote => read,
            (Some(write), _) => write,
            (None, read) => read?,
        };
        match job {
            Job::Read(0) => self.firsts = self.firsts.saturating_add(1),
            Job::Read(_) => (self.firsts, self.refreshed) = (0, false),
            Job::Output { .. } if refresh => (self.firsts, self.refreshed) = (0, true),
            Job::Output { .. } | Job::Setup(_) => {}
        }
        let i = &mut self.instruments[instrument];
        if i.status.link == Link::Lost {
            i.tried = Some(now);
        }
        self.wrote = matches!(job, Job::Output { .. });
        let request = match job {
            Job::Setup(n) => {
                // The set-up of an instrument that answers goes on without
                // a pause; `failed` gives the turn to the others.
                self.next_write = instrument;
                let Write { register, value } = i.setup[n];
                Request::Write { register, value }
            }
            Job::Output { index, value } => {
                self.next_write = (instrument + 1) % count;
                i.next_output = (index + 1) % i.outputs.len();
                Request::write(i.outputs[index].output.register, value)
            }
            Job::Read(n) => {
                self.next_read = (instrument + 1) % count;
                i.reads[n].asked = Some(now);
                let Read {
                    function,
                    register,
                    count,
                    ..
                } = i.reads[n].read;
                Request::Read {
                    function,
                    register,
                    count,
                }
            }
        };
        Some(Poll {
            instrument,
            job,
            request,
            asked: now,
            last: i.unanswered.is_some(),
        })
    }

    /// The first read that has waited longest, if one has waited too long.
    fn waiting_first(&self, now: BusTime) -> Option<(usize, Job)> {
        let instruments = self.instruments.iter().enumerate();
        let waiting = instruments.filter(|(_, i)| {
            let asked = i.reads.first().map(|r| r.asked);
            let long = |at| now.since(at).0 >= i.stale.0 / 2;
            i.status.link != Link::Lost
                && i.may_try(now)
                && i.setup_done == i.setup.len()
                && asked.is_some_and(|at| at.is_none_or(long))
        });
        waiting
            .min_by_key(|(_, i)| i.reads[0].asked)
            .map(|(n, _)| (n, Job::Read(0)))
    }

    /// Of the reads that are due and not an instrument's first, the one
    /// that has been due longest: on a full line the turns of the
    /// instruments alone could pass over one for good.
    fn overdue_other(&self, now: BusTime) -> Option<(usize, Job)> {
        let instruments = self.instruments.iter().enumerate();
        let ready = instruments.filter(|(_, i)| {
            i.status.link != Link::Lost && i.may_try(now) && i.setup_done == i.setup.len()
        });
        let others = ready.flat_map(|(n, i)| {
            let reads = i.reads.iter().enumerate().skip(1);
            reads.map(move |(k, r)| (n, k, r))
        });
        let due = |r: &ReadState| r.asked.map(|at| at.0.saturating_add(r.read.every.0));
        others
            .filter(|(_, _, r)| due(r).is_none_or(|at| at <= now.0))
            .min_by_key(|(_, _, r)| due(r))
            .map(|(n, k, _)| (n, Job::Read(k)))
    }

    /// `job` writes an output that has not changed.
    fn is_refresh(&self, instrument: usize, job: Job) -> bool {
        let Job::Output { index, value } = job else {
            return false;
        };
        let given = self.instruments[instrument].outputs[index].given;
        given.is_some_and(|(given, _)| given == value)
    }

    /// The set-up or new value whose turn it is, of any instrument, and only
    /// without one a refresh.
    fn next_write(&self, now: BusTime) -> Option<(usize, Job)> {
        let count = self.instruments.len();
        let find = |job: &dyn Fn(&State) -> Option<Job>| {
            (0..count).find_map(|n| {
                let n = (self.next_write + n) % count;
                let i = &self.instruments[n];
                i.may_try(now).then(|| job(i)).flatten().map(|job| (n, job))
            })
        };
        find(&State::next_news).or_else(|| find(&|i| i.next_refresh(now)))
    }

    fn next_read(&self, now: BusTime) -> Option<(usize, Job)> {
        let count = self.instruments.len();
        (0..count).find_map(|k| {
            let n = (self.next_read + k) % count;
            let i = &self.instruments[n];
            if !i.may_try(now) || i.setup_done < i.setup.len() {
                return None;
            }
            let due = |r: &ReadState| r.asked.is_none_or(|at| now.since(at) >= r.read.every);
            (0..i.reads.len())
                .filter(|r| i.status.link == Link::Lost || due(&i.reads[*r]))
                .min_by_key(|r| i.reads[*r].asked)
                .map(|r| (n, Job::Read(r)))
        })
    }
}

impl State {
    fn may_try(&self, now: BusTime) -> bool {
        if self.status.link != Link::Lost {
            return now >= self.rests;
        }
        self.tried.is_none_or(|at| now.since(at) >= LOST_RETRY)
    }

    /// The instrument has to be told everything again.
    fn start_again(&mut self) {
        self.setup_done = 0;
        for output in &mut self.outputs {
            output.given = None;
        }
    }

    /// What the instrument has yet to be told: its set-up, then each output
    /// that has a new value.
    fn next_news(&self) -> Option<Job> {
        if self.setup_done < self.setup.len() {
            return Some(Job::Setup(self.setup_done));
        }
        self.next_output(|o, value| o.given.is_none_or(|(given, _)| given != value))
    }

    /// An output that is to be written again. Only for an instrument that
    /// has been told everything.
    fn next_refresh(&self, now: BusTime) -> Option<Job> {
        self.next_output(|o, _| {
            o.given
                .is_some_and(|(_, at)| now.since(at) >= o.output.refresh)
        })
    }

    /// The output whose turn it is, of those that are `due`.
    fn next_output(&self, due: impl Fn(&OutputState, Value) -> bool) -> Option<Job> {
        let outputs = self.outputs.len();
        (0..outputs).find_map(|n| {
            let index = (self.next_output + n) % outputs;
            let o = &self.outputs[index];
            let value = o.wanted?;
            due(o, value).then_some(Job::Output { index, value })
        })
    }

    /// Set-up write `n` is done. An answer to one asked for before the
    /// instrument was lost does not count for the new round.
    fn set_up(&mut self, n: usize) {
        if n == self.setup_done {
            self.setup_done += 1;
        }
    }

    fn answered(&mut self) {
        self.unanswered = None;
        self.tried = None;
        self.status.link = Link::Answering;
    }

    fn good(&mut self, now: BusTime, poll: &Poll, bytes: &[u8]) {
        self.answered();
        match poll.job {
            Job::Setup(n) => self.set_up(n),
            // Not when it was lost meanwhile: it is to be told again, after
            // its set-up.
            Job::Output { index, value } if self.setup_done == self.setup.len() => {
                self.outputs[index].given = Some((value, now));
            }
            Job::Output { .. } => {}
            // It answers, but what it says is not to be believed: the read
            // goes stale as if it had been refused.
            Job::Read(n) if !self.numbers(n, poll, bytes) => count(&mut self.status.malformed),
            Job::Read(n) => {
                let r = &mut self.reads[n];
                for (k, slot) in r.values.iter_mut().enumerate() {
                    if let Some(value) = poll.request.value(bytes, k) {
                        *slot = value;
                    }
                }
                if let (0, Some(before)) = (n, r.good) {
                    self.status.round = now.since(before);
                }
                r.good = Some(now);
            }
        }
    }

    /// Every floating point value of a good answer to read `n` is a number
    /// inside its limit.
    fn numbers(&self, n: usize, poll: &Poll, bytes: &[u8]) -> bool {
        self.floats.iter().filter(|f| f.read == n).all(|f| {
            let word = |k| poll.request.value(bytes, k);
            let words = word(f.index).zip(word(f.index + 1));
            let value = words.and_then(|(high, low)| Float::of(&[high, low], 0));
            // Not so for a NaN.
            value.is_some_and(|v| v.abs() <= f.limit)
        })
    }

    /// The instrument answered that it will not. A refused read leaves its
    /// values to go stale.
    fn refused(&mut self, now: BusTime, poll: &Poll, code: u8) {
        self.answered();
        let slot = match code {
            1..=4 => usize::from(code) - 1,
            _ => 4,
        };
        count(&mut self.status.exceptions[slot]);
        match poll.job {
            // Go on: a stop that comes after it must still be sent.
            Job::Setup(n) => self.set_up(n),
            Job::Output { index, value } => {
                self.outputs[index].given = Some((value, now));
                // It may have been power-cycled and have forgotten its
                // set-up, without having been away long enough to be lost.
                // The write itself is tried again at its refresh.
                self.setup_done = 0;
            }
            Job::Read(_) => {}
        }
    }
}

fn count(counter: &mut u32) {
    *counter = counter.saturating_add(1);
}
