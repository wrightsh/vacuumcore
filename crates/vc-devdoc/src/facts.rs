//! What the code says about a kind, as one value.

use vc_api::{
    CommandSpec, DeviceCommand, DeviceKind, DeviceStatus, InterlockDescription, Reading,
    ValuePlace, registry,
};
use vc_config::{DeviceKey, RangeEnd, device_keys, value_range_keys};

#[derive(Clone, Debug, PartialEq)]
pub struct Facts {
    pub kind: DeviceKind,
    /// The state machine's file in the repository.
    pub source: &'static str,
    pub keys: &'static [DeviceKey],
    /// A `[[device]]` of this kind from a tool in the repository, with the
    /// file it is in. `None` when no tool has one.
    pub example: Option<(&'static str, String)>,
    pub states: Vec<StateFacts>,
    pub commands: Vec<CommandFacts>,
    /// One table, or one for each way the device can be set up that
    /// changes what it refuses.
    pub refusals: Vec<RefusalTable>,
    pub faults: &'static [&'static str],
    pub readings: &'static [Reading],
    pub trips: Vec<TripFacts>,
    pub value_places: Vec<ValuePlaceFacts>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateFacts {
    pub name: &'static str,
    /// A condition can require it.
    pub settled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandFacts {
    pub spec: &'static CommandSpec,
    pub interlockable: bool,
    /// An interlock blocks only a value above zero: zero is off.
    pub blocked_above_zero_only: bool,
    /// Why a value that is not a number is refused, in every state that
    /// would take one.
    pub not_a_number: Option<&'static str>,
}

/// Every state against every command: the state's name, and for each
/// command, in the order of [`Facts::commands`], why it is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusalTable {
    /// Which devices it is for, when there is more than one table.
    pub when: Option<&'static str>,
    pub rows: Vec<(&'static str, Vec<Option<&'static str>>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TripFacts {
    /// What the interlock sends, and whether it is a value of zero.
    pub command: &'static str,
    pub at_zero: bool,
    pub undoes: Vec<&'static str>,
    /// The states in which there is nothing to send.
    pub nothing_to_send: Vec<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValuePlaceFacts {
    /// The command's id; `None` for a gauge's threshold.
    pub command: Option<&'static str>,
    pub range: Option<(RangeEnd, RangeEnd)>,
}

impl Facts {
    pub fn of(kind: DeviceKind) -> Self {
        let id = |c: DeviceCommand| registry::device_command_id(kind, c).map(|i| i.as_str());
        let states = kind.states();
        Facts {
            kind,
            source: source(kind),
            keys: device_keys(kind),
            example: example(kind),
            states: states
                .iter()
                .map(|name| StateFacts {
                    name,
                    settled: kind.is_settled(name),
                })
                .collect(),
            commands: kind
                .commands()
                .iter()
                .filter_map(|c| command(kind, *c))
                .collect(),
            refusals: refusals(kind),
            faults: kind.faults(),
            readings: kind.readings(),
            trips: kind
                .trips()
                .iter()
                .filter_map(|t| {
                    Some(TripFacts {
                        command: id(t.command)?,
                        at_zero: t.command.value().is_some(),
                        undoes: t.blocks.iter().filter_map(|b| id(*b)).collect(),
                        nothing_to_send: states
                            .iter()
                            .copied()
                            .filter(|s| DeviceStatus::in_state(kind, s).is_some_and(|s| t.done(&s)))
                            .collect(),
                    })
                })
                .collect(),
            value_places: kind
                .value_places()
                .iter()
                .map(|place| ValuePlaceFacts {
                    command: match place {
                        ValuePlace::Command(c) => id(*c),
                        ValuePlace::Threshold => None,
                    },
                    range: value_range_keys(kind, *place),
                })
                .collect(),
        }
    }
}

fn command(kind: DeviceKind, command: DeviceCommand) -> Option<CommandFacts> {
    let interlockable = kind.interlockable(command);
    let interlock = InterlockDescription {
        commands: vec![command],
        reason: String::new(),
        overridable: false,
        on_lost: None,
        on_lost_delay_ms: 0,
    };
    Some(CommandFacts {
        spec: registry::device_spec(kind, command)?,
        interlockable,
        blocked_above_zero_only: interlockable
            && command.value().is_some()
            && !interlock.blocks(command.with_value(0.0)),
        not_a_number: command
            .value()
            .and_then(|_| DeviceStatus::initial(kind).refusal(command.with_value(f32::NAN))),
    })
}

fn refusals(kind: DeviceKind) -> Vec<RefusalTable> {
    let table = |when, set_up: &dyn Fn(&mut DeviceStatus)| RefusalTable {
        when,
        rows: kind
            .states()
            .iter()
            .filter_map(|name| {
                let mut status = DeviceStatus::in_state(kind, name)?;
                set_up(&mut status);
                let row = kind.commands().iter().map(|c| status.refusal(*c)).collect();
                Some((*name, row))
            })
            .collect(),
    };
    match kind {
        DeviceKind::RfGenerator => {
            let selectable = |to: bool| {
                move |status: &mut DeviceStatus| {
                    if let DeviceStatus::RfGenerator(s) = status {
                        s.selectable = to;
                    }
                }
            };
            vec![
                table(
                    Some("With `regulation` `forward` or `load`"),
                    &selectable(false),
                ),
                table(Some("With `regulation` `selectable`"), &selectable(true)),
            ]
        }
        DeviceKind::RfMatch => {
            let positioned = |to: bool| {
                move |status: &mut DeviceStatus| {
                    if let DeviceStatus::RfMatch(s) = status {
                        s.positioned = to;
                    }
                }
            };
            vec![
                table(Some("With set positions wired"), &positioned(true)),
                table(Some("Without set positions"), &positioned(false)),
            ]
        }
        DeviceKind::Gauge => Vec::new(),
        DeviceKind::TwoPosition
        | DeviceKind::Valve
        | DeviceKind::Mfc
        | DeviceKind::TurboPump
        | DeviceKind::ThrottleValve
        | DeviceKind::TemperatureController
        | DeviceKind::CryoPump
        | DeviceKind::GenevaIndexer
        | DeviceKind::RotationDrive
        | DeviceKind::Contactor => vec![table(None, &|_| {})],
    }
}

fn source(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::TwoPosition => "crates/vc-device/src/two_position.rs",
        DeviceKind::Valve => "crates/vc-device/src/valve.rs",
        DeviceKind::Gauge => "crates/vc-device/src/gauge.rs",
        DeviceKind::Mfc => "crates/vc-device/src/mfc.rs",
        DeviceKind::TurboPump => "crates/vc-device/src/turbo.rs",
        DeviceKind::RfGenerator => "crates/vc-device/src/rf.rs",
        DeviceKind::ThrottleValve => "crates/vc-device/src/throttle_valve.rs",
        DeviceKind::TemperatureController => "crates/vc-device/src/temperature.rs",
        DeviceKind::Contactor => "crates/vc-device/src/contactor.rs",
        DeviceKind::RfMatch => "crates/vc-device/src/rf_match.rs",
        DeviceKind::CryoPump => "crates/vc-device/src/cryo.rs",
        DeviceKind::GenevaIndexer => "crates/vc-device/src/geneva.rs",
        DeviceKind::RotationDrive => "crates/vc-device/src/drive.rs",
    }
}

fn example(kind: DeviceKind) -> Option<(&'static str, String)> {
    let (file, text) = match kind {
        // No tool in the repository has one.
        DeviceKind::TwoPosition => return None,
        DeviceKind::Valve => ("tools/bench/devices.toml", vc_config::BENCH_DEVICES),
        DeviceKind::Gauge => (
            "tools/bench/gauge/devices.toml",
            vc_config::BENCH_GAUGE_DEVICES,
        ),
        DeviceKind::Mfc => ("tools/bench/mfc/devices.toml", vc_config::BENCH_MFC_DEVICES),
        DeviceKind::TurboPump => (
            "tools/bench/turbo/devices.toml",
            vc_config::BENCH_TURBO_DEVICES,
        ),
        DeviceKind::RfGenerator => ("tools/bench/rf/devices.toml", vc_config::BENCH_RF_DEVICES),
        DeviceKind::ThrottleValve => ("tools/bench/apc/devices.toml", vc_config::BENCH_APC_DEVICES),
        DeviceKind::TemperatureController | DeviceKind::Contactor => (
            "tools/bench/heater/devices.toml",
            vc_config::BENCH_HEATER_DEVICES,
        ),
        DeviceKind::CryoPump => (
            "tools/bench/cryo/devices.toml",
            vc_config::BENCH_CRYO_DEVICES,
        ),
        DeviceKind::RotationDrive => (
            "tools/bench/drive/devices.toml",
            vc_config::BENCH_DRIVE_DEVICES,
        ),
        DeviceKind::GenevaIndexer => (
            "tools/bench/geneva/devices.toml",
            vc_config::BENCH_GENEVA_DEVICES,
        ),
        DeviceKind::RfMatch => (
            "tools/bench/match/devices.toml",
            vc_config::BENCH_MATCH_DEVICES,
        ),
    };
    Some((file, device_of(kind, text)?))
}

/// The first `[[device]]` of `kind` in a device file: its keys, without
/// comments or its interlocks.
fn device_of(kind: DeviceKind, text: &str) -> Option<String> {
    let of_kind = format!("type = \"{}\"", kind.word());
    let mut device: Vec<&str> = Vec::new();
    for line in text.lines().chain(["[[end]]"]) {
        if line.trim_start().starts_with('[') && !device.is_empty() {
            if device.contains(&of_kind.as_str()) {
                return Some(device.join("\n") + "\n");
            }
            device.clear();
        }
        let blank = line.trim().is_empty() || line.trim_start().starts_with('#');
        if line == "[[device]]" || (!device.is_empty() && !blank) {
            device.push(line);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn every_kind_has_its_facts() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for kind in DeviceKind::ALL.iter().copied() {
            let f = Facts::of(kind);
            assert!(root.join(f.source).is_file(), "{}", f.source);
            assert_eq!(f.commands.len(), kind.commands().len(), "{kind:?}");
            assert_eq!(f.trips.len(), kind.trips().len(), "{kind:?}");
            for table in &f.refusals {
                assert_eq!(table.rows.len(), kind.states().len());
                assert!(table.rows.iter().all(|(_, r)| r.len() == f.commands.len()));
            }
            for place in &f.value_places {
                assert!(place.range.is_some(), "{kind:?} {place:?}");
            }
            if let Some((file, text)) = &f.example {
                let shipped = std::fs::read_to_string(root.join(file)).unwrap();
                for line in text.lines() {
                    assert!(shipped.lines().any(|l| l == line), "{file}: {line}");
                }
                assert!(text.contains(kind.word()));
            }
        }
    }

    #[test]
    fn a_device_is_cut_out_whole() {
        let text = "[[device]]\nname = \"a\"\ntype = \"valve\"\n\n[[device]]\nname = \"b\"\n\
                    # a note\ntype = \"mfc\"\n\nunit = \"sccm\"\n[[device.interlock]]\nx = 1\n";
        assert_eq!(
            device_of(DeviceKind::Mfc, text).unwrap(),
            "[[device]]\nname = \"b\"\ntype = \"mfc\"\nunit = \"sccm\"\n"
        );
        assert_eq!(device_of(DeviceKind::Gauge, text), None);
    }

    /// What the MFC's document must say, from the code alone.
    #[test]
    fn the_mfcs_facts() {
        let f = Facts::of(DeviceKind::Mfc);
        let set_flow = &f.commands[0];
        assert_eq!(set_flow.spec.id.as_str(), "mfc.set_flow");
        assert!(set_flow.interlockable && set_flow.blocked_above_zero_only);
        assert_eq!(set_flow.not_a_number, Some("not a number"));
        assert!(!f.commands[1].interlockable);
        assert_eq!(
            f.refusals[0].rows[3],
            ("fault", vec![Some("in fault: reset it first"), None])
        );
        assert_eq!(f.trips[0].nothing_to_send, ["idle"]);
        assert!(f.trips[0].at_zero);
        assert_eq!(
            f.value_places[0].range,
            Some((RangeEnd::Zero, RangeEnd::Key("full_scale")))
        );
    }

    /// A pressure set point of zero opens the valve, so it is blocked too.
    #[test]
    fn a_zero_pressure_is_blocked_as_any_other() {
        let f = Facts::of(DeviceKind::ThrottleValve);
        let set = f.commands.iter().find(|c| c.spec.param.is_some()).unwrap();
        assert!(set.interlockable && !set.blocked_above_zero_only);
    }
}
