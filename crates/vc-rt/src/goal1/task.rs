use vc_api::goal1::{CHANNELS, Command, Snapshot};
use vc_api::{CycleStats, OutputMode};
use vc_io::goal1::IoBackend;

#[derive(Clone, Copy, Debug, Default)]
struct Channel {
    mode: OutputMode,
    /// Cycle at which the current toggle phase started.
    phase_origin: u64,
}

impl Channel {
    fn output(&self, cycle: u64) -> bool {
        match self.mode {
            OutputMode::Manual { on } => on,
            OutputMode::Toggle { half_period_cycles } => {
                let half = u64::from(half_period_cycles.max(1));
                (cycle - self.phase_origin) / half % 2 == 0
            }
        }
    }
}

/// One cycle of Goal 1 I/O work over a backend.
///
/// All state is fixed-size; [`CyclicTask::step`] does not allocate or
/// block. Dropping the task (including during a panic unwind) writes all
/// outputs off and sends once more.
pub struct CyclicTask<B: IoBackend> {
    backend: B,
    cycle: u64,
    channels: [Channel; CHANNELS],
}

impl<B: IoBackend> CyclicTask<B> {
    /// A task with every output off.
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            cycle: 0,
            channels: [Channel::default(); CHANNELS],
        }
    }

    /// The cycle number the next [`step`](Self::step) will run as.
    pub fn next_cycle(&self) -> u64 {
        self.cycle
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// Run one cycle: receive, apply `commands`, read inputs, compute and
    /// write outputs, send. Returns the snapshot for this cycle, carrying
    /// `timing` through unchanged.
    pub fn step(
        &mut self,
        commands: impl IntoIterator<Item = Command>,
        timing: CycleStats,
    ) -> Snapshot {
        self.backend.receive();
        for command in commands {
            self.apply(command);
        }
        let inputs = self.backend.inputs();
        let outputs = self.compute_outputs();
        self.backend.set_outputs(outputs);
        self.backend.send();

        let snapshot = Snapshot {
            cycle: self.cycle,
            inputs,
            outputs,
            modes: self.channels.map(|c| c.mode),
            bus: self.backend.bus_state(),
            timing,
        };
        self.cycle += 1;
        snapshot
    }

    /// A cycle that ignores commands and forces every output off. Used on
    /// the way out so the final frames carry all-off.
    pub fn shutdown_step(&mut self, timing: CycleStats) -> Snapshot {
        self.step([Command::AllOff], timing)
    }

    fn apply(&mut self, command: Command) {
        match command {
            Command::SetOutputMode { channel, mode } => {
                // Out-of-range channels are ignored: no logging in the cycle.
                if let Some(ch) = self.channels.get_mut(usize::from(channel)) {
                    ch.mode = mode;
                    ch.phase_origin = self.cycle;
                }
            }
            Command::AllOff => {
                for ch in &mut self.channels {
                    ch.mode = OutputMode::Manual { on: false };
                }
            }
        }
    }

    fn compute_outputs(&self) -> u8 {
        self.channels.iter().enumerate().fold(0, |bits, (n, ch)| {
            bits | (u8::from(ch.output(self.cycle)) << n)
        })
    }
}

impl<B: IoBackend> Drop for CyclicTask<B> {
    fn drop(&mut self) {
        // Backstop for every exit path, panics included. The clean path has
        // already run shutdown cycles; this is then a no-op on the bus.
        self.backend.set_outputs(0);
        self.backend.send();
    }
}

#[cfg(test)]
mod tests {
    use vc_api::toggle;
    use vc_io::goal1::{InputPattern, SimBackend, SimConfig};

    use super::*;

    const RATE_HZ: f64 = 100.0;

    fn task(loopback: bool) -> CyclicTask<SimBackend> {
        CyclicTask::new(SimBackend::new(SimConfig {
            loopback,
            pattern: InputPattern::None,
        }))
    }

    fn step(t: &mut CyclicTask<SimBackend>, cmds: &[Command]) -> Snapshot {
        t.step(cmds.iter().copied(), CycleStats::default())
    }

    fn set(channel: u8, mode: OutputMode) -> Command {
        Command::SetOutputMode { channel, mode }
    }

