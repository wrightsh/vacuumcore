//! The simulator's serial port (Goal 17): the terminal's side of the
//! handshake, the time the line takes, and the instruments on it. The task
//! runs the same port code against it as against a real terminal.

use vc_config::{InstrumentRef, Register, ResolvedBus, ResolvedPort, SIM_CONTROLLER, Scale};
use vc_serial::CHUNK;
use vc_serial::rtu::{ANSWER, crc};

use crate::fault::FaultKind;

/// Cycles from an output of the task to the terminal's answer to it, as
/// measured on the bench (step 17.2).
const TERMINAL_CYCLES: usize = 4;
/// How long an instrument thinks before it answers: the E5CC's default
/// send data wait time.
const REPLY_US: u64 = 20_000;
/// The terminal hands over what it has after a pause of this many bits.
const PAUSE_BITS: u64 = 16;
/// The temperature with no `[[sim.heater]]`.
const AMBIENT_C: f64 = 22.0;

const ILLEGAL_FUNCTION: u8 = 1;
const ILLEGAL_ADDRESS: u8 = 2;
const ILLEGAL_VALUE: u8 = 3;
const NOT_NOW: u8 = 4;

/// What a simulated instrument does wrong. The default is nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct InstrumentFault {
    /// It does not answer: unplugged, or without power.
    pub silent: bool,
    /// Its answers have a wrong check.
    pub bad_crc: bool,
    /// It refuses every request with this code.
    pub exception: Option<u8>,
    /// It answers this much later than it should.
    pub late_ms: u32,
    /// A temperature controller's sensor is open.
    pub input_error: bool,
}

impl InstrumentFault {
    /// Set `kind` to `to`, or take it away. Others than an instrument's
    /// change nothing.
    pub(crate) fn put(&mut self, kind: FaultKind, to: Option<f64>) {
        match kind {
            FaultKind::Silent => self.silent = to.is_some(),
            FaultKind::BadCrc => self.bad_crc = to.is_some(),
            FaultKind::InputError => self.input_error = to.is_some(),
            FaultKind::Exception => self.exception = to.map(|code| code as u8),
            FaultKind::LateMs => self.late_ms = to.map_or(0, |ms| ms as u32),
            _ => {}
        }
    }
}

/// A port's terminal, line, and instruments.
#[derive(Clone, Debug)]
pub(crate) struct SimPort {
    control: usize,
    status: usize,
    output: Box<[usize]>,
    input: Box<[usize]>,
    terminal: Terminal,
    line: Line,
    pub(crate) instruments: Box<[SimInstrument]>,
}

impl SimPort {
    /// `contactor` gives the actuator of an output, by its index.
    pub(crate) fn new(
        bus: &ResolvedBus,
        index: usize,
        port: &ResolvedPort,
        heat: bool,
        contactor: &mut impl FnMut(usize) -> usize,
    ) -> Self {
        let instruments = port.instruments.iter().enumerate().map(|(instrument, i)| {
            let place = InstrumentRef {
                port: index,
                instrument,
            };
            let heater = bus.sim_heaters.iter().filter(|_| heat);
            let heater = heater.copied().find(|h| h.instrument == place);
            let heater = heater.map(|h| (h, contactor(h.enable)));
            let model = if i.ty.name == SIM_CONTROLLER {
                let pv = bus.signals[i.signals.clone()]
                    .iter()
                    .find(|s| s.name == format!("{}.pv", i.name));
                let scale = pv.and_then(|s| s.scale.as_ref());
                Model::Controller(Controller::new(scale, heater))
            } else {
                Model::Registers(registers(&i.ty))
            };
            SimInstrument {
                address: i.address,
                model,
                fault: InstrumentFault::default(),
            }
        });
        Self {
            control: port.control,
            status: port.status,
            output: port.output.clone().into(),
            input: port.input.clone().into(),
            terminal: Terminal::default(),
            line: Line::new(&port.baud.name, &port.frame.name),
            instruments: instruments.collect(),
        }
    }

