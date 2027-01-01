//! The sheet of a tool folder (Goal 16, D170): its devices by system,
//! with their settings, signals, ranges, and interlocks, what else in the
//! tool names each, and its serial ports with the instruments on them. It is built from the folder's files alone, by the
//! code that loads them; nothing in it is authored.

use std::collections::BTreeMap;

use vc_api::{DeviceCommand, DeviceKind, ValuePlace, registry};
use vc_config::{
    BehaviorDef, CommandDef, Condition, ConditionDef, Direction, Form, KeyDefault, KeyNeed,
    KeyType, KeyWhen, NodeDef, Number, ResolvedBehaviors, ResolvedBus, ResolvedDevice,
    ResolvedDevices, ResolvedInstrument, ResolvedInterlock, ResolvedPort, ResolvedSignal,
    ResolvedSystem, SignalKind, ToolDef, device_keys, join_relative,
};
use vc_device::BusDuration;
use vc_serial::rtu::Function;

use crate::facts::Facts;
use crate::markdown::{code, codes, line, number, table};
use crate::template::title;

/// A tool folder's files, loaded.
pub struct Tool<'a> {
    pub def: &'a ToolDef,
    /// The folder in the repository, such as `tools/rie`, to link to.
    /// `None` for one elsewhere, whose place the sheet does not say.
    pub folder: Option<&'a str>,
    pub bus: &'a ResolvedBus,
    pub devices: &'a ResolvedDevices,
    /// The device file as written: which keys it gives.
    pub device_text: &'a str,
    pub behaviors: &'a ResolvedBehaviors,
}

/// Where a tool's sheet is in the repository.
pub fn sheet_path(name: &str) -> String {
    format!("docs/tools/{name}.md")
}

/// The keys a `[[device]]` gives, as written.
type Given = BTreeMap<String, toml::Value>;

/// The tool's sheet, whole.
pub fn tool_sheet(tool: &Tool<'_>) -> Result<String, String> {
    let given = given(tool)?;
    let mut out = format!(
        "<!-- Built by `cargo xtask device-docs` from the files of {}. Do not edit it: change \
         those and build again. -->\n\n",
        tool.folder.unwrap_or("a tool folder")
    );
    out.push_str(&header(tool));
    out.push_str(ABOUT);
    for system in &tool.devices.systems {
        out.push_str(&overview(tool, system));
        for n in &system.devices {
            out.push_str(&device(tool, *n, &given[*n]));
        }
    }
    for p in &tool.bus.ports {
        out.push_str(&port(tool, p));
    }
    Ok(out)
}

const ABOUT: &str = "
What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.
";

/// The keys of each device in the file, in its order, which is that of
/// [`ResolvedDevices::devices`].
fn given(tool: &Tool<'_>) -> Result<Vec<Given>, String> {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        device: Vec<Given>,
    }
    let file: File =
        toml::from_str(tool.device_text).map_err(|e| format!("the device file: {e}"))?;
    if file.device.len() != tool.devices.devices.len() {
        return Err("the device file is not the one the devices were read from".to_owned());
    }
    Ok(file.device)
}

fn header(tool: &Tool<'_>) -> String {
    let file = |rel: &str| {
        let path = tool.folder.and_then(|f| join_relative(f, rel));
        match path {
            Some(path) => format!("[{path}](../../{path})"),
            None => code(rel),
        }
    };
    let rows = vec![
        vec!["Name".to_owned(), code(&tool.def.name)],
        vec!["Bus file".to_owned(), file(&tool.def.bus)],
        vec!["Device file".to_owned(), file(&tool.def.devices)],
        vec!["Cycle".to_owned(), format!("{} ms", tool.bus.cycle_ms)],
        vec![
            "VacuumCore".to_owned(),
            env!("CARGO_PKG_VERSION").to_owned(),
        ],
    ];
    format!("# {}\n\n{}", line(&tool.def.title), table(&["", ""], &rows))
}

/// A device's place in the sheet: GitHub's anchor of its heading, which
/// leaves out the dot of a full name.
fn anchor(device: &ResolvedDevice) -> String {
    device
        .full_name()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
        .collect()
}

/// A device as a link to its place in the sheet.
fn link(device: &ResolvedDevice) -> String {
    format!("[{}](#{})", code(&device.full_name()), anchor(device))
}

fn kind_link(tool: &Tool<'_>, kind: DeviceKind) -> String {
    match tool.folder {
        Some(_) => format!("[{}](../devices/{}.md)", title(kind), kind.word()),
        None => format!("{} ({})", title(kind), code(kind.word())),
    }
}

