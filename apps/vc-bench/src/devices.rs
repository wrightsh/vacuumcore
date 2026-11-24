//! How a device's status reads in the "Devices" section.

use vc_api::{DeviceCommand, DeviceStatus};
use vc_device::BusDuration;

/// The text for one device row, from its status.
#[derive(Debug, PartialEq, Eq)]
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
    };
    let timing = match (elapsed, timeout, faulted) {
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

/// `Reset` is for a faulted device; every other command is not.
pub fn command_enabled(command: DeviceCommand, faulted: bool) -> bool {
    (command == DeviceCommand::Reset) == faulted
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

    #[test]
    fn only_reset_works_in_fault() {
        for c in [
            DeviceCommand::Open,
            DeviceCommand::Close,
            DeviceCommand::Actuate,
        ] {
            assert!(command_enabled(c, false) && !command_enabled(c, true));
        }
        assert!(!command_enabled(DeviceCommand::Reset, false));
        assert!(command_enabled(DeviceCommand::Reset, true));
    }
}
