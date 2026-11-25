//! The device file: which devices exist, their timeouts and fault
//! behaviour, and which bus signals each is connected to.

use serde::Deserialize;
use vc_device::{
    BusDuration, GaugeConfig, GaugeConversion, Normally, OnFault, PressureUnit, TwoPositionConfig,
    ValveConfig,
};

use crate::{Direction, Error, ResolvedBus, SignalKind};

/// What a device is, with its state machine configuration and the indices
/// (into [`ResolvedBus::signals`]) of its signals. A missing input is
/// `None`, and the configuration has a travel time in its place.
#[derive(Clone, Debug, PartialEq)]
pub enum DeviceSpec {
    TwoPosition {
        config: TwoPositionConfig,
        output: usize,
        rest_input: Option<usize>,
        actuated_input: Option<usize>,
    },
    Valve {
        config: ValveConfig,
        output: usize,
        open_input: Option<usize>,
        closed_input: Option<usize>,
    },
    Gauge {
        config: GaugeConfig,
        input: usize,
        /// The unit of the pressure it reports.
        unit: PressureUnit,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedDevice {
    /// The system the device belongs to, if the file names one.
    pub system: Option<String>,
    /// Unique within its system.
    pub name: String,
    pub spec: DeviceSpec,
}

impl ResolvedDevice {
    /// `<system>.<name>`, or just `<name>` for a device with no system.
    /// Unique across the file.
    pub fn full_name(&self) -> String {
        match &self.system {
            Some(sys) => format!("{sys}.{}", self.name),
            None => self.name.clone(),
        }
    }

    /// The signals the device owns, as `(role, signal index)`.
    pub fn signals(&self) -> Vec<(&'static str, usize)> {
        let mut v = Vec::new();
        match &self.spec {
            DeviceSpec::TwoPosition {
                output,
                rest_input,
                actuated_input,
                ..
            } => {
                v.push(("output", *output));
                v.extend(rest_input.map(|s| ("rest_input", s)));
                v.extend(actuated_input.map(|s| ("actuated_input", s)));
            }
            DeviceSpec::Valve {
                output,
                open_input,
                closed_input,
                ..
            } => {
                v.push(("output", *output));
                v.extend(open_input.map(|s| ("open_input", s)));
                v.extend(closed_input.map(|s| ("closed_input", s)));
            }
            DeviceSpec::Gauge { input, .. } => v.push(("input", *input)),
        }
        v
    }
}

/// A named group of devices. It has no behaviour until Goal 5.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedSystem {
    /// Empty for the implicit group of devices with no `system` key, in a
    /// file that declares no systems.
    pub name: String,
    pub title: String,
    /// Indices into [`ResolvedDevices::devices`], in file order.
    pub devices: Vec<usize>,
}

/// A device file checked against a bus.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedDevices {
    pub devices: Vec<ResolvedDevice>,
    /// Every device is in exactly one. In `[[system]]` order; with none
    /// declared, in order of first use.
    pub systems: Vec<ResolvedSystem>,
}

impl ResolvedDevices {
    /// Which device owns `signal`, if any.
    pub fn owner(&self, signal: usize) -> Option<usize> {
        self.devices
            .iter()
            .position(|d| d.signals().iter().any(|(_, s)| *s == signal))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    #[serde(default)]
    system: Vec<RawSystem>,
    #[serde(default)]
    device: Vec<RawDevice>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSystem {
    name: String,
    title: Option<String>,
}

/// All keys of every device type; which ones apply depends on `type`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDevice {
    name: String,
    system: Option<String>,
    #[serde(rename = "type")]
    ty: String,
    output: Option<String>,
    on_fault: Option<String>,
    input_filter_ms: Option<u64>,
    // valve
    normally: Option<String>,
    open_input: Option<String>,
    closed_input: Option<String>,
    open_timeout_ms: Option<u64>,
    close_timeout_ms: Option<u64>,
    open_travel_ms: Option<u64>,
    close_travel_ms: Option<u64>,
    // two_position
    rest_input: Option<String>,
    actuated_input: Option<String>,
    actuate_timeout_ms: Option<u64>,
    return_timeout_ms: Option<u64>,
    actuated_travel_ms: Option<u64>,
    rest_travel_ms: Option<u64>,
    // gauge
    input: Option<String>,
    conversion: Option<String>,
    volts_per_decade: Option<f32>,
    offset_v: Option<f32>,
    min: Option<f32>,
    max: Option<f32>,
    unit: Option<String>,
}

/// Parse a device file and check it against `bus`. `file` is used in
/// messages.
pub fn resolve_devices(
    file: &str,
    text: &str,
    bus: &ResolvedBus,
) -> Result<ResolvedDevices, Error> {
    let err = |problem: String| Error::Devices {
        file: file.to_owned(),
        problem,
    };
    let raw: RawFile = toml::from_str(text).map_err(|e| err(e.to_string()))?;
    build(raw, bus).map_err(err)
}

/// Input signal, timeout, and travel time of one end position.
type End = (Option<usize>, Option<BusDuration>, Option<BusDuration>);

struct Ctx<'a> {
    bus: &'a ResolvedBus,
    at: String,
    /// `(signal index, device name)` of every signal claimed so far.
    claimed: &'a mut Vec<(usize, String, &'static str)>,
    name: String,
}

