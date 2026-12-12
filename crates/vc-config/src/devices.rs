//! The device file: which devices exist, their timeouts and fault
//! behaviour, and which bus signals each is connected to.

use serde::Deserialize;
use vc_device::{
    BusDuration, GaugeConfig, GaugeConversion, MfcConfig, MfcOnFault, Normally, OnFault,
    PressureUnit, Regulation, RfConfig, RfMode, ThrottleValveConfig, TurboConfig, TurboOnFault,
    TwoPositionConfig, ValveConfig,
};

use crate::interlocks::{self, RawInterlock, ResolvedInterlock};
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
    Mfc {
        config: MfcConfig,
        /// Analog output, in flow units through its scale.
        setpoint: usize,
        /// Analog input, in flow units through its scale.
        flow: usize,
        /// The flow unit, e.g. `sccm`.
        unit: String,
    },
    TurboPump {
        config: TurboConfig,
        /// Digital output: start.
        output: usize,
        at_speed_input: usize,
        accelerating_input: Option<usize>,
    },
    RfGenerator {
        config: RfConfig,
        /// Digital output: RF on.
        rf_on: usize,
        /// Analog output, in watts through its scale.
        setpoint: usize,
        /// Analog inputs, in watts through their scales.
        forward: usize,
        reflected: usize,
        /// Optional digital inputs, in [`RF_STATUS_INPUTS`] order.
        status: [Option<usize>; 4],
        /// Which of `status` read 0 when asserted.
        active_low: [bool; 4],
        /// Digital output that selects load regulation, for a selectable
        /// mode, and whether it selects load when off rather than on.
        mode_output: Option<(usize, bool)>,
        /// The power unit, normally `W`.
        unit: String,
    },
    /// The MKS 153E on its analog and TTL interface (D124). Pressures in
    /// `unit`, position in % open, through their scales.
    ThrottleValve {
        config: ThrottleValveConfig,
        /// Analog output: the pressure set point.
        setpoint: usize,
        /// Analog inputs.
        pressure: usize,
        position: usize,
        /// Digital outputs: the manual open and close lines.
        open_output: usize,
        close_output: usize,
        /// Digital inputs: the limit switches.
        open_input: usize,
        closed_input: usize,
        /// The unit of its set point and pressure: the one their scales
        /// give, or Torr unscaled. Full scale and tolerance are in it.
        unit: PressureUnit,
    },
}

/// The RF generator's optional status inputs, in the order of
/// `DeviceSpec::RfGenerator::status`.
pub const RF_STATUS_INPUTS: [&str; 4] = ["rf_status", "ac_on", "overtemp", "at_limit"];

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedDevice {
    /// The system the device belongs to, if the file names one.
    pub system: Option<String>,
    /// Unique within its system.
    pub name: String,
    pub spec: DeviceSpec,
    /// What blocks its commands (Goal 6), in file order.
    pub interlocks: Vec<ResolvedInterlock>,
}

impl ResolvedDevice {
    /// The kind of device this is.
    pub fn kind(&self) -> vc_api::DeviceKind {
        interlocks::kind_of(&self.spec)
    }

    /// The lowest and highest value this device takes at `place` (Goal 9,
    /// D96), from its own lines in the device file: an MFC's flow up to its
    /// full scale, an RF generator's power up to its maximum (0 W is a
    /// setpoint too), a gauge's thresholds over its range. `None` for a
    /// place its kind does not have ([`DeviceKind::value_places`]).
    ///
    /// [`DeviceKind::value_places`]: vc_api::DeviceKind::value_places
    pub fn value_range(&self, place: vc_api::ValuePlace) -> Option<(f32, f32)> {
        use vc_api::{DeviceCommand as C, ValuePlace as P};
        match (&self.spec, place) {
            (DeviceSpec::Mfc { config, .. }, P::Command(C::SetFlow(_))) => {
                Some((0.0, config.full_scale))
            }
            (DeviceSpec::RfGenerator { config, .. }, P::Command(C::SetPower(_))) => {
                Some((0.0, config.max_power))
            }
            (DeviceSpec::Gauge { config, .. }, P::Threshold) => Some((config.min, config.max)),
            (DeviceSpec::ThrottleValve { config, .. }, P::Command(C::SetPressure(_))) => {
                Some((0.0, config.full_scale))
            }
            _ => None,
        }
    }

    /// The unit of the device's main value (`sccm`, `W`, `Torr`); `None`
    /// for a device with none.
    pub fn unit(&self) -> Option<&str> {
        match &self.spec {
            DeviceSpec::Gauge { unit, .. } => Some(unit.name()),
            DeviceSpec::Mfc { unit, .. } | DeviceSpec::RfGenerator { unit, .. } => Some(unit),
            DeviceSpec::ThrottleValve { unit, .. } => Some(unit.name()),
            _ => None,
        }
    }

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
            DeviceSpec::Mfc { setpoint, flow, .. } => {
                v.push(("setpoint", *setpoint));
                v.push(("flow", *flow));
            }
            DeviceSpec::TurboPump {
                output,
                at_speed_input,
                accelerating_input,
                ..
            } => {
                v.push(("output", *output));
                v.push(("at_speed_input", *at_speed_input));
                v.extend(accelerating_input.map(|s| ("accelerating_input", s)));
            }
            DeviceSpec::RfGenerator {
                rf_on,
                setpoint,
                forward,
                reflected,
                status,
                mode_output,
                ..
            } => {
                v.push(("rf_on", *rf_on));
                v.push(("setpoint", *setpoint));
                v.push(("forward", *forward));
                v.push(("reflected", *reflected));
                v.extend(mode_output.map(|(s, _)| ("regulation_output", s)));
                for (role, s) in RF_STATUS_INPUTS.iter().zip(status) {
                    v.extend(s.map(|s| (*role, s)));
                }
            }
            DeviceSpec::ThrottleValve {
                setpoint,
                pressure,
                position,
                open_output,
                close_output,
                open_input,
                closed_input,
                ..
            } => {
                v.push(("setpoint", *setpoint));
                v.push(("pressure", *pressure));
                v.push(("position", *position));
                v.push(("open_output", *open_output));
                v.push(("close_output", *close_output));
                v.push(("open_input", *open_input));
                v.push(("closed_input", *closed_input));
            }
        }
        v
    }
}

/// A named group of devices. It has no behaviour until Goal 7.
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
    // mfc
    setpoint: Option<String>,
    flow: Option<String>,
    full_scale: Option<f32>,
    tolerance_pct: Option<f32>,
    settle_ms: Option<u64>,
    settle_timeout_ms: Option<u64>,
    deviation_ms: Option<u64>,
    // turbo_pump
    at_speed_input: Option<String>,
    accelerating_input: Option<String>,
    accel_timeout_ms: Option<u64>,
    rundown_ms: Option<u64>,
    // rf_generator
    rf_on: Option<String>,
    forward: Option<String>,
    reflected: Option<String>,
    rf_status: Option<String>,
    ac_on: Option<String>,
    overtemp: Option<String>,
    at_limit: Option<String>,
    active_low: Option<Vec<String>>,
    min_power: Option<f32>,
    max_power: Option<f32>,
    min_tolerance_w: Option<f32>,
    ramp_timeout_ms: Option<u64>,
    reflected_limit_w: Option<f32>,
    reflected_ms: Option<u64>,
    regulation: Option<String>,
    regulation_output: Option<String>,
    regulation_load_level: Option<String>,
    // throttle_valve
    pressure: Option<String>,
    position: Option<String>,
    open_output: Option<String>,
    close_output: Option<String>,
    min_tolerance: Option<f32>,
    travel_timeout_ms: Option<u64>,
    // every type with commands
    #[serde(default)]
    interlock: Vec<RawInterlock>,
}