    fn manual(on: bool) -> OutputMode {
        OutputMode::Manual { on }
    }

    /// Bit `channel` of the outputs over `n` cycles, starting with the cycle
    /// that applies `cmd`.
    fn trace(cmd: Command, channel: u8, n: usize) -> Vec<bool> {
        let mut t = task(false);
        let mut out = vec![step(&mut t, &[cmd]).outputs & (1 << channel) != 0];
        out.extend((1..n).map(|_| step(&mut t, &[]).outputs & (1 << channel) != 0));
        out
    }

    /// Cycle indices where the level changes.
    fn edges(levels: &[bool]) -> Vec<usize> {
        (1..levels.len())
            .filter(|&i| levels[i] != levels[i - 1])
            .collect()
    }

    #[test]
    fn starts_all_off() {
        let mut t = task(false);
        let s = step(&mut t, &[]);
        assert_eq!(s.cycle, 0);
        assert_eq!(s.outputs, 0);
        assert_eq!(s.modes, [manual(false); CHANNELS]);
        assert!(s.bus.is_operational());
    }

    #[test]
    fn manual_on_off_each_channel() {
        let mut t = task(false);
        for ch in 0..8u8 {
            assert_eq!(step(&mut t, &[set(ch, manual(true))]).outputs, 1 << ch);
            assert_eq!(t.backend().bus_outputs(), 1 << ch);
            assert_eq!(step(&mut t, &[set(ch, manual(false))]).outputs, 0);
        }
    }

    #[test]
    fn toggle_timing_exact_cycles() {
        // (requested Hz, expected half period in cycles)
        for (hz, half) in [
            (50.0, 1),
            (25.0, 2),
            (16.7, 3),
            (10.0, 5),
            (1.0, 50),
            (0.5, 100),
        ] {
            let s = toggle::setting(hz, RATE_HZ);
            assert_eq!(s.half_period_cycles, half, "{hz} Hz");

            let n = half as usize * 8;
            let levels = trace(set(2, s.mode()), 2, n);
            // High first, for exactly `half` cycles, then alternating.
            assert!(levels[0], "{hz} Hz starts high");
            let expected: Vec<usize> = (1..8).map(|k| k * half as usize).collect();
            assert_eq!(edges(&levels), expected, "{hz} Hz");
            // 50 % duty.
            assert_eq!(levels.iter().filter(|&&l| l).count(), n / 2, "{hz} Hz");
        }
    }

    #[test]
    fn several_channels_toggle_independently() {
        let mut t = task(false);
        step(&mut t, &[set(0, toggle::setting(50.0, RATE_HZ).mode())]);
        step(&mut t, &[]);
        // Channel 7 enters toggle two cycles after channel 0: own phase.
        let s = step(&mut t, &[set(7, toggle::setting(25.0, RATE_HZ).mode())]);
        let mut ch0 = vec![s.outputs & 1 != 0];
        let mut ch7 = vec![s.outputs & 0x80 != 0];
        for _ in 0..7 {
            let s = step(&mut t, &[]);
            ch0.push(s.outputs & 1 != 0);
            ch7.push(s.outputs & 0x80 != 0);
        }
        assert_eq!(ch0, [true, false, true, false, true, false, true, false]);
        assert_eq!(ch7, [true, true, false, false, true, true, false, false]);
    }

    #[test]
    fn reentering_toggle_restarts_phase_high() {
        let mode = toggle::setting(10.0, RATE_HZ).mode();
        let mut t = task(false);
        step(&mut t, &[set(1, mode)]);
        for _ in 0..6 {
            step(&mut t, &[]);
        }
        // Cycle 7 would be low; re-entering makes it high again.
        assert_eq!(step(&mut t, &[set(1, mode)]).outputs, 0b10);
    }

    #[test]
    fn back_to_manual_off_stops_toggling() {
        let mut t = task(false);
        step(&mut t, &[set(4, toggle::setting(50.0, RATE_HZ).mode())]);
        let s = step(&mut t, &[set(4, manual(false))]);
        assert_eq!(s.outputs, 0);
        assert_eq!(s.modes[4], manual(false));
        for _ in 0..10 {
            assert_eq!(step(&mut t, &[]).outputs, 0);
        }
    }

