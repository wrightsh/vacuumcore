//! The serial ports of a bus, between its backend and the process image
//! (Goal 17, D176): the handshake's signals on one side, the instruments'
//! registers as signals on the other.

use vc_api::{InstrumentLink, InstrumentStatus, PortCounters};
use vc_config::{InputLink, OutputLink, ResolvedBus, ResolvedPort};
use vc_device::BusTime;
use vc_serial::{CHUNK, Port};

/// An instrument that has stopped answering, or answers again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstrumentChange {
    /// Its place in [`ResolvedBus::instruments`].
    pub instrument: usize,
    pub lost: bool,
    pub status: InstrumentStatus,
}

/// Whether an output register is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    /// Its slot's value is what the instrument is told.
    Told,
    /// `at_start = "adopt"`: nothing is written until the instrument's own
    /// value is known, or somebody gives one.
    Waiting,
    /// Nothing more is written: the program is ending, and the instrument
    /// goes on as it is.
    LetGo,
}

#[derive(Clone, Debug)]
struct Written {
    link: OutputLink,
    hold: Hold,
    /// The signals that say its readback cannot be believed.
    doubts: Box<[usize]>,
}

#[derive(Clone, Debug)]
struct Registers {
    inputs: Box<[InputLink]>,
    outputs: Box<[Written]>,
    /// For each read, the signal that is on while it is stale.
    stale: Box<[usize]>,
    /// It was reported lost, and not yet back.
    lost: bool,
}

#[derive(Clone, Debug)]
struct PortSignals {
    /// `None` only for a list of instruments that cannot be polled, which
    /// [`vc_config::resolve`] refuses: every read is then stale.
    port: Option<Port>,
    control: usize,
    status: usize,
    output: [usize; CHUNK],
    input: [usize; CHUNK],
    instruments: Box<[Registers]>,
}

/// Every serial port of a bus. In each cycle the task calls
/// [`receive`](Self::receive) after the inputs are read into the image and
/// [`send`](Self::send) before the outputs are taken from it. Neither
/// allocates or waits, and each does a bounded amount for each port: at most
/// [`CHUNK`] bytes each way and one step of one request.
#[derive(Clone, Debug)]
pub struct Ports {
    ports: Box<[PortSignals]>,
}

impl Ports {
    pub fn new(bus: &ResolvedBus) -> Self {
        Self {
            ports: bus.ports.iter().map(|p| PortSignals::new(bus, p)).collect(),
        }
    }

    /// Start every port again after a lost bus. What was read is stale, and
    /// every instrument gets its set-up and its outputs again, but for those
    /// it is to be asked for.
    pub fn reset(&mut self) {
        for port in self.ports.iter_mut().filter_map(|p| p.port.as_mut()) {
            port.reset();
        }
        self.hold(Hold::Waiting);
    }

    /// Somebody gave output `signal` a value, or every output with `None`:
    /// it is sent, and the instrument is no longer asked for its own.
    pub fn commanded(&mut self, signal: Option<usize>) {
        let registers = self.ports.iter_mut().flat_map(|p| &mut p.instruments);
        for w in registers.flat_map(|r| &mut r.outputs) {
            if w.hold == Hold::Waiting && signal.is_none_or(|s| s == w.link.signal) {
                w.hold = Hold::Told;
            }
        }
    }

    /// The program is ending. An instrument whose outputs were adopted is
    /// told nothing more, so that it goes on as it is.
    pub fn let_go(&mut self) {
        self.hold(Hold::LetGo);
    }

    /// Stop writing the outputs that are adopted.
    fn hold(&mut self, hold: Hold) {
        for p in &mut self.ports {
            for (n, registers) in p.instruments.iter_mut().enumerate() {
                for (k, w) in registers.outputs.iter_mut().enumerate() {
                    if w.link.readback.is_none() || w.hold == Hold::LetGo {
                        continue;
                    }
                    w.hold = hold;
                    if let Some(port) = &mut p.port {
                        port.master.withdraw_output(n, k);
                    }
                }
            }
        }
    }

    /// Take what the terminals received, and write every input register's
    /// slot of `image`, with those that say it is stale. `exchanging` is
    /// that process data came back complete in this cycle; without it the
    /// ports stand still and only the staleness goes on. `adopt` is given
    /// each output signal that takes its instrument's own value in this
    /// cycle, and that value; the caller must keep it as the signal's.
    pub fn receive(
        &mut self,
        now: BusTime,
        exchanging: bool,
        image: &mut [i32],
        mut change: impl FnMut(InstrumentChange),
        mut adopt: impl FnMut(usize, i32),
    ) {
        let mut first = 0;
        for p in &mut self.ports {
            let word = |slot: usize| image.get(slot).copied().unwrap_or(0);
            if exchanging && let Some(port) = &mut p.port {
                // A slot holds its signal's own width.
                let input = p.input.map(|slot| word(slot) as u8);
                port.receive(now, word(p.status) as u16, &input);
            }
            for (n, registers) in p.instruments.iter_mut().enumerate() {
                registers.read(now, n, p.port.as_ref(), image);
                if exchanging {
                    registers.adopt(image, &mut adopt);
                }
                let status = p.port.as_ref().map(|port| port.master.status(n));
                let Some(status) = status else { continue };
                let lost = match status.link {
                    InstrumentLink::Lost => true,
                    InstrumentLink::Answering => false,
                    InstrumentLink::Starting => registers.lost,
                };
                if lost != registers.lost {
                    registers.lost = lost;
                    change(InstrumentChange {
                        instrument: first + n,
                        lost,
                        status,
                    });
                }
            }
            first += p.instruments.len();
        }
    }

