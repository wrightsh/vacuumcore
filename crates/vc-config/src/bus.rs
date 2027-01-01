//! The bus file and its resolution against a catalogue.

use std::collections::BTreeMap;
use std::ops::Range;

use serde::Deserialize;
use vc_device::{GenevaCount, MAX_POCKETS, PocketCodes};

use crate::catalogue::RawScale;
use crate::devices::MAX_POSITION_INPUTS;
use crate::instruments::{RawBusInstrument, RawPort, resolve_instrument, resolve_port};
use crate::{
    Catalogue, Curve, Direction, Error, ParamType, RawType, ResolvedInstrument, ResolvedPort,
    Scale, SignalKind, TerminalType,
};

/// A CoE object to write before the bus is activated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sdo {
    pub index: u16,
    pub subindex: u8,
    pub ty: ParamType,
    pub value: u32,
}

/// One slave of the configured bus.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedSlave {
    /// Ring position, counting from 0 at the master.
    pub position: u16,
    pub name: String,
    pub terminal: TerminalType,
    pub sdos: Vec<Sdo>,
    /// This slave's signals in [`ResolvedBus::signals`], in the order of
    /// `terminal.signals`.
    pub signals: Range<usize>,
}

/// An instrument on a port: `ports[port].instruments[instrument]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstrumentRef {
    pub port: usize,
    pub instrument: usize,
}

/// One signal of the configured bus, with the bus file's overrides
/// applied.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedSignal {
    /// `<slave name>.<signal name>`, unique on the bus; for a register,
    /// `<instrument name>.<signal name>`.
    pub name: String,
    /// Index into [`ResolvedBus::slaves`]; for a register, its port's.
    pub slave: usize,
    /// Set when the signal is an instrument's register (Goal 17) and not
    /// process data of the slave.
    pub instrument: Option<InstrumentRef>,
    pub direction: Direction,
    pub raw_type: RawType,
    pub scale: Option<Scale>,
    /// Indices into [`ResolvedBus::signals`] of status bits that mark this
    /// input as invalid while set.
    pub fault: Vec<usize>,
    pub max_toggle_hz: Option<f32>,
    /// Raw value written by "all off" and on shutdown. Outputs only.
    pub safe: i32,
}

impl ResolvedSignal {
    pub fn kind(&self) -> SignalKind {
        match self.raw_type {
            RawType::Bool => SignalKind::Digital,
            _ => SignalKind::Analog,
        }
    }
}

/// Simulator wiring: input `to` follows output `from`. Both are indices
/// into [`ResolvedBus::signals`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimLink {
    pub from: usize,
    pub to: usize,
    /// For an analog link, the time constant of a first-order lag in ms, so
    /// the input follows like an MFC's flow follows its setpoint; 0 follows
    /// at once.
    pub lag_ms: u32,
}

/// Simulator model of a two-position actuator on a digital output. While
/// the output is on it moves toward actuated, while off toward rest, in
/// `travel_ms` of bus time end to end. An input is on only at its end of
/// travel. Indices are into [`ResolvedBus::signals`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimActuator {
    pub output: usize,
    pub actuated_input: usize,
    pub rest_input: usize,
    pub travel_ms: u32,
}

/// Simulator model of a rotation drive (Goal 21, D210). It turns at
/// `full_speed_rpm` at the top of its output's scale and in proportion below
/// it, but not at all below `runs_above`, which is in the output's unit. Its
/// speed follows at an even rate. The input is on for `pulse_deg` of each
/// turn. Indices are into [`ResolvedBus::signals`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimDrive {
    pub speed: usize,
    pub turn_input: usize,
    pub runs_above: f32,
    pub full_speed_rpm: f32,
    /// From a standstill to full speed.
    pub start_ms: u32,
    /// And back.
    pub stop_ms: u32,
    pub pulse_deg: f32,
}

/// Simulator model of a Geneva indexer (Goal 21, D209). Its input turns once
/// in `turn_ms` while `run` is on, backward while `reverse` is on as well;
/// each turn is one pocket. The index is on for `index_deg` of a turn about
/// the place of rest, and the pocket sensors give the pocket's code for half
/// a turn about it and nothing in between. Indices are into
/// [`ResolvedBus::signals`].
#[derive(Clone, Debug, PartialEq)]
pub struct SimGeneva {
    pub run: usize,
    pub reverse: Option<usize>,
    pub index_input: usize,
    /// The lowest bit first.
    pub position_inputs: Vec<usize>,
    pub codes: PocketCodes,
    pub forward: GenevaCount,
    pub turn_ms: u32,
    pub index_deg: f32,
    /// The pocket it is in at the start.
    pub start: u8,
}

/// Simulator model of a turbo pump on a digital output. While the output
/// is on it spins up over `accel_ms`, while off it spins down over
/// `rundown_ms`. At speed is on at full speed; accelerating is on while
/// the output is on and it is below full speed. Indices are into
/// [`ResolvedBus::signals`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimPump {
    pub output: usize,
    pub at_speed_input: usize,
    pub accelerating_input: Option<usize>,
    pub accel_ms: u32,
    pub rundown_ms: u32,
}

/// Simulator model of an RF generator. While `rf_on` is on, forward power
/// follows the setpoint with a first-order lag of `lag_ms`; while off it
/// falls the same way. Reflected power is `reflected_pct` % of forward, and
/// RF status is on while `rf_on` is. Analog values cross through the
/// terminals' electrical scales, as a link's do. Indices are into
/// [`ResolvedBus::signals`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimRf {
    pub rf_on: usize,
    pub setpoint: usize,
    pub forward: usize,
    pub reflected: Option<usize>,
    pub rf_status: Option<usize>,
    pub reflected_pct: f32,
    pub lag_ms: u32,
}

/// Simulator model of an RF match that tunes by itself, on an RF generator
/// (Goal 19). Held, its two capacitors go to their set positions, or stay
/// with none wired; let go, they go to the matched point while there is RF,
/// and to `rf_off` or nowhere without. Each percent a capacitor is away from
/// the matched point adds reflected power, squared. Positions are in % of
/// travel through the signals' own scales. Indices are into
/// [`ResolvedBus::signals`], and arrays are load, then tune.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimMatch {
    /// Index into [`ResolvedBus::sim_rf`].
    pub generator: usize,
    pub hold: usize,
    pub setpoints: Option<[usize; 2]>,
    pub positions: [usize; 2],
    pub tuning: Option<usize>,
    /// Its magnitude and phase errors, in volts.
    pub errors: [Option<usize>; 2],
    /// From end to end.
    pub travel_ms: u32,
    pub matched: [f32; 2],
    /// Where it goes with RF off.
    pub rf_off: Option<[f32; 2]>,
    /// % of forward power reflected, per percent away, squared.
    pub reflected_per_pct2: f32,
}

/// Simulator model of a plasma, lit or dark (Goal 20), fed by an RF
/// generator in a chamber. It lights once its pressure, its power, and the
/// place of the generator's match have been right for the delay, and goes
/// out below the lower limits. Dark, nearly all power is reflected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimPlasma {
    /// Index into [`ResolvedBus::sim_rf`].
    pub generator: usize,
    /// Index into [`ResolvedBus::sim_chambers`].
    pub chamber: usize,
    /// In Torr: it lights at or above the first, and goes out below the
    /// second and above the third.
    pub strike_pressure: f32,
    pub sustain_pressure: f32,
    pub highest_pressure: f32,
    /// Forward power it lights at, in % of the generator's full power.
    pub strike_power_pct: f32,
    /// Delivered power, forward less reflected, it goes out below.
    pub sustain_power_pct: f32,
    pub strike_delay_ms: u32,
    pub dark_reflected_pct: f32,
    /// `None`: it lights wherever the match is.
    pub strike: Option<SimStrike>,
}

/// Where a match must be for a plasma to light, load then tune, in % of
/// travel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimStrike {
    pub at: [f32; 2],
    /// How far each capacitor may be from there.
    pub within: f32,
    /// Where a match in auto goes while the plasma is dark; `None` leaves it
    /// where it is.
    pub dark: Option<[f32; 2]>,
}

/// A log gauge the simulator drives: `offset_v` volts at a pressure of 1
/// and `volts_per_decade` more for each decade above, as a log gauge
/// device reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimLogGauge {
    /// Index into [`ResolvedBus::signals`]: an analog input.
    pub input: usize,
    pub volts_per_decade: f32,
    pub offset_v: f32,
}

/// A line with a valve, known by its output: a conductance in l/s while
/// the output is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimLine {
    /// Index into [`ResolvedBus::signals`]: a digital output.
    pub valve: usize,
    pub conductance: f32,
}

/// The chamber's foreline: its own volume and, if it has one, its gauge,
/// pumped by the roughing pump, which always runs in the simulator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimForeline {
    pub gauge: Option<SimLogGauge>,
    pub volume_l: f32,
    /// The roughing pump's speed in l/s and its base pressure.
    pub pump_speed: f32,
    pub pump_base: f32,
}

/// The turbo pump: it pumps from the chamber into the foreline at `speed`
/// l/s, scaled by how far it has spun up, while the gate and foreline
/// valves' outputs are both on and the foreline is below `max_foreline`.
/// It moves at most `max_throughput` Torr·l/s, so it cannot empty a
/// chamber at atmosphere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimTurbo {
    /// Index into [`ResolvedBus::sim_pumps`]: the spin.
    pub pump: usize,
    /// Indices into [`ResolvedBus::signals`]: digital outputs.
    pub gate: usize,
    pub fore: usize,
    pub speed: f32,
    pub max_foreline: f32,
    pub max_throughput: f32,
}

/// A cryo pump on a chamber, in place of a turbo (Goal 21). Cold, it pumps
/// at `speed` l/s while its valve is off its seat, whatever the pressure. It
/// cools at an even rate while its compressor runs and warms at another
/// while it does not. It does not fill up, and gives back no gas.
#[derive(Clone, Debug, PartialEq)]
pub struct SimCryo {
    /// Indices into [`ResolvedBus::signals`]: a digital output, an analog
    /// input, a digital input, and the high-vacuum valve's output.
    pub compressor: usize,
    pub temperature: usize,
    pub running_input: Option<usize>,
    pub valve: usize,
    /// Its sensor's, for an input in volts; without one it is in K.
    pub curve: Option<Curve>,
    pub speed: f32,
    /// Where it settles with the compressor on, and off, in K.
    pub cold_k: f32,
    pub warm_k: f32,
    /// From `warm_k` to `cold_k`, and back.
    pub cooldown_s: f32,
    pub warmup_s: f32,
    /// It pumps at or below this.
    pub pumps_below_k: f32,
    /// The room inside it. Without one it pumps the chamber as if its valve
    /// were its mouth.
    pub inside: Option<SimCryoInside>,
}

/// The inside of a cryo pump, behind the high-vacuum valve (Goal 21, D213): a
/// volume that the cold pump pumps out itself, valve open or shut. Regen joins
/// it to the chamber's foreline and the purge lets gas in at `atmosphere`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimCryoInside {
    pub gauge: SimLogGauge,
    pub volume_l: f32,
    /// Torr·l/s into it at all times.
    pub leak: f32,
    /// Through the open high-vacuum valve, in l/s.
    pub valve_conductance: f32,
    pub purge: SimLine,
    pub regen: SimLine,
}

/// A linear gauge the simulator drives (Goal 13): 0 V at 0 and 10 V at
/// `full_scale` Torr, as a capacitance manometer puts it out, up to
/// 10.5 V over its range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimLinearGauge {
    /// Index into [`ResolvedBus::signals`]: an analog input.
    pub input: usize,
    pub full_scale: f32,
}

/// A gas line into the chamber: the flow an MFC reads back, in sccm,
/// while the gas valve's output is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimGas {
    /// Indices into [`ResolvedBus::signals`]: an analog input scaled in
    /// sccm, and a digital output.
    pub flow: usize,
    pub valve: usize,
    /// Simulator faults (Goal 13, D150): the share of the readback that
    /// enters, in % (100: what it reads), so an MFC can read more than it
    /// delivers; and sccm that enter whatever the MFC and the valve do, as
    /// a line letting by (0: none).
    pub delivers_pct: f32,
    pub passing_sccm: f32,
}

/// A throttle valve between the chamber and its turbo (Goal 11, D124), on
/// the MKS 153E's analog interface: it reads the chamber's pressure on a
/// transducer of `full_scale` Torr and moves to hold its set point, or
/// open or shut while a manual line is on. Its position scales the
/// turbo's speed. Values cross the terminals as volts, 0 to 10 V for 0 to
/// full scale and for 0 to 100 % open, as the valve puts them out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimThrottle {
    /// Indices into [`ResolvedBus::signals`]: an analog output, two
    /// digital outputs, two analog inputs, and two digital inputs.
    pub setpoint: usize,
    pub open: usize,
    pub close: usize,
    pub pressure: usize,
    pub position: usize,
    pub open_input: usize,
    pub closed_input: usize,
    /// The transducer's full scale, in Torr.
    pub full_scale: f32,
    /// From shut to open, end to end.
    pub travel_ms: u32,
    /// The share of the turbo's speed left with the valve shut, in %.
    pub closed_pct: f32,
}