    #[test]
    fn all_off_clears_every_mode() {
        let mut t = task(false);
        let cmds: Vec<Command> = (0..8u8)
            .map(|ch| {
                if ch % 2 == 0 {
                    set(ch, manual(true))
                } else {
                    set(ch, toggle::setting(1.0, RATE_HZ).mode())
                }
            })
            .collect();
        assert_eq!(step(&mut t, &cmds).outputs, 0xff);
        let s = step(&mut t, &[Command::AllOff]);
        assert_eq!(s.outputs, 0);
        assert_eq!(s.modes, [manual(false); CHANNELS]);
    }

    #[test]
    fn commands_apply_in_order_within_a_cycle() {
        let mut t = task(false);
        let s = step(
            &mut t,
            &[set(0, manual(true)), Command::AllOff, set(1, manual(true))],
        );
        assert_eq!(s.outputs, 0b10);
    }

    #[test]
    fn invalid_commands_are_harmless() {
        let mut t = task(false);
        let s = step(
            &mut t,
            &[
                set(8, manual(true)),
                set(255, manual(true)),
                set(
                    3,
                    OutputMode::Toggle {
                        half_period_cycles: 0,
                    },
                ),
            ],
        );
        assert_eq!(s.outputs, 0b1000);
        // Half period 0 behaves as 1.
        assert_eq!(step(&mut t, &[]).outputs, 0);
        assert_eq!(step(&mut t, &[]).outputs, 0b1000);
    }

    #[test]
    fn loopback_inputs_follow_outputs_one_cycle_late() {
        let mut t = task(true);
        let s = step(&mut t, &[set(5, manual(true))]);
        assert_eq!((s.outputs, s.inputs), (0b10_0000, 0));
        let s = step(&mut t, &[set(5, manual(false))]);
        assert_eq!((s.outputs, s.inputs), (0, 0b10_0000));
        assert_eq!(step(&mut t, &[]).inputs, 0);
    }

    #[test]
    fn loopback_follows_fastest_toggle() {
        let mut t = task(true);
        let first = step(&mut t, &[set(6, toggle::setting(50.0, RATE_HZ).mode())]);
        let mut prev_out = first.outputs;
        for _ in 0..10 {
            let s = step(&mut t, &[]);
            assert_eq!(s.inputs, prev_out);
            prev_out = s.outputs;
        }
    }

    #[test]
    fn shutdown_step_ignores_modes() {
        let mut t = task(false);
        step(
            &mut t,
            &[
                set(0, manual(true)),
                set(1, toggle::setting(50.0, RATE_HZ).mode()),
            ],
        );
        let s = t.shutdown_step(CycleStats::default());
        assert_eq!(s.outputs, 0);
        assert_eq!(t.backend().bus_outputs(), 0);
    }

    #[test]
    fn cycle_counter_and_timing_pass_through() {
        let mut t = task(false);
        let timing = CycleStats {
            overruns: 7,
            ..CycleStats::default()
        };
        for n in 0..3 {
            assert_eq!(t.next_cycle(), n);
            let s = t.step([], timing);
            assert_eq!(s.cycle, n);
            assert_eq!(s.timing, timing);
        }
    }

    #[test]
    fn drop_writes_outputs_off() {
        /// Records (number of sends, last bits sent).
        struct Rec(std::rc::Rc<std::cell::Cell<(u8, u8)>>, u8);
        impl IoBackend for Rec {
            fn receive(&mut self) {}
            fn inputs(&self) -> u8 {
                0
            }
            fn set_outputs(&mut self, bits: u8) {
                self.1 = bits;
            }
            fn send(&mut self) {
                let (sends, _) = self.0.get();
                self.0.set((sends + 1, self.1));
            }
            fn bus_state(&self) -> vc_api::BusState {
                vc_api::BusState::default()
            }
        }

        let bus = std::rc::Rc::new(std::cell::Cell::new((0, 0)));
        let mut t = CyclicTask::new(Rec(bus.clone(), 0));
        t.step([set(0, manual(true))], CycleStats::default());
        assert_eq!(bus.get(), (1, 1));
        drop(t);
        assert_eq!(bus.get(), (2, 0));
    }
}
