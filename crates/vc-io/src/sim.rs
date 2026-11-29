use vc_api::{BusState, SlaveState};
use vc_config::{Direction, ResolvedBus, Scale};

use crate::{BusTime, IoBackend};

/// How a linked input follows its output.
#[derive(Clone, Debug)]
enum Convert {
    /// Same raw value.
    Copy,
    /// Through both terminals' catalogue scalings, which say what a raw
    /// value is electrically: the output's raw value becomes volts, and
    /// the input terminal turns those volts into its own raw value.
    Scaled { from: Scale, to: Scale },
}

#[derive(Clone, Debug)]
struct Link {
    from: usize,
    to: usize,
    convert: Convert,
    /// Share of the gap to the output closed each cycle: 1 follows at
    /// once, less is a first-order lag.
    alpha: f32,
    /// Where the lagging input is, in the output's electrical units (raw
    /// for a copied link).
    value: f32,
}

/// Where an actuator is, in milliseconds of travel from rest.
#[derive(Clone, Copy, Debug)]
struct Actuator {
    output: usize,
    actuated_input: usize,
    rest_input: usize,
    travel_ms: u32,
    position_ms: u32,
}

/// How fast a pump is, in milliseconds of spin-up from stopped. It spins
/// up one cycle a cycle and down `accel_ms / rundown_ms` cycles a cycle,
/// counted in microseconds so neither rate rounds to zero.
#[derive(Clone, Copy, Debug)]
struct Pump {
    output: usize,
    at_speed_input: usize,
    accelerating_input: Option<usize>,
    /// Full speed, in µs of spin-up.
    full_us: u64,
    /// Spin-down per cycle, in µs of spin-up.
    down_us: u64,
    speed_us: u64,
}

/// An RF generator: forward power, in the setpoint's electrical units
/// (volts on the bench), follows the setpoint while RF is on.
#[derive(Clone, Debug)]
struct Rf {
    rf_on: usize,
    setpoint: usize,
    forward: usize,
    reflected: Option<usize>,
    rf_status: Option<usize>,
    /// Electrical scales: the setpoint's (raw to volts) and each input's
    /// (volts to raw). `None` copies raw values instead.
    scales: Option<(Scale, Scale, Option<Scale>)>,
    reflected_share: f32,
    alpha: f32,
    value: f32,
}

/// A vessel: the common logarithm of its pressure moves down while the
/// pump valve's output is on and up while the vent valve's is.
#[derive(Clone, Debug)]
struct Vessel {
    gauge: usize,
    pump: usize,
    vent: usize,
    /// Volts at a pressure of 1, and per decade above it.
    offset_v: f32,
    volts_per_decade: f32,
    /// The gauge input's electrical scale (volts to raw); `None` writes
    /// the volts as the raw value.
    scale: Option<Scale>,
    log_base: f32,
    log_atmosphere: f32,
    /// Decades per cycle, each way.
    down: f32,
    up: f32,
    log_pressure: f32,
}

/// An in-memory bus that is always operational, built from the same
/// resolved bus as the real one.
///
/// Inputs follow outputs through the bus file's `[[sim.link]]` entries.
/// Like the real bus, outputs written in one cycle's `send` become visible
/// at linked inputs at the next cycle's `receive`. Unlinked inputs read
/// their `[[sim.input]]` value, or 0, unless forced.
#[derive(Debug)]
pub struct SimBackend {
    is_input: Box<[bool]>,
    /// Lowest and highest raw value each signal's type can carry.
    range: Box<[(i32, i32)]>,
    links: Box<[Link]>,
    forced: Box<[Option<i32>]>,
    /// What each input reads with nothing driving it.
    presets: Box<[i32]>,
    inputs: Box<[i32]>,
    pending: Box<[i32]>,
    on_bus: Box<[i32]>,
    actuators: Box<[Actuator]>,
    pumps: Box<[Pump]>,
    rf: Box<[Rf]>,
    vessels: Box<[Vessel]>,
    slaves: u16,
    cycle_ms: u32,
    /// Process-data exchanges so far (`receive` calls).
    exchanges: u64,
}

