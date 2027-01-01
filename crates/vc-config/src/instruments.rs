//! Instrument types, as data, and the ports they are polled on (Goal 17,
//! D176).
//!
//! An instrument file is a catalogue file for something that answers on a
//! serial line: which registers are read and written, and the signals they
//! are. A bus file places it on a port at an address, and its registers are
//! then signals of the process image, after those of the terminals.
//!
//! A register is what an instrument was last told, not an output that goes
//! off (D177).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use serde::Deserialize;
use vc_device::BusDuration;
use vc_serial::rtu::{Function, Value};
use vc_serial::{Float, Instrument, Master, Output, PollError, Read, Timing, Write};

use crate::bus::{ResolvedBus, ResolvedSignal};
use crate::catalogue::{HALF_DUPLEX, RawScale};
use crate::{Direction, Error, ParamDef, RawType, Scale, TerminalType};

/// The one protocol of Goal 17.
pub const MODBUS_RTU: &str = "modbus-rtu";

/// The signal that is on while a read has no good answer that is recent
/// enough. Every input of that read has it among its faults.
const STALE: &str = "stale";

const DEFAULT_REFRESH_MS: u32 = 5000;
const DEFAULT_STALE_MS: u32 = 1000;
/// The most implied decimal places: a 16-bit value has five digits.
const MAX_DECIMALS: i64 = 4;

/// How a register's value becomes a signal's engineering value.
#[derive(Clone, Debug, PartialEq)]
pub enum RegisterScale {
    Fixed(Scale),
    /// A whole number with implied decimal places, as many as the bus file
    /// gives in the parameter of this name.
    Decimals {
        param: String,
        unit: String,
    },
    /// A floating point value, which the image holds in whole steps of this
    /// size.
    Step {
        step: f64,
        unit: String,
    },
}

/// The most steps an output may be from 0: a [`Scale`] still finds each of
/// them, and an `f32` holds them all.
const MOST_STEPS: i32 = 1_000_000;

/// What a register is, and so how its input signal is made of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Form {
    Bit(u8),
    /// On while the whole register is this number.
    Equals(u16),
    /// One value of coils or discrete inputs.
    Whole,
    I16,
    U16,
    /// This register and the next, the upper half first, in steps of this.
    F32 {
        step: f64,
    },
}