fn overview(tool: &Tool<'_>, system: &ResolvedSystem) -> String {
    let heading = if system.name.is_empty() {
        "Devices".to_owned()
    } else {
        format!("{} ({})", line(&system.title), code(&system.name))
    };
    let rows: Vec<Vec<String>> = system
        .devices
        .iter()
        .map(|n| &tool.devices.devices[*n])
        .map(|d| {
            let interlocks = match d.interlocks.len() {
                0 => String::new(),
                n => n.to_string(),
            };
            vec![link(d), kind_link(tool, d.kind()), interlocks]
        })
        .collect();
    if rows.is_empty() {
        return format!("\n## {heading}\n\nIt has no devices.\n");
    }
    format!(
        "\n## {heading}\n\n{}",
        table(&["Device", "Kind", "Interlocks"], &rows)
    )
}

fn device(tool: &Tool<'_>, n: usize, given: &Given) -> String {
    let d = &tool.devices.devices[n];
    let mut out = format!(
        "\n### {}\n\n{}.\n",
        code(&d.full_name()),
        kind_link(tool, d.kind())
    );
    for part in [
        signals(tool, d),
        settings(d, given),
        ranges(d),
        interlocks(tool, d),
        named_by(tool, n),
        used_by(tool, n),
    ] {
        if !part.is_empty() {
            out.push('\n');
            out.push_str(&part);
        }
    }
    out
}

fn what(direction: Direction, kind: SignalKind) -> &'static str {
    match (direction, kind) {
        (Direction::Input, SignalKind::Digital) => "digital input",
        (Direction::Input, SignalKind::Analog) => "analog input",
        (Direction::Output, SignalKind::Digital) => "digital output",
        (Direction::Output, SignalKind::Analog) => "analog output",
    }
}

fn scale(signal: &ResolvedSignal) -> String {
    signal.scale.as_ref().map_or_else(String::new, |s| {
        format!(
            "{} to {} {} for raw {} to {}",
            number(s.eng[0]),
            number(s.eng[1]),
            s.unit,
            s.raw[0],
            s.raw[1]
        )
    })
}

fn signals(tool: &Tool<'_>, d: &ResolvedDevice) -> String {
    let wired = d.signals();
    // A key that takes a list has a row for each of its signals.
    let ends = device_keys(d.kind()).iter().flat_map(|key| {
        let mut all: Vec<Option<usize>> = wired
            .iter()
            .filter(|(role, _)| *role == key.name)
            .map(|(_, n)| Some(*n))
            .collect();
        if all.is_empty() {
            all.push(None);
        }
        all.into_iter().map(move |n| (key, n))
    });
    let rows: Vec<Vec<String>> = ends
        .filter_map(|(key, n)| {
            let (KeyType::Signal(direction, kind) | KeyType::Signals(direction, kind)) = key.ty
            else {
                return None;
            };
            let mut row = vec![code(key.name), what(direction, kind).to_owned()];
            let Some(n) = n else {
                row.extend(["not wired".to_owned(), String::new(), String::new()]);
                return Some(row);
            };
            let signal = &tool.bus.signals[n];
            let slave = &tool.bus.slaves[signal.slave];
            // The signal's name in the catalogue, whatever the bus file
            // calls it: the terminal's own channel.
            let channel = n
                .checked_sub(slave.signals.start)
                .and_then(|n| slave.terminal.signals.get(n))
                .map_or("", |s| s.name.as_str());
            row.push(code(&signal.name));
            let instrument = signal
                .instrument
                .and_then(|r| tool.bus.ports.get(r.port)?.instruments.get(r.instrument));
            row.push(match instrument {
                Some(i) => format!(
                    "{} at address {} on port {}",
                    i.ty.name,
                    i.address,
                    code(&slave.name)
                ),
                None => format!(
                    "{} at position {}, {}",
                    slave.terminal.name,
                    slave.position,
                    code(channel)
                ),
            });
            row.push(scale(signal));
            Some(row)
        })
        .collect();
    table(
        &["Signal", "Is a", "On the bus", "Terminal", "Scale"],
        &rows,
    )
}

/// A serial port, its line, and the instruments on it (Goal 17).
fn port(tool: &Tool<'_>, port: &ResolvedPort) -> String {
    let slave = &tool.bus.slaves[port.slave];
    let ms = |d: BusDuration| format!("{} ms", d.as_nanos() / 1_000_000);
    let rows = vec![
        vec!["Baud rate".to_owned(), port.baud.name.clone()],
        vec!["Data frame".to_owned(), port.frame.name.clone()],
        vec![
            "Duplex".to_owned(),
            port.duplex
                .as_ref()
                .map_or_else(String::new, |d| d.name.clone()),
        ],
        vec!["Waits for an answer".to_owned(), ms(port.timing.timeout)],
        vec!["Silence after an answer".to_owned(), ms(port.timing.gap)],
    ];
    let mut out = format!(
        "\n## Serial port {}\n\n{} at position {}, Modbus RTU.\n\n{}{PORT}",
        code(&slave.name),
        slave.terminal.name,
        slave.position,
        table(&["Line", ""], &rows)
    );
    if port.instruments.is_empty() {
        out.push_str("\nThere is no instrument on it.\n");
    }
    for i in &port.instruments {
        out.push_str(&instrument(tool, i));
    }
    out
}