impl SimBackend {
    /// A simulated bus with every output at 0. With `loopback` false the
    /// bus file's links and actuators are ignored and inputs do not follow
    /// outputs.
    pub fn new(bus: &ResolvedBus, loopback: bool) -> Self {
        let n = bus.signals.len();
        // The catalogue scale, not the bus file's override: an output
        // rescaled to sccm still puts volts on the wire.
        let electrical = |signal: usize| {
            let slave = &bus.slaves[bus.signals[signal].slave];
            let def = slave.terminal.signals.get(signal - slave.signals.start);
            def.and_then(|d| d.scale.as_ref())
        };
        let links = bus.sim_links.iter().filter(|_| loopback).map(|l| {
            let convert = match (electrical(l.from), electrical(l.to)) {
                (Some(from), Some(to)) => Convert::Scaled {
                    from: from.clone(),
                    to: to.clone(),
                },
                _ => Convert::Copy,
            };
            // A discrete first-order lag with time constant `lag_ms`.
            let cycle = bus.cycle_ms.max(1) as f32;
            Link {
                from: l.from,
                to: l.to,
                convert,
                alpha: cycle / (cycle + l.lag_ms as f32),
                value: 0.0,
            }
        });
        let mut presets = vec![0; n];
        if loopback {
            for input in &bus.sim_inputs {
                presets[input.signal] = input.raw;
            }
        }
        Self {
            is_input: bus
                .signals
                .iter()
                .map(|s| s.direction == Direction::Input)
                .collect(),
            range: bus.signals.iter().map(|s| s.raw_type.range()).collect(),
            links: links.collect(),
            forced: vec![None; n].into(),
            inputs: presets.clone().into(),
            presets: presets.into(),
            pending: vec![0; n].into(),
            on_bus: vec![0; n].into(),
            actuators: bus
                .sim_actuators
                .iter()
                .filter(|_| loopback)
                .map(|a| Actuator {
                    output: a.output,
                    actuated_input: a.actuated_input,
                    rest_input: a.rest_input,
                    travel_ms: a.travel_ms,
                    position_ms: 0,
                })
                .collect(),
            pumps: bus
                .sim_pumps
                .iter()
                .filter(|_| loopback)
                .map(|p| {
                    let cycle_us = u64::from(bus.cycle_ms) * 1000;
                    let full_us = u64::from(p.accel_ms) * 1000;
                    Pump {
                        output: p.output,
                        at_speed_input: p.at_speed_input,
                        accelerating_input: p.accelerating_input,
                        full_us,
                        down_us: (cycle_us * full_us / (u64::from(p.rundown_ms) * 1000)).max(1),
                        speed_us: 0,
                    }
                })
                .collect(),
            rf: bus
                .sim_rf
                .iter()
                .filter(|_| loopback)
                .map(|g| {
                    let scales = match (electrical(g.setpoint), electrical(g.forward)) {
                        (Some(from), Some(to)) => Some((
                            from.clone(),
                            to.clone(),
                            g.reflected.and_then(electrical).cloned(),
                        )),
                        _ => None,
                    };
                    let cycle = bus.cycle_ms.max(1) as f32;
                    Rf {
                        rf_on: g.rf_on,
                        setpoint: g.setpoint,
                        forward: g.forward,
                        reflected: g.reflected,
                        rf_status: g.rf_status,
                        scales,
                        reflected_share: g.reflected_pct / 100.0,
                        alpha: cycle / (cycle + g.lag_ms as f32),
                        value: 0.0,
                    }
                })
                .collect(),
            vessels: bus
                .sim_vessels
                .iter()
                .filter(|_| loopback)
                .map(|v| {
                    let cycle_s = bus.cycle_ms.max(1) as f32 / 1000.0;
                    Vessel {
                        gauge: v.gauge,
                        pump: v.pump,
                        vent: v.vent,
                        offset_v: v.offset_v,
                        volts_per_decade: v.volts_per_decade,
                        scale: electrical(v.gauge).cloned(),
                        log_base: v.base.log10(),
                        log_atmosphere: v.atmosphere.log10(),
                        down: v.pump_decades_per_s * cycle_s,
                        up: v.vent_decades_per_s * cycle_s,
                        log_pressure: v.start.log10(),
                    }
                })
                .collect(),
            slaves: u16::try_from(bus.slaves.len()).unwrap_or(u16::MAX),
            cycle_ms: bus.cycle_ms,
            exchanges: 0,
        }
    }

