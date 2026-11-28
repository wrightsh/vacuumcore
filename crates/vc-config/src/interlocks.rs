//! Interlocks in the device file: `[[device.interlock]]` under the device
//! whose commands they block (Goal 6, D65 and D66).

use serde::Deserialize;
use vc_api::interlock::{MAX_CONDITIONS, MAX_INTERLOCKS};
use vc_api::{ConditionState, DeviceCommand, DeviceKind};

use crate::{Direction, ResolvedBus, SignalKind};

use crate::devices::{DeviceSpec, ResolvedDevice};

/// One interlock of a device: the commands it blocks, and the conditions
/// that must all hold for them to go through.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedInterlock {
    /// The device's own commands it blocks, each interlockable
    /// ([`DeviceKind::interlockable`]). A value command has a placeholder
    /// value; it blocks every value of its variant that is not zero.
    pub commands: Vec<DeviceCommand>,
    /// At least one; all must hold.
    pub require: Vec<Condition>,
    /// For the screen and the log: the file's `reason`, or one made from
    /// the conditions.
    pub reason: String,
    /// The device's override bypasses it (`override` in the file, default
    /// true).
    pub overridable: bool,
}

impl ResolvedInterlock {
    /// It blocks `command`, whatever its value.
    pub fn blocks(&self, command: DeviceCommand) -> bool {
        let variant = std::mem::discriminant(&command);
        self.commands
            .iter()
            .any(|c| std::mem::discriminant(c) == variant)
    }
}

