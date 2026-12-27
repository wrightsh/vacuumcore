//! The simulator's faults as data (Goal 18, D188): one table that everything
//! which names a fault reads.

use thiserror::Error;

/// Where in a cycle a fault acts (D187).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// What an output drives does not do what it is told.
    Actuation,
    /// The gas or the power is not what it should be.
    Physics,
    /// An input does not read what is there.
    Sensing,
}

/// A part of the plant that takes faults, and how it is named: by a signal,
/// or an instrument by its place in [`vc_config::ResolvedBus::instruments`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// Anything an output moves between two ends, by its output: an entry of
    /// `[[sim.actuator]]`, a valve a chamber names, a heater's contactor.
    Actuator,
    /// An actuator with a travel time, by its output.
    TimedActuator,
    /// A valve a chamber names, by its output.
    Valve,
    /// A turbo pump, by its start output.
    Pump,
    /// A cryo pump, by its compressor's output.
    Cryo,
    /// Its temperature sensor, by that input.
    CryoSensor,
    /// The room inside it, by that one's gauge.
    CryoInside,
    /// A Geneva indexer, by its motor's output.
    Geneva,
    /// Its index or one of its pocket sensors, by that input.
    GenevaSensor,
    /// A rotation drive, by its speed output.
    Drive,
    /// Its once-a-turn sensor, by that input.
    DriveSensor,
    /// A throttle valve, by its position input.
    Throttle,
    /// The link that drives a gas line's flow, by that input.
    Mfc,
    /// A gas line, by its flow input.
    GasLine,
    /// An RF generator, by its forward power input.
    Rf,
    /// An RF generator's reflected power, by that input.
    RfReflected,
    /// An RF match, by its hold output.
    Match,
    /// One of its two capacitors, by that one's position input.
    MatchCapacitor,
    /// A plasma, by the RF output of its generator.
    Plasma,
    /// A chamber with its foreline, by its log gauge's input.
    Chamber,
    /// A chamber's or a foreline's gauge, by its input.
    Gauge,
    /// A link that is not an MFC, by its input.
    Link,
    /// A serial instrument.
    Instrument,
    /// Any input that does not come from a serial port.
    Input,
    /// The bus itself.
    Bus,
    /// Everything that is moved by air: the valves and every
    /// `[[sim.actuator]]`, but no contactor, pump, or throttle valve.
    Plant,
}

/// What goes wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultKind {
    Stuck,
    Slow,
    LeaksBy,
    Stalled,
    CompressorOff,
    Saturated,
    HeatLoad,
    MotorDead,
    RunsOn,
    NoReverse,
    WideOpen,
    NoForward,
    Leak,
    PumpOff,
    MaxSccm,
    LeaksSccm,
    DeliversPct,
    PassingSccm,
    ReflectedPct,
    NoAuto,
    MatchedPct,
    Dark,
    StrikesAt,
    Dead,
    Frozen,
    OffsetV,
    Silent,
    BadCrc,
    InputError,
    Exception,
    LateMs,
    Force,
    Lost,
    AirLost,
}

impl FaultKind {
    /// Its name in a bus file and on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Self::Stuck => "stuck",
            Self::Slow => "slow",
            Self::LeaksBy => "leaks_by",
            Self::Stalled => "stalled",
            Self::CompressorOff => "compressor_off",
            Self::Saturated => "saturated",
            Self::HeatLoad => "heat_load",
            Self::MotorDead => "motor_dead",
            Self::RunsOn => "runs_on",
            Self::NoReverse => "no_reverse",
            Self::WideOpen => "wide_open",
            Self::NoForward => "no_forward",
            Self::Leak => "leak",
            Self::PumpOff => "pump_off",
            Self::MaxSccm => "max_sccm",
            Self::LeaksSccm => "leaks_sccm",
            Self::DeliversPct => "delivers_pct",
            Self::PassingSccm => "passing_sccm",
            Self::ReflectedPct => "reflected_pct",
            Self::NoAuto => "no_auto",
            Self::MatchedPct => "matched_pct",
            Self::Dark => "dark",
            Self::StrikesAt => "strikes_at",
            Self::Dead => "dead",
            Self::Frozen => "frozen",
            Self::OffsetV => "offset_v",
            Self::Silent => "silent",
            Self::BadCrc => "bad_crc",
            Self::InputError => "input_error",
            Self::Exception => "exception",
            Self::LateMs => "late_ms",
            Self::Force => "force",
            Self::Lost => "lost",
            Self::AirLost => "air_lost",
        }
    }

    /// The fault of that name.
    pub fn named(name: &str) -> Option<Self> {
        let mut kinds = FAULTS.iter().map(|row| row.kind);
        kinds.find(|kind| kind.name() == name)
    }
}