    /// Hold input `signal` at `raw` (clamped to its type) whatever its
    /// link says, or release it with `None`. Takes effect at the next
    /// `receive`. Ignored for outputs and unknown signals.
    pub fn force_input(&mut self, signal: usize, raw: Option<i32>) {
        if self.is_input.get(signal) == Some(&true) {
            let (lo, hi) = self.range[signal];
            self.forced[signal] = raw.map(|r| r.clamp(lo, hi));
            if raw.is_none() {
                // Back to its preset unless a link sets it at the next
                // `receive`.
                self.inputs[signal] = self.presets[signal];
            }
        }
    }

    /// The raw value of output `signal` as last sent onto the simulated
    /// bus; 0 for inputs and unknown signals.
    pub fn bus_output(&self, signal: usize) -> i32 {
        self.on_bus.get(signal).copied().unwrap_or(0)
    }
}

impl IoBackend for SimBackend {
    fn receive(&mut self) {
        self.exchanges += 1;
        // An actuator moves one cycle's worth toward where the output sent
        // last cycle points it. Its inputs are on only at the ends.
        for a in &mut self.actuators {
            if self.on_bus[a.output] != 0 {
                a.position_ms = a.position_ms.saturating_add(self.cycle_ms).min(a.travel_ms);
            } else {
                a.position_ms = a.position_ms.saturating_sub(self.cycle_ms);
            }
            self.inputs[a.actuated_input] = i32::from(a.position_ms == a.travel_ms);
            self.inputs[a.rest_input] = i32::from(a.position_ms == 0);
        }
        // A pump spins up while its start output is on, down while off.
        let cycle_us = u64::from(self.cycle_ms) * 1000;
        for p in &mut self.pumps {
            let on = self.on_bus[p.output] != 0;
            p.speed_us = if on {
                (p.speed_us + cycle_us).min(p.full_us)
            } else {
                p.speed_us.saturating_sub(p.down_us)
            };
            let full = p.speed_us == p.full_us;
            self.inputs[p.at_speed_input] = i32::from(full);
            if let Some(input) = p.accelerating_input {
                self.inputs[input] = i32::from(on && !full);
            }
        }
        // An RF generator: forward follows the setpoint while RF is on.
        for g in &mut self.rf {
            let on = self.on_bus[g.rf_on] != 0;
            let out = self.on_bus[g.setpoint];
            let target = match (&g.scales, on) {
                (_, false) => 0.0,
                (Some((from, _, _)), true) => from.to_eng(out),
                (None, true) => out as f32,
            };
            g.value += g.alpha * (target - g.value);
            let reflected = g.value * g.reflected_share;
            let (forward_raw, reflected_raw) = match &g.scales {
                Some((_, to, refl)) => (
                    to.to_raw(g.value),
                    refl.as_ref()
                        .map_or(reflected.round() as i32, |s| s.to_raw(reflected)),
                ),
                None => (g.value.round() as i32, reflected.round() as i32),
            };
            let (lo, hi) = self.range[g.forward];
            self.inputs[g.forward] = forward_raw.clamp(lo, hi);
            if let Some(input) = g.reflected {
                let (lo, hi) = self.range[input];
                self.inputs[input] = reflected_raw.clamp(lo, hi);
            }
            if let Some(input) = g.rf_status {
                self.inputs[input] = i32::from(on);
            }
        }
        // A vessel: venting wins over pumping, and with neither it holds.
        for v in &mut self.vessels {
            if self.on_bus[v.vent] != 0 {
                v.log_pressure = (v.log_pressure + v.up).min(v.log_atmosphere);
            } else if self.on_bus[v.pump] != 0 {
                v.log_pressure = (v.log_pressure - v.down).max(v.log_base);
            }
            let volts = v.offset_v + v.volts_per_decade * v.log_pressure;
            let raw = match &v.scale {
                Some(scale) => scale.to_raw(volts),
                None => volts.round() as i32,
            };
            let (lo, hi) = self.range[v.gauge];
            self.inputs[v.gauge] = raw.clamp(lo, hi);
        }
        for link in &mut self.links {
            let out = self.on_bus[link.from];
            let (lo, hi) = self.range[link.to];
            let value = match &link.convert {
                Convert::Copy if link.alpha >= 1.0 => out,
                Convert::Copy => {
                    link.value += link.alpha * (out as f32 - link.value);
                    link.value.round() as i32
                }
                Convert::Scaled { from, to } => {
                    let target = from.to_eng(out);
                    link.value += link.alpha * (target - link.value);
                    to.to_raw(link.value)
                }
            };
            self.inputs[link.to] = value.clamp(lo, hi);
        }
        for (input, forced) in self.inputs.iter_mut().zip(&self.forced) {
            if let Some(raw) = forced {
                *input = *raw;
            }
        }
    }

