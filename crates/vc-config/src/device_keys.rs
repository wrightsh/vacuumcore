//! The keys each device kind takes in a device file, as a table (Goal 16,
//! D167).
//!
//! The parser in `devices.rs` reads this table for which keys a kind
//! takes, the words of a choice, and every default, so a device document
//! printed from it cannot differ from what a file may say.

use vc_api::{DeviceCommand, DeviceKind, ValuePlace};

use crate::devices::{MATCH_STATUS_INPUTS, RF_STATUS_INPUTS};
use crate::{Direction, SignalKind};

/// One key of a device kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeviceKey {
    pub name: &'static str,
    pub ty: KeyType,
    pub need: KeyNeed,
    /// The key applies only then, and is refused otherwise.
    pub when: Option<KeyWhen>,
}

/// What a key's value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyType {
    /// The name of a bus signal.
    Signal(Direction, SignalKind),
    /// A whole number of milliseconds.
    Duration,
    Number,
    /// One of these words.
    Choice(&'static [&'static str]),
    /// The name of a unit.
    Unit,
    /// The name of a sensor curve in the catalogue (Goal 21, D204).
    Curve,
    /// A list of names of bus signals (Goal 21, D205).
    Signals(Direction, SignalKind),
    /// A list of whole numbers.
    Whole,
    /// true or false.
    Flag,
    /// A list of these keys of the same device.
    Keys(&'static [&'static str]),
}