impl RawDevice {
    /// Every optional key, and whether the file gave it.
    fn given(&self) -> [(&'static str, bool); 57] {
        [
            ("output", self.output.is_some()),
            ("on_fault", self.on_fault.is_some()),
            ("input_filter_ms", self.input_filter_ms.is_some()),
            ("normally", self.normally.is_some()),
            ("open_input", self.open_input.is_some()),
            ("closed_input", self.closed_input.is_some()),
            ("open_timeout_ms", self.open_timeout_ms.is_some()),
            ("close_timeout_ms", self.close_timeout_ms.is_some()),
            ("open_travel_ms", self.open_travel_ms.is_some()),
            ("close_travel_ms", self.close_travel_ms.is_some()),
            ("rest_input", self.rest_input.is_some()),
            ("actuated_input", self.actuated_input.is_some()),
            ("actuate_timeout_ms", self.actuate_timeout_ms.is_some()),
            ("return_timeout_ms", self.return_timeout_ms.is_some()),
            ("actuated_travel_ms", self.actuated_travel_ms.is_some()),
            ("rest_travel_ms", self.rest_travel_ms.is_some()),
            ("input", self.input.is_some()),
            ("conversion", self.conversion.is_some()),
            ("volts_per_decade", self.volts_per_decade.is_some()),
            ("offset_v", self.offset_v.is_some()),
            ("min", self.min.is_some()),
            ("max", self.max.is_some()),
            ("unit", self.unit.is_some()),
            ("setpoint", self.setpoint.is_some()),
            ("flow", self.flow.is_some()),
            ("full_scale", self.full_scale.is_some()),
            ("tolerance_pct", self.tolerance_pct.is_some()),
            ("settle_ms", self.settle_ms.is_some()),
            ("settle_timeout_ms", self.settle_timeout_ms.is_some()),
            ("deviation_ms", self.deviation_ms.is_some()),
            ("at_speed_input", self.at_speed_input.is_some()),
            ("accelerating_input", self.accelerating_input.is_some()),
            ("accel_timeout_ms", self.accel_timeout_ms.is_some()),
            ("rundown_ms", self.rundown_ms.is_some()),
            ("rf_on", self.rf_on.is_some()),
            ("forward", self.forward.is_some()),
            ("reflected", self.reflected.is_some()),
            ("rf_status", self.rf_status.is_some()),
            ("ac_on", self.ac_on.is_some()),
            ("overtemp", self.overtemp.is_some()),
            ("at_limit", self.at_limit.is_some()),
            ("active_low", self.active_low.is_some()),
            ("min_power", self.min_power.is_some()),
            ("max_power", self.max_power.is_some()),
            ("min_tolerance_w", self.min_tolerance_w.is_some()),
            ("ramp_timeout_ms", self.ramp_timeout_ms.is_some()),
            ("reflected_limit_w", self.reflected_limit_w.is_some()),
            ("reflected_ms", self.reflected_ms.is_some()),
            ("regulation", self.regulation.is_some()),
            ("regulation_output", self.regulation_output.is_some()),
            (
                "regulation_load_level",
                self.regulation_load_level.is_some(),
            ),
            ("pressure", self.pressure.is_some()),
            ("position", self.position.is_some()),
            ("open_output", self.open_output.is_some()),
            ("close_output", self.close_output.is_some()),
            ("min_tolerance", self.min_tolerance.is_some()),
            ("travel_timeout_ms", self.travel_timeout_ms.is_some()),
        ]
    }

    /// Refuse any key given that is not in `allowed`.
    fn only(&self, cx: &Ctx<'_>, allowed: &[&str]) -> Result<(), String> {
        match self
            .given()
            .into_iter()
            .find(|(k, given)| *given && !allowed.contains(k))
        {
            Some((k, _)) => Err(cx.key(k, format!("does not apply to type `{}`", self.ty))),
            None => Ok(()),
        }
    }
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
    d.only(
        cx,
        &[
            "input",
            "conversion",
            "volts_per_decade",
            "offset_v",
            "min",
            "max",
            "unit",
        ],
    )?;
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

/// A mass flow controller: an analog setpoint out, an analog flow in.
fn mfc_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(
        cx,
        &[
            "setpoint",
            "flow",
            "full_scale",
            "tolerance_pct",
            "settle_ms",
            "settle_timeout_ms",
            "deviation_ms",
            "on_fault",
            "unit",
        ],
    )?;
    let name = cx.required(
        "setpoint",
        d.setpoint.as_deref(),
        "an MFC writes its setpoint to an analog output",
    )?;
    let setpoint = cx.signal_of("setpoint", name, Direction::Output, SignalKind::Analog)?;
    let name = cx.required(
        "flow",
        d.flow.as_deref(),
        "an MFC reads its flow from an analog input",
    )?;
    let flow = cx.signal_of("flow", name, Direction::Input, SignalKind::Analog)?;
    let unit_of = |signal: usize| {
        cx.bus.signals[signal]
            .scale
            .as_ref()
            .map(|s| s.unit.clone())
            .unwrap_or_default()
    };
    let (out_unit, in_unit) = (unit_of(setpoint), unit_of(flow));
    if !out_unit.is_empty() && !in_unit.is_empty() && out_unit != in_unit {
        return Err(cx.key(
            "flow",
            format!("scaled in {in_unit}, but the setpoint is scaled in {out_unit}"),
        ));
    }
    let unit = d
        .unit
        .clone()
        .or_else(|| [out_unit, in_unit].into_iter().find(|u| !u.is_empty()))
        .unwrap_or_default();

    let full_scale = cx.required("full_scale", d.full_scale, "the largest setpoint")?;
    if !(full_scale.is_finite() && full_scale > 0.0) {
        return Err(cx.key("full_scale", "must be a number above zero"));
    }
    let pct = cx.required(
        "tolerance_pct",
        d.tolerance_pct,
        "how far from the setpoint, in % of full scale, the flow may be",
    )?;
    if !(pct.is_finite() && pct > 0.0 && pct <= 100.0) {
        return Err(cx.key("tolerance_pct", "must be above 0 and at most 100"));
    }
    let ms = |cx: &Ctx<'_>, key: &str, v: Option<u64>, why: &str| {
        cx.required(key, v, why).and_then(|ms| cx.duration(key, ms))
    };
    let settle = ms(
        cx,
        "settle_ms",
        d.settle_ms,
        "how long the flow must stay within tolerance",
    )?;
    let settle_timeout = ms(
        cx,
        "settle_timeout_ms",
        d.settle_timeout_ms,
        "how long settling may take",
    )?;
    if settle_timeout <= settle {
        return Err(cx.key("settle_timeout_ms", "must be longer than `settle_ms`"));
    }
    let deviation = ms(
        cx,
        "deviation_ms",
        d.deviation_ms,
        "how long the flow may be out of tolerance once settled",
    )?;
    let on_fault = match d.on_fault.as_deref() {
        None | Some("zero") => MfcOnFault::Zero,
        Some("hold") => MfcOnFault::Hold,
        Some(other) => {
            return Err(cx.key("on_fault", format!("`{other}` is not \"zero\" or \"hold\"")));
        }
    };
    Ok(DeviceSpec::Mfc {
        config: MfcConfig {
            full_scale,
            tolerance: full_scale * pct / 100.0,
            settle,
            settle_timeout,
            deviation,
            on_fault,
        },
        setpoint,
        flow,
        unit,
    })
}