    fn read_inputs(&self, image: &mut [i32]) {
        let signals = self.inputs.iter().zip(&self.is_input);
        for (slot, (value, is_input)) in image.iter_mut().zip(signals) {
            if *is_input {
                *slot = *value;
            }
        }
    }

    fn write_outputs(&mut self, image: &[i32]) {
        let signals = self.pending.iter_mut().zip(&self.is_input).zip(&self.range);
        for (slot, ((pending, is_input), (lo, hi))) in image.iter().zip(signals) {
            if !*is_input {
                *pending = (*slot).clamp(*lo, *hi);
            }
        }
    }

    fn send(&mut self) {
        self.on_bus.copy_from_slice(&self.pending);
    }

    fn bus_state(&self) -> BusState {
        BusState {
            link_up: true,
            slaves_responding: self.slaves,
            al_states: BusState::AL_OP,
            wkc_ok: true,
        }
    }

    fn bus_time(&self) -> BusTime {
        let cycles = self.exchanges.saturating_sub(1);
        BusTime(cycles.saturating_mul(u64::from(self.cycle_ms)) * 1_000_000)
    }

    fn slave_states(&self, states: &mut [SlaveState]) {
        states.fill(SlaveState::OP);
    }
}

#[cfg(test)]
mod tests {
    use vc_config::{BENCH_CONFIG, Catalogue, resolve};

    use super::*;

    fn bench() -> ResolvedBus {
        resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap()
    }

    struct Rig {
        bus: ResolvedBus,
        sim: SimBackend,
        image: Vec<i32>,
    }

    impl Rig {
        fn new(bus: ResolvedBus, loopback: bool) -> Self {
            Self {
                sim: SimBackend::new(&bus, loopback),
                image: vec![0; bus.signals.len()],
                bus,
            }
        }

        fn id(&self, name: &str) -> usize {
            self.bus.signal(name).unwrap()
        }

        /// One cycle that writes `outputs`; returns nothing, read inputs
        /// with `get`.
        fn cycle(&mut self, outputs: &[(&str, i32)]) {
            self.sim.receive();
            self.sim.read_inputs(&mut self.image);
            for (name, raw) in outputs {
                let id = self.id(name);
                self.image[id] = *raw;
            }
            self.sim.write_outputs(&self.image);
            self.sim.send();
        }

        fn get(&self, name: &str) -> i32 {
            self.image[self.id(name)]
        }
    }

    /// The pressure the demo tool's gauge input reads, in Torr: 6 V at
    /// 1 Torr and 1 V per decade, with 32767 at 10 V.
    fn torr(rig: &Rig) -> f32 {
        let volts = rig.get("ai.ch1.value") as f32 / 32767.0 * 10.0;
        10f32.powf(volts - 6.0)
    }