/// Simulator model of a vacuum chamber (Goal 7 step 7.13, D89): the
/// chamber and its foreline, two volumes whose pressures follow the
/// pumps, the valves, the vent, a leak, and the gas lines. Pressures are
/// in Torr and volumes in litres; a valve is known by its output, not by
/// how far it has travelled.
#[derive(Clone, Debug, PartialEq)]
pub struct SimChamber {
    pub gauge: SimLogGauge,
    /// A second gauge on the chamber, linear (Goal 13).
    pub linear_gauge: Option<SimLinearGauge>,
    pub volume_l: f32,
    /// The gas's temperature, in °C: a line's sccm, taken at 0 °C, enters
    /// at it (Goal 13). 20 when left out.
    pub temperature_c: f32,
    pub atmosphere: f32,
    /// Both pressures at startup.
    pub start: f32,
    /// Torr·l/s into the chamber at all times.
    pub leak: f32,
    /// From atmosphere into the chamber.
    pub vent: SimLine,
    /// Between the chamber and the foreline.
    pub rough: SimLine,
    pub foreline: SimForeline,
    /// None for a chamber pumped only by its roughing pump, such as a
    /// load lock.
    pub turbo: Option<SimTurbo>,
    /// Only with a turbo: it throttles it.
    pub throttle: Option<SimThrottle>,
    /// In place of a turbo.
    pub cryo: Option<SimCryo>,
    pub gas: Vec<SimGas>,
}

/// Simulator only: an input with no model behind it reads this raw value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimInput {
    /// Index into [`ResolvedBus::signals`].
    pub signal: usize,
    pub raw: i32,
}

/// The instrument types whose temperature control the simulator plays. Any
/// other is simulated as registers that keep what is written to them.
pub const SIM_CONTROLLERS: [&str; 2] = ["E5CC", "CNPT"];

/// Simulator only: what a simulated temperature controller heats (Goal 17).
/// With none, its temperature stays at 22 °C.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimHeater {
    pub instrument: InstrumentRef,
    /// The output that gives the heater its power: a contactor's.
    pub enable: usize,
    pub ambient_c: f32,
    /// Where it settles at full power.
    pub max_c: f32,
    pub time_constant_s: f32,
}

/// Simulator only: a fault to set, by name (Goal 18, D188). What the names
/// are is the simulator's to say, when it is the backend.
#[derive(Clone, Debug, PartialEq)]
pub struct SimFault {
    pub target: String,
    pub fault: String,
    pub value: Option<f64>,
    /// Seconds of bus time from the first cycle.
    pub after_s: f64,
}

impl SimFault {
    /// `<target>:<fault>[=<value>][@<seconds>]`, as `--sim-fault` takes it.
    pub fn parse(text: &str) -> Result<Self, String> {
        let form = || format!("`{text}` is not <target>:<fault>[=<value>][@<seconds>]");
        let number = |what: &str, text: &str| {
            text.parse::<f64>()
                .map_err(|_| format!("{what} `{text}` is not a number"))
        };
        let (rest, after_s) = match text.split_once('@') {
            Some((rest, after)) => (rest, number("the time", after)?),
            None => (text, 0.0),
        };
        let (rest, value) = match rest.split_once('=') {
            Some((rest, value)) => (rest, Some(number("the value", value)?)),
            None => (rest, None),
        };
        let (target, fault) = rest.split_once(':').ok_or_else(form)?;
        if target.is_empty() || fault.is_empty() {
            return Err(form());
        }
        let fault = Self {
            target: target.to_owned(),
            fault: fault.to_owned(),
            value,
            after_s,
        };
        fault.check_time().map(|()| fault)
    }

    fn check_time(&self) -> Result<(), String> {
        if self.after_s.is_finite() && self.after_s >= 0.0 {
            Ok(())
        } else {
            Err(format!("the time {} s must be 0 or more", self.after_s))
        }
    }
}

/// A bus file checked against a catalogue.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedBus {
    pub cycle_ms: u32,
    /// In position order; `slaves[n].position == n`.
    pub slaves: Vec<ResolvedSlave>,
    /// Every signal on the bus, slave by slave; then the registers,
    /// instrument by instrument.
    pub signals: Vec<ResolvedSignal>,
    /// The slaves that carry a serial line, in bus order.
    pub ports: Vec<ResolvedPort>,
    /// The catalogue's sensor curves, for a device to name.
    pub curves: Vec<Curve>,
    /// What is allowed and looks like a mistake.
    pub warnings: Vec<String>,
    pub sim_links: Vec<SimLink>,
    pub sim_actuators: Vec<SimActuator>,
    pub sim_pumps: Vec<SimPump>,
    pub sim_genevas: Vec<SimGeneva>,
    pub sim_drives: Vec<SimDrive>,
    pub sim_rf: Vec<SimRf>,
    pub sim_matches: Vec<SimMatch>,
    pub sim_plasmas: Vec<SimPlasma>,
    pub sim_chambers: Vec<SimChamber>,
    pub sim_inputs: Vec<SimInput>,
    pub sim_heaters: Vec<SimHeater>,
    /// In file order.
    pub sim_faults: Vec<SimFault>,
}

impl ResolvedBus {
    /// Some simulator model or link already drives input `signal`.
    fn driven(&self, signal: usize) -> bool {
        self.sim_links.iter().any(|l| l.to == signal)
            || self
                .sim_actuators
                .iter()
                .any(|a| a.actuated_input == signal || a.rest_input == signal)
            || self
                .sim_pumps
                .iter()
                .any(|p| p.at_speed_input == signal || p.accelerating_input == Some(signal))
            || self
                .sim_genevas
                .iter()
                .any(|g| g.index_input == signal || g.position_inputs.contains(&signal))
            || self.sim_drives.iter().any(|d| d.turn_input == signal)
            || self.sim_rf.iter().any(|g| {
                g.forward == signal || g.reflected == Some(signal) || g.rf_status == Some(signal)
            })
            || self.sim_matches.iter().any(|m| {
                m.positions.contains(&signal)
                    || m.tuning == Some(signal)
                    || m.errors.contains(&Some(signal))
            })
            || self.sim_chambers.iter().any(|c| {
                c.gauge.input == signal
                    || c.foreline.gauge.is_some_and(|g| g.input == signal)
                    || c.linear_gauge.is_some_and(|g| g.input == signal)
                    || c.throttle.is_some_and(|t| {
                        [t.pressure, t.position, t.open_input, t.closed_input].contains(&signal)
                    })
                    || c.cryo.as_ref().is_some_and(|p| {
                        p.temperature == signal
                            || p.running_input == Some(signal)
                            || p.inside.is_some_and(|i| i.gauge.input == signal)
                    })
            })
    }

    /// Every instrument, port by port.
    pub fn instruments(&self) -> impl Iterator<Item = &ResolvedInstrument> {
        self.ports.iter().flat_map(|p| &p.instruments)
    }

    /// The port whose handshake `signal` is, when it is one: such a signal
    /// belongs to the port and to nothing else.
    pub fn port_of(&self, signal: usize) -> Option<&ResolvedPort> {
        self.ports.iter().find(|p| {
            p.control == signal
                || p.status == signal
                || p.output.contains(&signal)
                || p.input.contains(&signal)
        })
    }

    /// The signal is an output register that takes its instrument's own
    /// value at the start (`at_start = "adopt"`).
    pub fn adopts(&self, signal: usize) -> bool {
        self.instruments()
            .flat_map(|i| &i.outputs)
            .any(|o| o.signal == signal && o.readback.is_some())
    }