/// A throttle valve on the MKS 153E's analog and TTL interface (D124):
/// a pressure set point out, pressure and position in, the open and close
/// lines out, and the two limit switches in, all required.
fn throttle_valve_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(
        cx,
        &[
            "setpoint",
            "pressure",
            "position",
            "open_output",
            "close_output",
            "open_input",
            "closed_input",
            "full_scale",
            "tolerance_pct",
            "min_tolerance",
            "settle_ms",
            "settle_timeout_ms",
            "deviation_ms",
            "travel_timeout_ms",
            "input_filter_ms",
            "on_fault",
        ],
    )?;
    let analog = |cx: &mut Ctx<'_>, key: &'static str, v: &Option<String>, dir, why: &str| {
        let name = cx.required(key, v.as_deref(), why)?;
        cx.signal_of(key, name, dir, SignalKind::Analog)
    };
    let digital = |cx: &mut Ctx<'_>, key: &'static str, v: &Option<String>, dir, why: &str| {
        let name = cx.required(key, v.as_deref(), why)?;
        cx.signal(key, name, dir)
    };
    let setpoint = analog(
        cx,
        "setpoint",
        &d.setpoint,
        Direction::Output,
        "the pressure set point, an analog output",
    )?;
    let pressure = analog(
        cx,
        "pressure",
        &d.pressure,
        Direction::Input,
        "the valve's pressure output, an analog input",
    )?;
    let position = analog(
        cx,
        "position",
        &d.position,
        Direction::Input,
        "the valve's position output, an analog input",
    )?;
    let open_output = digital(
        cx,
        "open_output",
        &d.open_output,
        Direction::Output,
        "the manual open line",
    )?;
    let close_output = digital(
        cx,
        "close_output",
        &d.close_output,
        Direction::Output,
        "the manual close line",
    )?;
    let open_input = digital(
        cx,
        "open_input",
        &d.open_input,
        Direction::Input,
        "the open limit switch",
    )?;
    let closed_input = digital(
        cx,
        "closed_input",
        &d.closed_input,
        Direction::Input,
        "the closed limit switch",
    )?;
    let unit_of = |signal: usize| {
        cx.bus.signals[signal]
            .scale
            .as_ref()
            .map(|s| s.unit.clone())
            .unwrap_or_default()
    };
    // Set point and pressure in one pressure unit, Torr when unscaled.
    let pressure_unit = |key: &str, signal: usize| {
        let text = unit_of(signal);
        if text.is_empty() {
            return Ok(PressureUnit::Torr);
        }
        PressureUnit::parse(&text).ok_or_else(|| {
            cx.key(
                key,
                format!(
                    "scaled in {text}, which is not a pressure unit; \
                     use Torr, mTorr, mbar, or Pa"
                ),
            )
        })
    };
    let unit = pressure_unit("setpoint", setpoint)?;
    let read_in = pressure_unit("pressure", pressure)?;
    if unit != read_in {
        return Err(cx.key(
            "pressure",
            format!(
                "scaled in {}, but the set point is scaled in {}",
                read_in.name(),
                unit.name()
            ),
        ));
    }
    let position_unit = unit_of(position);
    if !position_unit.is_empty() && position_unit != "%" {
        return Err(cx.key(
            "position",
            format!("scaled in {position_unit}; a position is in %"),
        ));
    }

    let positive = |cx: &Ctx<'_>, key: &str, v: Option<f32>, why: &str| {
        let v = cx.required(key, v, why)?;
        if v.is_finite() && v > 0.0 {
            Ok(v)
        } else {
            Err(cx.key(key, "must be a number above zero"))
        }
    };
    let full_scale = positive(
        cx,
        "full_scale",
        d.full_scale,
        "the transducer's full scale, in the set point's unit",
    )?;
    let tolerance_pct = positive(
        cx,
        "tolerance_pct",
        d.tolerance_pct,
        "how far the pressure may be from the set point, in % of it",
    )?;
    if tolerance_pct > 100.0 {
        return Err(cx.key("tolerance_pct", "must be above 0 and at most 100"));
    }
    let min_tolerance = positive(
        cx,
        "min_tolerance",
        d.min_tolerance,
        "the tightest tolerance, in the set point's unit",
    )?;
    let ms = |cx: &Ctx<'_>, key: &str, v: Option<u64>, why: &str| {
        cx.required(key, v, why).and_then(|ms| cx.duration(key, ms))
    };
    let settle = ms(
        cx,
        "settle_ms",
        d.settle_ms,
        "how long the pressure must stay within tolerance",
    )?;
    let settle_timeout = ms(
        cx,
        "settle_timeout_ms",
        d.settle_timeout_ms,
        "how long settling may take",
    )?;
    if settle_timeout <= settle {
        return Err(cx.key("settle_timeout_ms", "must be longer than `settle_ms`"));
    }
    let deviation = ms(
        cx,
        "deviation_ms",
        d.deviation_ms,
        "how long the pressure may be out of tolerance once settled",
    )?;
    let travel_timeout = ms(
        cx,
        "travel_timeout_ms",
        d.travel_timeout_ms,
        "how long the valve may take to reach a limit switch",
    )?;
    let input_filter = match d.input_filter_ms {
        None => BusDuration::from_millis(50),
        Some(ms) => cx.duration("input_filter_ms", ms)?,
    };
    match d.on_fault.as_deref() {
        None | Some("off") => {}
        Some(other) => {
            return Err(cx.key(
                "on_fault",
                format!("`{other}` is not \"off\": a throttle valve's outputs go off in a fault"),
            ));
        }
    }
    Ok(DeviceSpec::ThrottleValve {
        config: ThrottleValveConfig {
            full_scale,
            tolerance_pct,
            min_tolerance,
            settle,
            settle_timeout,
            deviation,
            travel_timeout,
            input_filter,
        },
        setpoint,
        pressure,
        position,
        open_output,
        close_output,
        open_input,
        closed_input,
        unit,
    })
}

