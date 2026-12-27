//! The scenario file of a kind, `docs/devices/<kind>.scenarios.toml`
//! (Goal 16, D168): named lists of inputs and commands at given times, in
//! the words of a device file and of the command registry.

use serde::Deserialize;
use toml::{Table, Value};
use vc_api::{DeviceCommand, DeviceKind};
use vc_config::{
    Catalogue, DeviceKey, DeviceSpec, Direction, KeyDefault, KeyNeed, KeyType, KeyWhen, RawType,
    ResolvedBus, ResolvedSignal, Scale, SignalKind, device_keys, resolve_devices,
};

/// The runner's cycle, in ms of bus time.
pub const CYCLE_MS: u64 = 10;

/// Where a kind's scenario file is in the repository.
pub fn scenarios_path(kind: DeviceKind) -> String {
    format!("docs/devices/{}.scenarios.toml", kind.word())
}

/// The input signals a device has, digital or analog. A list of digital ones,
/// as an indexer's pocket sensors, is one input here: the number they read,
/// the first the lowest bit.
pub(crate) type Wired = Vec<(&'static str, SignalKind)>;

/// A scenario checked against its kind, ready to run.
#[derive(Clone, Debug)]
pub struct Scenario {
    pub name: String,
    pub title: String,
    /// The device's keys, the file's with this scenario's over them.
    pub(crate) keys: Table,
    /// The keys this scenario changes; `false` for one it takes away.
    pub changes: Vec<(String, String)>,
    pub(crate) spec: DeviceSpec,
    pub(crate) inputs: Wired,
    /// In order of time.
    pub(crate) steps: Vec<Step>,
    pub(crate) until_ms: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct Step {
    pub at_ms: u64,
    pub inputs: Vec<Input>,
    pub action: Option<Action>,
}

/// One change of what the device is given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Input {
    Digital(&'static str, bool),
    Analog(&'static str, f32),
    /// What the terminals say of the inputs.
    Valid(bool),
    BusLost(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    Command(DeviceCommand),
    AllOff,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    device: Table,
    #[serde(default)]
    scenario: Vec<RawScenario>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawScenario {
    name: String,
    title: String,
    #[serde(default)]
    device: Table,
    steps: Vec<RawStep>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStep {
    at_ms: Option<u64>,
    until_ms: Option<u64>,
    #[serde(default)]
    input: Table,
    command: Option<String>,
    value: Option<Value>,
}

/// Parse and check the scenarios of `kind`. A problem names the scenario.
pub fn parse_scenarios(kind: DeviceKind, text: &str) -> Result<Vec<Scenario>, String> {
    let raw: RawFile = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut out: Vec<Scenario> = Vec::new();
    for s in raw.scenario {
        let bad = |problem: String| format!("scenario `{}`: {problem}", s.name);
        let named = !s.name.is_empty()
            && s.name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !named {
            return Err(bad("a name is lower-case letters, digits, and `_`".into()));
        }
        if out.iter().any(|o| o.name == s.name) {
            return Err(bad("the name is used twice".into()));
        }
        if s.title.trim().is_empty() {
            return Err(bad("key `title`: must say what happens".into()));
        }
        let mut keys = raw.device.clone();
        keys.extend(s.device.clone());
        // `false` takes away a key the file gives. A signal keeps it: that
        // says it is not wired.
        for key in device_keys(kind) {
            let taken = keys.get(key.name) == Some(&Value::Boolean(false));
            if taken && !matches!(key.ty, KeyType::Signal(..) | KeyType::Signals(..)) {
                keys.remove(key.name);
            }
        }
        let (spec, inputs) = resolve(kind, &keys).map_err(bad)?;
        let (steps, until_ms) = steps(kind, &inputs, &s.steps).map_err(bad)?;
        out.push(Scenario {
            changes: s
                .device
                .iter()
                .map(|(k, v)| (k.clone(), v.to_string()))
                .collect(),
            name: s.name,
            title: s.title,
            keys,
            spec,
            inputs,
            steps,
            until_ms,
        });
    }
    Ok(out)
}

impl Scenario {
    /// The same scenario on a device whose `on_fault` is `word`.
    pub(crate) fn with_on_fault(&self, kind: DeviceKind, word: &str) -> Result<Self, String> {
        let mut keys = self.keys.clone();
        keys.insert("on_fault".into(), Value::String(word.into()));
        let (spec, inputs) = resolve(kind, &keys)?;
        Ok(Scenario {
            keys,
            spec,
            inputs,
            ..self.clone()
        })
    }

    /// The word of its `on_fault`, given or the default.
    pub(crate) fn on_fault(&self, kind: DeviceKind) -> Option<String> {
        let key = device_keys(kind).iter().find(|k| k.name == "on_fault")?;
        word_of(key, &self.keys)
    }
}

/// The word a choice has in `keys`, given or the default.
fn word_of(key: &DeviceKey, keys: &Table) -> Option<String> {
    match (keys.get(key.name), key.need) {
        (Some(v), _) => v.as_str().map(str::to_owned),
        (None, KeyNeed::Default(KeyDefault::Word(word))) => Some(word.to_owned()),
        (None, _) => None,
    }
}

/// A signal of the made-up bus.
fn signal(
    name: String,
    direction: Direction,
    kind: SignalKind,
    scale: Option<Scale>,
) -> ResolvedSignal {
    ResolvedSignal {
        name,
        slave: 0,
        instrument: None,
        direction,
        raw_type: match kind {
            SignalKind::Digital => RawType::Bool,
            SignalKind::Analog => RawType::I16,
        },
        scale,
        fault: Vec::new(),
        max_toggle_hz: None,
        safe: 0,
    }
}

/// The device's configuration and input signals, by the code that loads a
/// device file, on a bus made up of just its signals. A required signal is
/// wired by itself, one of a pair unless the other key is given, and an
/// optional one when the scenario says `<key> = true`.
fn resolve(kind: DeviceKind, keys: &Table) -> Result<(DeviceSpec, Wired), String> {
    let table = device_keys(kind);
    let mut device = keys.clone();
    let mut signals = Vec::new();
    let mut inputs = Vec::new();
    let is = |name: &str, word: &str| {
        let key = table.iter().find(|k| k.name == name);
        key.and_then(|k| word_of(k, keys)).as_deref() == Some(word)
    };
    for key in table {
        if let KeyType::Signals(direction, signal_kind) = key.ty {
            let count = keys.get(key.name).and_then(Value::as_integer);
            let Some(count) = count.and_then(|n| u8::try_from(n).ok()) else {
                let name = key.name;
                return Err(format!(
                    "key `{name}`: give how many there are, as a number"
                ));
            };
            let names: Vec<String> = (1..=count).map(|n| format!("s.{}.{n}", key.name)).collect();
            signals.extend(
                names
                    .iter()
                    .map(|name| signal(name.clone(), direction, signal_kind, None)),
            );
            let names = names.into_iter().map(Value::String).collect();
            device.insert(key.name.into(), Value::Array(names));
            if direction == Direction::Input {
                inputs.push((key.name, SignalKind::Analog));
            }
            continue;
        }
        let KeyType::Signal(direction, signal_kind) = key.ty else {
            continue;
        };
        let asked = match keys.get(key.name) {
            None => None,
            Some(Value::Boolean(b)) => Some(*b),
            Some(_) => {
                return Err(format!(
                    "key `{}`: a scenario names no signal; use true or false",
                    key.name
                ));
            }
        };
        device.remove(key.name);
        let applies = match key.when {
            None => true,
            Some(KeyWhen::Given(other)) => keys.contains_key(other),
            Some(KeyWhen::Is(other, word)) => is(other, word),
        };
        let wired = applies
            && match key.need {
                KeyNeed::Required => true,
                KeyNeed::Or(other) => !keys.contains_key(other),
                KeyNeed::Optional | KeyNeed::Default(_) => false,
            };
        if !asked.unwrap_or(wired) {
            continue;
        }
        device.insert(key.name.into(), Value::String(format!("s.{}", key.name)));
        // A log gauge takes volts, and so does a sensor with a curve; every
        // other scale is left out, so a value in a scenario is in the
        // device's unit.
        let through_curve = key.name == "temperature" && keys.contains_key("curve");
        let volts = (is("conversion", "log") || through_curve).then(|| Scale {
            raw: [0, 1],
            eng: [0.0, 1.0],
            unit: "V".into(),
        });
        // A drive takes its highest speed from its output's scale: 60 turns
        // a minute here.
        let rpm = (key.name == "speed").then(|| Scale {
            raw: [0, 60],
            eng: [0.0, 60.0],
            unit: "rpm".into(),
        });
        let name = format!("s.{}", key.name);
        signals.push(signal(name, direction, signal_kind, volts.or(rpm)));
        if direction == Direction::Input {
            inputs.push((key.name, signal_kind));
        }
    }
    for name in ["name", "system", "type", "interlock"] {
        if device.contains_key(name) {
            return Err(format!("key `{name}`: not given in a scenario file"));
        }
    }
    device.insert("name".into(), Value::String(kind.word().into()));
    device.insert("type".into(), Value::String(kind.word().into()));
    let mut file = Table::new();
    file.insert("device".into(), Value::Array(vec![Value::Table(device)]));
    let catalogue = Catalogue::builtin().map_err(|e| e.to_string())?;
    let bus = ResolvedBus {
        curves: catalogue.curves().cloned().collect(),
        cycle_ms: CYCLE_MS as u32,
        slaves: Vec::new(),
        signals,
        ports: Vec::new(),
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
    let resolved =
        resolve_devices("[device]", &file.to_string(), &bus).map_err(|e| e.to_string())?;
    let device = resolved.devices.into_iter().next();
    Ok((device.ok_or("no device")?.spec, inputs))
}

fn steps(
    kind: DeviceKind,
    inputs: &[(&'static str, SignalKind)],
    raw: &[RawStep],
) -> Result<(Vec<Step>, u64), String> {
    let mut out: Vec<Step> = Vec::new();
    let mut until = None;
    let mut last = 0;
    for (n, step) in raw.iter().enumerate() {
        let bad = |problem: String| format!("step {}: {problem}", n + 1);
        if until.is_some() {
            return Err(bad(
                "`until_ms` ends the scenario; nothing follows it".into()
            ));
        }
        let at = match (step.at_ms, step.until_ms) {
            (Some(at), None) | (None, Some(at)) => at,
            _ => return Err(bad("give one of `at_ms` and `until_ms`".into())),
        };
        if at % CYCLE_MS != 0 {
            return Err(bad(format!("{at} ms is not a multiple of {CYCLE_MS}")));
        }
        if at < last {
            return Err(bad(format!("{at} ms is before the step above it")));
        }
        last = at;
        let changes = step
            .input
            .iter()
            .map(|(name, value)| input(inputs, name, value))
            .collect::<Result<Vec<_>, _>>()
            .map_err(bad)?;
        let action = action(kind, step).map_err(bad)?;
        let nothing = changes.is_empty() && action.is_none();
        if step.until_ms.is_some() {
            if !nothing {
                return Err(bad("`until_ms` takes no input or command".into()));
            }
            until = Some(at);
            continue;
        }
        if nothing {
            return Err(bad("gives no `input` and no `command`".into()));
        }
        match out.last_mut().filter(|s| s.at_ms == at) {
            Some(same) => {
                if same.action.is_some() && action.is_some() {
                    return Err(bad(format!("a second command at {at} ms")));
                }
                same.action = same.action.or(action);
                same.inputs.extend(changes);
            }
            None => out.push(Step {
                at_ms: at,
                inputs: changes,
                action,
            }),
        }
    }
    let until = until.ok_or("the last step must be `until_ms`, when the scenario ends")?;
    Ok((out, until))
}

fn input(
    inputs: &[(&'static str, SignalKind)],
    name: &str,
    value: &Value,
) -> Result<Input, String> {
    let on = || {
        value
            .as_bool()
            .ok_or_else(|| format!("input `{name}`: must be true or false"))
    };
    match name {
        "valid" => return Ok(Input::Valid(on()?)),
        "bus_lost" => return Ok(Input::BusLost(on()?)),
        _ => {}
    }
    let Some((role, kind)) = inputs.iter().find(|(role, _)| *role == name) else {
        let mut roles: Vec<&str> = inputs.iter().map(|(role, _)| *role).collect();
        roles.extend(["valid", "bus_lost"]);
        return Err(format!(
            "there is no input `{name}`; this device has {}",
            roles.join(", ")
        ));
    };
    match kind {
        SignalKind::Digital => Ok(Input::Digital(role, on()?)),
        SignalKind::Analog => number(value)
            .map(|v| Input::Analog(role, v))
            .ok_or_else(|| format!("input `{name}`: must be a number")),
    }
}

fn number(value: &Value) -> Option<f32> {
    match value {
        Value::Float(v) => Some(*v as f32),
        Value::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

fn action(kind: DeviceKind, step: &RawStep) -> Result<Option<Action>, String> {
    let Some(id) = step.command.as_deref() else {
        return match step.value {
            Some(_) => Err("`value` without a `command`".into()),
            None => Ok(None),
        };
    };
    if id == vc_api::CommandId::ALL_OFF.as_str() {
        return match step.value {
            Some(_) => Err("`all_off` takes no `value`".into()),
            None => Ok(Some(Action::AllOff)),
        };
    }
    let command = kind
        .command_with_id(id)
        .ok_or_else(|| format!("`{id}` is not a command of type `{}`", kind.word()))?;
    match (command.value(), &step.value) {
        (None, None) => Ok(Some(Action::Command(command))),
        (None, Some(_)) => Err(format!("`{id}` takes no `value`")),
        (Some(_), None) => Err(format!("`{id}` needs a `value`")),
        (Some(_), Some(value)) => number(value)
            .map(|v| Some(Action::Command(command.with_value(v))))
            .ok_or_else(|| "`value` must be a number".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE: &str = "[device]\nfull_scale = 200\ntolerance_pct = 2\nsettle_ms = 1000\n\
                          settle_timeout_ms = 5000\ndeviation_ms = 2000\n";

    fn mfc(steps: &str) -> Result<Vec<Scenario>, String> {
        parse_scenarios(
            DeviceKind::Mfc,
            &format!("{DEVICE}[[scenario]]\nname = \"a\"\ntitle = \"A\"\nsteps = [{steps}]\n"),
        )
    }

    #[test]
    fn steps_at_one_time_are_one_cycle() {
        let s = mfc("{ at_ms = 100, command = \"mfc.set_flow\", value = 50 }, \
             { at_ms = 100, input = { flow = 1.5, valid = false } }, { until_ms = 200 }")
        .unwrap();
        assert_eq!(s[0].steps.len(), 1);
        assert_eq!(
            s[0].steps[0].action,
            Some(Action::Command(DeviceCommand::SetFlow(50.0)))
        );
        assert_eq!(
            s[0].steps[0].inputs,
            [Input::Analog("flow", 1.5), Input::Valid(false)]
        );
        assert_eq!(s[0].until_ms, 200);
    }

    /// A valve with a travel time in place of its open switch: the time-out
    /// that went with the switch has to go too.
    #[test]
    fn a_scenario_takes_a_key_away() {
        let valve = |device: &str| {
            parse_scenarios(
                DeviceKind::Valve,
                &format!(
                    "[device]\nnormally = \"closed\"\nopen_timeout_ms = 1000\n\
                     close_timeout_ms = 1000\non_fault = \"off\"\n[[scenario]]\nname = \"a\"\n\
                     title = \"A\"\ndevice = {{ {device} }}\nsteps = [{{ until_ms = 100 }}]\n"
                ),
            )
        };
        let wired = |s: &[Scenario]| -> Vec<&str> { s[0].inputs.iter().map(|i| i.0).collect() };
        assert_eq!(wired(&valve("").unwrap()), ["open_input", "closed_input"]);
        let why = valve("open_travel_ms = 500").unwrap_err();
        assert!(why.contains("open_timeout_ms"), "{why}");
        let travel = valve("open_travel_ms = 500, open_timeout_ms = false").unwrap();
        assert_eq!(wired(&travel), ["closed_input"]);
    }

    #[test]
    fn a_bad_step_says_what_is_wrong() {
        for (steps, says) in [
            ("{ at_ms = 0, input = { flux = 1 } }", "no input `flux`"),
            ("{ at_ms = 0, input = { flow = true } }", "must be a number"),
            ("{ at_ms = 0, input = { valid = 1 } }", "true or false"),
            (
                "{ at_ms = 0, command = \"valve.open\" }",
                "`valve.open` is not",
            ),
            (
                "{ at_ms = 0, command = \"mfc.set_flow\" }",
                "needs a `value`",
            ),
            (
                "{ at_ms = 0, command = \"mfc.reset\", value = 1 }",
                "takes no",
            ),
            (
                "{ at_ms = 0, command = \"all_off\", value = 1 }",
                "takes no",
            ),
            ("{ at_ms = 0, value = 1 }", "without a `command`"),
            ("{ at_ms = 5, command = \"all_off\" }", "multiple of 10"),
            ("{ at_ms = 0 }", "gives no"),
            ("{ command = \"all_off\" }", "one of `at_ms`"),
            ("{ at_ms = 0, command = \"all_off\" }", "last step"),
            (
                "{ at_ms = 0, command = \"all_off\" }, { at_ms = 0, command = \"mfc.reset\" }",
                "second command",
            ),
            (
                "{ at_ms = 20, command = \"all_off\" }, { at_ms = 10, command = \"all_off\" }",
                "before the step above",
            ),
            (
                "{ until_ms = 20 }, { at_ms = 30, command = \"all_off\" }",
                "nothing follows",
            ),
            ("{ at_ms = 0, colour = 1 }", "colour"),
        ] {
            let p = mfc(steps).unwrap_err();
            assert!(p.contains(says), "{steps}: {p}");
        }
    }

    /// A key or a value is refused as a device file's is.
    #[test]
    fn the_device_is_checked_as_a_device_files_is() {
        let with = |from: &str, to: &str| {
            let text = format!(
                "{}[[scenario]]\nname = \"a\"\ntitle = \"A\"\nsteps = [{{ until_ms = 0 }}]\n",
                DEVICE.replace(from, to)
            );
            parse_scenarios(DeviceKind::Mfc, &text).unwrap_err()
        };
        for (from, to, says) in [
            ("settle_ms = 1000", "", "key `settle_ms`: missing"),
            ("= 200\n", "= -1\n", "key `full_scale`: must be"),
            (
                "[device]",
                "[device]\nnormally = \"open\"",
                "key `normally`",
            ),
            ("[device]", "[device]\non_fault = \"on\"", "`on` is not"),
            (
                "[device]",
                "[device]\nflow = \"ai.flow\"",
                "names no signal",
            ),
            ("[device]", "[device]\ntype = \"mfc\"", "key `type`"),
            ("[device]", "[device]\ncolour = 1", "colour"),
        ] {
            let p = with(from, to);
            assert!(p.contains("scenario `a`") && p.contains(says), "{p}");
        }
    }

    /// The signals of the other kinds are wired by the same rules, so a
    /// kind needs no code here.
    #[test]
    fn signals_are_wired_by_the_key_table() {
        let inputs = |kind, keys: &str| {
            let keys: Table = keys.parse().unwrap();
            let (_, inputs) = resolve(kind, &keys).unwrap();
            inputs.into_iter().map(|(n, _)| n).collect::<Vec<_>>()
        };
        let valve = "normally = \"closed\"\non_fault = \"off\"\nclose_travel_ms = 300\n\
                     open_timeout_ms = 1000";
        assert_eq!(inputs(DeviceKind::Valve, valve), ["open_input"]);
        let turbo = "accel_timeout_ms = 1000\nrundown_ms = 1000";
        assert_eq!(inputs(DeviceKind::TurboPump, turbo), ["at_speed_input"]);
        assert_eq!(
            inputs(
                DeviceKind::TurboPump,
                &format!("{turbo}\naccelerating_input = true")
            ),
            ["at_speed_input", "accelerating_input"]
        );
        let gauge = "conversion = \"log\"\nvolts_per_decade = 1\noffset_v = 6\nmin = 0.1\nmax = 9";
        assert_eq!(inputs(DeviceKind::Gauge, gauge), ["input"]);
    }
}
