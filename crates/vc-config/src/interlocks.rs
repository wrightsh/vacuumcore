//! Interlocks in the device file: `[[device.interlock]]` under the device
//! whose commands they block (Goal 6, D65 and D66), and the command one
//! sends when its conditions are lost (`on_lost`, Goal 8, D92).

use serde::Deserialize;
use vc_api::interlock::{MAX_CONDITIONS, MAX_INTERLOCKS, MAX_TRIP_DELAY_MS};
use vc_api::{ConditionState, DeviceCommand, DeviceKind};
use vc_device::Normally;

use crate::{Direction, ResolvedBus, SignalKind};

use crate::devices::{DeviceSpec, ResolvedDevice};

/// One interlock of a device: the commands it blocks, and the conditions
/// that must all hold for them to go through.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedInterlock {
    /// The device's own commands it blocks, each interlockable
    /// ([`DeviceKind::interlockable`]). A value command has a placeholder
    /// value; it blocks every value of its variant that is not zero. With
    /// `on_lost`, the command that undoes is among them, listed in the
    /// file or not, so everything that asks what an interlock blocks
    /// reads this one list.
    pub commands: Vec<DeviceCommand>,
    /// At least one; all must hold.
    pub require: Vec<Condition>,
    /// For the screen and the log: the file's `reason`, or one made from
    /// the conditions.
    pub reason: String,
    /// The device's override bypasses it (`override` in the file, default
    /// true).
    pub overridable: bool,
    /// The command sent when the conditions are lost (`on_lost` in the
    /// file): one of [`DeviceKind::trips`], a flow as zero.
    pub on_lost: Option<DeviceCommand>,
    /// How long the conditions must fail first (`on_lost_delay_ms`,
    /// default 0). Zero without `on_lost`.
    pub on_lost_delay_ms: u32,
}