/// A turbo pump: a start output, an at-speed input, and an optional
/// accelerating input.
fn turbo_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(
        cx,
        &[
            "output",
            "at_speed_input",
            "accelerating_input",
            "accel_timeout_ms",
            "rundown_ms",
            "on_fault",
            "input_filter_ms",
        ],
    )?;
    let name = cx.required("output", d.output.as_deref(), "the start output")?;
    let output = cx.signal("output", name, Direction::Output)?;
    let name = cx.required(
        "at_speed_input",
        d.at_speed_input.as_deref(),
        "a turbo pump says when it is at speed",
    )?;
    let at_speed_input = cx.signal("at_speed_input", name, Direction::Input)?;
    let accelerating_input = match d.accelerating_input.as_deref() {
        Some(name) => Some(cx.signal("accelerating_input", name, Direction::Input)?),
        None => None,
    };
    let accel_timeout = cx
        .required(
            "accel_timeout_ms",
            d.accel_timeout_ms,
            "how long the pump may take to reach speed",
        )
        .and_then(|ms| cx.duration("accel_timeout_ms", ms))?;
    let rundown = cx
        .required(
            "rundown_ms",
            d.rundown_ms,
            "how long the pump takes to stop; there is no input for it",
        )
        .and_then(|ms| cx.duration("rundown_ms", ms))?;
    let on_fault = match d.on_fault.as_deref() {
        None | Some("off") => TurboOnFault::Off,
        Some("hold") => TurboOnFault::Hold,
        Some(other) => {
            return Err(cx.key("on_fault", format!("`{other}` is not \"off\" or \"hold\"")));
        }
    };
    Ok(DeviceSpec::TurboPump {
        config: TurboConfig {
            accel_timeout,
            rundown,
            input_filter: BusDuration::from_millis(d.input_filter_ms.unwrap_or(50)),
            on_fault,
        },
        output,
        at_speed_input,
        accelerating_input,
    })
}

