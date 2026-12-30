use vc_config::{Curve, Direction, GenevaCount, PocketCodes, ResolvedBus, Scale};
use vc_io::{BusState, BusTime, IoBackend, SlaveState};

use crate::fault::{FAULTS, Fault, FaultError, FaultKind, FaultRow, Model, Target};
use crate::link::{COMMAND_CAPACITY, SimCommand, SimEnd};
use crate::sim_port::{SimInstrument, SimPort};

mod plant;

pub use plant::{
    End, FaultInForce, MAX_FAULTS, Moves, NOT_MODELLED, Part, PartKind, Path, PlantDescription,
    PlantSnapshot, Seat, Setting, SettingOf, Truth,
};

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
    /// `value` as the input's raw value, within the MFC's limits and before
    /// anything goes wrong with the reading: an MFC's real flow.
    raw: i32,
    mfc: MfcFaults,
}

/// An MFC's faults, in raw values of its flow input. A link that is not an
/// MFC never has one.
#[derive(Clone, Copy, Debug, Default)]
struct MfcFaults {
    stuck: bool,
    /// Its full flow, while it is wide open.
    wide_open: Option<i32>,
    max: Option<i32>,
    leaks: Option<i32>,
}

impl Link {
    /// One cycle towards the output at `out`; `range` is the input's.
    fn step(&mut self, out: i32, (lo, hi): (i32, i32)) {
        if !self.mfc.stuck {
            let target = match (&self.convert, self.mfc.wide_open) {
                (Convert::Copy, None) => out as f32,
                (Convert::Copy, Some(full)) => full as f32,
                (Convert::Scaled { from, .. }, None) => from.to_eng(out),
                (Convert::Scaled { to, .. }, Some(full)) => to.to_eng(full),
            };
            self.value += self.alpha * (target - self.value);
        }
        let mut raw = match &self.convert {
            // Exact also for a value that an `f32` cannot carry.
            Convert::Copy
                if self.alpha >= 1.0 && !self.mfc.stuck && self.mfc.wide_open.is_none() =>
            {
                out
            }
            Convert::Copy => self.value.round() as i32,
            Convert::Scaled { to, .. } => to.to_raw(self.value),
        };
        // With no gas there is none to leak, so the upper limit goes last.
        if let Some(leaks) = self.mfc.leaks {
            raw = raw.max(leaks);
        }
        if let Some(max) = self.mfc.max {
            raw = raw.min(max);
        }
        self.raw = raw.clamp(lo, hi);
    }
}

/// An analog or linked input, and what is wrong with its reading. The plant
/// behind it does not know.
#[derive(Clone, Debug)]
struct Sensor {
    input: usize,
    /// Its electrical scale (volts to raw); with `None` the raw value is
    /// taken for volts.
    scale: Option<Scale>,
    dead: bool,
    /// The raw value it had when it froze.
    frozen: Option<i32>,
    offset_v: Option<f32>,
}

impl Sensor {
    fn read(&self, raw: i32) -> i32 {
        let volts = |v: f32| match &self.scale {
            Some(scale) => scale.to_raw(v),
            None => v.round() as i32,
        };
        match (self.frozen, self.dead, self.offset_v) {
            (Some(held), ..) => held,
            (None, true, _) => volts(0.0),
            (None, false, Some(off)) => {
                volts(self.scale.as_ref().map_or(raw as f32, |s| s.to_eng(raw)) + off)
            }
            (None, false, None) => raw,
        }
    }
}

/// A number of the plant, and what a fault has put in its place.
#[derive(Clone, Copy, Debug)]
struct Rule {
    healthy: f64,
    fault: Option<f64>,
}

impl Rule {
    fn new(healthy: f64) -> Self {
        Self {
            healthy,
            fault: None,
        }
    }

    fn get(self) -> f64 {
        self.fault.unwrap_or(self.healthy)
    }
}

/// Where an actuator is, in microseconds of travel from rest.
#[derive(Clone, Copy, Debug)]
struct Actuator {
    output: usize,
    /// Its switches: actuated, then at rest. `None` for one that a chamber
    /// or a heater names and the bus file gives no `[[sim.actuator]]`.
    switches: Option<(usize, usize)>,
    /// A chamber names it.
    valve: bool,
    /// A heater names it.
    contactor: bool,
    travel_us: u64,
    position_us: u64,
    stuck: bool,
    /// Its travel takes this many times as long.
    slow: Option<f64>,
    /// The share of its flow it passes on its seat, 0 to 1.
    leaks_by: f64,
}

impl Actuator {
    fn new(output: usize, switches: Option<(usize, usize)>, travel_ms: u32) -> Self {
        Self {
            output,
            switches,
            valve: false,
            contactor: false,
            travel_us: u64::from(travel_ms) * 1000,
            position_us: 0,
            stuck: false,
            slow: None,
            leaks_by: 0.0,
        }
    }

    /// One cycle towards actuated or rest.
    fn step(&mut self, on: bool, cycle_us: u64) {
        if self.stuck {
            return;
        }
        let step = self.slow.map_or(cycle_us, |times| {
            ((cycle_us as f64 / times).round() as u64).max(1)
        });
        self.position_us = if on {
            self.position_us.saturating_add(step).min(self.travel_us)
        } else {
            self.position_us.saturating_sub(step)
        };
    }

    /// Air moves it. Every one is taken to be so but a contactor (D189).
    fn pneumatic(&self) -> bool {
        !self.contactor
    }

    fn off_seat(&self) -> bool {
        self.position_us > 0
    }

    /// The share of its flow a valve lets through: all of it while it is off
    /// its seat, not in proportion to its position (D187).
    fn open(&self) -> f64 {
        if self.off_seat() { 1.0 } else { self.leaks_by }
    }
}

/// The actuator of `output`, made with no switches and no travel time when
/// the bus file has none.
fn actuator_of(actuators: &mut Vec<Actuator>, output: usize) -> usize {
    let found = actuators.iter().position(|a| a.output == output);
    found.unwrap_or_else(|| {
        // Less than a cycle, so it is at one end or the other.
        actuators.push(Actuator::new(output, None, 1));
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
    stalled: bool,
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
    /// The share a fault has put in its place.
    reflected_fault: Option<f32>,
    /// What its match adds to the share, being off the matched point.
    mismatch: f32,
    /// The share while its plasma is dark, in place of both.
    dark: Option<f32>,
    /// Full power, in the units of `value`.
    full: f32,
    no_forward: bool,
    alpha: f32,
    value: f32,
}

impl Rf {
    /// The share of forward power that is reflected.
    fn share(&self) -> f32 {
        let lit = (self.reflected_share + self.mismatch).min(1.0);
        self.reflected_fault.or(self.dark).unwrap_or(lit)
    }

    /// Forward power as a share of full power.
    fn power(&self) -> f32 {
        self.value / self.full
    }
}

/// The least power a match tunes at, as a share of the generator's full
/// power: about 6 W of the demo's 1250.
const TUNES_FROM: f32 = 0.005;
/// What a match's error reads with its capacitor all of its travel away and
/// the generator at full power, in volts.
const ERROR_V: f64 = 2.0;

/// One of a match's two capacitors, in % of travel.
#[derive(Clone, Debug)]
struct Capacitor {
    /// The output it is set by, with its scale to %.
    setpoint: Option<(usize, Option<Scale>)>,
    /// The input it reads on, with its scale to %.
    position: (usize, Option<Scale>),
    /// The input of the error it is tuned by, with its electrical scale.
    error: Option<(usize, Option<Scale>)>,
    matched: Rule,
    rf_off: Option<f64>,
    /// Where it goes with RF on and the plasma dark.
    dark: Option<f64>,
    at: f64,
    stuck: bool,
}

/// An RF match that tunes by itself, as [`vc_config::SimMatch`].
#[derive(Clone, Debug)]
struct Match {
    /// Index into `SimBackend::rf`.
    generator: usize,
    hold: usize,
    tuning: Option<usize>,
    /// Load, then tune.
    capacitors: [Capacitor; 2],
    /// % a cycle.
    step: f64,
    /// The share of forward power reflected, per % away, squared.
    per_pct2: f64,
    no_auto: bool,
    /// A capacitor moved in this cycle.
    moving: bool,
}

/// What a match that is let go has to tune by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Load {
    /// No RF, or too little of it.
    None,
    /// RF, and its plasma dark.
    Dark,
    Plasma,
}

/// Whether a plasma is lit. An enum and not a flag: an ICP's second mode
/// would be another variant (Goal 20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Glow {
    /// For how long all that it lights by has held.
    Dark {
        striking_ms: u32,
    },
    Lit,
}

/// A plasma, as [`vc_config::SimPlasma`]. Powers are shares of the
/// generator's full power, and pressures are the chamber's true ones.
#[derive(Clone, Debug)]
struct Plasma {
    /// Index into `SimBackend::rf`.
    generator: usize,
    /// The generator's RF output, which names it.
    rf_on: usize,
    /// Index into `SimBackend::chambers`.
    chamber: usize,
    /// Index into `SimBackend::matches`, with where its capacitors must be
    /// and how near.
    strike: Option<(usize, [f64; 2], f64)>,
    strike_pressure: Rule,
    sustain_pressure: f64,
    highest_pressure: f64,
    strike_power: f32,
    sustain_power: f32,
    delay_ms: u32,
    dark_share: f32,
    put_out: bool,
    glow: Glow,
}

impl Plasma {
    /// One cycle, with its chamber at `pressure`, its generator giving
    /// `forward` and delivering `delivered`, and the match `placed` or not
    /// where it has to be to light it.
    fn step(&mut self, pressure: f64, forward: f32, delivered: f32, placed: bool, cycle_ms: u32) {
        let dark = Glow::Dark { striking_ms: 0 };
        let holds = (self.sustain_pressure..=self.highest_pressure).contains(&pressure);
        self.glow = match self.glow {
            _ if self.put_out || !holds => dark,
            Glow::Lit if delivered < self.sustain_power => dark,
            Glow::Lit => Glow::Lit,
            Glow::Dark { striking_ms } => {
                let strikes = pressure >= self.strike_pressure.get()
                    && forward >= self.strike_power
                    && placed;
                match strikes {
                    false => dark,
                    true if striking_ms >= self.delay_ms => Glow::Lit,
                    true => Glow::Dark {
                        striking_ms: striking_ms.saturating_add(cycle_ms),
                    },
                }
            }
        };
    }
}

impl Match {
    /// One cycle: held, to the set positions, and with none nowhere; let
    /// go, to the matched point while there is a plasma to tune to, and else
    /// to where it waits or what it finds in the dark.
    fn step(&mut self, on_bus: &[i32], load: Load) {
        let held = on_bus[self.hold] != 0;
        self.moving = false;
        for c in &mut self.capacitors {
            let target = if held {
                c.setpoint.as_ref().map(|(signal, scale)| {
                    let raw = on_bus[*signal];
                    let set = scale.as_ref().map_or(raw as f32, |s| s.to_eng(raw));
                    f64::from(set).clamp(0.0, 100.0)
                })
            } else if self.no_auto {
                None
            } else {
                match load {
                    Load::None => c.rf_off,
                    Load::Dark => c.dark,
                    Load::Plasma => Some(c.matched.get()),
                }
            };
            let Some(target) = target.filter(|_| !c.stuck) else {
                continue;
            };
            let delta = (target - c.at).clamp(-self.step, self.step);
            c.at += delta;
            // Less than a motor would turn for.
            self.moving |= delta.abs() > 1e-6;
        }
    }

    /// The share of forward power that is reflected for being off the
    /// matched point.
    fn mismatch(&self) -> f32 {
        let off = |c: &Capacitor| (c.at - c.matched.get()).powi(2);
        let sum: f64 = self.capacitors.iter().map(off).sum();
        (sum * self.per_pct2) as f32
    }

    /// Write its inputs, with the generator at `power` of full. Its errors
    /// are from the point it tunes to: `dark`, from what it finds there.
    fn write(&self, inputs: &mut [i32], range: &[(i32, i32)], power: f32, dark: bool) {
        let mut put = |(signal, scale): &(usize, Option<Scale>), value: f64| {
            let raw = match scale {
                Some(s) => s.to_raw(value as f32),
                None => value.round() as i32,
            };
            let (lo, hi) = range[*signal];
            inputs[*signal] = raw.clamp(lo, hi);
        };
        for c in &self.capacitors {
            put(&c.position, c.at);
            if let Some(error) = &c.error {
                let point = if dark {
                    c.dark.unwrap_or(c.at)
                } else {
                    c.matched.get()
                };
                let off = (c.at - point) / 100.0;
                put(error, off * f64::from(power) * ERROR_V);
            }
        }
        if let Some(tuning) = self.tuning {
            inputs[tuning] = i32::from(self.moving);
        }
    }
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

/// A gas line into a chamber.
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
    delivers: Rule,
    /// sccm that enter whatever the MFC and the valve do.
    passing_sccm: Rule,
    /// sccm that entered in the last cycle.
    entering: f64,
}

impl GasLine {
    /// A raw value of the flow input, in sccm.
    fn flow_of(&self, raw: i32) -> f64 {
        let flow = self.scale.as_ref().map_or(raw as f32, |s| s.to_eng(raw));
        flow.max(0.0).into()
    }
}

/// One standard cubic centimetre per minute in Torr·l/s, at 0 °C.
const TORR_L_PER_S_PER_SCCM: f64 = 760.0 / 1000.0 / 60.0;
/// 0 °C in kelvin.
const ZERO_C_IN_K: f64 = 273.15;

/// A chamber and its foreline (D89): two pressures, in Torr, that follow
/// the gas loads and the pumps. Each cycle is one backward-Euler step of
///
/// ```text
/// Vc·dPc/dt = leak + gas + vent·(atm − Pc) − rough·(Pc − Pf) − (turbo + cryo)·Pc
/// Vf·dPf/dt = rough·(Pc − Pf) + turbo·Pc − pump·(Pf − base)
/// ```
///
/// where `vent`, `rough`, and `turbo` are 0 while their valves are on their
/// seats (whatever their outputs say, D187),
/// and `turbo` is its speed times its spin, held so `turbo·Pc` is at most
/// its throughput, and 0 with the foreline at its limit. A chamber with no
/// turbo, such as a load lock, has `turbo` 0 always. `cryo` is a cryo pump's
/// speed, 0 while it is not cold; what it takes is gone, not in the foreline.
/// The step is stable at any speed and costs a two-by-two solve.
///
/// A cryo pump with an [`Inside`] is a third pressure, `Pp`, between them, and
/// pumps that one (D213):
///
/// ```text
/// Vp·dPp/dt = leak + purge·(atm − Pp) − regen·(Pp − Pf) − cryo·Pp + valve·(Pc − Pp)
/// ```
///
/// with `−valve·(Pc − Pp)` in the chamber in place of `−cryo·Pc`, and
/// `+regen·(Pp − Pf)` in the foreline. `Pp` is put into the other two, so it
/// is still a two-by-two solve.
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
    leak: Rule,
    vent: (usize, f64),
    rough: (usize, f64),
    pump_speed: f64,
    pump_base: f64,
    pump_off: bool,
    turbo: Option<Turbo>,
    throttle: Option<Throttle>,
    cryo: Option<Cryo>,
    gas: Box<[GasLine]>,
    dt: f64,
    pressure: f64,
    fore_pressure: f64,
    flows: Flows,
}

/// What went through one line in the last cycle, in Torr·l/s and positive the
/// way [`Path`] says, and the l/s it had.
#[derive(Clone, Copy, Debug, Default)]
struct Through {
    flow: f64,
    speed: f64,
}

impl Through {
    /// `speed` at a pressure of `torr`, or at a difference of two.
    fn at(speed: f64, torr: f64) -> Self {
        let flow = speed * torr;
        Through { flow, speed }
    }
}

/// What the last step moved, of the speeds and the new pressures it was
/// solved with: so what goes into a volume, less what leaves it, is what its
/// pressure rose by.
#[derive(Clone, Copy, Debug, Default)]
struct Flows {
    leak: f64,
    vent: Through,
    rough: Through,
    turbo: Through,
    /// From the chamber into its cryo pump.
    cryo: Through,
    purge: Through,
    regen: Through,
    inside_leak: f64,
    /// Taken by the cold of a cryo pump that has an [`Inside`].
    captured: Through,
    pump: Through,
}

/// A chamber's cryo pump, as [`vc_config::SimCryo`], in K.
#[derive(Clone, Debug)]
struct Cryo {
    compressor: usize,
    running_input: Option<usize>,
    temperature: usize,
    /// The input's scale: to volts with a curve, and to K without.
    scale: Option<Scale>,
    curve: Option<Curve>,
    /// Index into `SimBackend::actuators`.
    valve: usize,
    speed: f64,
    cold: f64,
    warm: f64,
    /// K a cycle.
    cools: f64,
    warms: f64,
    pumps_below: f64,
    compressor_off: bool,
    /// The share of its speed it has: 1, but for a fault.
    share: Rule,
    /// How much warmer it settles: 0, but for a fault.
    heat_load: Rule,
    /// Its compressor runs.
    running: bool,
    at: f64,
    inside: Option<Inside>,
}