impl RawCondition {
    /// Every threshold key, and what the file gave it.
    fn thresholds(&self) -> [(&'static str, Option<f32>); 4] {
        [
            ("below", self.below),
            ("above", self.above),
            ("temperature_below", self.temperature_below),
            ("temperature_above", self.temperature_above),
        ]
    }
}

/// Why the threshold key `key` does not go with the device `name`; `None`
/// when it does.
pub(crate) fn wrong_threshold(kind: DeviceKind, name: &str, key: &str) -> Option<String> {
    let own = kind.threshold_keys();
    if own.is_some_and(|(below, above)| key == below || key == above) {
        return None;
    }
    Some(match own {
        Some((below, above)) if kind.condition_states().is_empty() => {
            format!("`{name}` is a gauge; use `{below}` or `{above}`")
        }
        Some((below, above)) => {
            format!("`{name}` is not a gauge; use `{below}`, `{above}`, or a `state`")
        }
        None if key.starts_with("temperature") => {
            format!("`{name}` has no temperature; name a `state`")
        }
        None => format!("`{name}` is not a gauge; name a `state`"),
    })
}

/// Why a condition on the device `name` cannot have a `state` as well as,
/// or in place of, a threshold.
pub(crate) fn state_and_threshold(kind: DeviceKind, name: &str) -> String {
    match kind.threshold_keys() {
        Some((below, above)) if kind.condition_states().is_empty() => {
            format!("`{name}` is a gauge; use `{below}` or `{above}`")
        }
        _ => "a condition has a `state` or a threshold; give two conditions for both".into(),
    }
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
    /// What the gauge or the temperature controller measures is valid,
    /// above `above` and below `below`, in its own unit
    /// ([`vc_api::DeviceStatus::within`]). At least one is given, and
    /// `above < below` when both are.
    Threshold {
        device: usize,
        above: Option<f32>,
        below: Option<f32>,
    },
    /// The indexer is at rest in this pocket ([`vc_api::DeviceStatus::at_pocket`]).
    Position { device: usize, position: u8 },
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
    on_lost: Option<String>,
    on_lost_delay_ms: Option<u32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCondition {
    device: Option<String>,
    state: Option<String>,
    below: Option<f32>,
    above: Option<f32>,
    temperature_below: Option<f32>,
    temperature_above: Option<f32>,
    position: Option<i64>,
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
        DeviceSpec::ThrottleValve { .. } => DeviceKind::ThrottleValve,
        DeviceSpec::TemperatureController { .. } => DeviceKind::TemperatureController,
        DeviceSpec::Contactor { .. } => DeviceKind::Contactor,
        DeviceSpec::RfMatch { .. } => DeviceKind::RfMatch,
        DeviceSpec::CryoPump { .. } => DeviceKind::CryoPump,
        DeviceSpec::GenevaIndexer { .. } => DeviceKind::GenevaIndexer,
        DeviceSpec::RotationDrive { .. } => DeviceKind::RotationDrive,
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

    let names = match (raw.commands.as_deref(), &raw.on_lost) {
        (Some([]), _) => {
            return Err(key("commands", "empty; name the commands it blocks".into()));
        }
        (Some(names), _) => names,
        // An interlock with `on_lost` blocks what that undoes.
        (None, Some(_)) => &[],
        (None, None) => {
            return Err(key(
                "commands",
                "missing; name the commands it blocks, or give `on_lost`".into(),
            ));
        }
    };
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

    let trip = match raw.on_lost.as_deref() {
        None => None,
        Some(name) => {
            let command = kind.command_with_id(name).ok_or_else(|| {
                let problem = match vc_api::spec(name) {
                    Some(_) => format!("`{name}` is not a command of this device"),
                    None => format!("there is no command `{name}`"),
                };
                key("on_lost", problem)
            })?;
            let spec = &devices[index].spec;
            let trip = kind
                .trip(command)
                .filter(|t| !switches_on(spec, t.command))
                .ok_or_else(|| {
                    let why = if switches_on(spec, command) {
                        ": it would switch the output on, again after All off"
                    } else {
                        ""
                    };
                    key(
                        "on_lost",
                        format!(
                            "`{name}` cannot be sent by an interlock{why}; {}",
                            trips_text(kind, spec)
                        ),
                    )
                })?;
            let same = |a: &DeviceCommand, b: &DeviceCommand| {
                std::mem::discriminant(a) == std::mem::discriminant(b)
            };
            // A flow both blocks (above zero) and is sent (as zero).
            let undone = trip.blocks.iter().any(|b| same(b, &trip.command));
            if !undone && commands.iter().any(|c| same(c, &trip.command)) {
                return Err(key(
                    "commands",
                    format!("`{name}` is what `on_lost` sends; an interlock cannot also block it"),
                ));
            }
            for blocked in trip.blocks {
                if !commands.iter().any(|c| same(c, blocked)) {
                    commands.push(*blocked);
                }
            }
            Some(trip)
        }
    };
    let delay = match (raw.on_lost_delay_ms, trip) {
        (Some(_), None) => {
            return Err(key(
                "on_lost_delay_ms",
                "applies only with `on_lost`".into(),
            ));
        }
        (Some(ms), Some(_)) if ms > MAX_TRIP_DELAY_MS => {
            return Err(key(
                "on_lost_delay_ms",
                format!("{ms} ms; at most {MAX_TRIP_DELAY_MS}"),
            ));
        }
        (ms, _) => ms.unwrap_or(0),
    };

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
        on_lost: trip.map(|t| t.command),
        on_lost_delay_ms: delay,
    })
}

/// `command` switches an output of the device on. An interlock never
/// sends one that does (D95): it follows the level of its conditions, so
/// it would undo All off a cycle later.
fn switches_on(spec: &DeviceSpec, command: DeviceCommand) -> bool {
    use DeviceCommand as C;
    match spec {
        DeviceSpec::Valve { config, .. } => match config.normally {
            Normally::Closed => command == C::Open,
            Normally::Open => command == C::Close,
        },
        DeviceSpec::TwoPosition { .. } => command == C::Actuate,
        DeviceSpec::Contactor { .. } => command == C::SwitchOn,
        DeviceSpec::RfMatch { .. } => command == C::MatchHold,
        DeviceSpec::TurboPump { .. } | DeviceSpec::CryoPump { .. } => command == C::Start,
        DeviceSpec::RfGenerator { .. } => command == C::RfOn,
        // Each drives its own line on (D124).
        DeviceSpec::ThrottleValve { .. } => matches!(command, C::Open | C::Close),
        DeviceSpec::GenevaIndexer { .. } => matches!(command, C::GoTo(_)),
        DeviceSpec::RotationDrive { .. } => matches!(command, C::StartAt(_) | C::Park),
        DeviceSpec::TemperatureController { .. } => matches!(command, C::SetTemperature(_)),
        // A flow is sent as zero.
        DeviceSpec::Mfc { .. } | DeviceSpec::Gauge { .. } => false,
    }
}