    /// Give the instruments the output registers' slots of `image`, and
    /// write the terminals' outputs into it.
    pub fn send(&mut self, now: BusTime, exchanging: bool, image: &mut [i32]) {
        for p in &mut self.ports {
            let Some(port) = &mut p.port else { continue };
            for (n, registers) in p.instruments.iter().enumerate() {
                for (k, w) in registers.outputs.iter().enumerate() {
                    if w.hold == Hold::Told
                        && let Some(slot) = image.get(w.link.signal)
                    {
                        port.master.set_output(n, k, w.link.value(*slot));
                    }
                }
            }
            if exchanging {
                port.send(now);
            }
            let mut put = |slot: usize, value: i32| {
                if let Some(slot) = image.get_mut(slot) {
                    *slot = value;
                }
            };
            put(p.control, port.handshake().control().into());
            for (slot, byte) in p.output.iter().zip(port.handshake().data()) {
                put(*slot, (*byte).into());
            }
        }
    }

    /// The counters of each port and the state of each instrument, for a
    /// snapshot.
    pub fn fill(&self, ports: &mut [PortCounters], instruments: &mut [InstrumentStatus]) {
        for (out, p) in ports.iter_mut().zip(&self.ports) {
            if let Some(port) = &p.port {
                *out = port.handshake().counters();
            }
        }
        let all = self.ports.iter().flat_map(|p| {
            let statuses = (0..p.instruments.len()).map(|n| p.port.as_ref().map(|q| (q, n)));
            statuses.map(|q| q.map_or_else(Default::default, |(q, n)| q.master.status(n)))
        });
        for (out, status) in instruments.iter_mut().zip(all) {
            *out = status;
        }
    }
}

impl PortSignals {
    fn new(bus: &ResolvedBus, port: &ResolvedPort) -> Self {
        // A slot past the end of the image reads 0 and is not written.
        let slots = |signals: &[usize]| {
            std::array::from_fn(|n| signals.get(n).copied().unwrap_or(usize::MAX))
        };
        Self {
            port: port.master().ok().map(Port::new),
            control: port.control,
            status: port.status,
            output: slots(&port.output),
            input: slots(&port.input),
            instruments: port
                .instruments
                .iter()
                .map(|i| Registers {
                    inputs: i.inputs.clone().into(),
                    outputs: i.outputs.iter().map(|o| Written::new(bus, *o)).collect(),
                    stale: i.stale.clone().into(),
                    lost: false,
                })
                .collect(),
        }
    }
}

impl Written {
    fn new(bus: &ResolvedBus, link: OutputLink) -> Self {
        // Those of the readback, and what makes them doubtful in turn: a
        // fault bit that has not been read yet is off.
        let faults = |signal: usize| bus.signals.get(signal).map_or(&[][..], |s| &s.fault);
        let own = link.readback.map_or(&[][..], faults);
        let doubts = own
            .iter()
            .flat_map(|f| std::iter::once(f).chain(faults(*f)));
        Self {
            link,
            hold: if link.readback.is_some() {
                Hold::Waiting
            } else {
                Hold::Told
            },
            doubts: doubts.copied().collect(),
        }
    }
}

impl Registers {
    /// Take the instrument's own value for each output that waits for it.
    fn adopt(&mut self, image: &[i32], adopt: &mut impl FnMut(usize, i32)) {
        for w in self.outputs.iter_mut().filter(|w| w.hold == Hold::Waiting) {
            if w.doubts.iter().any(|d| image.get(*d) != Some(&0)) {
                continue;
            }
            if let Some(value) = w.link.readback.and_then(|r| image.get(r)) {
                adopt(w.link.signal, *value);
                w.hold = Hold::Told;
            }
        }
    }

    /// The slots of instrument `n` of `port`.
    fn read(&self, now: BusTime, n: usize, port: Option<&Port>, image: &mut [i32]) {
        for (read, signal) in self.stale.iter().enumerate() {
            let fresh = port.is_some_and(|p| p.master.is_fresh(now, n, read));
            if let Some(slot) = image.get_mut(*signal) {
                *slot = i32::from(!fresh);
            }
        }
        for input in &self.inputs {
            let values = port.map_or(&[][..], |p| p.master.values(n, input.read));
            if let Some(slot) = image.get_mut(input.signal) {
                *slot = input.slot(values);
            }
        }
    }
}