/// Where a register signal's value comes from or goes to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Register {
    /// Value `index` of read `read`, or what is made of it.
    Input {
        read: usize,
        index: usize,
        form: Form,
    },
    Output {
        register: u16,
        /// The words written for on and off. `None` writes the value.
        words: Option<(u16, u16)>,
        refresh_ms: u32,
        /// `at_start = "adopt"`: the input, an index into
        /// [`InstrumentType::signals`], that says what the instrument has.
        /// `None` sends the slot's value at the start.
        readback: Option<usize>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct RegisterDef {
    pub name: String,
    /// Of its slot in the image.
    pub raw_type: RawType,
    pub scale: Option<RegisterScale>,
    /// Indices into [`InstrumentType::signals`] of bits that mark this
    /// input as invalid while set.
    pub fault: Vec<usize>,
    pub register: Register,
}

/// Everything VacuumCore knows about one instrument type.
#[derive(Clone, Debug, PartialEq)]
pub struct InstrumentType {
    pub name: String,
    pub description: String,
    pub protocols: Vec<String>,
    pub setup: Vec<Write>,
    pub reads: Vec<Read>,
    /// In name order.
    pub signals: Vec<RegisterDef>,
    /// The parameters a bus file must give: numbers of decimal places.
    pub params: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInstrument {
    name: String,
    #[serde(default)]
    description: String,
    protocol: Vec<String>,
    #[serde(default)]
    setup: Vec<RawSetup>,
    #[serde(default)]
    read: Vec<RawRead>,
    #[serde(default)]
    signal: BTreeMap<String, RawRegister>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSetup {
    register: u16,
    value: u16,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum RawFunction {
    #[default]
    Holding,
    Input,
    Coils,
    Discrete,
}

impl From<RawFunction> for Function {
    fn from(f: RawFunction) -> Self {
        match f {
            RawFunction::Holding => Self::HoldingRegisters,
            RawFunction::Input => Self::InputRegisters,
            RawFunction::Coils => Self::Coils,
            RawFunction::Discrete => Self::DiscreteInputs,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRead {
    #[serde(default)]
    function: RawFunction,
    register: u16,
    count: u16,
    every_ms: u32,
}

fn input() -> Direction {
    Direction::Input
}

/// `type` of a register: a terminal's, or `f32`, which only registers have.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum RegisterType {
    Bool,
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    F32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRegister {
    #[serde(default = "input")]
    direction: Direction,
    register: u16,
    function: Option<RawFunction>,
    #[serde(rename = "type")]
    ty: Option<RegisterType>,
    bit: Option<u8>,
    equals: Option<u16>,
    scale: Option<RawRegisterScale>,
    #[serde(default)]
    fault: Vec<String>,
    on: Option<u16>,
    off: Option<u16>,
    refresh_ms: Option<u32>,
    at_start: Option<AtStart>,
    readback: Option<String>,
}

/// What an output register does when its instrument first answers.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum AtStart {
    /// It is told the slot's value, which is off or 0.
    Send,
    /// The slot takes the instrument's own value.
    Adopt,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRegisterScale {
    raw: Option<[i32; 2]>,
    eng: Option<[f32; 2]>,
    decimals: Option<String>,
    step: Option<f64>,
    #[serde(default)]
    unit: String,
}

impl InstrumentType {
    /// Parse and check one instrument file. `file` is used in messages.
    pub fn parse(file: &str, text: &str) -> Result<Self, Error> {
        let err = |problem: String| Error::Catalogue {
            file: file.to_owned(),
            problem,
        };
        let raw: RawInstrument = toml::from_str(text).map_err(|e| err(e.to_string()))?;
        build(raw).map_err(err)
    }
}

fn build(raw: RawInstrument) -> Result<InstrumentType, String> {
    if raw.name.is_empty() {
        return Err("`name` is empty".into());
    }
    if raw.protocol.is_empty() {
        return Err("`protocol` lists none".into());
    }
    if let Some(p) = raw.protocol.iter().find(|p| *p != MODBUS_RTU) {
        return Err(format!("`protocol`: `{p}` is not known; `{MODBUS_RTU}` is"));
    }
    let reads: Vec<Read> = raw
        .read
        .iter()
        .map(|r| Read {
            function: r.function.into(),
            register: r.register,
            count: r.count,
            every: BusDuration::from_millis(r.every_ms.into()),
        })
        .collect();
    for (r, raw) in reads.iter().zip(&raw.read) {
        let at = format!("read at {:#06x}", r.register);
        let max = r.function.max_count();
        if !(1..=max).contains(&r.count) {
            return Err(format!("{at}: `count` must be 1 to {max}"));
        }
        if r.register.checked_add(r.count - 1).is_none() {
            return Err(format!("{at}: goes past register 0xffff"));
        }
        if raw.every_ms == 0 {
            return Err(format!("{at}: `every_ms` must be at least 1"));
        }
    }

    let mut params = BTreeSet::new();
    let mut signals = Vec::new();
    let mut fault_names = Vec::new();
    let mut readbacks = Vec::new();
    for (name, mut s) in raw.signal {
        fault_names.push(std::mem::take(&mut s.fault));
        readbacks.push(s.readback.take());
        let has_readback = readbacks.last().is_some_and(Option::is_some);
        let def = register(name.clone(), s, has_readback, &reads)
            .map_err(|p| format!("signal `{name}`: {p}"))?;
        if let Some(RegisterScale::Decimals { param, .. }) = &def.scale {
            params.insert(param.clone());
        }
        signals.push(def);
    }
    for (n, names) in fault_names.into_iter().enumerate() {
        for fault in names {
            let at = format!("signal `{}`: fault `{fault}`", signals[n].name);
            if matches!(signals[n].register, Register::Output { .. }) {
                return Err(format!("{at}: `fault` applies to inputs only"));
            }
            let target = signals
                .iter()
                .position(|s: &RegisterDef| s.name == fault)
                .ok_or_else(|| format!("{at} is not a signal of this instrument"))?;
            let t = &signals[target];
            if t.raw_type != RawType::Bool || matches!(t.register, Register::Output { .. }) {
                return Err(format!("{at} must be a one-bit input"));
            }
            signals[n].fault.push(target);
        }
    }
    for (n, name) in readbacks.into_iter().enumerate() {
        let Some(name) = name else { continue };
        let found = readback(&signals, n, &name)
            .map_err(|p| format!("signal `{}`: `readback`: `{name}` {p}", signals[n].name))?;
        if let Register::Output { readback, .. } = &mut signals[n].register {
            *readback = Some(found);
        }
    }
    Ok(InstrumentType {
        name: raw.name,
        description: raw.description,
        protocols: raw.protocol,
        setup: raw
            .setup
            .iter()
            .map(|s| Write {
                register: s.register,
                value: s.value,
            })
            .collect(),
        reads,
        signals,
        params,
    })
}

/// The input called `name`, which says what the instrument has for output
/// `n`. Its slot is taken as the output's as it is.
fn readback(signals: &[RegisterDef], n: usize, name: &str) -> Result<usize, &'static str> {
    let found = signals.iter().position(|s| s.name == name);
    let found = found.ok_or("is not a signal of this instrument")?;
    let (output, input) = (&signals[n], &signals[found]);
    if !matches!(input.register, Register::Input { .. }) {
        return Err("must be an input");
    }
    if (input.raw_type, &input.scale) != (output.raw_type, &output.scale) {
        return Err("must have the type and the scale of this signal");
    }
    Ok(found)
}

/// Check one signal's table. Its faults and its readback are resolved by
/// the caller, which has taken them out.
fn register(
    name: String,
    s: RawRegister,
    has_readback: bool,
    reads: &[Read],
) -> Result<RegisterDef, String> {
    if name.is_empty() {
        return Err("the name is empty".into());
    }
    if name == STALE || name.starts_with("stale.") {
        return Err("the name is VacuumCore's own, for a read with no recent answer".into());
    }
    let output = s.direction == Direction::Output;
    let refuse = |given: bool, key: &str, why: &str| {
        if given {
            Err(format!("`{key}` {why}"))
        } else {
            Ok(())
        }
    };
    let (raw_type, register) = if output {
        let inputs_only = "applies to inputs only";
        refuse(s.bit.is_some(), "bit", inputs_only)?;
        refuse(s.equals.is_some(), "equals", inputs_only)?;
        refuse(s.function.is_some(), "function", inputs_only)?;
        let refresh_ms = s.refresh_ms.unwrap_or(DEFAULT_REFRESH_MS);
        if refresh_ms == 0 {
            return Err("`refresh_ms` must be at least 1".into());
        }
        let adopts = s.at_start == Some(AtStart::Adopt);
        if adopts != has_readback {
            return Err("`at_start = \"adopt\"` and `readback` need each other".into());
        }
        let (raw_type, words) = match (s.on, s.off, s.ty) {
            (Some(on), Some(off), None | Some(RegisterType::Bool)) if on != off => {
                (RawType::Bool, Some((on, off)))
            }
            (Some(_), Some(_), None | Some(RegisterType::Bool)) => {
                return Err("`on` and `off` are the same".into());
            }
            (None, None, Some(RegisterType::I16)) => (RawType::I16, None),
            (None, None, Some(RegisterType::U16)) => (RawType::U16, None),
            (None, None, Some(RegisterType::F32)) if s.register == u16::MAX => {
                return Err("an `f32` goes past register 0xffff".into());
            }
            (None, None, Some(RegisterType::F32)) => (RawType::I32, None),
            (None, None, _) => {
                return Err("needs a `type` of `i16`, `u16`, or `f32`, or `on` and `off`".into());
            }
            _ => return Err("a one-bit output needs both `on` and `off`, and no number".into()),
        };
        let register = Register::Output {
            register: s.register,
            words,
            refresh_ms,
            readback: None,
        };
        (raw_type, register)
    } else {
        let outputs_only = "applies to outputs only";
        refuse(s.on.is_some(), "on", outputs_only)?;
        refuse(s.off.is_some(), "off", outputs_only)?;
        refuse(s.refresh_ms.is_some(), "refresh_ms", outputs_only)?;
        refuse(s.at_start.is_some(), "at_start", outputs_only)?;
        refuse(has_readback, "readback", outputs_only)?;
        let function: Function = s.function.unwrap_or_default().into();
        let covers =
            |r: &Read| r.function == function && s.register.checked_sub(r.register) < Some(r.count);
        let (read, index) = reads
            .iter()
            .enumerate()
            .find(|(_, r)| s.register >= r.register && covers(r))
            .map(|(n, r)| (n, usize::from(s.register - r.register)))
            .ok_or_else(|| format!("no [[read]] has register {:#06x}", s.register))?;
        let bits = matches!(function, Function::Coils | Function::DiscreteInputs);
        if s.equals.is_some() && (bits || s.bit.is_some() || s.ty.is_some()) {
            return Err("`equals` is for a whole register, with no `bit` or `type`".into());
        }
        let (raw_type, form) = match (bits, s.bit, s.ty) {
            (true, None, None | Some(RegisterType::Bool)) => (RawType::Bool, Form::Whole),
            (true, _, _) => return Err("a coil or discrete input is one bit".into()),
            (false, Some(bit @ 0..=15), None | Some(RegisterType::Bool)) => {
                (RawType::Bool, Form::Bit(bit))
            }
            (false, Some(_), None | Some(RegisterType::Bool)) => {
                return Err("`bit` must be 0 to 15".into());
            }
            (false, None, Some(RegisterType::I16)) => (RawType::I16, Form::I16),
            (false, None, Some(RegisterType::U16)) => (RawType::U16, Form::U16),
            (false, None, Some(RegisterType::F32)) => {
                if index + 1 >= usize::from(reads[read].count) {
                    return Err("an `f32` needs the next register in the same [[read]]".into());
                }
                // Its step is put in below, with the scale.
                (RawType::I32, Form::F32 { step: 0.0 })
            }
            (false, None, None) if s.equals.is_some() => {
                (RawType::Bool, Form::Equals(s.equals.unwrap_or_default()))
            }
            _ => {
                return Err(
                    "needs a `type` of `i16`, `u16`, or `f32`, or a `bit`, or `equals`".into(),
                );
            }
        };
        (raw_type, Register::Input { read, index, form })
    };
    let float = s.ty == Some(RegisterType::F32);
    let scale = match s.scale {
        Some(_) if raw_type == RawType::Bool => {
            return Err("a one-bit signal cannot have a `scale`".into());
        }
        Some(RawRegisterScale {
            raw: None,
            eng: None,
            decimals: Some(param),
            step: None,
            unit,
        }) if !float => Some(RegisterScale::Decimals { param, unit }),
        Some(RawRegisterScale {
            raw: None,
            eng: None,
            decimals: None,
            step: Some(step),
            unit,
        }) if float => {
            // Neither its ends nor its reciprocal may leave an f32.
            if !(1e-6..=1e6).contains(&step) {
                return Err("scale: `step` must be 0.000001 to 1000000".into());
            }
            Some(RegisterScale::Step { step, unit })
        }
        _ if float => return Err("an `f32` needs a `scale` with `step` and no other number".into()),
        None => None,
        Some(RawRegisterScale {
            raw: Some(raw),
            eng: Some(eng),
            decimals: None,
            step: None,
            unit,
        }) => Some(RegisterScale::Fixed(
            RawScale { raw, eng, unit }
                .build()
                .map_err(|p| format!("scale: {p}"))?,
        )),
        Some(RawRegisterScale { step: Some(_), .. }) => {
            return Err("scale: `step` is for an `f32` only".into());
        }
        Some(_) => return Err("scale: needs `raw` and `eng`, or `decimals` alone".into()),
    };
    let register = match (register, &scale) {
        (Register::Input { read, index, .. }, Some(RegisterScale::Step { step, .. })) => {
            let form = Form::F32 { step: *step };
            Register::Input { read, index, form }
        }
        (register, _) => register,
    };
    Ok(RegisterDef {
        name,
        raw_type,
        scale,
        fault: Vec::new(),
        register,
    })
}

/// Whole numbers with `decimals` implied places.
fn decimal_scale(decimals: u8, unit: &str, ty: RawType, output: bool) -> Scale {
    let ten = 10i32.pow(decimals.into());
    // An input extrapolates past the two points; an output is clamped to
    // them, so they are the ends of its type.
    let (lo, hi) = if output { ty.range() } else { (0, ten) };
    let eng = |raw: i32| (f64::from(raw) / f64::from(ten)) as f32;
    Scale {
        raw: [lo, hi],
        eng: [eng(lo), eng(hi)],
        unit: unit.to_owned(),
    }
}

/// Whole steps of `step`. As in [`decimal_scale`], an output is clamped to
/// the two points and an input is not.
fn step_scale(step: f64, unit: &str, output: bool) -> Scale {
    let raw = [if output { -MOST_STEPS } else { 0 }, MOST_STEPS];
    Scale {
        raw,
        eng: raw.map(|raw| (f64::from(raw) * step) as f32),
        unit: unit.to_owned(),
    }
}

/// A setting stored in a port's terminal, which must be what the bus file
/// says or the protocol needs. It is read back at start and never written (D179).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredSetting {
    pub def: ParamDef,
    /// What is wanted, by its name: `9600`, `8E1`.
    pub name: String,
    /// The object's value for it.
    pub value: u32,
    /// Who wants it, for the message: "the bus file asks for".
    wanted_by: &'static str,
}

impl StoredSetting {
    /// `None` when `found` is what is wanted; otherwise what is wrong, naming
    /// both.
    pub fn problem(&self, found: u32) -> Option<String> {
        if found == self.value {
            return None;
        }
        let known = self.def.values.iter().find(|(_, v)| **v == found);
        let found = known.map_or_else(|| format!("the unknown value {found}"), |(n, _)| n.clone());
        Some(format!(
            "its stored {} is {found}, and {} {}",
            self.def.name, self.wanted_by, self.name
        ))
    }
}

/// A terminal that carries a serial line, and what is on the line. Signals
/// are indices into [`ResolvedBus::signals`].
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedPort {
    /// Index into [`ResolvedBus::slaves`].
    pub slave: usize,
    pub baud: StoredSetting,
    pub frame: StoredSetting,
    /// Half duplex, for a terminal that has the setting. In full duplex on
    /// two wires a terminal hears its own requests, and a Modbus write is
    /// answered by its own repetition: it would look taken with no
    /// instrument there.
    pub duplex: Option<StoredSetting>,
    pub timing: Timing,
    pub control: usize,
    pub status: usize,
    pub output: Vec<usize>,
    pub input: Vec<usize>,
    pub instruments: Vec<ResolvedInstrument>,
}

impl ResolvedPort {
    /// Every setting that its terminal must have stored.
    pub fn stored(&self) -> impl Iterator<Item = &StoredSetting> {
        [&self.baud, &self.frame].into_iter().chain(&self.duplex)
    }

    /// The master that polls this port's instruments, in their order here.
    pub fn master(&self) -> Result<Master, PollError> {
        let instruments = self.instruments.iter().map(ResolvedInstrument::poll);
        Master::new(instruments.collect(), self.timing)
    }
}

/// One instrument on a port.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedInstrument {
    pub name: String,
    pub ty: InstrumentType,
    pub address: u8,
    /// What the bus file gives for each of [`InstrumentType::params`].
    pub params: BTreeMap<String, u8>,
    pub stale_ms: u32,
    /// Its signals in [`ResolvedBus::signals`].
    pub signals: Range<usize>,
    /// For each of its reads, the signal that is on while it is stale.
    pub stale: Vec<usize>,
    pub inputs: Vec<InputLink>,
    /// In the order of the master's outputs.
    pub outputs: Vec<OutputLink>,
}

impl ResolvedInstrument {
    fn poll(&self) -> Instrument {
        let outputs = self.outputs.iter().map(|o| Output {
            register: o.register,
            refresh: BusDuration::from_millis(o.refresh_ms.into()),
        });
        let floats = self.inputs.iter().filter_map(|i| match i.form {
            Form::F32 { step } => Some(Float {
                read: i.read,
                index: i.index,
                limit: (f64::from(i32::MAX) * step) as f32,
            }),
            _ => None,
        });
        Instrument {
            address: self.address,
            setup: self.ty.setup.clone(),
            reads: self.ty.reads.clone(),
            outputs: outputs.collect(),
            floats: floats.collect(),
            stale: BusDuration::from_millis(self.stale_ms.into()),
        }
    }
}

/// An input signal, and the part of a read it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputLink {
    pub signal: usize,
    pub read: usize,
    pub index: usize,
    pub form: Form,
}

impl InputLink {
    /// The signal's slot, from the values of its read. Run in the cyclic
    /// task.
    pub fn slot(&self, values: &[u16]) -> i32 {
        let word = values.get(self.index).copied().unwrap_or(0);
        match self.form {
            Form::Bit(bit) => i32::from(word.checked_shr(bit.into()).unwrap_or(0) & 1),
            Form::Equals(number) => i32::from(word == number),
            Form::I16 => i32::from(word as i16),
            Form::U16 | Form::Whole => i32::from(word),
            // The port takes no answer with one that does not fit, and `as`
            // saturates.
            Form::F32 { step } => {
                let value = Float::of(values, self.index).unwrap_or(0.0);
                (f64::from(value) / step).round() as i32
            }
        }
    }
}

/// An output signal, and the register it is written to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutputLink {
    pub signal: usize,
    pub register: u16,
    pub words: Option<(u16, u16)>,
    /// It is an `f32` over this register and the next, and its slot is in
    /// steps of this.
    pub step: Option<f64>,
    pub refresh_ms: u32,
    /// The input signal whose slot this one takes at the start, for
    /// `at_start = "adopt"`: the instrument goes on as it is.
    pub readback: Option<usize>,
}

impl OutputLink {
    /// What to write for the signal's slot. Run in the cyclic task.
    pub fn value(&self, slot: i32) -> Value {
        let Some(step) = self.step else {
            return Value::Word(self.word(slot));
        };
        let bits = ((f64::from(slot) * step) as f32).to_bits();
        Value::Pair([(bits >> 16) as u16, bits as u16])
    }

    /// The word to write for the slot of a signal of one register, which its
    /// scale keeps inside its type.
    pub fn word(&self, slot: i32) -> u16 {
        match self.words {
            Some((on, off)) => {
                if slot != 0 {
                    on
                } else {
                    off
                }
            }
            // The low half, which is a negative value's own.
            None => slot as u16,
        }
    }
}

/// `[slave.port]` of a bus file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawPort {
    protocol: String,
    baud: u32,
    frame: String,
    #[serde(default = "default_timeout_ms")]
    timeout_ms: u32,
    #[serde(default = "default_gap_ms")]
    gap_ms: u32,
}

fn default_timeout_ms() -> u32 {
    200
}

fn default_gap_ms() -> u32 {
    5
}

/// `[[instrument]]` of a bus file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawBusInstrument {
    name: String,
    port: String,
    address: u8,
    #[serde(rename = "type")]
    ty: String,
    stale_ms: Option<u32>,
    #[serde(default)]
    param: BTreeMap<String, toml::Value>,
}