/// "use "valve.close"", or why there is nothing to use.
fn trips_text(kind: DeviceKind, spec: &DeviceSpec) -> String {
    let names: Vec<String> = kind
        .trips()
        .iter()
        .filter(|t| !switches_on(spec, t.command))
        .filter_map(|t| vc_api::registry::device_command_id(kind, t.command))
        .map(|id| format!("\"{}\"", id.as_str()))
        .collect();
    if names.is_empty() {
        // A throttle valve (D124): nothing it does is towards rest.
        return "this device has no command an interlock can send".to_owned();
    }
    format!("use {}", names.join(" or "))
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
            let given = raw.thresholds().into_iter().find(|(_, v)| v.is_some());
            let given = given.map(|(k, _)| k).or(raw.position.map(|_| "position"));
            if let Some(k) = raw.state.as_ref().map(|_| "state").or(given) {
                return Err(key(k, "does not apply to a signal; use `on`".into()));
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
            let mut given = raw.thresholds().into_iter().filter(|(_, v)| v.is_some());
            if let Some(problem) =
                given.find_map(|(k, _)| Some(key(k, wrong_threshold(target_kind, name, k)?)))
            {
                return Err(problem);
            }
            if let Some((below_key, above_key)) = target_kind.threshold_keys() {
                let of = |k: &str| {
                    let mut all = raw.thresholds().into_iter();
                    all.find(|(name, _)| *name == k).and_then(|(_, v)| v)
                };
                let (below, above) = (of(below_key), of(above_key));
                let gauge = target_kind.condition_states().is_empty();
                let some = below.is_some() || above.is_some();
                if raw.state.is_some() && (gauge || some) {
                    return Err(key("state", state_and_threshold(target_kind, name)));
                }
                if gauge && !some {
                    return Err(key(
                        below_key,
                        format!("missing; give `{below_key}`, `{above_key}`, or both for `{name}`"),
                    ));
                }
                for (k, v) in [(below_key, below), (above_key, above)] {
                    if v.is_some_and(|v| !v.is_finite()) {
                        return Err(key(k, "must be a finite number".into()));
                    }
                }
                if let (Some(a), Some(b)) = (above, below)
                    && a >= b
                {
                    return Err(key(
                        above_key,
                        format!("{a} must be below `{below_key}` ({b})"),
                    ));
                }
                if some {
                    return Ok(Condition::Threshold {
                        device,
                        above,
                        below,
                    });
                }
            }
            if let Some(position) = raw.position {
                if raw.state.is_some() {
                    return Err(key("state", STATE_AND_POSITION.into()));
                }
                let position = pocket_of(target, name, position).map_err(|p| key("position", p))?;
                return Ok(Condition::Position { device, position });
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

pub(crate) const STATE_AND_POSITION: &str =
    "a condition has a `state` or a `position`; a `position` is at rest in that pocket";

/// The pocket `position` of `device`, called `name`, or why it has none.
pub(crate) fn pocket_of(device: &ResolvedDevice, name: &str, position: i64) -> Result<u8, String> {
    let DeviceSpec::GenevaIndexer { config, .. } = &device.spec else {
        return Err(format!("`{name}` is not an indexer and has no pockets"));
    };
    let count = config.codes.count();
    u8::try_from(position)
        .ok()
        .filter(|p| (1..=count).contains(p))
        .ok_or_else(|| format!("{position} is not a pocket of `{name}`; it has 1 to {count}"))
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

/// "needs chamber.v_h2 closed, chamber.g_chamber below 0.1 Torr".
fn made_reason(devices: &[ResolvedDevice], bus: &ResolvedBus, require: &[Condition]) -> String {
    let parts: Vec<String> = require
        .iter()
        .map(|c| match c {
            Condition::State { device, state } => {
                format!("{} {}", devices[*device].full_name(), state.name())
            }
            Condition::Threshold {
                device,
                above,
                below,
            } => {
                let unit = devices[*device].unit().unwrap_or_default();
                let name = devices[*device].full_name();
                match (above, below) {
                    (Some(a), Some(b)) => format!("{name} between {a} and {b} {unit}"),
                    (None, Some(b)) => format!("{name} below {b} {unit}"),
                    (Some(a), None) => format!("{name} above {a} {unit}"),
                    (None, None) => name,
                }
            }
            Condition::Position { device, position } => {
                format!("{} at pocket {position}", devices[*device].full_name())
            }
            Condition::Signal { signal, on } => {
                let level = if *on { "on" } else { "off" };
                format!("{} {level}", bus.signals[*signal].name)
            }
        })
        .collect();
    format!("needs {}", parts.join(", "))
}
