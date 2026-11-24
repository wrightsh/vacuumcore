//! How a device's status reads in the "Devices" section.

use vc_api::{DeviceCommand, DeviceStatus};
use vc_device::{BusDuration, GaugeState};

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
    /// Share of the timeout used, 0 to 1, while a timed state is running.
    pub progress: Option<f32>,
}

fn secs(d: BusDuration) -> String {
    format!("{:.2}", d.as_secs_f32())
}

fn last(a: (&str, Option<BusDuration>), b: (&str, Option<BusDuration>)) -> String {
    let one = |(name, d): (&str, Option<BusDuration>)| match d {
        Some(d) => format!("{name} {} s", secs(d)),
        None => format!("{name} —"),
    };
    format!("{} · {}", one(a), one(b))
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
    };
    let timing = match (elapsed, timeout, faulted) {
        (Some(e), _, true) => format!("timed out after {} s", secs(e)),
        (Some(e), Some(t), false) => format!("{} / {} s", secs(e), secs(t)),
        (Some(e), None, false) => format!("{} s", secs(e)),
        (None, ..) => String::new(),
    };
    let progress = match (elapsed, timeout, faulted) {
        (Some(e), Some(t), false) if t.as_nanos() > 0 => {
            Some((e.as_nanos() as f32 / t.as_nanos() as f32).clamp(0.0, 1.0))
        }
        _ => None,
    };
    DeviceText {
        progress,
        state,
        fault,
        timing,
        last,
        faulted,
        output,
    }
}

/// A device's main value with its unit, for a device that has one:
/// `1.00e-3 mbar`, `< 1.00e-4 mbar` under range, `—` when invalid.
pub fn value_text(status: &DeviceStatus, unit: &str) -> Option<String> {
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
    Some(
        format!("{prefix}{pressure:.2e} {unit}")
            .trim_end()
            .to_owned(),
    )
}

/// The button text for a command.
pub fn command_label(command: DeviceCommand) -> &'static str {
    match command {
        DeviceCommand::Actuate => "Actuate",
        DeviceCommand::Return => "Return",
        DeviceCommand::Open => "Open",
        DeviceCommand::Close => "Close",
        DeviceCommand::Reset => "Reset",
    }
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

    #[test]
    fn a_gauge_reads_in_scientific_notation_with_its_range() {
        use vc_device::GaugeStatus;
        let show = |state, pressure| {
            value_text(
                &DeviceStatus::Gauge(GaugeStatus { state, pressure }),
                "mbar",
            )
            .unwrap()
        };
        assert_eq!(show(GaugeState::Ok, Some(1e-3)), "1.00e-3 mbar");
        assert_eq!(show(GaugeState::Ok, Some(250.0)), "2.50e2 mbar");
        assert_eq!(show(GaugeState::UnderRange, Some(1e-4)), "< 1.00e-4 mbar");
        assert_eq!(show(GaugeState::OverRange, Some(100.0)), "> 1.00e2 mbar");
        assert_eq!(show(GaugeState::Invalid, None), "—");
        assert_eq!(value_text(&valve(ValveState::Open, None), "x"), None);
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
        assert!((t.progress.unwrap() - 0.21).abs() < 0.001);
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
        assert_eq!(t.progress, None);
        assert!(t.faulted);

        let t = text(&valve(ValveState::Closed, None));
        assert_eq!(
            (t.timing.as_str(), t.last.as_str()),
            ("", "open — · close —")
        );
    }
}
