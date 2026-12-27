//! The device file: which devices exist, their timeouts and fault
//! behaviour, and which bus signals each is connected to.

use serde::Deserialize;
use vc_api::DeviceKind;
use vc_device::{
    BusDuration, ContactorConfig, ContactorSensing, CryoConfig, CryoOnFault, DriveConfig,
    GaugeConfig, GaugeConversion, GenevaConfig, GenevaCount, GenevaReverse, MAX_POCKETS, MfcConfig,
    MfcOnFault, Normally, OnFault, PocketCodes, PressureUnit, Regulation, RfConfig, RfMatchConfig,
    RfMatchPositioning, RfMode, TemperatureConfig, TemperatureOnFault, ThrottleValveConfig,
    TurboConfig, TurboOnFault, TwoPositionConfig, ValveConfig,
};

use crate::device_keys::{KeyDefault, KeyNeed, KeyType, device_key};
use crate::interlocks::{self, RawInterlock, ResolvedInterlock};
use crate::{CURVE_UNIT, Curve, Direction, Error, ResolvedBus, SignalKind};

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
    /// A temperature controller (Goal 17, D180), in °C through its scales.
    TemperatureController {
        config: TemperatureConfig,
        /// Analog output.
        setpoint: usize,
        /// Analog input.
        temperature: usize,
        /// Digital output: run or stop.
        run_output: usize,
        alarm_input: Option<usize>,
        /// Analog input in %, shown only.
        power: Option<usize>,
    },
    /// A contactor (Goal 17, D182).
    Contactor {
        config: ContactorConfig,
        output: usize,
        /// Its auxiliary contact, on while it is closed.
        contact_input: Option<usize>,
    },
    /// A matching network that tunes by itself (Goal 19, D192), its
    /// positions in % of travel through their scales.
    RfMatch {
        config: RfMatchConfig,
        /// Digital output: on to hold, off to leave it to tune.
        hold: usize,
        /// Analog outputs, load then tune; both, or a match that holds
        /// where it is.
        setpoints: Option<[usize; 2]>,
        /// Analog inputs, load then tune.
        positions: [usize; 2],
        /// Optional digital inputs, in [`MATCH_STATUS_INPUTS`] order.
        status: [Option<usize>; 2],
        /// Which of `status` read 0 when asserted.
        active_low: [bool; 2],
        /// Optional analog inputs in volts, in [`MATCH_READINGS`] order,
        /// shown only.
        readings: [Option<usize>; 3],
    },
    /// A cryo pump (Goal 21, D202), in K.
    CryoPump {
        config: CryoConfig,
        /// Digital output.
        compressor: usize,
        /// Analog input: volts with `curve`, K through its scale without.
        temperature: usize,
        curve: Option<Curve>,
        /// Digital input: on while the compressor runs.
        running_input: Option<usize>,
    },
    /// A Geneva indexer (Goal 21, D205).
    GenevaIndexer {
        config: GenevaConfig,
        /// Digital output: the motor.
        run: usize,
        /// Digital output: on, the motor turns the other way.
        reverse: Option<usize>,
        /// Digital input.
        index_input: usize,
        /// Digital inputs, the lowest bit first: 1 to
        /// [`MAX_POSITION_INPUTS`].
        position_inputs: Vec<usize>,
    },
    /// A rotation drive (Goal 21, D206), in the unit its output is scaled to.
    RotationDrive {
        config: DriveConfig,
        /// Analog output.
        speed: usize,
        /// Digital input.
        turn_input: usize,
        unit: String,
    },
}

/// The most pocket sensors an indexer has: enough for its most pockets.
pub const MAX_POSITION_INPUTS: usize = 5;

/// The warmest temperature a cryo pump with no curve is asked about, in K:
/// well above what one is ever baked at.
pub const MAX_KELVIN: f32 = 400.0;

/// The coldest, below which its state machine believes no reading.
pub const MIN_KELVIN: f32 = vc_device::COLDEST_KELVIN;

/// The temperatures a cryo pump can read: its curve's, or 1 K to
/// [`MAX_KELVIN`].
fn kelvin_range(curve: Option<&Curve>) -> (f32, f32) {
    curve.map_or((MIN_KELVIN, MAX_KELVIN), Curve::range)
}

/// The unit of every temperature.
pub const TEMPERATURE_UNIT: &str = "°C";

/// The RF generator's optional status inputs, in the order of
/// `DeviceSpec::RfGenerator::status`.
pub const RF_STATUS_INPUTS: [&str; 4] = ["rf_status", "ac_on", "overtemp", "at_limit"];

/// An RF match's optional status inputs, in the order of
/// `DeviceSpec::RfMatch::status`.
pub const MATCH_STATUS_INPUTS: [&str; 2] = ["tuning", "failed"];