const PORT: &str = "
The terminal stores the baud rate, the data frame, and the duplex. VacuumCore
checks them at the start, and does not start when they differ from these.

What is written to an instrument is a message, not an output: the instrument
keeps what it was last told when the line is cut, the bus is lost, or the
program ends. What must be off then is switched by an output of a terminal.

The times between reads are the shortest: one request is on the line at a
time, so a line with much on it takes longer. The Maintenance tab shows what
it takes.
";

fn instrument(tool: &Tool<'_>, i: &ResolvedInstrument) -> String {
    let mut out = format!(
        "\n### {}\n\n{} ({}), at address {}.\n",
        code(&i.name),
        line(&i.ty.description),
        code(&i.ty.name),
        i.address
    );
    if !i.params.is_empty() {
        let rows = i
            .params
            .iter()
            .map(|(name, places)| vec![code(name), places.to_string()]);
        out.push('\n');
        out.push_str(&table(&["Decimal places", ""], &rows.collect::<Vec<_>>()));
    }
    out.push_str(&format!(
        "\nIt is lost after {} ms without a good answer. A value is stale, and not valid, after the \
         same time or three of its read periods, whichever is longer.\n",
        i.stale_ms
    ));
    if !i.ty.setup.is_empty() {
        let writes = i.ty.setup.iter();
        let writes: Vec<_> = writes
            .map(|w| format!("{} to register {}", hex(w.value), hex(w.register)))
            .collect();
        out.push_str(&format!(
            "\nWritten first, at the start and whenever it comes back: {}.\n",
            writes.join(", then ")
        ));
    }

    let inputs = i.inputs.iter().map(|l| {
        let read = &i.ty.reads[l.read];
        // Within the read, which is checked to end at 0xffff.
        let mut at = hex(read.register.saturating_add(l.index as u16));
        match l.form {
            Form::Bit(bit) => at.push_str(&format!(" bit {bit}")),
            Form::Equals(number) => at.push_str(&format!(" is {number}")),
            Form::F32 { .. } => at.push_str(" and the next, `f32`"),
            Form::Whole | Form::I16 | Form::U16 => {}
        }
        let of = match read.function {
            Function::HoldingRegisters => "",
            Function::InputRegisters => "input register ",
            Function::Coils => "coil ",
            Function::DiscreteInputs => "discrete input ",
        };
        let every = read.every.as_nanos() / 1_000_000;
        (
            l.signal,
            format!("{of}{at}"),
            format!("read every {every} ms"),
        )
    });
    let outputs = i.outputs.iter().map(|l| {
        let mut how = format!("written on a change and every {} ms", l.refresh_ms);
        if let Some((on, off)) = l.words {
            how.push_str(&format!(", {} for on and {} for off", hex(on), hex(off)));
        }
        if let Some(readback) = l.readback {
            let from = code(&tool.bus.signals[readback].name);
            how.push_str(&format!("; at the start it takes the value of {from}"));
        }
        let next = l.step.map_or("", |_| " and the next, `f32`");
        (l.signal, format!("{}{next}", hex(l.register)), how)
    });
    let rows: Vec<Vec<String>> = outputs
        .chain(inputs)
        .map(|(n, register, how)| {
            let signal = &tool.bus.signals[n];
            vec![
                code(&signal.name),
                what(signal.direction, signal.kind()).to_owned(),
                register,
                how,
                scale(signal),
                owners(tool, n),
            ]
        })
        .collect();
    out.push('\n');
    out.push_str(&table(
        &[
            "Signal",
            "Is a",
            "Register",
            "On the line",
            "Scale",
            "Used by",
        ],
        &rows,
    ));
    out
}

/// A register or a word, as the manuals write them.
fn hex(value: u16) -> String {
    code(&format!("0x{value:04x}"))
}

/// The devices that have a signal, and as what.
fn owners(tool: &Tool<'_>, signal: usize) -> String {
    let mut of = Vec::new();
    for d in &tool.devices.devices {
        for (key, n) in d.signals() {
            if n == signal {
                of.push(format!("{}, {}", link(d), code(key)));
            }
        }
    }
    of.join("; ")
}

/// A value as the device file writes it.
fn written(value: &toml::Value) -> String {
    match value {
        toml::Value::String(s) => code(&format!("\"{s}\"")),
        toml::Value::Integer(n) => n.to_string(),
        toml::Value::Float(n) => n.to_string(),
        other => code(&other.to_string()),
    }
}

/// Whether a key applies to this device, by the keys its file gives and
/// the defaults of those it does not.
fn applies(kind: DeviceKind, given: &Given, when: Option<KeyWhen>) -> bool {
    match when {
        None => true,
        Some(KeyWhen::Given(key)) => given.contains_key(key),
        Some(KeyWhen::Is(key, word)) => match given.get(key) {
            Some(value) => value.as_str() == Some(word),
            None => matches!(
                device_keys(kind).iter().find(|k| k.name == key).map(|k| k.need),
                Some(KeyNeed::Default(KeyDefault::Word(w))) if w == word
            ),
        },
    }
}

