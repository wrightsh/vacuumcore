//! The bus file and its resolution against a catalogue.

use std::collections::BTreeMap;
use std::ops::Range;

use serde::Deserialize;

use crate::catalogue::RawScale;
use crate::{Catalogue, Direction, Error, ParamType, RawType, Scale, SignalKind, TerminalType};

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

/// One signal of the configured bus, with the bus file's overrides
/// applied.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedSignal {
    /// `<slave name>.<signal name>`, unique on the bus.
    pub name: String,
    /// Index into [`ResolvedBus::slaves`].
    pub slave: usize,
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

/// Simulator model of a vessel with a pressure gauge on an analog input
/// (Goal 7, D80). The pressure falls towards `base` while the pump
/// valve's output is on and rises towards `atmosphere` while the vent
/// valve's output is on, each at a rate in decades per second; with both
/// on it rises, and with neither it holds. The gauge puts out
/// `offset_v` volts at a pressure of 1 and `volts_per_decade` more for
/// each decade above, as a log gauge device reads it. Pressures are in
/// the gauge's unit. Indices are into [`ResolvedBus::signals`].
///
/// This is the simple model: it knows a valve by its output, not by how
/// far it has travelled, and one rate each way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimVessel {
    pub gauge: usize,
    pub pump: usize,
    pub vent: usize,
    pub volts_per_decade: f32,
    pub offset_v: f32,
    pub base: f32,
    pub atmosphere: f32,
    /// The pressure at startup.
    pub start: f32,
    pub pump_decades_per_s: f32,
    pub vent_decades_per_s: f32,
}

/// Simulator only: an input with no model behind it reads this raw value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimInput {
    /// Index into [`ResolvedBus::signals`].
    pub signal: usize,
    pub raw: i32,
}