    /// One cycle of `cycle_ms`, with the outputs as sent. `powered` says
    /// whether the contactor of that index lets power through.
    pub(crate) fn step(
        &mut self,
        cycle_ms: u32,
        on_bus: &[i32],
        powered: impl Fn(usize) -> bool,
        inputs: &mut [i32],
    ) {
        self.line.now_us += u64::from(cycle_ms) * 1000;
        for i in &mut self.instruments {
            if let Model::Controller(c) = &mut i.model {
                c.step(f64::from(cycle_ms) / 1000.0, &powered);
            }
        }
        let mut data = [0; CHUNK];
        for (byte, slot) in data.iter_mut().zip(&self.output) {
            *byte = on_bus[*slot] as u8;
        }
        let control = on_bus[self.control] as u16;
        if let Some(sent) = self.terminal.step(control, data, &mut self.line) {
            self.line.request(&sent, &mut self.instruments);
        }
        inputs[self.status] = self.terminal.status.into();
        for (byte, slot) in self.terminal.data.iter().zip(&self.input) {
            inputs[*slot] = (*byte).into();
        }
    }
}

/// Bytes the terminal puts on the line.
struct Sent {
    data: [u8; CHUNK],
    length: usize,
}

/// The EL6021's side of the handshake.
#[derive(Clone, Debug, Default)]
struct Terminal {
    /// Outputs on their way in.
    pipe: [(u16, [u8; CHUNK]); TERMINAL_CYCLES - 1],
    next: usize,
    control: u16,
    status: u16,
    data: [u8; CHUNK],
}

impl Terminal {
    /// Take one cycle's outputs; returns what goes on the line.
    fn step(&mut self, control: u16, data: [u8; CHUNK], line: &mut Line) -> Option<Sent> {
        let (control, data) = std::mem::replace(&mut self.pipe[self.next], (control, data));
        self.next = (self.next + 1) % self.pipe.len();
        let before = std::mem::replace(&mut self.control, control);
        if control & 4 != 0 {
            line.clear();
            self.status = 4;
            return None;
        }
        if self.status & 4 != 0 {
            self.status = 0;
            return None;
        }
        let taken = (self.status >> 1) & 1 == (control >> 1) & 1;
        if taken {
            let length = line.take(&mut self.data);
            if length > 0 {
                self.status = ((self.status & 0x00ff) ^ 2) | (length as u16) << 8;
            }
        }
        if (control ^ before) & 1 == 0 {
            return None;
        }
        self.status ^= 1;
        let length = usize::from(control >> 8).min(CHUNK);
        (length > 0).then_some(Sent { data, length })
    }
}

/// The answer on the line. An instrument takes no request while it answers
/// another.
#[derive(Clone, Debug)]
struct Line {
    now_us: u64,
    byte_us: u64,
    pause_us: u64,
    answer: [u8; ANSWER],
    length: usize,
    /// Bytes the terminal has handed over.
    taken: usize,
    /// When its first byte starts.
    starts_us: u64,
}

impl Line {
    fn new(baud: &str, frame: &str) -> Self {
        let baud = baud.parse().unwrap_or(9600).max(1);
        let parity = u64::from(!frame.contains('N'));
        let stop = if frame.ends_with('2') { 2 } else { 1 };
        Self {
            now_us: 0,
            byte_us: (9 + parity + stop) * 1_000_000 / baud,
            pause_us: PAUSE_BITS * 1_000_000 / baud,
            answer: [0; ANSWER],
            length: 0,
            taken: 0,
            starts_us: 0,
        }
    }

    fn clear(&mut self) {
        (self.length, self.taken) = (0, 0);
    }

    fn request(&mut self, sent: &Sent, instruments: &mut [SimInstrument]) {
        if self.taken < self.length {
            return;
        }
        self.clear();
        let request = &sent.data[..sent.length];
        for i in instruments {
            let length = i.answer(request, &mut self.answer);
            if length > 0 {
                self.length = length;
                self.starts_us = self.now_us
                    + sent.length as u64 * self.byte_us
                    + REPLY_US
                    + u64::from(i.fault.late_ms) * 1000;
                return;
            }
        }
    }