fn settings(d: &ResolvedDevice, given: &Given) -> String {
    let rows: Vec<Vec<String>> = device_keys(d.kind())
        .iter()
        .filter(|key| !matches!(key.ty, KeyType::Signal(..) | KeyType::Signals(..)))
        .filter_map(|key| {
            let value = match (given.get(key.name), key.need) {
                (Some(value), _) => written(value),
                _ if !applies(d.kind(), given, key.when) => return None,
                (None, KeyNeed::Default(default)) => {
                    let value = match default {
                        KeyDefault::Ms(ms) => ms.to_string(),
                        KeyDefault::Number(v) => number(v),
                        KeyDefault::Flag(v) => v.to_string(),
                        KeyDefault::Word(word) => code(&format!("\"{word}\"")),
                        KeyDefault::ScaleUnit(_) => match d.unit() {
                            Some(unit) if !unit.is_empty() => code(&format!("\"{unit}\"")),
                            _ => "none".to_owned(),
                        },
                    };
                    format!("{value} (default)")
                }
                (None, KeyNeed::Optional) => "not given".to_owned(),
                // The key given in its place has its own row.
                (None, KeyNeed::Or(_) | KeyNeed::Required) => return None,
            };
            Some(vec![code(key.name), value])
        })
        .collect();
    table(&["Setting", "Value"], &rows)
}

/// The least and the most of each value the device takes.
fn ranges(d: &ResolvedDevice) -> String {
    let unit = d.unit().map(|u| format!(" {u}")).unwrap_or_default();
    let mut out = String::new();
    for place in d.kind().value_places() {
        let Some((low, high)) = d.value_range(*place) else {
            continue;
        };
        let what = match place {
            ValuePlace::Command(c) => command(d.kind(), *c),
            ValuePlace::Threshold => {
                let (below, above) = d.kind().threshold_keys().unwrap_or_default();
                let article = if d.kind() == DeviceKind::Gauge {
                    "An"
                } else {
                    "A"
                };
                format!("{article} `{above}` or `{below}` from a recipe or a setting")
            }
        };
        out.push_str(&format!(
            "{what} takes {} to {}{}.\n",
            number(low),
            number(high),
            unit.trim_end()
        ));
    }
    out
}

fn command(kind: DeviceKind, command: DeviceCommand) -> String {
    registry::device_command_id(kind, command).map_or_else(String::new, |id| code(id.as_str()))
}

/// "`chamber.g_chamber` below 0.1 Torr".
fn condition(tool: &Tool<'_>, condition: &Condition) -> String {
    match condition {
        Condition::State { device, state } => format!(
            "{} is {}",
            link(&tool.devices.devices[*device]),
            code(state.name())
        ),
        Condition::Threshold {
            device,
            above,
            below,
        } => {
            let d = &tool.devices.devices[*device];
            let ends: Vec<String> = [("above", above), ("below", below)]
                .into_iter()
                .filter_map(|(word, v)| v.map(|v| format!("{word} {}", number(v))))
                .collect();
            format!(
                "{} is {} {}",
                link(d),
                ends.join(" and "),
                d.unit().unwrap_or_default()
            )
        }
        Condition::Position { device, position } => format!(
            "{} is at pocket {position}",
            link(&tool.devices.devices[*device])
        ),
        Condition::Signal { signal, on } => format!(
            "{} is {}",
            code(&tool.bus.signals[*signal].name),
            if *on { "on" } else { "off" }
        ),
    }
}

fn interlocks(tool: &Tool<'_>, d: &ResolvedDevice) -> String {
    if d.interlocks.is_empty() {
        return String::new();
    }
    let facts = Facts::of(d.kind());
    let row = |(n, i): (usize, &ResolvedInterlock)| {
        let blocks: Vec<String> = i
            .commands
            .iter()
            .map(|c| {
                let zero = facts.commands.iter().any(|f| {
                    f.blocked_above_zero_only
                        && d.kind().command_with_id(f.spec.id.as_str()) == Some(*c)
                });
                let above = if zero { " above zero" } else { "" };
                format!("{}{above}", command(d.kind(), *c))
            })
            .collect();
        let requires: Vec<String> = i.require.iter().map(|c| condition(tool, c)).collect();
        let lost = match i.on_lost {
            None => "nothing is sent".to_owned(),
            Some(c) => {
                let value = c.value().map(|v| format!(" {}", number(v)));
                let after = match i.on_lost_delay_ms {
                    0 => String::new(),
                    ms => format!(" after {ms} ms"),
                };
                format!(
                    "sends {}{}{after}",
                    command(d.kind(), c),
                    value.unwrap_or_default()
                )
            }
        };
        vec![
            (n + 1).to_string(),
            blocks.join(", "),
            requires.join("; "),
            line(&i.reason),
            lost,
            if i.overridable { "yes" } else { "no" }.to_owned(),
        ]
    };
    let rows: Vec<Vec<String>> = d.interlocks.iter().enumerate().map(row).collect();
    format!(
        "Its interlocks. All that one requires must hold, or it blocks.\n\n{}",
        table(
            &[
                "",
                "Blocks",
                "Requires",
                "Reason shown",
                "When lost",
                "Can be overridden"
            ],
            &rows
        )
    )
}