/// What a file without the key means.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyNeed {
    /// An error.
    Required,
    /// An error, unless this other key is given in its place. Both is an
    /// error too.
    Or(&'static str),
    /// The device is without it.
    Optional,
    Default(KeyDefault),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyDefault {
    Ms(u64),
    Number(f32),
    Word(&'static str),
    Flag(bool),
    /// The unit the device's signals are scaled in, when it is one the
    /// kind can take, or else this one.
    ScaleUnit(&'static str),
}

/// When a key applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyWhen {
    /// This other key is given.
    Given(&'static str),
    /// This other key has this value.
    Is(&'static str, &'static str),
}

use KeyDefault::{Ms, Number as Num, ScaleUnit, Word};
use KeyNeed::{Default, Optional, Or, Required};

const DIGITAL_IN: KeyType = KeyType::Signal(Direction::Input, SignalKind::Digital);
const DIGITAL_OUT: KeyType = KeyType::Signal(Direction::Output, SignalKind::Digital);
const ANALOG_IN: KeyType = KeyType::Signal(Direction::Input, SignalKind::Analog);
const ANALOG_OUT: KeyType = KeyType::Signal(Direction::Output, SignalKind::Analog);
const DURATION: KeyType = KeyType::Duration;
const NUMBER: KeyType = KeyType::Number;

const fn key(name: &'static str, ty: KeyType, need: KeyNeed) -> DeviceKey {
    DeviceKey {
        name,
        ty,
        need,
        when: None,
    }
}

const fn key_when(name: &'static str, ty: KeyType, need: KeyNeed, when: KeyWhen) -> DeviceKey {
    DeviceKey {
        name,
        ty,
        need,
        when: Some(when),
    }
}

const TWO_POSITION: &[DeviceKey] = &[
    key("output", DIGITAL_OUT, Required),
    key("actuated_input", DIGITAL_IN, Or("actuated_travel_ms")),
    key("rest_input", DIGITAL_IN, Or("rest_travel_ms")),
    key_when(
        "actuate_timeout_ms",
        DURATION,
        Required,
        KeyWhen::Given("actuated_input"),
    ),
    key_when(
        "return_timeout_ms",
        DURATION,
        Required,
        KeyWhen::Given("rest_input"),
    ),
    key("actuated_travel_ms", DURATION, Or("actuated_input")),
    key("rest_travel_ms", DURATION, Or("rest_input")),
    key("input_filter_ms", DURATION, Default(Ms(50))),
    key("on_fault", KeyType::Choice(&["off", "hold"]), Required),
];

const VALVE: &[DeviceKey] = &[
    key("normally", KeyType::Choice(&["closed", "open"]), Required),
    key("output", DIGITAL_OUT, Required),
    key("open_input", DIGITAL_IN, Or("open_travel_ms")),
    key("closed_input", DIGITAL_IN, Or("close_travel_ms")),
    key_when(
        "open_timeout_ms",
        DURATION,
        Required,
        KeyWhen::Given("open_input"),
    ),
    key_when(
        "close_timeout_ms",
        DURATION,
        Required,
        KeyWhen::Given("closed_input"),
    ),
    key("open_travel_ms", DURATION, Or("open_input")),
    key("close_travel_ms", DURATION, Or("closed_input")),
    key("input_filter_ms", DURATION, Default(Ms(50))),
    key("on_fault", KeyType::Choice(&["off", "hold"]), Required),
];

const LOG: KeyWhen = KeyWhen::Is("conversion", "log");

const GAUGE: &[DeviceKey] = &[
    key("input", ANALOG_IN, Required),
    key(
        "conversion",
        KeyType::Choice(&["linear", "log"]),
        Default(Word("linear")),
    ),
    key_when("volts_per_decade", NUMBER, Required, LOG),
    key_when("offset_v", NUMBER, Required, LOG),
    key("min", NUMBER, Required),
    key("max", NUMBER, Required),
    key("unit", KeyType::Unit, Default(ScaleUnit("Torr"))),
];

const MFC: &[DeviceKey] = &[
    key("setpoint", ANALOG_OUT, Required),
    key("flow", ANALOG_IN, Required),
    key("full_scale", NUMBER, Required),
    key("tolerance_pct", NUMBER, Required),
    key("settle_ms", DURATION, Required),
    key("settle_timeout_ms", DURATION, Required),
    key("deviation_ms", DURATION, Required),
    key(
        "on_fault",
        KeyType::Choice(&["zero", "hold"]),
        Default(Word("zero")),
    ),
    key("unit", KeyType::Unit, Default(ScaleUnit(""))),
];

const TURBO_PUMP: &[DeviceKey] = &[
    key("output", DIGITAL_OUT, Required),
    key("at_speed_input", DIGITAL_IN, Required),
    key("accelerating_input", DIGITAL_IN, Optional),
    key("accel_timeout_ms", DURATION, Required),
    key("rundown_ms", DURATION, Required),
    key(
        "on_fault",
        KeyType::Choice(&["off", "hold"]),
        Default(Word("off")),
    ),
    key("input_filter_ms", DURATION, Default(Ms(50))),
];

const SELECTABLE: KeyWhen = KeyWhen::Is("regulation", "selectable");

const RF_GENERATOR: &[DeviceKey] = &[
    key("rf_on", DIGITAL_OUT, Required),
    key("setpoint", ANALOG_OUT, Required),
    key("forward", ANALOG_IN, Required),
    key("reflected", ANALOG_IN, Required),
    key("rf_status", DIGITAL_IN, Optional),
    key("ac_on", DIGITAL_IN, Optional),
    key("overtemp", DIGITAL_IN, Optional),
    key("at_limit", DIGITAL_IN, Optional),
    key("active_low", KeyType::Keys(&RF_STATUS_INPUTS), Optional),
    key("min_power", NUMBER, Default(Num(0.0))),
    key("max_power", NUMBER, Required),
    key("tolerance_pct", NUMBER, Required),
    key("min_tolerance_w", NUMBER, Required),
    key("ramp_timeout_ms", DURATION, Required),
    key("deviation_ms", DURATION, Required),
    key("reflected_limit_w", NUMBER, Required),
    key("reflected_ms", DURATION, Required),
    key("input_filter_ms", DURATION, Default(Ms(50))),
    key("unit", KeyType::Unit, Default(ScaleUnit("W"))),
    key(
        "regulation",
        KeyType::Choice(&["forward", "load", "selectable"]),
        Default(Word("forward")),
    ),
    key_when("regulation_output", DIGITAL_OUT, Required, SELECTABLE),
    key_when(
        "regulation_load_level",
        KeyType::Choice(&["on", "off"]),
        Default(Word("on")),
        SELECTABLE,
    ),
];

const THROTTLE_VALVE: &[DeviceKey] = &[
    key("setpoint", ANALOG_OUT, Required),
    key("pressure", ANALOG_IN, Required),
    key("position", ANALOG_IN, Required),
    key("open_output", DIGITAL_OUT, Required),
    key("close_output", DIGITAL_OUT, Required),
    key("open_input", DIGITAL_IN, Required),
    key("closed_input", DIGITAL_IN, Required),
    key("full_scale", NUMBER, Required),
    key("tolerance_pct", NUMBER, Required),
    key("min_tolerance", NUMBER, Required),
    key("settle_ms", DURATION, Required),
    key("settle_timeout_ms", DURATION, Required),
    key("deviation_ms", DURATION, Required),
    key("travel_timeout_ms", DURATION, Required),
    key("input_filter_ms", DURATION, Default(Ms(50))),
    key("on_fault", KeyType::Choice(&["off"]), Default(Word("off"))),
];

const CONTACTOR: &[DeviceKey] = &[
    key("output", DIGITAL_OUT, Required),
    key("contact_input", DIGITAL_IN, Or("switch_ms")),
    key_when(
        "timeout_ms",
        DURATION,
        Required,
        KeyWhen::Given("contact_input"),
    ),
    key("switch_ms", DURATION, Or("contact_input")),
    key("input_filter_ms", DURATION, Default(Ms(50))),
    key("on_fault", KeyType::Choice(&["off"]), Default(Word("off"))),
];

const TEMPERATURE_CONTROLLER: &[DeviceKey] = &[
    key("setpoint", ANALOG_OUT, Required),
    key("temperature", ANALOG_IN, Required),
    key("run_output", DIGITAL_OUT, Required),
    key("alarm_input", DIGITAL_IN, Optional),
    key("power", ANALOG_IN, Optional),
    key("min", NUMBER, Required),
    key("max", NUMBER, Required),
    key("tolerance", NUMBER, Required),
    key("settle_ms", DURATION, Required),
    key("settle_timeout_ms", DURATION, Required),
    key("deviation_ms", DURATION, Required),
    key("input_filter_ms", DURATION, Default(Ms(50))),
    key(
        "on_fault",
        KeyType::Choice(&["off", "hold"]),
        Default(Word("off")),
    ),
];

/// With the two set position outputs, which are given together (D192).
const POSITIONED: KeyWhen = KeyWhen::Given("load_setpoint");

const RF_MATCH: &[DeviceKey] = &[
    key("hold", DIGITAL_OUT, Required),
    key("load_setpoint", ANALOG_OUT, Optional),
    key_when("tune_setpoint", ANALOG_OUT, Required, POSITIONED),
    key("load_position", ANALOG_IN, Required),
    key("tune_position", ANALOG_IN, Required),
    key("tuning", DIGITAL_IN, Optional),
    key("failed", DIGITAL_IN, Optional),
    key("active_low", KeyType::Keys(&MATCH_STATUS_INPUTS), Optional),
    key("dc_bias", ANALOG_IN, Optional),
    key("mag_error", ANALOG_IN, Optional),
    key("phase_error", ANALOG_IN, Optional),
    key_when("load_preset", NUMBER, Required, POSITIONED),
    key_when("tune_preset", NUMBER, Required, POSITIONED),
    key_when("tolerance", NUMBER, Default(Num(2.0)), POSITIONED),
    key_when("move_timeout_ms", DURATION, Required, POSITIONED),
    key_when("deviation_ms", DURATION, Required, POSITIONED),
    key("input_filter_ms", DURATION, Default(Ms(50))),
];

const CRYO_PUMP: &[DeviceKey] = &[
    key("compressor", DIGITAL_OUT, Required),
    key("temperature", ANALOG_IN, Required),
    key("curve", KeyType::Curve, Optional),
    key("running_input", DIGITAL_IN, Optional),
    key("cold_below_k", NUMBER, Required),
    key("warm_above_k", NUMBER, Required),
    key("cooldown_timeout_ms", DURATION, Required),
    key("warm_ms", DURATION, Required),
    // Longer than for an input that only bounces: a compressor's contactor
    // has to close in it.
    key("input_filter_ms", DURATION, Default(Ms(500))),
    key(
        "on_fault",
        KeyType::Choice(&["hold", "off"]),
        Default(Word("hold")),
    ),
];

const GENEVA_INDEXER: &[DeviceKey] = &[
    key("run", DIGITAL_OUT, Required),
    key("reverse", DIGITAL_OUT, Optional),
    key("index_input", DIGITAL_IN, Required),
    key(
        "position_inputs",
        KeyType::Signals(Direction::Input, SignalKind::Digital),
        Required,
    ),
    key("codes", KeyType::Whole, Required),
    key(
        "forward_counts",
        KeyType::Choice(&["up", "down"]),
        Default(Word("up")),
    ),
    key("step_timeout_ms", DURATION, Required),
    key("leave_ms", DURATION, Optional),
    key_when(
        "reverse_wait_ms",
        DURATION,
        Required,
        KeyWhen::Given("reverse"),
    ),
    key_when(
        "shortest",
        KeyType::Flag,
        Default(KeyDefault::Flag(false)),
        KeyWhen::Given("reverse"),
    ),
    key("input_filter_ms", DURATION, Default(Ms(50))),
];

const ROTATION_DRIVE: &[DeviceKey] = &[
    key("speed", ANALOG_OUT, Required),
    key("turn_input", DIGITAL_IN, Required),
    key("min_speed", NUMBER, Required),
    key("start_timeout_ms", DURATION, Required),
    key("turn_timeout_ms", DURATION, Required),
    key("stop_ms", DURATION, Required),
    key("park_speed", NUMBER, Optional),
    key("input_filter_ms", DURATION, Default(Ms(50))),
];

/// The keys of a `[[device]]` of `kind`, besides those every kind has:
/// `name`, `system`, `type`, and `[[device.interlock]]`.
pub fn device_keys(kind: DeviceKind) -> &'static [DeviceKey] {
    match kind {
        DeviceKind::TwoPosition => TWO_POSITION,
        DeviceKind::Valve => VALVE,
        DeviceKind::Gauge => GAUGE,
        DeviceKind::Mfc => MFC,
        DeviceKind::TurboPump => TURBO_PUMP,
        DeviceKind::RfGenerator => RF_GENERATOR,
        DeviceKind::ThrottleValve => THROTTLE_VALVE,
        DeviceKind::TemperatureController => TEMPERATURE_CONTROLLER,
        DeviceKind::Contactor => CONTACTOR,
        DeviceKind::RfMatch => RF_MATCH,
        DeviceKind::CryoPump => CRYO_PUMP,
        DeviceKind::GenevaIndexer => GENEVA_INDEXER,
        DeviceKind::RotationDrive => ROTATION_DRIVE,
    }
}

/// The key of `kind` called `name`.
pub(crate) fn device_key(kind: DeviceKind, name: &str) -> Option<&'static DeviceKey> {
    device_keys(kind).iter().find(|k| k.name == name)
}

/// One end of the values a device takes at a [`ValuePlace`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeEnd {
    Zero,
    /// All of a capacitor's travel, 100 %.
    FullTravel,
    /// The coldest temperature the device can read: its curve's, or
    /// [`MIN_KELVIN`](crate::MIN_KELVIN).
    Coldest,
    /// The warmest: its curve's, or [`MAX_KELVIN`](crate::MAX_KELVIN).
    Warmest,
    /// The first of what is counted.
    One,
    /// How many entries this key's list has.
    Count(&'static str),
    /// The top of what the signal of this key is scaled to.
    Top(&'static str),
    /// What this key of the device says.
    Key(&'static str),
}

/// Where [`ResolvedDevice::value_range`] gets its two ends for a device of
/// `kind`. `None` for a place the kind does not have.
///
/// [`ResolvedDevice::value_range`]: crate::ResolvedDevice::value_range
pub fn value_range_keys(kind: DeviceKind, place: ValuePlace) -> Option<(RangeEnd, RangeEnd)> {
    use DeviceCommand as C;
    use RangeEnd::{Coldest, Count, FullTravel, Key, One, Top, Warmest, Zero};
    match (kind, place) {
        (DeviceKind::Mfc, ValuePlace::Command(C::SetFlow(_))) => Some((Zero, Key("full_scale"))),
        (DeviceKind::RfGenerator, ValuePlace::Command(C::SetPower(_))) => {
            Some((Zero, Key("max_power")))
        }
        (DeviceKind::Gauge | DeviceKind::TemperatureController, ValuePlace::Threshold) => {
            Some((Key("min"), Key("max")))
        }
        (DeviceKind::ThrottleValve, ValuePlace::Command(C::SetPressure(_))) => {
            Some((Zero, Key("full_scale")))
        }
        (DeviceKind::TemperatureController, ValuePlace::Command(C::SetTemperature(_))) => {
            Some((Key("min"), Key("max")))
        }
        (DeviceKind::CryoPump, ValuePlace::Threshold) => Some((Coldest, Warmest)),
        (DeviceKind::GenevaIndexer, ValuePlace::Command(C::GoTo(_))) => Some((One, Count("codes"))),
        (DeviceKind::RotationDrive, ValuePlace::Command(C::StartAt(_))) => {
            Some((Key("min_speed"), Top("speed")))
        }
        // On a match with the two set positions.
        (DeviceKind::RfMatch, ValuePlace::Command(C::SetLoad(_) | C::SetTune(_))) => {
            Some((Zero, FullTravel))
        }
        _ => None,
    }
}