impl Ctx<'_> {
    fn key(&self, key: &str, problem: impl std::fmt::Display) -> String {
        format!("{}, key `{key}`: {problem}", self.at)
    }

    fn signal(&mut self, key: &'static str, value: &str, dir: Direction) -> Result<usize, String> {
        self.signal_of(key, value, dir, SignalKind::Digital)
    }

    fn signal_of(
        &mut self,
        key: &'static str,
        value: &str,
        dir: Direction,
        kind: SignalKind,
    ) -> Result<usize, String> {
        let idx = self
            .bus
            .signal(value)
            .ok_or_else(|| self.key(key, format!("there is no signal `{value}` on the bus")))?;
        let sig = &self.bus.signals[idx];
        if sig.kind() != kind {
            let problem = match kind {
                SignalKind::Digital => format!("`{value}` is analog; this needs a digital signal"),
                SignalKind::Analog => format!("`{value}` is digital; this needs an analog signal"),
            };
            return Err(self.key(key, problem));
        }
        if sig.direction != dir {
            let want = if dir == Direction::Output {
                "an output"
            } else {
                "an input"
            };
            return Err(self.key(key, format!("`{value}` is not {want}")));
        }
        if let Some((_, other, other_key)) = self.claimed.iter().find(|(s, _, _)| *s == idx) {
            let who = if *other == self.name {
                format!("this device's `{other_key}`")
            } else {
                format!("device `{other}`")
            };
            return Err(self.key(key, format!("`{value}` is already used by {who}")));
        }
        self.claimed.push((idx, self.name.clone(), key));
        Ok(idx)
    }

    /// `ms` must be non-zero and at least two cycles.
    fn duration(&self, key: &str, ms: u64) -> Result<BusDuration, String> {
        let min = 2 * u64::from(self.bus.cycle_ms);
        if ms == 0 || ms < min {
            return Err(self.key(
                key,
                format!("{ms} ms is too short; it must be at least two cycles ({min} ms)"),
            ));
        }
        Ok(BusDuration::from_millis(ms))
    }

    fn required<T: Copy>(&self, key: &str, v: Option<T>, why: &str) -> Result<T, String> {
        v.ok_or_else(|| self.key(key, format!("missing; {why}")))
    }

    fn forbidden<T>(&self, key: &str, v: &Option<T>, ty: &str) -> Result<(), String> {
        match v {
            Some(_) => Err(self.key(key, format!("does not apply to type `{ty}`"))),
            None => Ok(()),
        }
    }

    /// One end position: either an input signal, with a timeout, or a travel
    /// time in its place.
    #[allow(clippy::too_many_arguments)]
    fn end(
        &mut self,
        input_key: &'static str,
        input: &Option<String>,
        timeout_key: &'static str,
        timeout: Option<u64>,
        travel_key: &'static str,
        travel: Option<u64>,
    ) -> Result<End, String> {
        match (input, travel) {
            (Some(_), Some(_)) => Err(self.key(
                travel_key,
                format!("`{input_key}` and `{travel_key}` are both given; use one"),
            )),
            (None, None) => Err(self.key(
                input_key,
                format!("missing; give `{input_key}`, or `{travel_key}` if there is no switch"),
            )),
            (Some(name), None) => {
                let idx = self.signal(input_key, name, Direction::Input)?;
                let ms =
                    self.required(timeout_key, timeout, &format!("needed with `{input_key}`"))?;
                Ok((Some(idx), Some(self.duration(timeout_key, ms)?), None))
            }
            (None, Some(ms)) => {
                if timeout.is_some() {
                    return Err(self.key(
                        timeout_key,
                        format!(
                            "does not apply: with `{travel_key}` there is no switch to time out on"
                        ),
                    ));
                }
                Ok((None, None, Some(self.duration(travel_key, ms)?)))
            }
        }
    }
}

