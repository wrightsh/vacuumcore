use vc_api::{
    DeviceCommand, DeviceDescription, DeviceId, Direction, InstrumentDescription,
    InterlockDescription, IoDescription, PortDescription, SignalDescription, SignalId, SignalKind,
    SlaveDescription, SystemDescription,
};
use vc_config::{DeviceSpec, ResolvedBehaviors, ResolvedBus, ResolvedDevices};

/// What clients are told about a bus. Signal `n` of the description is
/// signal `n` of `bus` and slot `n` of the process image.
pub fn describe(bus: &ResolvedBus) -> IoDescription {
    describe_with_devices(bus, &ResolvedDevices::default())
}

/// [`describe`], with the devices of `devices` and the owner of each
/// signal. Device `n` of the description is device `n` of `devices`.
pub fn describe_with_devices(bus: &ResolvedBus, devices: &ResolvedDevices) -> IoDescription {
    describe_tool(bus, devices, &ResolvedBehaviors::default())
}

/// [`describe_with_devices`], with the owners of `behaviors` and what each
/// can run (Goal 7). Owner `n` of the description is owner `n` of
/// `behaviors`: the tool, then each declared system.
pub fn describe_tool(
    bus: &ResolvedBus,
    devices: &ResolvedDevices,
    behaviors: &ResolvedBehaviors,
) -> IoDescription {
    IoDescription {
        owners: behaviors.describe(),
        systems: devices
            .systems
            .iter()
            .map(|s| SystemDescription {
                name: s.name.clone(),
                title: s.title.clone(),
                devices: s
                    .devices
                    .iter()
                    .filter_map(|d| u16::try_from(*d).ok().map(DeviceId))
                    .collect(),
            })
            .collect(),
        devices: devices
            .devices
            .iter()
            .map(|d| {
                let kind = d.kind();
                let unit = d.unit().unwrap_or_default().to_owned();
                // The range of its value command, as a recipe sees it (D96).
                let range = kind.value_places().iter().find_map(|p| match p {
                    vc_api::ValuePlace::Command(_) => d.value_range(*p),
                    vc_api::ValuePlace::Threshold => None,
                });
                DeviceDescription {
                    name: d.full_name(),
                    kind,
                    unit,
                    range,
                    commands: kind
                        .commands()
                        .iter()
                        .copied()
                        .filter(|c| match c {
                            // Only a selectable regulation offers its modes.
                            DeviceCommand::SetMode(_) => matches!(
                                &d.spec,
                                DeviceSpec::RfGenerator {
                                    mode_output: Some(_),
                                    ..
                                }
                            ),
                            // Only a match with set positions takes one.
                            DeviceCommand::SetLoad(_) | DeviceCommand::SetTune(_) => matches!(
                                &d.spec,
                                DeviceSpec::RfMatch {
                                    setpoints: Some(_),
                                    ..
                                }
                            ),
                            // Only a drive with a park speed parks.
                            DeviceCommand::Park => matches!(
                                &d.spec,
                                DeviceSpec::RotationDrive { config, .. }
                                    if config.park_speed.is_some()
                            ),
                            _ => true,
                        })
                        // The value stands for any, and must be one that the
                        // device would take: a button is checked with it.
                        .map(|c| match range {
                            Some((low, _)) if c.refuses_out_of_range() => c.with_value(low),
                            _ => c,
                        })
                        .collect(),
                    signals: d
                        .signals()
                        .into_iter()
                        .filter_map(|(role, s)| {
                            Some((role.to_owned(), SignalId(u16::try_from(s).ok()?)))
                        })
                        .collect(),
                    interlocks: d
                        .interlocks
                        .iter()
                        .map(|i| InterlockDescription {
                            commands: i.commands.clone(),
                            reason: i.reason.clone(),
                            overridable: i.overridable,
                            on_lost: i.on_lost,
                            on_lost_delay_ms: i.on_lost_delay_ms,
                        })
                        .collect(),
                }
            })
            .collect(),
        ports: bus
            .ports
            .iter()
            .map(|p| PortDescription { slave: p.slave })
            .collect(),
        instruments: bus
            .ports
            .iter()
            .enumerate()
            .flat_map(|(port, p)| {
                p.instruments.iter().map(move |i| InstrumentDescription {
                    name: i.name.clone(),
                    instrument_type: i.ty.name.clone(),
                    port,
                    address: i.address,
                })
            })
            .collect(),
        slaves: bus
            .slaves
            .iter()
            .map(|s| SlaveDescription {
                position: s.position,
                name: s.name.clone(),
                terminal: s.terminal.name.clone(),
            })
            .collect(),
        signals: bus
            .signals
            .iter()
            .enumerate()
            .map(|(index, s)| {
                let kind = match s.kind() {
                    vc_config::SignalKind::Digital => SignalKind::Digital,
                    vc_config::SignalKind::Analog => SignalKind::Analog,
                };
                let output = s.direction == vc_config::Direction::Output;
                let range = match (kind, &s.scale) {
                    (SignalKind::Analog, Some(scale)) if output => Some(scale.eng_range()),
                    (SignalKind::Analog, None) if output => {
                        let (lo, hi) = s.raw_type.range();
                        Some((lo as f32, hi as f32))
                    }
                    _ => None,
                };
                SignalDescription {
                    name: s.name.clone(),
                    slave: s.slave,
                    direction: match s.direction {
                        vc_config::Direction::Input => Direction::Input,
                        vc_config::Direction::Output => Direction::Output,
                    },
                    kind,
                    unit: s.scale.as_ref().map(|s| s.unit.clone()).unwrap_or_default(),
                    range,
                    max_toggle_hz: s.max_toggle_hz,
                    fault: s
                        .fault
                        .iter()
                        .filter_map(|f| u16::try_from(*f).ok().map(SignalId))
                        .collect(),
                    owner: devices
                        .owner(index)
                        .and_then(|d| u16::try_from(d).ok().map(DeviceId)),
                    port: bus.port_of(index).is_some(),
                }
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use vc_config::{BENCH_CONFIG, Catalogue, resolve};

    use super::*;

    #[test]
    fn bench_description() {
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bench.toml", BENCH_CONFIG, &catalogue).unwrap();
        let d = describe(&bus);
        assert_eq!(d.slaves.len(), 7);
        assert_eq!(d.signals.len(), bus.signals.len());
        assert_eq!(
            (
                d.slaves[4].position,
                d.slaves[4].name.as_str(),
                d.slaves[4].terminal.as_str()
            ),
            (4, "ao", "EL4002")
        );

        let ao = &d.signals[d.signal("ao.ch1.value").unwrap().index()];
        assert_eq!(
            (ao.direction, ao.kind, ao.unit.as_str(), ao.range, ao.slave),
            (
                Direction::Output,
                SignalKind::Analog,
                "V",
                Some((0.0, 10.0)),
                4
            )
        );
        let relay = &d.signals[d.signal("relay.ch1").unwrap().index()];
        assert_eq!(
            (
                relay.direction,
                relay.kind,
                relay.range,
                relay.max_toggle_hz
            ),
            (Direction::Output, SignalKind::Digital, None, Some(1.0))
        );
        let di = &d.signals[d.signal("di.ch8").unwrap().index()];
        assert_eq!(
            (di.direction, di.kind),
            (Direction::Input, SignalKind::Digital)
        );
        assert!(di.unit.is_empty());
        let tc = &d.signals[d.signal("tc.ch2.value").unwrap().index()];
        assert_eq!(
            tc.fault,
            [
                d.signal("tc.ch2.error").unwrap(),
                d.signal("tc.ch2.txpdo_state").unwrap()
            ]
        );
        assert!(ao.fault.is_empty());
        assert_eq!((tc.unit.as_str(), tc.range), ("°C", None));
        // Ids are bus indices.
        assert_eq!(d.signal("do.ch1"), Some(SignalId(0)));
        assert_eq!(d.signal("nope"), None);
    }
}
