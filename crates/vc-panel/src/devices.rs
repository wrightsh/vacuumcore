//! How a device's status reads in the "Devices" section.

use vc_api::{DeviceKind, DeviceStatus, IoDescription, SignalKind, Snapshot};
use vc_device::{
    BusDuration, ContactorFault, ContactorState, CryoFault, DriveFault, GaugeState, GenevaFault,
    GenevaState, PressureUnit, RfMatchFault, TemperatureFault,
};

/// The text for one device row, from its status.
#[derive(Debug, PartialEq)]
pub struct DeviceText {
    /// `Opening`, `Rest`, `Fault`, …
    pub state: String,
    /// The fault cause, when faulted.
    pub fault: Option<String>,
    /// `0.42 / 2.00 s` while moving; `timed out after 2.00 s` after a
    /// timeout; empty otherwise.
    pub timing: String,
    /// `open 0.31 s · close 0.29 s`.
    pub last: String,
    pub faulted: bool,
    pub output: bool,
}

fn secs(d: BusDuration) -> String {
    format!("{:.2}", d.as_secs_f32())
}

/// A time that may be hours, with its unit: `42.50 s`, `12 min 05 s`,
/// `2 h 08 min`.
fn long_time(d: BusDuration) -> String {
    let whole = d.as_nanos() / 1_000_000_000;
    match whole {
        0..60 => format!("{} s", secs(d)),
        60..3600 => format!("{} min {:02} s", whole / 60, whole % 60),
        _ => format!("{} h {:02} min", whole / 3600, whole / 60 % 60),
    }
}

fn last(a: (&str, Option<BusDuration>), b: (&str, Option<BusDuration>)) -> String {
    let one = |(name, d): (&str, Option<BusDuration>)| match d {
        Some(d) => format!("{name} {} s", secs(d)),
        None => format!("{name} —"),
    };
    format!("{} · {}", one(a), one(b))
}

/// A temperature controller's fault in words (Goal 17): what was seen,
/// since "I/O invalid" does not say that it is the temperature.
fn temperature_fault(fault: TemperatureFault) -> &'static str {
    match fault {
        TemperatureFault::SettleTimeout => "did not reach its setpoint",
        TemperatureFault::Deviation => "off its setpoint",
        TemperatureFault::Alarm => "alarm on",
        TemperatureFault::IoInvalid => "no valid temperature",
    }
}

fn contactor_state(state: ContactorState) -> &'static str {
    match state {
        ContactorState::Off => "Off",
        ContactorState::SwitchingOn => "Switching on",
        ContactorState::On => "On",
        ContactorState::SwitchingOff => "Switching off",
        ContactorState::Fault => "Fault",
    }
}

fn contactor_fault(fault: ContactorFault) -> &'static str {
    match fault {
        ContactorFault::OnTimeout => "did not close",
        ContactorFault::OffTimeout => "did not open, may be welded",
        ContactorFault::ContactLost => "contact changed by itself",
        ContactorFault::IoInvalid => "input not valid",
    }
}

fn match_fault(fault: RfMatchFault) -> &'static str {
    match fault {
        RfMatchFault::MoveTimeout => "did not reach its set position",
        RfMatchFault::PositionLost => "off its set position",
        RfMatchFault::MatchFailed => "the match reports a failure",
        RfMatchFault::IoInvalid => "input not valid",
    }
}

/// A rotation drive's fault in words (Goal 21).
fn drive_fault(fault: DriveFault) -> &'static str {
    match fault {
        DriveFault::StartTimeout => "did not start turning",
        DriveFault::Stalled => "stopped turning",
        DriveFault::TurnsWhenStopped => "turns with its speed at zero",
        DriveFault::IoInvalid => "its input is not valid",
    }
}