/// The value a fault takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FaultValue {
    None,
    Number {
        unit: &'static str,
        min: f64,
        max: f64,
        whole: bool,
    },
    /// A raw value that the input's type can carry.
    Raw,
}

/// One row of the table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaultRow {
    pub model: Model,
    pub kind: FaultKind,
    pub title: &'static str,
    pub layer: Layer,
    pub value: FaultValue,
    /// What it does, in one line.
    pub what: &'static str,
}

const fn row(
    model: Model,
    kind: FaultKind,
    title: &'static str,
    layer: Layer,
    value: FaultValue,
    what: &'static str,
) -> FaultRow {
    FaultRow {
        model,
        kind,
        title,
        layer,
        value,
        what,
    }
}

const fn number(unit: &'static str, min: f64, max: f64) -> FaultValue {
    FaultValue::Number {
        unit,
        min,
        max,
        whole: false,
    }
}

const fn whole(unit: &'static str, min: f64, max: f64) -> FaultValue {
    FaultValue::Number {
        unit,
        min,
        max,
        whole: true,
    }
}

const SCCM: FaultValue = number("sccm", 0.0, 100_000.0);
const VOLTS: FaultValue = number("V", -10.0, 10.0);
const NONE: FaultValue = FaultValue::None;

/// Every fault of every model, as accepted by the user (step 18.4, 19.2 for
/// a match, 20.1 for a plasma, 21.3 for a cryo pump, 21.5 for
/// an indexer, and 21.7 for a drive). A model has a fault once.
#[rustfmt::skip]
pub const FAULTS: &[FaultRow] = {
    use FaultKind::*;
    use Layer::*;
    use Model::*;
    &[
        row(Actuator, Stuck, "Stuck", Actuation, NONE,
            "stays where it is, whatever its output"),
        row(TimedActuator, Slow, "Slow", Actuation, number("times", 1.0, 100.0),
            "its travel takes that many times as long"),
        row(Valve, LeaksBy, "Leaks by", Physics, number("%", 0.0, 100.0),
            "shut, it still passes that share of its flow"),
        row(Pump, Stalled, "Stalled", Actuation, NONE,
            "does not spin up, and runs down if it was turning"),
        row(Cryo, CompressorOff, "Compressor off", Actuation, NONE,
            "its compressor does not run, whatever its output"),
        row(Cryo, Saturated, "Saturated", Physics, number("", 0.0, 1.0),
            "the share of its speed it pumps at; it is as cold as ever"),
        row(Cryo, HeatLoad, "Heat load", Physics, number("K", 0.0, 400.0),
            "it settles that much warmer, but no warmer than with its compressor off"),
        row(CryoSensor, Dead, "Reading dead", Sensing, NONE,
            "its temperature reads 0 V; the pump is right"),
        row(CryoSensor, Frozen, "Reading frozen", Sensing, NONE,
            "its temperature reads what it did; the pump is right"),
        row(CryoInside, Leak, "Leak inside", Physics, number("Torr·l/s", 0.0, 1000.0),
            "air that leaks into it, in place of the bus file's"),
        row(Geneva, MotorDead, "Motor dead", Actuation, NONE,
            "its motor does not turn, whatever its output"),
        row(Geneva, RunsOn, "Runs on", Actuation, NONE,
            "its motor, once it turns, does not stop when its output goes off"),
        row(Geneva, NoReverse, "No reverse", Actuation, NONE,
            "it turns forward, whatever the direction's output says"),
        row(Drive, Stalled, "Stalled", Actuation, NONE,
            "does not turn, whatever its speed"),
        row(Drive, RunsOn, "Runs on", Actuation, NONE,
            "keeps the speed it had when its output goes to zero"),
        row(DriveSensor, Dead, "Sensor dead", Sensing, NONE,
            "its sensor never comes on"),
        row(DriveSensor, Frozen, "Sensor frozen", Sensing, NONE,
            "its sensor keeps what it reads"),
        row(GenevaSensor, Dead, "Sensor dead", Sensing, NONE,
            "that sensor never comes on"),
        row(GenevaSensor, Frozen, "Sensor frozen", Sensing, NONE,
            "that sensor keeps what it reads"),
        row(Throttle, Stuck, "Stuck", Actuation, NONE,
            "stays where it is, whatever it is told"),
        row(Mfc, Stuck, "Stuck", Actuation, NONE,
            "its flow stays as it is, whatever the setpoint"),
        row(Mfc, WideOpen, "Wide open", Actuation, NONE,
            "gives its full flow, the top of its reading, whatever the setpoint"),
        row(Mfc, MaxSccm, "Flow limited", Physics, SCCM,
            "its flow gets no higher: a weak supply, or with 0 no gas"),
        row(Mfc, LeaksSccm, "Leaks through", Physics, SCCM,
            "its flow gets no lower, also at a setpoint of 0"),
        row(Mfc, Dead, "Reading dead", Sensing, NONE,
            "its flow reads 0 V; the flow is right"),
        row(Mfc, Frozen, "Reading frozen", Sensing, NONE,
            "its flow reads what it did; the flow is right"),
        row(Mfc, OffsetV, "Reading off", Sensing, VOLTS,
            "its flow reads that much off; the flow is right"),
        row(GasLine, DeliversPct, "Delivers", Physics, number("%", 0.0, 1000.0),
            "the share of the flow it measures that enters"),
        row(GasLine, PassingSccm, "Passes gas", Physics, SCCM,
            "gas that enters whatever the MFC and the valve do"),
        row(Rf, NoForward, "No forward power", Actuation, NONE,
            "gives no power with RF on"),
        row(RfReflected, ReflectedPct, "Reflects", Physics, number("%", 0.0, 100.0),
            "the share of forward power that is reflected, in place of the bus file's"),
        row(Match, NoAuto, "Does not tune", Actuation, NONE,
            "left to tune by itself it does not move, and held it does"),
        row(MatchCapacitor, Stuck, "Stuck", Actuation, NONE,
            "stays where it is, whatever it is told"),
        row(MatchCapacitor, MatchedPct, "Matched at", Physics, number("%", 0.0, 100.0),
            "where it has to be for the least reflected power, as with another plasma"),
        row(MatchCapacitor, Dead, "Reading dead", Sensing, NONE,
            "its position reads 0 V; the capacitor is right"),
        row(MatchCapacitor, Frozen, "Reading frozen", Sensing, NONE,
            "its position reads what it did; the capacitor is right"),
        row(MatchCapacitor, OffsetV, "Reading off", Sensing, VOLTS,
            "its position reads that much off; the capacitor is right"),
        row(Plasma, Dark, "Dark", Physics, NONE,
            "goes out, and does not light"),
        row(Plasma, StrikesAt, "Strikes at", Physics, number("Torr", 0.0, 10.0),
            "the pressure it lights at, in place of the bus file's"),
        row(Chamber, Leak, "Leak", Physics, number("Torr·l/s", 0.0, 1000.0),
            "air that leaks in, in place of the bus file's"),
        row(Chamber, PumpOff, "Roughing pump off", Actuation, NONE,
            "the pump behind its foreline stops pumping"),
        row(Gauge, Dead, "Dead", Sensing, NONE,
            "reads 0 V"),
        row(Gauge, Frozen, "Frozen", Sensing, NONE,
            "keeps the reading it has"),
        row(Gauge, OffsetV, "Offset", Sensing, VOLTS,
            "reads that much off"),
        row(Link, Frozen, "Frozen", Sensing, NONE,
            "keeps the reading it has"),
        row(Instrument, Silent, "Silent", Sensing, NONE,
            "does not answer: unplugged, or without power"),
        row(Instrument, BadCrc, "Bad check", Sensing, NONE,
            "its answers have a wrong check"),
        row(Instrument, InputError, "Sensor open", Sensing, NONE,
            "a temperature controller's sensor is open"),
        row(Instrument, Exception, "Refuses", Sensing, whole("", 1.0, 255.0),
            "refuses every request with this code"),
        row(Instrument, LateMs, "Late", Sensing, whole("ms", 0.0, 60_000.0),
            "answers this much later than it should"),
        row(Input, Force, "Forced", Sensing, FaultValue::Raw,
            "reads this raw value, whatever is there"),
        row(Bus, Lost, "Lost", Sensing, NONE,
            "as with the cable pulled: nothing arrives, and outputs are off after 100 ms"),
        row(Plant, AirLost, "Air lost", Actuation, NONE,
            "every valve goes to rest, whatever its output"),
    ]
};