    #[test]
    fn a_vessel_pumps_down_vents_and_holds() {
        let bus = resolve(
            "bus.toml",
            vc_config::DEMO_BUS,
            &Catalogue::builtin().unwrap(),
        )
        .unwrap();
        let mut rig = Rig::new(bus, true);
        let near = |rig: &Rig, want: f32| {
            let got = torr(rig);
            // An output takes a cycle to reach the bus, which is 2 % of
            // a reading at a decade a second.
            assert!((got / want - 1.0).abs() < 0.06, "{got} Torr, not {want}");
        };
        // It starts at atmosphere and holds there with both valves shut.
        for _ in 0..50 {
            rig.cycle(&[]);
        }
        near(&rig, 760.0);

        // The roughing valve's output on: a decade a second, at 10 ms a
        // cycle. One cycle to reach the bus, then 100 for the decade.
        let pump = [("do.ch1", 1)];
        for _ in 0..101 {
            rig.cycle(&pump);
        }
        near(&rig, 76.0);
        for _ in 0..200 {
            rig.cycle(&pump);
        }
        near(&rig, 0.76);
        // With neither it holds. An output stays as last written, so it
        // is switched off by name.
        for _ in 0..300 {
            rig.cycle(&[("do.ch1", 0)]);
        }
        near(&rig, 0.76);
        // It stops at its base, 1 mTorr.
        for _ in 0..1000 {
            rig.cycle(&pump);
        }
        near(&rig, 1e-3);

        // The vent valve's output on: two decades a second, to atmosphere
        // and no further.
        let vent = [("do.ch1", 0), ("do_h2.ch2", 1)];
        for _ in 0..101 {
            rig.cycle(&vent);
        }
        near(&rig, 0.1);
        for _ in 0..1000 {
            rig.cycle(&vent);
        }
        near(&rig, 760.0);
        // Both on: venting wins.
        for _ in 0..300 {
            rig.cycle(&[("do.ch1", 1), ("do_h2.ch2", 1)]);
        }
        near(&rig, 760.0);
    }

    #[test]
    fn a_forced_gauge_holds_over_the_vessel_and_follows_it_again_after() {
        let bus = resolve(
            "bus.toml",
            vc_config::DEMO_BUS,
            &Catalogue::builtin().unwrap(),
        )
        .unwrap();
        let gauge = bus.signal("ai.ch1.value").unwrap();
        let mut rig = Rig::new(bus, true);
        rig.sim.force_input(gauge, Some(9830));
        for _ in 0..201 {
            rig.cycle(&[("do.ch1", 1)]);
        }
        assert_eq!(rig.get("ai.ch1.value"), 9830);
        // The vessel went on pumping meanwhile: two decades down.
        rig.sim.force_input(gauge, None);
        rig.cycle(&[("do.ch1", 0)]);
        rig.cycle(&[]);
        let got = torr(&rig);
        assert!((got / 7.6 - 1.0).abs() < 0.05, "{got} Torr");
        // Without loopback there is no vessel: the input reads 0.
        let bus = resolve(
            "bus.toml",
            vc_config::DEMO_BUS,
            &Catalogue::builtin().unwrap(),
        )
        .unwrap();
        let mut rig = Rig::new(bus, false);
        rig.cycle(&[]);
        assert_eq!(rig.get("ai.ch1.value"), 0);
    }

    #[test]
    fn digital_loopback_is_one_cycle_late() {
        let mut rig = Rig::new(bench(), true);
        rig.cycle(&[("do.ch1", 1), ("relay.ch3", 1)]);
        assert_eq!((rig.get("di.ch1"), rig.get("di.ch7")), (0, 0));
        rig.cycle(&[("do.ch1", 0)]);
        assert_eq!((rig.get("di.ch1"), rig.get("di.ch7")), (1, 1));
        rig.cycle(&[]);
        assert_eq!((rig.get("di.ch1"), rig.get("di.ch7")), (0, 1));
        // Unlinked inputs stay 0.
        assert_eq!(rig.get("di.ch2"), 0);
    }

    #[test]
    fn analog_loopback_follows_the_voltage_not_the_bus_file_scale() {
        // Channel 1's output is rescaled to sccm in the bus file. Half of
        // full scale is still 5 V on the wire, so the input reads 5 V.
        let text = BENCH_CONFIG.replace(
            "name = \"ao\"\n",
            "name = \"ao\"\n[slave.signal.\"ch1.value\"]\n\
             scale = { raw = [0, 32767], eng = [0.0, 500.0], unit = \"sccm\" }\n",
        );
        let bus = resolve("bench.toml", &text, &Catalogue::builtin().unwrap()).unwrap();
        let mut rig = Rig::new(bus, true);
        rig.cycle(&[("ao.ch1.value", 16384), ("ao.ch2.value", 32767)]);
        rig.cycle(&[]);
        assert_eq!(rig.get("ai.ch1.value"), 16384);
        assert_eq!(rig.get("ai.ch2.value"), 32767);
    }