/// An indexer's fault in words (Goal 21).
fn geneva_fault(fault: GenevaFault) -> &'static str {
    match fault {
        GenevaFault::MoveTimeout => "the next pocket did not come in time",
        GenevaFault::WrongPosition => "came to another pocket than counted",
        GenevaFault::NoPosition => "the pocket sensors show no pocket",
        GenevaFault::Overran => "the motor did not stop at the pocket",
        GenevaFault::PositionLost => "moved out of its pocket at rest",
        GenevaFault::IoInvalid => "an input is not valid",
    }
}

fn cryo_fault(fault: CryoFault) -> &'static str {
    match fault {
        CryoFault::CooldownTimeout => "did not get cold in time",
        CryoFault::Warm => "too warm",
        CryoFault::CompressorLost => "the compressor does not run",
        CryoFault::IoInvalid => "no valid temperature",
    }
}

pub fn text(status: &DeviceStatus) -> DeviceText {
    let (state, fault, elapsed, timeout, faulted, output, last) = match status {
        DeviceStatus::TwoPosition(s) => (
            format!("{:?}", s.state),
            s.fault.map(|f| format!("{f:?}")),
            s.elapsed,
            s.timeout,
            s.fault.is_some(),
            s.output,
            last(("actuate", s.last_actuate), ("return", s.last_return)),
        ),
        DeviceStatus::Valve(s) => (
            format!("{:?}", s.state),
            s.fault.map(|f| format!("{f:?}")),
            s.elapsed,
            s.timeout,
            s.fault.is_some(),
            s.output,
            last(("open", s.last_open), ("close", s.last_close)),
        ),
        DeviceStatus::Gauge(s) => (
            format!("{:?}", s.state),
            None,
            None,
            None,
            false,
            false,
            String::new(),
        ),
        DeviceStatus::TurboPump(s) => (
            format!("{:?}", s.state),
            s.fault.map(|f| format!("{f:?}")),
            s.elapsed,
            s.timeout,
            s.fault.is_some(),
            s.output,
            match s.last_accel {
                Some(d) => format!("reached speed in {} s", secs(d)),
                None => "reached speed in —".to_owned(),
            },
        ),
        DeviceStatus::RfGenerator(s) => (
            format!("{:?}", s.state),
            s.fault.map(|f| format!("{f:?}")),
            s.elapsed,
            s.timeout,
            s.fault.is_some(),
            s.rf_on,
            match s.last_ramp {
                Some(d) => format!("ramped in {} s", secs(d)),
                None => "ramped in —".to_owned(),
            },
        ),
        DeviceStatus::Mfc(s) => (
            format!("{:?}", s.state),
            s.fault.map(|f| format!("{f:?}")),
            s.elapsed,
            s.timeout,
            s.fault.is_some(),
            s.output != 0.0,
            match s.last_settle {
                Some(d) => format!("settled in {} s", secs(d)),
                None => "settled in —".to_owned(),
            },
        ),
        DeviceStatus::ThrottleValve(s) => (
            format!("{:?}", s.state),
            s.fault.map(|f| format!("{f:?}")),
            s.elapsed,
            s.timeout,
            s.fault.is_some(),
            s.open_output || s.close_output || s.output != 0.0,
            last(("travel", s.last_travel), ("settle", s.last_settle)),
        ),
        DeviceStatus::Contactor(s) => (
            contactor_state(s.state).to_owned(),
            s.fault.map(|f| contactor_fault(f).to_owned()),
            s.elapsed,
            s.timeout,
            s.fault.is_some(),
            s.output,
            last(("on", s.last_on), ("off", s.last_off)),
        ),
        DeviceStatus::TemperatureController(s) => (
            format!("{:?}", s.state),
            s.fault.map(|f| temperature_fault(f).to_owned()),
            s.elapsed,
            s.timeout,
            s.fault.is_some(),
            s.run,
            match s.last_settle {
                Some(d) => format!("settled in {} s", secs(d)),
                None => "settled in —".to_owned(),
            },
        ),
        DeviceStatus::CryoPump(s) => (
            format!("{:?}", s.state),
            s.fault.map(|f| cryo_fault(f).to_owned()),
            s.elapsed,
            s.timeout,
            s.fault.is_some(),
            s.compressor,
            match s.last_cooldown {
                Some(d) => format!("cold in {}", long_time(d)),
                None => "cold in —".to_owned(),
            },
        ),
        DeviceStatus::RotationDrive(s) => (
            format!("{:?}", s.state),
            s.fault.map(|f| drive_fault(f).to_owned()),
            s.elapsed,
            s.timeout,
            s.fault.is_some(),
            s.speed != 0.0,
            String::new(),
        ),
        DeviceStatus::GenevaIndexer(s) => (
            match s.state {
                GenevaState::AtPosition => "At position".to_owned(),
                state => format!("{state:?}"),
            },
            s.fault.map(|f| geneva_fault(f).to_owned()),
            s.elapsed,
            None,
            s.fault.is_some(),
            s.run,
            match s.last_move {
                Some(d) => format!("moved in {} s", secs(d)),
                None => "moved in —".to_owned(),
            },
        ),
        DeviceStatus::RfMatch(s) => (
            format!("{:?}", s.state),
            s.fault.map(|f| match_fault(f).to_owned()),
            s.elapsed,
            s.timeout,
            s.fault.is_some(),
            s.hold,
            match s.last_move {
                Some(d) => format!("moved in {} s", secs(d)),
                // One that holds where it is never moves to a position.
                None if !s.positioned => String::new(),
                None => "moved in —".to_owned(),
            },
        ),
    };
    let timing = match (elapsed, timeout, faulted) {
        // Hours, for a cryo pump.
        (Some(e), t, _) if matches!(status, DeviceStatus::CryoPump(_)) => match t {
            _ if faulted => format!("timed out after {}", long_time(e)),
            Some(t) => format!("{} / {}", long_time(e), long_time(t)),
            None => long_time(e),
        },
        (Some(e), _, true) => format!("timed out after {} s", secs(e)),
        (Some(e), Some(t), false) => format!("{} / {} s", secs(e), secs(t)),
        (Some(e), None, false) => format!("{} s", secs(e)),
        (None, ..) => String::new(),
    };
    DeviceText {
        state,
        fault,
        timing,
        last,
        faulted,
        output,
    }
}