/// An RF match's optional readings, in the order of
/// `DeviceSpec::RfMatch::readings`.
pub const MATCH_READINGS: [&str; 3] = ["dc_bias", "mag_error", "phase_error"];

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
            (DeviceSpec::TemperatureController { config, .. }, P::Threshold) => {
                Some((config.min, config.max))
            }
            (DeviceSpec::ThrottleValve { config, .. }, P::Command(C::SetPressure(_))) => {
                Some((0.0, config.full_scale))
            }
            (
                DeviceSpec::TemperatureController { config, .. },
                P::Command(C::SetTemperature(_)),
            ) => Some((config.min, config.max)),
            (
                DeviceSpec::RfMatch {
                    setpoints: Some(_), ..
                },
                P::Command(C::SetLoad(_) | C::SetTune(_)),
            ) => Some((0.0, 100.0)),
            (DeviceSpec::CryoPump { curve, .. }, P::Threshold) => {
                Some(kelvin_range(curve.as_ref()))
            }
            (DeviceSpec::GenevaIndexer { config, .. }, P::Command(C::GoTo(_))) => {
                Some((1.0, f32::from(config.codes.count())))
            }
            (DeviceSpec::RotationDrive { config, .. }, P::Command(C::StartAt(_))) => {
                Some((config.min_speed, config.max_speed))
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
            DeviceSpec::TemperatureController { .. } => Some(TEMPERATURE_UNIT),
            DeviceSpec::RfMatch { .. } => Some("%"),
            DeviceSpec::CryoPump { .. } => Some(CURVE_UNIT),
            DeviceSpec::RotationDrive { unit, .. } => Some(unit),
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
            DeviceSpec::TemperatureController {
                setpoint,
                temperature,
                run_output,
                alarm_input,
                power,
                ..
            } => {
                v.push(("setpoint", *setpoint));
                v.push(("temperature", *temperature));
                v.push(("run_output", *run_output));
                v.extend(alarm_input.map(|s| ("alarm_input", s)));
                v.extend(power.map(|s| ("power", s)));
            }
            DeviceSpec::Contactor {
                output,
                contact_input,
                ..
            } => {
                v.push(("output", *output));
                v.extend(contact_input.map(|s| ("contact_input", s)));
            }
            DeviceSpec::RfMatch {
                hold,
                setpoints,
                positions,
                status,
                readings,
                ..
            } => {
                v.push(("hold", *hold));
                if let Some([load, tune]) = setpoints {
                    v.push(("load_setpoint", *load));
                    v.push(("tune_setpoint", *tune));
                }
                v.push(("load_position", positions[0]));
                v.push(("tune_position", positions[1]));
                for (role, s) in MATCH_STATUS_INPUTS.iter().zip(status) {
                    v.extend(s.map(|s| (*role, s)));
                }
                for (role, s) in MATCH_READINGS.iter().zip(readings) {
                    v.extend(s.map(|s| (*role, s)));
                }
            }
            DeviceSpec::GenevaIndexer {
                run,
                reverse,
                index_input,
                position_inputs,
                ..
            } => {
                v.push(("run", *run));
                v.extend(reverse.map(|s| ("reverse", s)));
                v.push(("index_input", *index_input));
                v.extend(position_inputs.iter().map(|s| ("position_inputs", *s)));
            }
            DeviceSpec::RotationDrive {
                speed, turn_input, ..
            } => {
                v.push(("speed", *speed));
                v.push(("turn_input", *turn_input));
            }
            DeviceSpec::CryoPump {
                compressor,
                temperature,
                running_input,
                ..
            } => {
                v.push(("compressor", *compressor));
                v.push(("temperature", *temperature));
                v.extend(running_input.map(|s| ("running_input", s)));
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
    // temperature_controller
    temperature: Option<String>,
    run_output: Option<String>,
    alarm_input: Option<String>,
    power: Option<String>,
    tolerance: Option<f32>,
    // contactor
    contact_input: Option<String>,
    timeout_ms: Option<u64>,
    switch_ms: Option<u64>,
    // rf_match
    hold: Option<String>,
    load_setpoint: Option<String>,
    tune_setpoint: Option<String>,
    load_position: Option<String>,
    tune_position: Option<String>,
    tuning: Option<String>,
    failed: Option<String>,
    dc_bias: Option<String>,
    mag_error: Option<String>,
    phase_error: Option<String>,
    load_preset: Option<f32>,
    tune_preset: Option<f32>,
    move_timeout_ms: Option<u64>,
    // cryo_pump
    compressor: Option<String>,
    curve: Option<String>,
    running_input: Option<String>,
    cold_below_k: Option<f32>,
    warm_above_k: Option<f32>,
    cooldown_timeout_ms: Option<u64>,
    warm_ms: Option<u64>,
    // geneva_indexer
    run: Option<String>,
    reverse: Option<String>,
    index_input: Option<String>,
    position_inputs: Option<Vec<String>>,
    codes: Option<Vec<u32>>,
    forward_counts: Option<String>,
    step_timeout_ms: Option<u64>,
    leave_ms: Option<u64>,
    reverse_wait_ms: Option<u64>,
    shortest: Option<bool>,
    // rotation_drive
    speed: Option<String>,
    turn_input: Option<String>,
    min_speed: Option<f32>,
    start_timeout_ms: Option<u64>,
    turn_timeout_ms: Option<u64>,
    stop_ms: Option<u64>,
    park_speed: Option<f32>,
    // every type with commands
    #[serde(default)]
    interlock: Vec<RawInterlock>,
}

impl RawDevice {
    /// Every optional key, and whether the file gave it.
    fn given(&self) -> [(&'static str, bool); 102] {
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
            ("temperature", self.temperature.is_some()),
            ("run_output", self.run_output.is_some()),
            ("alarm_input", self.alarm_input.is_some()),
            ("power", self.power.is_some()),
            ("tolerance", self.tolerance.is_some()),
            ("contact_input", self.contact_input.is_some()),
            ("timeout_ms", self.timeout_ms.is_some()),
            ("switch_ms", self.switch_ms.is_some()),
            ("hold", self.hold.is_some()),
            ("load_setpoint", self.load_setpoint.is_some()),
            ("tune_setpoint", self.tune_setpoint.is_some()),
            ("load_position", self.load_position.is_some()),
            ("tune_position", self.tune_position.is_some()),
            ("tuning", self.tuning.is_some()),
            ("failed", self.failed.is_some()),
            ("dc_bias", self.dc_bias.is_some()),
            ("mag_error", self.mag_error.is_some()),
            ("phase_error", self.phase_error.is_some()),
            ("load_preset", self.load_preset.is_some()),
            ("tune_preset", self.tune_preset.is_some()),
            ("move_timeout_ms", self.move_timeout_ms.is_some()),
            ("compressor", self.compressor.is_some()),
            ("curve", self.curve.is_some()),
            ("running_input", self.running_input.is_some()),
            ("cold_below_k", self.cold_below_k.is_some()),
            ("warm_above_k", self.warm_above_k.is_some()),
            ("cooldown_timeout_ms", self.cooldown_timeout_ms.is_some()),
            ("warm_ms", self.warm_ms.is_some()),
            ("run", self.run.is_some()),
            ("reverse", self.reverse.is_some()),
            ("index_input", self.index_input.is_some()),
            ("position_inputs", self.position_inputs.is_some()),
            ("codes", self.codes.is_some()),
            ("forward_counts", self.forward_counts.is_some()),
            ("step_timeout_ms", self.step_timeout_ms.is_some()),
            ("leave_ms", self.leave_ms.is_some()),
            ("reverse_wait_ms", self.reverse_wait_ms.is_some()),
            ("shortest", self.shortest.is_some()),
            ("speed", self.speed.is_some()),
            ("turn_input", self.turn_input.is_some()),
            ("min_speed", self.min_speed.is_some()),
            ("start_timeout_ms", self.start_timeout_ms.is_some()),
            ("turn_timeout_ms", self.turn_timeout_ms.is_some()),
            ("stop_ms", self.stop_ms.is_some()),
            ("park_speed", self.park_speed.is_some()),
        ]
    }

    /// Refuse any key given that the device's kind does not take.
    fn only(&self, cx: &Ctx<'_>) -> Result<(), String> {
        match self
            .given()
            .into_iter()
            .find(|(k, given)| *given && device_key(cx.kind, k).is_none())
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
    kind: DeviceKind,
}

impl Ctx<'_> {
    fn key(&self, key: &str, problem: impl std::fmt::Display) -> String {
        format!("{}, key `{key}`: {problem}", self.at)
    }

    /// The signal called `value`, of the direction and kind the table gives
    /// `key`.
    fn signal(&mut self, key: &'static str, value: &str) -> Result<usize, String> {
        let Some(KeyType::Signal(dir, kind) | KeyType::Signals(dir, kind)) =
            device_key(self.kind, key).map(|k| k.ty)
        else {
            return Err(self.key(key, "is not a signal of this type"));
        };
        let idx = self
            .bus
            .signal(value)
            .ok_or_else(|| self.key(key, format!("there is no signal `{value}` on the bus")))?;
        let sig = &self.bus.signals[idx];
        if self.bus.port_of(idx).is_some() {
            return Err(self.key(key, format!("`{value}` belongs to its serial port")));
        }
        // Every kind starts in its state at rest and would tell the
        // instrument so. The first kind that starts in the instrument's
        // state (a chiller, D178) changes this.
        if self.bus.adopts(idx) {
            let problem =
                format!("`{value}` is adopted at the start, which no type of device does");
            return Err(self.key(key, problem));
        }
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

    /// The key's default in the table; `None` for a key with none.
    fn default(&self, key: &str) -> Option<KeyDefault> {
        match device_key(self.kind, key)?.need {
            KeyNeed::Default(default) => Some(default),
            KeyNeed::Required | KeyNeed::Or(_) | KeyNeed::Optional => None,
        }
    }

    /// A duration, or its default. Neither is an error, as for a required
    /// key.
    fn ms_or_default(&self, key: &str, given: Option<u64>) -> Result<BusDuration, String> {
        let default = match self.default(key) {
            Some(KeyDefault::Ms(ms)) => Some(ms),
            _ => None,
        };
        self.required(key, given.or(default), "it has no default")
            .map(BusDuration::from_millis)
    }

    fn number_or_default(&self, key: &str, given: Option<f32>) -> Result<f32, String> {
        let default = match self.default(key) {
            Some(KeyDefault::Number(v)) => Some(v),
            _ => None,
        };
        self.required(key, given.or(default), "it has no default")
    }

    /// The unit to use when neither the file nor a scale gives one.
    fn default_unit(&self, key: &str) -> &'static str {
        match self.default(key) {
            Some(KeyDefault::ScaleUnit(unit)) => unit,
            _ => "",
        }
    }

    /// What a choice's word means, the default's when it is not given. The
    /// word must be in the table and known to `parse`; `expected` ends the
    /// message when it is not.
    fn choice<T>(
        &self,
        key: &str,
        given: Option<&str>,
        parse: impl Fn(&str) -> Option<T>,
        expected: &str,
    ) -> Result<T, String> {
        let default = match self.default(key) {
            Some(KeyDefault::Word(word)) => Some(word),
            _ => None,
        };
        let word = self.required(key, given.or(default), "it has no default")?;
        let listed = matches!(
            device_key(self.kind, key).map(|k| k.ty),
            Some(KeyType::Choice(words)) if words.contains(&word)
        );
        listed
            .then(|| parse(word))
            .flatten()
            .ok_or_else(|| self.key(key, format!("`{word}` is not {expected}")))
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
                let idx = self.signal(input_key, name)?;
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
    d.only(cx)?;
    let name = cx.required(
        "input",
        d.input.as_deref(),
        "a gauge reads one analog input",
    )?;
    let input = cx.signal("input", name)?;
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

    let default_unit = PressureUnit::parse(cx.default_unit("unit")).unwrap_or_default();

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

    let (conversion, unit) = match cx.choice(
        "conversion",
        d.conversion.as_deref(),
        |w| match w {
            "linear" => Some(false),
            "log" => Some(true),
            _ => None,
        },
        "\"linear\" or \"log\"",
    )? {
        false => {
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
                .unwrap_or(default_unit);
            (GaugeConversion::Linear, unit)
        }
        true => {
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
            let unit = given.unwrap_or(default_unit);
            (
                GaugeConversion::Log {
                    volts_per_decade,
                    offset_v,
                },
                unit,
            )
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
    d.only(cx)?;
    let name = cx.required(
        "setpoint",
        d.setpoint.as_deref(),
        "an MFC writes its setpoint to an analog output",
    )?;
    let setpoint = cx.signal("setpoint", name)?;
    let name = cx.required(
        "flow",
        d.flow.as_deref(),
        "an MFC reads its flow from an analog input",
    )?;
    let flow = cx.signal("flow", name)?;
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
        .unwrap_or_else(|| cx.default_unit("unit").to_owned());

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
    let on_fault = cx.choice(
        "on_fault",
        d.on_fault.as_deref(),
        |w| match w {
            "zero" => Some(MfcOnFault::Zero),
            "hold" => Some(MfcOnFault::Hold),
            _ => None,
        },
        "\"zero\" or \"hold\"",
    )?;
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
    d.only(cx)?;
    let wired = |cx: &mut Ctx<'_>, key: &'static str, v: &Option<String>, why: &str| {
        let name = cx.required(key, v.as_deref(), why)?;
        cx.signal(key, name)
    };
    let setpoint = wired(
        cx,
        "setpoint",
        &d.setpoint,
        "the pressure set point, an analog output",
    )?;
    let pressure = wired(
        cx,
        "pressure",
        &d.pressure,
        "the valve's pressure output, an analog input",
    )?;
    let position = wired(
        cx,
        "position",
        &d.position,
        "the valve's position output, an analog input",
    )?;
    let open_output = wired(cx, "open_output", &d.open_output, "the manual open line")?;
    let close_output = wired(cx, "close_output", &d.close_output, "the manual close line")?;
    let open_input = wired(cx, "open_input", &d.open_input, "the open limit switch")?;
    let closed_input = wired(
        cx,
        "closed_input",
        &d.closed_input,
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
        None => cx.ms_or_default("input_filter_ms", None)?,
        Some(ms) => cx.duration("input_filter_ms", ms)?,
    };
    cx.choice(
        "on_fault",
        d.on_fault.as_deref(),
        |w| (w == "off").then_some(()),
        "\"off\": a throttle valve's outputs go off in a fault",
    )?;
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

/// A temperature controller (Goal 17): a set point and run or stop out, a
/// temperature in, and optionally an alarm and the power it gives.
fn temperature_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(cx)?;
    let name = cx.required(
        "setpoint",
        d.setpoint.as_deref(),
        "the set point, an analog output",
    )?;
    let setpoint = cx.signal("setpoint", name)?;
    let name = cx.required(
        "temperature",
        d.temperature.as_deref(),
        "the measured temperature, an analog input",
    )?;
    let temperature = cx.signal("temperature", name)?;
    let name = cx.required(
        "run_output",
        d.run_output.as_deref(),
        "run or stop, a digital output",
    )?;
    let run_output = cx.signal("run_output", name)?;
    let alarm_input = match &d.alarm_input {
        Some(name) => Some(cx.signal("alarm_input", name)?),
        None => None,
    };
    let power = match &d.power {
        Some(name) => Some(cx.signal("power", name)?),
        None => None,
    };
    let scaled_in = |key: &str, signal: usize, unit: &str| {
        let scale = cx.bus.signals[signal].scale.as_ref();
        match scale.map(|s| s.unit.as_str()) {
            None | Some("") => Ok(()),
            Some(found) if found == unit => Ok(()),
            Some(found) => Err(cx.key(key, format!("scaled in {found}; this needs {unit}"))),
        }
    };
    scaled_in("setpoint", setpoint, TEMPERATURE_UNIT)?;
    scaled_in("temperature", temperature, TEMPERATURE_UNIT)?;
    if let Some(power) = power {
        scaled_in("power", power, "%")?;
    }

    let finite = |key: &str, v: Option<f32>, why: &str| {
        let v = cx.required(key, v, why)?;
        if v.is_finite() {
            Ok(v)
        } else {
            Err(cx.key(key, "must be a finite number"))
        }
    };
    let min = finite("min", d.min, "the lowest set point, in °C")?;
    let max = finite("max", d.max, "the highest set point, in °C")?;
    if min >= max {
        return Err(cx.key("max", format!("{max} must be above `min` ({min})")));
    }
    if let Some(scale) = &cx.bus.signals[setpoint].scale {
        let (lo, hi) = scale.eng_range();
        for (key, v) in [("min", min), ("max", max)] {
            if !(lo..=hi).contains(&v) {
                let name = &cx.bus.signals[setpoint].name;
                return Err(cx.key(key, format!("`{name}` can carry only {lo} to {hi} °C")));
            }
        }
    }
    let tolerance = finite(
        "tolerance",
        d.tolerance,
        "how far the temperature may be from the set point, in °C",
    )?;
    if tolerance <= 0.0 {
        return Err(cx.key("tolerance", "must be above zero"));
    }
    let ms = |key: &str, v: Option<u64>, why: &str| {
        cx.required(key, v, why).and_then(|ms| cx.duration(key, ms))
    };
    let settle = ms(
        "settle_ms",
        d.settle_ms,
        "how long the temperature must stay within tolerance",
    )?;
    let settle_timeout = ms(
        "settle_timeout_ms",
        d.settle_timeout_ms,
        "how long settling may take",
    )?;
    if settle_timeout <= settle {
        return Err(cx.key("settle_timeout_ms", "must be longer than `settle_ms`"));
    }
    let deviation = ms(
        "deviation_ms",
        d.deviation_ms,
        "how long the temperature may be out of tolerance once settled",
    )?;
    let input_filter = match d.input_filter_ms {
        None => cx.ms_or_default("input_filter_ms", None)?,
        Some(ms) => cx.duration("input_filter_ms", ms)?,
    };
    let on_fault = cx.choice(
        "on_fault",
        d.on_fault.as_deref(),
        |w| match w {
            "off" => Some(TemperatureOnFault::Off),
            "hold" => Some(TemperatureOnFault::Hold),
            _ => None,
        },
        "\"off\" or \"hold\"",
    )?;
    Ok(DeviceSpec::TemperatureController {
        config: TemperatureConfig {
            min,
            max,
            tolerance,
            settle,
            settle_timeout,
            deviation,
            input_filter,
            on_fault,
        },
        setpoint,
        temperature,
        run_output,
        alarm_input,
        power,
    })
}

/// A contactor (Goal 17, D182): one output, and an auxiliary contact or the
/// time it takes to switch.
fn contactor_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(cx)?;
    let name = cx.required("output", d.output.as_deref(), "the output of its coil")?;
    let output = cx.signal("output", name)?;
    let (contact_input, timeout, after) = cx.end(
        "contact_input",
        &d.contact_input,
        "timeout_ms",
        d.timeout_ms,
        "switch_ms",
        d.switch_ms,
    )?;
    let sensing = match (timeout, after) {
        (Some(timeout), _) => ContactorSensing::Contact { timeout },
        (None, Some(after)) => ContactorSensing::Assumed { after },
        // `end` gives one of the two.
        (None, None) => return Err(cx.key("contact_input", "missing")),
    };
    let input_filter = match d.input_filter_ms {
        None => cx.ms_or_default("input_filter_ms", None)?,
        Some(ms) => cx.duration("input_filter_ms", ms)?,
    };
    cx.choice(
        "on_fault",
        d.on_fault.as_deref(),
        |w| (w == "off").then_some(()),
        "\"off\": a contactor's output goes off in a fault",
    )?;
    Ok(DeviceSpec::Contactor {
        config: ContactorConfig {
            sensing,
            input_filter,
        },
        output,
        contact_input,
    })
}

/// A turbo pump: a start output, an at-speed input, and an optional
/// accelerating input.
fn turbo_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(cx)?;
    let name = cx.required("output", d.output.as_deref(), "the start output")?;
    let output = cx.signal("output", name)?;
    let name = cx.required(
        "at_speed_input",
        d.at_speed_input.as_deref(),
        "a turbo pump says when it is at speed",
    )?;
    let at_speed_input = cx.signal("at_speed_input", name)?;
    let accelerating_input = match d.accelerating_input.as_deref() {
        Some(name) => Some(cx.signal("accelerating_input", name)?),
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
    let on_fault = cx.choice(
        "on_fault",
        d.on_fault.as_deref(),
        |w| match w {
            "off" => Some(TurboOnFault::Off),
            "hold" => Some(TurboOnFault::Hold),
            _ => None,
        },
        "\"off\" or \"hold\"",
    )?;
    Ok(DeviceSpec::TurboPump {
        config: TurboConfig {
            accel_timeout,
            rundown,
            input_filter: cx.ms_or_default("input_filter_ms", d.input_filter_ms)?,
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
    d.only(cx)?;
    let name = cx.required("rf_on", d.rf_on.as_deref(), "the RF on output")?;
    let rf_on = cx.signal("rf_on", name)?;
    let wired = |cx: &mut Ctx<'_>, key: &'static str, v: &Option<String>, why: &str| {
        let name = cx.required(key, v.as_deref(), why)?;
        cx.signal(key, name)
    };
    let setpoint = wired(cx, "setpoint", &d.setpoint, "the power setpoint")?;
    let forward = wired(cx, "forward", &d.forward, "forward power")?;
    let reflected = wired(cx, "reflected", &d.reflected, "reflected power")?;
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
        .unwrap_or_else(|| cx.default_unit("unit").to_owned());

    let raw_status = [&d.rf_status, &d.ac_on, &d.overtemp, &d.at_limit];
    let mut status = [None; 4];
    for ((slot, key), name) in status.iter_mut().zip(RF_STATUS_INPUTS).zip(raw_status) {
        if let Some(name) = name {
            *slot = Some(cx.signal(key, name)?);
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
    let min_power = cx.number_or_default("min_power", d.min_power)?;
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
    let regulation = cx.choice(
        "regulation",
        d.regulation.as_deref(),
        |w| match w {
            "forward" => Some(Regulation::Fixed(RfMode::Forward)),
            "load" => Some(Regulation::Fixed(RfMode::Load)),
            "selectable" => Some(Regulation::Selectable),
            _ => None,
        },
        "\"forward\", \"load\", or \"selectable\"",
    )?;
    let mode_output = match (regulation, d.regulation_output.as_deref()) {
        (Regulation::Selectable, Some(name)) => {
            let signal = cx.signal("regulation_output", name)?;
            let load_when_off = cx.choice(
                "regulation_load_level",
                d.regulation_load_level.as_deref(),
                |w| match w {
                    "on" => Some(false),
                    "off" => Some(true),
                    _ => None,
                },
                "\"on\" or \"off\"",
            )?;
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
            input_filter: cx.ms_or_default("input_filter_ms", d.input_filter_ms)?,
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

/// A matching network that tunes by itself (Goal 19): a hold output, its two
/// positions in, and optionally the two positions to hold out, together.
fn rf_match_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(cx)?;
    let name = cx.required(
        "hold",
        d.hold.as_deref(),
        "the output that holds the match, off to let it tune",
    )?;
    let hold = cx.signal("hold", name)?;
    let setpoints = match (&d.load_setpoint, &d.tune_setpoint) {
        (Some(load), Some(tune)) => Some([
            cx.signal("load_setpoint", load)?,
            cx.signal("tune_setpoint", tune)?,
        ]),
        (None, None) => None,
        (None, Some(_)) => {
            return Err(cx.key(
                "load_setpoint",
                "missing; `tune_setpoint` is given, and the two go together",
            ));
        }
        (Some(_), None) => {
            return Err(cx.key(
                "tune_setpoint",
                "missing; `load_setpoint` is given, and the two go together",
            ));
        }
    };
    let name = cx.required(
        "load_position",
        d.load_position.as_deref(),
        "where the load capacitor is, an analog input",
    )?;
    let load = cx.signal("load_position", name)?;
    let name = cx.required(
        "tune_position",
        d.tune_position.as_deref(),
        "where the tune capacitor is, an analog input",
    )?;
    let positions = [load, cx.signal("tune_position", name)?];

    let mut status = [None; 2];
    let given = [&d.tuning, &d.failed];
    for ((slot, key), name) in status.iter_mut().zip(MATCH_STATUS_INPUTS).zip(given) {
        if let Some(name) = name {
            *slot = Some(cx.signal(key, name)?);
        }
    }
    let mut active_low = [false; 2];
    for role in d.active_low.iter().flatten() {
        let Some(n) = MATCH_STATUS_INPUTS.iter().position(|r| r == role) else {
            return Err(cx.key(
                "active_low",
                format!("`{role}` is not one of {}", MATCH_STATUS_INPUTS.join(", ")),
            ));
        };
        if status[n].is_none() {
            return Err(cx.key("active_low", format!("`{role}` is not wired")));
        }
        active_low[n] = true;
    }
    let mut readings = [None; 3];
    let given = [&d.dc_bias, &d.mag_error, &d.phase_error];
    for ((slot, key), name) in readings.iter_mut().zip(MATCH_READINGS).zip(given) {
        if let Some(name) = name {
            *slot = Some(cx.signal(key, name)?);
        }
    }

    // A terminal scales in volts by itself, so a position left alone is
    // refused rather than taken for a percentage.
    let scaled_in = |key: &str, signal: usize, unit: &str| {
        let scale = cx.bus.signals[signal].scale.as_ref();
        match scale.map(|s| s.unit.as_str()) {
            None | Some("") => Ok(()),
            Some(found) if found == unit => Ok(()),
            Some(found) => Err(cx.key(key, format!("scaled in {found}; this needs {unit}"))),
        }
    };
    if let Some([load, tune]) = setpoints {
        scaled_in("load_setpoint", load, "%")?;
        scaled_in("tune_setpoint", tune, "%")?;
    }
    scaled_in("load_position", positions[0], "%")?;
    scaled_in("tune_position", positions[1], "%")?;
    for (key, signal) in MATCH_READINGS.iter().zip(readings) {
        if let Some(signal) = signal {
            scaled_in(key, signal, "V")?;
        }
    }

    let positioning = if setpoints.is_some() {
        let preset = |key: &str, v: Option<f32>, why: &str| {
            let v = cx.required(key, v, why)?;
            if (0.0..=100.0).contains(&v) {
                Ok(v)
            } else {
                Err(cx.key(key, "must be 0 to 100, in % of travel"))
            }
        };
        let tolerance = cx.number_or_default("tolerance", d.tolerance)?;
        if !(tolerance.is_finite() && tolerance > 0.0) {
            return Err(cx.key("tolerance", "must be a number above zero"));
        }
        let ms = |key: &str, v: Option<u64>, why: &str| {
            cx.required(key, v, why).and_then(|ms| cx.duration(key, ms))
        };
        Some(RfMatchPositioning {
            load_preset: preset(
                "load_preset",
                d.load_preset,
                "the load position to hold until another is set",
            )?,
            tune_preset: preset(
                "tune_preset",
                d.tune_preset,
                "the tune position to hold until another is set",
            )?,
            tolerance,
            move_timeout: ms(
                "move_timeout_ms",
                d.move_timeout_ms,
                "how long the capacitors may take to arrive",
            )?,
            deviation: ms(
                "deviation_ms",
                d.deviation_ms,
                "how long a capacitor may be out of tolerance once held",
            )?,
        })
    } else {
        for (key, given) in [
            ("load_preset", d.load_preset.is_some()),
            ("tune_preset", d.tune_preset.is_some()),
            ("tolerance", d.tolerance.is_some()),
            ("move_timeout_ms", d.move_timeout_ms.is_some()),
            ("deviation_ms", d.deviation_ms.is_some()),
        ] {
            if given {
                let problem = "applies only with `load_setpoint` and `tune_setpoint`";
                return Err(cx.key(key, problem));
            }
        }
        None
    };
    let input_filter = match d.input_filter_ms {
        None => cx.ms_or_default("input_filter_ms", None)?,
        Some(ms) => cx.duration("input_filter_ms", ms)?,
    };
    Ok(DeviceSpec::RfMatch {
        config: RfMatchConfig {
            positioning,
            input_filter,
        },
        hold,
        setpoints,
        positions,
        status,
        active_low,
        readings,
    })
}

/// What a valve and a two-position device have in common: the output, what
/// it does in a fault, and the input filter.
fn two_ended(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<(usize, OnFault, BusDuration), String> {
    let name = cx.required("output", d.output.as_deref(), "every device has an output")?;
    let output = cx.signal("output", name)?;
    let on_fault = cx.required(
        "on_fault",
        d.on_fault.as_deref(),
        "say what the output does in a fault",
    )?;
    let on_fault = cx.choice(
        "on_fault",
        Some(on_fault),
        |w| match w {
            "off" => Some(OnFault::Off),
            "hold" => Some(OnFault::Hold),
            _ => None,
        },
        "\"off\" or \"hold\"",
    )?;
    let input_filter = cx.ms_or_default("input_filter_ms", d.input_filter_ms)?;
    Ok((output, on_fault, input_filter))
}

/// A valve: one output, and at each end a switch or a travel time.
fn valve_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(cx)?;
    let (output, on_fault, input_filter) = two_ended(cx, d)?;
    let normally = cx.choice(
        "normally",
        Some(cx.required("normally", d.normally.as_deref(), "\"closed\" or \"open\"")?),
        |w| match w {
            "closed" => Some(Normally::Closed),
            "open" => Some(Normally::Open),
            _ => None,
        },
        "\"closed\" or \"open\"",
    )?;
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
    Ok(DeviceSpec::Valve {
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
    })
}

/// A two-position device: as a valve, with its own words.
fn two_position_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(cx)?;
    let (output, on_fault, input_filter) = two_ended(cx, d)?;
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
    Ok(DeviceSpec::TwoPosition {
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
    })
}

/// A cryo pump (Goal 21, D202): its compressor out, its temperature in, in
/// kelvin or as a sensor's volts, and optionally whether the compressor runs.
fn cryo_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(cx)?;
    let name = cx.required(
        "compressor",
        d.compressor.as_deref(),
        "the output that runs the compressor",
    )?;
    let compressor = cx.signal("compressor", name)?;
    let name = cx.required(
        "temperature",
        d.temperature.as_deref(),
        "the temperature of the cold head, an analog input",
    )?;
    let temperature = cx.signal("temperature", name)?;
    let running_input = match &d.running_input {
        Some(name) => Some(cx.signal("running_input", name)?),
        None => None,
    };
    let curve = match d.curve.as_deref() {
        None => None,
        Some(name) => match cx.bus.curves.iter().find(|c| c.name == name) {
            Some(curve) => Some(curve.clone()),
            None => {
                let known: Vec<_> = cx.bus.curves.iter().map(|c| c.name.as_str()).collect();
                let problem = format!(
                    "there is no curve `{name}` in the catalogue; there are {}",
                    known.join(", ")
                );
                return Err(cx.key("curve", problem));
            }
        },
    };
    let scale = cx.bus.signals[temperature].scale.as_ref();
    match (&curve, scale.map_or("", |s| s.unit.as_str())) {
        (Some(_), "V") | (None, "" | CURVE_UNIT) => {}
        (Some(curve), unit) => {
            let found = if unit.is_empty() { "not scaled" } else { unit };
            let problem = format!("curve `{}` takes volts; this is {found}", curve.name);
            return Err(cx.key("temperature", problem));
        }
        (None, unit) => {
            let problem = format!(
                "scaled in {unit}; this needs {CURVE_UNIT}, or V and the `curve` of its sensor"
            );
            return Err(cx.key("temperature", problem));
        }
    }

    let (lo, hi) = kelvin_range(curve.as_ref());
    let kelvin = |key: &str, v: Option<f32>, why: &str| {
        let v = cx.required(key, v, why)?;
        // Not true of a NaN either.
        if (lo..=hi).contains(&v) {
            Ok(v)
        } else {
            Err(cx.key(key, format!("{v} K is not within {lo} to {hi} K")))
        }
    };
    let cold_below = kelvin(
        "cold_below_k",
        d.cold_below_k,
        "at or below what temperature the pump is cold, in K",
    )?;
    let warm_above = kelvin(
        "warm_above_k",
        d.warm_above_k,
        "above what temperature a cold pump is too warm, in K",
    )?;
    if warm_above <= cold_below {
        let problem = format!("{warm_above} must be above `cold_below_k` ({cold_below})");
        return Err(cx.key("warm_above_k", problem));
    }
    let ms = |key: &str, v: Option<u64>, why: &str| {
        cx.required(key, v, why).and_then(|ms| cx.duration(key, ms))
    };
    let cooldown_timeout = ms(
        "cooldown_timeout_ms",
        d.cooldown_timeout_ms,
        "how long the pump may take to get cold; hours, for a real one",
    )?;
    let warm = ms(
        "warm_ms",
        d.warm_ms,
        "how long a cold pump may be above `warm_above_k`",
    )?;
    let input_filter = match d.input_filter_ms {
        None => cx.ms_or_default("input_filter_ms", None)?,
        Some(ms) => cx.duration("input_filter_ms", ms)?,
    };
    let on_fault = cx.choice(
        "on_fault",
        d.on_fault.as_deref(),
        |w| match w {
            "off" => Some(CryoOnFault::Off),
            "hold" => Some(CryoOnFault::Hold),
            _ => None,
        },
        "\"hold\" or \"off\"",
    )?;
    Ok(DeviceSpec::CryoPump {
        config: CryoConfig {
            cold_below,
            warm_above,
            cooldown_timeout,
            warm,
            input_filter,
            on_fault,
        },
        compressor,
        temperature,
        curve,
        running_input,
    })
}

/// A Geneva indexer (Goal 21, D205): its motor out, an index and the pocket
/// sensors in, and the code of each pocket.
fn geneva_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(cx)?;
    let name = cx.required("run", d.run.as_deref(), "the output that runs the motor")?;
    let run = cx.signal("run", name)?;
    let reverse_output = match &d.reverse {
        Some(name) => Some(cx.signal("reverse", name)?),
        None => None,
    };
    let name = cx.required(
        "index_input",
        d.index_input.as_deref(),
        "the input that is on when the drive is at rest in a pocket",
    )?;
    let index_input = cx.signal("index_input", name)?;
    let names = cx.required(
        "position_inputs",
        d.position_inputs.as_deref(),
        "the inputs of the pocket sensors, the lowest bit first",
    )?;
    if names.is_empty() || names.len() > MAX_POSITION_INPUTS {
        let problem = format!("{} inputs; give 1 to {MAX_POSITION_INPUTS}", names.len());
        return Err(cx.key("position_inputs", problem));
    }
    let position_inputs = names
        .iter()
        .map(|name| cx.signal("position_inputs", name))
        .collect::<Result<Vec<_>, _>>()?;

    let given = cx.required(
        "codes",
        d.codes.as_deref(),
        "what the pocket sensors read at pocket 1, pocket 2, and so on",
    )?;
    let highest = (1u8 << names.len()) - 1;
    let mut codes = Vec::new();
    for (n, code) in given.iter().enumerate() {
        let pocket = n + 1;
        let Some(code) = u8::try_from(*code).ok().filter(|c| *c <= highest) else {
            let problem = format!(
                "pocket {pocket} has {code}; {} inputs read 0 to {highest}",
                names.len()
            );
            return Err(cx.key("codes", problem));
        };
        if let Some(first) = codes.iter().position(|c| *c == code) {
            let problem = format!("pockets {} and {pocket} both have {code}", first + 1);
            return Err(cx.key("codes", problem));
        }
        codes.push(code);
    }
    let codes = PocketCodes::new(&codes).ok_or_else(|| {
        let problem = format!("{} pockets; give 2 to {MAX_POCKETS}", given.len());
        cx.key("codes", problem)
    })?;

    let forward = cx.choice(
        "forward_counts",
        d.forward_counts.as_deref(),
        |w| match w {
            "up" => Some(GenevaCount::Up),
            "down" => Some(GenevaCount::Down),
            _ => None,
        },
        "\"up\" or \"down\"",
    )?;
    let ms = cx.required(
        "step_timeout_ms",
        d.step_timeout_ms,
        "the longest one pocket may take",
    )?;
    let step_timeout = cx.duration("step_timeout_ms", ms)?;
    let input_filter = match d.input_filter_ms {
        None => cx.ms_or_default("input_filter_ms", None)?,
        Some(ms) => cx.duration("input_filter_ms", ms)?,
    };
    if input_filter >= step_timeout {
        let problem = "must be shorter than `step_timeout_ms`";
        return Err(cx.key("input_filter_ms", problem));
    }
    // The index has left only once it has been off for the filter.
    let leave = match d.leave_ms {
        None => None,
        Some(ms) => {
            let leave = cx.duration("leave_ms", ms)?;
            if leave <= input_filter || leave > step_timeout {
                let problem =
                    "must be longer than `input_filter_ms` and no longer than `step_timeout_ms`";
                return Err(cx.key("leave_ms", problem));
            }
            Some(leave)
        }
    };
    let reverse = match reverse_output {
        Some(_) => {
            let ms = cx.required(
                "reverse_wait_ms",
                d.reverse_wait_ms,
                "how long the motor is off before and after `reverse` changes",
            )?;
            Some(GenevaReverse {
                wait: cx.duration("reverse_wait_ms", ms)?,
                shortest: d.shortest.unwrap_or(matches!(
                    cx.default("shortest"),
                    Some(KeyDefault::Flag(true))
                )),
            })
        }
        None => {
            for (key, given) in [
                ("reverse_wait_ms", d.reverse_wait_ms.is_some()),
                ("shortest", d.shortest.is_some()),
            ] {
                if given {
                    return Err(cx.key(key, "applies only with `reverse`"));
                }
            }
            None
        }
    };
    Ok(DeviceSpec::GenevaIndexer {
        config: GenevaConfig {
            codes,
            forward,
            reverse,
            step_timeout,
            leave,
            input_filter,
        },
        run,
        reverse: reverse_output,
        index_input,
        position_inputs,
    })
}

/// A rotation drive (Goal 21, D206): an analog speed out, and a sensor that
/// is on once a turn in.
fn drive_spec(cx: &mut Ctx<'_>, d: &RawDevice) -> Result<DeviceSpec, String> {
    d.only(cx)?;
    let name = cx.required(
        "speed",
        d.speed.as_deref(),
        "the output that sets the speed",
    )?;
    let speed = cx.signal("speed", name)?;
    let name = cx.required(
        "turn_input",
        d.turn_input.as_deref(),
        "the input that is on once a turn",
    )?;
    let turn_input = cx.signal("turn_input", name)?;
    let Some(scale) = &cx.bus.signals[speed].scale else {
        return Err(cx.key("speed", "has no scale; its unit is the drive's"));
    };
    let (low, max_speed) = scale.eng_range();
    // Zero is stopped, so it must be a speed that the output can give.
    if low > 0.0 || max_speed <= 0.0 {
        let problem = format!("is scaled from {low} to {max_speed}; it must reach 0 and above");
        return Err(cx.key("speed", problem));
    }
    let unit = scale.unit.clone();
    let within = |key: &str, v: f32, low: f32| {
        if v > 0.0 && (low..=max_speed).contains(&v) {
            return Ok(v);
        }
        let from = if low > 0.0 {
            format!("{low} to")
        } else {
            "above 0, up to".to_owned()
        };
        Err(cx.key(key, format!("{v} {unit} is not {from} {max_speed} {unit}")))
    };
    let min_speed = cx.required(
        "min_speed",
        d.min_speed,
        "the lowest speed at which the drive turns",
    )?;
    let min_speed = within("min_speed", min_speed, 0.0)?;
    let park_speed = match d.park_speed {
        Some(v) => Some(within("park_speed", v, min_speed)?),
        None => None,
    };
    let ms = |key: &str, v: Option<u64>, why: &str| {
        cx.required(key, v, why).and_then(|ms| cx.duration(key, ms))
    };
    let start_timeout = ms(
        "start_timeout_ms",
        d.start_timeout_ms,
        "the longest from a start to the first pulse",
    )?;
    let turn_timeout = ms(
        "turn_timeout_ms",
        d.turn_timeout_ms,
        "the longest a turn may take at `min_speed`",
    )?;
    if start_timeout < turn_timeout {
        let problem = "must be no shorter than `turn_timeout_ms`: a whole turn may pass before \
                       the first pulse";
        return Err(cx.key("start_timeout_ms", problem));
    }
    let stop = ms(
        "stop_ms",
        d.stop_ms,
        "how long after its speed goes to zero it stands still",
    )?;
    let input_filter = match d.input_filter_ms {
        None => cx.ms_or_default("input_filter_ms", None)?,
        Some(ms) => cx.duration("input_filter_ms", ms)?,
    };
    if input_filter >= turn_timeout {
        return Err(cx.key("input_filter_ms", "must be shorter than `turn_timeout_ms`"));
    }
    Ok(DeviceSpec::RotationDrive {
        config: DriveConfig {
            min_speed,
            max_speed,
            start_timeout,
            turn_timeout,
            stop,
            park_speed,
            input_filter,
        },
        speed,
        turn_input,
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
        let at = format!("device `{full}`");
        let Some(kind) = DeviceKind::from_word(&d.ty) else {
            return Err(format!(
                "{at}, key `type`: `{}` is not \"valve\", \"two_position\", \"gauge\", \"mfc\", \
                 \"turbo_pump\", \"rf_generator\", \"throttle_valve\", \
                 \"temperature_controller\", \"contactor\", \"rf_match\", \"cryo_pump\", \
                 \"geneva_indexer\", or \"rotation_drive\"",
                d.ty
            ));
        };
        let mut cx = Ctx {
            bus,
            kind,
            at,
            claimed: &mut claimed,
            name: full,
        };

        let spec = match kind {
            DeviceKind::TwoPosition => two_position_spec(&mut cx, &d)?,
            DeviceKind::Valve => valve_spec(&mut cx, &d)?,
            DeviceKind::Gauge => gauge_spec(&mut cx, &d)?,
            DeviceKind::Mfc => mfc_spec(&mut cx, &d)?,
            DeviceKind::TurboPump => turbo_spec(&mut cx, &d)?,
            DeviceKind::RfGenerator => rf_spec(&mut cx, &d)?,
            DeviceKind::ThrottleValve => throttle_valve_spec(&mut cx, &d)?,
            DeviceKind::TemperatureController => temperature_spec(&mut cx, &d)?,
            DeviceKind::Contactor => contactor_spec(&mut cx, &d)?,
            DeviceKind::RfMatch => rf_match_spec(&mut cx, &d)?,
            DeviceKind::CryoPump => cryo_spec(&mut cx, &d)?,
            DeviceKind::GenevaIndexer => geneva_spec(&mut cx, &d)?,
            DeviceKind::RotationDrive => drive_spec(&mut cx, &d)?,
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
    use crate::device_keys::{DeviceKey, KeyWhen, RangeEnd, device_keys, value_range_keys};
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
            on_fault = "hold"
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
        assert_eq!(config.on_fault, OnFault::Hold);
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
        // `on` was a choice until D172.
        for word in ["maybe", "on"] {
            let p = problem(&valve_with("\"off\"", &format!("\"{word}\"")));
            assert!(
                p.contains(&format!("`{word}` is not \"off\" or \"hold\"")),
                "{p}"
            );
        }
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

    const HEATER: &str = r#"[[device]]
name = "tc"
type = "temperature_controller"
setpoint = "e5cc.sp"
temperature = "e5cc.pv"
run_output = "e5cc.run"
alarm_input = "e5cc.status.alarm_1"
power = "e5cc.mv"
min = 20.0
max = 150.0
tolerance = 2.0
settle_ms = 10000
settle_timeout_ms = 1800000
deviation_ms = 30000
"#;

    fn heater_bus() -> ResolvedBus {
        let catalogue = Catalogue::builtin().unwrap();
        resolve("bench-heater.toml", crate::BENCH_HEATER_CONFIG, &catalogue).unwrap()
    }

    #[test]
    fn the_bench_heater_resolves() {
        let bus = heater_bus();
        let d = resolve_devices("devices.toml", crate::BENCH_HEATER_DEVICES, &bus).unwrap();
        let tc = &d.devices[1];
        let DeviceSpec::TemperatureController {
            config,
            alarm_input,
            power,
            ..
        } = &tc.spec
        else {
            panic!("a temperature controller: {:?}", tc.spec);
        };
        assert_eq!(
            (config.min, config.max, config.tolerance),
            (20.0, 150.0, 2.0)
        );
        assert_eq!(config.settle_timeout, BusDuration::from_millis(1_800_000));
        assert_eq!(config.input_filter, BusDuration::from_millis(50));
        assert_eq!(config.on_fault, TemperatureOnFault::Off);
        assert!(alarm_input.is_some() && power.is_some());
        let roles: Vec<_> = tc.signals().iter().map(|(r, _)| *r).collect();
        let all = [
            "setpoint",
            "temperature",
            "run_output",
            "alarm_input",
            "power",
        ];
        assert_eq!(roles, all);
        assert_eq!(tc.unit(), Some("°C"));
        let place = vc_api::ValuePlace::Command(vc_api::DeviceCommand::SetTemperature(0.0));
        assert_eq!(tc.value_range(place), Some((20.0, 150.0)));
        assert_eq!(
            tc.interlocks[0].on_lost,
            Some(vc_api::DeviceCommand::TempOff)
        );
    }

    #[test]
    fn a_contactor_has_a_contact_or_a_time() {
        let file = |keys: &str| {
            let text = format!("[[device]]\nname = \"k\"\ntype = \"contactor\"\n{keys}\n");
            load(&text, &bus())
        };
        let d = file("output = \"do.ch4\"\ncontact_input = \"di.ch4\"\ntimeout_ms = 200").unwrap();
        let DeviceSpec::Contactor {
            config,
            contact_input,
            ..
        } = &d.devices[0].spec
        else {
            panic!("a contactor");
        };
        let timeout = BusDuration::from_millis(200);
        assert_eq!(config.sensing, ContactorSensing::Contact { timeout });
        assert!(contact_input.is_some());
        let d = file("output = \"do.ch4\"\nswitch_ms = 100").unwrap();
        assert_eq!(d.devices[0].signals().len(), 1);
        for (keys, problem) in [
            ("switch_ms = 100", "key `output`: missing"),
            ("output = \"do.ch4\"", "key `contact_input`: missing"),
            (
                "output = \"do.ch4\"\ncontact_input = \"di.ch4\"",
                "key `timeout_ms`: missing",
            ),
            (
                "output = \"do.ch4\"\ncontact_input = \"di.ch4\"\nswitch_ms = 100",
                "are both given; use one",
            ),
            (
                "output = \"do.ch4\"\nswitch_ms = 100\non_fault = \"hold\"",
                "key `on_fault`: `hold` is not \"off\"",
            ),
        ] {
            let p = file(keys).unwrap_err();
            assert!(p.contains(problem), "{keys}: {p}");
        }
    }

    #[test]
    fn bad_temperature_controllers_say_what_is_wrong() {
        let bus = heater_bus();
        for (from, to, problem) in [
            (
                "\"e5cc.sp\"",
                "\"ao.ch1.value\"",
                "key `setpoint`: scaled in V",
            ),
            (
                "\"e5cc.pv\"",
                "\"e5cc.heater_current\"",
                "key `temperature`: scaled in A",
            ),
            (
                "\"e5cc.mv\"",
                "\"e5cc.internal_sp\"",
                "key `power`: scaled in °C",
            ),
            (
                "\"e5cc.run\"",
                "\"e5cc.sp\"",
                "key `run_output`: `e5cc.sp` is analog",
            ),
            (
                "min = 20.0",
                "min = 150.0",
                "key `max`: 150 must be above `min` (150)",
            ),
            (
                "max = 150.0",
                "max = nan",
                "key `max`: must be a finite number",
            ),
            (
                "max = 150.0",
                "max = 5000.0",
                "key `max`: `e5cc.sp` can carry only",
            ),
            (
                "tolerance = 2.0",
                "tolerance = 0.0",
                "key `tolerance`: must be above zero",
            ),
            (
                "settle_timeout_ms = 1800000",
                "settle_timeout_ms = 10000",
                "key `settle_timeout_ms`: must be longer",
            ),
            (
                "deviation_ms = 30000",
                "deviation_ms = 5",
                "key `deviation_ms`: 5 ms is too short",
            ),
            (
                "min = ",
                "on_fault = \"zero\"\nmin = ",
                "key `on_fault`: `zero` is not",
            ),
        ] {
            assert!(HEATER.contains(from), "{from}");
            let p = load(&HEATER.replacen(from, to, 1), &bus).unwrap_err();
            assert!(p.contains(problem), "{from} -> {to}: {p}");
        }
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

    /// The bench match's bus, with an EL4002 and an EL3062 to spare for the
    /// keys the bench does not wire.
    fn match_bus() -> ResolvedBus {
        let more = "\n[[slave]]\nposition = 6\ntype = \"EL4002\"\nname = \"ao2\"\n\
                    [[slave]]\nposition = 7\ntype = \"EL3064\"\nname = \"ai2\"\n";
        let text = format!("{}{more}", crate::BENCH_MATCH_CONFIG);
        resolve("match.toml", &text, &Catalogue::builtin().unwrap()).unwrap()
    }

    /// A match without set positions, as an AE Navio (D192).
    const FREEZES: &str = "[[device]]\nname = \"m\"\ntype = \"rf_match\"\nhold = \"relay.ch1\"\n\
         load_position = \"ai.load\"\ntune_position = \"ai.tune\"\n\
         tuning = \"di.ch3\"\nactive_low = [\"tuning\"]\ndc_bias = \"ai2.ch1.value\"\n";

    #[test]
    fn the_bench_match_resolves() {
        let bus = match_bus();
        let d = resolve_devices("d.toml", crate::BENCH_MATCH_DEVICES, &bus).unwrap();
        let m = &d.devices[0];
        assert_eq!(m.kind(), DeviceKind::RfMatch);
        let names: Vec<(&str, &str)> = m
            .signals()
            .into_iter()
            .map(|(role, s)| (role, bus.signals[s].name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("hold", "relay.ch1"),
                ("load_setpoint", "ao.load"),
                ("tune_setpoint", "ao.tune"),
                ("load_position", "ai.load"),
                ("tune_position", "ai.tune"),
                ("tuning", "di.ch3"),
                ("failed", "di.ch2"),
            ]
        );
        let DeviceSpec::RfMatch { config, .. } = &m.spec else {
            panic!("a match: {:?}", m.spec);
        };
        assert_eq!(
            config.positioning,
            Some(RfMatchPositioning {
                load_preset: 40.0,
                tune_preset: 60.0,
                tolerance: 2.0,
                move_timeout: BusDuration::from_millis(5000),
                deviation: BusDuration::from_millis(1000),
            })
        );
        assert_eq!(config.input_filter, BusDuration::from_millis(50));
        assert_eq!(m.unit(), Some("%"));
        use vc_api::{DeviceCommand as C, ValuePlace as P};
        for c in [C::SetLoad(0.0), C::SetTune(0.0)] {
            assert_eq!(m.value_range(P::Command(c)), Some((0.0, 100.0)));
        }
    }

    #[test]
    fn a_match_without_set_positions_resolves() {
        let bus = match_bus();
        let d = load(FREEZES, &bus).unwrap();
        let DeviceSpec::RfMatch {
            config,
            setpoints,
            status,
            active_low,
            readings,
            ..
        } = &d.devices[0].spec
        else {
            panic!("a match");
        };
        assert_eq!((config.positioning, *setpoints), (None, None));
        assert_eq!(*status, [bus.signal("di.ch3"), None]);
        assert_eq!(*active_low, [true, false]);
        assert_eq!(*readings, [bus.signal("ai2.ch1.value"), None, None]);
        // No recipe can set a position it does not have.
        for place in DeviceKind::RfMatch.value_places() {
            assert_eq!(d.devices[0].value_range(*place), None);
        }
    }

    #[test]
    fn bad_matches_say_what_is_wrong() {
        let bus = match_bus();
        let bench = crate::BENCH_MATCH_DEVICES;
        for (from, to, problem) in [
            (
                "load_setpoint = \"ao.load\"\n",
                "",
                "key `load_setpoint`: missing; `tune_setpoint` is given",
            ),
            (
                "tune_setpoint = \"ao.tune\"\n",
                "",
                "key `tune_setpoint`: missing; `load_setpoint` is given",
            ),
            (
                "\"ao.load\"",
                "\"ao2.ch1.value\"",
                "key `load_setpoint`: scaled in V; this needs %",
            ),
            (
                "\"ai.tune\"",
                "\"ai2.ch1.value\"",
                "key `tune_position`: scaled in V; this needs %",
            ),
            (
                "\"ai.tune\"",
                "\"ai.load\"",
                "key `tune_position`: `ai.load` is already used by this device's",
            ),
            (
                "\"relay.ch1\"",
                "\"di.ch1\"",
                "key `hold`: `di.ch1` is not an output",
            ),
            (
                "load_preset = 40.0",
                "load_preset = 140.0",
                "key `load_preset`: must be 0 to 100",
            ),
            (
                "tune_preset = 60.0",
                "tune_preset = nan",
                "key `tune_preset`: must be 0 to 100",
            ),
            (
                "tolerance = 2.0",
                "tolerance = 0.0",
                "key `tolerance`: must be a number above zero",
            ),
            (
                "move_timeout_ms = 5000",
                "move_timeout_ms = 10",
                "key `move_timeout_ms`: 10 ms is too short",
            ),
            (
                "tuning = \"di.ch3\"",
                "active_low = [\"tuning\"]",
                "key `active_low`: `tuning` is not wired",
            ),
            (
                "tuning = \"di.ch3\"",
                "active_low = [\"hold\"]",
                "key `active_low`: `hold` is not one of tuning, failed",
            ),
        ] {
            assert!(bench.contains(from), "{from}");
            let p = load(&bench.replacen(from, to, 1), &bus).unwrap_err();
            assert!(p.contains(problem), "{from} -> {to}: {p}");
        }
        let p = load(&format!("{FREEZES}mag_error = \"ao.load\"\n"), &bus).unwrap_err();
        assert!(
            p.contains("key `mag_error`: `ao.load` is not an input"),
            "{p}"
        );
    }

    /// A small file of each kind on a bus with signals to spare. A kind
    /// with two forms is here in both.
    fn samples() -> Vec<(DeviceKind, ResolvedBus, String)> {
        let device = |kind: DeviceKind, keys: &str| {
            format!(
                "[[device]]\nname = \"d1\"\ntype = \"{}\"\n{keys}",
                kind.word()
            )
        };
        let bare = |text: &str| {
            let lines: Vec<&str> = text
                .lines()
                .map(|l| l.split('#').next().unwrap().trim())
                .filter(|l| !l.is_empty())
                .collect();
            lines.join("\n") + "\n"
        };
        use DeviceKind as K;
        vec![
            (K::Valve, bus(), bare(VALVE)),
            (
                K::Valve,
                bus(),
                device(
                    K::Valve,
                    "normally = \"open\"\noutput = \"do.ch1\"\nopen_travel_ms = 200\n\
                     close_travel_ms = 200\non_fault = \"off\"\n",
                ),
            ),
            (
                K::TwoPosition,
                bus(),
                device(
                    K::TwoPosition,
                    "output = \"do.ch1\"\nrest_input = \"di.ch2\"\n\
                     actuated_input = \"di.ch3\"\nactuate_timeout_ms = 2000\n\
                     return_timeout_ms = 2000\non_fault = \"hold\"\n",
                ),
            ),
            (
                K::TwoPosition,
                bus(),
                device(
                    K::TwoPosition,
                    "output = \"do.ch1\"\nrest_travel_ms = 200\nactuated_travel_ms = 200\n\
                     on_fault = \"hold\"\n",
                ),
            ),
            (K::Gauge, bus(), bare(GAUGE)),
            (
                K::Gauge,
                bus(),
                device(K::Gauge, "input = \"ai.ch1.value\"\nmin = 0\nmax = 10\n"),
            ),
            (K::Mfc, mfc_bus(), bare(crate::BENCH_MFC_DEVICES)),
            (K::TurboPump, bus(), bare(crate::BENCH_TURBO_DEVICES)),
            (K::RfGenerator, rf_bus(), bare(crate::BENCH_RF_DEVICES)),
            (K::ThrottleValve, demo_bus(), bare(APC)),
            (K::TemperatureController, heater_bus(), HEATER.to_owned()),
            (
                K::Contactor,
                bus(),
                device(K::Contactor, "output = \"do.ch4\"\nswitch_ms = 100\n"),
            ),
            (
                K::Contactor,
                bus(),
                device(
                    K::Contactor,
                    "output = \"do.ch4\"\ncontact_input = \"di.ch4\"\ntimeout_ms = 200\n",
                ),
            ),
            (K::RfMatch, match_bus(), bare(crate::BENCH_MATCH_DEVICES)),
            (K::RfMatch, match_bus(), FREEZES.to_owned()),
            (K::CryoPump, bus(), CRYO.to_owned()),
            (K::GenevaIndexer, bus(), GENEVA.to_owned()),
            (K::RotationDrive, bus(), DRIVE.to_owned()),
            (
                K::GenevaIndexer,
                bus(),
                with(GENEVA, "reverse", "\"do.ch2\"") + "reverse_wait_ms = 500\n",
            ),
        ]
    }

    /// A cryo pump on the bench's volts, through a curve.
    const CRYO: &str = r#"[[device]]
name = "cryo_pump"
type = "cryo_pump"
compressor = "do.ch1"
temperature = "ai.ch1.value"
curve = "DT-500DRC-E1"
running_input = "di.ch2"
cold_below_k = 20.0
warm_above_k = 25.0
cooldown_timeout_ms = 10800000
warm_ms = 60000
on_fault = "hold"
"#;

    /// A dome on the bench, in the volts of its output.
    const DRIVE: &str = r#"[[device]]
name = "rotation_drive"
type = "rotation_drive"
speed = "ao.ch1.value"
turn_input = "di.ch1"
min_speed = 1.25
start_timeout_ms = 20000
turn_timeout_ms = 15000
stop_ms = 3000
"#;

    #[test]
    fn a_rotation_drive_resolves_and_a_bad_one_is_refused_by_key() {
        let bus = bus();
        let d = load(&with(DRIVE, "park_speed", "2.0"), &bus).unwrap();
        let DeviceSpec::RotationDrive { config, unit, .. } = &d.devices[0].spec else {
            panic!("{d:?}");
        };
        assert_eq!((config.min_speed, config.max_speed), (1.25, 10.0));
        assert_eq!((config.park_speed, unit.as_str()), (Some(2.0), "V"));
        assert_eq!(config.input_filter, BusDuration::from_millis(50));
        for (key, value, want) in [
            ("speed", "\"do.ch1\"", "needs an analog signal"),
            ("speed", "\"ai.ch1.value\"", "is not an output"),
            ("min_speed", "0.0", "0 V is not above 0, up to 10 V"),
            ("min_speed", "11.0", "is not above 0, up to 10 V"),
            ("min_speed", "nan", "is not above 0"),
            ("park_speed", "1.0", "1 V is not 1.25 to 10 V"),
            (
                "start_timeout_ms",
                "14000",
                "no shorter than `turn_timeout_ms`",
            ),
            ("stop_ms", "0", "too short"),
            (
                "input_filter_ms",
                "15000",
                "must be shorter than `turn_timeout_ms`",
            ),
        ] {
            let p = load(&with(DRIVE, key, value), &bus).unwrap_err();
            assert!(p.contains(&format!("key `{key}`")), "{p}");
            assert!(p.contains(want), "{key} = {value}: {p}");
        }
        // An output that cannot give zero, and one with no unit.
        let n = bus.signal("ao.ch1.value").unwrap();
        let mut offset = bus.clone();
        offset.signals[n].scale.as_mut().unwrap().eng = [1.0, 5.0];
        assert!(load(DRIVE, &offset).unwrap_err().contains("must reach 0"));
        offset.signals[n].scale = None;
        assert!(load(DRIVE, &offset).unwrap_err().contains("has no scale"));
    }

    /// An indexer of six pockets on the bench.
    const GENEVA: &str = r#"[[device]]
name = "geneva_indexer"
type = "geneva_indexer"
run = "do.ch1"
index_input = "di.ch1"
position_inputs = ["di.ch2", "di.ch3", "di.ch4"]
codes = [1, 2, 3, 4, 5, 6]
step_timeout_ms = 8000
"#;

    #[test]
    fn a_geneva_indexer_resolves_forward_only_and_with_a_direction() {
        let bus = bus();
        let d = load(GENEVA, &bus).unwrap();
        let DeviceSpec::GenevaIndexer {
            config,
            run,
            reverse,
            index_input,
            position_inputs,
        } = &d.devices[0].spec
        else {
            panic!("{d:?}");
        };
        assert_eq!(bus.signals[*run].name, "do.ch1");
        assert_eq!(bus.signals[*index_input].name, "di.ch1");
        let names: Vec<_> = position_inputs
            .iter()
            .map(|s| &bus.signals[*s].name)
            .collect();
        assert_eq!(names, ["di.ch2", "di.ch3", "di.ch4"]);
        assert_eq!((*reverse, config.reverse, config.leave), (None, None, None));
        assert_eq!((config.codes.count(), config.codes.pocket(6)), (6, Some(6)));
        assert_eq!(config.forward, GenevaCount::Up);
        assert_eq!(config.input_filter, BusDuration::from_millis(50));
        assert_eq!(d.devices[0].unit(), None);

        let both = with(GENEVA, "reverse", "\"do.ch2\"")
            + "reverse_wait_ms = 500\nshortest = true\nforward_counts = \"down\"\nleave_ms = 2000\n";
        let d = load(&both, &bus).unwrap();
        let DeviceSpec::GenevaIndexer { config, .. } = &d.devices[0].spec else {
            panic!("{d:?}");
        };
        let reverse = config.reverse.unwrap();
        assert_eq!(
            (reverse.wait, reverse.shortest),
            (BusDuration::from_millis(500), true)
        );
        assert_eq!(config.forward, GenevaCount::Down);
        assert_eq!(config.leave, Some(BusDuration::from_millis(2000)));
    }

    #[test]
    fn a_bad_geneva_indexer_is_refused_by_key() {
        let bus = bus();
        for (key, value, want) in [
            ("position_inputs", "[]", "0 inputs; give 1 to 5"),
            (
                "position_inputs",
                "[\"di.ch2\", \"di.ch2\"]",
                "already used by this device's",
            ),
            ("position_inputs", "[\"do.ch2\"]", "is not an input"),
            (
                "index_input",
                "\"di.ch2\"",
                "already used by this device's `index_input`",
            ),
            ("codes", "[1]", "1 pockets; give 2 to 16"),
            ("codes", "[1, 2, 8]", "pocket 3 has 8; 3 inputs read 0 to 7"),
            ("codes", "[1, 2, 1]", "pockets 1 and 3 both have 1"),
            ("forward_counts", "\"left\"", "is not \"up\" or \"down\""),
            ("leave_ms", "50", "must be longer than `input_filter_ms`"),
            ("leave_ms", "9000", "no longer than `step_timeout_ms`"),
            (
                "input_filter_ms",
                "8000",
                "must be shorter than `step_timeout_ms`",
            ),
            ("reverse_wait_ms", "500", "applies only with `reverse`"),
            ("shortest", "true", "applies only with `reverse`"),
        ] {
            let p = load(&with(GENEVA, key, value), &bus).unwrap_err();
            assert!(p.contains(want), "{key} = {value}: {p}");
        }
        let p = load(&with(GENEVA, "reverse", "\"do.ch2\""), &bus).unwrap_err();
        assert!(p.contains("key `reverse_wait_ms`: missing"), "{p}");
    }

    /// `CRYO` on an input in kelvin, which needs no curve.
    fn cryo_in_kelvin() -> (ResolvedBus, String) {
        let mut bus = bus();
        let n = bus.signal("ai.ch1.value").unwrap();
        bus.signals[n].scale.as_mut().unwrap().unit = "K".into();
        (bus, without(CRYO, "curve"))
    }

    #[test]
    fn a_cryo_pump_resolves_with_and_without_a_curve() {
        let bus = bus();
        let d = load(CRYO, &bus).unwrap();
        let DeviceSpec::CryoPump {
            config,
            compressor,
            temperature,
            curve,
            running_input,
        } = &d.devices[0].spec
        else {
            panic!("{d:?}");
        };
        assert_eq!(bus.signals[*compressor].name, "do.ch1");
        assert_eq!(bus.signals[*temperature].name, "ai.ch1.value");
        assert_eq!(*running_input, bus.signal("di.ch2"));
        assert_eq!(curve.as_ref().unwrap().kelvin(1.8390), Some(15.0));
        assert_eq!((config.cold_below, config.warm_above), (20.0, 25.0));
        // Three hours, in milliseconds.
        assert_eq!(config.cooldown_timeout.as_secs_f32(), 10_800.0);
        assert_eq!(config.input_filter, BusDuration::from_millis(500));
        assert_eq!(config.on_fault, CryoOnFault::Hold);
        assert_eq!(d.devices[0].unit(), Some("K"));
        let threshold = vc_api::ValuePlace::Threshold;
        assert_eq!(d.devices[0].value_range(threshold), Some((1.4, 330.0)));

        let (kelvin, text) = cryo_in_kelvin();
        let d = load(&text, &kelvin).unwrap();
        assert_eq!(d.devices[0].value_range(threshold), Some((1.0, 400.0)));
    }

    #[test]
    fn a_bad_cryo_pump_is_refused_by_key() {
        let bus = bus();
        for (key, value, want) in [
            ("curve", "\"DT-470\"", "there is no curve `DT-470`"),
            ("temperature", "\"di.ch3\"", "needs an analog signal"),
            ("cold_below_k", "nan", "NaN K is not within 1.4 to 330 K"),
            ("cold_below_k", "0.5", "0.5 K is not within"),
            ("warm_above_k", "350.0", "350 K is not within"),
            ("warm_above_k", "20.0", "must be above `cold_below_k`"),
            ("cooldown_timeout_ms", "0", "too short"),
            ("warm_ms", "0", "too short"),
            ("on_fault", "\"stop\"", "is not \"hold\" or \"off\""),
        ] {
            let p = load(&with(CRYO, key, value), &bus).unwrap_err();
            assert!(p.contains(&format!("key `{key}`")), "{p}");
            assert!(p.contains(want), "{key} = {value}: {p}");
        }
        // Volts with no curve, and a curve with no volts.
        let p = load(&without(CRYO, "curve"), &bus).unwrap_err();
        assert!(p.contains("scaled in V; this needs K, or V and"), "{p}");
        let (kelvin, _) = cryo_in_kelvin();
        let p = load(CRYO, &kelvin).unwrap_err();
        assert!(p.contains("takes volts; this is K"), "{p}");
        // With no curve: about 0 K is what a wire that is off reads.
        let text = with(&without(CRYO, "curve"), "cold_below_k", "0.5");
        let p = load(&text, &kelvin).unwrap_err();
        assert!(p.contains("0.5 K is not within 1 to 400 K"), "{p}");
    }

    fn line_of<'t>(text: &'t str, key: &str) -> Option<&'t str> {
        text.lines()
            .find(|l| l.split('=').next().unwrap().trim() == key)
    }

    fn without(text: &str, key: &str) -> String {
        match line_of(text, key) {
            Some(line) => text.replace(&format!("{line}\n"), ""),
            None => text.to_owned(),
        }
    }

    fn with(text: &str, key: &str, value: &str) -> String {
        format!("{}{key} = {value}\n", without(text, key))
    }

    /// `Ok` with the devices, or the problem.
    fn load(text: &str, bus: &ResolvedBus) -> Result<ResolvedDevices, String> {
        resolve_devices("d.toml", text, bus).map_err(|e| e.to_string())
    }

    /// A key applies in this sample: its `when` holds, and the key it can
    /// stand in for is not given.
    fn applies(key: &DeviceKey, text: &str) -> bool {
        let when = match key.when {
            None => true,
            Some(KeyWhen::Given(other)) => line_of(text, other).is_some(),
            Some(KeyWhen::Is(other, word)) => {
                line_of(text, other).is_some_and(|l| l.ends_with(&format!("\"{word}\"")))
            }
        };
        let instead = matches!(key.need, KeyNeed::Or(other) if line_of(text, other).is_some());
        when && !instead
    }

    /// The table and the file's structure have the same keys, so a key
    /// cannot be read and left out of the table.
    #[test]
    fn the_key_table_and_the_file_have_the_same_keys() {
        let raw: RawFile = toml::from_str(VALVE).unwrap();
        let read: Vec<&str> = raw.device[0].given().iter().map(|(k, _)| *k).collect();
        for kind in DeviceKind::ALL.iter().copied() {
            let keys = device_keys(kind);
            for (n, key) in keys.iter().enumerate() {
                assert!(read.contains(&key.name), "{kind:?} {}", key.name);
                assert!(!keys[..n].iter().any(|k| k.name == key.name), "{key:?}");
                let others = [
                    match key.need {
                        KeyNeed::Or(other) => Some(other),
                        _ => None,
                    },
                    match key.when {
                        Some(KeyWhen::Given(other) | KeyWhen::Is(other, _)) => Some(other),
                        None => None,
                    },
                ];
                for other in others.into_iter().flatten() {
                    assert!(device_key(kind, other).is_some(), "{key:?}");
                }
                if let (KeyType::Choice(words), KeyNeed::Default(KeyDefault::Word(word))) =
                    (key.ty, key.need)
                {
                    assert!(words.contains(&word), "{key:?}");
                }
            }
        }
        for key in read {
            assert!(
                DeviceKind::ALL
                    .iter()
                    .any(|k| device_key(*k, key).is_some()),
                "`{key}` is no kind's"
            );
        }
    }

    /// Every key of another kind is refused by name.
    #[test]
    fn a_key_not_in_the_table_is_refused() {
        for (kind, bus, text) in samples() {
            load(&text, &bus).unwrap();
            for other in DeviceKind::ALL.iter().flat_map(|k| device_keys(*k)) {
                if device_key(kind, other.name).is_some() {
                    continue;
                }
                let value = match other.ty {
                    KeyType::Duration => "1000",
                    KeyType::Number => "1.0",
                    KeyType::Keys(_) => "[]",
                    KeyType::Signals(..) => "[\"x\"]",
                    KeyType::Whole => "[1, 2]",
                    KeyType::Flag => "true",
                    KeyType::Signal(..) | KeyType::Choice(_) | KeyType::Unit | KeyType::Curve => {
                        "\"x\""
                    }
                };
                let p = load(&with(&text, other.name, value), &bus).unwrap_err();
                assert!(
                    p.contains(&format!("key `{}`: does not apply to type", other.name)),
                    "{kind:?}: {p}"
                );
            }
        }
    }

    /// What the table says a file without a key means is what it means.
    #[test]
    fn a_missing_key_is_an_error_or_its_default() {
        for (kind, bus, text) in samples() {
            for key in device_keys(kind).iter().filter(|k| applies(k, &text)) {
                let name = key.name;
                let less = without(&text, name);
                let loaded = load(&less, &bus);
                match key.need {
                    KeyNeed::Required => {
                        let p = loaded.unwrap_err();
                        assert!(p.contains(&format!("key `{name}`: missing")), "{p}");
                    }
                    // One message for the pair, at the input, naming both.
                    KeyNeed::Or(other) => {
                        let p = loaded.unwrap_err();
                        assert!(p.contains(": missing; give"), "{p}");
                        for k in [name, other] {
                            assert!(p.contains(&format!("`{k}`")), "{p}");
                        }
                    }
                    KeyNeed::Optional => {
                        // `active_low` names the inputs, so it is not here
                        // to be wrong when one of them goes. Nor are the
                        // keys that apply only with this one.
                        let mut less = without(&less, "active_low");
                        for other in device_keys(kind) {
                            if other.when == Some(KeyWhen::Given(name)) {
                                less = without(&less, other.name);
                            }
                        }
                        // A curve is for volts: without one the input is in K.
                        let mut bus = bus.clone();
                        if name == "curve" {
                            for scale in bus.signals.iter_mut().filter_map(|s| s.scale.as_mut()) {
                                scale.unit = "K".into();
                            }
                        }
                        load(&less, &bus).unwrap();
                    }
                    KeyNeed::Default(default) => {
                        let value = match default {
                            KeyDefault::Ms(ms) => ms.to_string(),
                            KeyDefault::Number(v) => format!("{v:?}"),
                            KeyDefault::Word(word) => format!("\"{word}\""),
                            KeyDefault::Flag(v) => v.to_string(),
                            // Tested by itself below.
                            KeyDefault::ScaleUnit(_) => continue,
                        };
                        // A default that makes other keys of the sample not
                        // apply is seen in the kind's other sample.
                        let Ok(loaded) = loaded else {
                            assert!(line_of(&text, name).is_some(), "{kind:?} {name}");
                            continue;
                        };
                        let given = load(&with(&less, name, &value), &bus).unwrap();
                        assert_eq!(loaded, given, "{kind:?} {name}");
                    }
                }
            }
        }
    }

    /// A key given when it does not apply is refused by name.
    #[test]
    fn a_key_that_does_not_apply_is_refused() {
        let mut seen = 0;
        for (kind, bus, text) in samples() {
            for key in device_keys(kind).iter().filter(|k| !applies(k, &text)) {
                if line_of(&text, key.name).is_some() {
                    panic!("{kind:?}: the sample gives `{}`", key.name);
                }
                let value = match key.ty {
                    KeyType::Duration => "1000".to_owned(),
                    KeyType::Number => "1.0".to_owned(),
                    KeyType::Choice(words) => format!("\"{}\"", words[0]),
                    KeyType::Flag => "true".to_owned(),
                    _ => format!("\"{}\"", spare(&bus, &text, key)),
                };
                let p = load(&with(&text, key.name, &value), &bus).unwrap_err();
                // Of two keys that exclude each other, either may be named.
                assert!(p.contains(&format!("`{}`", key.name)), "{kind:?}: {p}");
                seen += 1;
            }
        }
        assert!(seen > 10, "{seen}");
    }

    /// A signal of `key`'s direction and kind that `text` does not use.
    fn spare(bus: &ResolvedBus, text: &str, key: &DeviceKey) -> String {
        let KeyType::Signal(dir, kind) = key.ty else {
            panic!("{key:?} is not a signal");
        };
        bus.signals
            .iter()
            .find(|s| {
                s.direction == dir && s.kind() == kind && !text.contains(&format!("\"{}\"", s.name))
            })
            .unwrap_or_else(|| panic!("no spare signal for {key:?}"))
            .name
            .clone()
    }

    /// Every word of a choice is taken, and no other.
    #[test]
    fn the_words_of_a_choice_are_the_tables() {
        for (kind, bus, text) in samples() {
            for key in device_keys(kind).iter().filter(|k| applies(k, &text)) {
                let KeyType::Choice(words) = key.ty else {
                    continue;
                };
                for word in words {
                    if let Err(p) = load(&with(&text, key.name, &format!("\"{word}\"")), &bus) {
                        // Only because another key now applies, or does not.
                        assert!(!p.contains(&format!("key `{}`", key.name)), "{kind:?}: {p}");
                    }
                }
                let p = load(&with(&text, key.name, "\"nonsense\""), &bus).unwrap_err();
                assert!(
                    p.contains(&format!("key `{}`: `nonsense` is not", key.name)),
                    "{p}"
                );
            }
        }
    }

    /// The unit with none in the file, on signals with no scale.
    #[test]
    fn the_unit_falls_back_to_the_tables() {
        for (kind, mut bus, text) in samples() {
            let Some(KeyNeed::Default(KeyDefault::ScaleUnit(unit))) =
                device_key(kind, "unit").map(|k| k.need)
            else {
                continue;
            };
            // A log gauge needs its input in volts.
            if !text.contains("\"log\"") {
                for signal in &mut bus.signals {
                    signal.scale = None;
                }
            }
            let d = load(&without(&text, "unit"), &bus).unwrap();
            assert_eq!(d.devices[0].unit(), Some(unit), "{kind:?}");
        }
    }

    /// The keys said to bound a value are the ones that do.
    #[test]
    fn a_values_range_comes_from_the_keys_named_for_it() {
        for (kind, bus, text) in samples() {
            let d = load(&text, &bus).unwrap();
            let end = |end: RangeEnd| match end {
                RangeEnd::Zero => 0.0,
                RangeEnd::FullTravel => 100.0,
                RangeEnd::Coldest => 1.4,
                RangeEnd::Warmest => 330.0,
                RangeEnd::One => 1.0,
                RangeEnd::Top(_) => 10.0,
                RangeEnd::Count(key) => line_of(&text, key).unwrap().split(',').count() as f32,
                RangeEnd::Key(key) => {
                    let line = line_of(&text, key).unwrap();
                    line.split('=').nth(1).unwrap().trim().parse().unwrap()
                }
            };
            // A match without set positions takes no value (D192).
            if kind == DeviceKind::RfMatch && line_of(&text, "load_setpoint").is_none() {
                continue;
            }
            for place in kind.value_places() {
                let (low, high) = value_range_keys(kind, *place).unwrap();
                assert_eq!(
                    d.devices[0].value_range(*place),
                    Some((end(low), end(high))),
                    "{kind:?}"
                );
            }
        }
    }
}
