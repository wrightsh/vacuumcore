use vc_api::BusState;

use super::IoBackend;

/// Inputs the simulator generates on its own, independent of loopback.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputPattern {
    /// All inputs low.
    #[default]
    None,
    /// A fixed bit pattern.
    Fixed(u8),
    /// One input high at a time, moving to the next channel every
    /// `cycles_per_step` cycles (0 is treated as 1).
    Walking { cycles_per_step: u32 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SimConfig {
    /// Output n is wired to input n, as with the bench loopback harness.
    pub loopback: bool,
    /// ORed with the loopback inputs.
    pub pattern: InputPattern,
}

/// An in-memory bus that is always operational.
///
/// Like the real bus, outputs written in one cycle's `send` become visible
/// as loopback inputs at the next cycle's `receive`.
#[derive(Debug)]
pub struct SimBackend {
    config: SimConfig,
    receives: u64,
    inputs: u8,
    pending_outputs: u8,
    bus_outputs: u8,
}

impl SimBackend {
    pub fn new(config: SimConfig) -> Self {
        Self {
            config,
            receives: 0,
            inputs: 0,
            pending_outputs: 0,
            bus_outputs: 0,
        }
    }

    /// The outputs as last sent onto the simulated bus.
    pub fn bus_outputs(&self) -> u8 {
        self.bus_outputs
    }

    fn pattern_inputs(&self) -> u8 {
        match self.config.pattern {
            InputPattern::None => 0,
            InputPattern::Fixed(bits) => bits,
            InputPattern::Walking { cycles_per_step } => {
                let step = self.receives / u64::from(cycles_per_step.max(1));
                1 << (step % 8)
            }
        }
    }
}

impl IoBackend for SimBackend {
    fn receive(&mut self) {
        let loopback = if self.config.loopback {
            self.bus_outputs
        } else {
            0
        };
        self.inputs = self.pattern_inputs() | loopback;
        self.receives += 1;
    }

    fn inputs(&self) -> u8 {
        self.inputs
    }

    fn set_outputs(&mut self, bits: u8) {
        self.pending_outputs = bits;
    }

    fn send(&mut self) {
        self.bus_outputs = self.pending_outputs;
    }

    fn bus_state(&self) -> BusState {
        BusState {
            link_up: true,
            // EK1100, EL1008, EL2008
            slaves_responding: 3,
            al_states: BusState::AL_OP,
            wkc_ok: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cycle(sim: &mut SimBackend, out: u8) -> u8 {
        sim.receive();
        let inputs = sim.inputs();
        sim.set_outputs(out);
        sim.send();
        inputs
    }

    #[test]
    fn loopback_is_one_cycle_late() {
        let mut sim = SimBackend::new(SimConfig {
            loopback: true,
            pattern: InputPattern::None,
        });
        assert_eq!(cycle(&mut sim, 0b0000_0101), 0);
        assert_eq!(cycle(&mut sim, 0b1000_0000), 0b0000_0101);
        assert_eq!(cycle(&mut sim, 0), 0b1000_0000);
        assert_eq!(cycle(&mut sim, 0), 0);
    }

    #[test]
    fn outputs_reach_bus_only_on_send() {
        let mut sim = SimBackend::new(SimConfig::default());
        sim.set_outputs(0xff);
        assert_eq!(sim.bus_outputs(), 0);
        sim.send();
        assert_eq!(sim.bus_outputs(), 0xff);
    }

    #[test]
    fn no_loopback_means_pattern_only() {
        let mut sim = SimBackend::new(SimConfig {
            loopback: false,
            pattern: InputPattern::Fixed(0x30),
        });
        cycle(&mut sim, 0x0f);
        assert_eq!(cycle(&mut sim, 0x0f), 0x30);
    }

    #[test]
    fn walking_pattern() {
        let mut sim = SimBackend::new(SimConfig {
            loopback: false,
            pattern: InputPattern::Walking { cycles_per_step: 2 },
        });
        let seen: Vec<u8> = (0..18).map(|_| cycle(&mut sim, 0)).collect();
        assert_eq!(&seen[..6], &[1, 1, 2, 2, 4, 4]);
        assert_eq!(&seen[14..], &[0x80, 0x80, 1, 1]);
    }

    #[test]
    fn always_operational() {
        assert!(
            SimBackend::new(SimConfig::default())
                .bus_state()
                .is_operational()
        );
    }
}
