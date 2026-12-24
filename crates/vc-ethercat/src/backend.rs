use vc_api::{BusState, SlaveState};
use vc_config::{Catalogue, Direction, ParamDef, ResolvedBus};
use vc_io::{BusTime, IoBackend};

use crate::check::{check_bus, check_ports};
use crate::error::Error;
use crate::master::{ActiveMaster, DomainId, Master, SlaveConfigId};
use crate::pdo::{self, Location};
use crate::state::bus_state;

/// The bus in a bus file, through the IgH master: every slave configured
/// from its catalogue entry, every signal registered in one domain.
///
/// [`open`](Self::open) does all checking, configuration, and activation.
/// After that the [`IoBackend`] methods only touch the mapped process
/// data and make the master's cyclic calls, with no allocation.
#[derive(Debug)]
pub struct IghBackend {
    master: ActiveMaster,
    domain: DomainId,
    /// One per slave, in bus order.
    configs: Box<[SlaveConfigId]>,
    /// One per signal, indexed like the process image.
    locations: Box<[Location]>,
    is_input: Box<[bool]>,
    /// Output values taken from the image, written at `send`.
    pending: Box<[i32]>,
    bus: BusState,
    slaves: Box<[SlaveState]>,
    /// The slave whose state is read at the next `receive`. One per cycle
    /// keeps the per-cycle cost flat; every slave is fresh within as many
    /// cycles as there are slaves.
    next_slave: usize,
    /// Process-data exchanges so far; the source of `bus_time`.
    exchanges: u64,
    cycle_ns: u64,
}

impl IghBackend {
    /// Attach to master `index`, check the bus against `bus` (decision
    /// D19; `catalogue` names what was found), configure every slave,
    /// queue its startup parameters, register every signal, and activate.
    /// Every output is at its safe value in the first frame. The slaves
    /// reach OP over the first cycles after this returns.
    pub fn open(index: u32, bus: &ResolvedBus, catalogue: &Catalogue) -> Result<Self, Error> {
        let mut master = Master::request(index)?;
        let (_, link_up) = master.info()?;
        if !link_up {
            return Err(Error::LinkDown);
        }
        check_bus(bus, &master.slaves()?, catalogue)?;
        check_ports(bus, |position, def| read_patiently(&master, position, def))?;

        let domain = master.create_domain()?;
        let mut configs = Vec::with_capacity(bus.slaves.len());
        let mut offsets = Vec::with_capacity(bus.signals.len());
        for slave in &bus.slaves {
            let config = master.configure(slave.position, &slave.terminal)?;
            for sdo in &slave.sdos {
                master.sdo(config, sdo)?;
            }
            for n in 0..slave.signals.len() {
                let signal = &bus.signals[slave.signals.start + n];
                let entry = slave.terminal.entry_of(n).ok_or_else(|| {
                    Error::Layout(format!("{}: no PDO entry carries it", signal.name))
                })?;
                let at = master.register(config, entry.index, entry.subindex, domain)?;
                offsets.push(Location {
                    byte: at.byte,
                    bit: at.bit,
                    ty: signal.raw_type,
                });
            }
            configs.push(config);
        }

        let mut master = master.activate()?;
        let data = master.data_mut(domain);
        let size = data.len();
        for (signal, at) in bus.signals.iter().zip(&offsets) {
            if !at.fits(size) {
                return Err(Error::Layout(format!(
                    "{}: {} bits at byte {} bit {} do not fit the {size}-byte domain \
                     on a byte boundary",
                    signal.name,
                    signal.raw_type.bits(),
                    at.byte,
                    at.bit
                )));
            }
        }
        // Safe values in the very first frame.
        for (signal, at) in bus.signals.iter().zip(&offsets) {
            if signal.direction == Direction::Output {
                pdo::write(data, *at, signal.safe);
            }
        }

        Ok(Self {
            master,
            domain,
            configs: configs.into(),
            is_input: bus
                .signals
                .iter()
                .map(|s| s.direction == Direction::Input)
                .collect(),
            pending: bus.signals.iter().map(|s| s.safe).collect(),
            locations: offsets.into(),
            bus: BusState::default(),
            slaves: vec![SlaveState::default(); bus.slaves.len()].into(),
            next_slave: 0,
            exchanges: 0,
            cycle_ns: u64::from(bus.cycle_ms) * 1_000_000,
        })
    }
}

/// How long a slave may refuse to be read, and how often it is asked.
const READ_TRIES: u32 = 20;
const READ_PAUSE: std::time::Duration = std::time::Duration::from_millis(250);

/// Read an object at startup. A terminal just let go by another program
/// refuses for a moment on its way out of OP, as seen on the bench.
fn read_patiently(master: &Master, position: u16, def: &ParamDef) -> Result<u32, Error> {
    let mut tries = 1;
    loop {
        match master.upload(position, def) {
            Err(Error::Call { .. }) if tries < READ_TRIES => {
                tries += 1;
                std::thread::sleep(READ_PAUSE);
            }
            result => return result,
        }
    }
}

impl IoBackend for IghBackend {
    fn receive(&mut self) {
        self.exchanges += 1;
        self.master.receive();
        self.master.process(self.domain);
        self.bus = bus_state(
            self.master.master_state(),
            self.master.domain_state(self.domain),
        );
        if let Some(config) = self.configs.get(self.next_slave) {
            self.slaves[self.next_slave] = self.master.slave_state(*config);
            self.next_slave = (self.next_slave + 1) % self.configs.len();
        }
    }

    fn read_inputs(&self, image: &mut [i32]) {
        let data = self.master.data(self.domain);
        let signals = self.locations.iter().zip(&self.is_input);
        for (slot, (at, is_input)) in image.iter_mut().zip(signals) {
            if *is_input {
                *slot = pdo::read(data, *at);
            }
        }
    }

    fn write_outputs(&mut self, image: &[i32]) {
        let signals = self.pending.iter_mut().zip(&self.is_input);
        for (slot, (pending, is_input)) in image.iter().zip(signals) {
            if !*is_input {
                *pending = *slot;
            }
        }
    }

    fn send(&mut self) {
        let data = self.master.data_mut(self.domain);
        let signals = self.locations.iter().zip(&self.is_input);
        for (value, (at, is_input)) in self.pending.iter().zip(signals) {
            if !*is_input {
                pdo::write(data, *at, *value);
            }
        }
        self.master.queue(self.domain);
        self.master.send();
    }

    fn bus_state(&self) -> BusState {
        self.bus
    }

    fn bus_time(&self) -> BusTime {
        BusTime(
            self.exchanges
                .saturating_sub(1)
                .saturating_mul(self.cycle_ns),
        )
    }

    fn slave_states(&self, states: &mut [SlaveState]) {
        for (out, state) in states.iter_mut().zip(&self.slaves) {
            *out = *state;
        }
    }
}