/// How pressures are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PressureDisplay {
    /// Three figures in Torr from 1 Torr up, three figures in mTorr from
    /// 1 to 999 mTorr, and scientific notation in Torr below 1 mTorr.
    #[default]
    TorrAndMilliTorr,
    /// Scientific notation in one unit.
    Scientific(PressureUnit),
}

impl PressureDisplay {
    /// Every choice, in the order a menu shows them.
    pub const ALL: [PressureDisplay; 4] = [
        PressureDisplay::TorrAndMilliTorr,
        PressureDisplay::Scientific(PressureUnit::Torr),
        PressureDisplay::Scientific(PressureUnit::Mbar),
        PressureDisplay::Scientific(PressureUnit::Pa),
    ];

    /// The choice as a menu shows it.
    pub fn label(self) -> &'static str {
        match self {
            PressureDisplay::TorrAndMilliTorr => "Torr and mTorr",
            PressureDisplay::Scientific(PressureUnit::Torr) => "Torr, scientific",
            PressureDisplay::Scientific(PressureUnit::MilliTorr) => "mTorr, scientific",
            PressureDisplay::Scientific(PressureUnit::Mbar) => "mbar, scientific",
            PressureDisplay::Scientific(PressureUnit::Pa) => "Pa, scientific",
        }
    }

    /// The choice as a settings file stores it.
    pub fn key(self) -> &'static str {
        match self {
            PressureDisplay::TorrAndMilliTorr => "torr-mtorr",
            PressureDisplay::Scientific(unit) => unit.name(),
        }
    }

    pub fn from_key(key: &str) -> Option<PressureDisplay> {
        if key == "torr-mtorr" {
            return Some(PressureDisplay::TorrAndMilliTorr);
        }
        PressureUnit::parse(key).map(PressureDisplay::Scientific)
    }

    /// `pressure` in `unit`, with its unit, as this choice shows it.
    pub fn format(self, pressure: f32, unit: PressureUnit) -> String {
        match self {
            PressureDisplay::Scientific(to) => {
                format!("{:.2e} {}", unit.convert(pressure, to), to.name())
            }
            PressureDisplay::TorrAndMilliTorr => {
                let torr = unit.convert(pressure, PressureUnit::Torr);
                let millitorr = torr * 1e3;
                // The bounds are where three figures round up to the next
                // range, so 0.9996 Torr reads `1.00 Torr`, not `1000 mTorr`.
                if torr >= 0.9995 {
                    format!("{} Torr", three_figures(torr))
                } else if millitorr >= 0.9995 {
                    format!("{} mTorr", three_figures(millitorr))
                } else {
                    format!("{torr:.2e} Torr")
                }
            }
        }
    }
}

