use vc_config::{Direction, ResolvedBus, Scale};
use vc_io::{BusState, BusTime, IoBackend, SlaveState};

use crate::sim_port::{InstrumentFault, SimInstrument, SimPort};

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
    /// `value` as the input's raw value, before anything forces the input.
    raw: i32,
}

impl Link {
    /// One cycle towards the output at `out`; `range` is the input's.
    fn step(&mut self, out: i32, (lo, hi): (i32, i32)) {
        let raw = match &self.convert {
            Convert::Copy if self.alpha >= 1.0 => out,
            Convert::Copy => {
                self.value += self.alpha * (out as f32 - self.value);
                self.value.round() as i32
            }
            Convert::Scaled { from, to } => {
                self.value += self.alpha * (from.to_eng(out) - self.value);
                to.to_raw(self.value)
            }
        };
        self.raw = raw.clamp(lo, hi);
    }
}

/// Where an actuator is, in milliseconds of travel from rest.
#[derive(Clone, Copy, Debug)]
struct Actuator {
    output: usize,
    /// Its switches: actuated, then at rest. `None` for a valve that a
    /// chamber names and the bus file gives no `[[sim.actuator]]`.
    switches: Option<(usize, usize)>,
    travel_ms: u32,
    position_ms: u32,
}

impl Actuator {
    /// A valve lets gas through while it is off its seat, not in proportion
    /// to its position (D187).
    fn off_seat(&self) -> bool {
        self.position_ms > 0
    }
}

/// The actuator of `output`, made with no switches and no travel time when
/// the bus file has none.
fn actuator_of(actuators: &mut Vec<Actuator>, output: usize) -> usize {
    let found = actuators.iter().position(|a| a.output == output);
    found.unwrap_or_else(|| {
        actuators.push(Actuator {
            output,
            switches: None,
            // Less than a cycle, so it is at one end or the other.
            travel_ms: 1,
            position_ms: 0,
        });
        actuators.len() - 1
    })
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

/// A log gauge input the simulator writes.
#[derive(Clone, Debug)]
struct LogGauge {
    input: usize,
    /// Volts at a pressure of 1, and per decade above it.
    offset_v: f64,
    volts_per_decade: f64,
    /// The input's electrical scale (volts to raw); `None` writes the
    /// volts as the raw value.
    scale: Option<Scale>,
}

/// A linear gauge input the simulator writes (Goal 13): 10 V at full
/// scale, up to 10.5 V over it.
#[derive(Clone, Debug)]
struct LinearGauge {
    input: usize,
    full_scale: f64,
    scale: Option<Scale>,
}

impl LinearGauge {
    fn raw(&self, torr: f64) -> i32 {
        let volts = (torr / self.full_scale * 10.0).clamp(0.0, 10.5);
        match &self.scale {
            Some(scale) => scale.to_raw(volts as f32),
            None => volts.round() as i32,
        }
    }
}

/// A gas line into a chamber, with its two simulator faults (Goal 13).
#[derive(Clone, Debug)]
struct GasLine {
    /// The MFC's readback and its scale to sccm.
    flow: usize,
    scale: Option<Scale>,
    /// Index into `SimBackend::links` of the MFC, the link that drives
    /// `flow`. With none, the readback is all there is to follow.
    mfc: Option<usize>,
    /// Index into `SimBackend::actuators` of the gas valve.
    valve: usize,
    /// What the MFC measures, in `flow`'s raw values, as the cycle began:
    /// gas is in the chamber the cycle after the MFC lets it through.
    measured: i32,
    /// The share of what the MFC measures that enters, 0 to 1.
    delivers: f64,
    /// sccm that enter whatever the MFC and the valve do.
    passing_sccm: f64,
}

/// A gas line's two simulator faults (Goal 13, D150), as the bus file or
/// the command line sets them: `None` leaves one as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GasFault {
    /// The share of what the MFC reads back that enters, in %.
    pub delivers_pct: Option<f32>,
    /// sccm that enter whatever the MFC and the valve do.
    pub passing_sccm: Option<f32>,
}

/// One standard cubic centimetre per minute in Torr·l/s, at 0 °C.
const TORR_L_PER_S_PER_SCCM: f64 = 760.0 / 1000.0 / 60.0;
/// 0 °C in kelvin.
const ZERO_C_IN_K: f64 = 273.15;

/// A chamber and its foreline (D89): two pressures, in Torr, that follow
/// the gas loads and the pumps. Each cycle is one backward-Euler step of
///
/// ```text
/// Vc·dPc/dt = leak + gas + vent·(atm − Pc) − rough·(Pc − Pf) − turbo·Pc
/// Vf·dPf/dt = rough·(Pc − Pf) + turbo·Pc − pump·(Pf − base)
/// ```
///
/// where `vent`, `rough`, and `turbo` are 0 while their valves are on their
/// seats (whatever their outputs say, D187),
/// and `turbo` is its speed times its spin, held so `turbo·Pc` is at most
/// its throughput, and 0 with the foreline at its limit. A chamber with no
/// turbo, such as a load lock, has `turbo` 0 always.
/// The step is stable at any speed and costs a two-by-two solve.
#[derive(Clone, Debug)]
struct Chamber {
    // A valve is an index into `SimBackend::actuators`.
    gauge: LogGauge,
    fore_gauge: Option<LogGauge>,
    linear_gauge: Option<LinearGauge>,
    /// A gas's Torr·l/s at the chamber's temperature over at 0 °C.
    warmth: f64,
    volume: f64,
    fore_volume: f64,
    atmosphere: f64,
    leak: f64,
    vent: (usize, f64),
    rough: (usize, f64),
    pump_speed: f64,
    pump_base: f64,
    turbo: Option<Turbo>,
    throttle: Option<Throttle>,
    gas: Box<[GasLine]>,
    dt: f64,
    pressure: f64,
    fore_pressure: f64,
}

