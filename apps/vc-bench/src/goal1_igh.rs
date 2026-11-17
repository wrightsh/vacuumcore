//! Runs the Goal 1 IgH backend under the Goal 2 panel.
//!
//! Until Goal 2 step 2.5 builds the IgH backend from the bus file, the
//! real bus still exchanges only the EL2008 and EL1008. This adapter maps
//! those sixteen bits into the process image so `--backend igh` keeps
//! working. Every other signal on the bus is not served: outputs go
//! nowhere, and inputs are reported with their fault bits set so the panel
//! shows them as invalid instead of as a believable zero. Removed in 2.5.

use anyhow::{Result, anyhow};
use vc_api::BusState;
use vc_api::goal1::CHANNELS;
use vc_config::ResolvedBus;
use vc_io::{IoBackend, goal1};

pub struct Goal1Adapter<B> {
    inner: B,
    /// Image slots of the EL2008 outputs and EL1008 inputs, channel order.
    outputs: [usize; CHANNELS],
    inputs: [usize; CHANNELS],
    /// Fault bits of inputs this backend does not read.
    unserved_faults: Vec<usize>,
}

impl<B: goal1::IoBackend> Goal1Adapter<B> {
    pub fn new(inner: B, bus: &ResolvedBus) -> Result<Self> {
        let slots = |terminal: &str| -> Result<[usize; CHANNELS]> {
            let slave = bus
                .slaves
                .iter()
                .find(|s| s.terminal.name == terminal)
                .filter(|s| s.signals.len() == CHANNELS)
                .ok_or_else(|| {
                    anyhow!("until step 2.5 the IgH backend needs one {terminal} in the bus file")
                })?;
            Ok(std::array::from_fn(|n| slave.signals.start + n))
        };
        let (outputs, inputs) = (slots("EL2008")?, slots("EL1008")?);
        let mut unserved_faults: Vec<usize> = bus
            .signals
            .iter()
            .flat_map(|s| s.fault.iter().copied())
            .filter(|f| !inputs.contains(f))
            .collect();
        unserved_faults.sort_unstable();
        unserved_faults.dedup();
        Ok(Self {
            inner,
            outputs,
            inputs,
            unserved_faults,
        })
    }
}

impl<B: goal1::IoBackend> IoBackend for Goal1Adapter<B> {
    fn receive(&mut self) {
        self.inner.receive();
    }

    fn read_inputs(&self, image: &mut [i32]) {
        let bits = self.inner.inputs();
        for (n, slot) in self.inputs.iter().enumerate() {
            if let Some(value) = image.get_mut(*slot) {
                *value = i32::from(bits & (1 << n) != 0);
            }
        }
        for slot in &self.unserved_faults {
            if let Some(value) = image.get_mut(*slot) {
                *value = 1;
            }
        }
    }

    fn write_outputs(&mut self, image: &[i32]) {
        let bits = self.outputs.iter().enumerate().fold(0, |bits, (n, slot)| {
            bits | (u8::from(image.get(*slot).is_some_and(|v| *v != 0)) << n)
        });
        self.inner.set_outputs(bits);
    }

    fn send(&mut self) {
        self.inner.send();
    }

    fn bus_state(&self) -> BusState {
        self.inner.bus_state()
    }
}

#[cfg(test)]
mod tests {
    use vc_api::{Command, CycleStats, OutputMode, SignalId, Snapshot};
    use vc_config::{BENCH_CONFIG, Catalogue, resolve};
    use vc_rt::CyclicTask;

    use super::*;

    /// A Goal 1 bus whose inputs are the outputs shifted up one channel.
    #[derive(Default)]
    struct Fake {
        outputs: u8,
        sent: u8,
    }

    impl goal1::IoBackend for Fake {
        fn receive(&mut self) {}
        fn inputs(&self) -> u8 {
            self.sent << 1
        }
        fn set_outputs(&mut self, bits: u8) {
            self.outputs = bits;
        }
        fn send(&mut self) {
            self.sent = self.outputs;
        }
        fn bus_state(&self) -> BusState {
            BusState {
                link_up: true,
                slaves_responding: 7,
                al_states: BusState::AL_OP,
                wkc_ok: true,
            }
        }
    }

    #[test]
    fn serves_the_digital_terminals_and_flags_the_rest() {
        let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
        let id = |name: &str| SignalId(u16::try_from(bus.signal(name).unwrap()).unwrap());
        let adapter = Goal1Adapter::new(Fake::default(), &bus).unwrap();
        let mut task = CyclicTask::new(adapter, &bus, 100.0);
        let mut snap = Snapshot::new(bus.signals.len());

        let on = OutputMode::Manual { on: true };
        let commands = [
            Command::SetDigital {
                signal: id("do.ch3"),
                mode: on,
            },
            Command::SetDigital {
                signal: id("relay.ch1"),
                mode: on,
            },
        ];
        task.step(commands, CycleStats::default(), &mut snap);
        task.step([], CycleStats::default(), &mut snap);
        // EL2008 output 3 went out and came back on EL1008 input 4.
        assert!(snap.is_on(id("di.ch4")));
        assert!(!snap.is_on(id("di.ch3")));
        assert!(snap.valid[id("di.ch4").index()]);
        // Analog inputs are not read, and say so.
        for name in ["ai.ch1.value", "tc.ch1.value", "tc.ch4.value"] {
            assert!(!snap.valid[id(name).index()], "{name}");
        }
    }

    #[test]
    fn needs_both_digital_terminals() {
        let text = "[[slave]]\nposition = 0\ntype = \"EL2008\"\n";
        let bus = resolve("bus.toml", text, &Catalogue::builtin().unwrap()).unwrap();
        let err = Goal1Adapter::new(Fake::default(), &bus).err().unwrap();
        assert!(err.to_string().contains("one EL1008"));
    }
}
