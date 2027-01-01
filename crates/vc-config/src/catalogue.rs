//! Terminal types, as data.
//!
//! One TOML file describes one terminal type. The format is VacuumCore's
//! own; files are written from Beckhoff public documentation and the
//! output of `ethercat pdos`.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::{Curve, Error, InstrumentType, Scale};

/// Direction of a sync manager and of the signals in it, seen from the
/// master.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// Slave to master.
    Input,
    /// Master to slave.
    Output,
}

/// How a signal is laid out on the wire. Multi-byte values are
/// little-endian.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RawType {
    Bool,
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
}

impl RawType {
    pub fn bits(self) -> u8 {
        match self {
            Self::Bool => 1,
            Self::U8 | Self::I8 => 8,
            Self::U16 | Self::I16 => 16,
            Self::U32 | Self::I32 => 32,
        }
    }

    /// Smallest and largest value of the type, as far as an `i32` image
    /// slot can hold it (`u32` is limited to `i32::MAX`).
    pub fn range(self) -> (i32, i32) {
        match self {
            Self::Bool => (0, 1),
            Self::U8 => (0, u8::MAX.into()),
            Self::I8 => (i8::MIN.into(), i8::MAX.into()),
            Self::U16 => (0, u16::MAX.into()),
            Self::I16 => (i16::MIN.into(), i16::MAX.into()),
            Self::U32 => (0, i32::MAX),
            Self::I32 => (i32::MIN, i32::MAX),
        }
    }
}

/// What a client can do with a signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalKind {
    /// One bit: on or off.
    Digital,
    /// A number, shown in engineering units when the signal has a scale.
    Analog,
}

/// One object mapped into a PDO, or a gap (`index` 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PdoEntry {
    pub index: u16,
    pub subindex: u8,
    pub bit_length: u8,
    /// Index into [`TerminalType::signals`] when the entry is exposed.
    pub signal: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pdo {
    pub index: u16,
    pub entries: Vec<PdoEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncManager {
    pub index: u8,
    pub direction: Direction,
    /// Enable the sync-manager watchdog. On output terminals this puts the
    /// outputs in their safe state when process data stops arriving.
    pub watchdog: bool,
    pub pdos: Vec<Pdo>,
}

/// One exposed signal of a terminal type.
#[derive(Clone, Debug, PartialEq)]
pub struct SignalDef {
    /// Unique within the terminal, e.g. `ch1` or `ch1.value`.
    pub name: String,
    pub direction: Direction,
    pub raw_type: RawType,
    /// Default scaling. Analog signals only.
    pub scale: Option<Scale>,
    /// Indices into [`TerminalType::signals`] of status bits that mark
    /// this input as invalid while set.
    pub fault: Vec<usize>,
    /// Fastest toggle the hardware should be asked for. Digital outputs
    /// only.
    pub max_toggle_hz: Option<f32>,
    /// Raw value written by "all off" and on shutdown. Outputs only.
    pub safe: i32,
}

impl SignalDef {
    pub fn kind(&self) -> SignalKind {
        match self.raw_type {
            RawType::Bool => SignalKind::Digital,
            _ => SignalKind::Analog,
        }
    }
}

/// Width of a CoE object written at startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    U8,
    U16,
    U32,
}

impl ParamType {
    pub fn max(self) -> u32 {
        match self {
            Self::U8 => u8::MAX.into(),
            Self::U16 => u16::MAX.into(),
            Self::U32 => u32::MAX,
        }
    }
}

/// A named CoE setting that a bus file may set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamDef {
    pub name: String,
    pub index: u16,
    pub subindex: u8,
    pub ty: ParamType,
    /// Named values. When empty, the bus file gives a number.
    pub values: BTreeMap<String, u32>,
}

/// The name of the value of [`PortDef::duplex`] that Modbus needs.
pub(crate) const HALF_DUPLEX: &str = "half";

/// What makes a terminal type a serial port (Goal 17): the signals of its
/// handshake and the stored settings a bus file is checked against (D179).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortDef {
    /// Index into [`TerminalType::signals`] of the 16-bit control word.
    pub control: usize,
    /// Index into [`TerminalType::signals`] of the 16-bit status word.
    pub status: usize,
    /// Indices of the data bytes to send, first byte first.
    pub output: Vec<usize>,
    /// Indices of the received data bytes, first byte first.
    pub input: Vec<usize>,
    /// The stored baud rate, its values named by the rate: `9600`.
    pub baud: ParamDef,
    /// The stored data frame, its values named as in `8E1`.
    pub frame: ParamDef,
    /// Whether it hears what it sends itself: `half` when it does not, and
    /// `full`. `None` for a terminal without the setting.
    pub duplex: Option<ParamDef>,
}