/// What a fault is set on. With the fault's kind it names one model: the
/// demo's `ai.ch1.value` is a chamber to `leak` and a gauge to `dead`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Index into [`vc_config::ResolvedBus::signals`].
    Signal(usize),
    /// Place in [`vc_config::ResolvedBus::instruments`].
    Instrument(usize),
    Bus,
    Plant,
}

/// A fault to set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fault {
    pub target: Target,
    pub kind: FaultKind,
    pub value: Option<f64>,
}

impl Fault {
    /// On the model that `signal` names.
    pub const fn on(signal: usize, kind: FaultKind, value: Option<f64>) -> Self {
        Self {
            target: Target::Signal(signal),
            kind,
            value,
        }
    }

    /// On a serial instrument.
    pub const fn on_instrument(instrument: usize, kind: FaultKind, value: Option<f64>) -> Self {
        Self {
            target: Target::Instrument(instrument),
            kind,
            value,
        }
    }
}

/// Why a fault is refused. Nothing is clamped (D188).
#[derive(Clone, Copy, Debug, PartialEq, Error)]
pub enum FaultError {
    #[error("there is no `{}` fault here", .0.name())]
    NotHere(FaultKind),
    #[error("`{}` needs a value", .0.name())]
    NeedsValue(FaultKind),
    #[error("`{}` takes no value", .0.name())]
    TakesNoValue(FaultKind),
    #[error("{} faults are in force already", crate::MAX_FAULTS)]
    TooMany,
    #[error("`{}` must be a whole number", .0.name())]
    NotWhole(FaultKind),
    #[error("`{}` must be {min} to {max}{}{unit}", .kind.name(), if .unit.is_empty() { "" } else { " " })]
    OutOfRange {
        kind: FaultKind,
        min: f64,
        max: f64,
        unit: &'static str,
    },
}

impl FaultRow {
    /// Check `value` against the row; `raw` is what the target can carry.
    pub(crate) fn check(&self, value: Option<f64>, raw: (i32, i32)) -> Result<(), FaultError> {
        let kind = self.kind;
        let (unit, min, max, whole) = match self.value {
            FaultValue::None if value.is_some() => return Err(FaultError::TakesNoValue(kind)),
            FaultValue::None => return Ok(()),
            FaultValue::Number {
                unit,
                min,
                max,
                whole,
            } => (unit, min, max, whole),
            FaultValue::Raw => ("", f64::from(raw.0), f64::from(raw.1), true),
        };
        let value = value.ok_or(FaultError::NeedsValue(kind))?;
        if !(min..=max).contains(&value) {
            return Err(FaultError::OutOfRange {
                kind,
                min,
                max,
                unit,
            });
        }
        if whole && value.fract() != 0.0 {
            return Err(FaultError::NotWhole(kind));
        }
        Ok(())
    }
}