/// The interlocks of other devices that require something of this one, or
/// of a signal it owns.
fn named_by(tool: &Tool<'_>, n: usize) -> String {
    let mut out = String::new();
    for other in &tool.devices.devices {
        for (i, interlock) in other.interlocks.iter().enumerate() {
            let named = |c: &&Condition| match c {
                Condition::State { device, .. }
                | Condition::Position { device, .. }
                | Condition::Threshold { device, .. } => *device == n,
                Condition::Signal { signal, .. } => tool.devices.owner(*signal) == Some(n),
            };
            let requires: Vec<String> = interlock
                .require
                .iter()
                .filter(named)
                .map(|c| condition(tool, c))
                .collect();
            if !requires.is_empty() {
                out.push_str(&format!(
                    "- {}, interlock {}: {}\n",
                    link(other),
                    i + 1,
                    requires.join("; ")
                ));
            }
        }
    }
    if out.is_empty() {
        return out;
    }
    format!("Named by the interlocks of:\n\n{out}")
}

/// What one behavior does with one device, each thing once, in order.
#[derive(Default)]
struct Use {
    commands: Vec<String>,
    conditions: Vec<String>,
    records: Vec<String>,
}

impl Use {
    fn add(to: &mut Vec<String>, what: String) {
        if !to.contains(&what) {
            to.push(what);
        }
    }

    fn row(self, name: String) -> Option<Vec<String>> {
        let cells = [self.commands, self.conditions, self.records];
        if cells.iter().all(Vec::is_empty) {
            return None;
        }
        Some(
            std::iter::once(name)
                .chain(cells.iter().map(|c| c.join("; ")))
                .collect(),
        )
    }
}

/// One device, as a behavior file of `owner` names it.
struct Named<'a> {
    tool: &'a Tool<'a>,
    n: usize,
    owner: &'a str,
}

impl Named<'_> {
    fn device(&self) -> &ResolvedDevice {
        &self.tool.devices.devices[self.n]
    }

    /// By its name in the owner's own system, or by its full name.
    fn is(&self, name: &str) -> bool {
        let d = self.device();
        name == d.full_name() || (name == d.name && d.system.as_deref() == Some(self.owner))
    }

    fn owns(&self, signal: &str) -> bool {
        let signal = self.tool.bus.signal(signal);
        signal.is_some_and(|s| self.tool.devices.owner(s) == Some(self.n))
    }

    fn node(&self, node: &NodeDef, when: &str, of: &mut Use) {
        for c in node.commands.iter().flatten() {
            if c.device.as_deref().is_some_and(|d| self.is(d)) {
                Use::add(&mut of.commands, format!("{when}{}", self.command(c)));
            }
        }
        for c in node.conditions.iter().chain(&node.while_).flatten() {
            if let Some(text) = self.condition(c) {
                Use::add(&mut of.conditions, format!("{when}{text}"));
            }
        }
        for child in node.children.iter().flatten() {
            self.node(child, when, of);
        }
        for child in [&node.child, &node.on_hold].into_iter().flatten() {
            self.node(child, when, of);
        }
    }

    fn command(&self, c: &CommandDef) -> String {
        let mut out = code(c.command.as_deref().unwrap_or_default());
        if let Some(v) = &c.value {
            out.push_str(&format!(" {}", self.value(v)));
        }
        if let Some(state) = &c.until {
            out.push_str(&format!(" until {}", code(state)));
        }
        out
    }

    fn condition(&self, c: &ConditionDef) -> Option<String> {
        if let Some(signal) = c.signal.as_deref().filter(|s| self.owns(s)) {
            let on = if c.on == Some(false) { "off" } else { "on" };
            return Some(format!("{} {on}", code(signal)));
        }
        if !self.is(c.device.as_deref()?) {
            return None;
        }
        if let Some(state) = &c.state {
            return Some(code(state));
        }
        let ends: Vec<String> = [("above", c.limits().0), ("below", c.limits().1)]
            .into_iter()
            .filter_map(|(word, v)| Some(format!("{word} {}", self.value(v?))))
            .collect();
        Some(ends.join(" and "))
    }

    /// A number in the device's unit, or what stands in its place.
    fn value(&self, v: &Number<f64>) -> String {
        match v {
            Number::Value(v) => match self.device().unit() {
                Some(unit) if !unit.is_empty() => format!("{v} {unit}"),
                _ => v.to_string(),
            },
            Number::Param { param } => format!("recipe {}", code(param)),
            Number::Setting { setting } => format!("setting {}", code(setting)),
        }
    }

    fn behavior(&self, b: &BehaviorDef) -> Use {
        let mut of = Use::default();
        self.node(&b.root, "", &mut of);
        if let Some(node) = &b.on_abort {
            self.node(node, "on abort: ", &mut of);
        }
        // `device.reading`, the device by either name.
        let reading = |variable: &str| {
            let (device, reading) = variable.rsplit_once('.')?;
            self.is(device).then(|| code(reading))
        };
        for entry in b.log.iter().flat_map(|l| &l.entries) {
            if let Some(reading) = reading(&entry.variable) {
                Use::add(&mut of.records, reading);
            }
        }
        for result in &b.results {
            if let Some(reading) = reading(&result.variable) {
                let what = format!("result {} from {reading}", code(&result.name));
                Use::add(&mut of.records, what);
            }
        }
        of
    }
}