/// Check a slave's `[slave.port]`. `slave` and `first` are its place among
/// the slaves and its first signal; `at` names it.
pub(crate) fn resolve_port(
    at: &str,
    raw: RawPort,
    terminal: &TerminalType,
    slave: usize,
    first: usize,
) -> Result<ResolvedPort, String> {
    let def = terminal
        .port
        .as_ref()
        .ok_or_else(|| format!("{at}: {} is not a serial port", terminal.name))?;
    let at = format!("{at}, port");
    if raw.protocol != MODBUS_RTU {
        return Err(format!(
            "{at}: `protocol`: `{}` is not known; `{MODBUS_RTU}` is",
            raw.protocol
        ));
    }
    let stored = |def: &ParamDef, name: String, wanted_by| {
        let value = *def.values.get(&name).ok_or_else(|| {
            let mut known: Vec<_> = def.values.iter().map(|(n, v)| (*v, n.as_str())).collect();
            known.sort_unstable();
            let known: Vec<_> = known.into_iter().map(|(_, n)| n).collect();
            format!(
                "{at}: `{}`: {} does not offer {name}; it has {}",
                def.name,
                terminal.name,
                known.join(", ")
            )
        })?;
        Ok::<_, String>(StoredSetting {
            def: def.clone(),
            name,
            value,
            wanted_by,
        })
    };
    let bus_file = "the bus file asks for";
    let baud = stored(&def.baud, raw.baud.to_string(), bus_file)?;
    let frame = stored(&def.frame, raw.frame, bus_file)?;
    let half = |d| stored(d, HALF_DUPLEX.to_owned(), "Modbus RTU needs");
    let duplex = def.duplex.as_ref().map(half).transpose()?;
    if !frame.name.starts_with('8') {
        return Err(format!(
            "{at}: `frame`: {MODBUS_RTU} needs 8 data bits, not {}",
            frame.name
        ));
    }
    if raw.timeout_ms == 0 {
        return Err(format!("{at}: `timeout_ms` must be at least 1"));
    }
    let all = |signals: &[usize]| signals.iter().map(|s| first + s).collect();
    Ok(ResolvedPort {
        slave,
        baud,
        frame,
        duplex,
        timing: Timing {
            timeout: BusDuration::from_millis(raw.timeout_ms.into()),
            gap: BusDuration::from_millis(raw.gap_ms.into()),
        },
        control: first + def.control,
        status: first + def.status,
        output: all(&def.output),
        input: all(&def.input),
        instruments: Vec::new(),
    })
}