/// What must hold. Device indices are into
/// [`ResolvedDevices::devices`](crate::ResolvedDevices), signals into
/// [`ResolvedBus::signals`].
#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    /// The device is in this settled state.
    State {
        device: usize,
        state: ConditionState,
    },
    /// The gauge has a valid reading above `above` and below `below`, in
    /// its own unit. At least one is given, and `above < below` when both
    /// are.
    Pressure {
        device: usize,
        above: Option<f32>,
        below: Option<f32>,
    },
    /// The digital input is valid and reads `on`.
    Signal { signal: usize, on: bool },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawInterlock {
    commands: Option<Vec<String>>,
    require: Option<Vec<RawCondition>>,
    reason: Option<String>,
    #[serde(rename = "override")]
    overridable: Option<bool>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCondition {
    device: Option<String>,
    state: Option<String>,
    below: Option<f32>,
    above: Option<f32>,
    signal: Option<String>,
    on: Option<bool>,
}

/// The kind of device a spec describes.
pub(crate) fn kind_of(spec: &DeviceSpec) -> DeviceKind {
    match spec {
        DeviceSpec::TwoPosition { .. } => DeviceKind::TwoPosition,
        DeviceSpec::Valve { .. } => DeviceKind::Valve,
        DeviceSpec::Gauge { .. } => DeviceKind::Gauge,
        DeviceSpec::Mfc { .. } => DeviceKind::Mfc,
        DeviceSpec::TurboPump { .. } => DeviceKind::TurboPump,
        DeviceSpec::RfGenerator { .. } => DeviceKind::RfGenerator,
    }
}

/// Resolve the interlocks of device `index`, once every device in the file
/// is known, since a condition can name a device further down.
pub(crate) fn resolve(
    devices: &[ResolvedDevice],
    index: usize,
    raw: &[RawInterlock],
    bus: &ResolvedBus,
) -> Result<Vec<ResolvedInterlock>, String> {
    let device = &devices[index];
    let at = format!("device `{}`", device.full_name());
    let kind = kind_of(&device.spec);
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    if kind.commands().is_empty() {
        return Err(format!(
            "{at}, key `interlock`: this device has no commands to interlock"
        ));
    }
    if raw.len() > MAX_INTERLOCKS {
        return Err(format!(
            "{at}, key `interlock`: {} interlocks; a device can have at most {MAX_INTERLOCKS}",
            raw.len()
        ));
    }
    raw.iter()
        .enumerate()
        .map(|(n, r)| {
            let at = format!("{at}, interlock {}", n + 1);
            one(devices, index, kind, r, bus, &at)
        })
        .collect()
}

fn one(
    devices: &[ResolvedDevice],
    index: usize,
    kind: DeviceKind,
    raw: &RawInterlock,
    bus: &ResolvedBus,
    at: &str,
) -> Result<ResolvedInterlock, String> {
    let key = |k: &str, problem: String| format!("{at}, key `{k}`: {problem}");

    let names = raw
        .commands
        .as_deref()
        .ok_or_else(|| key("commands", "missing; name the commands it blocks".into()))?;
    if names.is_empty() {
        return Err(key("commands", "empty; name the commands it blocks".into()));
    }
    let mut commands: Vec<DeviceCommand> = Vec::new();
    for name in names {
        let command = kind.command_with_id(name).ok_or_else(|| {
            let problem = match vc_api::spec(name) {
                Some(_) => format!("`{name}` is not a command of this device"),
                None => format!("there is no command `{name}`"),
            };
            key("commands", problem)
        })?;
        if !kind.interlockable(command) {
            return Err(key(
                "commands",
                format!(
                    "`{name}` cannot be interlocked: it moves the device towards its safe \
                     state, or only clears a fault"
                ),
            ));
        }
        if commands
            .iter()
            .any(|c| std::mem::discriminant(c) == std::mem::discriminant(&command))
        {
            return Err(key("commands", format!("`{name}` is named twice")));
        }
        commands.push(command);
    }

    let conditions = raw.require.as_deref().ok_or_else(|| {
        key(
            "require",
            "missing; give the conditions that must hold".into(),
        )
    })?;
    if conditions.is_empty() {
        return Err(key(
            "require",
            "empty; give the conditions that must hold".into(),
        ));
    }
    if conditions.len() > MAX_CONDITIONS {
        return Err(key(
            "require",
            format!(
                "{} conditions; an interlock can have at most {MAX_CONDITIONS}",
                conditions.len()
            ),
        ));
    }
    let require = conditions
        .iter()
        .enumerate()
        .map(|(n, c)| {
            condition(
                devices,
                index,
                c,
                bus,
                &format!("{at}, condition {}", n + 1),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;

    let reason = match &raw.reason {
        Some(text) if text.trim().is_empty() => {
            return Err(key("reason", "empty; leave it out to have one made".into()));
        }
        Some(text) => text.clone(),
        None => made_reason(devices, bus, &require),
    };
    Ok(ResolvedInterlock {
        commands,
        require,
        reason,
        overridable: raw.overridable.unwrap_or(true),
    })
}

fn condition(
    devices: &[ResolvedDevice],
    index: usize,
    raw: &RawCondition,
    bus: &ResolvedBus,
    at: &str,
) -> Result<Condition, String> {
    let key = |k: &str, problem: String| format!("{at}, key `{k}`: {problem}");
    match (&raw.device, &raw.signal) {
        (Some(_), Some(_)) => Err(key(
            "signal",
            "`device` and `signal` are both given; a condition names one".into(),
        )),
        (None, None) => Err(key(
            "device",
            "missing; a condition names a `device` or a `signal`".into(),
        )),
        (None, Some(name)) => {
            for (k, given) in [
                ("state", raw.state.is_some()),
                ("below", raw.below.is_some()),
                ("above", raw.above.is_some()),
            ] {
                if given {
                    return Err(key(k, "does not apply to a signal; use `on`".into()));
                }
            }
            let signal = bus
                .signal(name)
                .ok_or_else(|| key("signal", format!("there is no signal `{name}` on the bus")))?;
            let sig = &bus.signals[signal];
            if sig.kind() != SignalKind::Digital || sig.direction != Direction::Input {
                return Err(key("signal", format!("`{name}` is not a digital input")));
            }
            let on = raw
                .on
                .ok_or_else(|| key("on", "missing; true or false".into()))?;
            Ok(Condition::Signal { signal, on })
        }
        (Some(name), None) => {
            if raw.on.is_some() {
                return Err(key("on", "applies only to a `signal`".into()));
            }
            let device = find(devices, index, name).map_err(|p| key("device", p))?;
            if device == index {
                return Err(key(
                    "device",
                    format!("`{name}` is this device; a condition names another one"),
                ));
            }
            let target = &devices[device];
            let target_kind = kind_of(&target.spec);
            let pressure = raw.below.is_some() || raw.above.is_some();
            if target_kind == DeviceKind::Gauge {
                if raw.state.is_some() {
                    return Err(key(
                        "state",
                        format!("`{name}` is a gauge; use `below` or `above`"),
                    ));
                }
                if !pressure {
                    return Err(key(
                        "below",
                        format!("missing; give `below`, `above`, or both for `{name}`"),
                    ));
                }
                for (k, v) in [("below", raw.below), ("above", raw.above)] {
                    if v.is_some_and(|v| !v.is_finite()) {
                        return Err(key(k, "must be a finite number".into()));
                    }
                }
                if let (Some(above), Some(below)) = (raw.above, raw.below)
                    && above >= below
                {
                    return Err(key(
                        "above",
                        format!("{above} must be below `below` ({below})"),
                    ));
                }
                return Ok(Condition::Pressure {
                    device,
                    above: raw.above,
                    below: raw.below,
                });
            }
            if pressure {
                let k = if raw.below.is_some() {
                    "below"
                } else {
                    "above"
                };
                return Err(key(k, format!("`{name}` is not a gauge; name a `state`")));
            }
            let state_name = raw
                .state
                .as_deref()
                .ok_or_else(|| key("state", format!("missing; {}", states_text(target_kind))))?;
            let state = target_kind.condition_state(state_name).ok_or_else(|| {
                key(
                    "state",
                    format!(
                        "`{state_name}` is not a state of `{name}`; {}",
                        states_text(target_kind)
                    ),
                )
            })?;
            Ok(Condition::State { device, state })
        }
    }
}

fn states_text(kind: DeviceKind) -> String {
    let names: Vec<String> = kind
        .condition_states()
        .iter()
        .map(|s| format!("\"{}\"", s.name()))
        .collect();
    format!("use {}", names.join(" or "))
}

/// The device called `name` from device `index`: a short name in the same
/// system, or a full name (`<system>.<name>`).
fn find(devices: &[ResolvedDevice], index: usize, name: &str) -> Result<usize, String> {
    let system = &devices[index].system;
    let found = if name.contains('.') {
        devices.iter().position(|d| d.full_name() == name)
    } else {
        devices
            .iter()
            .position(|d| &d.system == system && d.name == name)
    };
    found.ok_or_else(|| {
        let elsewhere = !name.contains('.') && devices.iter().any(|d| d.name == name);
        if elsewhere {
            format!(
                "there is no device `{name}` in this device's system; name one in another \
                 system by its full name, `<system>.{name}`"
            )
        } else {
            format!("there is no device `{name}`")
        }
    })
}

/// "needs gasbox.v_h2 closed, chamber.g_chamber below 0.1 Torr".
fn made_reason(devices: &[ResolvedDevice], bus: &ResolvedBus, require: &[Condition]) -> String {
    let parts: Vec<String> = require
        .iter()
        .map(|c| match c {
            Condition::State { device, state } => {
                format!("{} {}", devices[*device].full_name(), state.name())
            }
            Condition::Pressure {
                device,
                above,
                below,
            } => {
                let unit = match &devices[*device].spec {
                    DeviceSpec::Gauge { unit, .. } => unit.name(),
                    _ => "",
                };
                let name = devices[*device].full_name();
                match (above, below) {
                    (Some(a), Some(b)) => format!("{name} between {a} and {b} {unit}"),
                    (None, Some(b)) => format!("{name} below {b} {unit}"),
                    (Some(a), None) => format!("{name} above {a} {unit}"),
                    (None, None) => name,
                }
            }
            Condition::Signal { signal, on } => {
                let level = if *on { "on" } else { "off" };
                format!("{} {level}", bus.signals[*signal].name)
            }
        })
        .collect();
    format!("needs {}", parts.join(", "))
}