/// A gauge: one analog input, a conversion, and a range.
fn gauge_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    for (k, given) in [
        ("output", d.output.is_some()),
        ("on_fault", d.on_fault.is_some()),
        ("input_filter_ms", d.input_filter_ms.is_some()),
        ("normally", d.normally.is_some()),
        ("open_input", d.open_input.is_some()),
        ("closed_input", d.closed_input.is_some()),
        ("open_timeout_ms", d.open_timeout_ms.is_some()),
        ("close_timeout_ms", d.close_timeout_ms.is_some()),
        ("open_travel_ms", d.open_travel_ms.is_some()),
        ("close_travel_ms", d.close_travel_ms.is_some()),
        ("rest_input", d.rest_input.is_some()),
        ("actuated_input", d.actuated_input.is_some()),
        ("actuate_timeout_ms", d.actuate_timeout_ms.is_some()),
        ("return_timeout_ms", d.return_timeout_ms.is_some()),
        ("actuated_travel_ms", d.actuated_travel_ms.is_some()),
        ("rest_travel_ms", d.rest_travel_ms.is_some()),
    ] {
        if given {
            return Err(cx.key(k, "does not apply to type `gauge`"));
        }
    }
    let name = cx.required(
        "input",
        d.input.as_deref(),
        "a gauge reads one analog input",
    )?;
    let input = cx.signal_of("input", name, Direction::Input, SignalKind::Analog)?;
    let scale_unit = cx.bus.signals[input]
        .scale
        .as_ref()
        .map(|s| s.unit.clone())
        .unwrap_or_default();
    let given = match d.unit.as_deref() {
        None => None,
        Some(text) => Some(PressureUnit::parse(text).ok_or_else(|| {
            cx.key(
                "unit",
                format!("`{text}` is not a pressure unit; use Torr, mTorr, mbar, or Pa"),
            )
        })?),
    };

    let finite = |cx: &Ctx<'_>, key: &str, v: Option<f32>| -> Result<f32, String> {
        let v = cx.required(key, v, "a gauge needs it")?;
        if v.is_finite() {
            Ok(v)
        } else {
            Err(cx.key(key, "must be a finite number"))
        }
    };
    let min = finite(cx, "min", d.min)?;
    let max = finite(cx, "max", d.max)?;
    if min >= max {
        return Err(cx.key("max", format!("{max} must be above `min` ({min})")));
    }

    let (conversion, unit) = match d.conversion.as_deref().unwrap_or("linear") {
        "linear" => {
            for (k, given) in [
                ("volts_per_decade", d.volts_per_decade.is_some()),
                ("offset_v", d.offset_v.is_some()),
            ] {
                if given {
                    return Err(cx.key(k, "applies only to `conversion = \"log\"`"));
                }
            }
            // The scale already gives a pressure, so its unit is the
            // gauge's unless the file says otherwise.
            let unit = given
                .or_else(|| PressureUnit::parse(&scale_unit))
                .unwrap_or_default();
            (GaugeConversion::Linear, unit)
        }
        "log" => {
            if scale_unit != "V" {
                return Err(cx.key(
                    "input",
                    format!("`{name}` must be scaled in V for a log conversion"),
                ));
            }
            let volts_per_decade = finite(cx, "volts_per_decade", d.volts_per_decade)?;
            if volts_per_decade <= 0.0 {
                return Err(cx.key("volts_per_decade", "must be above zero"));
            }
            let offset_v = finite(cx, "offset_v", d.offset_v)?;
            if min <= 0.0 {
                return Err(cx.key("min", "must be above zero for a log conversion"));
            }
            let unit = given.unwrap_or_default();
            (
                GaugeConversion::Log {
                    volts_per_decade,
                    offset_v,
                },
                unit,
            )
        }
        other => {
            return Err(cx.key(
                "conversion",
                format!("`{other}` is not \"linear\" or \"log\""),
            ));
        }
    };
    Ok(DeviceSpec::Gauge {
        config: GaugeConfig {
            conversion,
            min,
            max,
        },
        input,
        unit,
    })
}