/// The room in a cryo pump, as [`vc_config::SimCryoInside`]. The valves are
/// indices into `SimBackend::actuators`.
#[derive(Clone, Debug)]
struct Inside {
    gauge: LogGauge,
    volume: f64,
    leak: Rule,
    /// Through the open high-vacuum valve.
    valve: f64,
    purge: (usize, f64),
    regen: (usize, f64),
    pressure: f64,
}

impl Cryo {
    /// One cycle at an even rate towards where it settles.
    fn step(&mut self) {
        let target = if self.running {
            (self.cold + self.heat_load.get()).min(self.warm)
        } else {
            self.warm
        };
        self.at += (target - self.at).clamp(-self.cools, self.warms);
    }

    /// Its speed at its own mouth, in l/s.
    fn pumping(&self) -> f64 {
        if self.at <= self.pumps_below {
            self.speed * self.share.get()
        } else {
            0.0
        }
    }

    /// Its temperature as the raw value of its input.
    fn raw(&self) -> i32 {
        let kelvin = self.at as f32;
        let value = self.curve.as_ref().map_or(kelvin, |c| c.volts(kelvin));
        let scale = self.scale.as_ref();
        scale.map_or(value.round() as i32, |s| s.to_raw(value))
    }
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
    stuck: bool,
}

impl Chamber {
    /// The inputs of its gauges and its foreline's.
    fn gauges(&self) -> impl Iterator<Item = usize> {
        let fore = self.fore_gauge.as_ref().map(|g| g.input);
        let linear = self.linear_gauge.as_ref().map(|g| g.input);
        let inside = self.inside().map(|i| i.gauge.input);
        let own = std::iter::once(self.gauge.input).chain(fore).chain(linear);
        own.chain(inside)
    }

    /// The room in its cryo pump, when that has one.
    fn inside(&self) -> Option<&Inside> {
        self.cryo.as_ref().and_then(|p| p.inside.as_ref())
    }

    /// Its throttle valve, when `position` is that one's input.
    fn throttle_at(&self, position: usize) -> Option<&Throttle> {
        self.throttle.as_ref().filter(|t| t.position.0 == position)
    }
}

/// `sccm` in the raw values of a flow input.
fn raw_flow(scale: Option<&Scale>, sccm: f64) -> i32 {
    scale.map_or(sccm.round() as i32, |s| s.to_raw(sccm as f32))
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
        if self.stuck {
            return;
        }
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

/// A fault to be set at a bus time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedFault {
    /// Bus time from the first cycle.
    pub after_ms: u64,
    pub fault: Fault,
}

/// How long an output stands with nothing sent to it: the terminals'
/// watchdogs. One set to hold its last value is not modelled (D189).
const WATCHDOG_MS: u32 = 100;

/// An in-memory bus, built from the same resolved bus as the real one and
/// always operational unless it is `lost`.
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
    /// The inputs that come from a serial port or an instrument on one.
    serial: Box<[bool]>,
    /// Lowest and highest raw value each signal's type can carry.
    range: Box<[(i32, i32)]>,
    links: Box<[Link]>,
    sensors: Box<[Sensor]>,
    forced: Box<[Option<i32>]>,
    /// What each input reads with nothing driving it.
    presets: Box<[i32]>,
    /// What each input is at its terminal.
    inputs: Box<[i32]>,
    /// `inputs` as they last came over the bus.
    received: Box<[i32]>,
    pending: Box<[i32]>,
    on_bus: Box<[i32]>,
    actuators: Box<[Actuator]>,
    pumps: Box<[Pump]>,
    genevas: Box<[Geneva]>,
    drives: Box<[Drive]>,
    rf: Box<[Rf]>,
    matches: Box<[Match]>,
    plasmas: Box<[Plasma]>,
    chambers: Box<[Chamber]>,
    ports: Box<[SimPort]>,
    slaves: u16,
    cycle_ms: u32,
    /// Process-data exchanges so far (`receive` calls).
    exchanges: u64,
    /// The `lost` fault, and for how long nothing has been sent.
    lost: bool,
    silent_ms: u32,
    /// The outputs that go off then: those of a terminal with a watchdog.
    watched: Box<[bool]>,
    air_lost: bool,
    in_force: [Option<FaultInForce>; MAX_FAULTS],
    refused: u32,
    /// Faults for later, the first last, so that each is taken off the end.
    timed: Vec<TimedFault>,
    /// Its end of a [`crate::link`], if it was made by one.
    end: Option<SimEnd>,
}

impl Clone for SimBackend {
    /// The plant as it is, faults and all, but for the link: a handle stays
    /// with the simulator it was made for. For the trials (D224); it
    /// allocates.
    fn clone(&self) -> Self {
        Self {
            is_input: self.is_input.clone(),
            serial: self.serial.clone(),
            range: self.range.clone(),
            links: self.links.clone(),
            sensors: self.sensors.clone(),
            forced: self.forced.clone(),
            presets: self.presets.clone(),
            inputs: self.inputs.clone(),
            received: self.received.clone(),
            pending: self.pending.clone(),
            on_bus: self.on_bus.clone(),
            actuators: self.actuators.clone(),
            pumps: self.pumps.clone(),
            genevas: self.genevas.clone(),
            drives: self.drives.clone(),
            rf: self.rf.clone(),
            matches: self.matches.clone(),
            plasmas: self.plasmas.clone(),
            chambers: self.chambers.clone(),
            ports: self.ports.clone(),
            slaves: self.slaves,
            cycle_ms: self.cycle_ms,
            exchanges: self.exchanges,
            lost: self.lost,
            silent_ms: self.silent_ms,
            watched: self.watched.clone(),
            air_lost: self.air_lost,
            in_force: self.in_force,
            refused: self.refused,
            timed: self.timed.clone(),
            end: None,
        }
    }
}

/// A Geneva indexer, as [`vc_config::SimGeneva`].
#[derive(Clone, Debug)]
struct Geneva {
    run: usize,
    reverse: Option<usize>,
    codes: PocketCodes,
    /// Forward counts down.
    down: bool,
    /// Turns of the input a cycle.
    a_cycle: f64,
    /// Half of the share of a turn for which the index is on.
    index: f64,
    /// Where the input is, in turns from pocket 1, up to the number of
    /// pockets: whole at rest in a pocket.
    at: f64,
    turning: bool,
    /// The index, then the pocket sensors, lowest bit first.
    sensors: Box<[TurnSensor]>,
    motor_dead: bool,
    runs_on: bool,
    no_reverse: bool,
}

#[derive(Clone, Copy, Debug)]
struct TurnSensor {
    input: usize,
    dead: bool,
    /// What it reads, whatever is there.
    frozen: Option<i32>,
}

impl Geneva {
    fn step(&mut self, on_bus: &[i32]) {
        let told = on_bus[self.run] != 0;
        self.turning = (told || (self.runs_on && self.turning)) && !self.motor_dead;
        if !self.turning {
            return;
        }
        let backward = self.reverse.is_some_and(|r| on_bus[r] != 0) && !self.no_reverse;
        let up = backward == self.down;
        let to = if up { self.a_cycle } else { -self.a_cycle };
        self.at = (self.at + to).rem_euclid(f64::from(self.codes.count()));
    }

    /// The pocket it is in or nearest to, and how far from it, in turns.
    fn pocket(&self) -> (u8, f64) {
        let nearest = self.at.round();
        let count = f64::from(self.codes.count());
        // At most the most pockets, so it fits.
        let pocket = (nearest.rem_euclid(count)) as u8 + 1;
        (pocket, (self.at - nearest).abs())
    }

    fn write(&self, inputs: &mut [i32]) {
        let (pocket, off) = self.pocket();
        // Nothing between two pockets, where the output turns.
        let code = if off <= 0.25 {
            self.codes.code(pocket).unwrap_or(0)
        } else {
            0
        };
        for (n, s) in self.sensors.iter().enumerate() {
            let there = match n.checked_sub(1) {
                None => off <= self.index,
                Some(bit) => code >> bit & 1 != 0,
            };
            s.write(inputs, there);
        }
    }
}

impl TurnSensor {
    fn new(input: usize) -> Self {
        TurnSensor {
            input,
            dead: false,
            frozen: None,
        }
    }

    fn write(&self, inputs: &mut [i32], there: bool) {
        inputs[self.input] = match self.frozen {
            _ if self.dead => 0,
            Some(kept) => kept,
            None => i32::from(there),
        };
    }
}

/// A rotation drive and what it turns, as [`vc_config::SimDrive`].
#[derive(Clone, Debug)]
struct Drive {
    speed: usize,
    /// The output's scale, to its unit.
    scale: Option<Scale>,
    runs_above: f64,
    /// Turns a minute at the top of the scale, and that top.
    full: (f64, f64),
    /// How much its speed changes in a cycle, in turns a minute.
    up: f64,
    down: f64,
    /// Turns in a cycle for one turn a minute.
    a_cycle: f64,
    /// The share of a turn for which the sensor is on.
    pulse: f64,
    sensor: TurnSensor,
    rpm: f64,
    /// The last speed it was told that was not zero, in turns a minute.
    had: f64,
    /// Turns, from where the sensor comes on.
    at: f64,
    stalled: bool,
    runs_on: bool,
}