/// A throttle valve on a chamber's turbo, as [`vc_config::SimThrottle`].
/// Volts cross the terminals through their electrical scales; with none,
/// the volts are the raw value.
#[derive(Clone, Debug)]
struct Throttle {
    setpoint: (usize, Option<Scale>),
    open: usize,
    close: usize,
    pressure: (usize, Option<Scale>),
    position: (usize, Option<Scale>),
    open_input: usize,
    closed_input: usize,
    full_scale: f64,
    /// % a cycle at full travel speed.
    step: f64,
    closed_share: f64,
    /// % open.
    at: f64,
}

/// How fast the simulated valve's own loop moves it, in % a second for a
/// pressure e times its set point. Quick enough to settle in about a
/// second on the demo chamber, slow enough not to ring.
const THROTTLE_GAIN: f64 = 100.0;

impl Throttle {
    /// One cycle of the valve, with the chamber at `pressure` Torr and the
    /// outputs as sent: a manual line moves it at full speed (both lines
    /// on hold it where it is), otherwise its own loop moves it towards
    /// its set point. A set point of 0 opens it.
    fn step(&mut self, on_bus: &[i32], pressure: f64, dt: f64) {
        let volts = |(signal, scale): &(usize, Option<Scale>)| {
            let raw = on_bus[*signal];
            f64::from(scale.as_ref().map_or(raw as f32, |s| s.to_eng(raw)))
        };
        let (open, close) = (on_bus[self.open] != 0, on_bus[self.close] != 0);
        let delta = match (open, close) {
            (true, true) => 0.0,
            (true, false) => self.step,
            (false, true) => -self.step,
            (false, false) => {
                let setpoint = volts(&self.setpoint).clamp(0.0, 10.0) / 10.0 * self.full_scale;
                if setpoint <= 0.0 {
                    self.step
                } else {
                    let error = (pressure.max(1e-12) / setpoint).ln();
                    (THROTTLE_GAIN * error * dt).clamp(-self.step, self.step)
                }
            }
        };
        self.at = (self.at + delta).clamp(0.0, 100.0);
    }

    /// The share of the turbo's speed that gets through.
    fn share(&self) -> f64 {
        let open = self.at / 100.0;
        self.closed_share + (1.0 - self.closed_share) * open * open
    }

    /// Write its four inputs for the chamber at `pressure` Torr.
    fn write(&self, inputs: &mut [i32], range: &[(i32, i32)], pressure: f64) {
        let mut put = |(signal, scale): &(usize, Option<Scale>), volts: f64| {
            let raw = match scale {
                Some(s) => s.to_raw(volts as f32),
                None => volts.round() as i32,
            };
            let (lo, hi) = range[*signal];
            inputs[*signal] = raw.clamp(lo, hi);
        };
        put(
            &self.pressure,
            (pressure / self.full_scale * 10.0).clamp(0.0, 10.0),
        );
        put(&self.position, self.at / 10.0);
        inputs[self.open_input] = i32::from(self.at >= 100.0);
        inputs[self.closed_input] = i32::from(self.at <= 0.0);
    }
}

/// A chamber's turbo pump, as [`vc_config::SimTurbo`].
#[derive(Clone, Copy, Debug)]
struct Turbo {
    /// Index into `SimBackend::pumps`.
    pump: usize,
    /// Indices into `SimBackend::actuators`.
    gate: usize,
    fore: usize,
    speed: f64,
    max_foreline: f64,
    max_throughput: f64,
}

impl LogGauge {
    fn raw(&self, torr: f64) -> i32 {
        let volts = self.offset_v + self.volts_per_decade * torr.max(1e-15).log10();
        match &self.scale {
            Some(scale) => scale.to_raw(volts as f32),
            None => volts.round() as i32,
        }
    }
}