/// The behaviors that command the device, wait for it, or record it.
fn used_by(tool: &Tool<'_>, n: usize) -> String {
    let mut rows = Vec::new();
    for owner in &tool.behaviors.owners {
        let named = Named {
            tool,
            n,
            owner: &owner.name,
        };
        for b in &owner.behaviors {
            let name = format!("{}.{}", owner.name, b.name);
            let name = match &b.title {
                Some(title) => format!("{} ({})", line(title), code(&name)),
                None => code(&name),
            };
            rows.extend(named.behavior(&b.def).row(name));
        }
        if let Some(node) = &owner.on_abort {
            let mut of = Use::default();
            named.node(node, "", &mut of);
            rows.extend(of.row(format!(
                "On abort of any in {} without its own",
                codes([owner.name.as_str()])
            )));
        }
    }
    if rows.is_empty() {
        return String::new();
    }
    format!(
        "In the behaviors:\n\n{}",
        table(
            &["Behavior", "Commands", "Waits for or checks", "Records"],
            &rows
        )
    )
}

/// The index, `docs/devices/README.md`: every kind and every tool sheet.
/// A tool is its name, title, folder, and its number of devices.
pub fn index(kinds: &[(DeviceKind, &str)], tools: &[(String, String, String, usize)]) -> String {
    let kinds: Vec<Vec<String>> = kinds
        .iter()
        .map(|(kind, summary)| {
            let summary = line(summary);
            // Its first sentence.
            let first = summary
                .split_once(". ")
                .map(|(first, _)| format!("{first}."));
            vec![
                format!("[{}]({}.md)", title(*kind), kind.word()),
                code(kind.word()),
                first.unwrap_or(summary),
            ]
        })
        .collect();
    let tools: Vec<Vec<String>> = tools
        .iter()
        .map(|(name, title, folder, devices)| {
            vec![
                format!("[{}](../tools/{name}.md)", line(title)),
                format!("[{folder}](../../{folder})"),
                devices.to_string(),
            ]
        })
        .collect();
    format!(
        "<!-- Built by `cargo xtask device-docs`. Do not edit it. -->\n\n# Device documents\n\n\
         How each kind of device works, how it is meant to work, and what it takes for granted.\n\
         They describe equipment protection and process correctness, not safety functions.\n\n{}\n\
         ## Tools\n\nThe devices of each tool folder in the repository, with their settings, \
         signals, and\ninterlocks, and the behaviors that use them.\n\n{}",
        table(&["Kind", "In a device file", "What it is"], &kinds),
        table(&["Tool", "Folder", "Devices"], &tools)
    )
}

#[cfg(test)]
mod tests {
    use vc_config::{BehaviorSource, Catalogue, resolve, resolve_behaviors, resolve_devices};

    use super::*;

    /// The sheet of a built-in tool, with each of its device and behavior
    /// files changed by `edit`.
    fn sheet(name: &str, folder: Option<&str>, edit: impl Fn(&str) -> String) -> String {
        let tool = vc_config::built_in_tool(name).unwrap();
        let def = tool.def().unwrap();
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bus", tool.file(&def.bus).unwrap(), &catalogue).unwrap();
        let text = edit(tool.file(&def.devices).unwrap());
        let devices = resolve_devices("devices", &text, &bus).unwrap();
        let files: Vec<(&str, String)> = tool
            .files_in("behaviors")
            .into_iter()
            .map(|(file, text)| (file, edit(text)))
            .collect();
        let sources: Vec<BehaviorSource<'_>> = files
            .iter()
            .map(|(file, text)| BehaviorSource {
                owner: file.strip_suffix(".json").unwrap(),
                file,
                text,
            })
            .collect();
        let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
        tool_sheet(&Tool {
            def: &def,
            folder,
            bus: &bus,
            devices: &devices,
            device_text: &text,
            behaviors: &behaviors,
        })
        .unwrap()
    }