impl Drive {
    fn step(&mut self, on_bus: &[i32]) {
        let raw = on_bus[self.speed];
        let asked = f64::from(self.scale.as_ref().map_or(0.0, |s| s.to_eng(raw)));
        let mut target = if asked < self.runs_above {
            0.0
        } else {
            asked / self.full.1 * self.full.0
        };
        if target > 0.0 {
            self.had = target;
        } else if self.runs_on && self.rpm > 0.0 {
            target = self.had;
        }
        if self.stalled {
            target = 0.0;
        }
        self.rpm += (target - self.rpm).clamp(-self.down, self.up);
        self.at = (self.at + self.rpm * self.a_cycle).rem_euclid(1.0);
    }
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
                mfc: MfcFaults::default(),
            }
        });
        let links: Box<[Link]> = links.collect();
        let mut actuators: Vec<Actuator> = bus
            .sim_actuators
            .iter()
            .filter(|_| loopback)
            .map(|a| {
                let switches = Some((a.actuated_input, a.rest_input));
                Actuator::new(a.output, switches, a.travel_ms)
            })
            .collect();
        let mut presets = vec![0; n];
        if loopback {
            for input in &bus.sim_inputs {
                presets[input.signal] = input.raw;
            }
        }
        let chambers: Box<[Chamber]> = bus
            .sim_chambers
            .iter()
            .filter(|_| loopback)
            .map(|c| {
                let mut valve = |output| {
                    let n = actuator_of(&mut actuators, output);
                    actuators[n].valve = true;
                    n
                };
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
                        stuck: false,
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
                    leak: Rule::new(f64::from(c.leak)),
                    vent: (valve(c.vent.valve), f64::from(c.vent.conductance)),
                    rough: (valve(c.rough.valve), f64::from(c.rough.conductance)),
                    pump_speed: f64::from(c.foreline.pump_speed),
                    pump_base: f64::from(c.foreline.pump_base),
                    pump_off: false,
                    turbo: c.turbo.map(|t| Turbo {
                        pump: t.pump,
                        gate: valve(t.gate),
                        fore: valve(t.fore),
                        speed: f64::from(t.speed),
                        max_foreline: f64::from(t.max_foreline),
                        max_throughput: f64::from(t.max_throughput),
                    }),
                    throttle,
                    cryo: c.cryo.as_ref().map(|p| {
                        let span = f64::from(p.warm_k) - f64::from(p.cold_k);
                        Cryo {
                            compressor: p.compressor,
                            running_input: p.running_input,
                            temperature: p.temperature,
                            // The bus file's own: it says what the pump's
                            // monitor gives, volts or K.
                            scale: bus.signals[p.temperature].scale.clone(),
                            curve: p.curve.clone(),
                            valve: valve(p.valve),
                            speed: f64::from(p.speed),
                            cold: f64::from(p.cold_k),
                            warm: f64::from(p.warm_k),
                            cools: span * dt / f64::from(p.cooldown_s),
                            warms: span * dt / f64::from(p.warmup_s),
                            pumps_below: f64::from(p.pumps_below_k),
                            compressor_off: false,
                            share: Rule::new(1.0),
                            heat_load: Rule::new(0.0),
                            running: false,
                            at: f64::from(p.warm_k),
                            inside: p.inside.as_ref().map(|i| Inside {
                                gauge: gauge(&i.gauge),
                                volume: f64::from(i.volume_l),
                                leak: Rule::new(f64::from(i.leak)),
                                valve: f64::from(i.valve_conductance),
                                purge: (valve(i.purge.valve), f64::from(i.purge.conductance)),
                                regen: (valve(i.regen.valve), f64::from(i.regen.conductance)),
                                pressure: start,
                            }),
                        }
                    }),
                    gas: c
                        .gas
                        .iter()
                        .map(|g| GasLine {
                            flow: g.flow,
                            scale: bus.signals[g.flow].scale.clone(),
                            mfc: links.iter().position(|l| l.to == g.flow),
                            valve: valve(g.valve),
                            measured: 0,
                            delivers: Rule::new(f64::from(g.delivers_pct) / 100.0),
                            passing_sccm: Rule::new(f64::from(g.passing_sccm)),
                            entering: 0.0,
                        })
                        .collect(),
                    dt: f64::from(bus.cycle_ms.max(1)) / 1000.0,
                    pressure: start,
                    fore_pressure: start,
                    flows: Flows::default(),
                }
            })
            .collect();
        let matches: Box<[Match]> = bus
            .sim_matches
            .iter()
            .filter(|_| loopback)
            .map(|m| {
                let in_pct = |s: usize| (s, bus.signals[s].scale.clone());
                let mut plasmas = bus.sim_plasmas.iter();
                let plasma = plasmas.find(|p| p.generator == m.generator);
                let dark = plasma.and_then(|p| p.strike).and_then(|s| s.dark);
                let capacitor = |n: usize| Capacitor {
                    setpoint: m.setpoints.map(|both| in_pct(both[n])),
                    position: in_pct(m.positions[n]),
                    error: m.errors[n].map(|s| (s, electrical(s).cloned())),
                    matched: Rule::new(f64::from(m.matched[n])),
                    rf_off: m.rf_off.map(|both| f64::from(both[n])),
                    dark: dark.map(|both| f64::from(both[n])),
                    at: 0.0,
                    stuck: false,
                };
                Match {
                    generator: m.generator,
                    hold: m.hold,
                    tuning: m.tuning,
                    capacitors: [capacitor(0), capacitor(1)],
                    step: 100.0 * f64::from(bus.cycle_ms.max(1)) / f64::from(m.travel_ms.max(1)),
                    per_pct2: f64::from(m.reflected_per_pct2) / 100.0,
                    no_auto: false,
                    moving: false,
                }
            })
            .collect();
        let plasmas = bus
            .sim_plasmas
            .iter()
            .filter(|_| loopback)
            .map(|p| Plasma {
                generator: p.generator,
                rf_on: bus.sim_rf[p.generator].rf_on,
                chamber: p.chamber,
                strike: p.strike.and_then(|s| {
                    let n = matches.iter().position(|m| m.generator == p.generator)?;
                    Some((n, s.at.map(f64::from), f64::from(s.within)))
                }),
                strike_pressure: Rule::new(f64::from(p.strike_pressure)),
                sustain_pressure: f64::from(p.sustain_pressure),
                highest_pressure: f64::from(p.highest_pressure),
                strike_power: p.strike_power_pct / 100.0,
                sustain_power: p.sustain_power_pct / 100.0,
                delay_ms: p.strike_delay_ms,
                dark_share: p.dark_reflected_pct / 100.0,
                put_out: false,
                glow: Glow::Dark { striking_ms: 0 },
            })
            .collect();
        let mut contactor = |output| {
            let n = actuator_of(&mut actuators, output);
            actuators[n].contactor = true;
            n
        };
        let ports = bus
            .ports
            .iter()
            .enumerate()
            .map(|(n, p)| SimPort::new(bus, n, p, loopback, &mut contactor))
            .collect();
        let sensors = chambers
            .iter()
            .flat_map(Chamber::gauges)
            .chain(
                chambers
                    .iter()
                    .filter_map(|c| c.cryo.as_ref().map(|p| p.temperature)),
            )
            .chain(links.iter().map(|l| l.to))
            .chain(
                matches
                    .iter()
                    .flat_map(|m| m.capacitors.iter().map(|c| c.position.0)),
            )
            .map(|input| Sensor {
                input,
                scale: electrical(input).cloned(),
                dead: false,
                frozen: None,
                offset_v: None,
            })
            .collect();
        Self {
            is_input: bus
                .signals
                .iter()
                .map(|s| s.direction == Direction::Input)
                .collect(),
            serial: (0..n)
                .map(|s| bus.signals[s].instrument.is_some() || bus.port_of(s).is_some())
                .collect(),
            range: bus.signals.iter().map(|s| s.raw_type.range()).collect(),
            forced: vec![None; n].into(),
            inputs: presets.clone().into(),
            received: presets.clone().into(),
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
                        stalled: false,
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
                    let full = electrical(g.setpoint).map_or_else(
                        || bus.signals[g.setpoint].raw_type.range().1 as f32,
                        |s| s.eng_range().1,
                    );
                    Rf {
                        rf_on: g.rf_on,
                        setpoint: g.setpoint,
                        forward: g.forward,
                        reflected: g.reflected,
                        rf_status: g.rf_status,
                        scales,
                        reflected_share: g.reflected_pct / 100.0,
                        reflected_fault: None,
                        mismatch: 0.0,
                        dark: None,
                        full: full.max(f32::MIN_POSITIVE),
                        no_forward: false,
                        alpha: cycle / (cycle + g.lag_ms as f32),
                        value: 0.0,
                    }
                })
                .collect(),
            drives: bus
                .sim_drives
                .iter()
                .filter(|_| loopback)
                .map(|d| {
                    let dt = f64::from(bus.cycle_ms);
                    let rpm = f64::from(d.full_speed_rpm);
                    // The bus file's own: it says what the output means to
                    // the drive.
                    let scale = bus.signals[d.speed].scale.clone();
                    let top = scale.as_ref().map_or(1.0, |s| s.eng_range().1);
                    Drive {
                        speed: d.speed,
                        scale,
                        runs_above: f64::from(d.runs_above),
                        full: (rpm, f64::from(top)),
                        up: rpm * dt / f64::from(d.start_ms),
                        down: rpm * dt / f64::from(d.stop_ms),
                        a_cycle: dt / 60_000.0,
                        pulse: f64::from(d.pulse_deg) / 360.0,
                        sensor: TurnSensor::new(d.turn_input),
                        rpm: 0.0,
                        had: 0.0,
                        // Half a turn from its sensor.
                        at: 0.5,
                        stalled: false,
                        runs_on: false,
                    }
                })
                .collect(),
            genevas: bus
                .sim_genevas
                .iter()
                .filter(|_| loopback)
                .map(|g| Geneva {
                    run: g.run,
                    reverse: g.reverse,
                    codes: g.codes,
                    down: g.forward == GenevaCount::Down,
                    a_cycle: f64::from(bus.cycle_ms) / f64::from(g.turn_ms),
                    index: f64::from(g.index_deg) / 720.0,
                    at: f64::from(g.start) - 1.0,
                    turning: false,
                    sensors: [g.index_input]
                        .iter()
                        .chain(&g.position_inputs)
                        .map(|input| TurnSensor::new(*input))
                        .collect(),
                    motor_dead: false,
                    runs_on: false,
                    no_reverse: false,
                })
                .collect(),
            matches,
            plasmas,
            chambers,
            links,
            actuators: actuators.into(),
            ports,
            sensors,
            slaves: u16::try_from(bus.slaves.len()).unwrap_or(u16::MAX),
            cycle_ms: bus.cycle_ms,
            exchanges: 0,
            lost: false,
            silent_ms: 0,
            watched: bus
                .signals
                .iter()
                .map(|s| {
                    let syncs = &bus.slaves[s.slave].terminal.syncs;
                    let mut outputs = syncs.iter().filter(|x| x.direction == Direction::Output);
                    outputs.any(|x| x.watchdog)
                })
                .collect(),
            air_lost: false,
            in_force: [None; MAX_FAULTS],
            refused: 0,
            timed: Vec::new(),
            end: None,
        }
    }

    /// Hold input `signal` at `raw` (clamped to its type) whatever its
    /// link says, or release it with `None`. Takes effect at the next
    /// `receive`. Ignored for outputs and unknown signals. For tests:
    /// [`SimBackend::set_fault`] refuses what this clamps or ignores, and
    /// this also forces when no slot is left to say so in a snapshot.
    pub fn force_input(&mut self, signal: usize, raw: Option<i32>) {
        if self.is_input.get(signal) == Some(&true) {
            match raw {
                Some(raw) => {
                    let (lo, hi) = self.range[signal];
                    let value = Some(f64::from(raw.clamp(lo, hi)));
                    self.note(Fault::on(signal, FaultKind::Force, value));
                }
                None => self.forget(Target::Signal(signal), FaultKind::Force),
            }
            self.hold_input(signal, raw);
        }
    }

    fn hold_input(&mut self, signal: usize, raw: Option<i32>) {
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

    /// Whether `target` names a `model`.
    fn names(&self, target: Target, model: Model) -> bool {
        let s = match target {
            Target::Signal(s) => s,
            Target::Instrument(n) => {
                let count: usize = self.ports.iter().map(|p| p.instruments.len()).sum();
                return model == Model::Instrument && n < count;
            }
            Target::Bus => return model == Model::Bus,
            Target::Plant => {
                let air = self.actuators.iter().any(Actuator::pneumatic);
                return model == Model::Plant && air;
            }
        };
        let actuator = |is: fn(&Actuator) -> bool| {
            let mut all = self.actuators.iter();
            all.any(|a| a.output == s && is(a))
        };
        let mut chambers = self.chambers.iter();
        let mut lines = self.chambers.iter().flat_map(|c| c.gas.iter());
        match model {
            Model::Actuator => actuator(|_| true),
            Model::TimedActuator => actuator(|a| a.switches.is_some()),
            Model::Valve => actuator(|a| a.valve),
            Model::Pump => self.pumps.iter().any(|p| p.output == s),
            Model::Cryo => chambers.any(|c| c.cryo.as_ref().is_some_and(|p| p.compressor == s)),
            Model::CryoSensor => {
                chambers.any(|c| c.cryo.as_ref().is_some_and(|p| p.temperature == s))
            }
            Model::CryoInside => chambers.any(|c| c.inside().is_some_and(|i| i.gauge.input == s)),
            Model::Drive => self.drives.iter().any(|d| d.speed == s),
            Model::DriveSensor => self.drives.iter().any(|d| d.sensor.input == s),
            Model::Geneva => self.genevas.iter().any(|g| g.run == s),
            Model::GenevaSensor => {
                let mut all = self.genevas.iter().flat_map(|g| g.sensors.iter());
                all.any(|x| x.input == s)
            }
            Model::Throttle => chambers.any(|c| c.throttle_at(s).is_some()),
            Model::Mfc => lines.any(|g| g.flow == s && g.mfc.is_some()),
            Model::GasLine => lines.any(|g| g.flow == s),
            Model::Rf => self.rf.iter().any(|g| g.forward == s),
            Model::RfReflected => self.rf.iter().any(|g| g.reflected == Some(s)),
            Model::Match => self.matches.iter().any(|m| m.hold == s),
            Model::MatchCapacitor => {
                let mut all = self.matches.iter().flat_map(|m| m.capacitors.iter());
                all.any(|c| c.position.0 == s)
            }
            Model::Plasma => self.plasmas.iter().any(|p| p.rf_on == s),
            Model::Chamber => chambers.any(|c| c.gauge.input == s),
            Model::Gauge => chambers.any(|c| c.gauges().any(|g| g == s)),
            Model::Link => self.links.iter().any(|l| l.to == s) && !lines.any(|g| g.flow == s),
            Model::Instrument | Model::Bus | Model::Plant => false,
            Model::Input => self.is_input.get(s) == Some(&true) && !self.serial[s],
        }
    }

    /// The faults `target` can have.
    pub fn faults_of(&self, target: Target) -> impl Iterator<Item = &'static FaultRow> {
        FAULTS.iter().filter(move |r| self.names(target, r.model))
    }

    /// Set `fault`, from the next `receive` on. Set again, it takes its new
    /// value. Several may be in force at once, also on one model. Allocates
    /// nothing.
    pub fn set_fault(&mut self, fault: Fault) -> Result<(), FaultError> {
        self.check_fault(fault)?;
        if !self.note(fault) {
            return Err(FaultError::TooMany);
        }
        self.put(fault.target, fault.kind, Some(fault.value.unwrap_or(1.0)));
        Ok(())
    }

    /// Whether the table allows `fault`.
    pub(crate) fn check_fault(&self, fault: Fault) -> Result<(), FaultError> {
        let row = self.row(fault.target, fault.kind)?;
        let raw = match fault.target {
            Target::Signal(s) => self.range[s],
            Target::Instrument(_) | Target::Bus | Target::Plant => (0, 0),
        };
        row.check(fault.value, raw)
    }

    /// Set each of `faults` in the cycle whose bus time reaches its own, and no
    /// others that were to come. Call it between two cycles: it allocates.
    pub fn set_later(&mut self, faults: Vec<TimedFault>) -> Result<(), FaultError> {
        for timed in &faults {
            self.check_fault(timed.fault)?;
        }
        self.set_timed(faults);
        Ok(())
    }

    /// Set each of `faults` at its time from now on, and those of one time
    /// in their order.
    pub(crate) fn set_timed(&mut self, mut faults: Vec<TimedFault>) {
        faults.sort_by_key(|f| f.after_ms);
        faults.reverse();
        self.timed = faults;
    }

    /// Set the faults whose time this cycle reaches.
    fn take_timed(&mut self) {
        let now_ms = self.exchanges * u64::from(self.cycle_ms);
        while self.timed.last().is_some_and(|f| f.after_ms <= now_ms) {
            let due = self.timed.pop();
            if due.is_some_and(|f| self.set_fault(f.fault).is_err()) {
                self.refused = self.refused.saturating_add(1);
            }
        }
    }

    /// Take that fault away: the model goes on by its healthy rule from
    /// where it is now. Nothing happens when it was not set.
    pub fn clear_fault(&mut self, target: Target, kind: FaultKind) -> Result<(), FaultError> {
        self.row(target, kind)?;
        self.forget(target, kind);
        self.put(target, kind, None);
        Ok(())
    }

    /// Put `fault` in a slot, its own if it has one. False when none is
    /// free.
    fn note(&mut self, fault: Fault) -> bool {
        let same = |f: &FaultInForce| (f.fault.target, f.fault.kind) == (fault.target, fault.kind);
        let own = self
            .in_force
            .iter()
            .position(|f| f.as_ref().is_some_and(same));
        let slot = own.or_else(|| self.in_force.iter().position(Option::is_none));
        let since = self.exchanges;
        slot.map(|n| self.in_force[n] = Some(FaultInForce { fault, since }))
            .is_some()
    }

    fn forget(&mut self, target: Target, kind: FaultKind) {
        for slot in &mut self.in_force {
            if slot.is_some_and(|f| (f.fault.target, f.fault.kind) == (target, kind)) {
                *slot = None;
            }
        }
    }

    /// Take every fault away, and release every forced input.
    pub fn clear_faults(&mut self) {
        let in_force = std::mem::replace(&mut self.in_force, [None; MAX_FAULTS]);
        for FaultInForce { fault, .. } in in_force.into_iter().flatten() {
            self.put(fault.target, fault.kind, None);
        }
        // Those `force_input` held with no slot left.
        for signal in 0..self.forced.len() {
            if self.forced[signal].is_some() {
                self.hold_input(signal, None);
            }
        }
    }

    pub(crate) fn attach(&mut self, end: SimEnd) {
        self.end = Some(end);
    }

    /// Do what the handle has asked since the last cycle; at most a ring
    /// full.
    fn take_commands(&mut self) {
        for _ in 0..COMMAND_CAPACITY {
            let next = self.end.as_mut().and_then(|e| e.commands.pop().ok());
            let Some(command) = next else { return };
            match command {
                SimCommand::Set(fault) => {
                    if self.set_fault(fault).is_err() {
                        self.refused = self.refused.saturating_add(1);
                    }
                }
                // The handle has checked it.
                SimCommand::Clear(target, kind) => {
                    let _ = self.clear_fault(target, kind);
                }
                SimCommand::ClearAll => self.clear_faults(),
                SimCommand::PowerCycle(n) => {
                    self.power_cycle_instrument(n);
                }
            }
        }
    }

    /// Give the handle the plant as it is now.
    fn publish(&mut self) {
        // Out of `self` for the time, so that `plant` can read the rest.
        if let Some(mut end) = self.end.take() {
            self.plant(end.plant.input_buffer_mut());
            end.plant.publish();
            self.end = Some(end);
        }
    }

    fn row(&self, target: Target, kind: FaultKind) -> Result<&'static FaultRow, FaultError> {
        let mut rows = self.faults_of(target);
        rows.find(|r| r.kind == kind)
            .ok_or(FaultError::NotHere(kind))
    }

    /// Put `to` in place of what `kind` changes, or the healthy rule back.
    /// The table has allowed it.
    fn put(&mut self, target: Target, kind: FaultKind, to: Option<f64>) {
        let s = match target {
            Target::Signal(s) => s,
            Target::Instrument(n) => {
                if let Some(i) = self.instrument(n) {
                    i.fault.put(kind, to);
                }
                return;
            }
            Target::Bus => return self.lost = to.is_some(),
            Target::Plant => return self.air_lost = to.is_some(),
        };
        let on = to.is_some();
        let actuators = self.actuators.iter_mut().filter(|a| a.output == s);
        let sensor = self.sensors.iter_mut().find(|x| x.input == s);
        match kind {
            FaultKind::Stuck => {
                actuators.for_each(|a| a.stuck = on);
                for t in self.chambers.iter_mut().filter_map(|c| c.throttle.as_mut()) {
                    if t.position.0 == s {
                        t.stuck = on;
                    }
                }
                self.capacitors_at(s).for_each(|c| c.stuck = on);
                self.put_mfc(s, |mfc, _| mfc.stuck = on);
            }
            FaultKind::Slow => actuators.for_each(|a| a.slow = to),
            FaultKind::LeaksBy => {
                actuators.for_each(|a| a.leaks_by = to.unwrap_or(0.0) / 100.0);
            }
            FaultKind::Stalled => {
                let pumps = self.pumps.iter_mut().filter(|p| p.output == s);
                pumps.for_each(|p| p.stalled = on);
                let drives = self.drives.iter_mut().filter(|d| d.speed == s);
                drives.for_each(|d| d.stalled = on);
            }
            FaultKind::CompressorOff | FaultKind::Saturated | FaultKind::HeatLoad => {
                let pumps = self.chambers.iter_mut().filter_map(|c| c.cryo.as_mut());
                for p in pumps.filter(|p| p.compressor == s) {
                    match kind {
                        FaultKind::CompressorOff => p.compressor_off = on,
                        FaultKind::Saturated => p.share.fault = to,
                        _ => p.heat_load.fault = to,
                    }
                }
            }
            FaultKind::MotorDead | FaultKind::RunsOn | FaultKind::NoReverse => {
                if kind == FaultKind::RunsOn {
                    let drives = self.drives.iter_mut().filter(|d| d.speed == s);
                    drives.for_each(|d| d.runs_on = on);
                }
                for g in self.genevas.iter_mut().filter(|g| g.run == s) {
                    match kind {
                        FaultKind::MotorDead => g.motor_dead = on,
                        FaultKind::RunsOn => g.runs_on = on,
                        _ => g.no_reverse = on,
                    }
                }
            }
            FaultKind::WideOpen => {
                let top = self.range[s].1;
                self.put_mfc(s, |mfc, scale| {
                    // The raw end of the scale with the larger flow.
                    let full = scale.map_or(top, |s| s.raw[usize::from(s.eng[1] > s.eng[0])]);
                    mfc.wide_open = to.map(|_| full);
                });
            }
            FaultKind::MaxSccm => self.put_mfc(s, |mfc, scale| {
                mfc.max = to.map(|sccm| raw_flow(scale, sccm));
            }),
            FaultKind::LeaksSccm => self.put_mfc(s, |mfc, scale| {
                mfc.leaks = to.map(|sccm| raw_flow(scale, sccm));
            }),
            FaultKind::DeliversPct | FaultKind::PassingSccm => {
                let lines = self.chambers.iter_mut().flat_map(|c| c.gas.iter_mut());
                for line in lines.filter(|g| g.flow == s) {
                    if kind == FaultKind::DeliversPct {
                        line.delivers.fault = to.map(|pct| pct / 100.0);
                    } else {
                        line.passing_sccm.fault = to;
                    }
                }
            }
            FaultKind::NoForward => {
                let rf = self.rf.iter_mut().filter(|g| g.forward == s);
                rf.for_each(|g| g.no_forward = on);
            }
            FaultKind::ReflectedPct => {
                let rf = self.rf.iter_mut().filter(|g| g.reflected == Some(s));
                rf.for_each(|g| g.reflected_fault = to.map(|pct| pct as f32 / 100.0));
            }
            FaultKind::NoAuto => {
                let matches = self.matches.iter_mut().filter(|m| m.hold == s);
                matches.for_each(|m| m.no_auto = on);
            }
            FaultKind::MatchedPct => {
                self.capacitors_at(s).for_each(|c| c.matched.fault = to);
            }
            FaultKind::Dark | FaultKind::StrikesAt => {
                for p in self.plasmas.iter_mut().filter(|p| p.rf_on == s) {
                    if kind == FaultKind::Dark {
                        p.put_out = on;
                    } else {
                        p.strike_pressure.fault = to;
                    }
                }
            }
            FaultKind::Leak | FaultKind::PumpOff => {
                let pumps = self.chambers.iter_mut().filter_map(|c| c.cryo.as_mut());
                let mut rooms = pumps.filter_map(|p| p.inside.as_mut());
                if let Some(i) = rooms.find(|i| i.gauge.input == s) {
                    i.leak.fault = to;
                    return;
                }
                for c in self.chambers.iter_mut().filter(|c| c.gauge.input == s) {
                    if kind == FaultKind::Leak {
                        c.leak.fault = to;
                    } else {
                        c.pump_off = on;
                    }
                }
            }
            FaultKind::Dead | FaultKind::Frozen | FaultKind::OffsetV => {
                let pockets = self.genevas.iter_mut().flat_map(|g| g.sensors.iter_mut());
                let mut turns = pockets.chain(self.drives.iter_mut().map(|d| &mut d.sensor));
                if let Some(x) = turns.find(|x| x.input == s) {
                    if kind == FaultKind::Dead {
                        x.dead = on;
                    } else {
                        x.frozen = to.map(|_| self.inputs[s]);
                    }
                    return;
                }
                let Some(sensor) = sensor else { return };
                match kind {
                    FaultKind::Dead => sensor.dead = on,
                    FaultKind::Frozen => sensor.frozen = to.map(|_| self.inputs[s]),
                    _ => sensor.offset_v = to.map(|v| v as f32),
                }
            }
            FaultKind::Force => self.hold_input(s, to.map(|raw| raw as i32)),
            FaultKind::Silent
            | FaultKind::BadCrc
            | FaultKind::InputError
            | FaultKind::Exception
            | FaultKind::LateMs
            | FaultKind::Lost
            | FaultKind::AirLost => {}
        }
    }

    /// The match's capacitor that reads on `position`.
    fn capacitors_at(&mut self, position: usize) -> impl Iterator<Item = &mut Capacitor> {
        let all = self
            .matches
            .iter_mut()
            .flat_map(|m| m.capacitors.iter_mut());
        all.filter(move |c| c.position.0 == position)
    }

    /// Change the faults of the MFC of flow input `flow`, given the flow's
    /// scale to sccm.
    fn put_mfc(&mut self, flow: usize, change: impl Fn(&mut MfcFaults, Option<&Scale>)) {
        let mut lines = self.chambers.iter().flat_map(|c| c.gas.iter());
        let Some(line) = lines.find(|g| g.flow == flow) else {
            return;
        };
        if let Some(mfc) = line.mfc {
            change(&mut self.links[mfc].mfc, line.scale.as_ref());
        }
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
        let cycle_us = u64::from(self.cycle_ms) * 1000;
        for a in &mut self.actuators {
            let air = !self.air_lost || !a.pneumatic();
            a.step(air && self.on_bus[a.output] != 0, cycle_us);
        }
        // A pump spins up while its start output is on, down while off.
        for p in &mut self.pumps {
            p.speed_us = if self.on_bus[p.output] != 0 && !p.stalled {
                (p.speed_us + cycle_us).min(p.full_us)
            } else {
                p.speed_us.saturating_sub(p.down_us)
            };
        }
        for g in &mut self.genevas {
            g.step(&self.on_bus);
        }
        for d in &mut self.drives {
            d.step(&self.on_bus);
        }
        // An RF generator's forward power follows the setpoint while RF is
        // on.
        for g in &mut self.rf {
            let out = self.on_bus[g.setpoint];
            let target = match (&g.scales, self.on_bus[g.rf_on] != 0 && !g.no_forward) {
                (_, false) => 0.0,
                (Some((from, _, _)), true) => from.to_eng(out),
                (None, true) => out as f32,
            };
            g.value += g.alpha * (target - g.value);
        }
        // Its match tunes while there is power to tune by, and a plasma as
        // the last cycle left it.
        for m in &mut self.matches {
            let g = &self.rf[m.generator];
            let load = match (g.power() >= TUNES_FROM, g.dark) {
                (false, _) => Load::None,
                (true, Some(_)) => Load::Dark,
                (true, None) => Load::Plasma,
            };
            m.step(&self.on_bus, load);
        }
        for c in &mut self.chambers {
            // The throttle moves on last cycle's pressure.
            if let Some(t) = &mut c.throttle {
                t.step(&self.on_bus, c.pressure, c.dt);
            }
            if let Some(p) = &mut c.cryo {
                p.running = self.on_bus[p.compressor] != 0 && !p.compressor_off;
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

    /// The second layer: how much each match lets through, from where its
    /// capacitors are; one implicit step of both pressures of each chamber,
    /// from where its valves and its pump are; and each plasma, from both.
    fn step_physics(&mut self) {
        for m in &self.matches {
            self.rf[m.generator].mismatch = m.mismatch();
        }
        for c in &mut self.chambers {
            let open = |valve: usize| self.actuators[valve].open();
            let vent = c.vent.1 * open(c.vent.0);
            let rough = c.rough.1 * open(c.rough.0);
            let pump_speed = if c.pump_off { 0.0 } else { c.pump_speed };
            // How much of the turbo's speed reaches the chamber.
            let share = c.throttle.as_ref().map_or(1.0, Throttle::share);
            // Its speed, held to its throughput at last cycle's pressure.
            let turbo = match c.turbo {
                Some(t) if c.fore_pressure < t.max_foreline => {
                    let spin = self
                        .pumps
                        .get(t.pump)
                        .map_or(0.0, |p| p.speed_us as f64 / p.full_us.max(1) as f64);
                    let share = share * open(t.gate) * open(t.fore);
                    (t.speed * spin * share).min(t.max_throughput / c.pressure.max(1e-15))
                }
                _ => 0.0,
            };
            // The cryo pump on the chamber, or its room between the two.
            let (mut cryo, mut room) = (0.0, None);
            let (mut purge_speed, mut captures) = (0.0, 0.0);
            if let Some(p) = &mut c.cryo {
                p.step();
                let (pumping, seat) = (p.pumping(), open(p.valve));
                match &mut p.inside {
                    None => cryo = pumping * seat,
                    Some(i) => {
                        let k = c.dt / i.volume;
                        let purge = i.purge.1 * open(i.purge.0);
                        (purge_speed, captures) = (purge, pumping);
                        let (valve, regen) = (i.valve * seat, i.regen.1 * open(i.regen.0));
                        // What leaves it other than into those two.
                        let away = 1.0 + k * (purge + pumping);
                        let whole = away + k * (valve + regen);
                        let holds = i.pressure + k * (i.leak.get() + purge * c.atmosphere);
                        room = Some((k, valve, regen, away, whole, holds));
                    }
                }
            }
            // sccm, taken at 0 °C, enter at the chamber's temperature.
            let mut sccm = 0.0;
            for line in &mut c.gas {
                line.entering =
                    line.flow_of(line.measured) * line.delivers.get() * open(line.valve);
                line.entering += line.passing_sccm.get();
                sccm += line.entering;
            }
            let gas = sccm * TORR_L_PER_S_PER_SCCM * c.warmth;
            let (kc, kf) = (c.dt / c.volume, c.dt / c.fore_volume);
            let mut a11 = 1.0 + kc * (vent + rough + turbo + cryo);
            let mut a12 = -kc * rough;
            let mut a21 = -kf * (rough + turbo);
            let mut a22 = 1.0 + kf * (rough + pump_speed);
            let mut b1 = c.pressure + kc * (c.leak.get() + gas + vent * c.atmosphere);
            let mut b2 = c.fore_pressure + kf * pump_speed * c.pump_base;
            // Pp = (holds + k·valve·Pc + k·regen·Pf) / whole, put into both.
            // Written so that nothing nearly equal is subtracted.
            if let Some((k, valve, regen, away, whole, holds)) = room {
                a11 += kc * valve * (away + k * regen) / whole;
                a12 -= kc * valve * k * regen / whole;
                a21 -= kf * regen * k * valve / whole;
                a22 += kf * regen * (away + k * valve) / whole;
                b1 += kc * valve * holds / whole;
                b2 += kf * regen * holds / whole;
            }
            let det = a11 * a22 - a12 * a21;
            c.pressure = (b1 * a22 - a12 * b2) / det;
            c.fore_pressure = (a11 * b2 - a21 * b1) / det;
            let (chamber, fore) = (c.pressure, c.fore_pressure);
            c.flows = Flows {
                leak: c.leak.get(),
                vent: Through::at(vent, c.atmosphere - chamber),
                rough: Through::at(rough, chamber - fore),
                turbo: Through::at(turbo, chamber),
                cryo: Through::at(cryo, chamber),
                pump: Through::at(pump_speed, fore - c.pump_base),
                ..Flows::default()
            };
            let inside = c.cryo.as_mut().and_then(|p| p.inside.as_mut());
            if let (Some(i), Some((k, valve, regen, _, whole, holds))) = (inside, room) {
                let back = k * (valve * c.pressure + regen * c.fore_pressure);
                i.pressure = (holds + back) / whole;
                c.flows.cryo = Through::at(valve, chamber - i.pressure);
                c.flows.purge = Through::at(purge_speed, c.atmosphere - i.pressure);
                c.flows.regen = Through::at(regen, i.pressure - fore);
                c.flows.inside_leak = i.leak.get();
                c.flows.captured = Through::at(captures, i.pressure);
            }
        }
        for p in &mut self.plasmas {
            let g = &mut self.rf[p.generator];
            let forward = g.power();
            // Dark, nothing is asked of it.
            let delivered = forward * (1.0 - g.share());
            let placed = p.strike.is_none_or(|(n, at, within)| {
                let capacitors = self.matches[n].capacitors.iter();
                capacitors
                    .zip(at)
                    .all(|(c, at)| (c.at - at).abs() <= within)
            });
            let pressure = self.chambers[p.chamber].pressure;
            p.step(pressure, forward, delivered, placed, self.cycle_ms);
            g.dark = (p.glow != Glow::Lit).then_some(p.dark_share);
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
                self.inputs[actuated] = i32::from(a.position_us == a.travel_us);
                self.inputs[rest] = i32::from(a.position_us == 0);
            }
        }
        for p in &self.pumps {
            let full = p.speed_us == p.full_us;
            self.inputs[p.at_speed_input] = i32::from(full);
            if let Some(input) = p.accelerating_input {
                self.inputs[input] = i32::from(self.on_bus[p.output] != 0 && !full);
            }
        }
        for g in &self.genevas {
            g.write(&mut self.inputs);
        }
        for d in &self.drives {
            d.sensor.write(&mut self.inputs, d.at < d.pulse);
        }
        for g in &self.rf {
            let reflected = g.value * g.share();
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
        for m in &self.matches {
            let g = &self.rf[m.generator];
            m.write(&mut self.inputs, range, g.power(), g.dark.is_some());
        }
        for c in &self.chambers {
            let fore = c.fore_gauge.as_ref().map(|g| (g, c.fore_pressure));
            let inside = c.inside().map(|i| (&i.gauge, i.pressure));
            let own = std::iter::once((&c.gauge, c.pressure));
            for (gauge, torr) in own.chain(fore).chain(inside) {
                self.inputs[gauge.input] = clamp(gauge.input, gauge.raw(torr));
            }
            if let Some(g) = &c.linear_gauge {
                self.inputs[g.input] = clamp(g.input, g.raw(c.pressure));
            }
            if let Some(t) = &c.throttle {
                t.write(&mut self.inputs, range, c.pressure);
            }
            if let Some(p) = &c.cryo {
                self.inputs[p.temperature] = clamp(p.temperature, p.raw());
                if let Some(input) = p.running_input {
                    self.inputs[input] = i32::from(p.running);
                }
            }
        }
        for link in &self.links {
            self.inputs[link.to] = link.raw;
        }
        for sensor in &self.sensors {
            let input = sensor.input;
            self.inputs[input] = clamp(input, sensor.read(self.inputs[input]));
        }
        let powered = |contactor: usize| self.actuators[contactor].off_seat();
        for port in &mut self.ports {
            port.step(self.cycle_ms, &self.on_bus, powered, &mut self.inputs);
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
        self.take_timed();
        self.take_commands();
        self.exchanges += 1;
        if self.lost {
            self.silent_ms = self.silent_ms.saturating_add(self.cycle_ms);
            if self.silent_ms >= WATCHDOG_MS {
                for (output, watched) in self.on_bus.iter_mut().zip(&self.watched) {
                    if *watched {
                        *output = 0;
                    }
                }
            }
        } else {
            self.silent_ms = 0;
        }
        // The plant goes on, whether anyone hears of it or not.
        self.actuate();
        self.step_physics();
        self.sense();
        if !self.lost {
            self.received.copy_from_slice(&self.inputs);
        }
        self.publish();
    }

    fn read_inputs(&self, image: &mut [i32]) {
        let signals = self.received.iter().zip(&self.is_input);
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
        if !self.lost {
            self.on_bus.copy_from_slice(&self.pending);
        }
    }

    fn bus_state(&self) -> BusState {
        if self.lost {
            // The cable is out at the master: no link, no slaves.
            return BusState::default();
        }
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
        states.fill(if self.lost {
            SlaveState::default()
        } else {
            SlaveState::OP
        });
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
        let delivers = Fault::on(flow, FaultKind::DeliversPct, Some(95.0));
        rig.sim.set_fault(delivers).unwrap();
        // Pumped out between, so the gauge stays in its range.
        run(&mut rig, &[(GATE, 1)], 5.0);
        let short = rise(&mut rig, &argon, 2.0, 3.0);
        assert!((short / rise_of(95.0) - 1.0).abs() < 0.01, "{short}");

        // Passing 2 sccm with the MFC at zero and its valve shut.
        let (line, delivers) = (Target::Signal(flow), FaultKind::DeliversPct);
        rig.sim.clear_fault(line, delivers).unwrap();
        let passing = Fault::on(flow, FaultKind::PassingSccm, Some(2.0));
        rig.sim.set_fault(passing).unwrap();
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
            rig.sim.actuators[rough].position_us = 0;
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

    impl Rig {
        fn fault(&mut self, name: &str, kind: FaultKind, value: Option<f64>) {
            let fault = Fault::on(self.id(name), kind, value);
            self.sim.set_fault(fault).unwrap();
        }

        fn clear(&mut self, name: &str, kind: FaultKind) {
            let target = Target::Signal(self.id(name));
            self.sim.clear_fault(target, kind).unwrap();
        }

        fn pressure(&self) -> f64 {
            self.sim.chambers[0].pressure
        }

        /// What the argon MFC lets through, in sccm.
        fn argon(&self) -> f64 {
            let line = &self.sim.chambers[0].gas[0];
            let raw = self.sim.links[line.mfc.unwrap()].raw;
            line.scale.as_ref().unwrap().to_eng(raw).into()
        }

        fn argon_reads(&self) -> f64 {
            f64::from(self.get("ai_mfc.ar_flow")) / 32767.0 * 200.0
        }
    }

    #[test]
    fn a_stuck_valve_stays_where_it_is_and_moves_on_from_there() {
        // Stuck shut: its output on, and nothing is roughed.
        let mut rig = demo();
        rig.fault(ROUGH, FaultKind::Stuck, None);
        run(&mut rig, &[(ROUGH, 1)], 5.0);
        assert!(rig.pressure() > 759.0);
        assert_eq!((rig.get("di.ch1"), rig.get("di.ch2")), (0, 1));
        rig.clear(ROUGH, FaultKind::Stuck);
        run(&mut rig, &[], 5.0);
        assert!(rig.pressure() < 400.0);
        // Stuck half way back: neither switch, and still conducting.
        run(&mut rig, &[(ROUGH, 0)], 0.21);
        rig.fault(ROUGH, FaultKind::Stuck, None);
        let before = rig.pressure();
        run(&mut rig, &[], 5.0);
        assert_eq!((rig.get("di.ch1"), rig.get("di.ch2")), (0, 0));
        assert!(rig.pressure() < before / 2.0);
        // Released, it has the other half to go.
        rig.clear(ROUGH, FaultKind::Stuck);
        let took = seconds_until(&mut rig, &[], 1.0, |r| r.get("di.ch2") == 1);
        assert!((0.15..0.25).contains(&took), "{took}");
        // A valve with no switches sticks too: the vent, open.
        run(&mut rig, &[(VENT, 1)], 0.1);
        rig.fault(VENT, FaultKind::Stuck, None);
        run(&mut rig, &[(VENT, 0)], 60.0);
        assert!(rig.pressure() > 700.0);
    }

    #[test]
    fn a_slow_valve_takes_that_many_times_as_long() {
        let mut rig = demo();
        rig.fault(ROUGH, FaultKind::Slow, Some(2.5));
        rig.cycle(&[(ROUGH, 1)]);
        let took = seconds_until(&mut rig, &[], 5.0, |r| r.get("di.ch1") == 1);
        assert!((took - 1.0).abs() < 0.011, "{took}");
        rig.clear(ROUGH, FaultKind::Slow);
        rig.cycle(&[(ROUGH, 0)]);
        let took = seconds_until(&mut rig, &[], 5.0, |r| r.get("di.ch2") == 1);
        assert!((took - 0.4).abs() < 0.011, "{took}");
    }

    #[test]
    fn a_shut_valve_that_leaks_by_passes_its_share() {
        // The vent: 4 l/s from atmosphere, so 1 % is 30 Torr·l/s.
        let mut rig = demo();
        pump_down(&mut rig);
        run(&mut rig, &[(GATE, 0)], 1.0);
        rig.fault(VENT, FaultKind::LeaksBy, Some(1.0));
        let from = rig.pressure();
        run(&mut rig, &[], 1.0);
        let risen = rig.pressure() - from;
        assert!((risen / (30.4 / 20.0) - 1.0).abs() < 0.01, "{risen}");
        rig.clear(VENT, FaultKind::LeaksBy);
        run(&mut rig, &[], 0.02);
        let from = rig.pressure();
        run(&mut rig, &[], 1.0);
        assert!(rig.pressure() - from < 2e-4);

        // The gate, half: the turbo's 250 l/s are 125, twice the base.
        let mut rig = demo();
        pump_down(&mut rig);
        let base = rig.pressure();
        rig.fault(GATE, FaultKind::LeaksBy, Some(50.0));
        run(&mut rig, &[(GATE, 0)], 5.0);
        let half = rig.pressure();
        assert!((half / base - 2.0).abs() < 0.01, "{half} on {base}");

        // A gas valve: a tenth of what its MFC gives.
        let mut rig = demo();
        pump_down(&mut rig);
        rig.fault("do.ch3", FaultKind::LeaksBy, Some(10.0));
        let argon = [(GATE, 0), ("ao.ar_setpoint", 16384)];
        let tenth = rise(&mut rig, &argon, 2.0, 3.0);
        assert!((tenth / rise_of(10.0) - 1.0).abs() < 0.02, "{tenth}");
    }

    // The cryo chamber's outputs.
    const VENT_C: &str = "do.ch1";
    const ROUGH_C: &str = "do.ch2";
    const HI_VAC: &str = "do.ch3";
    const COMPRESSOR: &str = "do.ch4";
    const SENSOR: &str = "ai.ch2.value";

    fn cryo_chamber() -> Rig {
        let text = vc_config::CRYO_CHAMBER_BUS;
        let bus = resolve("bus.toml", text, &Catalogue::builtin().unwrap()).unwrap();
        Rig::new(bus, true)
    }

    /// The temperature its input reads, through the curve.
    fn kelvin(rig: &Rig) -> Option<f32> {
        let volts = rig.get(SENSOR) as f32 / 32767.0 * 10.0;
        let curve = rig.bus.curves.iter().find(|c| c.name == "DT-500DRC-E1");
        curve.unwrap().kelvin(volts)
    }

    fn truly(rig: &Rig) -> f64 {
        truth(rig, PartKind::CryoPump, COMPRESSOR, "temperature")
    }

    /// The chamber's true pressure: its base is below what the gauge reads.
    fn torr_c(rig: &Rig) -> f64 {
        truth(rig, PartKind::Chamber, "ai.ch1.value", "pressure")
    }

    /// Roughed, its pump cold, and its high-vacuum valve open.
    fn cold_chamber() -> Rig {
        let mut rig = cryo_chamber();
        run(&mut rig, &[(COMPRESSOR, 1), (ROUGH_C, 1)], 61.0);
        run(&mut rig, &[(ROUGH_C, 0), (HI_VAC, 1)], 20.0);
        rig
    }

    #[test]
    fn a_cryo_pump_cools_and_warms_with_its_compressor() {
        let mut rig = cryo_chamber();
        run(&mut rig, &[], 1.0);
        assert!((kelvin(&rig).unwrap() - 290.0).abs() < 1.0);
        assert_eq!(rig.get("di.ch1"), 0);
        run(&mut rig, &[(COMPRESSOR, 1)], 30.0);
        assert_eq!(rig.get("di.ch1"), 1);
        assert!((truly(&rig) - 152.5).abs() < 0.2, "{}", truly(&rig));
        run(&mut rig, &[], 31.0);
        assert_eq!(truly(&rig), 15.0);
        // 1.839 V, as the acceptance criterion has it.
        let volts = f64::from(rig.get(SENSOR)) / 3276.7;
        assert!((volts - 1.839).abs() < 0.001, "{volts} V");
        assert!((kelvin(&rig).unwrap() - 15.0).abs() < 0.02);
        run(&mut rig, &[(COMPRESSOR, 0)], 60.0);
        assert!((truly(&rig) - 152.5).abs() < 0.2, "{}", truly(&rig));
        run(&mut rig, &[], 61.0);
        assert_eq!(truly(&rig), 290.0);
    }

    #[test]
    fn a_cryo_pump_pumps_only_cold_and_through_its_open_valve() {
        // Cold with its valve shut: the chamber is as roughed.
        let mut rig = cryo_chamber();
        run(&mut rig, &[(COMPRESSOR, 1), (ROUGH_C, 1)], 61.0);
        let roughed = torr_c(&rig);
        assert!(roughed > 1e-3, "{roughed}");
        run(&mut rig, &[(HI_VAC, 1), (ROUGH_C, 0)], 20.0);
        // Its base is the leak over its speed.
        let base = torr_c(&rig);
        assert!((base / (1e-4 / 1500.0) - 1.0).abs() < 0.02, "{base}");
        // Shut again, the leak shows.
        run(&mut rig, &[(HI_VAC, 0)], 20.0);
        assert!(torr_c(&rig) > 100.0 * base);

        // Warm, an open valve does nothing.
        let mut rig = cryo_chamber();
        run(&mut rig, &[(ROUGH_C, 1)], 61.0);
        run(&mut rig, &[(HI_VAC, 1), (ROUGH_C, 0)], 20.0);
        assert!(torr_c(&rig) > 0.99 * roughed);
        // Nor does it pump into the foreline.
        let mut rig = cold_chamber();
        let before = truth(&rig, PartKind::Chamber, "ai.ch1.value", "foreline");
        run(&mut rig, &[(VENT_C, 1)], 5.0);
        let after = truth(&rig, PartKind::Chamber, "ai.ch1.value", "foreline");
        assert!((after - before).abs() < 1e-6);
    }

    const PURGE_C: &str = "do.ch5";
    const REGEN_C: &str = "do.ch6";
    const INSIDE: &str = "ai.ch3.value";

    /// [`cryo_chamber`] with the room inside its pump (D213).
    fn cryo_with_inside() -> Rig {
        let text = format!(
            "{}\n[sim.chamber.cryo.inside]\ngauge = \"{INSIDE}\"\nvolts_per_decade = 1.0\n\
             offset_v = 6.0\nvolume_l = 10.0\nleak = 1e-4\nvalve_conductance = 6000.0\n\
             purge = {{ valve = \"{PURGE_C}\", conductance = 5.0 }}\n\
             regen = {{ valve = \"{REGEN_C}\", conductance = 20.0 }}\n",
            vc_config::CRYO_CHAMBER_BUS
        );
        let bus = resolve("bus.toml", &text, &Catalogue::builtin().unwrap()).unwrap();
        Rig::new(bus, true)
    }

    fn inside(rig: &Rig) -> f64 {
        truth(rig, PartKind::CryoPump, COMPRESSOR, "pressure")
    }

    /// As the user described it: roughed to 50 mTorr and shut, it stays
    /// there until the pump is cold, and then pumps its own room out, and so
    /// what the gauge on its Regen port reads.
    #[test]
    fn a_cold_cryo_pump_pumps_out_its_own_inside() {
        let mut rig = cryo_with_inside();
        let roughed = |rig: &Rig| inside(rig) < 0.05;
        assert!(seconds_until(&mut rig, &[(REGEN_C, 1)], 60.0, roughed) < 60.0);
        run(&mut rig, &[(REGEN_C, 0), (COMPRESSOR, 1)], 30.0);
        assert!((0.04..0.06).contains(&inside(&rig)), "{}", inside(&rig));
        let warm = rig.get(INSIDE);
        run(&mut rig, &[], 31.0);
        // Its base is its leak over its speed.
        let base = inside(&rig);
        assert!((base / (1e-4 / 1500.0) - 1.0).abs() < 0.02, "{base}");
        // From 4.7 V to its bottom.
        assert!(rig.get(INSIDE) < warm - 13_000);
        assert!((torr_c(&rig) / 760.0 - 1.0).abs() < 0.01, "not the chamber");

        // Warm again, its leak shows: 1e-4 Torr·l/s into 10 l.
        run(&mut rig, &[(COMPRESSOR, 0)], 5.0);
        let before = inside(&rig);
        run(&mut rig, &[], 100.0);
        let rate = (inside(&rig) - before) / 100.0;
        assert!((rate / 1e-5 - 1.0).abs() < 0.01, "{rate}");
        rig.fault(INSIDE, FaultKind::Leak, Some(1e-2));
        let before = inside(&rig);
        run(&mut rig, &[], 10.0);
        let rate = (inside(&rig) - before) / 10.0;
        assert!((rate / 1e-3 - 1.0).abs() < 0.01, "{rate}");
    }

    /// What goes into each volume, less what leaves it, is what its pressure
    /// rose by, in every cycle and with every valve open in turn.
    #[test]
    fn the_flows_of_each_volume_add_up_to_what_its_pressure_does() {
        let turbo = matched();
        let gas = [("ao.ar_setpoint", 16384), ("do.ch3", 1)];
        let steps: [&[(&str, i32)]; 5] = [
            &[("do.ch1", 1), ("do_h2.ch5", 1)],
            &[("do.ch1", 0), ("do.ch5", 1), ("do_h2.ch3", 1)],
            &[("do.ch2", 1), ("do_h2.apc_open", 1)],
            &gas,
            &[("do.ch2", 0), ("do_h2.ch2", 1), ("do_h2.ch4", 1)],
        ];
        adds_up(turbo, &steps);
        let steps: [&[(&str, i32)]; 4] = [
            &[(ROUGH_C, 1), (REGEN_C, 1), (COMPRESSOR, 1)],
            &[(REGEN_C, 0), (ROUGH_C, 0), (HI_VAC, 1)],
            &[(PURGE_C, 1), (COMPRESSOR, 0)],
            &[(REGEN_C, 1), (VENT_C, 1)],
        ];
        adds_up(cryo_with_inside(), &steps);
        // The same pump with no inside, and so no valve to the foreline.
        let steps: [&[(&str, i32)]; 3] = [
            &[(ROUGH_C, 1), (COMPRESSOR, 1)],
            &[(HI_VAC, 1)],
            &[(ROUGH_C, 0), (VENT_C, 1)],
        ];
        adds_up(cryo_chamber(), &steps);
    }

    fn adds_up(mut rig: Rig, steps: &[&[(&str, i32)]]) {
        let plant = rig.sim.describe(&rig.bus);
        let mut was = plant.snapshot();
        let mut now = plant.snapshot();
        let dt = f64::from(rig.bus.cycle_ms) / 1000.0;
        let mut volumes = Vec::new();
        for (n, part) in plant.parts.iter().enumerate() {
            let v = part.values.start;
            let mut chambers = rig.bus.sim_chambers.iter();
            match part.kind {
                PartKind::Chamber => {
                    let c = chambers.find(|c| Target::Signal(c.gauge.input) == part.target);
                    let c = c.unwrap();
                    volumes.push((End::Chamber(n), v, f64::from(c.volume_l)));
                    volumes.push((End::Foreline(n), v + 1, f64::from(c.foreline.volume_l)));
                }
                PartKind::CryoPump if part.values.len() == 3 => {
                    volumes.push((End::CryoPump(n), v + 2, 10.0));
                }
                _ => {}
            }
        }
        let mut most_of = vec![0.0_f64; plant.paths.len()];
        for step in steps {
            run(&mut rig, step, 0.01);
            rig.sim.plant(&mut was);
            // 35 s: a cryo pump is cold after two of them.
            for _ in 0..3500 {
                run(&mut rig, &[], 0.01);
                rig.sim.plant(&mut now);
                for (most, path) in most_of.iter_mut().zip(&plant.paths) {
                    *most = most.max(now.values[path.value].abs());
                }
                for (end, pressure, litres) in &volumes {
                    let mut net = 0.0;
                    let mut most = 1e-9_f64;
                    for path in &plant.paths {
                        let flow = now.values[path.value];
                        if path.to == *end {
                            net += flow;
                        } else if path.from == *end {
                            net -= flow;
                        } else {
                            continue;
                        }
                        most = most.max(flow.abs());
                    }
                    let rose = (now.values[*pressure] - was.values[*pressure]) * litres / dt;
                    // Two pressures are subtracted, so to their last figures.
                    let to = 1e-9 * most + 1e-12 * now.values[*pressure] * litres / dt;
                    assert!((net - rose).abs() <= to, "{end:?}: {net} and {rose}");
                }
                std::mem::swap(&mut was, &mut now);
            }
        }
        // Each way was taken, but for the gas line that is left shut.
        for (most, path) in most_of.iter().zip(&plant.paths) {
            let shut = path.from == End::GasSupply;
            assert!(*most > 0.0 || shut, "{path:?}");
        }
    }

    /// The chamber is pumped through the valve and then the pump's room.
    #[test]
    fn the_chamber_and_the_cryo_pumps_inside_are_joined_by_the_valve() {
        let mut rig = cryo_with_inside();
        run(&mut rig, &[(ROUGH_C, 1), (REGEN_C, 1)], 60.0);
        run(
            &mut rig,
            &[(ROUGH_C, 0), (REGEN_C, 0), (COMPRESSOR, 1)],
            61.0,
        );
        run(&mut rig, &[(HI_VAC, 1)], 20.0);
        // Both leaks into the pump, and the chamber's through the valve.
        let (pump, chamber) = (inside(&rig), torr_c(&rig));
        assert!((pump / (2e-4 / 1500.0) - 1.0).abs() < 0.02, "{pump}");
        let across = 1e-4 / 6000.0;
        assert!(((chamber - pump) / across - 1.0).abs() < 0.02, "{chamber}");

        // Warm with the valve open, the two are one volume: 100 l and 10 l.
        run(&mut rig, &[(COMPRESSOR, 0)], 5.0);
        run(&mut rig, &[(PURGE_C, 1)], 1.0);
        run(&mut rig, &[(PURGE_C, 0)], 0.5);
        assert!((inside(&rig) / torr_c(&rig) - 1.0).abs() < 0.01);
        assert!((torr_c(&rig) - 760.0 * 5.0 / 110.0).abs() < 1.0);
    }

    /// Regen and Rough share the foreline, whose gauge sees both.
    #[test]
    fn regen_pumps_the_cryo_into_the_foreline() {
        let mut rig = cryo_with_inside();
        let foreline = |rig: &Rig| truth(rig, PartKind::Chamber, "ai.ch1.value", "foreline");
        run(&mut rig, &[], 20.0);
        let base = foreline(&rig);
        assert!(base < 2e-3, "{base}");
        run(&mut rig, &[(REGEN_C, 1)], 0.2);
        assert!(foreline(&rig) > 100.0, "{}", foreline(&rig));
        run(&mut rig, &[], 60.0);
        assert!(inside(&rig) < 2e-3 && foreline(&rig) < 2e-3);
        assert!((torr_c(&rig) / 760.0 - 1.0).abs() < 0.01, "not the chamber");
    }

    #[test]
    fn a_dead_compressor_warms_the_pump_and_the_chamber_with_it() {
        let mut rig = cold_chamber();
        let base = torr_c(&rig);
        rig.fault(COMPRESSOR, FaultKind::CompressorOff, None);
        run(&mut rig, &[], 1.0);
        assert_eq!(rig.get("di.ch1"), 0, "its contact says so");
        assert!(truly(&rig) > 17.0 && kelvin(&rig).unwrap() > 17.0);
        // Above 20 K after 2.2 s.
        run(&mut rig, &[], 20.0);
        assert!(torr_c(&rig) > 100.0 * base);
        rig.clear(COMPRESSOR, FaultKind::CompressorOff);
        run(&mut rig, &[], 20.0);
        assert_eq!(truly(&rig), 15.0);
        assert!((torr_c(&rig) / base - 1.0).abs() < 0.02);
    }

    #[test]
    fn a_heat_load_settles_a_cryo_pump_warmer() {
        let mut rig = cold_chamber();
        rig.fault(COMPRESSOR, FaultKind::HeatLoad, Some(3.0));
        run(&mut rig, &[], 5.0);
        assert_eq!(truly(&rig), 18.0);
        let base = torr_c(&rig);
        rig.fault(COMPRESSOR, FaultKind::HeatLoad, Some(10.0));
        run(&mut rig, &[], 20.0);
        assert_eq!(truly(&rig), 25.0);
        assert!(torr_c(&rig) > 100.0 * base, "it does not pump");
        // Never warmer than with no compressor.
        rig.fault(COMPRESSOR, FaultKind::HeatLoad, Some(400.0));
        run(&mut rig, &[], 125.0);
        assert_eq!(truly(&rig), 290.0);
        rig.clear(COMPRESSOR, FaultKind::HeatLoad);
        run(&mut rig, &[], 61.0);
        assert_eq!(truly(&rig), 15.0);
    }

    #[test]
    fn a_saturated_cryo_pump_is_cold_and_pumps_less() {
        let mut rig = cold_chamber();
        let base = torr_c(&rig);
        rig.fault(COMPRESSOR, FaultKind::Saturated, Some(0.1));
        run(&mut rig, &[], 20.0);
        assert_eq!(truly(&rig), 15.0);
        assert!((kelvin(&rig).unwrap() - 15.0).abs() < 0.02);
        assert!((torr_c(&rig) / base - 10.0).abs() < 0.3);
        rig.clear(COMPRESSOR, FaultKind::Saturated);
        run(&mut rig, &[], 20.0);
        assert!((torr_c(&rig) / base - 1.0).abs() < 0.02);
        let over = Fault::on(rig.id(COMPRESSOR), FaultKind::Saturated, Some(1.5));
        let refused = rig.sim.set_fault(over).unwrap_err().to_string();
        assert_eq!(refused, "`saturated` must be 0 to 1");
    }

    #[test]
    fn a_cryo_sensors_faults_leave_the_pump_as_it_is() {
        let mut rig = cold_chamber();
        let base = torr_c(&rig);
        rig.fault(SENSOR, FaultKind::Dead, None);
        run(&mut rig, &[], 1.0);
        assert_eq!((rig.get(SENSOR), kelvin(&rig)), (0, None));
        assert_eq!(truly(&rig), 15.0);
        assert!((torr_c(&rig) / base - 1.0).abs() < 0.02);
        rig.clear(SENSOR, FaultKind::Dead);
        run(&mut rig, &[], 0.1);
        assert!((kelvin(&rig).unwrap() - 15.0).abs() < 0.02);
        // Frozen, a pump that warms still reads cold.
        rig.fault(SENSOR, FaultKind::Frozen, None);
        run(&mut rig, &[(COMPRESSOR, 0)], 30.0);
        assert!((kelvin(&rig).unwrap() - 15.0).abs() < 0.02);
        assert!(truly(&rig) > 80.0);
        rig.clear(SENSOR, FaultKind::Frozen);
        run(&mut rig, &[], 0.1);
        assert!(kelvin(&rig).unwrap() > 80.0);
    }

    #[test]
    fn a_stalled_turbo_runs_down_and_does_not_start() {
        let mut rig = demo();
        pump_down(&mut rig);
        assert_eq!(rig.get("di.ch7"), 1);
        rig.fault(TURBO, FaultKind::Stalled, None);
        run(&mut rig, &[], 10.0);
        // Told to run and below speed, it says it is accelerating.
        assert_eq!((rig.get("di.ch7"), rig.get("di.ch8")), (0, 1));
        assert!(rig.pressure() > 5e-4);
        rig.clear(TURBO, FaultKind::Stalled);
        let took = seconds_until(&mut rig, &[], 20.0, |r| r.get("di.ch7") == 1);
        assert!((took - 6.0).abs() < 0.05, "{took}");
    }

    #[test]
    fn a_stuck_throttle_valve_stays_where_it_is() {
        let mut rig = demo();
        let open = [("do_h2.apc_open", 1)];
        run(&mut rig, &open, 0.76);
        rig.fault("ai_apc.position", FaultKind::Stuck, None);
        run(&mut rig, &open, 3.0);
        let at = rig.sim.chambers[0].throttle.as_ref().unwrap().at;
        assert!((at - 50.0).abs() < 1.0, "{at}");
        assert_eq!(
            (rig.get("di_rf.apc_open"), rig.get("di_rf.apc_closed")),
            (0, 0)
        );
        rig.clear("ai_apc.position", FaultKind::Stuck);
        run(&mut rig, &open, 0.8);
        assert_eq!(rig.get("di_rf.apc_open"), 1);
    }

    #[test]
    fn an_mfcs_flow_faults_change_the_gas_and_what_it_reads() {
        const FLOW: &str = "ai_mfc.ar_flow";
        const SET: &str = "ao.ar_setpoint";
        let near = |a: f64, b: f64| (a - b).abs() < 0.05;
        let mut rig = demo();
        run(&mut rig, &[(SET, 16384)], 5.0);
        assert!(near(rig.argon(), 100.0) && near(rig.argon_reads(), 100.0));
        // Stuck: the setpoint does nothing.
        rig.fault(FLOW, FaultKind::Stuck, None);
        run(&mut rig, &[(SET, 0)], 5.0);
        assert!(near(rig.argon(), 100.0) && near(rig.argon_reads(), 100.0));
        // Stuck and out of gas: none, and it is stuck still when gas is back.
        rig.fault(FLOW, FaultKind::MaxSccm, Some(0.0));
        run(&mut rig, &[], 0.1);
        assert_eq!((rig.argon(), rig.argon_reads()), (0.0, 0.0));
        rig.clear(FLOW, FaultKind::MaxSccm);
        run(&mut rig, &[], 0.1);
        assert!(near(rig.argon(), 100.0));
        rig.clear(FLOW, FaultKind::Stuck);
        run(&mut rig, &[], 5.0);
        assert!(near(rig.argon(), 0.0));
        // Wide open: the top of its scale, with nothing set.
        rig.fault(FLOW, FaultKind::WideOpen, None);
        run(&mut rig, &[], 5.0);
        assert!(near(rig.argon(), 200.0) && near(rig.argon_reads(), 200.0));
        rig.clear(FLOW, FaultKind::WideOpen);
        // Leaking through: no lower, and the setpoint above it as ever.
        rig.fault(FLOW, FaultKind::LeaksSccm, Some(3.0));
        run(&mut rig, &[], 5.0);
        assert!(near(rig.argon(), 3.0) && near(rig.argon_reads(), 3.0));
        run(&mut rig, &[(SET, 16384)], 5.0);
        assert!(near(rig.argon(), 100.0));
        rig.clear(FLOW, FaultKind::LeaksSccm);
        // A weak supply: no higher.
        rig.fault(FLOW, FaultKind::MaxSccm, Some(60.0));
        run(&mut rig, &[], 5.0);
        assert!(near(rig.argon(), 60.0) && near(rig.argon_reads(), 60.0));
        // It enters only through its valve.
        assert!(rig.pressure() > 759.0);
    }

    #[test]
    fn an_mfcs_reading_faults_leave_its_flow_right() {
        const FLOW: &str = "ai_mfc.ar_flow";
        let mut rig = demo();
        run(&mut rig, &[("ao.ar_setpoint", 16384)], 5.0);
        let near = |a: f64, b: f64| (a - b).abs() < 0.05;
        rig.fault(FLOW, FaultKind::OffsetV, Some(-0.5));
        run(&mut rig, &[], 0.1);
        assert!(near(rig.argon_reads(), 90.0) && near(rig.argon(), 100.0));
        rig.clear(FLOW, FaultKind::OffsetV);
        rig.fault(FLOW, FaultKind::Dead, None);
        run(&mut rig, &[], 0.1);
        assert!(near(rig.argon_reads(), 0.0) && near(rig.argon(), 100.0));
        rig.clear(FLOW, FaultKind::Dead);
        run(&mut rig, &[], 0.1);
        rig.fault(FLOW, FaultKind::Frozen, None);
        run(&mut rig, &[("ao.ar_setpoint", 0)], 5.0);
        assert!(near(rig.argon_reads(), 100.0) && near(rig.argon(), 0.0));
        rig.clear(FLOW, FaultKind::Frozen);
        run(&mut rig, &[], 0.1);
        assert!(near(rig.argon_reads(), 0.0));
    }

    #[test]
    fn a_gauges_faults_hide_the_chamber_behind_it() {
        const GAUGE: &str = "ai.ch1.value";
        let mut rig = demo();
        pump_down(&mut rig);
        let volts = |r: &Rig| f64::from(r.get(GAUGE)) / 3276.7;
        let true_volts = volts(&rig);
        rig.fault(GAUGE, FaultKind::OffsetV, Some(2.0));
        run(&mut rig, &[], 0.1);
        assert!((volts(&rig) - true_volts - 2.0).abs() < 0.01);
        rig.clear(GAUGE, FaultKind::OffsetV);
        run(&mut rig, &[], 0.1);
        // Frozen, or dead, while the chamber is vented; the other gauge
        // sees it.
        rig.fault(GAUGE, FaultKind::Frozen, None);
        run(&mut rig, &[(GATE, 0), (VENT, 1)], 30.0);
        assert!((volts(&rig) - true_volts).abs() < 0.01);
        assert!(rig.pressure() > 700.0 && baratron(&rig) > 0.99);
        rig.fault(GAUGE, FaultKind::Dead, None);
        rig.clear(GAUGE, FaultKind::Frozen);
        run(&mut rig, &[], 0.1);
        assert_eq!(rig.get(GAUGE), 0);
        rig.clear(GAUGE, FaultKind::Dead);
        run(&mut rig, &[], 0.1);
        assert!(chamber(&rig) > 700.0);
        // The foreline's and the linear one are gauges as well.
        for gauge in ["ai.ch2.value", "ai_ll.ch2.value"] {
            rig.fault(gauge, FaultKind::Dead, None);
            run(&mut rig, &[], 0.1);
            assert_eq!(rig.get(gauge), 0);
        }
    }

    #[test]
    fn a_leak_and_a_roughing_pump_that_stops() {
        let mut rig = demo();
        pump_down(&mut rig);
        run(&mut rig, &[(GATE, 0)], 1.0);
        rig.fault("ai.ch1.value", FaultKind::Leak, Some(5.0));
        let from = rig.pressure();
        run(&mut rig, &[], 1.0);
        let risen = rig.pressure() - from;
        assert!((risen / 0.25 - 1.0).abs() < 0.01, "{risen}");
        // Cleared, the bus file's leak is back.
        rig.clear("ai.ch1.value", FaultKind::Leak);
        let from = rig.pressure();
        run(&mut rig, &[], 1.0);
        assert!(rig.pressure() - from < 2e-4);

        // The load lock's foreline has no gauge; its pump is the chamber's.
        let mut rig = demo();
        rig.fault("ai_ll.ch1.value", FaultKind::PumpOff, None);
        run(&mut rig, &[("do_h2.ch5", 1)], 30.0);
        assert!(torr(&rig, "ai_ll.ch1.value") > 700.0);
        rig.clear("ai_ll.ch1.value", FaultKind::PumpOff);
        run(&mut rig, &[], 30.0);
        assert!(torr(&rig, "ai_ll.ch1.value") < 0.1);
    }

    #[test]
    fn a_generator_with_no_forward_power_or_too_much_reflected() {
        let mut rig = matched();
        let on = [("ao_rf.setpoint", 16384), ("do.ch6", 1)];
        run(&mut rig, &on, 2.0);
        let forward = rig.get("ai_rf.forward");
        rig.fault("ai_rf.reflected", FaultKind::ReflectedPct, Some(40.0));
        run(&mut rig, &on, 0.1);
        let share = f64::from(rig.get("ai_rf.reflected")) / f64::from(forward);
        assert!((share - 0.4).abs() < 0.01, "{share}");
        rig.fault("ai_rf.forward", FaultKind::NoForward, None);
        run(&mut rig, &on, 2.0);
        assert!(rig.get("ai_rf.forward") <= 1);
        assert_eq!(rig.get("di_rf.ch1"), 1);
        rig.sim.clear_faults();
        run(&mut rig, &on, 2.0);
        assert_eq!(rig.get("ai_rf.forward"), forward);
        let share = f64::from(rig.get("ai_rf.reflected")) / f64::from(forward);
        assert!((share - 0.03).abs() < 0.01, "{share}");
    }

    /// The demo tool with its match's two errors wired as well, and with no
    /// plasma to strike.
    fn matched_text() -> String {
        with_errors(&vc_config::demo_bus_without_plasma())
    }

    /// The same with its plasma.
    fn plasma_text() -> String {
        with_errors(vc_config::DEMO_BUS)
    }

    fn with_errors(demo: &str) -> String {
        let tuning = "tuning = \"di_rf.match_tuning\"\n";
        assert!(demo.contains(tuning));
        let errors = "mag_error = \"ai_e.ch1.value\"\nphase_error = \"ai_e.ch2.value\"\n";
        let demo = demo.replace(tuning, &format!("{tuning}{errors}"));
        format!("{demo}\n[[slave]]\nposition = 15\ntype = \"EL3062\"\nname = \"ai_e\"\n")
    }

    fn matched_from(text: &str) -> Rig {
        let bus = resolve("bus.toml", text, &Catalogue::builtin().unwrap()).unwrap();
        Rig::new(bus, true)
    }

    fn matched() -> Rig {
        matched_from(&matched_text())
    }

    /// Half of full power: 625 W on the demo.
    const RF: [(&str, i32); 2] = [("ao_rf.setpoint", 16384), ("do.ch6", 1)];
    const HOLD: &str = "relay_m.ch1";

    /// The share of forward power that reads as reflected.
    fn reflected(rig: &Rig) -> f64 {
        f64::from(rig.get("ai_rf.reflected")) / f64::from(rig.get("ai_rf.forward"))
    }

    /// Where the load and the tune capacitor read to be, in %.
    fn capacitors(rig: &Rig) -> (f64, f64) {
        let pct = |name: &str| f64::from(rig.get(name)) / 327.67;
        (pct("ai_m.load"), pct("ai_m.tune"))
    }

    #[track_caller]
    fn near(a: (f64, f64), b: (f64, f64)) {
        let close = (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1;
        assert!(close, "{a:?} is not {b:?}");
    }

    /// Reflected power falls as the match tunes, to what the generator
    /// reflects with no match in the model (Goal 19).
    #[test]
    fn a_match_let_go_tunes_while_there_is_rf() {
        let mut rig = matched();
        // Half its travel, at 3 s from end to end, to where it waits.
        run(&mut rig, &[], 1.0);
        assert_eq!(rig.get("di_rf.match_tuning"), 1, "the motors run");
        run(&mut rig, &[], 1.0);
        near(capacitors(&rig), (50.0, 50.0));
        assert_eq!(rig.get("di_rf.match_tuning"), 0);
        // 8 % and 11 % away: 3 % and 0.25 times 185.
        rig.sim.set_fault(no_auto(&rig)).unwrap();
        run(&mut rig, &RF, 1.0);
        assert!(
            (reflected(&rig) - 0.4925).abs() < 0.005,
            "{}",
            reflected(&rig)
        );
        // Its errors: 2 V for all of its travel at full power, so a hundredth
        // of the way at half power is 10 mV. The other is negative, which a
        // 0-10 V terminal reads as 0.
        let volts = |name: &str| f64::from(rig.get(name)) / 3276.7;
        assert!((volts("ai_e.ch1.value") - 0.08).abs() < 0.002);
        assert_eq!(rig.get("ai_e.ch2.value"), 0);
        rig.clear(HOLD, FaultKind::NoAuto);
        let took = seconds_until(&mut rig, &[], 5.0, |r| reflected(r) < 0.031);
        assert!((0.2..0.5).contains(&took), "{took} s for 11 %");
        run(&mut rig, &[], 1.0);
        near(capacitors(&rig), (42.0, 61.0));
        assert!((reflected(&rig) - 0.03).abs() < 0.001);
        assert_eq!(
            (rig.get("ai_e.ch1.value"), rig.get("ai_e.ch2.value")),
            (0, 0)
        );
        // RF off: back to where it waits.
        run(&mut rig, &[("do.ch6", 0)], 3.0);
        near(capacitors(&rig), (50.0, 50.0));
    }

    fn no_auto(rig: &Rig) -> Fault {
        Fault::on(rig.id(HOLD), FaultKind::NoAuto, None)
    }

    #[test]
    fn a_match_does_not_tune_at_a_power_too_small() {
        // 0.4 % of full power, then 0.6 %.
        let mut rig = matched();
        run(&mut rig, &[], 2.0);
        run(&mut rig, &[("ao_rf.setpoint", 131), ("do.ch6", 1)], 3.0);
        near(capacitors(&rig), (50.0, 50.0));
        run(&mut rig, &[("ao_rf.setpoint", 197)], 3.0);
        near(capacitors(&rig), (42.0, 61.0));
        // With nowhere to wait, it stays where it tuned to.
        let text = matched_text().replace("rf_off = { load = 50.0, tune = 50.0 }\n", "");
        let mut rig = matched_from(&text);
        run(&mut rig, &[], 2.0);
        near(capacitors(&rig), (0.0, 0.0));
        run(&mut rig, &RF, 4.0);
        run(&mut rig, &[("do.ch6", 0)], 4.0);
        near(capacitors(&rig), (42.0, 61.0));
    }

    #[test]
    fn a_held_match_goes_to_its_set_positions_and_reflects_for_it() {
        let mut rig = matched();
        let held = [(HOLD, 1), ("ao_m.load", 9830), ("ao_m.tune", 19987)];
        run(&mut rig, &[&held[..], &RF].concat(), 4.0);
        // 12 % away with one: 3 % and 0.25 times 144.
        near(capacitors(&rig), (30.0, 61.0));
        assert!(
            (reflected(&rig) - 0.39).abs() < 0.005,
            "{}",
            reflected(&rig)
        );
        // All of it, and no more, far away.
        run(&mut rig, &[("ao_m.load", 32767)], 4.0);
        assert!((reflected(&rig) - 1.0).abs() < 0.001, "{}", reflected(&rig));
        // Let go, it tunes, whatever its set positions still say.
        run(&mut rig, &[(HOLD, 0)], 4.0);
        assert!((reflected(&rig) - 0.03).abs() < 0.001);
        // One without set positions stays where it is.
        let wires = "load_setpoint = \"ao_m.load\"\ntune_setpoint = \"ao_m.tune\"\n";
        let text = matched_text();
        assert!(text.contains(wires));
        let mut rig = matched_from(&text.replace(wires, ""));
        run(&mut rig, &[], 2.0);
        run(&mut rig, &[&held[..], &RF].concat(), 4.0);
        near(capacitors(&rig), (50.0, 50.0));
    }

    /// Each fault of a match: what the plant does, what reads, and what is
    /// left once it is cleared.
    #[test]
    fn a_match_that_sticks_or_does_not_tune_or_whose_plasma_changes() {
        let mut rig = matched();
        run(&mut rig, &RF, 4.0);
        // Another plasma: it follows, and reflects on the way there.
        rig.fault("ai_m.tune", FaultKind::MatchedPct, Some(91.0));
        run(&mut rig, &[], 0.1);
        assert!(reflected(&rig) > 0.5, "{}", reflected(&rig));
        run(&mut rig, &[], 2.0);
        near(capacitors(&rig), (42.0, 91.0));
        assert!((reflected(&rig) - 0.03).abs() < 0.001);
        // Stuck there, the old plasma back: 30 % away is all of it.
        rig.fault("ai_m.tune", FaultKind::Stuck, None);
        rig.clear("ai_m.tune", FaultKind::MatchedPct);
        run(&mut rig, &[], 3.0);
        near(capacitors(&rig), (42.0, 91.0));
        assert!((reflected(&rig) - 1.0).abs() < 0.001);
        assert_eq!(rig.get("di_rf.match_tuning"), 0);
        rig.clear("ai_m.tune", FaultKind::Stuck);
        run(&mut rig, &[], 3.0);
        near(capacitors(&rig), (42.0, 61.0));
        // It does not tune, and still goes where it is held.
        rig.sim.set_fault(no_auto(&rig)).unwrap();
        run(&mut rig, &[("do.ch6", 0)], 3.0);
        near(capacitors(&rig), (42.0, 61.0));
        let held = [(HOLD, 1), ("ao_m.load", 16384), ("ao_m.tune", 16384)];
        run(&mut rig, &held, 3.0);
        near(capacitors(&rig), (50.0, 50.0));
        run(&mut rig, &[&[(HOLD, 0)][..], &RF].concat(), 3.0);
        assert!(reflected(&rig) > 0.4, "{}", reflected(&rig));
        // The generator's own share stands above what its match does.
        rig.fault("ai_rf.reflected", FaultKind::ReflectedPct, Some(10.0));
        run(&mut rig, &[], 0.1);
        assert!((reflected(&rig) - 0.1).abs() < 0.001);
    }

    /// A reading that is wrong leaves the capacitor, and what is reflected,
    /// as they are.
    #[test]
    fn a_position_that_reads_wrong_does_not_move_the_capacitor() {
        let mut rig = matched();
        run(&mut rig, &RF, 4.0);
        let is = |rig: &Rig| truth(rig, PartKind::MatchCapacitor, "ai_m.load", "position");
        for (kind, value, reads) in [
            (FaultKind::Dead, None, 0.0),
            (FaultKind::OffsetV, Some(1.0), 52.0),
        ] {
            rig.fault("ai_m.load", kind, value);
            run(&mut rig, &[], 0.1);
            near(capacitors(&rig), (reads, 61.0));
            assert!((is(&rig) - 42.0).abs() < 0.01);
            assert!((reflected(&rig) - 0.03).abs() < 0.001);
            rig.clear("ai_m.load", kind);
            run(&mut rig, &[], 0.1);
        }
        rig.fault("ai_m.load", FaultKind::Frozen, None);
        run(&mut rig, &[("do.ch6", 0)], 3.0);
        near(capacitors(&rig), (42.0, 50.0));
        assert!((is(&rig) - 50.0).abs() < 0.01);
        rig.clear("ai_m.load", FaultKind::Frozen);
        run(&mut rig, &[], 0.1);
        near(capacitors(&rig), (50.0, 50.0));
        let adds = truth(&rig, PartKind::Match, HOLD, "adds to reflected");
        assert!((adds - 46.25).abs() < 0.1, "{adds}");
    }

    const PLASMA: &str = "do.ch6";
    /// 150 W of 1250.
    const STRIKE: [(&str, i32); 2] = [("ao_rf.setpoint", 3932), ("do.ch6", 1)];
    /// The match held at 45 % and 58 %.
    const HELD: [(&str, i32); 3] = [(HOLD, 1), ("ao_m.load", 14745), ("ao_m.tune", 19005)];

    /// The demo tool with the match held where the plasma lights and the
    /// chamber at `mtorr`, which it stays at with nothing pumping.
    fn at(mtorr: f64) -> Rig {
        at_in(&plasma_text(), mtorr)
    }

    fn at_in(text: &str, mtorr: f64) -> Rig {
        let mut rig = matched_from(text);
        rig.fault("ai.ch1.value", FaultKind::Leak, Some(0.0));
        run(&mut rig, &HELD, 2.0);
        rig.sim.chambers[0].pressure = mtorr / 1000.0;
        rig
    }

    fn lit(rig: &Rig) -> bool {
        truth(rig, PartKind::Plasma, PLASMA, "lit") > 0.5
    }

    /// It is dark, and nearly all is reflected, until all that it lights by
    /// has held for the delay; and it goes out with RF.
    #[test]
    fn a_plasma_lights_after_its_delay_and_goes_out_with_rf() {
        let mut rig = at(20.0);
        assert!(!lit(&rig));
        // 30 W of 150 is there in the second cycle.
        run(&mut rig, &STRIKE, 0.2);
        assert!(!lit(&rig));
        assert!((reflected(&rig) - 0.95).abs() < 0.01, "{}", reflected(&rig));
        run(&mut rig, &STRIKE, 0.05);
        assert!(lit(&rig));
        // 3 %, and 0.25 times 18.
        assert!(
            (reflected(&rig) - 0.075).abs() < 0.005,
            "{}",
            reflected(&rig)
        );
        run(&mut rig, &[("do.ch6", 0)], 0.5);
        assert!(!lit(&rig));
    }

    #[test]
    fn a_plasma_lights_at_a_pressure_and_stays_lit_below_it() {
        for (mtorr, lights) in [(14.0, false), (16.0, true), (9e3, true), (11e3, false)] {
            let mut rig = at(mtorr);
            run(&mut rig, &STRIKE, 1.0);
            assert_eq!(lit(&rig), lights, "{mtorr} mTorr");
        }
        let mut rig = at(20.0);
        run(&mut rig, &STRIKE, 1.0);
        for (mtorr, stays) in [(6.0, true), (4.0, false), (6.0, false), (16.0, true)] {
            rig.sim.chambers[0].pressure = mtorr / 1000.0;
            run(&mut rig, &[], 1.0);
            assert_eq!(lit(&rig), stays, "{mtorr} mTorr");
        }
        rig.sim.chambers[0].pressure = 11.0;
        run(&mut rig, &[], 0.1);
        assert!(!lit(&rig), "over its highest pressure");
    }

    /// 2.4 % of full power to light, and 0.8 % delivered to stay lit.
    #[test]
    fn a_plasma_lights_at_a_power_and_stays_lit_below_it() {
        let raw = |pct: f64| (pct * 327.67) as i32;
        let mut rig = at(20.0);
        run(
            &mut rig,
            &[("ao_rf.setpoint", raw(2.2)), ("do.ch6", 1)],
            2.0,
        );
        assert!(!lit(&rig));
        run(&mut rig, &[("ao_rf.setpoint", raw(2.6))], 2.0);
        assert!(lit(&rig));
        // 7.5 % of it is reflected.
        run(&mut rig, &[("ao_rf.setpoint", raw(1.0))], 2.0);
        assert!(lit(&rig));
        run(&mut rig, &[("ao_rf.setpoint", raw(0.8))], 2.0);
        assert!(!lit(&rig), "0.74 % is delivered");
        // All of its power reflected, by a match far off, it goes out too.
        run(&mut rig, &STRIKE, 2.0);
        assert!(lit(&rig));
        rig.fault("ai_m.load", FaultKind::MatchedPct, Some(90.0));
        run(&mut rig, &[], 0.1);
        assert!(!lit(&rig));
    }

    /// A strike needs the match where it is given, and in auto a match finds
    /// its matched point only once the plasma is lit.
    #[test]
    fn a_plasma_lights_only_with_the_match_near_its_strike_position() {
        // Told to hold at 38 % load, 7 away.
        let mut rig = at(20.0);
        run(&mut rig, &[("ao_m.load", 12451)], 1.0);
        run(&mut rig, &STRIKE, 1.0);
        assert!(!lit(&rig));
        // 41 % is near enough.
        run(&mut rig, &[("ao_m.load", 13434)], 1.0);
        assert!(lit(&rig));
        run(&mut rig, &[(HOLD, 0)], 1.0);
        near(capacitors(&rig), (42.0, 61.0));
        assert!(lit(&rig));
        // Out, it goes to what it finds in the dark, and does not come back.
        rig.fault(PLASMA, FaultKind::Dark, None);
        run(&mut rig, &[], 1.0);
        near(capacitors(&rig), (50.0, 50.0));
        rig.clear(PLASMA, FaultKind::Dark);
        run(&mut rig, &[], 2.0);
        assert!(!lit(&rig));
        // Let go at once, it is too far away before the delay is over: 0.15 s
        // from 5 % away.
        let mut rig = at(20.0);
        run(&mut rig, &STRIKE, 0.02);
        run(&mut rig, &[(HOLD, 0)], 2.0);
        assert!(!lit(&rig));
        // With no point to find in the dark, it stays where it is.
        let line = "\ndark = { load = 50.0, tune = 50.0 }";
        let text = plasma_text();
        assert!(text.contains(line));
        let mut rig = at_in(&text.replace(line, ""), 10.0);
        run(&mut rig, &STRIKE, 0.5);
        run(&mut rig, &[(HOLD, 0)], 1.0);
        near(capacitors(&rig), (45.0, 58.0));
    }

    #[test]
    fn a_plasma_that_goes_dark_or_is_harder_to_strike() {
        let mut rig = at(20.0);
        rig.fault(PLASMA, FaultKind::StrikesAt, Some(0.03));
        run(&mut rig, &STRIKE, 1.0);
        assert!(!lit(&rig));
        rig.clear(PLASMA, FaultKind::StrikesAt);
        run(&mut rig, &[], 1.0);
        assert!(lit(&rig));
        // Lit, it does not matter where it would light.
        rig.fault(PLASMA, FaultKind::StrikesAt, Some(0.03));
        run(&mut rig, &[], 1.0);
        assert!(lit(&rig));
        rig.fault(PLASMA, FaultKind::Dark, None);
        run(&mut rig, &[], 0.1);
        assert!(!lit(&rig) && reflected(&rig) > 0.9);
        // The generator's own share stands above this too.
        rig.fault("ai_rf.reflected", FaultKind::ReflectedPct, Some(10.0));
        run(&mut rig, &[], 0.1);
        assert!((reflected(&rig) - 0.1).abs() < 0.001);
    }

    /// A plasma with no `[sim.plasma.match]` lights wherever its match is,
    /// and one on a generator with no match lights too.
    #[test]
    fn a_plasma_lights_without_a_strike_position() {
        let (text, _) = split_plasma_match(&plasma_text());
        let mut rig = at_in(&text, 20.0);
        run(&mut rig, &[("ao_m.load", 0)], 3.0);
        run(&mut rig, &STRIKE, 0.5);
        assert!(rig.sim.plasmas[0].strike.is_none());
        // Lit, all is reflected this far away, and it goes out again.
        run(&mut rig, &[("ao_m.load", 11468)], 3.0);
        assert!(lit(&rig));
        let (before, rest) = text.split_once("[[sim.match]]").unwrap();
        let (_, after) = rest.split_once("[[sim.plasma]]").unwrap();
        let mut rig = at_in(&format!("{before}[[sim.plasma]]{after}"), 20.0);
        run(&mut rig, &STRIKE, 1.0);
        assert!(lit(&rig) && (reflected(&rig) - 0.03).abs() < 0.002);
    }

    /// `text` without its `[sim.plasma.match]`, and that.
    fn split_plasma_match(text: &str) -> (String, String) {
        let (before, rest) = text.split_once("[sim.plasma.match]").unwrap();
        let (section, after) = rest.split_once("[[sim.input]]").unwrap();
        (format!("{before}[[sim.input]]{after}"), section.to_owned())
    }

    /// With no match in the bus file the generator does what it did.
    #[test]
    fn a_generator_with_no_match_reflects_its_own_share() {
        let demo = vc_config::demo_bus_without_plasma();
        let (before, rest) = demo.split_once("[[sim.match]]").unwrap();
        let (_, after) = rest.split_once("\n\n").unwrap();
        let mut rig = matched_from(&format!("{before}{after}"));
        run(&mut rig, &RF, 2.0);
        assert!((reflected(&rig) - 0.03).abs() < 0.001);
        assert!(rig.sim.matches.is_empty());
    }

    /// The bench heater's contactor, on `do.ch6`, sticks like a valve: that
    /// is a weld when it is on. The controller is told to run and to heat.
    #[test]
    fn a_welded_contactor_powers_the_heater_with_its_output_off() {
        let text = include_str!("../../../tools/bench/heater/bus.toml");
        let bus = resolve("bus.toml", text, &Catalogue::builtin().unwrap()).unwrap();
        let mut rig = Rig::new(bus, true);
        for (register, value) in [(0, 0x0001), (0, 0x0100), (0x2103, 1000)] {
            rig.sim.ports[0].instruments[0]
                .write(register, value)
                .unwrap();
        }
        let celsius = |r: &Rig| {
            let steps = r.sim.ports[0].instruments[0].value(0x2000).unwrap();
            f64::from(steps as i16) / 10.0
        };
        rig.fault("do.ch6", FaultKind::Stuck, None);
        run(&mut rig, &[("do.ch6", 1)], 20.0);
        assert_eq!(celsius(&rig), 22.0, "it does not close");
        rig.clear("do.ch6", FaultKind::Stuck);
        run(&mut rig, &[], 1.0);
        rig.fault("do.ch6", FaultKind::Stuck, None);
        run(&mut rig, &[("do.ch6", 0)], 20.0);
        let welded = celsius(&rig);
        assert!(welded > 60.0, "{welded}");
        rig.clear("do.ch6", FaultKind::Stuck);
        run(&mut rig, &[], 20.0);
        assert!(celsius(&rig) < welded);
        // It is no valve and has no travel time.
        let kinds: Vec<_> = rig
            .sim
            .faults_of(Target::Signal(rig.id("do.ch6")))
            .collect();
        assert_eq!(kinds.len(), 1);
    }

    #[test]
    fn a_lost_bus_holds_its_inputs_and_drops_its_outputs_after_100_ms() {
        let mut rig = demo();
        let lost = Fault {
            target: Target::Bus,
            kind: FaultKind::Lost,
            value: None,
        };
        run(&mut rig, &[(ROUGH, 1), (TURBO, 1)], 7.0);
        let (gauge, rough) = (rig.get("ai.ch1.value"), rig.id(ROUGH));
        let (vent, at) = (rig.id(VENT), rig.pressure());
        rig.sim.set_fault(lost).unwrap();
        // For nine cycles the outputs stand; in the tenth they are off.
        for n in 1..=12 {
            rig.cycle(&[(VENT, 1)]);
            assert!(!rig.sim.bus_state().wkc_ok && !rig.sim.bus_state().link_up);
            assert_eq!(rig.sim.bus_output(rough), i32::from(n < 10), "cycle {n}");
            // What is sent does not arrive.
            assert_eq!(rig.sim.bus_output(vent), 0);
        }
        run(&mut rig, &[], 3.0);
        // The inputs read what they did; the plant went on without them.
        assert_eq!(rig.get("ai.ch1.value"), gauge);
        assert_eq!((rig.get("di.ch1"), rig.get("di.ch7")), (1, 1));
        assert!(rig.pressure() < at);
        let mut states = [SlaveState::OP; 2];
        rig.sim.slave_states(&mut states);
        assert_eq!(states, [SlaveState::default(); 2]);
        // Back: the inputs are the plant's, and what is sent arrives.
        rig.sim.clear_fault(Target::Bus, FaultKind::Lost).unwrap();
        rig.cycle(&[(ROUGH, 0), (TURBO, 0)]);
        assert!(rig.sim.bus_state().is_operational());
        assert_eq!((rig.get("di.ch2"), rig.get("di.ch7")), (1, 0));
        assert_eq!(rig.sim.bus_output(vent), 1);
    }

    /// The EL6021 has no watchdog, so what it was last sent stands.
    #[test]
    fn a_lost_bus_leaves_a_terminal_without_a_watchdog_as_it_was() {
        let text = include_str!("../../../tools/bench/heater/bus.toml");
        let bus = resolve("bus.toml", text, &Catalogue::builtin().unwrap()).unwrap();
        let control = bus.ports[0].control;
        let mut rig = Rig::new(bus, true);
        rig.image[control] = 1;
        rig.cycle(&[("do.ch6", 1)]);
        let contactor = rig.id("do.ch6");
        rig.sim
            .set_fault(Fault {
                target: Target::Bus,
                kind: FaultKind::Lost,
                value: None,
            })
            .unwrap();
        run(&mut rig, &[], 1.0);
        assert_eq!(rig.sim.bus_output(contactor), 0);
        assert_eq!(rig.sim.bus_output(control), 1);
    }

    #[test]
    fn a_frame_or_two_lost_leaves_the_outputs_on() {
        let mut rig = demo();
        run(&mut rig, &[(ROUGH, 1)], 1.0);
        let lost = Fault {
            target: Target::Bus,
            kind: FaultKind::Lost,
            value: None,
        };
        for _ in 0..20 {
            rig.sim.set_fault(lost).unwrap();
            run(&mut rig, &[], 0.09);
            rig.sim.clear_faults();
            run(&mut rig, &[], 0.01);
            assert_eq!(rig.get("di.ch1"), 1);
        }
    }

    #[test]
    fn with_no_air_every_valve_goes_to_rest_and_nothing_else_does() {
        let air = Fault {
            target: Target::Plant,
            kind: FaultKind::AirLost,
            value: None,
        };
        let mut rig = demo();
        pump_down(&mut rig);
        let on = [("do_h2.apc_open", 1), ("do.ch4", 1), ("do.ch3", 1)];
        run(&mut rig, &on, 3.0);
        rig.fault("do.ch3", FaultKind::Stuck, None);
        rig.sim.set_fault(air).unwrap();
        run(&mut rig, &on, 3.0);
        // The gate, with switches, and the foreline and oxygen valves, with
        // none, are shut with their outputs on; so the leak is not pumped.
        assert_eq!((rig.get("di.ch3"), rig.get("di.ch4")), (0, 1));
        assert!(rig.pressure() > 2e-4, "{}", rig.pressure());
        let shut = |r: &Rig, output: &str| {
            let output = r.id(output);
            let mut all = r.sim.actuators.iter();
            all.any(|a| a.output == output && !a.off_seat())
        };
        for valve in [GATE, FORE, "do.ch4"] {
            assert!(shut(&rig, valve), "{valve}");
            assert_eq!(rig.sim.bus_output(rig.id(valve)), 1, "{valve}");
        }
        // A stuck one stays; the turbo and the throttle valve need no air.
        assert!(!shut(&rig, "do.ch3"));
        assert_eq!((rig.get("di.ch7"), rig.get("di_rf.apc_open")), (1, 1));
        // Air back: each goes where its output says.
        rig.sim
            .clear_fault(Target::Plant, FaultKind::AirLost)
            .unwrap();
        run(&mut rig, &[], 1.0);
        assert_eq!((rig.get("di.ch3"), rig.get("di.ch4")), (1, 0));
        assert!(!shut(&rig, FORE));

        // A contactor needs none either, and a tool with nothing else has
        // no air to lose.
        let text = include_str!("../../../tools/bench/heater/bus.toml");
        let bus = resolve("bus.toml", text, &Catalogue::builtin().unwrap()).unwrap();
        let mut sim = SimBackend::new(&bus, true);
        assert_eq!(
            sim.set_fault(air),
            Err(FaultError::NotHere(FaultKind::AirLost))
        );
    }

    /// A snapshot of `rig`, and a truth of it by name.
    fn truth(rig: &Rig, kind: PartKind, name: &str, truth: &str) -> f64 {
        let plant = rig.sim.describe(&rig.bus);
        let mut now = plant.snapshot();
        rig.sim.plant(&mut now);
        now.values[plant.value(kind, name, truth).unwrap()]
    }

    #[test]
    fn a_snapshot_has_the_true_values_whatever_the_inputs_say() {
        let near = |a: f64, b: f64, by: f64| assert!((a - b).abs() <= by, "{a} is not {b}");
        let mut rig = matched();
        pump_down(&mut rig);
        let argon = [("ao.ar_setpoint", 16384), ("do.ch3", 1)];
        let rf = [("ao_rf.setpoint", 16384), ("do.ch6", 1)];
        let apc = [("do_h2.apc_open", 1)];
        rig.fault("ai.ch1.value", FaultKind::Dead, None);
        rig.fault("ai_mfc.ar_flow", FaultKind::Dead, None);
        rig.fault("ai_mfc.ar_flow", FaultKind::DeliversPct, Some(50.0));
        run(&mut rig, &[&argon[..], &rf, &apc].concat(), 5.0);
        let t = |kind, name, what| truth(&rig, kind, name, what);
        assert_eq!((rig.get("ai.ch1.value"), rig.get("ai_mfc.ar_flow")), (0, 0));
        near(
            t(PartKind::Chamber, "ai.ch1.value", "pressure"),
            rig.pressure(),
            0.0,
        );
        near(t(PartKind::Chamber, "ai.ch1.value", "gas"), 50.0, 0.1);
        near(
            t(PartKind::Chamber, "ai_ll.ch1.value", "pressure"),
            760.0,
            1.0,
        );
        near(t(PartKind::Mfc, "ai_mfc.ar_flow", "flow"), 100.0, 0.1);
        near(
            t(PartKind::GasLine, "ai_mfc.ar_flow", "entering"),
            50.0,
            0.1,
        );
        near(t(PartKind::GasLine, "ai_mfc.o2_flow", "entering"), 0.0, 0.0);
        near(t(PartKind::Valve, GATE, "position"), 1.0, 0.0);
        near(t(PartKind::Valve, ROUGH, "position"), 0.0, 0.0);
        near(t(PartKind::Valve, FORE, "position"), 1.0, 0.0);
        near(t(PartKind::Pump, TURBO, "speed"), 1.0, 0.0);
        near(
            t(PartKind::ThrottleValve, "ai_apc.position", "position"),
            100.0,
            0.0,
        );
        near(t(PartKind::Rf, "ai_rf.forward", "forward"), 5.0, 0.01);
        near(t(PartKind::Rf, "ai_rf.forward", "reflected"), 0.15, 0.01);
    }

    /// The two are the same to a device at first, and not in the plant.
    #[test]
    fn a_stuck_valve_and_a_failed_switch_differ_in_the_snapshot() {
        let mut stuck = demo();
        let mut switch = demo();
        stuck.fault(ROUGH, FaultKind::Stuck, None);
        switch.fault("di.ch1", FaultKind::Force, Some(0.0));
        for rig in [&mut stuck, &mut switch] {
            run(rig, &[(ROUGH, 1)], 5.0);
            assert_eq!(rig.get("di.ch1"), 0);
        }
        let of = |rig: &Rig| {
            (
                truth(rig, PartKind::Valve, ROUGH, "position"),
                truth(rig, PartKind::Chamber, "ai.ch1.value", "pressure") < 400.0,
            )
        };
        assert_eq!((of(&stuck), of(&switch)), ((0.0, false), (1.0, true)));
    }

    #[test]
    fn a_snapshot_lists_the_faults_in_force_and_since_when() {
        let mut rig = demo();
        let plant = rig.sim.describe(&rig.bus);
        let mut now = plant.snapshot();
        run(&mut rig, &[], 0.05);
        rig.fault(ROUGH, FaultKind::Stuck, None);
        run(&mut rig, &[], 0.05);
        rig.fault("ai.ch1.value", FaultKind::Leak, Some(2.0));
        let di1 = rig.id("di.ch1");
        rig.sim.force_input(di1, Some(7));
        run(&mut rig, &[], 0.01);
        rig.sim.plant(&mut now);
        let listed = |now: &PlantSnapshot| -> Vec<_> {
            let all = now.faults.iter().flatten();
            all.map(|f| (f.fault.kind, f.fault.value, f.since))
                .collect()
        };
        // The cycles count from 0: eleven are done.
        assert_eq!(now.cycle, 10);
        let leak = (FaultKind::Leak, Some(2.0), 10);
        let force = (FaultKind::Force, Some(1.0), 10);
        assert_eq!(listed(&now), [(FaultKind::Stuck, None, 5), leak, force]);
        // Set again it is the same fault, with its new value.
        rig.fault("ai.ch1.value", FaultKind::Leak, Some(3.0));
        rig.clear(ROUGH, FaultKind::Stuck);
        rig.sim.force_input(di1, None);
        rig.sim.plant(&mut now);
        assert_eq!(listed(&now), [(FaultKind::Leak, Some(3.0), 11)]);

        // One more than there are slots is refused, and not in force.
        rig.sim.clear_faults();
        let inputs: Vec<usize> = (0..rig.bus.signals.len())
            .filter(|s| rig.sim.names(Target::Signal(*s), Model::Input))
            .collect();
        for input in &inputs[..MAX_FAULTS] {
            let force = Fault::on(*input, FaultKind::Force, Some(0.0));
            rig.sim.set_fault(force).unwrap();
        }
        let stuck = Fault::on(rig.id(ROUGH), FaultKind::Stuck, None);
        assert_eq!(rig.sim.set_fault(stuck), Err(FaultError::TooMany));
        run(&mut rig, &[(ROUGH, 1)], 1.0);
        assert_eq!(truth(&rig, PartKind::Valve, ROUGH, "position"), 1.0);
    }

    /// Whatever the bus file, each part has its values in a place of its
    /// own, and every fault of the table but `force` is some part's.
    #[test]
    fn a_description_covers_the_table_and_the_snapshot() {
        let catalogue = Catalogue::builtin().unwrap();
        let heater = include_str!("../../../tools/bench/heater/bus.toml");
        let mut left: Vec<&FaultRow> = FAULTS.iter().collect();
        let cryo = vc_config::CRYO_CHAMBER_BUS;
        let geneva = vc_config::GENEVA_BUS;
        let drive = vc_config::BENCH_DRIVE_CONFIG;
        let evaporator = vc_config::EVAPORATOR_BUS;
        for text in [
            &plasma_text(),
            BENCH_CONFIG,
            heater,
            cryo,
            geneva,
            drive,
            evaporator,
        ] {
            let bus = resolve("bus.toml", text, &catalogue).unwrap();
            let sim = SimBackend::new(&bus, true);
            let plant = sim.describe(&bus);
            let mut end = 0;
            for part in &plant.parts {
                assert_eq!(
                    (part.values.start, part.values.len()),
                    (end, part.truths.len())
                );
                end = part.values.end;
                assert!(!part.faults.is_empty() && !part.name.is_empty(), "{part:?}");
                left.retain(|row| !part.faults.contains(row));
            }
            for path in &plant.paths {
                assert_eq!(path.value, end);
                end += 2;
            }
            assert_eq!(plant.snapshot().values.len(), end);
            left.retain(|row| !plant.whole.iter().any(|(_, r)| r == row));
        }
        let kinds: Vec<FaultKind> = left.iter().map(|row| row.kind).collect();
        assert_eq!(kinds, [FaultKind::Force]);
    }

    #[test]
    fn an_instrument_is_power_cycled_through_the_handle() {
        let text = include_str!("../../../tools/bench/heater/bus.toml");
        let bus = resolve("bus.toml", text, &Catalogue::builtin().unwrap()).unwrap();
        let (mut handle, mut sim) = crate::link(&bus, true);
        // Bit 9 of its status: it takes writes, until it loses its power.
        let writing = |sim: &SimBackend| {
            let status = sim.ports[0].instruments[0].value(0x2407).unwrap();
            status & 1 << 9 != 0
        };
        sim.ports[0].instruments[0].write(0, 1).unwrap();
        sim.receive();
        assert!(writing(&sim));
        handle.send(SimCommand::PowerCycle(0)).unwrap();
        sim.receive();
        assert!(!writing(&sim));
    }

    #[test]
    fn a_fault_is_refused_where_it_is_not_and_out_of_its_range() {
        use FaultKind::*;
        let mut rig = demo();
        let mut set = |name: &str, kind, value| {
            let fault = Fault::on(rig.id(name), kind, value);
            rig.sim.set_fault(fault).map_err(|e| e.to_string())
        };
        let refused = [
            (
                "ai.ch1.value",
                Stuck,
                None,
                "there is no `stuck` fault here",
            ),
            // The oxygen valve has no travel time; a pump is no valve.
            ("do.ch4", Slow, Some(2.0), "there is no `slow` fault here"),
            (TURBO, Stuck, None, "there is no `stuck` fault here"),
            // A forced output, and an MFC's `frozen` is not a second one.
            (ROUGH, Force, Some(1.0), "there is no `force` fault here"),
            ("ai.ch1.value", Leak, None, "`leak` needs a value"),
            (ROUGH, Stuck, Some(1.0), "`stuck` takes no value"),
            (
                "ai.ch1.value",
                Leak,
                Some(-1.0),
                "`leak` must be 0 to 1000 Torr·l/s",
            ),
            (
                "ai.ch1.value",
                Leak,
                Some(f64::NAN),
                "`leak` must be 0 to 1000 Torr·l/s",
            ),
            (ROUGH, Slow, Some(0.5), "`slow` must be 1 to 100 times"),
            ("di.ch1", Force, Some(2.0), "`force` must be 0 to 1"),
            (
                "ai.ch1.value",
                Force,
                Some(0.5),
                "`force` must be a whole number",
            ),
        ];
        for (name, kind, value, why) in refused {
            assert_eq!(set(name, kind, value), Err(why.to_owned()), "{name}");
        }
        let far = Fault::on(usize::MAX, Force, Some(1.0));
        assert_eq!(rig.sim.set_fault(far), Err(FaultError::NotHere(Force)));
        let none = Fault {
            target: Target::Instrument(0),
            kind: Silent,
            value: None,
        };
        assert_eq!(rig.sim.set_fault(none), Err(FaultError::NotHere(Silent)));
    }

    /// Each row of the table is reached by some target, has a name that
    /// finds it, and is the only one of its kind on that target.
    #[test]
    fn every_row_of_the_table_has_a_target() {
        let catalogue = Catalogue::builtin().unwrap();
        let heater = include_str!("../../../tools/bench/heater/bus.toml");
        let demo = plasma_text();
        let (cryo, geneva) = (vc_config::CRYO_CHAMBER_BUS, vc_config::GENEVA_BUS);
        let drive = vc_config::BENCH_DRIVE_CONFIG;
        let evaporator = vc_config::EVAPORATOR_BUS;
        let buses = [&demo, BENCH_CONFIG, heater, cryo, geneva, drive, evaporator];
        let mut seen = vec![false; FAULTS.len()];
        for text in buses {
            let bus = resolve("bus.toml", text, &catalogue).unwrap();
            let sim = SimBackend::new(&bus, true);
            let signals = (0..bus.signals.len()).map(Target::Signal);
            let others = [Target::Instrument(0), Target::Bus, Target::Plant];
            for target in signals.chain(others) {
                let rows: Vec<&FaultRow> = sim.faults_of(target).collect();
                for row in &rows {
                    let same = rows.iter().filter(|r| r.kind == row.kind);
                    assert_eq!(same.count(), 1, "{target:?} {row:?}");
                    let n = FAULTS.iter().position(|r| r == *row).unwrap();
                    seen[n] = true;
                }
            }
        }
        for (row, seen) in FAULTS.iter().zip(seen) {
            assert!(seen, "{row:?}");
            assert_eq!(FaultKind::named(row.kind.name()), Some(row.kind));
        }
        assert_eq!(FaultKind::named("asleep"), None);
    }

    /// Two runs with the same faults in the same cycles are equal, and once
    /// they are cleared a chamber is where a healthy one is.
    #[test]
    fn the_same_faults_give_the_same_run() {
        let trace = || {
            let mut rig = demo();
            let mut seen = Vec::new();
            pump_down(&mut rig);
            for n in 0..2000 {
                match n {
                    100 => rig.fault("ai.ch1.value", FaultKind::Leak, Some(1.0)),
                    200 => rig.fault(GATE, FaultKind::Stuck, None),
                    300 => rig.fault("ai.ch1.value", FaultKind::Frozen, None),
                    1000 => rig.sim.clear_faults(),
                    _ => {}
                }
                rig.cycle(&[(GATE, i32::from(!(250..900).contains(&n)))]);
                seen.push(rig.image.clone());
            }
            (seen, rig.pressure())
        };
        let (one, two) = (trace(), trace());
        assert!(one == two);
        assert!(one.1 < 2e-5, "{}", one.1);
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