    /// Move what the terminal hands over now into `data`: a full chunk, or
    /// the rest of the answer once the line has paused.
    fn take(&mut self, data: &mut [u8; CHUNK]) -> usize {
        let since = self.now_us.saturating_sub(self.starts_us);
        let came = usize::try_from(since / self.byte_us.max(1)).unwrap_or(usize::MAX);
        let came = came.min(self.length);
        let whole = self.length as u64 * self.byte_us + self.pause_us;
        let waiting = came - self.taken.min(came);
        let length = if waiting >= CHUNK || since >= whole {
            waiting.min(CHUNK)
        } else {
            0
        };
        let bytes = &self.answer[self.taken..self.taken + length];
        data[..length].copy_from_slice(bytes);
        self.taken += length;
        length
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SimInstrument {
    address: u8,
    pub(crate) model: Model,
    pub(crate) fault: InstrumentFault,
}

#[derive(Clone, Debug)]
pub(crate) enum Model {
    Controller(Controller),
    /// Registers that keep what is written, in address order.
    Registers(Box<[(u16, u16)]>),
}

/// Every register an instrument's file names, at 0.
fn registers(ty: &vc_config::InstrumentType) -> Box<[(u16, u16)]> {
    let read = ty
        .reads
        .iter()
        .flat_map(|r| (0..r.count).map(|n| r.register + n));
    let written = ty.signals.iter().filter_map(|s| match s.register {
        Register::Output { register, .. } => Some(register),
        Register::Input { .. } => None,
    });
    let setup = ty.setup.iter().map(|w| w.register);
    let all: std::collections::BTreeSet<u16> = read.chain(written).chain(setup).collect();
    all.into_iter().map(|register| (register, 0)).collect()
}

impl SimInstrument {
    /// Lose power and get it back: what it does not store is gone.
    pub(crate) fn power_cycle(&mut self) {
        match &mut self.model {
            Model::Controller(c) => c.power_on(),
            Model::Registers(all) => all.iter_mut().for_each(|(_, value)| *value = 0),
        }
    }

    pub(crate) fn set_register(&mut self, register: u16, value: u16) -> bool {
        matches!(self.model, Model::Registers(_)) && self.write(register, value).is_ok()
    }

    /// Answer `request` into `out`; 0 when it says nothing.
    fn answer(&mut self, request: &[u8], out: &mut [u8; ANSWER]) -> usize {
        let [address, function, a1, a0, b1, b0, _, _] = *request else {
            return 0;
        };
        if address != self.address || crc(request) != 0 || self.fault.silent {
            return 0;
        }
        let (register, value) = (u16::from_be_bytes([a1, a0]), u16::from_be_bytes([b1, b0]));
        let result = match (self.fault.exception, function) {
            (Some(code), _) => Err(code),
            (None, 1..=4) => self.read(function, register, value, out),
            (None, 6) => self.write(register, value).map(|()| {
                out[..6].copy_from_slice(&request[..6]);
                6
            }),
            _ => Err(ILLEGAL_FUNCTION),
        };
        let length = result.unwrap_or_else(|code| {
            out[1] = function | 0x80;
            out[2] = code;
            3
        });
        out[0] = address;
        let mut check = crc(&out[..length]);
        if self.fault.bad_crc {
            check ^= 1;
        }
        out[length..length + 2].copy_from_slice(&check.to_le_bytes());
        length + 2
    }

    fn read(
        &self,
        function: u8,
        first: u16,
        count: u16,
        out: &mut [u8; ANSWER],
    ) -> Result<usize, u8> {
        let bits = function <= 2;
        let count = usize::from(count);
        let bytes = if bits { count.div_ceil(8) } else { count * 2 };
        // The check needs two more.
        if count == 0 || 3 + bytes + 2 > ANSWER {
            return Err(ILLEGAL_VALUE);
        }
        out[1] = function;
        out[2] = bytes as u8;
        out[3..3 + bytes].fill(0);
        for n in 0..count {
            let register = first.checked_add(n as u16).ok_or(ILLEGAL_ADDRESS)?;
            let value = self.value(register).ok_or(ILLEGAL_ADDRESS)?;
            if bits {
                out[3 + n / 8] |= u8::from(value != 0) << (n % 8);
            } else {
                out[3 + 2 * n..5 + 2 * n].copy_from_slice(&value.to_be_bytes());
            }
        }
        Ok(3 + bytes)
    }

    pub(crate) fn value(&self, register: u16) -> Option<u16> {
        match &self.model {
            Model::Controller(c) => c.value(register, self.fault.input_error),
            Model::Registers(all) => {
                let n = all.binary_search_by_key(&register, |(r, _)| *r).ok()?;
                Some(all[n].1)
            }
        }
    }

    pub(crate) fn write(&mut self, register: u16, value: u16) -> Result<(), u8> {
        match &mut self.model {
            Model::Controller(c) => c.write(register, value),
            Model::Registers(all) => {
                let n = all.binary_search_by_key(&register, |(r, _)| *r);
                all[n.map_err(|_| ILLEGAL_ADDRESS)?].1 = value;
                Ok(())
            }
        }
    }
}

/// How hard the simulated controller corrects: full power for an error of a
/// twentieth of the heater's span.
const GAIN: f64 = 20.0;

/// An E5CC with a heater, as far as `catalog/omron/e5cc.toml` uses one. The
/// addresses and bits are those of that file, from manual H175.
#[derive(Clone, Debug)]
pub(crate) struct Controller {
    /// What it heats, and the index of the contactor that powers it.
    pub(crate) heater: Option<(vc_config::SimHeater, usize)>,
    /// Raw steps in 1 °C, and the decimal places that makes.
    steps: f64,
    places: u16,
    pub(crate) celsius: f64,
    /// Its output, 0 to 1.
    pub(crate) output: f64,
    sp: i16,
    running: bool,
    /// Communications writing is on.
    writing: bool,
    /// It is in RAM write mode.
    ram: bool,
}

impl Controller {
    fn new(scale: Option<&Scale>, heater: Option<(vc_config::SimHeater, usize)>) -> Self {
        let steps = scale.map_or(1.0, |s| {
            f64::from(s.raw[1] - s.raw[0]) / f64::from(s.eng[1] - s.eng[0])
        });
        Self {
            heater,
            steps,
            places: steps.log10().round().clamp(0.0, 4.0) as u16,
            celsius: heater.map_or(AMBIENT_C, |(h, _)| h.ambient_c.into()),
            output: 0.0,
            sp: 0,
            running: false,
            writing: false,
            ram: false,
        }
    }

    fn power_on(&mut self) {
        self.sp = 0;
        self.output = 0.0;
        (self.running, self.writing, self.ram) = (false, false, false);
    }

    /// First order: the power it asks for, when the contactor lets it
    /// through, against the loss to the room.
    fn step(&mut self, dt: f64, powered: impl Fn(usize) -> bool) {
        let Some((h, contactor)) = &self.heater else {
            return;
        };
        let ambient = f64::from(h.ambient_c);
        let span = f64::from(h.max_c) - ambient;
        let sp = f64::from(self.sp) / self.steps;
        self.output = if self.running {
            let asked = (sp - ambient) + GAIN * (sp - self.celsius);
            (asked / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let power = if powered(*contactor) {
            self.output
        } else {
            0.0
        };
        let target = ambient + span * power;
        let tau = f64::from(h.time_constant_s);
        self.celsius += dt / (tau + dt) * (target - self.celsius);
    }

    fn value(&self, register: u16, input_error: bool) -> Option<u16> {
        let bit = |on: bool, n: u32| u16::from(on) << n;
        Some(match register {
            0x2000 => (self.celsius * self.steps).round() as i16 as u16,
            0x2001 => bit(input_error, 6) | bit(self.output > 0.0, 8),
            0x2002 | 0x2103 => self.sp as u16,
            0x2003 => 0,
            0x2004 => (self.output * 1000.0).round() as u16,
            0x2407 => bit(self.ram, 4) | bit(!self.running, 8) | bit(self.writing, 9),
            0x2410 => self.places,
            _ => return None,
        })
    }

    fn write(&mut self, register: u16, value: u16) -> Result<(), u8> {
        let [code, setting] = value.to_be_bytes();
        match (register, code) {
            // Taken also while writing is off.
            (0, 0x00) if setting <= 1 => self.writing = setting == 1,
            (0, _) | (0x2103, _) if !self.writing => return Err(NOT_NOW),
            (0, 0x01) if setting <= 1 => self.running = setting == 0,
            (0, 0x04) if setting <= 1 => self.ram = setting == 1,
            (0x2103, _) => self.sp = value as i16,
            (0, _) => return Err(ILLEGAL_VALUE),
            _ => return Err(ILLEGAL_ADDRESS),
        }
        Ok(())
    }
}