fn build(raw: RawFile, bus: &ResolvedBus) -> Result<ResolvedDevices, String> {
    let mut out = ResolvedDevices::default();
    let mut claimed = Vec::new();
    for s in &raw.system {
        if s.name.is_empty() || s.name.contains('.') {
            return Err(format!(
                "system `{}`: a system name must be non-empty and contain no `.`",
                s.name
            ));
        }
        if out.systems.iter().any(|o| o.name == s.name) {
            return Err(format!("system `{}`: the name is used twice", s.name));
        }
        out.systems.push(ResolvedSystem {
            name: s.name.clone(),
            title: s.title.clone().unwrap_or_else(|| s.name.clone()),
            devices: Vec::new(),
        });
    }
    let declared = !raw.system.is_empty();
    for d in raw.device {
        if d.name.is_empty() || d.name.contains('.') {
            return Err(format!(
                "device `{}`: a device name must be non-empty and contain no `.`",
                d.name
            ));
        }
        if let Some(sys) = &d.system
            && (sys.is_empty() || sys.contains('.'))
        {
            return Err(format!(
                "device `{}`, key `system`: a system name must be non-empty and contain no `.`",
                d.name
            ));
        }
        if declared {
            match &d.system {
                None => {
                    return Err(format!(
                        "device `{}`, key `system`: missing; this file declares systems, so \
                         every device names one",
                        d.name
                    ));
                }
                Some(sys) if !out.systems.iter().any(|s| s.name == *sys) => {
                    return Err(format!(
                        "device `{}`, key `system`: there is no [[system]] called `{sys}`",
                        d.name
                    ));
                }
                Some(_) => {}
            }
        }
        let full = match &d.system {
            Some(sys) => format!("{sys}.{}", d.name),
            None => d.name.clone(),
        };
        if out
            .devices
            .iter()
            .any(|o| o.system == d.system && o.name == d.name)
        {
            return Err(match &d.system {
                Some(sys) => {
                    format!("device `{full}`: the name is used by another device in system `{sys}`")
                }
                None => format!("device `{full}`: the name is used by another device"),
            });
        }
        let mut cx = Ctx {
            bus,
            at: format!("device `{full}`"),
            claimed: &mut claimed,
            name: full,
        };

        let spec = if d.ty == "gauge" {
            gauge_spec(&mut cx, &d)?
        } else {
            for (k, given) in [
                ("input", d.input.is_some()),
                ("conversion", d.conversion.is_some()),
                ("volts_per_decade", d.volts_per_decade.is_some()),
                ("offset_v", d.offset_v.is_some()),
                ("min", d.min.is_some()),
                ("max", d.max.is_some()),
                ("unit", d.unit.is_some()),
            ] {
                if given {
                    return Err(cx.key(k, format!("does not apply to type `{}`", d.ty)));
                }
            }
            let output_name =
                cx.required("output", d.output.as_deref(), "every device has an output")?;
            let output = cx.signal("output", output_name, Direction::Output)?;
            let on_fault = match cx.required(
                "on_fault",
                d.on_fault.as_deref(),
                "say what the output does in a fault",
            )? {
                "off" => OnFault::Off,
                "on" => OnFault::On,
                "hold" => OnFault::Hold,
                other => {
                    return Err(cx.key(
                        "on_fault",
                        format!("`{other}` is not one of \"off\", \"on\", \"hold\""),
                    ));
                }
            };
            let input_filter = match d.input_filter_ms {
                None => BusDuration::from_millis(50),
                Some(ms) => BusDuration::from_millis(ms),
            };

            match d.ty.as_str() {
                "valve" => {
                    for (k, v) in [
                        ("rest_input", &d.rest_input),
                        ("actuated_input", &d.actuated_input),
                    ] {
                        cx.forbidden(k, v, "valve")?;
                    }
                    for (k, v) in [
                        ("actuate_timeout_ms", &d.actuate_timeout_ms),
                        ("return_timeout_ms", &d.return_timeout_ms),
                        ("actuated_travel_ms", &d.actuated_travel_ms),
                        ("rest_travel_ms", &d.rest_travel_ms),
                    ] {
                        cx.forbidden(k, v, "valve")?;
                    }
                    let normally = match cx.required(
                        "normally",
                        d.normally.as_deref(),
                        "\"closed\" or \"open\"",
                    )? {
                        "closed" => Normally::Closed,
                        "open" => Normally::Open,
                        other => {
                            return Err(cx.key(
                                "normally",
                                format!("`{other}` is not \"closed\" or \"open\""),
                            ));
                        }
                    };
                    let (open_input, open_timeout, open_travel) = cx.end(
                        "open_input",
                        &d.open_input,
                        "open_timeout_ms",
                        d.open_timeout_ms,
                        "open_travel_ms",
                        d.open_travel_ms,
                    )?;
                    let (closed_input, close_timeout, close_travel) = cx.end(
                        "closed_input",
                        &d.closed_input,
                        "close_timeout_ms",
                        d.close_timeout_ms,
                        "close_travel_ms",
                        d.close_travel_ms,
                    )?;
                    // A timeout that never applies is never read; any value will do.
                    let unused = BusDuration::from_millis(1);
                    DeviceSpec::Valve {
                        config: ValveConfig {
                            normally,
                            open_timeout: open_timeout.unwrap_or(unused),
                            close_timeout: close_timeout.unwrap_or(unused),
                            input_filter,
                            on_fault,
                            open_travel,
                            close_travel,
                        },
                        output,
                        open_input,
                        closed_input,
                    }
                }
                "two_position" => {
                    for (k, v) in [
                        ("open_input", &d.open_input),
                        ("closed_input", &d.closed_input),
                        ("normally", &d.normally),
                    ] {
                        cx.forbidden(k, v, "two_position")?;
                    }
                    for (k, v) in [
                        ("open_timeout_ms", &d.open_timeout_ms),
                        ("close_timeout_ms", &d.close_timeout_ms),
                        ("open_travel_ms", &d.open_travel_ms),
                        ("close_travel_ms", &d.close_travel_ms),
                    ] {
                        cx.forbidden(k, v, "two_position")?;
                    }
                    let (actuated_input, actuate_timeout, actuated_travel) = cx.end(
                        "actuated_input",
                        &d.actuated_input,
                        "actuate_timeout_ms",
                        d.actuate_timeout_ms,
                        "actuated_travel_ms",
                        d.actuated_travel_ms,
                    )?;
                    let (rest_input, return_timeout, rest_travel) = cx.end(
                        "rest_input",
                        &d.rest_input,
                        "return_timeout_ms",
                        d.return_timeout_ms,
                        "rest_travel_ms",
                        d.rest_travel_ms,
                    )?;
                    let unused = BusDuration::from_millis(1);
                    DeviceSpec::TwoPosition {
                        config: TwoPositionConfig {
                            actuate_timeout: actuate_timeout.unwrap_or(unused),
                            return_timeout: return_timeout.unwrap_or(unused),
                            input_filter,
                            on_fault,
                            actuated_travel,
                            rest_travel,
                        },
                        output,
                        rest_input,
                        actuated_input,
                    }
                }
                other => {
                    return Err(cx.key(
                        "type",
                        format!("`{other}` is not \"valve\", \"two_position\", or \"gauge\""),
                    ));
                }
            }
        };
        // Join the system, creating it if the file declares none.
        let group = d.system.clone().unwrap_or_default();
        let index = out.devices.len();
        match out.systems.iter_mut().find(|s| s.name == group) {
            Some(system) => system.devices.push(index),
            None => out.systems.push(ResolvedSystem {
                title: if group.is_empty() {
                    "Tool".to_owned()
                } else {
                    group.clone()
                },
                name: group,
                devices: vec![index],
            }),
        }
        out.devices.push(ResolvedDevice {
            system: d.system,
            name: d.name,
            spec,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BENCH_CONFIG, BENCH_DEVICES, Catalogue, resolve};

    fn bus() -> ResolvedBus {
        resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap()
    }

    fn problem(text: &str) -> String {
        match resolve_devices("devices.toml", text, &bus()) {
            Err(Error::Devices { file, problem }) => {
                assert_eq!(file, "devices.toml");
                problem
            }
            other => panic!("expected a device error, got {other:?}"),
        }
    }

    const VALVE: &str = r#"
        [[device]]
        name = "v1"
        type = "valve"
        normally = "closed"
        output = "do.ch1"
        open_input = "di.ch2"
        closed_input = "di.ch3"
        open_timeout_ms = 2000
        close_timeout_ms = 2000
        on_fault = "off"
    "#;

    fn valve_with(from: &str, to: &str) -> String {
        assert!(VALVE.contains(from), "{from}");
        VALVE.replace(from, to)
    }

    #[test]
    fn bench_devices_resolve() {
        let bus = bus();
        let d = resolve_devices("bench-devices.toml", BENCH_DEVICES, &bus).unwrap();
        assert_eq!(d.devices.len(), 1);
        let DeviceSpec::Valve {
            config,
            output,
            open_input,
            closed_input,
        } = &d.devices[0].spec
        else {
            panic!("a valve");
        };
        assert_eq!(*output, bus.signal("do.ch1").unwrap());
        assert_eq!(*open_input, bus.signal("di.ch2"));
        assert_eq!(*closed_input, bus.signal("di.ch3"));
        assert_eq!(config.open_timeout, BusDuration::from_millis(2000));
        assert_eq!(config.input_filter, BusDuration::from_millis(50));
        assert_eq!(d.owner(*output), Some(0));
        assert_eq!(d.owner(bus.signal("do.ch2").unwrap()), None);
    }

    #[test]
    fn empty_file_has_no_devices() {
        let d = resolve_devices("d.toml", "", &bus()).unwrap();
        assert!(d.devices.is_empty());
    }

    #[test]
    fn two_position_and_travel_forms_resolve() {
        let text = r#"
            [[device]]
            name = "act1"
            type = "two_position"
            output = "relay.ch1"
            actuated_input = "di.ch5"
            rest_input = "di.ch4"
            actuate_timeout_ms = 500
            return_timeout_ms = 500
            on_fault = "hold"

            [[device]]
            name = "v2"
            type = "valve"
            normally = "open"
            output = "relay.ch2"
            open_travel_ms = 400
            close_travel_ms = 300
            on_fault = "on"
            input_filter_ms = 20
        "#;
        let d = resolve_devices("d.toml", text, &bus()).unwrap();
        let DeviceSpec::Valve {
            config,
            open_input,
            closed_input,
            ..
        } = &d.devices[1].spec
        else {
            panic!("a valve");
        };
        assert_eq!((*open_input, *closed_input), (None, None));
        assert_eq!(config.open_travel, Some(BusDuration::from_millis(400)));
        assert_eq!(config.on_fault, OnFault::On);
        assert_eq!(config.input_filter, BusDuration::from_millis(20));
    }

    #[test]
    fn unknown_signal() {
        let p = problem(&valve_with("\"di.ch2\"", "\"di.ch99\""));
        assert_eq!(
            p,
            "device `v1`, key `open_input`: there is no signal `di.ch99` on the bus"
        );
    }

    #[test]
    fn wrong_direction() {
        let p = problem(&valve_with("output = \"do.ch1\"", "output = \"di.ch1\""));
        assert!(
            p.contains("device `v1`, key `output`") && p.contains("not an output"),
            "{p}"
        );
        let p = problem(&valve_with("\"di.ch2\"", "\"do.ch2\""));
        assert!(
            p.contains("key `open_input`") && p.contains("not an input"),
            "{p}"
        );
    }

    #[test]
    fn analog_signal() {
        let p = problem(&valve_with(
            "output = \"do.ch1\"",
            "output = \"ao.ch1.value\"",
        ));
        assert!(p.contains("key `output`") && p.contains("analog"), "{p}");
    }

    #[test]
    fn signal_used_twice_in_one_device() {
        let p = problem(&valve_with("\"di.ch3\"", "\"di.ch2\""));
        assert!(
            p.contains("key `closed_input`")
                && p.contains("already used by this device's `open_input`"),
            "{p}"
        );
    }

    #[test]
    fn signal_used_by_two_devices() {
        let text = format!(
            "{VALVE}\n[[device]]\nname = \"v2\"\ntype = \"valve\"\nnormally = \"closed\"\n\
             output = \"do.ch1\"\nopen_travel_ms = 100\nclose_travel_ms = 100\non_fault = \"off\"\n"
        );
        let p = problem(&text);
        assert!(
            p.contains("device `v2`, key `output`") && p.contains("already used by device `v1`"),
            "{p}"
        );
    }

    #[test]
    fn duplicate_name() {
        let text = format!(
            "{VALVE}\n[[device]]\nname = \"v1\"\ntype = \"valve\"\nnormally = \"closed\"\n\
             output = \"do.ch4\"\nopen_travel_ms = 100\nclose_travel_ms = 100\non_fault = \"off\"\n"
        );
        assert!(problem(&text).contains("the name is used by another device"));
    }

    #[test]
    fn same_name_in_different_systems_is_fine() {
        let one = |sys: &str, out: &str| {
            format!(
                "[[device]]\nname = \"foreline\"\nsystem = \"{sys}\"\ntype = \"valve\"\n\
                 normally = \"closed\"\noutput = \"{out}\"\nopen_travel_ms = 100\n\
                 close_travel_ms = 100\non_fault = \"off\"\n"
            )
        };
        let text = format!(
            "{}\n{}",
            one("chamber_a", "do.ch1"),
            one("chamber_b", "do.ch2")
        );
        let d = resolve_devices("d.toml", &text, &bus()).unwrap();
        let names: Vec<_> = d.devices.iter().map(|d| d.full_name()).collect();
        assert_eq!(names, ["chamber_a.foreline", "chamber_b.foreline"]);

        // The same name twice in one system is still an error.
        let text = format!(
            "{}\n{}",
            one("chamber_a", "do.ch1"),
            one("chamber_a", "do.ch2")
        );
        let p = problem(&text);
        assert!(
            p.contains("`chamber_a.foreline`")
                && p.contains("another device in system `chamber_a`"),
            "{p}"
        );

        // A device with no system is a different scope from one with a system.
        let text = format!(
            "{}\n{}",
            one("chamber_a", "do.ch1"),
            one("chamber_a", "do.ch2").replace("system = \"chamber_a\"\n", "")
        );
        resolve_devices("d.toml", &text, &bus()).unwrap();
    }

    const SYSTEMS: &str = "[[system]]\nname = \"chamber\"\ntitle = \"Chamber\"\n\
                           [[system]]\nname = \"gasbox\"\n";

    fn in_system(name: &str, system: &str, output: &str) -> String {
        format!(
            "[[device]]\nname = \"{name}\"\nsystem = \"{system}\"\ntype = \"valve\"\n\
             normally = \"closed\"\noutput = \"{output}\"\nopen_travel_ms = 100\n\
             close_travel_ms = 100\non_fault = \"off\"\n"
        )
    }

    #[test]
    fn declared_systems_keep_their_order_and_collect_their_devices() {
        // Devices listed in the other order, and an empty system stays.
        let text = format!(
            "{SYSTEMS}[[system]]\nname = \"empty\"\n{}{}{}",
            in_system("a", "gasbox", "do.ch1"),
            in_system("b", "chamber", "do.ch2"),
            in_system("a", "chamber", "do.ch3"),
        );
        let d = resolve_devices("d.toml", &text, &bus()).unwrap();
        let shape: Vec<_> = d
            .systems
            .iter()
            .map(|s| (s.name.as_str(), s.title.as_str(), s.devices.clone()))
            .collect();
        assert_eq!(
            shape,
            [
                ("chamber", "Chamber", vec![1, 2]),
                ("gasbox", "gasbox", vec![0]),
                ("empty", "empty", vec![]),
            ]
        );
    }

    #[test]
    fn a_file_with_no_systems_still_loads_and_groups_by_label() {
        let d = resolve_devices("d.toml", BENCH_DEVICES, &bus()).unwrap();
        assert_eq!(d.systems.len(), 1);
        assert_eq!(
            (d.systems[0].name.as_str(), d.systems[0].title.as_str()),
            ("", "Tool")
        );
        assert_eq!(d.systems[0].devices, [0]);

        let text = format!(
            "{}{}",
            in_system("a", "left", "do.ch1"),
            VALVE
                .replace("name = \"v1\"", "name = \"a\"")
                .replace("do.ch1", "do.ch2")
        );
        let d = resolve_devices("d.toml", &text, &bus()).unwrap();
        let names: Vec<_> = d.systems.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(names, ["left", "Tool"]);
    }

    #[test]
    fn bad_systems_say_what_is_wrong() {
        let dup = "[[system]]\nname = \"a\"\n[[system]]\nname = \"a\"\n";
        assert!(problem(dup).contains("`a`: the name is used twice"));
        assert!(problem("[[system]]\nname = \"a.b\"\n").contains("no `.`"));
        assert!(problem("[[system]]\nname = \"\"\n").contains("non-empty"));
        assert!(problem("[[system]]\nname = \"a\"\ndevices = []\n").contains("devices"));

        let undeclared = format!("{SYSTEMS}{}", in_system("v", "nowhere", "do.ch1"));
        let p = problem(&undeclared);
        assert!(p.contains("key `system`") && p.contains("`nowhere`"), "{p}");

        let unnamed = format!("{SYSTEMS}{VALVE}");
        let p = problem(&unnamed);
        assert!(p.contains("device `v1`, key `system`: missing"), "{p}");
    }

    const GAUGE: &str = r#"
        [[device]]
        name = "g1"
        type = "gauge"
        input = "ai.ch2.value"
        conversion = "log"
        volts_per_decade = 1.0
        offset_v = 6.0
        min = 1e-4
        max = 100
        unit = "mbar"
    "#;

    fn gauge_with(from: &str, to: &str) -> String {
        assert!(GAUGE.contains(from), "{from}");
        GAUGE.replace(from, to)
    }

    #[test]
    fn a_gauge_resolves() {
        let bus = bus();
        let d = resolve_devices("d.toml", GAUGE, &bus).unwrap();
        let DeviceSpec::Gauge {
            config,
            input,
            unit,
        } = &d.devices[0].spec
        else {
            panic!("a gauge");
        };
        assert_eq!(*input, bus.signal("ai.ch2.value").unwrap());
        assert_eq!(*unit, PressureUnit::Mbar);
        assert_eq!((config.min, config.max), (1e-4, 100.0));
        assert_eq!(d.owner(*input), Some(0));

        // Linear is the default. Its unit is the bus file's scale's when
        // that is a pressure unit, and Torr when it is not.
        let linear = "[[device]]\nname = \"g\"\ntype = \"gauge\"\n\
                      input = \"ai.ch1.value\"\nmin = 0\nmax = 10\n";
        let d = resolve_devices("d.toml", linear, &bus).unwrap();
        let DeviceSpec::Gauge { config, unit, .. } = &d.devices[0].spec else {
            panic!("a gauge");
        };
        assert_eq!(
            (config.conversion, *unit),
            (GaugeConversion::Linear, PressureUnit::Torr)
        );

        // A log gauge with no unit reports in Torr.
        let d = resolve_devices("d.toml", &gauge_with("unit = \"mbar\"\n", ""), &bus).unwrap();
        let DeviceSpec::Gauge { unit, .. } = &d.devices[0].spec else {
            panic!("a gauge");
        };
        assert_eq!(*unit, PressureUnit::Torr);
    }

    #[test]
    fn bad_gauges_say_what_is_wrong() {
        for (from, to, key) in [
            ("\"ai.ch2.value\"", "\"di.ch2\"", "key `input`"),
            ("\"ai.ch2.value\"", "\"ao.ch2.value\"", "key `input`"),
            ("\"ai.ch2.value\"", "\"ai.ch9.value\"", "key `input`"),
            ("input = \"ai.ch2.value\"\n", "", "key `input`"),
            (
                "conversion = \"log\"",
                "conversion = \"cubic\"",
                "key `conversion`",
            ),
            ("volts_per_decade = 1.0\n", "", "key `volts_per_decade`"),
            (
                "volts_per_decade = 1.0",
                "volts_per_decade = 0.0",
                "key `volts_per_decade`",
            ),
            ("offset_v = 6.0\n", "", "key `offset_v`"),
            ("min = 1e-4\n", "", "key `min`"),
            ("min = 1e-4", "min = 0.0", "key `min`"),
            ("max = 100\n", "", "key `max`"),
            ("max = 100", "max = 1e-5", "key `max`"),
            ("unit = \"mbar\"", "unit = \"psi\"", "key `unit`"),
            (
                "unit = \"mbar\"",
                "unit = \"mbar\"\noutput = \"do.ch1\"",
                "key `output`",
            ),
            (
                "conversion = \"log\"",
                "conversion = \"linear\"",
                "key `volts_per_decade`",
            ),
        ] {
            let p = problem(&gauge_with(from, to));
            assert!(
                p.contains("device `g1`") && p.contains(key),
                "{from} -> {to}: {p}"
            );
        }
        let p = problem(&valve_with("on_fault", "unit = \"mbar\"\non_fault"));
        assert!(
            p.contains("key `unit`") && p.contains("type `valve`"),
            "{p}"
        );
    }

    #[test]
    fn a_gauge_input_cannot_be_shared() {
        let text = format!("{GAUGE}\n{}", GAUGE.replace("\"g1\"", "\"g2\""));
        let p = problem(&text);
        assert!(
            p.contains("device `g2`") && p.contains("already used by device `g1`"),
            "{p}"
        );
    }

    #[test]
    fn bad_system_names() {
        assert!(
            problem(&valve_with(
                "type = \"valve\"",
                "system = \"a.b\"\ntype = \"valve\""
            ))
            .contains("key `system`")
        );
        assert!(
            problem(&valve_with(
                "type = \"valve\"",
                "system = \"\"\ntype = \"valve\""
            ))
            .contains("key `system`")
        );
    }

    #[test]
    fn bad_names() {
        assert!(problem(&valve_with("\"v1\"", "\"v.1\"")).contains("no `.`"));
        assert!(problem(&valve_with("\"v1\"", "\"\"")).contains("non-empty"));
    }

    #[test]
    fn missing_timeout() {
        let p = problem(&valve_with("open_timeout_ms = 2000\n", ""));
        assert!(
            p.contains("key `open_timeout_ms`") && p.contains("missing"),
            "{p}"
        );
    }

    #[test]
    fn input_and_travel_both_given() {
        let p = problem(&valve_with(
            "open_timeout_ms = 2000",
            "open_timeout_ms = 2000\nopen_travel_ms = 300",
        ));
        assert!(
            p.contains("key `open_travel_ms`") && p.contains("both given"),
            "{p}"
        );
    }

    #[test]
    fn neither_input_nor_travel() {
        let p = problem(&valve_with("open_input = \"di.ch2\"\n", ""));
        assert!(
            p.contains("key `open_input`") && p.contains("open_travel_ms"),
            "{p}"
        );
    }

    #[test]
    fn timeout_with_travel_is_an_error() {
        let p = problem(&valve_with(
            "open_input = \"di.ch2\"",
            "open_travel_ms = 300",
        ));
        assert!(
            p.contains("key `open_timeout_ms`") && p.contains("does not apply"),
            "{p}"
        );
    }

    #[test]
    fn timeouts_must_be_at_least_two_cycles() {
        for ms in ["0", "10", "19"] {
            let p = problem(&valve_with(
                "open_timeout_ms = 2000",
                &format!("open_timeout_ms = {ms}"),
            ));
            assert!(
                p.contains("key `open_timeout_ms`") && p.contains("two cycles (20 ms)"),
                "{p}"
            );
        }
        resolve_devices(
            "d.toml",
            &valve_with("open_timeout_ms = 2000", "open_timeout_ms = 20"),
            &bus(),
        )
        .unwrap();
    }

    #[test]
    fn bad_values_and_wrong_type_keys() {
        assert!(problem(&valve_with("\"off\"", "\"maybe\"")).contains("key `on_fault`"));
        assert!(problem(&valve_with("\"closed\"", "\"ajar\"")).contains("key `normally`"));
        assert!(problem(&valve_with("\"valve\"", "\"pump\"")).contains("key `type`"));
        assert!(problem(&valve_with("on_fault = \"off\"", "")).contains("key `on_fault`"));
        let p = problem(&valve_with("on_fault", "rest_input = \"di.ch4\"\non_fault"));
        assert!(
            p.contains("key `rest_input`") && p.contains("does not apply to type `valve`"),
            "{p}"
        );
    }

    #[test]
    fn unknown_keys_are_errors() {
        let p = problem(&valve_with("on_fault", "colour = \"red\"\non_fault"));
        assert!(p.contains("colour"), "{p}");
    }
}