    #[test]
    fn a_lagging_link_follows_like_a_first_order_lag() {
        // 10 ms cycles, a 90 ms time constant: a tenth of the gap each cycle.
        let text = BENCH_CONFIG.replace(
            "from = \"ao.ch1.value\"\nto = \"ai.ch1.value\"",
            "from = \"ao.ch1.value\"\nto = \"ai.ch1.value\"\nlag_ms = 90",
        );
        let bus = resolve("bench.toml", &text, &Catalogue::builtin().unwrap()).unwrap();
        let mut rig = Rig::new(bus, true);
        rig.cycle(&[("ao.ch1.value", 10_000)]);
        let mut seen = Vec::new();
        for _ in 0..3 {
            rig.cycle(&[("ao.ch1.value", 10_000)]);
            seen.push(rig.get("ai.ch1.value"));
        }
        assert_eq!(seen, [1000, 1900, 2710]);
        for _ in 0..200 {
            rig.cycle(&[("ao.ch1.value", 10_000)]);
        }
        assert_eq!(rig.get("ai.ch1.value"), 10_000, "settles on the output");
        // The other channel, with no lag, follows at once.
        rig.cycle(&[("ao.ch2.value", 5000)]);
        rig.cycle(&[]);
        assert_eq!(rig.get("ai.ch2.value"), 5000);
    }

    #[test]
    fn a_pump_spins_up_while_started_and_runs_down_while_not() {
        // 10 ms cycles: 50 ms to speed, 100 ms to stop.
        let text = BENCH_CONFIG.replace(
            "[[sim.link]]\nfrom = \"relay.ch2\"\nto = \"di.ch6\"\n\n\
             [[sim.link]]\nfrom = \"relay.ch3\"\nto = \"di.ch7\"\n",
            "[[sim.pump]]\noutput = \"do.ch4\"\nat_speed_input = \"di.ch6\"\n\
             accelerating_input = \"di.ch7\"\naccel_ms = 50\nrundown_ms = 100\n",
        );
        let bus = resolve("bench.toml", &text, &Catalogue::builtin().unwrap()).unwrap();
        let mut rig = Rig::new(bus, true);
        let mut seen = Vec::new();
        for n in 0..20 {
            let on = i32::from(n < 8);
            rig.cycle(&[("do.ch4", on)]);
            seen.push((rig.get("di.ch6"), rig.get("di.ch7")));
        }
        // Cycle 0 sends start; it spins for five cycles from cycle 1.
        assert_eq!(
            &seen[..7],
            &[(0, 0), (0, 1), (0, 1), (0, 1), (0, 1), (1, 0), (1, 0)]
        );
        // Off from cycle 8: below speed at once, not accelerating.
        assert_eq!(seen[9], (0, 0));
        assert!(seen[9..].iter().all(|s| *s == (0, 0)));
        // Started again once stopped: the whole spin-up again.
        let mut cycles = 0;
        loop {
            rig.cycle(&[("do.ch4", 1)]);
            cycles += 1;
            if rig.get("di.ch6") == 1 {
                break;
            }
        }
        assert_eq!(cycles, 6, "from stopped after a full rundown");
    }

    #[test]
    fn a_pump_input_with_another_source_is_refused() {
        let text = format!(
            "{BENCH_CONFIG}\n[[sim.pump]]\noutput = \"do.ch4\"\nat_speed_input = \"di.ch6\"\n\
             accel_ms = 50\nrundown_ms = 100\n"
        );
        let err = resolve("bench.toml", &text, &Catalogue::builtin().unwrap()).unwrap_err();
        assert!(err.to_string().contains("already has a source"), "{err}");
    }