    /// Index of the signal called `name`.
    pub fn signal(&self, name: &str) -> Option<usize> {
        self.signals.iter().position(|s| s.name == name)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBus {
    #[serde(default = "default_cycle_ms")]
    cycle_ms: u32,
    #[serde(default)]
    slave: Vec<RawSlave>,
    #[serde(default)]
    instrument: Vec<RawBusInstrument>,
    #[serde(default)]
    sim: RawSim,
}

fn default_cycle_ms() -> u32 {
    10
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSlave {
    position: u16,
    #[serde(rename = "type")]
    ty: String,
    name: Option<String>,
    #[serde(default)]
    signal: BTreeMap<String, RawOverride>,
    #[serde(default)]
    param: BTreeMap<String, toml::Value>,
    port: Option<RawPort>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOverride {
    name: Option<String>,
    scale: Option<RawScale>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSim {
    #[serde(default)]
    link: Vec<RawLink>,
    #[serde(default)]
    actuator: Vec<RawActuator>,
    #[serde(default)]
    pump: Vec<RawPump>,
    #[serde(default)]
    geneva: Vec<RawGeneva>,
    #[serde(default)]
    drive: Vec<RawDrive>,
    #[serde(default)]
    rf: Vec<RawRf>,
    #[serde(default, rename = "match")]
    matches: Vec<RawMatch>,
    #[serde(default)]
    plasma: Vec<RawPlasma>,
    #[serde(default)]
    chamber: Vec<RawChamber>,
    #[serde(default)]
    input: Vec<RawSimInput>,
    #[serde(default)]
    heater: Vec<RawHeater>,
    #[serde(default)]
    fault: Vec<RawSimFault>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSimFault {
    target: String,
    fault: String,
    value: Option<f64>,
    #[serde(default)]
    after_s: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDrive {
    speed: String,
    turn_input: String,
    runs_above: f32,
    full_speed_rpm: f32,
    start_ms: u32,
    stop_ms: u32,
    pulse_deg: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGeneva {
    run: String,
    reverse: Option<String>,
    index_input: String,
    position_inputs: Vec<String>,
    codes: Vec<u8>,
    #[serde(default)]
    forward_counts: RawCount,
    turn_ms: u32,
    index_deg: f32,
    #[serde(default = "one")]
    start: u8,
}

/// As a device file's `forward_counts`.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawCount {
    #[default]
    Up,
    Down,
}

const fn one() -> u8 {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHeater {
    instrument: String,
    enable: String,
    ambient_c: f32,
    max_c: f32,
    time_constant_s: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChamber {
    gauge: String,
    volts_per_decade: f32,
    offset_v: f32,
    linear_gauge: Option<RawLinearGauge>,
    volume_l: f32,
    temperature_c: Option<f32>,
    atmosphere: f32,
    /// Atmosphere when left out.
    start: Option<f32>,
    leak: f32,
    vent: RawLine,
    rough: RawLine,
    foreline: RawForeline,
    turbo: Option<RawTurbo>,
    throttle: Option<RawThrottle>,
    cryo: Option<RawCryo>,
    #[serde(default)]
    gas: Vec<RawGas>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawThrottle {
    setpoint: String,
    open: String,
    close: String,
    pressure: String,
    position: String,
    open_input: String,
    closed_input: String,
    full_scale: f32,
    travel_ms: u32,
    closed_pct: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLine {
    valve: String,
    conductance: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawForeline {
    gauge: Option<String>,
    #[serde(default)]
    volts_per_decade: f32,
    #[serde(default)]
    offset_v: f32,
    volume_l: f32,
    pump_speed: f32,
    pump_base: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTurbo {
    pump: String,
    gate: String,
    fore: String,
    speed: f32,
    max_foreline: f32,
    max_throughput: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCryo {
    compressor: String,
    temperature: String,
    running_input: Option<String>,
    valve: String,
    curve: Option<String>,
    speed: f32,
    cold_k: f32,
    warm_k: f32,
    cooldown_s: f32,
    warmup_s: f32,
    pumps_below_k: f32,
    inside: Option<RawCryoInside>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCryoInside {
    gauge: String,
    volts_per_decade: f32,
    offset_v: f32,
    volume_l: f32,
    leak: f32,
    valve_conductance: f32,
    purge: RawLine,
    regen: RawLine,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGas {
    flow: String,
    valve: String,
    #[serde(default = "hundred")]
    delivers_pct: f32,
    #[serde(default)]
    passing_sccm: f32,
}

fn hundred() -> f32 {
    100.0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLinearGauge {
    input: String,
    full_scale: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSimInput {
    signal: String,
    raw: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMatch {
    generator: String,
    hold: String,
    load_setpoint: Option<String>,
    tune_setpoint: Option<String>,
    load_position: String,
    tune_position: String,
    tuning: Option<String>,
    mag_error: Option<String>,
    phase_error: Option<String>,
    travel_ms: u32,
    matched: RawPositions,
    rf_off: Option<RawPositions>,
    reflected_per_pct2: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlasma {
    generator: String,
    chamber: String,
    strike_pressure: f32,
    sustain_pressure: f32,
    highest_pressure: f32,
    strike_power_pct: f32,
    sustain_power_pct: f32,
    strike_delay_ms: u32,
    dark_reflected_pct: f32,
    #[serde(rename = "match")]
    strike: Option<RawStrike>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStrike {
    strike: RawPositions,
    within: f32,
    dark: Option<RawPositions>,
}

/// Where a match's two capacitors are, in % of travel.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPositions {
    load: f32,
    tune: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRf {
    rf_on: String,
    setpoint: String,
    forward: String,
    reflected: Option<String>,
    rf_status: Option<String>,
    #[serde(default)]
    reflected_pct: f32,
    #[serde(default)]
    lag_ms: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPump {
    output: String,
    at_speed_input: String,
    accelerating_input: Option<String>,
    accel_ms: u32,
    rundown_ms: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawActuator {
    output: String,
    actuated_input: String,
    rest_input: String,
    travel_ms: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLink {
    from: String,
    to: String,
    #[serde(default)]
    lag_ms: u32,
}

/// Parse a bus file and check it against `catalogue`. `file` is used in
/// messages.
pub fn resolve(file: &str, text: &str, catalogue: &Catalogue) -> Result<ResolvedBus, Error> {
    let err = |problem: String| Error::Bus {
        file: file.to_owned(),
        problem,
    };
    let raw: RawBus = toml::from_str(text).map_err(|e| err(e.to_string()))?;
    build(raw, catalogue).map_err(err)
}

fn build(mut raw: RawBus, catalogue: &Catalogue) -> Result<ResolvedBus, String> {
    if raw.cycle_ms == 0 {
        return Err("`cycle_ms` must be at least 1".into());
    }
    if raw.slave.is_empty() {
        return Err("no [[slave]] entries".into());
    }
    // The file must describe the whole bus: positions 0, 1, 2, … with no
    // gaps, in any order in the file.
    raw.slave.sort_by_key(|s| s.position);
    for (n, s) in raw.slave.iter().enumerate() {
        match usize::from(s.position).cmp(&n) {
            std::cmp::Ordering::Equal => {}
            std::cmp::Ordering::Less => {
                return Err(format!("position {} is listed twice", s.position));
            }
            std::cmp::Ordering::Greater => {
                return Err(format!(
                    "position {n} is missing: every slave on the bus must be listed"
                ));
            }
        }
    }

    let mut bus = ResolvedBus {
        cycle_ms: raw.cycle_ms,
        slaves: Vec::new(),
        signals: Vec::new(),
        ports: Vec::new(),
        curves: catalogue.curves().cloned().collect(),
        warnings: Vec::new(),
        sim_links: Vec::new(),
        sim_actuators: Vec::new(),
        sim_pumps: Vec::new(),
        sim_genevas: Vec::new(),
        sim_drives: Vec::new(),
        sim_rf: Vec::new(),
        sim_matches: Vec::new(),
        sim_plasmas: Vec::new(),
        sim_chambers: Vec::new(),
        sim_inputs: Vec::new(),
        sim_heaters: Vec::new(),
        sim_faults: Vec::new(),
    };

    for (n, s) in raw.slave.into_iter().enumerate() {
        let terminal = catalogue.get(&s.ty).ok_or_else(|| {
            let problem = if catalogue.instrument(&s.ty).is_some() {
                "is an instrument, for an [[instrument]]"
            } else {
                "is not in the catalogue"
            };
            format!(
                "slave at position {}: type `{}` {problem}",
                s.position, s.ty
            )
        })?;
        let name = s
            .name
            .unwrap_or_else(|| format!("{}_{}", s.ty.to_lowercase(), s.position));
        let at = format!("slave `{name}` (position {})", s.position);
        if name.is_empty() || name.contains('.') {
            return Err(format!(
                "{at}: a slave name must be non-empty and contain no `.`"
            ));
        }
        if bus.slaves.iter().any(|other| other.name == name) {
            return Err(format!("{at}: the name is used by another slave"));
        }

        let mut overrides = s.signal;
        let first = bus.signals.len();
        for def in &terminal.signals {
            let over = overrides.remove(&def.name);
            let (rename, scale) = match over {
                None => (None, None),
                Some(o) => (o.name, o.scale),
            };
            let scale = match scale {
                None => def.scale.clone(),
                Some(_) if def.kind() == SignalKind::Digital => {
                    return Err(format!(
                        "{at}, signal `{}`: a one-bit signal cannot have a `scale`",
                        def.name
                    ));
                }
                Some(raw_scale) => Some(
                    raw_scale
                        .build()
                        .map_err(|p| format!("{at}, signal `{}`: scale: {p}", def.name))?,
                ),
            };
            let short = rename.unwrap_or_else(|| def.name.clone());
            if short.is_empty() {
                return Err(format!(
                    "{at}, signal `{}`: the new name is empty",
                    def.name
                ));
            }
            let full = format!("{name}.{short}");
            if bus.signals.iter().any(|other| other.name == full) {
                return Err(format!("signal name `{full}` is used twice"));
            }
            bus.signals.push(ResolvedSignal {
                name: full,
                slave: n,
                instrument: None,
                direction: def.direction,
                raw_type: def.raw_type,
                scale,
                fault: def.fault.iter().map(|f| first + f).collect(),
                max_toggle_hz: def.max_toggle_hz,
                safe: def.safe,
            });
        }
        if let Some(unknown) = overrides.keys().next() {
            return Err(format!(
                "{at}: `{unknown}` is not a signal of {}",
                terminal.name
            ));
        }

        let mut sdos = Vec::new();
        for (param, value) in s.param {
            let def = terminal
                .params
                .iter()
                .find(|p| p.name == param)
                .ok_or_else(|| {
                    format!("{at}: `{param}` is not a parameter of {}", terminal.name)
                })?;
            let value = match &value {
                toml::Value::String(key) => *def.values.get(key).ok_or_else(|| {
                    let known: Vec<_> = def.values.keys().map(String::as_str).collect();
                    format!(
                        "{at}, param `{param}`: `{key}` is not one of {}",
                        known.join(", ")
                    )
                })?,
                toml::Value::Integer(i) => u32::try_from(*i)
                    .ok()
                    .filter(|v| *v <= def.ty.max())
                    .ok_or_else(|| format!("{at}, param `{param}`: {i} does not fit the type"))?,
                _ => {
                    return Err(format!(
                        "{at}, param `{param}`: the value must be a name or a whole number"
                    ));
                }
            };
            sdos.push(Sdo {
                index: def.index,
                subindex: def.subindex,
                ty: def.ty,
                value,
            });
        }

        if let Some(port) = s.port {
            let port = resolve_port(&at, port, terminal, n, first)?;
            bus.ports.push(port);
        }
        bus.slaves.push(ResolvedSlave {
            position: s.position,
            name,
            terminal: terminal.clone(),
            sdos,
            signals: first..bus.signals.len(),
        });
    }

    for instrument in raw.instrument {
        resolve_instrument(&mut bus, instrument, catalogue)?;
    }
    for port in &bus.ports {
        let name = &bus.slaves[port.slave].name;
        // Each part was checked above; this is what makes sure of it.
        port.master().map_err(|e| format!("port `{name}`: {e}"))?;
        if port.instruments.is_empty() {
            let warning = format!("port `{name}` has no [[instrument]]");
            bus.warnings.push(warning);
        }
    }

    for link in raw.sim.link {
        let at = format!("sim link `{}` -> `{}`", link.from, link.to);
        let find = |name: &str| {
            bus.signal(name)
                .ok_or_else(|| format!("{at}: there is no signal `{name}`"))
        };
        let (from, to) = (find(&link.from)?, find(&link.to)?);
        let (f, t) = (&bus.signals[from], &bus.signals[to]);
        if f.direction != Direction::Output {
            return Err(format!("{at}: `from` must be an output"));
        }
        if t.direction != Direction::Input {
            return Err(format!("{at}: `to` must be an input"));
        }
        if f.kind() != t.kind() {
            return Err(format!("{at}: one end is digital and the other analog"));
        }
        if bus.sim_links.iter().any(|l| l.to == to) {
            return Err(format!("{at}: `{}` already has a source", link.to));
        }
        if link.lag_ms > 0 && f.kind() != SignalKind::Analog {
            return Err(format!("{at}: `lag_ms` applies only to an analog link"));
        }
        bus.sim_links.push(SimLink {
            from,
            to,
            lag_ms: link.lag_ms,
        });
    }

    for a in raw.sim.actuator {
        let at = format!("sim actuator on `{}`", a.output);
        let find = |key: &str, name: &str, dir: Direction| {
            let idx = bus
                .signal(name)
                .ok_or_else(|| format!("{at}: `{key}`: there is no signal `{name}`"))?;
            let sig = &bus.signals[idx];
            if sig.kind() != SignalKind::Digital || sig.direction != dir {
                let want = if dir == Direction::Output {
                    "output"
                } else {
                    "input"
                };
                return Err(format!("{at}: `{key}`: `{name}` must be a digital {want}"));
            }
            Ok(idx)
        };
        let output = find("output", &a.output, Direction::Output)?;
        let actuated_input = find("actuated_input", &a.actuated_input, Direction::Input)?;
        let rest_input = find("rest_input", &a.rest_input, Direction::Input)?;
        if a.travel_ms == 0 {
            return Err(format!("{at}: `travel_ms` must be at least 1"));
        }
        if actuated_input == rest_input {
            return Err(format!("{at}: the two inputs must differ"));
        }
        for input in [actuated_input, rest_input] {
            let taken = bus.sim_links.iter().any(|l| l.to == input)
                || bus
                    .sim_actuators
                    .iter()
                    .any(|o| o.actuated_input == input || o.rest_input == input);
            if taken {
                return Err(format!(
                    "{at}: `{}` already has a source",
                    bus.signals[input].name
                ));
            }
        }
        bus.sim_actuators.push(SimActuator {
            output,
            actuated_input,
            rest_input,
            travel_ms: a.travel_ms,
        });
    }

    for p in raw.sim.pump {
        let at = format!("sim pump on `{}`", p.output);
        let find = |key: &str, name: &str, dir: Direction| {
            let idx = bus
                .signal(name)
                .ok_or_else(|| format!("{at}: `{key}`: there is no signal `{name}`"))?;
            let sig = &bus.signals[idx];
            if sig.kind() != SignalKind::Digital || sig.direction != dir {
                let want = if dir == Direction::Output {
                    "output"
                } else {
                    "input"
                };
                return Err(format!("{at}: `{key}`: `{name}` must be a digital {want}"));
            }
            Ok(idx)
        };
        let output = find("output", &p.output, Direction::Output)?;
        let at_speed_input = find("at_speed_input", &p.at_speed_input, Direction::Input)?;
        let accelerating_input = match &p.accelerating_input {
            Some(name) => Some(find("accelerating_input", name, Direction::Input)?),
            None => None,
        };
        if p.accel_ms == 0 || p.rundown_ms == 0 {
            return Err(format!(
                "{at}: `accel_ms` and `rundown_ms` must be at least 1"
            ));
        }
        if accelerating_input == Some(at_speed_input) {
            return Err(format!("{at}: the two inputs must differ"));
        }
        for input in std::iter::once(at_speed_input).chain(accelerating_input) {
            if bus.driven(input) {
                return Err(format!(
                    "{at}: `{}` already has a source",
                    bus.signals[input].name
                ));
            }
        }
        bus.sim_pumps.push(SimPump {
            output,
            at_speed_input,
            accelerating_input,
            accel_ms: p.accel_ms,
            rundown_ms: p.rundown_ms,
        });
    }

    for g in raw.sim.geneva {
        let sim = geneva(&bus, &g)?;
        bus.sim_genevas.push(sim);
    }

    for d in raw.sim.drive {
        let sim = drive(&bus, &d)?;
        bus.sim_drives.push(sim);
    }

    for g in raw.sim.rf {
        let at = format!("sim rf on `{}`", g.rf_on);
        let find = |key: &str, name: &str, dir: Direction, kind: SignalKind| {
            let idx = bus
                .signal(name)
                .ok_or_else(|| format!("{at}: `{key}`: there is no signal `{name}`"))?;
            let sig = &bus.signals[idx];
            if sig.kind() != kind || sig.direction != dir {
                let want = match (kind, dir) {
                    (SignalKind::Digital, Direction::Output) => "a digital output",
                    (SignalKind::Digital, Direction::Input) => "a digital input",
                    (SignalKind::Analog, Direction::Output) => "an analog output",
                    (SignalKind::Analog, Direction::Input) => "an analog input",
                };
                return Err(format!("{at}: `{key}`: `{name}` must be {want}"));
            }
            Ok(idx)
        };
        let rf_on = find("rf_on", &g.rf_on, Direction::Output, SignalKind::Digital)?;
        let setpoint = find(
            "setpoint",
            &g.setpoint,
            Direction::Output,
            SignalKind::Analog,
        )?;
        let forward = find("forward", &g.forward, Direction::Input, SignalKind::Analog)?;
        let reflected = match &g.reflected {
            Some(n) => Some(find("reflected", n, Direction::Input, SignalKind::Analog)?),
            None => None,
        };
        let rf_status = match &g.rf_status {
            Some(n) => Some(find("rf_status", n, Direction::Input, SignalKind::Digital)?),
            None => None,
        };
        if !(g.reflected_pct.is_finite() && (0.0..=100.0).contains(&g.reflected_pct)) {
            return Err(format!("{at}: `reflected_pct` must be 0 to 100"));
        }
        for input in [Some(forward), reflected, rf_status].into_iter().flatten() {
            if bus.driven(input) {
                return Err(format!(
                    "{at}: `{}` already has a source",
                    bus.signals[input].name
                ));
            }
        }
        bus.sim_rf.push(SimRf {
            rf_on,
            setpoint,
            forward,
            reflected,
            rf_status,
            reflected_pct: g.reflected_pct,
            lag_ms: g.lag_ms,
        });
    }

    for m in raw.sim.matches {
        let found = resolve_match(&bus, &m)?;
        bus.sim_matches.push(found);
    }

    for c in raw.sim.chamber {
        let chamber = resolve_chamber(&bus, c)?;
        bus.sim_chambers.push(chamber);
    }

    for p in raw.sim.plasma {
        let plasma = resolve_plasma(&bus, &p)?;
        bus.sim_plasmas.push(plasma);
    }

    for i in raw.sim.input {
        let at = format!("sim input `{}`", i.signal);
        let signal = bus
            .signal(&i.signal)
            .ok_or_else(|| format!("{at}: there is no such signal"))?;
        let info = &bus.signals[signal];
        if info.direction != Direction::Input {
            return Err(format!("{at}: must be an input"));
        }
        let (lo, hi) = info.raw_type.range();
        if !(lo..=hi).contains(&i.raw) {
            return Err(format!("{at}: raw {} is outside {lo} to {hi}", i.raw));
        }
        if bus.driven(signal) || bus.sim_inputs.iter().any(|o| o.signal == signal) {
            return Err(format!("{at}: the signal already has a source"));
        }
        bus.sim_inputs.push(SimInput { signal, raw: i.raw });
    }

    for h in raw.sim.heater {
        let heater = resolve_heater(&bus, h)?;
        bus.sim_heaters.push(heater);
    }

    for f in raw.sim.fault {
        let fault = SimFault {
            target: f.target,
            fault: f.fault,
            value: f.value,
            after_s: f.after_s,
        };
        let at = format!("sim fault `{}` on `{}`", fault.fault, fault.target);
        fault.check_time().map_err(|why| format!("{at}: {why}"))?;
        bus.sim_faults.push(fault);
    }

    // What the port and its instruments fill in, no model may.
    let taken = (0..bus.signals.len()).find(|n| {
        let port = bus.signals[*n].instrument.is_some() || bus.port_of(*n).is_some();
        port && (bus.driven(*n) || bus.sim_inputs.iter().any(|i| i.signal == *n))
    });
    if let Some(n) = taken {
        let port = &bus.slaves[bus.signals[n].slave].name;
        return Err(format!(
            "[sim]: `{}` comes from port `{port}` and cannot have another source",
            bus.signals[n].name
        ));
    }

    Ok(bus)
}

/// One `[[sim.match]]`, checked against the bus as resolved so far.
fn resolve_match(bus: &ResolvedBus, m: &RawMatch) -> Result<SimMatch, String> {
    let at = format!("sim match on `{}`", m.hold);
    let find = |key: &str, name: &str, dir: Direction, kind: SignalKind| {
        let idx = bus
            .signal(name)
            .ok_or_else(|| format!("{at}: `{key}`: there is no signal `{name}`"))?;
        let sig = &bus.signals[idx];
        if sig.kind() != kind || sig.direction != dir {
            let want = match (kind, dir) {
                (SignalKind::Digital, Direction::Output) => "a digital output",
                (SignalKind::Digital, Direction::Input) => "a digital input",
                (SignalKind::Analog, Direction::Output) => "an analog output",
                (SignalKind::Analog, Direction::Input) => "an analog input",
            };
            return Err(format!("{at}: `{key}`: `{name}` must be {want}"));
        }
        Ok(idx)
    };
    // The model takes the same scale as the device, so that a match of 5 V
    // and one of 10 V are both written in %.
    let position = |key: &str, name: &str, dir: Direction| {
        let idx = find(key, name, dir, SignalKind::Analog)?;
        match &bus.signals[idx].scale {
            Some(scale) if scale.unit == "%" => Ok(idx),
            _ => Err(format!("{at}: `{key}`: `{name}` must be scaled in %")),
        }
    };
    let input = |key: &str, name: &Option<String>, kind: SignalKind| match name {
        Some(name) => find(key, name, Direction::Input, kind).map(Some),
        None => Ok(None),
    };
    let generator = bus
        .sim_rf
        .iter()
        .position(|g| bus.signals[g.rf_on].name == m.generator)
        .ok_or_else(|| {
            format!(
                "{at}: `generator`: no [[sim.rf]] has `{}` as its `rf_on`",
                m.generator
            )
        })?;
    if bus.sim_matches.iter().any(|o| o.generator == generator) {
        return Err(format!("{at}: `{}` has a match already", m.generator));
    }
    let hold = find("hold", &m.hold, Direction::Output, SignalKind::Digital)?;
    let setpoints = match (&m.load_setpoint, &m.tune_setpoint) {
        (Some(load), Some(tune)) => Some([
            position("load_setpoint", load, Direction::Output)?,
            position("tune_setpoint", tune, Direction::Output)?,
        ]),
        (None, None) => None,
        _ => {
            return Err(format!(
                "{at}: `load_setpoint` and `tune_setpoint` go together"
            ));
        }
    };
    let positions = [
        position("load_position", &m.load_position, Direction::Input)?,
        position("tune_position", &m.tune_position, Direction::Input)?,
    ];
    let tuning = input("tuning", &m.tuning, SignalKind::Digital)?;
    let errors = [
        input("mag_error", &m.mag_error, SignalKind::Analog)?,
        input("phase_error", &m.phase_error, SignalKind::Analog)?,
    ];
    let mut written: Vec<usize> = Vec::new();
    for signal in positions
        .into_iter()
        .chain(tuning)
        .chain(errors.into_iter().flatten())
    {
        if bus.driven(signal) || written.contains(&signal) {
            let name = &bus.signals[signal].name;
            return Err(format!("{at}: `{name}` already has a source"));
        }
        written.push(signal);
    }
    if m.travel_ms == 0 {
        return Err(format!("{at}: `travel_ms` must be at least 1"));
    }
    let in_travel = |key: &str, p: RawPositions| {
        let both = [p.load, p.tune];
        if both.iter().all(|v| (0.0..=100.0).contains(v)) {
            Ok(both)
        } else {
            Err(format!("{at}: `{key}` must be 0 to 100, in % of travel"))
        }
    };
    if !(m.reflected_per_pct2.is_finite() && m.reflected_per_pct2 >= 0.0) {
        return Err(format!("{at}: `reflected_per_pct2` must be 0 or more"));
    }
    Ok(SimMatch {
        generator,
        hold,
        setpoints,
        positions,
        tuning,
        errors,
        travel_ms: m.travel_ms,
        matched: in_travel("matched", m.matched)?,
        rf_off: m.rf_off.map(|p| in_travel("rf_off", p)).transpose()?,
        reflected_per_pct2: m.reflected_per_pct2,
    })
}

/// One `[[sim.plasma]]`, checked against the bus as resolved so far.
fn resolve_plasma(bus: &ResolvedBus, p: &RawPlasma) -> Result<SimPlasma, String> {
    let at = format!("sim plasma on `{}`", p.generator);
    let name = |signal: usize| &bus.signals[signal].name;
    let mut generators = bus.sim_rf.iter();
    let generator = generators
        .position(|g| *name(g.rf_on) == p.generator)
        .ok_or_else(|| format!("{at}: no [[sim.rf]] has it as its `rf_on`"))?;
    let mut chambers = bus.sim_chambers.iter();
    let chamber = chambers
        .position(|c| *name(c.gauge.input) == p.chamber)
        .ok_or_else(|| {
            format!(
                "{at}: `chamber`: no [[sim.chamber]] has `{}` as its `gauge`",
                p.chamber
            )
        })?;
    for other in &bus.sim_plasmas {
        if other.generator == generator {
            return Err(format!("{at}: it has a plasma already"));
        }
        if other.chamber == chamber {
            return Err(format!("{at}: `{}` has a plasma already", p.chamber));
        }
    }
    if !(p.sustain_pressure > 0.0 && p.sustain_pressure <= p.strike_pressure) {
        return Err(format!(
            "{at}: `sustain_pressure` must be above 0 and not above `strike_pressure`"
        ));
    }
    if !(p.highest_pressure.is_finite() && p.highest_pressure > p.strike_pressure) {
        return Err(format!(
            "{at}: `highest_pressure` must be above `strike_pressure`"
        ));
    }
    for (key, pct) in [
        ("strike_power_pct", p.strike_power_pct),
        ("sustain_power_pct", p.sustain_power_pct),
        ("dark_reflected_pct", p.dark_reflected_pct),
    ] {
        if !(0.0..=100.0).contains(&pct) {
            return Err(format!("{at}: `{key}` must be 0 to 100"));
        }
    }
    // At 0 it would stay lit with RF off.
    if !(p.sustain_power_pct > 0.0 && p.sustain_power_pct <= p.strike_power_pct) {
        return Err(format!(
            "{at}: `sustain_power_pct` must be above 0 and not above `strike_power_pct`"
        ));
    }
    let strike = p.strike.as_ref().map(|s| {
        if !bus.sim_matches.iter().any(|m| m.generator == generator) {
            return Err(format!("{at}: `match`: the generator has no [[sim.match]]"));
        }
        if !(s.within > 0.0 && s.within <= 100.0) {
            return Err(format!(
                "{at}: `within` must be above 0 and at most 100, in % of travel"
            ));
        }
        let in_travel = |key: &str, p: RawPositions| {
            let both = [p.load, p.tune];
            if both.iter().all(|v| (0.0..=100.0).contains(v)) {
                Ok(both)
            } else {
                Err(format!("{at}: `{key}` must be 0 to 100, in % of travel"))
            }
        };
        Ok(SimStrike {
            at: in_travel("strike", s.strike)?,
            within: s.within,
            dark: s.dark.map(|p| in_travel("dark", p)).transpose()?,
        })
    });
    Ok(SimPlasma {
        generator,
        chamber,
        strike_pressure: p.strike_pressure,
        sustain_pressure: p.sustain_pressure,
        highest_pressure: p.highest_pressure,
        strike_power_pct: p.strike_power_pct,
        sustain_power_pct: p.sustain_power_pct,
        strike_delay_ms: p.strike_delay_ms,
        dark_reflected_pct: p.dark_reflected_pct,
        strike: strike.transpose()?,
    })
}

/// One `[[sim.heater]]`, checked against the bus as resolved so far.
fn resolve_heater(bus: &ResolvedBus, h: RawHeater) -> Result<SimHeater, String> {
    let at = format!("sim heater on `{}`", h.instrument);
    let (instrument, found) = bus
        .ports
        .iter()
        .enumerate()
        .flat_map(|(port, p)| {
            let place = move |instrument| InstrumentRef { port, instrument };
            let all = p.instruments.iter().enumerate();
            all.map(move |(n, i)| (place(n), i))
        })
        .find(|(_, i)| i.name == h.instrument)
        .ok_or_else(|| format!("{at}: there is no such instrument"))?;
    if !SIM_CONTROLLERS.contains(&found.ty.name.as_str()) {
        return Err(format!(
            "{at}: the simulator has no temperature control for {}, only for {}",
            found.ty.name,
            SIM_CONTROLLERS.join(" and ")
        ));
    }
    if bus.sim_heaters.iter().any(|o| o.instrument == instrument) {
        return Err(format!("{at}: the instrument has a heater already"));
    }
    let enable = bus
        .signal(&h.enable)
        .ok_or_else(|| format!("{at}: `enable`: there is no signal `{}`", h.enable))?;
    let signal = &bus.signals[enable];
    if signal.direction != Direction::Output || signal.kind() != SignalKind::Digital {
        return Err(format!(
            "{at}: `enable`: `{}` must be a digital output",
            h.enable
        ));
    }
    if !h.ambient_c.is_finite() || !h.max_c.is_finite() || h.max_c <= h.ambient_c {
        return Err(format!("{at}: `max_c` must be more than `ambient_c`"));
    }
    if !h.time_constant_s.is_finite() || h.time_constant_s <= 0.0 {
        return Err(format!("{at}: `time_constant_s` must be more than 0"));
    }
    Ok(SimHeater {
        instrument,
        enable,
        ambient_c: h.ambient_c,
        max_c: h.max_c,
        time_constant_s: h.time_constant_s,
    })
}

/// One `[[sim.chamber]]`, checked against the bus as resolved so far.
fn resolve_chamber(bus: &ResolvedBus, c: RawChamber) -> Result<SimChamber, String> {
    let at = format!("sim chamber on `{}`", c.gauge);
    let find = |key: &str, name: &str, dir: Direction, kind: SignalKind| {
        let idx = bus
            .signal(name)
            .ok_or_else(|| format!("{at}: `{key}`: there is no signal `{name}`"))?;
        let sig = &bus.signals[idx];
        if sig.kind() != kind || sig.direction != dir {
            let want = match (kind, dir) {
                (SignalKind::Digital, Direction::Output) => "a digital output",
                (SignalKind::Digital, Direction::Input) => "a digital input",
                (SignalKind::Analog, Direction::Output) => "an analog output",
                (SignalKind::Analog, Direction::Input) => "an analog input",
            };
            return Err(format!("{at}: `{key}`: `{name}` must be {want}"));
        }
        Ok(idx)
    };
    let output = |key: &str, name: &str| find(key, name, Direction::Output, SignalKind::Digital);
    let positive = |key: &str, value: f32| {
        if value.is_finite() && value > 0.0 {
            Ok(value)
        } else {
            Err(format!("{at}: `{key}` must be more than 0"))
        }
    };
    let gauge = |key: &str, name: &str, volts_per_decade: f32, offset_v: f32| {
        let input = find(key, name, Direction::Input, SignalKind::Analog)?;
        if bus.driven(input) {
            return Err(format!("{at}: `{key}`: `{name}` already has a source"));
        }
        if !offset_v.is_finite() {
            return Err(format!("{at}: `{key}`'s `offset_v` must be a number"));
        }
        Ok(SimLogGauge {
            input,
            volts_per_decade: positive("volts_per_decade", volts_per_decade)?,
            offset_v,
        })
    };
    let line = |key: &str, l: &RawLine| {
        Ok::<_, String>(SimLine {
            valve: output(&format!("{key}.valve"), &l.valve)?,
            conductance: positive(&format!("{key}.conductance"), l.conductance)?,
        })
    };

    let chamber_gauge = gauge("gauge", &c.gauge, c.volts_per_decade, c.offset_v)?;
    let f = &c.foreline;
    let fore_gauge = match &f.gauge {
        Some(name) => Some(gauge(
            "foreline.gauge",
            name,
            f.volts_per_decade,
            f.offset_v,
        )?),
        None => None,
    };
    if fore_gauge.is_some_and(|g| g.input == chamber_gauge.input) {
        return Err(format!("{at}: the two gauges must differ"));
    }
    let linear_gauge = match &c.linear_gauge {
        Some(g) => {
            let input = find(
                "linear_gauge.input",
                &g.input,
                Direction::Input,
                SignalKind::Analog,
            )?;
            if bus.driven(input) {
                return Err(format!(
                    "{at}: `linear_gauge.input`: `{}` already has a source",
                    g.input
                ));
            }
            if input == chamber_gauge.input || fore_gauge.is_some_and(|f| f.input == input) {
                return Err(format!("{at}: the gauges must differ"));
            }
            Some(SimLinearGauge {
                input,
                full_scale: positive("linear_gauge.full_scale", g.full_scale)?,
            })
        }
        None => None,
    };
    let temperature_c = c.temperature_c.unwrap_or(20.0);
    if !(temperature_c.is_finite() && temperature_c > -273.15) {
        return Err(format!("{at}: `temperature_c` must be above absolute zero"));
    }
    let atmosphere = positive("atmosphere", c.atmosphere)?;
    let start = positive("start", c.start.unwrap_or(atmosphere))?;
    if start > atmosphere {
        return Err(format!("{at}: `start` must be at most `atmosphere`"));
    }
    if !(c.leak.is_finite() && c.leak >= 0.0) {
        return Err(format!("{at}: `leak` must be 0 or more"));
    }
    let foreline = SimForeline {
        gauge: fore_gauge,
        volume_l: positive("foreline.volume_l", f.volume_l)?,
        pump_speed: positive("foreline.pump_speed", f.pump_speed)?,
        pump_base: positive("foreline.pump_base", f.pump_base)?,
    };
    if foreline.pump_base >= atmosphere {
        return Err(format!(
            "{at}: `foreline.pump_base` must be below `atmosphere`"
        ));
    }
    let turbo = match &c.turbo {
        None => None,
        Some(t) => {
            let spin = output("turbo.pump", &t.pump)?;
            let pump = bus
                .sim_pumps
                .iter()
                .position(|p| p.output == spin)
                .ok_or_else(|| format!("{at}: `turbo.pump`: `{}` has no [[sim.pump]]", t.pump))?;
            Some(SimTurbo {
                pump,
                gate: output("turbo.gate", &t.gate)?,
                fore: output("turbo.fore", &t.fore)?,
                speed: positive("turbo.speed", t.speed)?,
                max_foreline: positive("turbo.max_foreline", t.max_foreline)?,
                max_throughput: positive("turbo.max_throughput", t.max_throughput)?,
            })
        }
    };
    let vent = line("vent", &c.vent)?;
    let rough = line("rough", &c.rough)?;
    let throttle = match (&c.throttle, &turbo) {
        (None, _) => None,
        (Some(_), None) => {
            return Err(format!(
                "{at}: `throttle` needs a `turbo` for it to throttle"
            ));
        }
        (Some(t), Some(_)) => {
            let input = |key: &str, name: &str, kind: SignalKind| {
                let idx = find(key, name, Direction::Input, kind)?;
                if bus.driven(idx) {
                    return Err(format!("{at}: `{key}`: `{name}` already has a source"));
                }
                Ok(idx)
            };
            let throttle = SimThrottle {
                setpoint: find(
                    "throttle.setpoint",
                    &t.setpoint,
                    Direction::Output,
                    SignalKind::Analog,
                )?,
                open: output("throttle.open", &t.open)?,
                close: output("throttle.close", &t.close)?,
                pressure: input("throttle.pressure", &t.pressure, SignalKind::Analog)?,
                position: input("throttle.position", &t.position, SignalKind::Analog)?,
                open_input: input("throttle.open_input", &t.open_input, SignalKind::Digital)?,
                closed_input: input(
                    "throttle.closed_input",
                    &t.closed_input,
                    SignalKind::Digital,
                )?,
                full_scale: positive("throttle.full_scale", t.full_scale)?,
                travel_ms: t.travel_ms,
                closed_pct: t.closed_pct,
            };
            if t.travel_ms == 0 {
                return Err(format!("{at}: `throttle.travel_ms` must be more than 0"));
            }
            if !(t.closed_pct.is_finite() && (0.0..100.0).contains(&t.closed_pct)) {
                return Err(format!(
                    "{at}: `throttle.closed_pct` must be at least 0 and below 100"
                ));
            }
            let inputs = [
                throttle.pressure,
                throttle.position,
                throttle.open_input,
                throttle.closed_input,
            ];
            if (1..inputs.len()).any(|i| inputs[..i].contains(&inputs[i])) {
                return Err(format!("{at}: the throttle's four inputs must differ"));
            }
            if [throttle.pressure, throttle.position].contains(&chamber_gauge.input)
                || fore_gauge
                    .is_some_and(|g| [throttle.pressure, throttle.position].contains(&g.input))
            {
                return Err(format!("{at}: the throttle's inputs must not be a gauge's"));
            }
            Some(throttle)
        }
    };
    let cryo = match &c.cryo {
        None => None,
        Some(_) if turbo.is_some() => {
            return Err(format!("{at}: give a `turbo` or a `cryo`, not both"));
        }
        Some(p) => {
            let input = |key: &str, name: &str, kind: SignalKind| {
                let idx = find(key, name, Direction::Input, kind)?;
                let gauges = [Some(chamber_gauge.input), fore_gauge.map(|g| g.input)];
                let linear = linear_gauge.is_some_and(|g| g.input == idx);
                if bus.driven(idx) || linear || gauges.contains(&Some(idx)) {
                    return Err(format!("{at}: `{key}`: `{name}` already has a source"));
                }
                Ok(idx)
            };
            let temperature = input("cryo.temperature", &p.temperature, SignalKind::Analog)?;
            let curve = match &p.curve {
                None => None,
                Some(name) => {
                    let found = bus.curves.iter().find(|c| c.name == *name);
                    let none = || format!("{at}: `cryo.curve`: there is no curve `{name}`");
                    Some(found.ok_or_else(none)?.clone())
                }
            };
            let unit = bus.signals[temperature].scale.as_ref().map(|s| &*s.unit);
            let wanted = if curve.is_some() { "V" } else { "K" };
            if unit != Some(wanted) {
                return Err(format!(
                    "{at}: `cryo.temperature`: `{}` must be scaled in {wanted}",
                    p.temperature
                ));
            }
            let running_input = match &p.running_input {
                None => None,
                Some(name) => Some(input("cryo.running_input", name, SignalKind::Digital)?),
            };
            let inside = match &p.inside {
                None => None,
                Some(i) => {
                    let key = "cryo.inside.gauge";
                    if input(key, &i.gauge, SignalKind::Analog)? == temperature {
                        return Err(format!("{at}: `{key}`: `{}` already has a source", i.gauge));
                    }
                    if !(i.leak.is_finite() && i.leak >= 0.0) {
                        return Err(format!("{at}: `cryo.inside.leak` must be 0 or more"));
                    }
                    Some(SimCryoInside {
                        gauge: gauge(key, &i.gauge, i.volts_per_decade, i.offset_v)?,
                        volume_l: positive("cryo.inside.volume_l", i.volume_l)?,
                        leak: i.leak,
                        valve_conductance: positive(
                            "cryo.inside.valve_conductance",
                            i.valve_conductance,
                        )?,
                        purge: line("cryo.inside.purge", &i.purge)?,
                        regen: line("cryo.inside.regen", &i.regen)?,
                    })
                }
            };
            let cryo = SimCryo {
                compressor: output("cryo.compressor", &p.compressor)?,
                temperature,
                running_input,
                valve: output("cryo.valve", &p.valve)?,
                speed: positive("cryo.speed", p.speed)?,
                cold_k: positive("cryo.cold_k", p.cold_k)?,
                warm_k: positive("cryo.warm_k", p.warm_k)?,
                cooldown_s: positive("cryo.cooldown_s", p.cooldown_s)?,
                warmup_s: positive("cryo.warmup_s", p.warmup_s)?,
                pumps_below_k: positive("cryo.pumps_below_k", p.pumps_below_k)?,
                curve,
                inside,
            };
            if !(cryo.cold_k < cryo.pumps_below_k && cryo.pumps_below_k < cryo.warm_k) {
                return Err(format!(
                    "{at}: `cryo.pumps_below_k` must be between `cryo.cold_k` and `cryo.warm_k`"
                ));
            }
            if let Some(curve) = &cryo.curve {
                let (lo, hi) = curve.range();
                if cryo.cold_k < lo || cryo.warm_k > hi {
                    return Err(format!(
                        "{at}: curve `{}` goes from {lo} to {hi} K, which `cryo.cold_k` and \
                         `cryo.warm_k` must be within",
                        curve.name
                    ));
                }
            }
            Some(cryo)
        }
    };
    let mut valves = vec![vent.valve, rough.valve];
    if let Some(p) = &cryo {
        valves.extend([p.valve, p.compressor]);
        if let Some(i) = &p.inside {
            valves.extend([i.purge.valve, i.regen.valve]);
        }
    }
    if let Some(t) = &turbo {
        valves.extend([t.gate, t.fore]);
    }
    if let Some(t) = &throttle {
        valves.extend([t.open, t.close]);
    }
    if (1..valves.len()).any(|i| valves[..i].contains(&valves[i])) {
        return Err(format!(
            "{at}: `vent.valve`, `rough.valve`, `turbo.gate`, `turbo.fore`, `throttle.open`, \
             `throttle.close`, `cryo.valve`, `cryo.compressor`, `cryo.inside.purge.valve`, and \
             `cryo.inside.regen.valve` must differ"
        ));
    }
    let mut gas = Vec::with_capacity(c.gas.len());
    for g in &c.gas {
        let flow = find("gas.flow", &g.flow, Direction::Input, SignalKind::Analog)?;
        if bus.signals[flow].scale.as_ref().map(|s| s.unit.as_str()) != Some("sccm") {
            return Err(format!(
                "{at}: `gas.flow`: `{}` must be scaled in sccm",
                g.flow
            ));
        }
        if !(g.delivers_pct.is_finite() && g.delivers_pct >= 0.0) {
            return Err(format!("{at}: `gas.delivers_pct` must be 0 or more"));
        }
        if !(g.passing_sccm.is_finite() && g.passing_sccm >= 0.0) {
            return Err(format!("{at}: `gas.passing_sccm` must be 0 or more"));
        }
        gas.push(SimGas {
            flow,
            valve: output("gas.valve", &g.valve)?,
            delivers_pct: g.delivers_pct,
            passing_sccm: g.passing_sccm,
        });
    }
    Ok(SimChamber {
        gauge: chamber_gauge,
        linear_gauge,
        volume_l: positive("volume_l", c.volume_l)?,
        temperature_c,
        atmosphere,
        start,
        leak: c.leak,
        vent,
        rough,
        foreline,
        turbo,
        throttle,
        cryo,
        gas,
    })
}

/// Check one `[[sim.drive]]`.
fn drive(bus: &ResolvedBus, d: &RawDrive) -> Result<SimDrive, String> {
    let at = format!("sim drive on `{}`", d.speed);
    let find = |key: &str, name: &str| {
        let idx = bus.signal(name);
        idx.ok_or_else(|| format!("{at}: `{key}`: there is no signal `{name}`"))
    };
    let speed = find("speed", &d.speed)?;
    let sig = &bus.signals[speed];
    let top = match &sig.scale {
        Some(scale) if sig.direction == Direction::Output => scale.eng_range().1,
        _ => {
            return Err(format!(
                "{at}: `speed` must be an analog output with a scale"
            ));
        }
    };
    let turn_input = find("turn_input", &d.turn_input)?;
    let sig = &bus.signals[turn_input];
    if sig.kind() != SignalKind::Digital || sig.direction != Direction::Input {
        return Err(format!("{at}: `turn_input` must be a digital input"));
    }
    if bus.driven(turn_input) {
        return Err(format!("{at}: `{}` already has a source", d.turn_input));
    }
    if !(0.0..top).contains(&d.runs_above) {
        return Err(format!(
            "{at}: `runs_above` must be 0 or more, and below {top}"
        ));
    }
    if !(d.full_speed_rpm > 0.0 && d.full_speed_rpm.is_finite()) {
        return Err(format!(
            "{at}: `full_speed_rpm` must be a number above zero"
        ));
    }
    if d.start_ms == 0 || d.stop_ms == 0 {
        return Err(format!("{at}: `start_ms` and `stop_ms` must be at least 1"));
    }
    if !(d.pulse_deg > 0.0 && d.pulse_deg <= 180.0) {
        return Err(format!("{at}: `pulse_deg` must be above 0, up to 180"));
    }
    // Shorter, and a cycle could pass over it.
    let pulse_ms = 60_000.0 / d.full_speed_rpm * d.pulse_deg / 360.0;
    if pulse_ms < 2.0 * bus.cycle_ms as f32 {
        return Err(format!(
            "{at}: at full speed the input is on for {pulse_ms:.1} ms; it must be two cycles"
        ));
    }
    Ok(SimDrive {
        speed,
        turn_input,
        runs_above: d.runs_above,
        full_speed_rpm: d.full_speed_rpm,
        start_ms: d.start_ms,
        stop_ms: d.stop_ms,
        pulse_deg: d.pulse_deg,
    })
}

/// Check one `[[sim.geneva]]`.
fn geneva(bus: &ResolvedBus, g: &RawGeneva) -> Result<SimGeneva, String> {
    let at = format!("sim geneva on `{}`", g.run);
    let find = |key: &str, name: &str, dir: Direction| {
        let idx = bus
            .signal(name)
            .ok_or_else(|| format!("{at}: `{key}`: there is no signal `{name}`"))?;
        let sig = &bus.signals[idx];
        if sig.kind() != SignalKind::Digital || sig.direction != dir {
            let want = match dir {
                Direction::Output => "output",
                Direction::Input => "input",
            };
            return Err(format!("{at}: `{key}`: `{name}` must be a digital {want}"));
        }
        Ok(idx)
    };
    let run = find("run", &g.run, Direction::Output)?;
    let reverse = match &g.reverse {
        Some(name) => Some(find("reverse", name, Direction::Output)?),
        None => None,
    };
    if reverse == Some(run) {
        return Err(format!("{at}: the two outputs must differ"));
    }
    let index_input = find("index_input", &g.index_input, Direction::Input)?;
    let position_inputs = g
        .position_inputs
        .iter()
        .map(|name| find("position_inputs", name, Direction::Input))
        .collect::<Result<Vec<_>, _>>()?;
    let count = position_inputs.len();
    if count == 0 || count > MAX_POSITION_INPUTS {
        return Err(format!(
            "{at}: `position_inputs`: {count} inputs; give 1 to {MAX_POSITION_INPUTS}"
        ));
    }
    let inputs: Vec<usize> = [index_input]
        .into_iter()
        .chain(position_inputs.iter().copied())
        .collect();
    for (n, input) in inputs.iter().enumerate() {
        if inputs[..n].contains(input) {
            return Err(format!("{at}: the inputs must differ"));
        }
        if bus.driven(*input) {
            let name = &bus.signals[*input].name;
            return Err(format!("{at}: `{name}` already has a source"));
        }
    }
    let codes = PocketCodes::new(&g.codes)
        .filter(|_| g.codes.iter().all(|c| u32::from(*c) < 1 << count))
        .ok_or_else(|| {
            format!(
                "{at}: `codes`: give 2 to {MAX_POCKETS}, each once, that {count} inputs can read"
            )
        })?;
    if !(1..=codes.count()).contains(&g.start) {
        return Err(format!(
            "{at}: `start`: {} is not a pocket; it has 1 to {}",
            g.start,
            codes.count()
        ));
    }
    if !(g.index_deg > 0.0 && g.index_deg <= 180.0) {
        return Err(format!("{at}: `index_deg` must be above 0, up to 180"));
    }
    // Shorter, and a cycle could pass over it.
    let index_ms = g.turn_ms as f32 * g.index_deg / 360.0;
    if index_ms < 2.0 * bus.cycle_ms as f32 {
        return Err(format!(
            "{at}: the index is on for {index_ms:.1} ms; `turn_ms` and `index_deg` must give two \
             cycles"
        ));
    }
    Ok(SimGeneva {
        run,
        reverse,
        index_input,
        position_inputs,
        codes,
        forward: match g.forward_counts {
            RawCount::Up => GenevaCount::Up,
            RawCount::Down => GenevaCount::Down,
        },
        turn_ms: g.turn_ms,
        index_deg: g.index_deg,
        start: g.start,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BENCH_CONFIG;

    fn catalogue() -> Catalogue {
        Catalogue::builtin().unwrap()
    }

    fn problem(text: &str) -> String {
        match resolve("bus.toml", text, &catalogue()) {
            Err(Error::Bus { file, problem }) => {
                assert_eq!(file, "bus.toml");
                problem
            }
            other => panic!("expected a bus error, got {other:?}"),
        }
    }

    /// A cryo pump on a chamber (Goal 21), and each way to get it wrong.
    #[test]
    fn a_chambers_cryo_pump() {
        let text = crate::CRYO_CHAMBER_BUS;
        let bus = resolve("bus.toml", text, &catalogue()).unwrap();
        let cryo = bus.sim_chambers[0].cryo.as_ref().unwrap();
        assert_eq!(bus.signals[cryo.compressor].name, "do.ch4");
        assert_eq!(bus.signals[cryo.valve].name, "do.ch3");
        assert_eq!(
            (cryo.speed, cryo.cold_k, cryo.warm_k),
            (1500.0, 15.0, 290.0)
        );
        let sensor = "temperature = \"ai.ch2.value\"";
        for (from, to, want) in [
            (
                "speed = 1500.0",
                "speed = 0.0",
                "`cryo.speed` must be more than 0",
            ),
            (
                "cooldown_s = 60.0",
                "cooldown_s = nan",
                "`cryo.cooldown_s` must be",
            ),
            (
                "cold_k = 15.0",
                "cold_k = 25.0",
                "`cryo.pumps_below_k` must be between",
            ),
            ("warm_k = 290.0", "warm_k = 350.0", "goes from 1.4 to 330 K"),
            ("DT-500DRC-E1", "DT-470", "there is no curve `DT-470`"),
            ("curve = \"DT-500DRC-E1\"\n", "", "must be scaled in K"),
            (
                sensor,
                "temperature = \"ai.ch1.value\"",
                "already has a source",
            ),
            (
                sensor,
                "temperature = \"di.ch2\"",
                "must be an analog input",
            ),
            ("valve = \"do.ch3\"", "valve = \"do.ch2\"", "must differ"),
            (
                "compressor = \"do.ch4\"",
                "compressor = \"do.ch3\"",
                "must differ",
            ),
        ] {
            assert!(text.contains(from), "{from}");
            let p = problem(&text.replace(from, to));
            assert!(p.contains(want), "{to}: {p}");
        }
        // The room inside it (D213).
        let room = "\n[sim.chamber.cryo.inside]\ngauge = \"ai.ch3.value\"\n\
                    volts_per_decade = 1.0\noffset_v = 6.0\nvolume_l = 10.0\nleak = 0.0\n\
                    valve_conductance = 6000.0\n\
                    purge = { valve = \"do.ch5\", conductance = 5.0 }\n\
                    regen = { valve = \"do.ch6\", conductance = 20.0 }\n";
        let whole = format!("{text}{room}");
        let bus = resolve("bus.toml", &whole, &catalogue()).unwrap();
        let cryo = bus.sim_chambers[0].cryo.as_ref().unwrap();
        assert_eq!(cryo.inside.unwrap().volume_l, 10.0);
        for (from, to, want) in [
            ("ai.ch3.value", "ai.ch1.value", "already has a source"),
            ("ai.ch3.value", "ai.ch2.value", "already has a source"),
            (
                "volume_l = 10.0",
                "volume_l = 0.0",
                "`cryo.inside.volume_l` must be more than 0",
            ),
            (
                "leak = 0.0",
                "leak = -1.0",
                "`cryo.inside.leak` must be 0 or more",
            ),
            (
                "valve_conductance = 6000.0",
                "valve_conductance = nan",
                "`cryo.inside.valve_conductance` must be",
            ),
            ("do.ch5", "do.ch6", "must differ"),
            ("do.ch6", "do.ch2", "must differ"),
        ] {
            let p = problem(&format!("{text}{}", room.replace(from, to)));
            assert!(p.contains(want), "{to}: {p}");
        }
        // Its inputs have a source, and a turbo is not beside it.
        let linked = format!("{text}\n[[sim.link]]\nfrom = \"do.ch5\"\nto = \"di.ch1\"\n");
        assert!(resolve("bus.toml", &linked, &catalogue()).is_err());
        let both = format!(
            "{text}\n[sim.chamber.turbo]\npump = \"do.ch5\"\ngate = \"do.ch6\"\n\
             fore = \"do.ch7\"\nspeed = 250.0\nmax_foreline = 1.0\nmax_throughput = 1.0\n\
             [[sim.pump]]\noutput = \"do.ch5\"\nat_speed_input = \"di.ch5\"\n\
             accel_ms = 1000\nrundown_ms = 1000\n"
        );
        let p = problem(&both);
        assert!(p.contains("give a `turbo` or a `cryo`, not both"), "{p}");
    }

    #[test]
    fn bench_config_resolves() {
        let bus = resolve("tools/bench/bus.toml", BENCH_CONFIG, &catalogue()).unwrap();
        assert_eq!(bus.cycle_ms, 10);
        let slaves: Vec<_> = bus
            .slaves
            .iter()
            .map(|s| (s.position, s.name.as_str(), s.terminal.name.as_str()))
            .collect();
        assert_eq!(
            slaves,
            [
                (0, "coupler", "EK1100"),
                (1, "do", "EL2008"),
                (2, "di", "EL1008"),
                (3, "ai", "EL3062"),
                (4, "ao", "EL4002"),
                (5, "tc", "EL3314"),
                (6, "relay", "EL2624"),
            ]
        );
        let act = bus.sim_actuators[0];
        assert_eq!(bus.signals[act.output].name, "do.ch1");
        assert_eq!(bus.signals[act.actuated_input].name, "di.ch2");
        assert_eq!(bus.signals[act.rest_input].name, "di.ch3");
        assert_eq!(act.travel_ms, 300);
        // 8 + 8 + 2×5 + 2 + 4×5 + 4: an analog input channel is a value
        // and four status bits.
        assert_eq!(bus.signals.len(), 52);
        assert!(bus.slaves[0].signals.is_empty());

        let tc = &bus.slaves[5];
        assert_eq!(
            tc.sdos,
            [
                Sdo {
                    index: 0x8000,
                    subindex: 0x19,
                    ty: ParamType::U16,
                    value: 0
                },
                Sdo {
                    index: 0x8010,
                    subindex: 0x19,
                    ty: ParamType::U16,
                    value: 0
                },
            ]
        );

        // Faults point at this slave's own status bits, by bus-wide index.
        let value = &bus.signals[bus.signal("tc.ch3.value").unwrap()];
        let faults: Vec<_> = value
            .fault
            .iter()
            .map(|&n| bus.signals[n].name.as_str())
            .collect();
        assert_eq!(faults, ["tc.ch3.error", "tc.ch3.txpdo_state"]);
        assert!(tc.signals.contains(&value.fault[0]));

        let links: Vec<_> = bus
            .sim_links
            .iter()
            .map(|l| {
                (
                    bus.signals[l.from].name.as_str(),
                    bus.signals[l.to].name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            links,
            [
                ("do.ch1", "di.ch1"),
                ("relay.ch1", "di.ch5"),
                ("relay.ch2", "di.ch6"),
                ("relay.ch3", "di.ch7"),
                ("relay.ch4", "di.ch8"),
                ("ao.ch1.value", "ai.ch1.value"),
                ("ao.ch2.value", "ai.ch2.value"),
            ]
        );
        assert_eq!(
            bus.signals[bus.signal("relay.ch2").unwrap()].max_toggle_hz,
            Some(1.0)
        );
    }

    const AO: &str = "[[slave]]\nposition = 0\ntype = \"EL4002\"\nname = \"ao\"\n";

    #[test]
    fn overrides_rename_and_rescale() {
        let text = format!(
            "{AO}[slave.signal.\"ch1.value\"]\nname = \"flow\"\n\
             scale = {{ raw = [0, 32767], eng = [0, 500], unit = \"sccm\" }}\n"
        );
        let bus = resolve("bus.toml", &text, &catalogue()).unwrap();
        assert_eq!(bus.signal("ao.ch1.value"), None);
        let flow = &bus.signals[bus.signal("ao.flow").unwrap()];
        let scale = flow.scale.as_ref().unwrap();
        assert_eq!((scale.to_raw(250.0), scale.unit.as_str()), (16384, "sccm"));
        // The other channel keeps the catalogue default.
        let other = &bus.signals[bus.signal("ao.ch2.value").unwrap()];
        assert_eq!(other.scale.as_ref().unwrap().unit, "V");
    }

    #[test]
    fn defaults() {
        let bus = resolve(
            "bus.toml",
            "[[slave]]\nposition = 1\ntype = \"EL2624\"\n[[slave]]\nposition = 0\ntype = \"EK1100\"\n",
            &catalogue(),
        )
        .unwrap();
        assert_eq!(bus.cycle_ms, 10);
        assert_eq!(bus.slaves[0].name, "ek1100_0");
        assert_eq!(bus.signals[0].name, "el2624_1.ch1");
    }

    #[test]
    fn the_demo_tools_chamber() {
        let bus = resolve("bus.toml", crate::DEMO_BUS, &catalogue()).unwrap();
        // The process chamber and the load lock (D104).
        assert_eq!(bus.sim_chambers.len(), 2);
        let c = &bus.sim_chambers[0];
        let id = |name: &str| bus.signal(name).unwrap();
        assert_eq!(c.gauge.input, id("ai.ch1.value"));
        assert_eq!(c.foreline.gauge.unwrap().input, id("ai.ch2.value"));
        assert_eq!(
            (c.vent.valve, c.rough.valve),
            (id("do_h2.ch2"), id("do.ch1"))
        );
        let turbo = c.turbo.unwrap();
        assert_eq!((turbo.gate, turbo.fore), (id("do.ch2"), id("do_h2.ch3")));
        assert_eq!(bus.sim_pumps[turbo.pump].output, id("do.ch5"));
        assert_eq!((c.volume_l, c.foreline.volume_l), (20.0, 2.0));
        assert_eq!(c.start, 760.0, "atmosphere when left out");
        // Goal 13: the 1 Torr manometer, the gas's temperature, and the
        // gas lines' faults, none by default.
        assert_eq!(
            c.linear_gauge,
            Some(SimLinearGauge {
                input: id("ai_ll.ch2.value"),
                full_scale: 1.0
            })
        );
        assert_eq!(c.temperature_c, 20.0);
        assert!(
            c.gas
                .iter()
                .all(|g| (g.delivers_pct, g.passing_sccm) == (100.0, 0.0))
        );
        assert!(bus.driven(id("ai_ll.ch2.value")));
        let lock = &bus.sim_chambers[1];
        assert_eq!((lock.linear_gauge, lock.temperature_c), (None, 20.0));
        let gas: Vec<_> = c.gas.iter().map(|g| (g.flow, g.valve)).collect();
        assert_eq!(
            gas,
            [
                (id("ai_mfc.ar_flow"), id("do.ch3")),
                (id("ai_mfc.o2_flow"), id("do.ch4"))
            ]
        );

        // Each mistake in the section, by what replaces a line of it.
        let wrong = |from: &str, to: &str| {
            assert!(crate::DEMO_BUS.contains(from), "{from}");
            let text = crate::DEMO_BUS.replace(from, to);
            resolve("bus.toml", &text, &catalogue())
                .unwrap_err()
                .to_string()
        };
        let cases = [
            (
                "gauge = \"ai.ch1.value\"",
                "gauge = \"ai.nope\"",
                "`gauge`: there is no signal `ai.nope`",
            ),
            (
                "gauge = \"ai.ch2.value\"",
                "gauge = \"di.ch1\"",
                "`foreline.gauge`: `di.ch1` must be an analog input",
            ),
            (
                "gauge = \"ai.ch2.value\"",
                "gauge = \"ai.ch1.value\"",
                "the two gauges must differ",
            ),
            (
                "valve = \"do.ch1\"",
                "valve = \"di.ch1\"",
                "`rough.valve`: `di.ch1` must be a digital output",
            ),
            (
                "fore = \"do_h2.ch3\"",
                "fore = \"do.ch1\"",
                "`turbo.fore`, `throttle.open`, `throttle.close`, `cryo.valve`, `cryo.compressor`, \
                 `cryo.inside.purge.valve`, and `cryo.inside.regen.valve` must differ",
            ),
            (
                "pump = \"do.ch5\"",
                "pump = \"do.ch6\"",
                "`turbo.pump`: `do.ch6` has no [[sim.pump]]",
            ),
            (
                "volume_l = 20.0",
                "volume_l = 0.0",
                "`volume_l` must be more than 0",
            ),
            (
                "pump_base = 0.02",
                "pump_base = 800.0",
                "`foreline.pump_base` must be below `atmosphere`",
            ),
            ("leak = 2.5e-3", "leak = -1.0", "`leak` must be 0 or more"),
            (
                "input = \"ai_ll.ch2.value\"",
                "input = \"ai_mfc.ar_flow\"",
                "`linear_gauge.input`: `ai_mfc.ar_flow` already has a source",
            ),
            (
                "input = \"ai_ll.ch2.value\"",
                "input = \"ai.ch1.value\"",
                "the gauges must differ",
            ),
            (
                "ai_ll.ch2.value\"\nfull_scale = 1.0",
                "ai_ll.ch2.value\"\nfull_scale = 0.0",
                "`linear_gauge.full_scale` must be more than 0",
            ),
            (
                "temperature_c = 20.0",
                "temperature_c = -300.0",
                "`temperature_c` must be above absolute zero",
            ),
            (
                "valve = \"do.ch3\"",
                "valve = \"do.ch3\"\ndelivers_pct = -5.0",
                "`gas.delivers_pct` must be 0 or more",
            ),
            (
                "valve = \"do.ch3\"",
                "valve = \"do.ch3\"\npassing_sccm = -1.0",
                "`gas.passing_sccm` must be 0 or more",
            ),
            (
                "leak = 2.5e-3",
                "leak = 2.5e-3\nstart = 1000.0",
                "`start` must be at most `atmosphere`",
            ),
            (
                "max_throughput = 2.0",
                "max_throughput = 0.0",
                "`turbo.max_throughput` must be more than 0",
            ),
            (
                "flow = \"ai_mfc.ar_flow\"",
                "flow = \"ai.ch1.value\"",
                "`gas.flow`: `ai.ch1.value` must be scaled in sccm",
            ),
            (
                "max_foreline = 1.0",
                "max_foreline = 1.0\ncompression = 1e7",
                "unknown field `compression`",
            ),
            (
                "[[sim.chamber]]",
                "[[sim.input]]\nsignal = \"ai.ch2.value\"\nraw = 1\n\n[[sim.chamber]]",
                "sim input `ai.ch2.value`: the signal already has a source",
            ),
            (
                "closed_pct = 2.0",
                "closed_pct = 100.0",
                "`throttle.closed_pct` must be at least 0 and below 100",
            ),
            (
                "travel_ms = 1500",
                "travel_ms = 0",
                "`throttle.travel_ms` must be more than 0",
            ),
            (
                "full_scale = 1.0\ntravel_ms",
                "full_scale = 0.0\ntravel_ms",
                "`throttle.full_scale` must be more than 0",
            ),
            (
                "position = \"ai_apc.position\"\nopen_input",
                "position = \"ai_apc.pressure\"\nopen_input",
                "the throttle's four inputs must differ",
            ),
            (
                "open_input = \"di_rf.apc_open\"\nclosed",
                "open_input = \"do_h2.apc_open\"\nclosed",
                "`throttle.open_input`: `do_h2.apc_open` must be a digital input",
            ),
            (
                "close = \"do_h2.apc_close\"",
                "close = \"do_h2.ch3\"",
                "`throttle.close`, `cryo.valve`, `cryo.compressor`, `cryo.inside.purge.valve`, and \
                 `cryo.inside.regen.valve` must differ",
            ),
            (
                "pressure = \"ai_apc.pressure\"\nposition",
                "pressure = \"ai.ch1.value\"\nposition",
                "the throttle's inputs must not be a gauge's",
            ),
        ];
        for (from, to, want) in cases {
            let problem = wrong(from, to);
            assert!(problem.contains(want), "{to}: {problem}");
        }
        let text = crate::DEMO_BUS.replace("leak = 2.5e-3", "leak = 2.5e-3\nstart = 0.5");
        let bus = resolve("bus.toml", &text, &catalogue()).unwrap();
        assert_eq!(bus.sim_chambers[0].start, 0.5);
    }

    #[test]
    fn bad_files_say_what_is_wrong() {
        assert_eq!(problem(""), "no [[slave]] entries");
        assert_eq!(
            problem(&format!("cycle_ms = 0\n{AO}")),
            "`cycle_ms` must be at least 1"
        );
        assert!(problem(&format!("{AO}colour = 1\n")).contains("unknown field `colour`"));
        assert_eq!(
            problem("[[slave]]\nposition = 1\ntype = \"EL4002\"\n"),
            "position 0 is missing: every slave on the bus must be listed"
        );
        assert_eq!(problem(&format!("{AO}{AO}")), "position 0 is listed twice");
        assert_eq!(
            problem("[[slave]]\nposition = 0\ntype = \"EL9999\"\n"),
            "slave at position 0: type `EL9999` is not in the catalogue"
        );
        assert_eq!(
            problem(&format!(
                "{AO}[[slave]]\nposition = 1\ntype = \"EL4002\"\nname = \"ao\"\n"
            )),
            "slave `ao` (position 1): the name is used by another slave"
        );
        assert_eq!(
            problem("[[slave]]\nposition = 0\ntype = \"EL4002\"\nname = \"a.b\"\n"),
            "slave `a.b` (position 0): a slave name must be non-empty and contain no `.`"
        );
        assert_eq!(
            problem(&format!("{AO}[slave.signal.ch9]\nname = \"x\"\n")),
            "slave `ao` (position 0): `ch9` is not a signal of EL4002"
        );
        assert_eq!(
            problem(&format!(
                "{AO}[slave.signal.\"ch1.value\"]\nname = \"ch2.value\"\n"
            )),
            "signal name `ao.ch2.value` is used twice"
        );
        assert_eq!(
            problem(&format!(
                "{AO}[slave.signal.\"ch1.value\"]\nscale = {{ raw = [0, 1], eng = [2.0, 2.0] }}\n"
            )),
            "slave `ao` (position 0), signal `ch1.value`: scale: the two engineering points are equal"
        );
        assert_eq!(
            problem(
                "[[slave]]\nposition = 0\ntype = \"EL2008\"\nname = \"do\"\n\
                 [slave.signal.ch1]\nscale = { raw = [0, 1], eng = [0.0, 1.0] }\n"
            ),
            "slave `do` (position 0), signal `ch1`: a one-bit signal cannot have a `scale`"
        );
    }

    const TC: &str = "[[slave]]\nposition = 0\ntype = \"EL3314\"\nname = \"tc\"\n[slave.param]\n";

    #[test]
    fn params() {
        let bus = resolve(
            "bus.toml",
            &format!("{TC}\"ch1.tc_type\" = 1\n"),
            &catalogue(),
        )
        .unwrap();
        assert_eq!(bus.slaves[0].sdos[0].value, 1);
        assert_eq!(
            problem(&format!("{TC}\"ch1.tc_type\" = \"Z\"\n")),
            "slave `tc` (position 0), param `ch1.tc_type`: `Z` is not one of J, K"
        );
        assert_eq!(
            problem(&format!("{TC}\"ch1.tc_type\" = 70000\n")),
            "slave `tc` (position 0), param `ch1.tc_type`: 70000 does not fit the type"
        );
        assert_eq!(
            problem(&format!("{TC}\"ch1.tc_type\" = 1.5\n")),
            "slave `tc` (position 0), param `ch1.tc_type`: the value must be a name or a whole number"
        );
        assert_eq!(
            problem(&format!("{TC}speed = 1\n")),
            "slave `tc` (position 0): `speed` is not a parameter of EL3314"
        );
    }

    #[test]
    fn sim_faults_from_a_file_and_from_text_are_the_same() {
        let text = format!(
            "{}\n[[sim.fault]]\ntarget = \"ai.ch1.value\"\nfault = \"leak\"\nvalue = 5\n\
             after_s = 40.0\n\n[[sim.fault]]\ntarget = \"bus\"\nfault = \"lost\"\n",
            crate::DEMO_BUS
        );
        let bus = resolve("bus.toml", &text, &catalogue()).unwrap();
        let parsed = ["ai.ch1.value:leak=5@40", "bus:lost"].map(|t| SimFault::parse(t).unwrap());
        assert_eq!(bus.sim_faults, parsed);
        let wrong = text.replace("after_s = 40.0", "after_s = -1.0");
        let err = resolve("bus.toml", &wrong, &catalogue()).unwrap_err();
        assert!(
            err.to_string().contains("the time -1 s must be 0 or more"),
            "{err}"
        );
        for (text, why) in [
            ("leak", "is not <target>:<fault>"),
            (":leak", "is not <target>:<fault>"),
            ("a:", "is not <target>:<fault>"),
            ("a:leak=x", "the value `x` is not a number"),
            ("a:leak=1@", "the time `` is not a number"),
            ("a:leak=1@-3", "must be 0 or more"),
            ("a:leak=1@nan", "must be 0 or more"),
        ] {
            let err = SimFault::parse(text).unwrap_err();
            assert!(err.contains(why), "{text}: {err}");
        }
    }

    #[test]
    fn sim_links() {
        let two = format!(
            "{AO}[[slave]]\nposition = 1\ntype = \"EL3062\"\nname = \"ai\"\n\
             [[slave]]\nposition = 2\ntype = \"EL2008\"\nname = \"do\"\n"
        );
        let link =
            |from: &str, to: &str| format!("{two}[[sim.link]]\nfrom = \"{from}\"\nto = \"{to}\"\n");
        assert_eq!(
            problem(&link("ao.ch1.value", "ai.nope")),
            "sim link `ao.ch1.value` -> `ai.nope`: there is no signal `ai.nope`"
        );
        assert_eq!(
            problem(&link("ai.ch1.value", "ai.ch2.value")),
            "sim link `ai.ch1.value` -> `ai.ch2.value`: `from` must be an output"
        );
        assert_eq!(
            problem(&link("ao.ch1.value", "ao.ch2.value")),
            "sim link `ao.ch1.value` -> `ao.ch2.value`: `to` must be an input"
        );
        assert_eq!(
            problem(&link("do.ch1", "ai.ch1.value")),
            "sim link `do.ch1` -> `ai.ch1.value`: one end is digital and the other analog"
        );
        let twice = format!(
            "{}[[sim.link]]\nfrom = \"ao.ch2.value\"\nto = \"ai.ch1.value\"\n",
            link("ao.ch1.value", "ai.ch1.value")
        );
        assert_eq!(
            problem(&twice),
            "sim link `ao.ch2.value` -> `ai.ch1.value`: `ai.ch1.value` already has a source"
        );
    }

    /// The demo tool's bus file with its match's two errors wired as well
    /// (Goal 19), and without its plasma.
    fn matched() -> String {
        let demo = crate::demo_bus_without_plasma();
        let tuning = "tuning = \"di_rf.match_tuning\"\n";
        assert!(demo.contains(tuning));
        let errors = "mag_error = \"ai_e.ch1.value\"\nphase_error = \"ai_e.ch2.value\"\n";
        let demo = demo.replace(tuning, &format!("{tuning}{errors}"));
        format!("{demo}\n[[slave]]\nposition = 15\ntype = \"EL3062\"\nname = \"ai_e\"\n")
    }

    #[test]
    fn a_sim_match_resolves_with_and_without_set_positions() {
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bus.toml", &matched(), &catalogue).unwrap();
        let id = |name: &str| bus.signal(name).unwrap();
        assert_eq!(
            bus.sim_matches,
            [SimMatch {
                generator: 0,
                hold: id("relay_m.ch1"),
                setpoints: Some([id("ao_m.load"), id("ao_m.tune")]),
                positions: [id("ai_m.load"), id("ai_m.tune")],
                tuning: Some(id("di_rf.match_tuning")),
                errors: [Some(id("ai_e.ch1.value")), Some(id("ai_e.ch2.value"))],
                travel_ms: 3000,
                matched: [42.0, 61.0],
                rf_off: Some([50.0, 50.0]),
                reflected_per_pct2: 0.25,
            }]
        );
        let mut text = matched();
        for line in [
            "load_setpoint = \"ao_m.load\"\n",
            "tune_setpoint = \"ao_m.tune\"\n",
            "tuning = \"di_rf.match_tuning\"\n",
            "mag_error = \"ai_e.ch1.value\"\n",
            "rf_off = { load = 50.0, tune = 50.0 }\n",
        ] {
            assert!(text.contains(line), "{line}");
            text = text.replace(line, "");
        }
        let bus = resolve("bus.toml", &text, &catalogue).unwrap();
        let m = bus.sim_matches[0];
        assert_eq!((m.setpoints, m.tuning, m.rf_off), (None, None, None));
        assert!(m.errors[0].is_none() && m.errors[1].is_some());
    }

    #[test]
    fn a_sim_plasma_resolves_with_and_without_a_strike_position() {
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bus.toml", crate::DEMO_BUS, &catalogue).unwrap();
        let demo = SimPlasma {
            generator: 0,
            chamber: 0,
            strike_pressure: 0.015,
            sustain_pressure: 0.005,
            highest_pressure: 10.0,
            strike_power_pct: 2.4,
            sustain_power_pct: 0.8,
            strike_delay_ms: 200,
            dark_reflected_pct: 95.0,
            strike: Some(SimStrike {
                at: [45.0, 58.0],
                within: 5.0,
                dark: Some([50.0, 50.0]),
            }),
        };
        assert_eq!(bus.sim_plasmas, [demo]);
        let (before, rest) = crate::DEMO_BUS.split_once("[sim.plasma.match]").unwrap();
        let (_, after) = rest.split_once("[[sim.input]]").unwrap();
        let text = format!("{before}[[sim.input]]{after}");
        let bus = resolve("bus.toml", &text, &catalogue).unwrap();
        let strike = None;
        assert_eq!(bus.sim_plasmas, [SimPlasma { strike, ..demo }]);
    }

    #[test]
    fn bad_sim_plasmas_say_what_is_wrong() {
        let catalogue = Catalogue::builtin().unwrap();
        let (before, rest) = crate::DEMO_BUS.split_once("[[sim.plasma]]").unwrap();
        let (one, after) = rest.split_once("[[sim.input]]").unwrap();
        let problem = |section: &str| {
            let text = format!("{before}[[sim.plasma]]{section}[[sim.input]]{after}");
            let err = resolve("bus.toml", &text, &catalogue).unwrap_err();
            err.to_string()
        };
        let sustain = "`sustain_pressure` must be above 0 and not above `strike_pressure`";
        let highest = "`highest_pressure` must be above `strike_pressure`";
        let power = "`sustain_power_pct` must be above 0 and not above `strike_power_pct`";
        for (from, to, wanted) in [
            (
                "\"do.ch6\"",
                "\"do.ch1\"",
                "on `do.ch1`: no [[sim.rf]] has it",
            ),
            (
                "\"ai.ch1.value\"",
                "\"ai.ch2.value\"",
                "`chamber`: no [[sim.chamber]] has `ai.ch2.value` as its `gauge`",
            ),
            (
                "sustain_pressure = 0.005",
                "sustain_pressure = 0.02",
                sustain,
            ),
            (
                "sustain_pressure = 0.005",
                "sustain_pressure = nan",
                sustain,
            ),
            (
                "highest_pressure = 10.0",
                "highest_pressure = 0.01",
                highest,
            ),
            ("strike_power_pct = 2.4", "strike_power_pct = 0.5", power),
            ("sustain_power_pct = 0.8", "sustain_power_pct = 0.0", power),
            (
                "dark_reflected_pct = 95.0",
                "dark_reflected_pct = 101.0",
                "`dark_reflected_pct` must be 0 to 100",
            ),
            ("within = 5.0", "within = 0.0", "`within` must be above 0"),
            ("load = 45.0", "load = 145.0", "`strike` must be 0 to 100"),
            (
                "dark = { load = 50.0",
                "dark = { load = -1.0",
                "`dark` must be 0 to 100",
            ),
        ] {
            assert_eq!(one.matches(from).count(), 1, "{from}");
            let err = problem(&one.replace(from, to));
            assert!(err.contains(wanted), "{from} -> {to}: {err}");
        }
        let err = problem(&format!("{one}[[sim.plasma]]{one}"));
        assert!(err.contains("it has a plasma already"), "{err}");
        // No match on the generator to be anywhere.
        let (start, rest) = crate::DEMO_BUS.split_once("[[sim.match]]").unwrap();
        let (_, end) = rest.split_once("[[sim.plasma]]").unwrap();
        let text = format!("{start}[[sim.plasma]]{end}");
        let err = resolve("bus.toml", &text, &catalogue).unwrap_err();
        let err = err.to_string();
        assert!(
            err.contains("`match`: the generator has no [[sim.match]]"),
            "{err}"
        );
    }

    #[test]
    fn bad_sim_matches_say_what_is_wrong() {
        let catalogue = Catalogue::builtin().unwrap();
        let text = matched();
        for (from, to, problem) in [
            (
                "generator = \"do.ch6\"",
                "generator = \"do.ch1\"",
                "`generator`: no [[sim.rf]] has `do.ch1` as its `rf_on`",
            ),
            (
                "hold = \"relay_m.ch1\"",
                "hold = \"di_rf.ch3\"",
                "`hold`: `di_rf.ch3` must be a digital output",
            ),
            (
                "load_setpoint = \"ao_m.load\"\n",
                "",
                "`load_setpoint` and `tune_setpoint` go together",
            ),
            (
                "load_position = \"ai_m.load\"",
                "load_position = \"ai_e.ch1.value\"",
                "`load_position`: `ai_e.ch1.value` must be scaled in %",
            ),
            (
                "tune_position = \"ai_m.tune\"",
                "tune_position = \"ai_m.load\"",
                "`ai_m.load` already has a source",
            ),
            (
                "tuning = \"di_rf.match_tuning\"",
                "tuning = \"di_rf.ch1\"",
                "`di_rf.ch1` already has a source",
            ),
            (
                "travel_ms = 3000\nmatched",
                "travel_ms = 0\nmatched",
                "`travel_ms` must be at least 1",
            ),
            (
                "matched = { load = 42.0, tune = 61.0 }",
                "matched = { load = 142.0, tune = 61.0 }",
                "`matched` must be 0 to 100",
            ),
            (
                "rf_off = { load = 50.0, tune = 50.0 }",
                "rf_off = { load = 50.0, tune = -1.0 }",
                "`rf_off` must be 0 to 100",
            ),
            (
                "reflected_per_pct2 = 0.25",
                "reflected_per_pct2 = nan",
                "`reflected_per_pct2` must be 0 or more",
            ),
        ] {
            assert_eq!(text.matches(from).count(), 1, "{from}");
            let err = resolve("bus.toml", &text.replace(from, to), &catalogue).unwrap_err();
            let err = err.to_string();
            assert!(err.contains(problem), "{from} -> {to}: {err}");
        }
        let (_, one) = text.split_once("[[sim.match]]").unwrap();
        let (one, _) = one.split_once("\n\n").unwrap();
        let two = format!("{text}\n[[sim.match]]{one}");
        let err = resolve("bus.toml", &two, &catalogue)
            .unwrap_err()
            .to_string();
        assert!(err.contains("`do.ch6` has a match already"), "{err}");
    }

    #[test]
    fn a_simulated_geneva() {
        let catalogue = Catalogue::builtin().unwrap();
        let load = |text: &str| resolve("bus.toml", text, &catalogue).map_err(|e| e.to_string());
        let bus = load(crate::GENEVA_BUS).unwrap();
        let g = &bus.sim_genevas[0];
        assert_eq!(bus.signals[g.run].name, "do.ch1");
        assert_eq!(g.position_inputs.len(), 3);
        assert_eq!((g.codes.count(), g.start), (6, 1));
        for (from, to, want) in [
            (
                "run = \"do.ch1\"",
                "run = \"di.ch1\"",
                "must be a digital output",
            ),
            (
                "run = \"do.ch1\"",
                "run = \"do.ch2\"",
                "the two outputs must differ",
            ),
            (
                "\"di.ch2\", \"di.ch3\"",
                "\"di.ch2\", \"di.ch2\"",
                "the inputs must differ",
            ),
            (
                "[1, 2, 3, 4, 5, 6]",
                "[1, 2, 3, 4, 5, 8]",
                "that 3 inputs can read",
            ),
            ("[1, 2, 3, 4, 5, 6]", "[1, 2, 2]", "each once"),
            ("index_deg = 36.0", "index_deg = 0.0", "must be above 0"),
            (
                "index_deg = 36.0",
                "index_deg = 3.0",
                "must give two cycles",
            ),
            (
                "index_deg = 36.0",
                "index_deg = 36.0\nstart = 7",
                "it has 1 to 6",
            ),
        ] {
            assert!(crate::GENEVA_BUS.contains(from), "{from}");
            let p = load(&crate::GENEVA_BUS.replace(from, to)).unwrap_err();
            assert!(p.contains(want), "{to}: {p}");
        }
        let twice = format!(
            "{}\n[[sim.link]]\nfrom = \"do.ch8\"\nto = \"di.ch2\"\n",
            crate::GENEVA_BUS
        );
        assert!(load(&twice).unwrap_err().contains("already has a source"));
    }

    #[test]
    fn a_simulated_drive() {
        let catalogue = Catalogue::builtin().unwrap();
        let load = |text: &str| resolve("bus.toml", text, &catalogue).map_err(|e| e.to_string());
        let text = crate::BENCH_DRIVE_CONFIG;
        let bus = load(text).unwrap();
        assert_eq!(bus.signals[bus.sim_drives[0].speed].name, "ao.speed");
        for (from, to, want) in [
            (
                "speed = \"ao.speed\"",
                "speed = \"do.ch1\"",
                "must be an analog output",
            ),
            (
                "turn_input = \"di.ch6\"",
                "turn_input = \"do.ch6\"",
                "must be a digital input",
            ),
            (
                "turn_input = \"di.ch6\"",
                "turn_input = \"di.ch8\"",
                "already has a source",
            ),
            (
                "full_speed_rpm = 60.0",
                "full_speed_rpm = 0.0",
                "must be a number above zero",
            ),
            (
                "full_speed_rpm = 60.0",
                "full_speed_rpm = 600.0",
                "it must be two cycles",
            ),
            ("pulse_deg = 15.0", "pulse_deg = 0.0", "must be above 0"),
            ("runs_above = 7.4", "runs_above = 60.0", "and below 60"),
        ] {
            assert!(text.contains(from), "{from}");
            let p = load(&text.replace(from, to)).unwrap_err();
            assert!(p.contains(want), "{to}: {p}");
        }
    }
}