/// Check one `[[instrument]]`, and add it to its port and its signals to
/// the bus. Every slave must be there already.
pub(crate) fn resolve_instrument(
    bus: &mut ResolvedBus,
    raw: RawBusInstrument,
    types: &crate::Catalogue,
) -> Result<(), String> {
    let name = raw.name;
    let at = format!("instrument `{name}`");
    if name.is_empty() || name.contains('.') {
        return Err(format!(
            "{at}: an instrument name must be non-empty and contain no `.`"
        ));
    }
    if bus.slaves.iter().any(|s| s.name == name) {
        return Err(format!("{at}: the name is used by a slave"));
    }
    if bus.instruments().any(|i| i.name == name) {
        return Err(format!("{at}: the name is used by another instrument"));
    }
    let ty = types.instrument(&raw.ty).ok_or_else(|| {
        if types.get(&raw.ty).is_some() {
            format!("{at}: `{}` is a terminal, for a [[slave]]", raw.ty)
        } else {
            format!("{at}: type `{}` is not in the catalogue", raw.ty)
        }
    })?;
    let slave = bus
        .slaves
        .iter()
        .position(|s| s.name == raw.port)
        .ok_or_else(|| format!("{at}: `port`: there is no slave `{}`", raw.port))?;
    let port = bus
        .ports
        .iter()
        .position(|p| p.slave == slave)
        .ok_or_else(|| format!("{at}: `port`: slave `{}` has no [slave.port]", raw.port))?;
    if !(1..=247).contains(&raw.address) {
        return Err(format!("{at}: `address` must be 1 to 247"));
    }
    if let Some(other) = bus.ports[port]
        .instruments
        .iter()
        .find(|i| i.address == raw.address)
    {
        return Err(format!(
            "{at}: address {} on port `{}` is used by `{}`",
            raw.address, raw.port, other.name
        ));
    }
    let stale_ms = raw.stale_ms.unwrap_or(DEFAULT_STALE_MS);
    if stale_ms == 0 {
        return Err(format!("{at}: `stale_ms` must be at least 1"));
    }
    if let Some(unknown) = raw.param.keys().find(|k| !ty.params.contains(*k)) {
        return Err(format!(
            "{at}: `{unknown}` is not a parameter of {}",
            ty.name
        ));
    }
    let mut params = BTreeMap::new();
    for param in &ty.params {
        let value = raw.param.get(param).ok_or_else(|| {
            format!(
                "{at}: {} needs `{param}` in [instrument.param]: the decimal places of its values",
                ty.name
            )
        })?;
        let places = value
            .as_integer()
            .filter(|v| (0..=MAX_DECIMALS).contains(v))
            .and_then(|v| u8::try_from(v).ok())
            .ok_or_else(|| {
                format!("{at}, param `{param}`: must be a whole number, 0 to {MAX_DECIMALS}")
            })?;
        params.insert(param.clone(), places);
    }

    let first = bus.signals.len();
    let from = crate::bus::InstrumentRef {
        port,
        instrument: bus.ports[port].instruments.len(),
    };
    let mut push = |short: &str, direction, raw_type, scale, fault| {
        bus.signals.push(ResolvedSignal {
            name: format!("{name}.{short}"),
            slave,
            instrument: Some(from),
            direction,
            raw_type,
            scale,
            fault,
            max_toggle_hz: None,
            safe: 0,
        });
        bus.signals.len() - 1
    };
    let stale: Vec<usize> = (1..=ty.reads.len())
        .map(|n| {
            let short = if ty.reads.len() == 1 {
                STALE.to_owned()
            } else {
                format!("{STALE}.{n}")
            };
            push(&short, Direction::Input, RawType::Bool, None, Vec::new())
        })
        .collect();
    let registers = first + stale.len();
    let (mut inputs, mut outputs) = (Vec::new(), Vec::new());
    for def in &ty.signals {
        let output = matches!(def.register, Register::Output { .. });
        let scale = def.scale.as_ref().map(|s| match s {
            RegisterScale::Fixed(scale) => scale.clone(),
            RegisterScale::Decimals { param, unit } => {
                let places = params.get(param.as_str()).copied().unwrap_or(0);
                decimal_scale(places, unit, def.raw_type, output)
            }
            RegisterScale::Step { step, unit } => step_scale(*step, unit, output),
        });
        match def.register {
            Register::Input { read, index, form } => {
                let mut fault = vec![stale[read]];
                for f in &def.fault {
                    // A fault bit that is not recent says nothing: what it
                    // speaks for is not valid either.
                    if let Register::Input { read, .. } = ty.signals[*f].register
                        && !fault.contains(&stale[read])
                    {
                        fault.push(stale[read]);
                    }
                }
                fault.extend(def.fault.iter().map(|f| registers + f));
                let signal = push(&def.name, Direction::Input, def.raw_type, scale, fault);
                inputs.push(InputLink {
                    signal,
                    read,
                    index,
                    form,
                });
            }
            Register::Output {
                register,
                words,
                refresh_ms,
                readback,
            } => {
                let signal = push(
                    &def.name,
                    Direction::Output,
                    def.raw_type,
                    scale,
                    Vec::new(),
                );
                outputs.push(OutputLink {
                    signal,
                    register,
                    words,
                    step: match &def.scale {
                        Some(RegisterScale::Step { step, .. }) => Some(*step),
                        _ => None,
                    },
                    refresh_ms,
                    readback: readback.map(|r| registers + r),
                });
            }
        }
    }
    let signals = first..bus.signals.len();
    bus.ports[port].instruments.push(ResolvedInstrument {
        name,
        ty: ty.clone(),
        address: raw.address,
        params,
        stale_ms,
        signals,
        stale,
        inputs,
        outputs,
    });
    Ok(())
}