/// At least three significant figures: `760`, `12.5`, `1.23`.
fn three_figures(v: f32) -> String {
    if v >= 99.95 {
        format!("{v:.0}")
    } else if v >= 9.995 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    }
}

/// A device's main value with its unit, for a device that has one. A
/// gauge: `12.5 mTorr`, `< 7.50e-5 Torr` under range, `—` when invalid. An
/// MFC: flow and setpoint, `98.4 / 100.0 sccm`, with `—` for a flow that
/// cannot be read. `unit` is the unit the device reports in.
pub fn value_text(status: &DeviceStatus, unit: &str, display: PressureDisplay) -> Option<String> {
    if let DeviceStatus::RfGenerator(s) = status {
        let power = |p: Option<f32>| p.map_or("—".to_owned(), |p| format!("{p:.0}"));
        let what = match s.mode {
            vc_device::RfMode::Forward => "fwd",
            vc_device::RfMode::Load => "load",
        };
        let text = format!(
            "{what} {} / {:.0} {unit}, refl {} {unit}",
            power(s.forward),
            s.setpoint,
            power(s.reflected)
        );
        return Some(text);
    }
    if let DeviceStatus::ThrottleValve(s) = status {
        let pressure = |p: Option<f32>| match (p, PressureUnit::parse(unit)) {
            (None, _) => "—".to_owned(),
            (Some(p), Some(unit)) => display.format(p, unit),
            (Some(p), None) => format!("{p:.2e} {unit}").trim_end().to_owned(),
        };
        let position = s.position.map_or("—".to_owned(), |p| format!("{p:.0}"));
        return Some(format!(
            "{} / {}, {position} % open",
            pressure(s.pressure),
            pressure(s.setpoint)
        ));
    }
    if let DeviceStatus::TemperatureController(s) = status {
        let number = |v: Option<f32>| v.map_or("—".to_owned(), |v| format!("{v:.1}"));
        return Some(format!(
            "{} / {} {unit}",
            number(s.temperature),
            number(s.setpoint)
        ));
    }
    if let DeviceStatus::RotationDrive(s) = status {
        let measured = s.measured.map_or("—".to_owned(), |v| format!("{v:.1}"));
        return Some(format!("{:.1} {unit}, turning {measured} rpm", s.speed));
    }
    if let DeviceStatus::GenevaIndexer(s) = status {
        let pocket = |p: Option<u8>| p.map_or("—".to_owned(), |p| p.to_string());
        return Some(match s.state {
            GenevaState::Moving => format!("to pocket {}", pocket(s.wanted)),
            _ => format!("pocket {}", pocket(s.pocket)),
        });
    }
    if let DeviceStatus::CryoPump(s) = status {
        let kelvin = s.temperature.map_or("—".to_owned(), |t| format!("{t:.1}"));
        return Some(format!("{kelvin} {unit}"));
    }
    if let DeviceStatus::RfMatch(s) = status {
        let number = |v: Option<f32>| v.map_or("—".to_owned(), |v| format!("{v:.1}"));
        let one = |name: &str, position, setpoint: Option<f32>| match setpoint {
            Some(set) => format!("{name} {} / {set:.1} {unit}", number(position)),
            None => format!("{name} {} {unit}", number(position)),
        };
        return Some(format!(
            "{}, {}",
            one("load", s.load_position, s.load_setpoint),
            one("tune", s.tune_position, s.tune_setpoint)
        ));
    }
    if let DeviceStatus::Mfc(s) = status {
        let text = format!("{} / {:.1} {unit}", flow_number(s.flow), s.setpoint);
        return Some(text.trim_end().to_owned());
    }
    let DeviceStatus::Gauge(s) = status else {
        return None;
    };
    let Some(pressure) = s.pressure else {
        return Some("—".to_owned());
    };
    let prefix = match s.state {
        GaugeState::UnderRange => "< ",
        GaugeState::OverRange => "> ",
        GaugeState::Ok | GaugeState::Invalid => "",
    };
    let text = match PressureUnit::parse(unit) {
        Some(unit) => display.format(pressure, unit),
        None => format!("{pressure:.2e} {unit}").trim_end().to_owned(),
    };
    Some(format!("{prefix}{text}"))
}