/// Everything VacuumCore knows about one terminal type.
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalType {
    pub name: String,
    pub vendor_id: u32,
    pub product_code: u32,
    pub description: String,
    /// Process-data layout. Empty for terminals without process data.
    pub syncs: Vec<SyncManager>,
    /// Exposed signals, in sync manager, PDO, entry order.
    pub signals: Vec<SignalDef>,
    pub params: Vec<ParamDef>,
    /// Set when a bus file may use the terminal as a serial port.
    pub port: Option<PortDef>,
}

impl TerminalType {
    /// Parse and check one catalogue file. `file` is used in messages.
    pub fn parse(file: &str, text: &str) -> Result<Self, Error> {
        let err = |problem: String| Error::Catalogue {
            file: file.to_owned(),
            problem,
        };
        let raw: RawTerminal = toml::from_str(text).map_err(|e| err(e.to_string()))?;
        build(raw).map_err(err)
    }

    /// The PDO entry that carries signal `n`.
    pub fn entry_of(&self, n: usize) -> Option<&PdoEntry> {
        self.syncs
            .iter()
            .flat_map(|sm| &sm.pdos)
            .flat_map(|pdo| &pdo.entries)
            .find(|e| e.signal == Some(n))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTerminal {
    name: String,
    vendor_id: u32,
    product_code: u32,
    #[serde(default)]
    description: String,
    #[serde(default)]
    sync: Vec<RawSync>,
    #[serde(default)]
    signal: BTreeMap<String, RawSignal>,
    #[serde(default)]
    param: BTreeMap<String, RawParam>,
    port: Option<RawPort>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPort {
    control: String,
    status: String,
    /// The data bytes are the signals `<output>.0`, `<output>.1`, ...
    output: String,
    input: String,
    baud: RawParam,
    frame: RawParam,
    duplex: Option<RawParam>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSync {
    index: u8,
    direction: Direction,
    #[serde(default)]
    watchdog: bool,
    #[serde(default)]
    pdo: Vec<RawPdo>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPdo {
    index: u16,
    entries: Vec<RawEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    #[serde(default)]
    index: u16,
    #[serde(default)]
    sub: u8,
    bits: u8,
    signal: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSignal {
    #[serde(rename = "type")]
    ty: Option<RawType>,
    scale: Option<RawScale>,
    #[serde(default)]
    fault: Vec<String>,
    max_toggle_hz: Option<f32>,
    #[serde(default)]
    safe: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawScale {
    pub(crate) raw: [i32; 2],
    pub(crate) eng: [f32; 2],
    #[serde(default)]
    pub(crate) unit: String,
}

impl RawScale {
    /// The checked scale, or what is wrong with it.
    pub(crate) fn build(self) -> Result<Scale, &'static str> {
        let scale = Scale {
            raw: self.raw,
            eng: self.eng,
            unit: self.unit,
        };
        match scale.problem() {
            Some(problem) => Err(problem),
            None => Ok(scale),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawParam {
    index: u16,
    sub: u8,
    #[serde(rename = "type")]
    ty: ParamType,
    #[serde(default)]
    values: BTreeMap<String, u32>,
}

fn build(raw: RawTerminal) -> Result<TerminalType, String> {
    if raw.name.is_empty() {
        return Err("`name` is empty".into());
    }
    let mut tables = raw.signal;
    let mut syncs = Vec::new();
    let mut signals: Vec<SignalDef> = Vec::new();
    // Fault names per signal, resolved once every signal is known.
    let mut fault_names: Vec<Vec<String>> = Vec::new();
    let mut pdo_indices = Vec::new();

    for sm in raw.sync {
        if syncs.iter().any(|s: &SyncManager| s.index == sm.index) {
            return Err(format!("sync manager {} is listed twice", sm.index));
        }
        let mut pdos = Vec::new();
        for pdo in sm.pdo {
            if pdo_indices.contains(&pdo.index) {
                return Err(format!("PDO {:#06x} is listed twice", pdo.index));
            }
            pdo_indices.push(pdo.index);
            let mut entries = Vec::new();
            for e in pdo.entries {
                let at = format!(
                    "PDO {:#06x}, entry {:#06x}:{:02x}",
                    pdo.index, e.index, e.sub
                );
                if e.bits == 0 {
                    return Err(format!("{at}: `bits` is 0"));
                }
                let signal = match e.signal {
                    None => None,
                    Some(name) => {
                        if e.index == 0 {
                            return Err(format!("signal `{name}` is on a gap (no `index`)"));
                        }
                        if signals.iter().any(|s| s.name == name) {
                            return Err(format!("signal `{name}` is mapped twice"));
                        }
                        let table = tables.remove(&name).unwrap_or_default();
                        let (def, faults) =
                            signal(name, sm.direction, e.bits, table).map_err(|p| p.to_string())?;
                        signals.push(def);
                        fault_names.push(faults);
                        Some(signals.len() - 1)
                    }
                };
                entries.push(PdoEntry {
                    index: e.index,
                    subindex: e.sub,
                    bit_length: e.bits,
                    signal,
                });
            }
            pdos.push(Pdo {
                index: pdo.index,
                entries,
            });
        }
        syncs.push(SyncManager {
            index: sm.index,
            direction: sm.direction,
            watchdog: sm.watchdog,
            pdos,
        });
    }

    if let Some(name) = tables.keys().next() {
        return Err(format!(
            "[signal.\"{name}\"] does not match any PDO entry's `signal`"
        ));
    }

    for (n, names) in fault_names.into_iter().enumerate() {
        for fault in names {
            let owner = &signals[n].name;
            let Some(target) = signals.iter().position(|s| s.name == fault) else {
                return Err(format!(
                    "signal `{owner}`: fault `{fault}` is not a signal of this terminal"
                ));
            };
            let t = &signals[target];
            if t.raw_type != RawType::Bool || t.direction != Direction::Input {
                return Err(format!(
                    "signal `{owner}`: fault `{fault}` must be a one-bit input"
                ));
            }
            signals[n].fault.push(target);
        }
    }

    let mut params = Vec::new();
    for (name, p) in raw.param {
        params.push(param(name, p)?);
    }
    let port = raw.port.map(|p| port(p, &signals)).transpose()?;

    Ok(TerminalType {
        name: raw.name,
        vendor_id: raw.vendor_id,
        product_code: raw.product_code,
        description: raw.description,
        syncs,
        signals,
        params,
        port,
    })
}

fn param(name: String, p: RawParam) -> Result<ParamDef, String> {
    if let Some((value, _)) = p.values.iter().find(|(_, v)| **v > p.ty.max()) {
        return Err(format!(
            "param `{name}`: value `{value}` does not fit the type"
        ));
    }
    Ok(ParamDef {
        name,
        index: p.index,
        subindex: p.sub,
        ty: p.ty,
        values: p.values,
    })
}

/// Check the `[port]` section against the terminal's signals.
fn port(raw: RawPort, signals: &[SignalDef]) -> Result<PortDef, String> {
    let find = |name: &str, direction: Direction, ty: RawType| {
        let n = signals.iter().position(|s| s.name == name)?;
        let s = &signals[n];
        Some((n, s.direction == direction && s.raw_type == ty))
    };
    let word = |key: &str, name: &str, direction| match find(name, direction, RawType::U16) {
        Some((n, true)) => Ok(n),
        Some((_, false)) => Err(format!(
            "port: `{key}`: signal `{name}` must be a `u16` {}",
            match direction {
                Direction::Input => "input",
                Direction::Output => "output",
            }
        )),
        None => Err(format!("port: `{key}`: no signal `{name}`")),
    };
    let bytes = |key: &str, prefix: &str, direction| {
        let mut found = Vec::new();
        while let Some((n, right)) =
            find(&format!("{prefix}.{}", found.len()), direction, RawType::U8)
        {
            if !right {
                return Err(format!(
                    "port: `{key}`: signal `{prefix}.{}` must be a `u8` of its direction",
                    found.len()
                ));
            }
            found.push(n);
        }
        if found.is_empty() {
            return Err(format!("port: `{key}`: no signal `{prefix}.0`"));
        }
        Ok(found)
    };
    let setting = |key: &str, raw: RawParam| {
        if raw.values.is_empty() {
            return Err(format!("port: `{key}` needs `values`"));
        }
        param(key.to_owned(), raw).map_err(|p| format!("port: {p}"))
    };
    if let Some(rate) = raw.baud.values.keys().find(|k| k.parse::<u32>().is_err()) {
        return Err(format!("port: `baud`: `{rate}` is not a number"));
    }
    let duplex = raw.duplex.map(|p| setting("duplex", p)).transpose()?;
    if duplex
        .as_ref()
        .is_some_and(|d| !d.values.contains_key(HALF_DUPLEX))
    {
        return Err(format!("port: `duplex` has no value `{HALF_DUPLEX}`"));
    }
    Ok(PortDef {
        control: word("control", &raw.control, Direction::Output)?,
        status: word("status", &raw.status, Direction::Input)?,
        output: bytes("output", &raw.output, Direction::Output)?,
        input: bytes("input", &raw.input, Direction::Input)?,
        baud: setting("baud", raw.baud)?,
        frame: setting("frame", raw.frame)?,
        duplex,
    })
}

/// Check one signal's table against its PDO entry. Returns the definition
/// and the fault names still to be resolved.
fn signal(
    name: String,
    direction: Direction,
    bits: u8,
    table: RawSignal,
) -> Result<(SignalDef, Vec<String>), String> {
    let raw_type = match (table.ty, bits) {
        (Some(ty), _) if ty.bits() == bits => ty,
        (Some(ty), _) => {
            return Err(format!(
                "signal `{name}`: type is {} bits wide but the PDO entry has {bits}",
                ty.bits()
            ));
        }
        (None, 1) => RawType::Bool,
        (None, _) => {
            return Err(format!(
                "signal `{name}`: a {bits}-bit entry needs a `type` in [signal.\"{name}\"]"
            ));
        }
    };
    let digital = raw_type == RawType::Bool;
    let output = direction == Direction::Output;

    let scale = match table.scale {
        None => None,
        Some(_) if digital => {
            return Err(format!(
                "signal `{name}`: a one-bit signal cannot have a `scale`"
            ));
        }
        Some(s) => Some(
            s.build()
                .map_err(|p| format!("signal `{name}`: scale: {p}"))?,
        ),
    };
    if !table.fault.is_empty() && output {
        return Err(format!("signal `{name}`: `fault` applies to inputs only"));
    }
    if let Some(hz) = table.max_toggle_hz {
        if !(digital && output) {
            return Err(format!(
                "signal `{name}`: `max_toggle_hz` applies to one-bit outputs only"
            ));
        }
        if !(hz.is_finite() && hz > 0.0) {
            return Err(format!("signal `{name}`: `max_toggle_hz` must be positive"));
        }
    }
    let (lo, hi) = raw_type.range();
    if table.safe != 0 && !output {
        return Err(format!("signal `{name}`: `safe` applies to outputs only"));
    }
    if !(lo..=hi).contains(&table.safe) {
        return Err(format!(
            "signal `{name}`: `safe` value {} does not fit the type",
            table.safe
        ));
    }

    Ok((
        SignalDef {
            name,
            direction,
            raw_type,
            scale,
            fault: Vec::new(),
            max_toggle_hz: table.max_toggle_hz,
            safe: table.safe,
        },
        table.fault,
    ))
}

/// The terminal and instrument types compiled into the binary.
const BUILTIN: [(&str, &str); 14] = [
    (
        "catalog/beckhoff/ek1100.toml",
        include_str!("../../../catalog/beckhoff/ek1100.toml"),
    ),
    (
        "catalog/beckhoff/el1008.toml",
        include_str!("../../../catalog/beckhoff/el1008.toml"),
    ),
    (
        "catalog/beckhoff/el2008.toml",
        include_str!("../../../catalog/beckhoff/el2008.toml"),
    ),
    (
        "catalog/beckhoff/el2624.toml",
        include_str!("../../../catalog/beckhoff/el2624.toml"),
    ),
    (
        "catalog/beckhoff/el3062.toml",
        include_str!("../../../catalog/beckhoff/el3062.toml"),
    ),
    (
        "catalog/beckhoff/el3064.toml",
        include_str!("../../../catalog/beckhoff/el3064.toml"),
    ),
    (
        "catalog/beckhoff/el3314.toml",
        include_str!("../../../catalog/beckhoff/el3314.toml"),
    ),
    (
        "catalog/beckhoff/el4002.toml",
        include_str!("../../../catalog/beckhoff/el4002.toml"),
    ),
    (
        "catalog/beckhoff/el4104.toml",
        include_str!("../../../catalog/beckhoff/el4104.toml"),
    ),
    (
        "catalog/beckhoff/el6021.toml",
        include_str!("../../../catalog/beckhoff/el6021.toml"),
    ),
    (
        "catalog/omega/cnpt.toml",
        include_str!("../../../catalog/omega/cnpt.toml"),
    ),
    (
        "catalog/omron/e5cc.toml",
        include_str!("../../../catalog/omron/e5cc.toml"),
    ),
    (
        "catalog/lakeshore/dt-500-drc-d.toml",
        include_str!("../../../catalog/lakeshore/dt-500-drc-d.toml"),
    ),
    (
        "catalog/lakeshore/dt-500-drc-e1.toml",
        include_str!("../../../catalog/lakeshore/dt-500-drc-e1.toml"),
    ),
];

/// A set of terminal types, looked up by name or by identity, and of the
/// instrument types that go on a serial port, by name.
#[derive(Clone, Debug, Default)]
pub struct Catalogue {
    types: Vec<TerminalType>,
    instruments: Vec<InstrumentType>,
    curves: Vec<Curve>,
}

impl Catalogue {
    /// The types compiled into the binary.
    pub fn builtin() -> Result<Self, Error> {
        let mut catalogue = Self::default();
        for (file, text) in BUILTIN {
            catalogue.add_str(file, text)?;
        }
        Ok(catalogue)
    }

    /// Add one catalogue file. A type with the same name as an existing
    /// one replaces it; two different names with the same vendor ID and
    /// product code are an error. A file with a `protocol` is an
    /// instrument's, and one with a `curve` is a sensor's.
    pub fn add_str(&mut self, file: &str, text: &str) -> Result<(), Error> {
        let table = text.parse::<toml::Table>().unwrap_or_default();
        if table.contains_key("curve") {
            let curve = Curve::parse(file, text)?;
            self.curves.retain(|c| c.name != curve.name);
            self.curves.push(curve);
            return Ok(());
        }
        if table.contains_key("protocol") {
            let ty = InstrumentType::parse(file, text)?;
            self.instruments.retain(|t| t.name != ty.name);
            self.instruments.push(ty);
            return Ok(());
        }
        let ty = TerminalType::parse(file, text)?;
        self.types.retain(|t| t.name != ty.name);
        if let Some(other) = self.find(ty.vendor_id, ty.product_code) {
            return Err(Error::Catalogue {
                file: file.to_owned(),
                problem: format!(
                    "`{}` has the same vendor ID and product code as `{}`",
                    ty.name, other.name
                ),
            });
        }
        self.types.push(ty);
        Ok(())
    }

    /// Add every `*.toml` file in `dir`, in name order.
    pub fn add_dir(&mut self, dir: &Path) -> Result<(), Error> {
        let io = |path: &Path, source| Error::Io {
            path: path.display().to_string(),
            source,
        };
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir).map_err(|e| io(dir, e))? {
            let path = entry.map_err(|e| io(dir, e))?.path();
            if path.extension().is_some_and(|ext| ext == "toml") {
                files.push(path);
            }
        }
        files.sort();
        for path in files {
            let text = std::fs::read_to_string(&path).map_err(|e| io(&path, e))?;
            self.add_str(&path.display().to_string(), &text)?;
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&TerminalType> {
        self.types.iter().find(|t| t.name == name)
    }

    pub fn find(&self, vendor_id: u32, product_code: u32) -> Option<&TerminalType> {
        self.types
            .iter()
            .find(|t| t.vendor_id == vendor_id && t.product_code == product_code)
    }

    /// The instrument type called `name`.
    pub fn instrument(&self, name: &str) -> Option<&InstrumentType> {
        self.instruments.iter().find(|t| t.name == name)
    }

    /// The sensor curve called `name`.
    pub fn curve(&self, name: &str) -> Option<&Curve> {
        self.curves.iter().find(|c| c.name == name)
    }

    /// The sensor curves.
    pub fn curves(&self) -> impl Iterator<Item = &Curve> {
        self.curves.iter()
    }

    /// The terminal types.
    pub fn iter(&self) -> impl Iterator<Item = &TerminalType> {
        self.types.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn builtin(name: &str) -> TerminalType {
        Catalogue::builtin().unwrap().get(name).unwrap().clone()
    }

    /// (PDO index, [(entry index, subindex, bits)]).
    type PdoLayout = (u16, Vec<(u16, u8, u8)>);

    /// The layout of every PDO.
    fn layout(t: &TerminalType) -> Vec<PdoLayout> {
        t.syncs
            .iter()
            .flat_map(|sm| &sm.pdos)
            .map(|p| {
                let entries = p.entries.iter();
                (
                    p.index,
                    entries
                        .map(|e| (e.index, e.subindex, e.bit_length))
                        .collect(),
                )
            })
            .collect()
    }

    fn pdo_bits(t: &TerminalType) -> Vec<u32> {
        layout(t)
            .iter()
            .map(|(_, entries)| entries.iter().map(|e| u32::from(e.2)).sum())
            .collect()
    }

    #[test]
    fn builtin_identities() {
        let catalogue = Catalogue::builtin().unwrap();
        for (name, code) in [
            ("EK1100", 0x044c_2c52),
            ("EL1008", 0x03f0_3052),
            ("EL2008", 0x07d8_3052),
            ("EL2624", 0x0a40_3052),
            ("EL3062", 0x0bf6_3052),
            ("EL3064", 0x0bf8_3052),
            ("EL3314", 0x0cf2_3052),
            ("EL4002", 0x0fa2_3052),
            ("EL4104", 0x1008_3052),
            ("EL6021", 0x1785_3052),
        ] {
            let t = catalogue.get(name).unwrap();
            assert_eq!((t.vendor_id, t.product_code), (2, code), "{name}");
            assert_eq!(catalogue.find(2, code).unwrap().name, name);
        }
        assert_eq!(catalogue.iter().count(), 10);
        assert!(builtin("EK1100").syncs.is_empty());
    }

    #[test]
    fn digital_terminals_match_the_bench() {
        for (name, direction, watchdog, pdo0, obj0, channels) in [
            ("EL1008", Direction::Input, false, 0x1a00, 0x6000, 8),
            ("EL2008", Direction::Output, true, 0x1600, 0x7000, 8),
            ("EL2624", Direction::Output, true, 0x1600, 0x7000, 4),
        ] {
            let t = builtin(name);
            assert_eq!(t.syncs.len(), 1, "{name}");
            let sm = &t.syncs[0];
            assert_eq!(
                (sm.index, sm.direction, sm.watchdog),
                (0, direction, watchdog)
            );
            let expected: Vec<_> = (0..channels)
                .map(|n| (pdo0 + n, vec![(obj0 + 0x10 * n, 1, 1)]))
                .collect();
            assert_eq!(layout(&t), expected, "{name}");
            let names: Vec<_> = t.signals.iter().map(|s| s.name.clone()).collect();
            let expected: Vec<_> = (1..=channels).map(|n| format!("ch{n}")).collect();
            assert_eq!(names, expected);
            assert!(t.signals.iter().all(|s| s.kind() == SignalKind::Digital));
        }
        let relay = builtin("EL2624");
        assert!(relay.signals.iter().all(|s| s.max_toggle_hz == Some(1.0)));
        assert!(builtin("EL2008").signals[0].max_toggle_hz.is_none());
    }

    #[test]
    fn el3062_matches_the_bench() {
        let t = builtin("EL3062");
        assert_eq!(
            (t.syncs[0].index, t.syncs[0].direction),
            (3, Direction::Input)
        );
        let l = layout(&t);
        assert_eq!(l.iter().map(|p| p.0).collect::<Vec<_>>(), [0x1a00, 0x1a02]);
        assert_eq!(
            l[1].1,
            [
                (0x6010, 0x01, 1),
                (0x6010, 0x02, 1),
                (0x6010, 0x03, 2),
                (0x6010, 0x05, 2),
                (0x6010, 0x07, 1),
                (0, 0, 1),
                (0, 0, 5),
                (0x1802, 0x07, 1),
                (0x1802, 0x09, 1),
                (0, 0, 1),
                (0x6010, 0x11, 16),
            ]
        );
        assert_eq!(pdo_bits(&t), [32, 32]);

        let value = t
            .signals
            .iter()
            .position(|s| s.name == "ch2.value")
            .unwrap();
        let s = &t.signals[value];
        assert_eq!((s.raw_type, s.kind()), (RawType::I16, SignalKind::Analog));
        assert_eq!(s.scale.as_ref().unwrap().to_eng(32767), 10.0);
        let faults: Vec<_> = s
            .fault
            .iter()
            .map(|&n| t.signals[n].name.as_str())
            .collect();
        assert_eq!(faults, ["ch2.error", "ch2.txpdo_state"]);
        let e = t.entry_of(value).unwrap();
        assert_eq!((e.index, e.subindex), (0x6010, 0x11));
    }

    #[test]
    fn el3314_matches_the_bench() {
        let t = builtin("EL3314");
        let l = layout(&t);
        assert_eq!(
            l.iter().map(|p| p.0).collect::<Vec<_>>(),
            [0x1a00, 0x1a01, 0x1a02, 0x1a03]
        );
        assert_eq!(
            l[3].1,
            [
                (0x6030, 0x01, 1),
                (0x6030, 0x02, 1),
                (0x6030, 0x03, 2),
                (0x6030, 0x05, 2),
                (0x6030, 0x07, 1),
                (0, 0, 7),
                (0x6030, 0x0f, 1),
                (0x1803, 0x09, 1),
                (0x6030, 0x11, 16),
            ]
        );
        assert_eq!(pdo_bits(&t), [32; 4]);
        let s = t.signals.iter().find(|s| s.name == "ch1.value").unwrap();
        let scale = s.scale.as_ref().unwrap();
        assert!((scale.to_eng(281) - 28.1).abs() < 1e-4);
        assert_eq!(scale.unit, "°C");

        let p = t.params.iter().find(|p| p.name == "ch2.tc_type").unwrap();
        assert_eq!((p.index, p.subindex, p.ty), (0x8010, 0x19, ParamType::U16));
        assert_eq!(p.values["K"], 0);
    }

    #[test]
    fn el4002_matches_the_bench() {
        let t = builtin("EL4002");
        let sm = &t.syncs[0];
        assert_eq!(
            (sm.index, sm.direction, sm.watchdog),
            (2, Direction::Output, true)
        );
        assert_eq!(
            layout(&t),
            [
                (0x1600, vec![(0x7000, 1, 16)]),
                (0x1601, vec![(0x7010, 1, 16)])
            ]
        );
        assert!(t.signals.iter().all(|s| s.safe == 0 && s.scale.is_some()));
    }

    #[test]
    fn el3064_matches_the_bench() {
        let t = builtin("EL3064");
        let l = layout(&t);
        assert_eq!(
            l.iter().map(|p| p.0).collect::<Vec<_>>(),
            [0x1a00, 0x1a02, 0x1a04, 0x1a06]
        );
        // Each channel has the EL3062's layout, with its own objects.
        let el3062 = layout(&builtin("EL3062"));
        for (n, (_, entries)) in l.iter().enumerate() {
            let shift = |(i, s, b): (u16, u8, u8)| match i {
                0 => (0, s, b),
                0x6000.. => (i + 0x10 * n as u16, s, b),
                _ => (i + 2 * n as u16, s, b),
            };
            let expected: Vec<_> = el3062[0].1.iter().copied().map(shift).collect();
            assert_eq!(*entries, expected, "channel {}", n + 1);
        }
        assert_eq!(pdo_bits(&t), [32; 4]);
        let value = t
            .signals
            .iter()
            .position(|s| s.name == "ch4.value")
            .unwrap();
        let s = &t.signals[value];
        assert_eq!(s.scale.as_ref().unwrap().to_eng(32767), 10.0);
        let faults: Vec<_> = s
            .fault
            .iter()
            .map(|&n| t.signals[n].name.as_str())
            .collect();
        assert_eq!(faults, ["ch4.error", "ch4.txpdo_state"]);
    }

    #[test]
    fn el4104_matches_the_bench() {
        let t = builtin("EL4104");
        let sm = &t.syncs[0];
        assert_eq!(
            (sm.index, sm.direction, sm.watchdog),
            (2, Direction::Output, true)
        );
        let expected: Vec<_> = (0..4)
            .map(|n| (0x1600 + n, vec![(0x7000 + 0x10 * n, 1, 16)]))
            .collect();
        assert_eq!(layout(&t), expected);
        assert!(t.signals.iter().all(|s| s.safe == 0 && s.scale.is_some()));
        let p = t.params.iter().find(|p| p.name == "ch4.watchdog").unwrap();
        assert_eq!((p.index, p.subindex, p.ty), (0x8030, 0x05, ParamType::U8));
        let p = t
            .params
            .iter()
            .find(|p| p.name == "ch3.default_output")
            .unwrap();
        assert_eq!((p.index, p.subindex), (0x8020, 0x13));
    }

    #[test]
    fn el6021_matches_the_bench() {
        let t = builtin("EL6021");
        let sms: Vec<_> = t.syncs.iter().map(|s| (s.index, s.direction)).collect();
        assert_eq!(sms, [(2, Direction::Output), (3, Direction::Input)]);
        let image = |object: u16| -> Vec<_> {
            std::iter::once((object, 1, 16))
                .chain((2..=0x17).map(|sub| (object, sub, 8)))
                .collect()
        };
        assert_eq!(
            layout(&t),
            [(0x1602, image(0x3003)), (0x1a02, image(0x3103))]
        );
        assert_eq!(pdo_bits(&t), [24 * 8; 2]);

        let port = t.port.as_ref().unwrap();
        assert_eq!(t.signals[port.control].name, "ctrl");
        assert_eq!(t.signals[port.status].name, "status");
        for (bytes, prefix, object) in [(&port.output, "out", 0x3003), (&port.input, "in", 0x3103)]
        {
            assert_eq!(bytes.len(), 22);
            for (n, &signal) in bytes.iter().enumerate() {
                assert_eq!(t.signals[signal].name, format!("{prefix}.{n}"));
                let e = t.entry_of(signal).unwrap();
                assert_eq!((e.index, usize::from(e.subindex)), (object, n + 2));
            }
        }
        assert_eq!((port.baud.index, port.baud.subindex), (0x4073, 0));
        assert_eq!((port.frame.index, port.frame.subindex), (0x4074, 0));
        assert_eq!(port.baud.values["9600"], 6);
        assert_eq!((port.frame.values["8N1"], port.frame.values["8E1"]), (3, 4));
        let duplex = port.duplex.as_ref().unwrap();
        assert_eq!((duplex.index, duplex.subindex), (0x4075, 1));
        // The stored settings are not parameters a bus file could write
        // at every start (D179).
        assert!(t.params.is_empty());
        assert!(builtin("EL2008").port.is_none());
    }

    #[test]
    fn a_bad_port_says_what_is_wrong() {
        let good = include_str!("../../../catalog/beckhoff/el6021.toml");
        for (from, to, expected) in [
            (
                "control = \"ctrl\"",
                "control = \"c\"",
                "port: `control`: no signal `c`",
            ),
            (
                "control = \"ctrl\"",
                "control = \"status\"",
                "port: `control`: signal `status` must be a `u16` output",
            ),
            (
                "input = \"in\"",
                "input = \"rx\"",
                "port: `input`: no signal `rx.0`",
            ),
            (
                "input = \"in\"",
                "input = \"out\"",
                "port: `input`: signal `out.0` must be a `u8` of its direction",
            ),
            (
                "2400 = 4",
                "slow = 4",
                "port: `baud`: `slow` is not a number",
            ),
            (
                "7E1 = 1,",
                "7E1 = 70000,",
                "port: param `frame`: value `7E1` does not fit the type",
            ),
        ] {
            assert_eq!(good.matches(from).count(), 1, "{from}");
            match TerminalType::parse("t.toml", &good.replace(from, to)) {
                Err(Error::Catalogue { problem, .. }) => assert_eq!(problem, expected),
                other => panic!("{to}: expected a catalogue error, got {other:?}"),
            }
        }
    }

    const HEAD: &str = "name = \"T\"\nvendor_id = 2\nproduct_code = 7\n";

    fn problem(body: &str) -> String {
        let text = format!("{HEAD}{body}");
        match TerminalType::parse("t.toml", &text) {
            Err(Error::Catalogue { file, problem }) => {
                assert_eq!(file, "t.toml");
                problem
            }
            other => panic!("expected a catalogue error, got {other:?}"),
        }
    }

    fn one_entry(direction: &str, entry: &str, rest: &str) -> String {
        format!(
            "[[sync]]\nindex = 0\ndirection = \"{direction}\"\n\
             [[sync.pdo]]\nindex = 0x1600\nentries = [{entry}]\n{rest}"
        )
    }

    #[test]
    fn bad_files_say_what_is_wrong() {
        assert!(problem("colour = 1\n").contains("unknown field `colour`"));
        assert!(TerminalType::parse("t.toml", "name = \"T\"").is_err());

        let e = "{ index = 0x7000, sub = 1, bits = 16, signal = \"v\" }";
        assert_eq!(
            problem(&one_entry("output", e, "")),
            "signal `v`: a 16-bit entry needs a `type` in [signal.\"v\"]"
        );
        assert_eq!(
            problem(&one_entry("output", e, "[signal.v]\ntype = \"u8\"\n")),
            "signal `v`: type is 8 bits wide but the PDO entry has 16"
        );
        assert_eq!(
            problem(&one_entry(
                "output",
                e,
                "[signal.v]\ntype = \"i16\"\nscale = { raw = [1, 1], eng = [0.0, 1.0] }\n"
            )),
            "signal `v`: scale: the two raw points are equal"
        );
        assert_eq!(
            problem(&one_entry(
                "output",
                e,
                "[signal.w]\ntype = \"i16\"\n[signal.v]\ntype = \"i16\"\n"
            )),
            "[signal.\"w\"] does not match any PDO entry's `signal`"
        );
        assert_eq!(
            problem(&one_entry(
                "output",
                e,
                "[signal.v]\ntype = \"i16\"\nmax_toggle_hz = 1.0\n"
            )),
            "signal `v`: `max_toggle_hz` applies to one-bit outputs only"
        );
        assert_eq!(
            problem(&one_entry(
                "input",
                e,
                "[signal.v]\ntype = \"i16\"\nfault = [\"x\"]\n"
            )),
            "signal `v`: fault `x` is not a signal of this terminal"
        );
        assert_eq!(
            problem(&one_entry(
                "input",
                e,
                "[signal.v]\ntype = \"i16\"\nsafe = 3\n"
            )),
            "signal `v`: `safe` applies to outputs only"
        );

        let bit = "{ index = 0x7000, sub = 1, bits = 1, signal = \"b\" }";
        assert_eq!(
            problem(&one_entry("output", &format!("{bit}, {bit}"), "")),
            "signal `b` is mapped twice"
        );
        assert_eq!(
            problem(&one_entry("output", "{ bits = 1, signal = \"g\" }", "")),
            "signal `g` is on a gap (no `index`)"
        );
        assert_eq!(
            problem(&one_entry("output", bit, "[signal.b]\nsafe = 2\n")),
            "signal `b`: `safe` value 2 does not fit the type"
        );
        assert_eq!(
            problem("[param.p]\nindex = 0x8000\nsub = 1\ntype = \"u8\"\nvalues = { big = 256 }\n"),
            "param `p`: value `big` does not fit the type"
        );
    }

    #[test]
    fn catalogue_replaces_by_name_and_rejects_identity_clashes() {
        let mut catalogue = Catalogue::builtin().unwrap();
        let replacement = "name = \"EL1008\"\nvendor_id = 2\nproduct_code = 0x03f03052\n";
        catalogue.add_str("mine.toml", replacement).unwrap();
        assert_eq!(catalogue.iter().count(), 10);
        assert!(catalogue.get("EL1008").unwrap().syncs.is_empty());

        let clash = "name = \"Other\"\nvendor_id = 2\nproduct_code = 0x07d83052\n";
        let err = catalogue.add_str("clash.toml", clash).unwrap_err();
        assert_eq!(
            err.to_string(),
            "catalogue file clash.toml: `Other` has the same vendor ID and product code as `EL2008`"
        );
    }
}