/// An in-memory bus that is always operational, built from the same
/// resolved bus as the real one.
///
/// Inputs follow outputs through the bus file's `[[sim.link]]` entries.
/// Like the real bus, outputs written in one cycle's `send` become visible
/// at linked inputs at the next cycle's `receive`. Unlinked inputs read
/// their `[[sim.input]]` value, or 0, unless forced. A serial port has its
/// terminal's side of the handshake and simulated instruments behind it.
///
/// Each `receive` is one cycle of the plant in three layers (D187):
/// actuation moves what the outputs drive, physics steps the chambers from
/// where those things are, and sensing writes the inputs from the result.
/// Only sensing writes an input, so a wrong reading never changes the plant.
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
    chambers: Box<[Chamber]>,
    ports: Box<[SimPort]>,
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
                raw: 0,
            }
        });
        let links: Box<[Link]> = links.collect();
        let mut actuators: Vec<Actuator> = bus
            .sim_actuators
            .iter()
            .filter(|_| loopback)
            .map(|a| Actuator {
                output: a.output,
                switches: Some((a.actuated_input, a.rest_input)),
                travel_ms: a.travel_ms,
                position_ms: 0,
            })
            .collect();
        let mut presets = vec![0; n];
        if loopback {
            for input in &bus.sim_inputs {
                presets[input.signal] = input.raw;
            }
        }
        let chambers = bus
            .sim_chambers
            .iter()
            .filter(|_| loopback)
            .map(|c| {
                let mut valve = |output| actuator_of(&mut actuators, output);
                let gauge = |g: &vc_config::SimLogGauge| LogGauge {
                    input: g.input,
                    offset_v: f64::from(g.offset_v),
                    volts_per_decade: f64::from(g.volts_per_decade),
                    scale: electrical(g.input).cloned(),
                };
                let start = f64::from(c.start);
                let dt = f64::from(bus.cycle_ms.max(1)) / 1000.0;
                let throttle = c.throttle.map(|t| {
                    let with_scale = |s: usize| (s, electrical(s).cloned());
                    Throttle {
                        setpoint: with_scale(t.setpoint),
                        open: t.open,
                        close: t.close,
                        pressure: with_scale(t.pressure),
                        position: with_scale(t.position),
                        open_input: t.open_input,
                        closed_input: t.closed_input,
                        full_scale: f64::from(t.full_scale),
                        step: 100.0 * dt * 1000.0 / f64::from(t.travel_ms.max(1)),
                        closed_share: f64::from(t.closed_pct) / 100.0,
                        at: 0.0,
                    }
                });
                Chamber {
                    gauge: gauge(&c.gauge),
                    fore_gauge: c.foreline.gauge.as_ref().map(gauge),
                    linear_gauge: c.linear_gauge.map(|g| LinearGauge {
                        input: g.input,
                        full_scale: f64::from(g.full_scale),
                        scale: electrical(g.input).cloned(),
                    }),
                    warmth: (ZERO_C_IN_K + f64::from(c.temperature_c)) / ZERO_C_IN_K,
                    volume: f64::from(c.volume_l),
                    fore_volume: f64::from(c.foreline.volume_l),
                    atmosphere: f64::from(c.atmosphere),
                    leak: f64::from(c.leak),
                    vent: (valve(c.vent.valve), f64::from(c.vent.conductance)),
                    rough: (valve(c.rough.valve), f64::from(c.rough.conductance)),
                    pump_speed: f64::from(c.foreline.pump_speed),
                    pump_base: f64::from(c.foreline.pump_base),
                    turbo: c.turbo.map(|t| Turbo {
                        pump: t.pump,
                        gate: valve(t.gate),
                        fore: valve(t.fore),
                        speed: f64::from(t.speed),
                        max_foreline: f64::from(t.max_foreline),
                        max_throughput: f64::from(t.max_throughput),
                    }),
                    throttle,
                    gas: c
                        .gas
                        .iter()
                        .map(|g| GasLine {
                            flow: g.flow,
                            scale: bus.signals[g.flow].scale.clone(),
                            mfc: links.iter().position(|l| l.to == g.flow),
                            valve: valve(g.valve),
                            measured: 0,
                            delivers: f64::from(g.delivers_pct) / 100.0,
                            passing_sccm: f64::from(g.passing_sccm),
                        })
                        .collect(),
                    dt: f64::from(bus.cycle_ms.max(1)) / 1000.0,
                    pressure: start,
                    fore_pressure: start,
                }
            })
            .collect();
        Self {
            is_input: bus
                .signals
                .iter()
                .map(|s| s.direction == Direction::Input)
                .collect(),
            range: bus.signals.iter().map(|s| s.raw_type.range()).collect(),
            forced: vec![None; n].into(),
            inputs: presets.clone().into(),
            presets: presets.into(),
            pending: vec![0; n].into(),
            on_bus: vec![0; n].into(),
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
            chambers,
            links,
            actuators: actuators.into(),
            ports: bus
                .ports
                .iter()
                .enumerate()
                .map(|(n, p)| SimPort::new(bus, n, p, loopback))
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

    /// Set the faults of the gas line whose MFC readback is input `flow`,
    /// in every chamber (Goal 13, D150). False when no line reads it.
    pub fn set_gas_fault(&mut self, flow: usize, fault: GasFault) -> bool {
        let mut found = false;
        for line in self
            .chambers
            .iter_mut()
            .flat_map(|c| c.gas.iter_mut())
            .filter(|g| g.flow == flow)
        {
            if let Some(pct) = fault.delivers_pct {
                line.delivers = f64::from(pct.max(0.0)) / 100.0;
            }
            if let Some(sccm) = fault.passing_sccm {
                line.passing_sccm = f64::from(sccm.max(0.0));
            }
            found = true;
        }
        found
    }

    /// Make instrument `instrument` of
    /// [`ResolvedBus::instruments`] do `fault` from now on. False when there
    /// is no such instrument.
    pub fn set_instrument_fault(&mut self, instrument: usize, fault: InstrumentFault) -> bool {
        let found = self.instrument(instrument);
        found.map(|i| i.fault = fault).is_some()
    }

    /// Leave `value` in `register` of an instrument that is only its
    /// registers, as one that was set up before the program started. False
    /// when it has no such register, or the instrument has a model.
    pub fn set_instrument_register(
        &mut self,
        instrument: usize,
        register: u16,
        value: u16,
    ) -> bool {
        let found = self.instrument(instrument);
        found.is_some_and(|i| i.set_register(register, value))
    }

    /// Turn that instrument off and on: what it holds in RAM is gone. False
    /// when there is no such instrument.
    pub fn power_cycle_instrument(&mut self, instrument: usize) -> bool {
        let found = self.instrument(instrument);
        found.map(SimInstrument::power_cycle).is_some()
    }

    fn instrument(&mut self, n: usize) -> Option<&mut SimInstrument> {
        let mut all = self.ports.iter_mut().flat_map(|p| p.instruments.iter_mut());
        all.nth(n)
    }

    /// The first layer: each thing an output drives moves one cycle towards
    /// where the output sent last cycle points it.
    fn actuate(&mut self) {
        for a in &mut self.actuators {
            a.position_ms = if self.on_bus[a.output] != 0 {
                a.position_ms.saturating_add(self.cycle_ms).min(a.travel_ms)
            } else {
                a.position_ms.saturating_sub(self.cycle_ms)
            };
        }
        // A pump spins up while its start output is on, down while off.
        let cycle_us = u64::from(self.cycle_ms) * 1000;
        for p in &mut self.pumps {
            p.speed_us = if self.on_bus[p.output] != 0 {
                (p.speed_us + cycle_us).min(p.full_us)
            } else {
                p.speed_us.saturating_sub(p.down_us)
            };
        }
        // An RF generator's forward power follows the setpoint while RF is
        // on.
        for g in &mut self.rf {
            let out = self.on_bus[g.setpoint];
            let target = match (&g.scales, self.on_bus[g.rf_on] != 0) {
                (_, false) => 0.0,
                (Some((from, _, _)), true) => from.to_eng(out),
                (None, true) => out as f32,
            };
            g.value += g.alpha * (target - g.value);
        }
        for c in &mut self.chambers {
            // The throttle moves on last cycle's pressure.
            if let Some(t) = &mut c.throttle {
                t.step(&self.on_bus, c.pressure, c.dt);
            }
            for line in &mut c.gas {
                line.measured = match line.mfc {
                    Some(mfc) => self.links[mfc].raw,
                    None => self.inputs[line.flow],
                };
            }
        }
        for link in &mut self.links {
            link.step(self.on_bus[link.from], self.range[link.to]);
        }
    }

    /// The second layer: one implicit step of both pressures of each
    /// chamber, from where its valves and its pump are.
    fn step_physics(&mut self) {
        for c in &mut self.chambers {
            let open = |valve: usize| self.actuators[valve].off_seat();
            let conductance = |(valve, c): (usize, f64)| if open(valve) { c } else { 0.0 };
            let vent = conductance(c.vent);
            let rough = conductance(c.rough);
            // How much of the turbo's speed reaches the chamber.
            let share = c.throttle.as_ref().map_or(1.0, Throttle::share);
            // Its speed, held to its throughput at last cycle's pressure.
            let turbo = match c.turbo {
                Some(t) if open(t.gate) && open(t.fore) && c.fore_pressure < t.max_foreline => {
                    let spin = self
                        .pumps
                        .get(t.pump)
                        .map_or(0.0, |p| p.speed_us as f64 / p.full_us.max(1) as f64);
                    (t.speed * spin * share).min(t.max_throughput / c.pressure.max(1e-15))
                }
                _ => 0.0,
            };
            // sccm, taken at 0 °C, enter at the chamber's temperature.
            let mut sccm = 0.0;
            for line in &c.gas {
                if open(line.valve) {
                    let raw = line.measured;
                    let flow = line.scale.as_ref().map_or(raw as f32, |s| s.to_eng(raw));
                    sccm += f64::from(flow.max(0.0)) * line.delivers;
                }
                sccm += line.passing_sccm;
            }
            let gas = sccm * TORR_L_PER_S_PER_SCCM * c.warmth;
            let (kc, kf) = (c.dt / c.volume, c.dt / c.fore_volume);
            let a11 = 1.0 + kc * (vent + rough + turbo);
            let a12 = -kc * rough;
            let a21 = -kf * (rough + turbo);
            let a22 = 1.0 + kf * (rough + c.pump_speed);
            let b1 = c.pressure + kc * (c.leak + gas + vent * c.atmosphere);
            let b2 = c.fore_pressure + kf * c.pump_speed * c.pump_base;
            let det = a11 * a22 - a12 * a21;
            c.pressure = (b1 * a22 - a12 * b2) / det;
            c.fore_pressure = (a11 * b2 - a21 * b1) / det;
        }
    }

    /// The third layer: every input is written from the plant, and a forced
    /// one last. The serial ports, with their instruments and heaters, take
    /// their whole step here: what they are is only seen over the line.
    fn sense(&mut self) {
        let range = &self.range;
        let clamp = |signal: usize, raw: i32| raw.clamp(range[signal].0, range[signal].1);
        for a in &self.actuators {
            // On only at the ends of travel.
            if let Some((actuated, rest)) = a.switches {
                self.inputs[actuated] = i32::from(a.position_ms == a.travel_ms);
                self.inputs[rest] = i32::from(a.position_ms == 0);
            }
        }
        for p in &self.pumps {
            let full = p.speed_us == p.full_us;
            self.inputs[p.at_speed_input] = i32::from(full);
            if let Some(input) = p.accelerating_input {
                self.inputs[input] = i32::from(self.on_bus[p.output] != 0 && !full);
            }
        }
        for g in &self.rf {
            let reflected = g.value * g.reflected_share;
            let (forward_raw, reflected_raw) = match &g.scales {
                Some((_, to, refl)) => (
                    to.to_raw(g.value),
                    refl.as_ref()
                        .map_or(reflected.round() as i32, |s| s.to_raw(reflected)),
                ),
                None => (g.value.round() as i32, reflected.round() as i32),
            };
            self.inputs[g.forward] = clamp(g.forward, forward_raw);
            if let Some(input) = g.reflected {
                self.inputs[input] = clamp(input, reflected_raw);
            }
            if let Some(input) = g.rf_status {
                self.inputs[input] = i32::from(self.on_bus[g.rf_on] != 0);
            }
        }
        for c in &self.chambers {
            let fore = c.fore_gauge.as_ref().map(|g| (g, c.fore_pressure));
            for (gauge, torr) in std::iter::once((&c.gauge, c.pressure)).chain(fore) {
                self.inputs[gauge.input] = clamp(gauge.input, gauge.raw(torr));
            }
            if let Some(g) = &c.linear_gauge {
                self.inputs[g.input] = clamp(g.input, g.raw(c.pressure));
            }
            if let Some(t) = &c.throttle {
                t.write(&mut self.inputs, range, c.pressure);
            }
        }
        for link in &self.links {
            self.inputs[link.to] = link.raw;
        }
        for port in &mut self.ports {
            port.step(self.cycle_ms, &self.on_bus, &mut self.inputs);
        }
        for (input, forced) in self.inputs.iter_mut().zip(&self.forced) {
            if let Some(raw) = forced {
                *input = *raw;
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
        self.actuate();
        self.step_physics();
        self.sense();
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

    /// The pressure a demo-tool gauge input reads, in Torr: 6 V at 1 Torr
    /// and 1 V per decade, with 32767 at 10 V. `ai.ch1.value` is the
    /// chamber and `ai.ch2.value` the foreline.
    fn torr(rig: &Rig, gauge: &str) -> f32 {
        let volts = rig.get(gauge) as f32 / 32767.0 * 10.0;
        10f32.powf(volts - 6.0)
    }

    fn chamber(rig: &Rig) -> f32 {
        torr(rig, "ai.ch1.value")
    }

    fn foreline(rig: &Rig) -> f32 {
        torr(rig, "ai.ch2.value")
    }

    fn demo() -> Rig {
        let catalogue = Catalogue::builtin().unwrap();
        Rig::new(
            resolve("bus.toml", vc_config::DEMO_BUS, &catalogue).unwrap(),
            true,
        )
    }

    /// Runs `seconds` of 10 ms cycles writing `outputs`.
    fn run(rig: &mut Rig, outputs: &[(&str, i32)], seconds: f32) {
        for _ in 0..(seconds * 100.0).round() as u32 {
            rig.cycle(outputs);
        }
    }

    /// Seconds of cycles writing `outputs` until `done`, at most `limit`.
    fn seconds_until(
        rig: &mut Rig,
        outputs: &[(&str, i32)],
        limit: f32,
        done: impl Fn(&Rig) -> bool,
    ) -> f32 {
        let mut cycles = 0;
        while !done(rig) && cycles < (limit * 100.0) as u32 {
            rig.cycle(outputs);
            cycles += 1;
        }
        cycles as f32 / 100.0
    }

    // The demo tool's valves by output: roughing, gate, vent, foreline;
    // the turbo's start output; the argon and oxygen valves.
    const ROUGH: &str = "do.ch1";
    const GATE: &str = "do.ch2";
    const VENT: &str = "do_h2.ch2";
    const FORE: &str = "do_h2.ch3";
    const TURBO: &str = "do.ch5";

    /// From atmosphere to the turbo pumping the chamber, as `pump_down`
    /// does it; returns the seconds roughing took to 0.1 Torr.
    fn pump_down(rig: &mut Rig) -> f32 {
        // One cycle first: before it the image reads 0, which is 1e-6 Torr.
        rig.cycle(&[]);
        let roughing = seconds_until(rig, &[(ROUGH, 1)], 120.0, |r| chamber(r) < 0.1);
        // The turbo spins up behind a shut gate in 6 s, then the gate opens.
        run(rig, &[(ROUGH, 0), (FORE, 1), (TURBO, 1)], 7.0);
        run(rig, &[(GATE, 1)], 10.0);
        roughing
    }

    #[test]
    fn a_chamber_roughs_down_through_its_foreline() {
        let mut rig = demo();
        // Everything shut: the chamber holds at atmosphere and the
        // roughing pump takes the foreline down on its own.
        run(&mut rig, &[], 5.0);
        assert!(
            (chamber(&rig) / 760.0 - 1.0).abs() < 0.01,
            "{}",
            chamber(&rig)
        );
        assert!(foreline(&rig) < 0.05, "{}", foreline(&rig));

        // The roughing valve open: about half a minute to 0.1 Torr,
        // within pump_down's 60 s.
        let took = seconds_until(&mut rig, &[(ROUGH, 1)], 120.0, |r| chamber(r) < 0.1);
        assert!((20.0..40.0).contains(&took), "{took} s");
        // It settles a little above the roughing pump's 0.02 Torr.
        run(&mut rig, &[], 60.0);
        assert!((0.02..0.04).contains(&chamber(&rig)), "{}", chamber(&rig));

        // Shut again, the leak brings it up slowly.
        run(&mut rig, &[(ROUGH, 0)], 10.0);
        let held = chamber(&rig);
        assert!((0.02..0.1).contains(&held), "{held}");
    }

    #[test]
    fn the_turbo_pumps_the_chamber_only_through_the_gate_and_foreline() {
        let mut rig = demo();
        pump_down(&mut rig);
        // The leak over 250 l/s: about 1e-5 Torr.
        let base = chamber(&rig);
        assert!((5e-6..2e-5).contains(&base), "{base}");
        assert!(foreline(&rig) < 0.05, "{}", foreline(&rig));

        // With the foreline valve shut the turbo has nowhere to pump, and
        // the leak brings the chamber up.
        run(&mut rig, &[(FORE, 0)], 10.0);
        assert!(chamber(&rig) > 5e-4, "{}", chamber(&rig));
        run(&mut rig, &[(FORE, 1)], 5.0);
        assert!(chamber(&rig) < 2e-5, "{}", chamber(&rig));

        // Stopped, the turbo pumps less as it runs down, and not at all
        // once it has stopped.
        run(&mut rig, &[(TURBO, 0)], 10.0);
        assert!(chamber(&rig) > 5e-4, "{}", chamber(&rig));
    }

    #[test]
    fn the_turbo_cannot_empty_a_chamber_at_atmosphere() {
        let mut rig = demo();
        // Spun up behind a shut gate, with the chamber still at
        // atmosphere; then the gate opened. At 2 Torr·l/s it takes out
        // about 1 Torr of the chamber's 760 in 10 s.
        run(&mut rig, &[(FORE, 1), (TURBO, 1)], 7.0);
        run(&mut rig, &[(GATE, 1)], 10.0);
        assert!(chamber(&rig) > 750.0, "{}", chamber(&rig));
    }

    #[test]
    fn the_turbo_does_not_pump_with_the_foreline_at_1_torr() {
        // Roughing with the turbo's way open too, against roughing alone:
        // the roughing valve holds the foreline near the chamber, far
        // above 1 Torr, so the turbo adds nothing until the foreline is
        // below it.
        let mut alone = demo();
        let mut both = demo();
        run(&mut alone, &[(FORE, 1), (TURBO, 1)], 7.0);
        run(&mut both, &[(FORE, 1), (TURBO, 1)], 7.0);
        run(&mut alone, &[(ROUGH, 1)], 5.0);
        run(&mut both, &[(ROUGH, 1), (GATE, 1)], 5.0);
        assert!(foreline(&both) > 10.0, "{}", foreline(&both));
        assert_eq!(chamber(&alone), chamber(&both));
    }

    #[test]
    fn each_gas_line_flows_into_the_chamber_while_its_valve_is_open() {
        let mut rig = demo();
        pump_down(&mut rig);
        // 50 sccm of argon set, its valve shut: nothing comes in.
        run(&mut rig, &[("ao.ar_setpoint", 8192)], 3.0);
        assert!(chamber(&rig) < 2e-5, "{}", chamber(&rig));
        // Open: 50 sccm is 0.63 Torr·l/s, over 250 l/s about 2.5 mTorr.
        run(&mut rig, &[("do.ch3", 1)], 3.0);
        let argon = chamber(&rig);
        assert!((argon / 2.5e-3 - 1.0).abs() < 0.1, "{argon}");
        // 10 sccm of oxygen adds about 0.5 mTorr.
        run(&mut rig, &[("ao.o2_setpoint", 6554), ("do.ch4", 1)], 3.0);
        let both = chamber(&rig);
        assert!((both / 3.0e-3 - 1.0).abs() < 0.1, "{both}");
        // Both valves shut, back to the base.
        run(&mut rig, &[("do.ch3", 0), ("do.ch4", 0)], 3.0);
        assert!(chamber(&rig) < 2e-5, "{}", chamber(&rig));
    }

    /// The demo's 1 Torr capacitance manometer, linear: 32767 at 10 V,
    /// which is 1 Torr.
    fn baratron(rig: &Rig) -> f64 {
        f64::from(rig.get("ai_ll.ch2.value")) / 32767.0
    }

    /// The rise on the baratron, in Torr/s, over `seconds` writing
    /// `outputs`, after `settle` seconds of them.
    fn rise(rig: &mut Rig, outputs: &[(&str, i32)], settle: f32, seconds: f32) -> f64 {
        run(rig, outputs, settle);
        let from = baratron(rig);
        run(rig, outputs, seconds);
        (baratron(rig) - from) / f64::from(seconds)
    }

    /// The rise of `sccm`, taken at 0 °C, entering the demo's 20 l at
    /// 20 °C, with its leak of 2.5e-3 Torr·l/s, in Torr/s.
    fn rise_of(sccm: f64) -> f64 {
        (sccm * 760.0 / 60_000.0 * 293.15 / 273.15 + 2.5e-3) / 20.0
    }

    #[test]
    fn the_linear_gauge_reads_the_chamber_up_to_its_full_scale() {
        let mut rig = demo();
        // At atmosphere: over its range, 10.5 V at most.
        run(&mut rig, &[], 1.0);
        assert!((baratron(&rig) - 1.0).abs() < 1e-3, "{}", baratron(&rig));
        pump_down(&mut rig);
        assert!(baratron(&rig) < 1e-3, "{}", baratron(&rig));
        // Isolated, it reads what the log gauge reads, to its resolution.
        run(
            &mut rig,
            &[(GATE, 0), ("ao.ar_setpoint", 16384), ("do.ch3", 1)],
            4.0,
        );
        let (linear, log) = (baratron(&rig), f64::from(chamber(&rig)));
        assert!((0.1..0.5).contains(&linear), "{linear}");
        assert!((linear / log - 1.0).abs() < 0.02, "{linear} against {log}");
    }

    #[test]
    fn gas_enters_at_the_chambers_temperature_and_each_fault_changes_it() {
        let mut rig = demo();
        pump_down(&mut rig);
        // Isolated, with nothing flowing: the leak alone, 7.5 mTorr/min.
        let leak = rise(&mut rig, &[(GATE, 0)], 1.0, 20.0);
        assert!((leak / (2.5e-3 / 20.0) - 1.0).abs() < 0.1, "{leak}");

        // 100 sccm of argon: 7.3 % more than at 0 °C.
        let argon = [(GATE, 0), ("ao.ar_setpoint", 16384), ("do.ch3", 1)];
        let at_20 = rise(&mut rig, &argon, 2.0, 3.0);
        assert!((at_20 / rise_of(100.0) - 1.0).abs() < 0.01, "{at_20}");

        // Delivering 95 % of what it reads: 95 sccm enter.
        let flow = rig.id("ai_mfc.ar_flow");
        let delivers = |pct| GasFault {
            delivers_pct: Some(pct),
            ..GasFault::default()
        };
        assert!(rig.sim.set_gas_fault(flow, delivers(95.0)));
        assert!(
            !rig.sim
                .set_gas_fault(rig.id("ai.ch1.value"), delivers(95.0))
        );
        // Pumped out between, so the gauge stays in its range.
        run(&mut rig, &[(GATE, 1)], 5.0);
        let short = rise(&mut rig, &argon, 2.0, 3.0);
        assert!((short / rise_of(95.0) - 1.0).abs() < 0.01, "{short}");

        // Passing 2 sccm with the MFC at zero and its valve shut.
        assert!(rig.sim.set_gas_fault(
            flow,
            GasFault {
                delivers_pct: Some(100.0),
                passing_sccm: Some(2.0),
            }
        ));
        run(
            &mut rig,
            &[(GATE, 1), ("ao.ar_setpoint", 0), ("do.ch3", 0)],
            5.0,
        );
        let passing = rise(&mut rig, &[(GATE, 0)], 1.0, 20.0);
        assert!((passing / rise_of(2.0) - 1.0).abs() < 0.02, "{passing}");
    }

    /// A valve with a travel time passes gas until it is back on its seat,
    /// and one with none stops in the cycle its output is seen off.
    #[test]
    fn a_valve_conducts_while_it_is_off_its_seat() {
        let mut rig = demo();
        pump_down(&mut rig);
        let argon = [(GATE, 0), ("ao.ar_setpoint", 16384), ("do.ch3", 1)];
        run(&mut rig, &argon, 3.0);
        // The pressures of 30 cycles after the valve's output goes off.
        let after = |rig: &mut Rig, valve: &str| {
            let mut last = rig.sim.chambers[0].pressure;
            let mut risen = 0;
            for _ in 0..30 {
                rig.cycle(&[(valve, 0)]);
                let now = rig.sim.chambers[0].pressure;
                // 100 sccm raises it 6.8e-4 Torr a cycle, the leak 1.25e-6.
                risen += u32::from(now - last > 1e-5);
                last = now;
            }
            risen
        };
        // Its output is seen off a cycle after it was written; then 200 ms
        // of travel, on its seat in the last cycle of it.
        assert_eq!(after(&mut rig, "do.ch3"), 1 + 19);
        // Oxygen's valve has no switches, and so no travel time.
        run(&mut rig, &[("ao.o2_setpoint", 32767), ("do.ch4", 1)], 3.0);
        assert_eq!(after(&mut rig, "do.ch4"), 1);
    }

    /// The chamber follows where a valve is, not its output or its
    /// switches (D187).
    #[test]
    fn a_failed_switch_does_not_stop_the_gas_and_a_valve_held_shut_does() {
        // The open switch forced off: it reads as if it had not opened,
        // and the chamber is roughed all the same.
        let mut rig = demo();
        let switch = rig.id("di.ch1");
        rig.sim.force_input(switch, Some(0));
        run(&mut rig, &[(ROUGH, 1)], 5.0);
        assert_eq!(rig.get("di.ch1"), 0);
        assert!(chamber(&rig) < 400.0, "{}", chamber(&rig));
        // The valve on its seat with its output on: nothing is pumped.
        let mut rig = demo();
        let rough = rig.sim.chambers[0].rough.0;
        rig.cycle(&[(ROUGH, 1)]);
        for _ in 0..500 {
            rig.sim.actuators[rough].position_ms = 0;
            rig.sim.step_physics();
        }
        assert!(rig.sim.chambers[0].pressure > 759.0);
    }

    /// Forcing an MFC's reading changes what is read and not the gas
    /// (D190), in both directions.
    #[test]
    fn gas_follows_the_mfc_and_not_its_forced_reading() {
        let mut rig = demo();
        pump_down(&mut rig);
        let flow = rig.id("ai_mfc.ar_flow");
        let argon = [(GATE, 0), ("ao.ar_setpoint", 16384), ("do.ch3", 1)];
        rig.sim.force_input(flow, Some(0));
        let dead = rise(&mut rig, &argon, 2.0, 3.0);
        assert_eq!(rig.get("ai_mfc.ar_flow"), 0);
        assert!((dead / rise_of(100.0) - 1.0).abs() < 0.01, "{dead}");
        // It reads 100 sccm with nothing set: only the leak.
        rig.sim.force_input(flow, Some(16384));
        run(&mut rig, &[(GATE, 1), ("ao.ar_setpoint", 0)], 5.0);
        let still = rise(&mut rig, &[(GATE, 0)], 2.0, 10.0);
        assert!(still < 1.5 * rise_of(0.0), "{still}");
    }

    /// A gas line whose flow no link drives has only its reading.
    #[test]
    fn a_gas_line_with_no_mfc_follows_its_reading() {
        let link =
            "[[sim.link]]\nfrom = \"ao.ar_setpoint\"\nto = \"ai_mfc.ar_flow\"\nlag_ms = 300\n";
        let text = vc_config::DEMO_BUS.replace(link, "");
        assert_ne!(text, vc_config::DEMO_BUS);
        let bus = resolve("bus.toml", &text, &Catalogue::builtin().unwrap()).unwrap();
        let mut rig = Rig::new(bus, true);
        pump_down(&mut rig);
        let flow = rig.id("ai_mfc.ar_flow");
        rig.sim.force_input(flow, Some(16384));
        let risen = rise(&mut rig, &[(GATE, 0), ("do.ch3", 1)], 2.0, 3.0);
        assert!((risen / rise_of(100.0) - 1.0).abs() < 0.01, "{risen}");
    }

    #[test]
    fn the_vent_brings_the_chamber_to_atmosphere_and_no_further() {
        let mut rig = demo();
        pump_down(&mut rig);
        run(&mut rig, &[(GATE, 0), (TURBO, 0), (FORE, 0)], 1.0);
        let took = seconds_until(&mut rig, &[(VENT, 1)], 120.0, |r| chamber(r) > 700.0);
        assert!((8.0..20.0).contains(&took), "{took} s");
        run(&mut rig, &[], 60.0);
        let vented = chamber(&rig);
        assert!((750.0..=761.0).contains(&vented), "{vented}");
    }

    #[test]
    fn a_forced_gauge_holds_over_the_chamber_and_follows_it_again_after() {
        let mut rig = demo();
        let gauge = rig.id("ai.ch1.value");
        rig.sim.force_input(gauge, Some(9830));
        run(&mut rig, &[(ROUGH, 1)], 40.0);
        assert_eq!(rig.get("ai.ch1.value"), 9830);
        // The chamber went on roughing meanwhile.
        rig.sim.force_input(gauge, None);
        run(&mut rig, &[], 0.02);
        assert!(chamber(&rig) < 0.1, "{}", chamber(&rig));
        // Without loopback there is no chamber: the inputs read 0.
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bus.toml", vc_config::DEMO_BUS, &catalogue).unwrap();
        let mut rig = Rig::new(bus, false);
        rig.cycle(&[]);
        assert_eq!((rig.get("ai.ch1.value"), rig.get("ai.ch2.value")), (0, 0));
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