/// One reading of a device with its unit (Goal 10, D112), as the run
/// screen's variable table shows it: a gauge's pressure as its value is
/// drawn, any other number in a pressure unit as `display` says, any
/// other number to three figures in its own unit or the device's, and
/// `—` with no value.
pub fn reading_text(
    status: &DeviceStatus,
    reading: vc_api::Reading,
    unit: &str,
    display: PressureDisplay,
) -> String {
    if let DeviceStatus::Gauge(_) = status {
        return value_text(status, unit, display).unwrap_or_else(|| "—".to_owned());
    }
    let unit = reading.unit().unwrap_or(unit);
    match (status.reading(reading), PressureUnit::parse(unit)) {
        (None, _) => "—".to_owned(),
        (Some(v), Some(pressure)) => display.format(v, pressure),
        (Some(v), None) => format!("{} {unit}", three_figures(v)).trim_end().to_owned(),
    }
}

/// What the tool reads from signal `signal` of the bus, in its own words (Goal 22): `on` or
/// `off`; a gauge's pressure and a cryo pump's temperature as their device
/// has it, since the input itself is a voltage; any other number in its
/// input's unit; and `—` for one that is not valid.
pub fn signal_text(
    description: &IoDescription,
    snapshot: &Snapshot,
    signal: usize,
    display: PressureDisplay,
) -> String {
    let info = &description.signals[signal];
    if !snapshot.valid[signal] {
        return "—".to_owned();
    }
    if info.kind == SignalKind::Digital {
        return if snapshot.raw[signal] != 0 {
            "on"
        } else {
            "off"
        }
        .to_owned();
    }
    if let Some(owner) = info.owner {
        let device = &description.devices[owner.index()];
        if matches!(device.kind, DeviceKind::Gauge | DeviceKind::CryoPump) {
            let status = &snapshot.devices[owner.index()];
            return value_text(status, &device.unit, display).unwrap_or_else(|| "—".to_owned());
        }
    }
    let v = snapshot.eng[signal];
    match PressureUnit::parse(&info.unit) {
        Some(unit) => display.format(v, unit),
        None => {
            let sign = if v < 0.0 { "-" } else { "" };
            let text = format!("{sign}{} {}", three_figures(v.abs()), info.unit);
            text.trim_end().to_owned()
        }
    }
}

fn flow_number(flow: Option<f32>) -> String {
    flow.map_or("—".to_owned(), |f| format!("{f:.1}"))
}