/// A bus file checked against a catalogue.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedBus {
    pub cycle_ms: u32,
    /// In position order; `slaves[n].position == n`.
    pub slaves: Vec<ResolvedSlave>,
    /// Every signal on the bus, slave by slave.
    pub signals: Vec<ResolvedSignal>,
    pub sim_links: Vec<SimLink>,
    pub sim_actuators: Vec<SimActuator>,
    pub sim_pumps: Vec<SimPump>,
    pub sim_rf: Vec<SimRf>,
    pub sim_vessels: Vec<SimVessel>,
    pub sim_inputs: Vec<SimInput>,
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
            || self.sim_rf.iter().any(|g| {
                g.forward == signal || g.reflected == Some(signal) || g.rf_status == Some(signal)
            })
            || self.sim_vessels.iter().any(|v| v.gauge == signal)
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
    rf: Vec<RawRf>,
    #[serde(default)]
    vessel: Vec<RawVessel>,
    #[serde(default)]
    input: Vec<RawSimInput>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVessel {
    gauge: String,
    pump: String,
    vent: String,
    volts_per_decade: f32,
    offset_v: f32,
    base: f32,
    atmosphere: f32,
    /// Atmosphere when left out.
    start: Option<f32>,
    pump_decades_per_s: f32,
    vent_decades_per_s: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSimInput {
    signal: String,
    raw: i32,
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
        sim_links: Vec::new(),
        sim_actuators: Vec::new(),
        sim_pumps: Vec::new(),
        sim_rf: Vec::new(),
        sim_vessels: Vec::new(),
        sim_inputs: Vec::new(),
    };

    for (n, s) in raw.slave.into_iter().enumerate() {
        let terminal = catalogue.get(&s.ty).ok_or_else(|| {
            format!(
                "slave at position {}: type `{}` is not in the catalogue",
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

        bus.slaves.push(ResolvedSlave {
            position: s.position,
            name,
            terminal: terminal.clone(),
            sdos,
            signals: first..bus.signals.len(),
        });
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

    for v in raw.sim.vessel {
        let at = format!("sim vessel on `{}`", v.gauge);
        let find = |key: &str, name: &str, dir: Direction, kind: SignalKind| {
            let idx = bus
                .signal(name)
                .ok_or_else(|| format!("{at}: `{key}`: there is no signal `{name}`"))?;
            let sig = &bus.signals[idx];
            if sig.kind() != kind || sig.direction != dir {
                let want = match kind {
                    SignalKind::Digital => "a digital output",
                    SignalKind::Analog => "an analog input",
                };
                return Err(format!("{at}: `{key}`: `{name}` must be {want}"));
            }
            Ok(idx)
        };
        let gauge = find("gauge", &v.gauge, Direction::Input, SignalKind::Analog)?;
        let pump = find("pump", &v.pump, Direction::Output, SignalKind::Digital)?;
        let vent = find("vent", &v.vent, Direction::Output, SignalKind::Digital)?;
        if pump == vent {
            return Err(format!("{at}: `pump` and `vent` must differ"));
        }
        let positive = |key: &str, value: f32| {
            if value.is_finite() && value > 0.0 {
                Ok(value)
            } else {
                Err(format!("{at}: `{key}` must be more than 0"))
            }
        };
        let base = positive("base", v.base)?;
        let atmosphere = positive("atmosphere", v.atmosphere)?;
        if base >= atmosphere {
            return Err(format!("{at}: `base` must be below `atmosphere`"));
        }
        let start = positive("start", v.start.unwrap_or(atmosphere))?;
        if !(base..=atmosphere).contains(&start) {
            return Err(format!("{at}: `start` must be from `base` to `atmosphere`"));
        }
        if !v.offset_v.is_finite() {
            return Err(format!("{at}: `offset_v` must be a number"));
        }
        if bus.driven(gauge) {
            return Err(format!(
                "{at}: `{}` already has a source",
                bus.signals[gauge].name
            ));
        }
        bus.sim_vessels.push(SimVessel {
            gauge,
            pump,
            vent,
            volts_per_decade: positive("volts_per_decade", v.volts_per_decade)?,
            offset_v: v.offset_v,
            base,
            atmosphere,
            start,
            pump_decades_per_s: positive("pump_decades_per_s", v.pump_decades_per_s)?,
            vent_decades_per_s: positive("vent_decades_per_s", v.vent_decades_per_s)?,
        });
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

    Ok(bus)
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

    #[test]
    fn bench_config_resolves() {
        let bus = resolve("configs/bench.toml", BENCH_CONFIG, &catalogue()).unwrap();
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
    fn the_demo_tools_vessel() {
        let bus = resolve("bus.toml", crate::DEMO_BUS, &catalogue()).unwrap();
        assert_eq!(bus.sim_vessels.len(), 1);
        let vessel = bus.sim_vessels[0];
        assert_eq!(vessel.gauge, bus.signal("ai.ch1.value").unwrap());
        assert_eq!(vessel.pump, bus.signal("do.ch1").unwrap());
        assert_eq!(vessel.vent, bus.signal("do_h2.ch2").unwrap());
        assert_eq!((vessel.base, vessel.atmosphere), (1e-3, 760.0));
        assert_eq!(vessel.start, 760.0, "atmosphere when left out");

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
                "there is no signal `ai.nope`",
            ),
            (
                "gauge = \"ai.ch1.value\"",
                "gauge = \"di.ch1\"",
                "`di.ch1` must be an analog input",
            ),
            (
                "pump = \"do.ch1\"",
                "pump = \"di.ch1\"",
                "`di.ch1` must be a digital output",
            ),
            (
                "pump = \"do.ch1\"",
                "pump = \"do_h2.ch2\"",
                "`pump` and `vent` must differ",
            ),
            ("base = 1e-3", "base = 0.0", "`base` must be more than 0"),
            (
                "base = 1e-3",
                "base = 1e3",
                "`base` must be below `atmosphere`",
            ),
            (
                "base = 1e-3",
                "base = 1e-3\nstart = 1e-6",
                "`start` must be from `base` to `atmosphere`",
            ),
            (
                "pump_decades_per_s = 1.0",
                "pump_decades_per_s = -1.0",
                "`pump_decades_per_s` must be more than 0",
            ),
            (
                "vent_decades_per_s = 2.0",
                "vent_decades_per_s = 2.0\nleak = 1",
                "unknown field `leak`",
            ),
            (
                "[[sim.vessel]]",
                "[[sim.input]]\nsignal = \"ai.ch1.value\"\nraw = 1\n\n[[sim.vessel]]",
                "sim input `ai.ch1.value`: the signal already has a source",
            ),
        ];
        for (from, to, want) in cases {
            let problem = wrong(from, to);
            assert!(problem.contains(want), "{to}: {problem}");
        }
        let text = crate::DEMO_BUS.replace("base = 1e-3", "base = 1e-3\nstart = 0.5");
        let bus = resolve("bus.toml", &text, &catalogue()).unwrap();
        assert_eq!(bus.sim_vessels[0].start, 0.5);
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
}
