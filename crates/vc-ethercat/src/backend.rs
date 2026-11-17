use vc_api::BusState;
use vc_api::goal1::CHANNELS;
use vc_io::goal1::IoBackend;

use crate::discovery::{BusLayout, discover};
use crate::error::Error;
use crate::master::{ActiveMaster, DomainId, EntryOffset, Master, SlaveConfigId};
use crate::state::bus_state;
use crate::terminal::{EL1008, EL2008, Terminal};

/// The Goal 1 bus through the IgH master: one EL1008 and one EL2008, found
/// by product code, both in one domain.
///
/// [`open`](Self::open) does all configuration and activation; after that
/// the [`IoBackend`] methods only touch the mapped process data and make
/// the master's cyclic calls, with no allocation.
#[derive(Debug)]
pub struct IghBackend {
    master: ActiveMaster,
    domain: DomainId,
    layout: BusLayout,
    inputs: [EntryOffset; CHANNELS],
    outputs: [EntryOffset; CHANNELS],
    input_bits: u8,
    pending_outputs: u8,
    bus: BusState,
}

impl IghBackend {
    /// Attach to master `index`, find the terminals, configure their PDOs,
    /// register them in a domain, and activate. Outputs start off. The
    /// terminals reach OP over the first cycles after this returns.
    pub fn open(index: u32) -> Result<Self, Error> {
        let mut master = Master::request(index)?;
        let (_, link_up) = master.info()?;
        if !link_up {
            return Err(Error::LinkDown);
        }
        let layout = discover(&master.slaves()?)?;

        let domain = master.create_domain()?;
        let out_config = master.configure(layout.el2008, &EL2008)?;
        let in_config = master.configure(layout.el1008, &EL1008)?;
        let outputs = register_channels(&mut master, out_config, &EL2008, domain)?;
        let inputs = register_channels(&mut master, in_config, &EL1008, domain)?;

        let mut master = master.activate()?;
        let len = master.data(domain).len();
        if let Some(e) = inputs.iter().chain(&outputs).find(|e| e.byte >= len) {
            return Err(Error::Layout(format!(
                "entry at byte {} is outside the {len}-byte domain",
                e.byte
            )));
        }
        // Outputs off in the very first frame.
        let data = master.data_mut(domain);
        for e in &outputs {
            data[e.byte] &= !(1 << e.bit);
        }

        Ok(Self {
            master,
            domain,
            layout,
            inputs,
            outputs,
            input_bits: 0,
            pending_outputs: 0,
            bus: BusState::default(),
        })
    }

    /// Where the terminals were found.
    pub fn layout(&self) -> &BusLayout {
        &self.layout
    }
}

/// Register the terminal's eight channel entries; entry n is channel n.
fn register_channels(
    master: &mut Master,
    config: SlaveConfigId,
    terminal: &Terminal,
    domain: DomainId,
) -> Result<[EntryOffset; CHANNELS], Error> {
    let mut offsets = [EntryOffset { byte: 0, bit: 0 }; CHANNELS];
    let mut entries = terminal.entries();
    for (n, offset) in offsets.iter_mut().enumerate() {
        let entry = entries.next().ok_or_else(|| {
            Error::Layout(format!("{} has no entry for channel {n}", terminal.name))
        })?;
        if entry.bit_length != 1 {
            return Err(Error::Layout(format!(
                "{} channel {n} is {} bits wide, expected 1",
                terminal.name, entry.bit_length
            )));
        }
        *offset = master.register(config, entry, domain)?;
    }
    Ok(offsets)
}

impl IoBackend for IghBackend {
    fn receive(&mut self) {
        self.master.receive();
        self.master.process(self.domain);
        let data = self.master.data(self.domain);
        self.input_bits = self.inputs.iter().enumerate().fold(0, |bits, (n, e)| {
            let on = data.get(e.byte).is_some_and(|b| b & (1 << e.bit) != 0);
            bits | (u8::from(on) << n)
        });
        self.bus = bus_state(
            self.master.master_state(),
            self.master.domain_state(self.domain),
        );
    }

    fn inputs(&self) -> u8 {
        self.input_bits
    }

    fn set_outputs(&mut self, bits: u8) {
        self.pending_outputs = bits;
    }

    fn send(&mut self) {
        let bits = self.pending_outputs;
        let data = self.master.data_mut(self.domain);
        for (n, e) in self.outputs.iter().enumerate() {
            if let Some(b) = data.get_mut(e.byte) {
                if bits & (1 << n) != 0 {
                    *b |= 1 << e.bit;
                } else {
                    *b &= !(1 << e.bit);
                }
            }
        }
        self.master.queue(self.domain);
        self.master.send();
    }

    fn bus_state(&self) -> BusState {
        self.bus
    }
}