    #[test]
    fn an_rf_model_follows_the_setpoint_only_while_rf_is_on() {
        let text = BENCH_CONFIG
            .replace(
                "[[sim.link]]\nfrom = \"ao.ch1.value\"\nto = \"ai.ch1.value\"\n",
                "",
            )
            .replace("[[sim.link]]\nfrom = \"relay.ch1\"\nto = \"di.ch5\"\n", "")
            .replace(
                "[[sim.link]]\nfrom = \"ao.ch2.value\"\nto = \"ai.ch2.value\"\n",
                "[[sim.rf]]\nrf_on = \"do.ch5\"\nsetpoint = \"ao.ch1.value\"\n\
                 forward = \"ai.ch1.value\"\nreflected = \"ai.ch2.value\"\n\
                 rf_status = \"di.ch5\"\nreflected_pct = 10.0\n",
            );
        let bus = resolve("bench.toml", &text, &Catalogue::builtin().unwrap()).unwrap();
        let mut rig = Rig::new(bus, true);
        // A setpoint with RF off gives nothing.
        rig.cycle(&[("ao.ch1.value", 20000)]);
        rig.cycle(&[("ao.ch1.value", 20000)]);
        assert_eq!((rig.get("ai.ch1.value"), rig.get("di.ch5")), (0, 0));
        // RF on: forward follows at once with no lag, a tenth reflected.
        rig.cycle(&[("ao.ch1.value", 20000), ("do.ch5", 1)]);
        rig.cycle(&[("ao.ch1.value", 20000), ("do.ch5", 1)]);
        assert_eq!(rig.get("ai.ch1.value"), 20000);
        assert_eq!(rig.get("ai.ch2.value"), 2000);
        assert_eq!(rig.get("di.ch5"), 1);
        rig.cycle(&[("ao.ch1.value", 20000), ("do.ch5", 0)]);
        rig.cycle(&[]);
        assert_eq!((rig.get("ai.ch1.value"), rig.get("di.ch5")), (0, 0));
    }

    #[test]
    fn lag_is_refused_on_a_digital_link() {
        let text = BENCH_CONFIG.replace(
            "from = \"do.ch1\"\nto = \"di.ch1\"",
            "from = \"do.ch1\"\nto = \"di.ch1\"\nlag_ms = 50",
        );
        let err = resolve("bench.toml", &text, &Catalogue::builtin().unwrap()).unwrap_err();
        assert!(err.to_string().contains("`lag_ms`"), "{err}");
    }

    #[test]
    fn outputs_reach_the_bus_only_on_send_and_are_clamped_to_their_type() {
        let mut rig = Rig::new(bench(), true);
        let (ao, relay) = (rig.id("ao.ch1.value"), rig.id("relay.ch1"));
        rig.image[ao] = 100_000;
        rig.image[relay] = 7;
        rig.sim.write_outputs(&rig.image);
        assert_eq!(rig.sim.bus_output(ao), 0);
        rig.sim.send();
        assert_eq!(rig.sim.bus_output(ao), i32::from(i16::MAX));
        assert_eq!(rig.sim.bus_output(relay), 1);
        assert_eq!(rig.sim.bus_output(9999), 0);
    }

    #[test]
    fn writing_an_input_slot_does_nothing() {
        let mut rig = Rig::new(bench(), true);
        rig.cycle(&[("di.ch2", 1)]);
        rig.cycle(&[]);
        assert_eq!(rig.get("di.ch2"), 0);
    }

    #[test]
    fn no_loopback_means_inputs_do_not_follow() {
        let mut rig = Rig::new(bench(), false);
        rig.cycle(&[("do.ch1", 1)]);
        rig.cycle(&[]);
        assert_eq!(rig.get("di.ch1"), 0);
    }

    #[test]
    fn forced_inputs_override_links_until_released() {
        let mut rig = Rig::new(bench(), true);
        let (error, di1, do1) = (rig.id("tc.ch3.error"), rig.id("di.ch1"), rig.id("do.ch1"));
        rig.sim.force_input(error, Some(5));
        rig.sim.force_input(di1, Some(1));
        rig.sim.force_input(do1, Some(1));
        rig.cycle(&[]);
        assert_eq!((rig.get("tc.ch3.error"), rig.get("di.ch1")), (1, 1));
        assert_eq!(rig.sim.bus_output(do1), 0);
        rig.sim.force_input(di1, None);
        rig.sim.force_input(error, None);
        rig.cycle(&[]);
        assert_eq!((rig.get("tc.ch3.error"), rig.get("di.ch1")), (0, 0));
    }

    #[test]
    fn short_images_are_tolerated() {
        let mut sim = SimBackend::new(&bench(), true);
        let mut image = [1; 3];
        sim.receive();
        sim.read_inputs(&mut image);
        sim.write_outputs(&image);
        sim.send();
        assert_eq!(sim.bus_output(0), 1);
    }

    #[test]
    fn always_operational_with_every_slave() {
        let state = SimBackend::new(&bench(), true).bus_state();
        assert!(state.is_operational());
        assert_eq!(state.slaves_responding, 7);
    }
}