    /// The bench heater's, which is not a built-in tool, with its bus file
    /// changed by `edit`.
    fn heater(edit: impl Fn(&str) -> String) -> String {
        let def = ToolDef {
            name: "bench-heater".to_owned(),
            title: "Bench: heater".to_owned(),
            bus: "bus.toml".to_owned(),
            devices: "devices.toml".to_owned(),
            catalog: Vec::new(),
        };
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bus", &edit(vc_config::BENCH_HEATER_CONFIG), &catalogue).unwrap();
        let text = vc_config::BENCH_HEATER_DEVICES;
        tool_sheet(&Tool {
            def: &def,
            folder: Some("tools/bench/heater"),
            bus: &bus,
            devices: &resolve_devices("devices", text, &bus).unwrap(),
            device_text: text,
            behaviors: &ResolvedBehaviors::default(),
        })
        .unwrap()
    }

    fn rie() -> String {
        sheet("rie", Some("tools/rie"), str::to_owned)
    }

    /// The part of a sheet about one device.
    fn part<'s>(sheet: &'s str, device: &str) -> &'s str {
        let from = sheet.find(&format!("### `{device}`\n")).unwrap();
        let rest = &sheet[from + 4..];
        rest.find("\n##").map_or(rest, |to| &rest[..to])
    }

    fn has(text: &str, lines: &[&str]) {
        for line in lines {
            assert!(text.contains(line), "{line}\n---\n{text}");
        }
    }

    #[test]
    fn a_valve_with_its_interlock_and_what_names_it() {
        let sheet = rie();
        has(
            part(&sheet, "chamber.v_rough"),
            &[
                "| `output` | digital output | `do.ch1` | EL2008 at position 1, `ch1` |  |\n",
                "| `open_timeout_ms` | 2000 |\n",
                "| `input_filter_ms` | 50 (default) |\n",
                "| 1 | `valve.open` | [`chamber.v_fore`](#chamberv_fore) is `closed` | foreline valve must \
                 be closed | nothing is sent | yes |\n",
                "- [`chamber.v_fore`](#chamberv_fore), interlock 1: ",
                "| Pump down (`chamber.pump_down`) | `valve.open` until `open`; `valve.close` until \
                 `closed` |  |  |\n",
            ],
        );
    }

    #[test]
    fn scales_ranges_trips_and_what_a_behavior_waits_for_or_records() {
        let sheet = rie();
        has(
            part(&sheet, "chamber.mfc_ar"),
            &[
                "`ao.ar_setpoint` | EL4002 at position 4, `ch1.value` | 0 to 200 sccm for raw 0 to 32767 |\n",
                "`mfc.set_flow` takes 0 to 200 sccm.\n",
                "| 1 | `mfc.set_flow` above zero | ",
                " | sends `mfc.set_flow` 0 | yes |\n",
                "`mfc.set_flow` recipe `ar_flow`",
                "on abort: `mfc.set_flow` 0 sccm until `idle` | `controlling` | `setpoint`; `flow` |\n",
            ],
        );
        has(
            part(&sheet, "chamber.g_chamber"),
            &[
                "below setting `crossover_pressure` | `pressure` |\n",
                "result `leak_rate` from `pressure`",
            ],
        );
        has(
            part(&sheet, "chamber.v_gate"),
            &["`di_rf.arm_home` is on | robot arm must be home | nothing is sent | no |\n"],
        );
        // What the next step of a vent rests on.
        has(
            part(&sheet, "chamber.tmp"),
            &["| Vent (`chamber.vent`) | `turbo.stop` until `stopped` |  |  |\n"],
        );
    }

    #[test]
    fn what_is_left_out_is_said_or_has_the_other_key_in_its_place() {
        let sheet = rie();
        let valve = part(&sheet, "chamber.v_o2");
        has(
            valve,
            &[
                "| `open_input` | digital input | not wired |",
                "| `open_travel_ms` | 250 |",
            ],
        );
        assert!(!valve.contains("open_timeout_ms"));
        let rf = part(&sheet, "chamber.rf");
        has(
            rf,
            &[
                "| `active_low` | not given |",
                "| `regulation_load_level` | `\"on\"` (default) |",
            ],
        );
        // A key that applies only with another is not listed without it.
        let fixed = self::sheet("rie", None, |text| {
            text.replace(
                "regulation = \"selectable\"\nregulation_output = \"do.ch7\"\n",
                "",
            )
        });
        let rf = part(&fixed, "chamber.rf");
        has(
            rf,
            &[
                "| `regulation` | `\"forward\"` (default) |",
                "| `regulation_output` | digital output | not wired |",
            ],
        );
        assert!(!rf.contains("regulation_load_level"));
    }

    /// A system's own `on_abort` stands for each behavior without one.
    #[test]
    fn what_a_whole_system_does_on_abort() {
        let on_abort = "\"on_abort\": { \"kind\": \"command\", \"commands\": [ { \"device\": \
                        \"v_h2\", \"command\": \"valve.close\", \"until\": \"closed\" } ] },";
        let states = "\"states\": [\"vented\", \"pumping_down\", \"high_vacuum\"";
        let sheet = sheet("rie", Some("tools/rie"), |text| {
            text.replace(states, &format!("{on_abort} {states}"))
        });
        has(
            part(&sheet, "chamber.v_h2"),
            &[
                "| On abort of any in `chamber` without its own | `valve.close` until `closed` |  |  |\n",
            ],
        );
    }

    /// Two systems with devices of the same name stay apart, and every link
    /// within a sheet leads to a heading.
    #[test]
    fn a_device_is_known_by_its_system() {
        for (name, folder) in [
            ("rie", "tools/rie"),
            ("evaporator", "tools/evaporator"),
            ("test-two-systems", "tools/test-two-systems"),
        ] {
            let sheet = sheet(name, Some(folder), str::to_owned);
            let heads: Vec<String> = sheet
                .lines()
                .filter_map(|l| l.strip_prefix("### `"))
                .map(|l| l.trim_end_matches('`').replace('.', ""))
                .collect();
            let mut once = heads.clone();
            once.sort();
            once.dedup();
            assert_eq!(once.len(), heads.len());
            let links: Vec<&str> = sheet
                .split("](#")
                .skip(1)
                .filter_map(|l| l.split(')').next())
                .collect();
            assert!(!links.is_empty());
            for link in links {
                assert!(heads.iter().any(|h| h == link), "{name}: {link}");
            }
        }
        let sheet = rie();
        let lock = part(&sheet, "loadlock.v_vent");
        assert!(
            lock.contains("(`loadlock.") && !lock.contains("(`chamber."),
            "{lock}"
        );
    }

    /// Goal 17 step 17.12.
    #[test]
    fn a_serial_port_has_its_line_and_each_instruments_registers() {
        let sheet = heater(str::to_owned);
        has(
            &sheet,
            &[
                "## Serial port `com`\n\nEL6021 at position 6, Modbus RTU.",
                "| Baud rate | 9600 |\n| Data frame | 8E1 |\n| Duplex | half |\n| Waits for an answer | 200 ms |",
            ],
        );
        let e5cc = part(&sheet, "e5cc");
        has(
            e5cc,
            &[
                "(`E5CC`), at address 1.",
                "| `decimals` | 1 |",
                "It is lost after 1000 ms",
                "comes back: `0x0001` to register `0x0000`, then `0x0401` to register \
                 `0x0000`.",
                "| `e5cc.run` | digital output | `0x0000` | written on a change and every 5000 ms, \
                 `0x0100` for on and `0x0101` for off |  | \
                 [`heater.tc_heater`](#heatertc_heater), `run_output` |",
                "| `e5cc.pv` | analog input | `0x2000` | read every 100 ms | 0 to 1 °C for raw 0 to \
                 10 | [`heater.tc_heater`](#heatertc_heater), `temperature` |",
                "| `e5cc.status.alarm_1` | digital input | `0x2001` bit 12 | read every 100 ms |  |  |",
            ],
        );
        assert!(!rie().contains("Serial port"));
    }

    #[test]
    fn each_instrument_on_a_line_has_its_own_part() {
        let second = "\n[[instrument]]\nname = \"lid\"\nport = \"com\"\naddress = 2\n\
                      type = \"E5CC\"\nstale_ms = 2500\nparam = { decimals = 0 }\n";
        let sheet = heater(|bus| format!("{bus}{second}"));
        assert_eq!(sheet.matches("## Serial port").count(), 1);
        let lid = part(&sheet, "lid");
        has(
            lid,
            &["at address 2.", "| `decimals` | 0 |", "after 2500 ms"],
        );
        assert!(!lid.contains("heater.tc_heater"));
        has(part(&sheet, "e5cc"), &["at address 1."]);
    }

    /// A folder elsewhere is not named, and nothing links into the
    /// repository.
    #[test]
    fn a_tool_from_elsewhere_has_no_links_out() {
        let sheet = sheet("rie", None, str::to_owned);
        assert!(!sheet.contains("](../") && !sheet.contains("tools/rie"));
        has(
            &sheet,
            &["| Device file | `devices.toml` |", "Valve (`valve`)."],
        );
    }

    #[test]
    fn the_index_has_the_first_sentence_of_a_kind() {
        let tools = [(
            "rie".to_owned(),
            "RIE".to_owned(),
            "tools/rie".to_owned(),
            18,
        )];
        let text = index(&[(DeviceKind::Gauge, "A gauge. It reads.")], &tools);
        has(
            &text,
            &[
                "| [Gauge](gauge.md) | `gauge` | A gauge. |\n",
                "| [RIE](../tools/rie.md) | [tools/rie](../../tools/rie) | 18 |\n",
            ],
        );
    }
}