/// An RF generator: RF on and an analog setpoint out, forward and
/// reflected power in, and optional status inputs.
fn rf_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(
        cx,
        &[
            "rf_on",
            "setpoint",
            "forward",
            "reflected",
            "rf_status",
            "ac_on",
            "overtemp",
            "at_limit",
            "active_low",
            "min_power",
            "max_power",
            "tolerance_pct",
            "min_tolerance_w",
            "ramp_timeout_ms",
            "deviation_ms",
            "reflected_limit_w",
            "reflected_ms",
            "input_filter_ms",
            "unit",
            "regulation",
            "regulation_output",
            "regulation_load_level",
        ],
    )?;
    let name = cx.required("rf_on", d.rf_on.as_deref(), "the RF on output")?;
    let rf_on = cx.signal("rf_on", name, Direction::Output)?;
    let analog = |cx: &mut Ctx<'_>, key: &'static str, v: &Option<String>, dir, why: &str| {
        let name = cx.required(key, v.as_deref(), why)?;
        cx.signal_of(key, name, dir, SignalKind::Analog)
    };
    let setpoint = analog(
        cx,
        "setpoint",
        &d.setpoint,
        Direction::Output,
        "the power setpoint",
    )?;
    let forward = analog(cx, "forward", &d.forward, Direction::Input, "forward power")?;
    let reflected = analog(
        cx,
        "reflected",
        &d.reflected,
        Direction::Input,
        "reflected power",
    )?;
    let unit_of = |signal: usize| {
        cx.bus.signals[signal]
            .scale
            .as_ref()
            .map(|s| s.unit.clone())
            .unwrap_or_default()
    };
    let units: Vec<String> = [setpoint, forward, reflected]
        .into_iter()
        .map(unit_of)
        .filter(|u| !u.is_empty())
        .collect();
    if let Some(odd) = units.iter().find(|u| **u != units[0]) {
        return Err(cx.key(
            "setpoint",
            format!(
                "`setpoint`, `forward`, and `reflected` must be scaled in one unit; found {} and {odd}",
                units[0]
            ),
        ));
    }
    let unit = d
        .unit
        .clone()
        .or_else(|| units.first().cloned())
        .unwrap_or_else(|| "W".to_owned());

    let raw_status = [&d.rf_status, &d.ac_on, &d.overtemp, &d.at_limit];
    let mut status = [None; 4];
    for ((slot, key), name) in status.iter_mut().zip(RF_STATUS_INPUTS).zip(raw_status) {
        if let Some(name) = name {
            *slot = Some(cx.signal(key, name, Direction::Input)?);
        }
    }
    let mut active_low = [false; 4];
    for role in d.active_low.iter().flatten() {
        let Some(n) = RF_STATUS_INPUTS.iter().position(|r| r == role) else {
            return Err(cx.key(
                "active_low",
                format!("`{role}` is not one of {}", RF_STATUS_INPUTS.join(", ")),
            ));
        };
        if status[n].is_none() {
            return Err(cx.key("active_low", format!("`{role}` is not wired")));
        }
        active_low[n] = true;
    }

    let positive = |cx: &Ctx<'_>, key: &str, v: Option<f32>, why: &str| {
        let v = cx.required(key, v, why)?;
        if v.is_finite() && v > 0.0 {
            Ok(v)
        } else {
            Err(cx.key(key, "must be a number above zero"))
        }
    };
    let max_power = positive(cx, "max_power", d.max_power, "the largest setpoint, in W")?;
    let min_power = d.min_power.unwrap_or(0.0);
    if !(min_power.is_finite() && min_power >= 0.0 && min_power < max_power) {
        return Err(cx.key("min_power", "must be at least zero and below `max_power`"));
    }
    let tolerance_pct = positive(
        cx,
        "tolerance_pct",
        d.tolerance_pct,
        "how far forward power may be from the setpoint, in % of it",
    )?;
    let min_tolerance = positive(
        cx,
        "min_tolerance_w",
        d.min_tolerance_w,
        "the tightest tolerance, in W",
    )?;
    let reflected_limit = positive(
        cx,
        "reflected_limit_w",
        d.reflected_limit_w,
        "the highest reflected power allowed, in W",
    )?;
    let regulation = match d.regulation.as_deref() {
        None | Some("forward") => Regulation::Fixed(RfMode::Forward),
        Some("load") => Regulation::Fixed(RfMode::Load),
        Some("selectable") => Regulation::Selectable,
        Some(other) => {
            return Err(cx.key(
                "regulation",
                format!("`{other}` is not \"forward\", \"load\", or \"selectable\""),
            ));
        }
    };
    let mode_output = match (regulation, d.regulation_output.as_deref()) {
        (Regulation::Selectable, Some(name)) => {
            let signal = cx.signal("regulation_output", name, Direction::Output)?;
            let load_when_off = match d.regulation_load_level.as_deref() {
                None | Some("on") => false,
                Some("off") => true,
                Some(other) => {
                    return Err(cx.key(
                        "regulation_load_level",
                        format!("`{other}` is not \"on\" or \"off\""),
                    ));
                }
            };
            Some((signal, load_when_off))
        }
        (Regulation::Selectable, None) => {
            return Err(cx.key(
                "regulation_output",
                "missing; a selectable regulation needs the output that selects it",
            ));
        }
        (Regulation::Fixed(_), _) => {
            for (k, given) in [
                ("regulation_output", d.regulation_output.is_some()),
                ("regulation_load_level", d.regulation_load_level.is_some()),
            ] {
                if given {
                    return Err(cx.key(k, "applies only to `regulation = \"selectable\"`"));
                }
            }
            None
        }
    };
    let ms = |cx: &Ctx<'_>, key: &str, v: Option<u64>, why: &str| {
        cx.required(key, v, why).and_then(|ms| cx.duration(key, ms))
    };
    let ramp_timeout = ms(
        cx,
        "ramp_timeout_ms",
        d.ramp_timeout_ms,
        "how long a ramp may take",
    )?;
    let deviation = ms(
        cx,
        "deviation_ms",
        d.deviation_ms,
        "how long forward power may be out of tolerance once on",
    )?;
    let reflected_time = ms(
        cx,
        "reflected_ms",
        d.reflected_ms,
        "how long reflected power may be above its limit",
    )?;
    Ok(DeviceSpec::RfGenerator {
        config: RfConfig {
            min_power,
            max_power,
            tolerance_pct,
            min_tolerance,
            ramp_timeout,
            deviation,
            reflected_limit,
            reflected_time,
            input_filter: BusDuration::from_millis(d.input_filter_ms.unwrap_or(50)),
            regulation,
        },
        rf_on,
        setpoint,
        forward,
        reflected,
        status,
        active_low,
        mode_output,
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
        if s.name == vc_api::behavior::TOOL {
            return Err(
                "system `tool`: the name belongs to the tool itself, whose behaviors are in \
                 `tool.json`; give the system another name"
                    .to_owned(),
            );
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
    let mut raw_interlocks = Vec::new();
    for mut d in raw.device {
        raw_interlocks.push(std::mem::take(&mut d.interlock));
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
        } else if d.ty == "mfc" {
            mfc_spec(&mut cx, &d)?
        } else if d.ty == "turbo_pump" {
            turbo_spec(&mut cx, &d)?
        } else if d.ty == "rf_generator" {
            rf_spec(&mut cx, &d)?
        } else if d.ty == "throttle_valve" {
            throttle_valve_spec(&mut cx, &d)?
        } else {
            // The keys from `input` on belong to the other types.
            for (k, given) in d.given().into_iter().skip(16) {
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
                        format!(
                            "`{other}` is not \"valve\", \"two_position\", \"gauge\", \"mfc\", \
                             \"turbo_pump\", \"rf_generator\", or \"throttle_valve\""
                        ),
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
            interlocks: Vec::new(),
        });
    }
    // Interlocks last: a condition can name a device further down.
    for (index, raw) in raw_interlocks.iter().enumerate() {
        let resolved = interlocks::resolve(&out.devices, index, raw, bus)?;
        out.devices[index].interlocks = resolved;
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

    fn mfc_bus() -> ResolvedBus {
        resolve(
            "bench-mfc.toml",
            crate::BENCH_MFC_CONFIG,
            &Catalogue::builtin().unwrap(),
        )
        .unwrap()
    }

    fn mfc_with(from: &str, to: &str) -> String {
        let text = crate::BENCH_MFC_DEVICES;
        assert!(text.contains(from), "{from}");
        text.replace(from, to)
    }

    fn mfc_problem(text: &str) -> String {
        match resolve_devices("devices.toml", text, &mfc_bus()) {
            Err(Error::Devices { problem, .. }) => problem,
            other => panic!("expected a device error, got {other:?}"),
        }
    }

    #[test]
    fn an_mfc_resolves() {
        let bus = mfc_bus();
        let d = resolve_devices("d.toml", crate::BENCH_MFC_DEVICES, &bus).unwrap();
        let DeviceSpec::Mfc {
            config,
            setpoint,
            flow,
            unit,
        } = &d.devices[0].spec
        else {
            panic!("an MFC");
        };
        assert_eq!(*setpoint, bus.signal("ao.flow").unwrap());
        assert_eq!(*flow, bus.signal("ai.flow").unwrap());
        assert_eq!(unit, "sccm");
        assert_eq!(config.full_scale, 500.0);
        assert_eq!(config.tolerance, 10.0, "2 % of 500 sccm");
        assert_eq!(config.settle, BusDuration::from_millis(200));
        assert_eq!(config.settle_timeout, BusDuration::from_millis(3000));
        assert_eq!(config.deviation, BusDuration::from_millis(1000));
        assert_eq!(config.on_fault, MfcOnFault::Zero);
        assert_eq!(d.owner(*setpoint), Some(0));
        assert_eq!(d.owner(*flow), Some(0));

        // `on_fault` defaults to zero, and may hold.
        let text = mfc_with("on_fault = \"zero\"\n", "");
        let d = resolve_devices("d.toml", &text, &bus).unwrap();
        let DeviceSpec::Mfc { config, .. } = &d.devices[0].spec else {
            panic!("an MFC");
        };
        assert_eq!(config.on_fault, MfcOnFault::Zero);
        let text = mfc_with("\"zero\"", "\"hold\"");
        let d = resolve_devices("d.toml", &text, &bus).unwrap();
        let DeviceSpec::Mfc { config, .. } = &d.devices[0].spec else {
            panic!("an MFC");
        };
        assert_eq!(config.on_fault, MfcOnFault::Hold);
    }

    #[test]
    fn bad_mfcs_say_what_is_wrong() {
        for (from, to, key) in [
            ("setpoint = \"ao.flow\"\n", "", "key `setpoint`"),
            ("\"ao.flow\"", "\"ai.flow\"", "key `setpoint`"),
            ("\"ao.flow\"", "\"do.ch1\"", "key `setpoint`"),
            ("flow = \"ai.flow\"\n", "", "key `flow`"),
            ("\"ai.flow\"", "\"ai.ch2.value\"", "key `flow`"),
            ("full_scale = 500.0\n", "", "key `full_scale`"),
            ("full_scale = 500.0", "full_scale = 0.0", "key `full_scale`"),
            ("tolerance_pct = 2.0\n", "", "key `tolerance_pct`"),
            (
                "tolerance_pct = 2.0",
                "tolerance_pct = 0.0",
                "key `tolerance_pct`",
            ),
            (
                "tolerance_pct = 2.0",
                "tolerance_pct = 101.0",
                "key `tolerance_pct`",
            ),
            ("settle_ms = 200\n", "", "key `settle_ms`"),
            ("settle_ms = 200", "settle_ms = 10", "key `settle_ms`"),
            ("settle_timeout_ms = 3000\n", "", "key `settle_timeout_ms`"),
            (
                "settle_timeout_ms = 3000",
                "settle_timeout_ms = 200",
                "key `settle_timeout_ms`",
            ),
            ("deviation_ms = 1000\n", "", "key `deviation_ms`"),
            ("\"zero\"", "\"off\"", "key `on_fault`"),
            ("on_fault", "output = \"do.ch1\"\non_fault", "key `output`"),
            ("on_fault", "min = 1.0\non_fault", "key `min`"),
        ] {
            let p = mfc_problem(&mfc_with(from, to));
            assert!(
                p.contains("device `mfc1`") && p.contains(key),
                "{from} -> {to}: {p}"
            );
        }
        // The two ends must be in the same unit.
        let p = mfc_problem(&mfc_with("\"ai.flow\"", "\"ai.ch2.value\""));
        assert!(p.contains("scaled in V") && p.contains("sccm"), "{p}");
        // MFC keys on another type.
        let p = problem(&valve_with("on_fault", "settle_ms = 200\non_fault"));
        assert!(
            p.contains("key `settle_ms`") && p.contains("type `valve`"),
            "{p}"
        );
        let p = problem(&gauge_with(
            "min = 1e-4",
            "min = 1e-4\nflow = \"ai.ch1.value\"",
        ));
        assert!(
            p.contains("key `flow`") && p.contains("type `gauge`"),
            "{p}"
        );
    }

    fn turbo_with(from: &str, to: &str) -> String {
        let text = crate::BENCH_TURBO_DEVICES;
        assert!(text.contains(from), "{from}");
        text.replace(from, to)
    }

    #[test]
    fn a_turbo_pump_resolves() {
        let bus = bus();
        let d = resolve_devices("d.toml", crate::BENCH_TURBO_DEVICES, &bus).unwrap();
        let DeviceSpec::TurboPump {
            config,
            output,
            at_speed_input,
            accelerating_input,
        } = &d.devices[0].spec
        else {
            panic!("a turbo pump");
        };
        assert_eq!(*output, bus.signal("do.ch4").unwrap());
        assert_eq!(*at_speed_input, bus.signal("di.ch6").unwrap());
        assert_eq!(*accelerating_input, bus.signal("di.ch7"));
        assert_eq!(config.accel_timeout, BusDuration::from_millis(5000));
        assert_eq!(config.rundown, BusDuration::from_millis(2000));
        assert_eq!(config.input_filter, BusDuration::from_millis(50));
        assert_eq!(config.on_fault, TurboOnFault::Off);
        for s in [*output, *at_speed_input] {
            assert_eq!(d.owner(s), Some(0));
        }

        // No accelerating input, `on_fault` left out (off), and hold.
        let text =
            turbo_with("accelerating_input = \"di.ch7\"\n", "").replace("on_fault = \"off\"\n", "");
        let d = resolve_devices("d.toml", &text, &bus).unwrap();
        let DeviceSpec::TurboPump {
            config,
            accelerating_input,
            ..
        } = &d.devices[0].spec
        else {
            panic!("a turbo pump");
        };
        assert_eq!(
            (*accelerating_input, config.on_fault),
            (None, TurboOnFault::Off)
        );
        let d = resolve_devices("d.toml", &turbo_with("\"off\"", "\"hold\""), &bus).unwrap();
        let DeviceSpec::TurboPump { config, .. } = &d.devices[0].spec else {
            panic!("a turbo pump");
        };
        assert_eq!(config.on_fault, TurboOnFault::Hold);
    }

    #[test]
    fn bad_turbo_pumps_say_what_is_wrong() {
        for (from, to, key) in [
            ("output = \"do.ch4\"\n", "", "key `output`"),
            ("\"do.ch4\"", "\"di.ch4\"", "key `output`"),
            ("\"do.ch4\"", "\"ao.ch1.value\"", "key `output`"),
            ("at_speed_input = \"di.ch6\"\n", "", "key `at_speed_input`"),
            ("\"di.ch6\"", "\"do.ch6\"", "key `at_speed_input`"),
            ("\"di.ch7\"", "\"di.ch6\"", "key `accelerating_input`"),
            ("accel_timeout_ms = 5000\n", "", "key `accel_timeout_ms`"),
            (
                "accel_timeout_ms = 5000",
                "accel_timeout_ms = 0",
                "key `accel_timeout_ms`",
            ),
            ("rundown_ms = 2000\n", "", "key `rundown_ms`"),
            ("\"off\"", "\"on\"", "key `on_fault`"),
            (
                "on_fault",
                "normally = \"closed\"\non_fault",
                "key `normally`",
            ),
            ("on_fault", "settle_ms = 100\non_fault", "key `settle_ms`"),
        ] {
            let p = problem(&turbo_with(from, to));
            assert!(
                p.contains("device `tmp1`") && p.contains(key),
                "{from} -> {to}: {p}"
            );
        }
        let p = problem(&valve_with("on_fault", "rundown_ms = 100\non_fault"));
        assert!(
            p.contains("key `rundown_ms`") && p.contains("type `valve`"),
            "{p}"
        );
    }

    fn rf_bus() -> ResolvedBus {
        resolve(
            "bench-rf.toml",
            crate::BENCH_RF_CONFIG,
            &Catalogue::builtin().unwrap(),
        )
        .unwrap()
    }

    fn rf_with(from: &str, to: &str) -> String {
        let text = crate::BENCH_RF_DEVICES;
        assert!(text.contains(from), "{from}");
        text.replace(from, to)
    }

    fn rf_problem(text: &str) -> String {
        match resolve_devices("devices.toml", text, &rf_bus()) {
            Err(Error::Devices { problem, .. }) => problem,
            other => panic!("expected a device error, got {other:?}"),
        }
    }

    #[test]
    fn an_rf_generator_resolves() {
        let bus = rf_bus();
        let d = resolve_devices("d.toml", crate::BENCH_RF_DEVICES, &bus).unwrap();
        let DeviceSpec::RfGenerator {
            config,
            rf_on,
            setpoint,
            forward,
            reflected,
            status,
            active_low,
            mode_output,
            unit,
        } = &d.devices[0].spec
        else {
            panic!("an RF generator");
        };
        assert_eq!(*rf_on, bus.signal("do.ch5").unwrap());
        assert_eq!(*mode_output, Some((bus.signal("do.ch6").unwrap(), false)));
        assert_eq!(config.regulation, Regulation::Selectable);
        assert_eq!(*setpoint, bus.signal("ao.setpoint").unwrap());
        assert_eq!(*forward, bus.signal("ai.forward").unwrap());
        assert_eq!(*reflected, bus.signal("ai.reflected").unwrap());
        let wired: Vec<_> = ["di.ch5", "di.ch6", "di.ch7", "di.ch8"]
            .iter()
            .map(|n| bus.signal(n))
            .collect();
        assert_eq!(status.to_vec(), wired);
        assert_eq!(*active_low, [false; 4]);
        assert_eq!(unit, "W");
        assert_eq!((config.min_power, config.max_power), (6.25, 1250.0));
        assert_eq!((config.tolerance_pct, config.min_tolerance), (2.0, 5.0));
        assert_eq!(config.ramp_timeout, BusDuration::from_millis(3000));
        assert_eq!(config.deviation, BusDuration::from_millis(1000));
        assert_eq!(config.reflected_limit, 100.0);
        assert_eq!(config.reflected_time, BusDuration::from_millis(500));
        assert_eq!(config.input_filter, BusDuration::from_millis(50));
        assert_eq!(d.devices[0].signals().len(), 9);

        // Optional inputs left out, and one active low.
        let text = rf_with("at_limit = \"di.ch8\"\n", "")
            .replace("ac_on = \"di.ch6\"\n", "")
            .replace(
                "# active_low = [\"overtemp\"]",
                "active_low = [\"overtemp\"]",
            );
        let d = resolve_devices("d.toml", &text, &bus).unwrap();
        let DeviceSpec::RfGenerator {
            status, active_low, ..
        } = &d.devices[0].spec
        else {
            panic!("an RF generator");
        };
        assert_eq!((status[1], status[3]), (None, None));
        assert_eq!(*active_low, [false, false, true, false]);
    }

    #[test]
    fn an_rf_generator_regulation_is_forward_load_or_selectable() {
        let bus = rf_bus();
        let selectable = "regulation = \"selectable\"\nregulation_output = \"do.ch6\"\n";
        let fixed = |mode: &str| rf_with(selectable, &format!("regulation = \"{mode}\"\n"));
        for (text, regulation) in [
            (rf_with(selectable, ""), Regulation::Fixed(RfMode::Forward)),
            (fixed("forward"), Regulation::Fixed(RfMode::Forward)),
            (fixed("load"), Regulation::Fixed(RfMode::Load)),
        ] {
            let d = resolve_devices("d.toml", &text, &bus).unwrap();
            let DeviceSpec::RfGenerator {
                config,
                mode_output,
                ..
            } = &d.devices[0].spec
            else {
                panic!("an RF generator");
            };
            assert_eq!((config.regulation, *mode_output), (regulation, None));
        }
        let inverted = rf_with(
            selectable,
            &format!("{selectable}regulation_load_level = \"off\"\n"),
        );
        let d = resolve_devices("d.toml", &inverted, &bus).unwrap();
        let DeviceSpec::RfGenerator { mode_output, .. } = &d.devices[0].spec else {
            panic!("an RF generator");
        };
        assert_eq!(*mode_output, Some((bus.signal("do.ch6").unwrap(), true)));

        for (text, key) in [
            (rf_with("\"selectable\"", "\"pulsed\""), "key `regulation`"),
            (
                rf_with("regulation_output = \"do.ch6\"\n", ""),
                "key `regulation_output`",
            ),
            (
                rf_with("\"selectable\"", "\"load\""),
                "key `regulation_output`",
            ),
            (
                rf_with(
                    "\"do.ch6\"\n",
                    "\"do.ch6\"\nregulation_load_level = \"high\"\n",
                ),
                "key `regulation_load_level`",
            ),
        ] {
            let p = rf_problem(&text);
            assert!(p.contains(key), "{p}");
        }
    }

    #[test]
    fn bad_rf_generators_say_what_is_wrong() {
        for (from, to, key) in [
            ("rf_on = \"do.ch5\"\n", "", "key `rf_on`"),
            ("\"do.ch5\"", "\"ao.reflected_play\"", "key `rf_on`"),
            ("setpoint = \"ao.setpoint\"\n", "", "key `setpoint`"),
            ("forward = \"ai.forward\"\n", "", "key `forward`"),
            ("\"ai.forward\"", "\"ao.setpoint\"", "key `forward`"),
            ("reflected = \"ai.reflected\"\n", "", "key `reflected`"),
            ("\"di.ch6\"", "\"di.ch5\"", "key `ac_on`"),
            ("max_power = 1250.0\n", "", "key `max_power`"),
            ("min_power = 6.25", "min_power = 2000.0", "key `min_power`"),
            ("tolerance_pct = 2.0\n", "", "key `tolerance_pct`"),
            ("min_tolerance_w = 5.0\n", "", "key `min_tolerance_w`"),
            ("ramp_timeout_ms = 3000\n", "", "key `ramp_timeout_ms`"),
            ("deviation_ms = 1000\n", "", "key `deviation_ms`"),
            ("reflected_limit_w = 100.0\n", "", "key `reflected_limit_w`"),
            ("reflected_ms = 500\n", "", "key `reflected_ms`"),
            (
                "# active_low = [\"overtemp\"]",
                "active_low = [\"interlock\"]",
                "key `active_low`",
            ),
            (
                "max_power",
                "on_fault = \"hold\"\nmax_power",
                "key `on_fault`",
            ),
        ] {
            let p = rf_problem(&rf_with(from, to));
            assert!(
                p.contains("device `rf1`") && p.contains(key),
                "{from} -> {to}: {p}"
            );
        }
        // An active-low input must be wired.
        let text = rf_with("at_limit = \"di.ch8\"\n", "").replace(
            "# active_low = [\"overtemp\"]",
            "active_low = [\"at_limit\"]",
        );
        assert!(rf_problem(&text).contains("not wired"));
        // Every power signal in one unit.
        let text = BENCH_CONFIG.to_owned();
        let bus = resolve("bench.toml", &text, &Catalogue::builtin().unwrap()).unwrap();
        let mixed = crate::BENCH_RF_DEVICES
            .replace("\"ao.setpoint\"", "\"ao.ch1.value\"")
            .replace("\"ai.forward\"", "\"ai.ch1.value\"")
            .replace("\"ai.reflected\"", "\"ai.ch2.value\"");
        let d = resolve_devices("d.toml", &mixed, &bus).unwrap();
        let DeviceSpec::RfGenerator { unit, .. } = &d.devices[0].spec else {
            panic!("an RF generator");
        };
        assert_eq!(unit, "V", "all three in V is one unit");
    }

    /// The demo tool's throttle valve alone, on the demo bus (D124).
    const APC: &str = r#"
[[device]]
name = "apc"
system = "chamber"
type = "throttle_valve"
setpoint = "ao_rf.apc_setpoint"
pressure = "ai_apc.pressure"
position = "ai_apc.position"
open_output = "do_h2.apc_open"
close_output = "do_h2.apc_close"
open_input = "di_rf.apc_open"
closed_input = "di_rf.apc_closed"
full_scale = 1000.0
tolerance_pct = 5.0
min_tolerance = 1.0
settle_ms = 500
settle_timeout_ms = 10000
deviation_ms = 2000
travel_timeout_ms = 3000
"#;

    fn demo_bus() -> ResolvedBus {
        resolve("bus.toml", crate::DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap()
    }

    fn apc_problem(text: &str) -> String {
        match resolve_devices("devices.toml", text, &demo_bus()) {
            Err(Error::Devices { problem, .. }) => problem,
            other => panic!("expected a device error, got {other:?}"),
        }
    }

    #[test]
    fn a_throttle_valve_resolves() {
        let bus = demo_bus();
        let d = resolve_devices("devices.toml", APC, &bus).unwrap();
        let apc = &d.devices[0];
        let DeviceSpec::ThrottleValve {
            config,
            setpoint,
            open_output,
            closed_input,
            ..
        } = &apc.spec
        else {
            panic!("a throttle valve: {:?}", apc.spec);
        };
        assert_eq!(
            *config,
            ThrottleValveConfig {
                full_scale: 1000.0,
                tolerance_pct: 5.0,
                min_tolerance: 1.0,
                settle: BusDuration::from_millis(500),
                settle_timeout: BusDuration::from_millis(10000),
                deviation: BusDuration::from_millis(2000),
                travel_timeout: BusDuration::from_millis(3000),
                input_filter: BusDuration::from_millis(50),
            }
        );
        assert_eq!(bus.signals[*setpoint].name, "ao_rf.apc_setpoint");
        assert_eq!(bus.signals[*open_output].name, "do_h2.apc_open");
        assert_eq!(bus.signals[*closed_input].name, "di_rf.apc_closed");
        let roles: Vec<_> = apc.signals().iter().map(|(r, _)| *r).collect();
        assert_eq!(
            roles,
            [
                "setpoint",
                "pressure",
                "position",
                "open_output",
                "close_output",
                "open_input",
                "closed_input"
            ]
        );
        assert_eq!(apc.unit(), Some("mTorr"));
        let place = vc_api::ValuePlace::Command(vc_api::DeviceCommand::SetPressure(0.0));
        assert_eq!(apc.value_range(place), Some((0.0, 1000.0)));
        assert_eq!(apc.kind(), vc_api::DeviceKind::ThrottleValve);
    }

    #[test]
    fn bad_throttle_valves_say_what_is_wrong() {
        for (from, to, key) in [
            ("setpoint = \"ao_rf.apc_setpoint\"\n", "", "key `setpoint`"),
            ("pressure = \"ai_apc.pressure\"\n", "", "key `pressure`"),
            ("position = \"ai_apc.position\"\n", "", "key `position`"),
            (
                "open_output = \"do_h2.apc_open\"\n",
                "",
                "key `open_output`",
            ),
            (
                "close_output = \"do_h2.apc_close\"\n",
                "",
                "key `close_output`",
            ),
            ("open_input = \"di_rf.apc_open\"\n", "", "key `open_input`"),
            (
                "closed_input = \"di_rf.apc_closed\"\n",
                "",
                "key `closed_input`",
            ),
            (
                "\"ai_apc.pressure\"",
                "\"di_rf.apc_open\"",
                "key `pressure`",
            ),
            (
                "\"do_h2.apc_close\"",
                "\"do_h2.apc_open\"",
                "key `close_output`",
            ),
            (
                "\"ai_apc.position\"",
                "\"ai_apc.pressure\"",
                "key `position`",
            ),
            // Scaled in another unit.
            (
                "\"ai_apc.pressure\"",
                "\"ai_mfc.ar_flow\"",
                "key `pressure`",
            ),
            (
                "\"ai_apc.position\"",
                "\"ai_apc.pressure\"",
                "key `position`",
            ),
            ("full_scale = 1000.0\n", "", "key `full_scale`"),
            (
                "full_scale = 1000.0",
                "full_scale = -1.0",
                "key `full_scale`",
            ),
            ("tolerance_pct = 5.0\n", "", "key `tolerance_pct`"),
            (
                "tolerance_pct = 5.0",
                "tolerance_pct = 120.0",
                "key `tolerance_pct`",
            ),
            ("min_tolerance = 1.0\n", "", "key `min_tolerance`"),
            ("settle_ms = 500\n", "", "key `settle_ms`"),
            (
                "settle_timeout_ms = 10000",
                "settle_timeout_ms = 400",
                "key `settle_timeout_ms`",
            ),
            ("deviation_ms = 2000\n", "", "key `deviation_ms`"),
            ("travel_timeout_ms = 3000\n", "", "key `travel_timeout_ms`"),
            (
                "travel_timeout_ms = 3000",
                "travel_timeout_ms = 5",
                "key `travel_timeout_ms`",
            ),
            (
                "full_scale",
                "on_fault = \"hold\"\nfull_scale",
                "key `on_fault`",
            ),
            (
                "full_scale",
                "flow = \"ai_mfc.ar_flow\"\nfull_scale",
                "key `flow`",
            ),
            (
                "full_scale",
                "rundown_ms = 100\nfull_scale",
                "key `rundown_ms`",
            ),
        ] {
            assert!(APC.contains(from), "{from}");
            let p = apc_problem(&APC.replace(from, to));
            assert!(
                p.contains("device `chamber.apc`") && p.contains(key),
                "{from} -> {to}: {p}"
            );
        }
        // Set point and pressure in one unit.
        let torr = crate::DEMO_BUS.replace(
            "name = \"pressure\"\nscale = { raw = [0, 32767], eng = [0.0, 1000.0], unit = \"mTorr\" }",
            "name = \"pressure\"\nscale = { raw = [0, 32767], eng = [0.0, 1.0], unit = \"Torr\" }",
        );
        assert_ne!(torr, crate::DEMO_BUS);
        let bus = resolve("bus.toml", &torr, &Catalogue::builtin().unwrap()).unwrap();
        match resolve_devices("devices.toml", APC, &bus) {
            Err(Error::Devices { problem, .. }) => assert!(
                problem.contains("key `pressure`")
                    && problem.contains("scaled in Torr, but the set point is scaled in mTorr"),
                "{problem}"
            ),
            other => panic!("expected a device error, got {other:?}"),
        }
        // Unscaled, both are Torr.
        let raw = crate::DEMO_BUS
            .replace(", unit = \"mTorr\" }", ", unit = \"\" }")
            .replace(
                "eng = [0.0, 1000.0], unit = \"\"",
                "eng = [0.0, 10.0], unit = \"\"",
            );
        let bus = resolve("bus.toml", &raw, &Catalogue::builtin().unwrap()).unwrap();
        let d = resolve_devices("devices.toml", APC, &bus).unwrap();
        assert_eq!(d.devices[0].unit(), Some("Torr"));
        // `on_fault = "off"` is the one choice, and may be given.
        let off = APC.replace("full_scale", "on_fault = \"off\"\nfull_scale");
        assert!(resolve_devices("devices.toml", &off, &demo_bus()).is_ok());
    }

    #[test]
    fn a_throttle_valves_keys_are_refused_on_another_type() {
        let mfc = "[[device]]\nname = \"m\"\ntype = \"mfc\"\nsetpoint = \"ao.ar_setpoint\"\n\
                   flow = \"ai_mfc.ar_flow\"\nfull_scale = 200.0\ntolerance_pct = 2.0\n\
                   settle_ms = 300\nsettle_timeout_ms = 5000\ndeviation_ms = 1000\n";
        assert!(resolve_devices("devices.toml", mfc, &demo_bus()).is_ok());
        for key in [
            "pressure = \"ai_apc.pressure\"",
            "position = \"ai_apc.position\"",
            "open_output = \"do_h2.apc_open\"",
            "close_output = \"do_h2.apc_close\"",
            "min_tolerance = 1.0",
            "travel_timeout_ms = 3000",
        ] {
            let p = apc_problem(&format!("{mfc}{key}\n"));
            let name = key.split(' ').next().unwrap();
            assert!(
                p.contains(&format!("key `{name}`")) && p.contains("does not apply"),
                "{key}: {p}"
            );
        }
        // On a valve, whose keys before `input` it shares.
        let valve = "[[device]]\nname = \"v\"\ntype = \"valve\"\nnormally = \"closed\"\n\
                     output = \"do.ch8\"\nopen_travel_ms = 100\nclose_travel_ms = 100\n\
                     on_fault = \"off\"\ntravel_timeout_ms = 3000\n";
        assert!(apc_problem(valve).contains("key `travel_timeout_ms`"));
    }

    #[test]
    fn the_bench_throttle_valve_resolves_on_the_bench_wires() {
        let bus = resolve(
            "bench-apc.toml",
            crate::BENCH_APC_CONFIG,
            &Catalogue::builtin().unwrap(),
        )
        .unwrap();
        let d = resolve_devices("bench-apc-devices.toml", crate::BENCH_APC_DEVICES, &bus).unwrap();
        assert_eq!(d.devices.len(), 1);
        let apc = &d.devices[0];
        let names: Vec<(&str, &str)> = apc
            .signals()
            .into_iter()
            .map(|(role, s)| (role, bus.signals[s].name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("setpoint", "ao.setpoint"),
                ("pressure", "ai.pressure"),
                ("position", "ai.position"),
                ("open_output", "relay.ch1"),
                ("close_output", "relay.ch2"),
                ("open_input", "di.ch2"),
                ("closed_input", "di.ch3"),
            ]
        );
        assert_eq!(apc.unit(), Some("mTorr"));
        assert!(apc.interlocks.is_empty(), "commented out");
        // No EL3314: the bench as it is now.
        assert!(bus.slaves.iter().all(|s| s.terminal.name != "EL3314"));
    }
}