/// An MFC's flow alone, `98.4 sccm`; `None` for any other device.
pub fn flow_text(status: &DeviceStatus, unit: &str) -> Option<String> {
    let DeviceStatus::Mfc(s) = status else {
        return None;
    };
    Some(
        format!("{} {unit}", flow_number(s.flow))
            .trim_end()
            .to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use vc_device::{ValveFault, ValveState, ValveStatus};

    use super::*;

    fn ms(n: u64) -> Option<BusDuration> {
        Some(BusDuration::from_millis(n))
    }

    fn valve(state: ValveState, fault: Option<ValveFault>) -> DeviceStatus {
        DeviceStatus::Valve(ValveStatus {
            state,
            fault,
            output: false,
            elapsed: None,
            timeout: None,
            last_open: None,
            last_close: None,
        })
    }

    fn gauge(
        state: GaugeState,
        pressure: Option<f32>,
        unit: &str,
        display: PressureDisplay,
    ) -> String {
        use vc_device::GaugeStatus;
        value_text(
            &DeviceStatus::Gauge(GaugeStatus { state, pressure }),
            unit,
            display,
        )
        .unwrap()
    }

    /// A cool-down takes hours, and is not shown in seconds.
    #[test]
    fn a_cryo_pumps_times_are_in_hours_and_minutes() {
        use vc_device::{CryoState, CryoStatus};
        let show = |state, fault, elapsed: u64| {
            text(&DeviceStatus::CryoPump(CryoStatus {
                state,
                fault,
                compressor: true,
                temperature: Some(100.0),
                running: None,
                elapsed: ms(elapsed),
                timeout: ms(3 * 3_600_000),
                last_cooldown: ms(7_730_000),
            }))
        };
        for (elapsed, want) in [
            (42_500, "42.50 s / 3 h 00 min"),
            (60_000, "1 min 00 s / 3 h 00 min"),
            (3_599_900, "59 min 59 s / 3 h 00 min"),
            (3_600_000, "1 h 00 min / 3 h 00 min"),
        ] {
            assert_eq!(show(CryoState::Cooling, None, elapsed).timing, want);
        }
        let late = CryoFault::CooldownTimeout;
        let fault = show(CryoState::Fault, Some(late), 10_800_000);
        assert_eq!(fault.timing, "timed out after 3 h 00 min");
        assert_eq!(fault.last, "cold in 2 h 08 min");
    }

    #[test]
    fn torr_and_millitorr_by_range_then_scientific() {
        let show = |torr| {
            gauge(
                GaugeState::Ok,
                Some(torr),
                "Torr",
                PressureDisplay::default(),
            )
        };
        assert_eq!(show(760.0), "760 Torr");
        assert_eq!(show(12.5), "12.5 Torr");
        assert_eq!(show(1.0), "1.00 Torr");
        assert_eq!(show(0.9996), "1.00 Torr");
        assert_eq!(show(0.999), "999 mTorr");
        assert_eq!(show(0.0125), "12.5 mTorr");
        assert_eq!(show(0.001), "1.00 mTorr");
        assert_eq!(show(0.000_999_6), "1.00 mTorr");
        assert_eq!(show(0.000_5), "5.00e-4 Torr");
        assert_eq!(show(2e-7), "2.00e-7 Torr");
    }

    #[test]
    fn a_match_shows_its_set_positions_where_it_has_them() {
        let DeviceStatus::RfMatch(s) = DeviceStatus::initial(vc_api::DeviceKind::RfMatch) else {
            unreachable!()
        };
        let show = |s| value_text(&DeviceStatus::RfMatch(s), "%", PressureDisplay::default());
        let there = vc_device::RfMatchStatus {
            load_position: Some(41.96),
            tune_position: Some(60.0),
            ..s
        };
        assert_eq!(show(there).unwrap(), "load 42.0 %, tune 60.0 %");
        assert_eq!(text(&DeviceStatus::RfMatch(there)).last, "");
        let positioned = vc_device::RfMatchStatus {
            positioned: true,
            load_setpoint: Some(40.0),
            tune_setpoint: Some(60.0),
            tune_position: None,
            ..there
        };
        assert_eq!(
            show(positioned).unwrap(),
            "load 42.0 / 40.0 %, tune — / 60.0 %"
        );
        let fault = Some(RfMatchFault::MoveTimeout);
        let faulted = text(&DeviceStatus::RfMatch(vc_device::RfMatchStatus {
            fault,
            ..positioned
        }));
        assert_eq!(
            faulted.fault.as_deref(),
            Some("did not reach its set position")
        );
    }

    #[test]
    fn a_gauge_in_another_unit_is_converted() {
        let auto = PressureDisplay::default();
        assert_eq!(
            gauge(GaugeState::Ok, Some(1013.25), "mbar", auto),
            "760 Torr"
        );
        assert_eq!(
            gauge(GaugeState::Ok, Some(1e-3), "mbar", auto),
            "7.50e-4 Torr"
        );
        let mbar = PressureDisplay::Scientific(PressureUnit::Mbar);
        assert_eq!(
            gauge(GaugeState::Ok, Some(1e-3), "mbar", mbar),
            "1.00e-3 mbar"
        );
        let pa = PressureDisplay::Scientific(PressureUnit::Pa);
        assert_eq!(gauge(GaugeState::Ok, Some(760.0), "Torr", pa), "1.01e5 Pa");
    }

    #[test]
    fn range_and_invalid_and_other_devices() {
        let auto = PressureDisplay::default();
        assert_eq!(
            gauge(GaugeState::UnderRange, Some(1e-4), "Torr", auto),
            "< 1.00e-4 Torr"
        );
        assert_eq!(
            gauge(GaugeState::OverRange, Some(100.0), "Torr", auto),
            "> 100 Torr"
        );
        assert_eq!(gauge(GaugeState::Invalid, None, "Torr", auto), "—");
        assert_eq!(gauge(GaugeState::Ok, Some(2.0), "psi", auto), "2.00e0 psi");
        assert_eq!(value_text(&valve(ValveState::Open, None), "x", auto), None);
    }

    #[test]
    fn an_mfc_reads_flow_over_setpoint_or_flow_alone() {
        let DeviceStatus::Mfc(idle) = DeviceStatus::initial(vc_api::DeviceKind::Mfc) else {
            unreachable!()
        };
        let mfc = DeviceStatus::Mfc(vc_device::MfcStatus {
            setpoint: 100.0,
            flow: Some(98.42),
            ..idle
        });
        let auto = PressureDisplay::default();
        assert_eq!(value_text(&mfc, "sccm", auto).unwrap(), "98.4 / 100.0 sccm");
        assert_eq!(flow_text(&mfc, "sccm").unwrap(), "98.4 sccm");
        let blind = DeviceStatus::Mfc(vc_device::MfcStatus { flow: None, ..idle });
        assert_eq!(flow_text(&blind, "sccm").unwrap(), "— sccm");
        assert_eq!(flow_text(&valve(ValveState::Open, None), "sccm"), None);
    }

    #[test]
    fn display_choices_round_trip_through_their_keys() {
        for d in PressureDisplay::ALL {
            assert_eq!(PressureDisplay::from_key(d.key()), Some(d));
        }
        assert_eq!(PressureDisplay::from_key("nonsense"), None);
    }

    #[test]
    fn moving_and_settled_and_faulted() {
        let DeviceStatus::Valve(base) = valve(ValveState::Opening, None) else {
            unreachable!()
        };
        let moving = DeviceStatus::Valve(ValveStatus {
            elapsed: ms(420),
            timeout: ms(2000),
            last_open: ms(310),
            last_close: ms(290),
            ..base
        });
        let t = text(&moving);
        assert_eq!(t.state, "Opening");
        assert_eq!(t.timing, "0.42 / 2.00 s");
        assert_eq!(t.last, "open 0.31 s · close 0.29 s");
        assert!(!t.faulted);

        let faulted = DeviceStatus::Valve(ValveStatus {
            state: ValveState::Fault,
            fault: Some(ValveFault::OpenTimeout),
            elapsed: ms(2000),
            timeout: ms(2000),
            ..base
        });
        let t = text(&faulted);
        assert_eq!(t.fault.as_deref(), Some("OpenTimeout"));
        assert_eq!(t.timing, "timed out after 2.00 s");
        assert!(t.faulted);

        let t = text(&valve(ValveState::Closed, None));
        assert_eq!(
            (t.timing.as_str(), t.last.as_str()),
            ("", "open — · close —")
        );
    }
}
