//! `--sim-list`: what the simulator models of a tool, printed (Goal 18).

use std::fmt::Write as _;

use vc_config::{ResolvedBus, ResolvedDevices};
use vc_sim::{
    FAULTS, FaultRow, FaultValue, Model, NOT_MODELLED, Part, PlantDescription, SimBackend, Target,
};

use crate::{CommonArgs, Tool};

/// Print the list when `--sim-list` was given. True when it was.
pub fn sim_list_command(args: &CommonArgs, tool: &Tool) -> bool {
    if args.sim_list {
        print!("{}", sim_list(&tool.bus, &tool.devices, args.loopback));
    }
    args.sim_list
}

/// Every part the simulator has of `bus`, by kind: what it is, what moves
/// it, what it writes, and its faults as `--sim-` flags name them. A device
/// is named beside its signal: the simulator knows no devices, a person does.
pub fn sim_list(bus: &ResolvedBus, devices: &ResolvedDevices, loopback: bool) -> String {
    let plant = SimBackend::new(bus, loopback).describe(bus);
    let list = List { bus, devices };
    let mut out = "What the simulator models of this tool. What is not here is not modelled.\n\
                   Set a fault with --sim-fault <name>:<fault>[=<value>][@<seconds>].\n"
        .to_owned();
    let mut kinds = Vec::new();
    for part in &plant.parts {
        if !kinds.contains(&part.kind) {
            kinds.push(part.kind);
        }
    }
    for kind in kinds {
        let parts: Vec<&Part> = plant.parts.iter().filter(|p| p.kind == kind).collect();
        let _ = writeln!(out, "\n{}", kind.title());
        for part in &parts {
            list.part(&mut out, part);
        }
        list.faults(&mut out, &parts);
    }
    list.rest(&mut out, &plant);
    out
}

/// The device that has `signal`, as a person names it: `chamber.v_rough`.
/// The simulator names signals and never a device (D188), so whoever shows
/// one looks it up here.
pub fn device_of(devices: &ResolvedDevices, signal: usize) -> Option<String> {
    let device = &devices.devices[devices.owner(signal)?];
    Some(match &device.system {
        Some(system) => format!("{system}.{}", device.name),
        None => device.name.clone(),
    })
}

/// A signal as the simulator window names it (Goal 22).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalName {
    pub signal: String,
    /// [`device_of`] it.
    pub device: Option<String>,
    /// That device's system, by its place in [`ResolvedDevices::systems`].
    pub system: Option<usize>,
    /// A bit that an analog input terminal sends beside its values.
    pub status_bit: bool,
}

/// The name of each signal of `bus`, in its order.
pub fn signal_names(bus: &ResolvedBus, devices: &ResolvedDevices) -> Vec<SignalName> {
    let signals = bus.signals.iter().enumerate();
    let name = |(n, signal): (usize, &vc_config::ResolvedSignal)| SignalName {
        signal: signal.name.clone(),
        device: device_of(devices, n),
        system: devices.owner(n).and_then(|device| {
            let mut systems = devices.systems.iter();
            systems.position(|s| s.devices.contains(&device))
        }),
        status_bit: is_status(bus, n),
    };
    signals.map(name).collect()
}

/// A bit that an analog input terminal sends beside its values.
fn is_status(bus: &ResolvedBus, signal: usize) -> bool {
    let analog = |n: usize| bus.signals[n].kind() == vc_config::SignalKind::Analog;
    let input = |n: usize| bus.signals[n].direction == vc_config::Direction::Input;
    let slave = &bus.slaves[bus.signals[signal].slave];
    !analog(signal) && slave.signals.clone().any(|n| analog(n) && input(n))
}

struct List<'a> {
    bus: &'a ResolvedBus,
    devices: &'a ResolvedDevices,
}

impl List<'_> {
    /// `signal`, with the device that has it.
    fn signal(&self, signal: usize) -> String {
        let name = &self.bus.signals[signal].name;
        match device_of(self.devices, signal) {
            Some(device) => format!("{name} ({device})"),
            None => name.clone(),
        }
    }

    fn part(&self, out: &mut String, part: &Part) {
        let name = match part.target {
            Target::Signal(s) => self.signal(s),
            _ => part.name.clone(),
        };
        let _ = writeln!(out, "  {name}: {}", part.details);
        for (what, signals) in [("", &part.follows), ("writes ", &part.writes)] {
            let mut line = String::new();
            for (role, signal) in signals {
                // Its own name says it already.
                if signals.len() == 1 && part.target == Target::Signal(*signal) {
                    continue;
                }
                let signal = if what.is_empty() {
                    self.signal(*signal)
                } else {
                    self.bus.signals[*signal].name.clone()
                };
                let comma = if line.is_empty() { "" } else { ", " };
                let _ = match what {
                    "" => write!(line, "{comma}{role} {signal}"),
                    _ => write!(line, "{comma}{signal} ({role})"),
                };
            }
            if !line.is_empty() {
                wrap(out, 6, &format!("{what}{line}"));
            }
        }
    }

    /// The faults of `parts`, each once, and which parts have it when it is
    /// not all of them.
    fn faults(&self, out: &mut String, parts: &[&Part]) {
        let mut rows: Vec<&FaultRow> = Vec::new();
        for row in parts.iter().flat_map(|p| &p.faults) {
            if !rows.contains(row) {
                rows.push(row);
            }
        }
        if !rows.is_empty() {
            let _ = writeln!(out, "  Faults:");
        }
        for row in rows {
            let with = parts.iter().filter(|p| p.faults.contains(&row));
            let names: Vec<&str> = with.map(|p| p.name.as_str()).collect();
            // One whose target is not the part's own name.
            let second = match row.model {
                Model::RfReflected => Some("reflected"),
                Model::CryoSensor => Some("temperature"),
                Model::CryoInside => Some("inside"),
                // Its index, and each pocket sensor.
                Model::GenevaSensor | Model::DriveSensor => Some(""),
                _ => None,
            };
            let only = if let Some(second) = second {
                let writes = parts.iter().flat_map(|p| &p.writes);
                let second = writes.filter(|(role, _)| second.is_empty() || *role == second);
                let names: Vec<&str> = second
                    .map(|(_, s)| self.bus.signals[*s].name.as_str())
                    .collect();
                format!(" (set on {})", names.join(", "))
            } else if names.len() < parts.len() {
                format!(" (only {})", names.join(", "))
            } else {
                String::new()
            };
            let _ = writeln!(out, "    {:<32}{}{only}", usage(row), row.what);
        }
    }

    fn rest(&self, out: &mut String, plant: &PlantDescription) {
        let _ = writeln!(out, "\nThe whole tool\n  Faults:");
        for (target, row) in &plant.whole {
            let target = match target {
                Target::Bus => "bus",
                _ => "plant",
            };
            let name = format!("{target}:{}", usage(row));
            let _ = writeln!(out, "    {name:<32}{}", row.what);
        }
        let _ = writeln!(out, "\nAny input but a serial port's\n  Faults:");
        for row in FAULTS.iter().filter(|row| row.model == Model::Input) {
            let _ = writeln!(out, "    {:<32}{}", usage(row), row.what);
        }
        if !plant.unused_outputs.is_empty() {
            let _ = writeln!(out, "\nOutputs that nothing follows");
            for signal in &plant.unused_outputs {
                let _ = writeln!(out, "  {}", self.signal(*signal));
            }
        }
        if !plant.fixed_inputs.is_empty() {
            let _ = writeln!(
                out,
                "\nInputs that nothing writes, and the raw value each keeps"
            );
            let mut bits = 0;
            for (signal, raw) in &plant.fixed_inputs {
                if *raw == 0 && is_status(self.bus, *signal) {
                    bits += 1;
                } else {
                    let _ = writeln!(out, "  {} = {raw}", self.signal(*signal));
                }
            }
            if bits > 0 {
                let _ = writeln!(
                    out,
                    "  {bits} status bits of the analog terminals (error, overrange, …) = 0"
                );
            }
        }
        let _ = writeln!(out, "\nNot modelled on any tool");
        for line in NOT_MODELLED {
            let _ = writeln!(out, "  {line}");
        }
    }
}

/// A fault as it is written: `slow=<1 to 100 times>`.
fn usage(row: &FaultRow) -> String {
    let name = row.kind.name();
    match row.value {
        FaultValue::None => name.to_owned(),
        FaultValue::Raw => format!("{name}=<raw>"),
        FaultValue::Number { unit, min, max, .. } => {
            let space = if unit.is_empty() { "" } else { " " };
            format!("{name}=<{min} to {max}{space}{unit}>")
        }
    }
}

/// `text` in lines of at most 90 characters, broken at commas.
fn wrap(out: &mut String, indent: usize, text: &str) {
    let mut line = String::new();
    let mut put = |line: &str| {
        let _ = writeln!(out, "{:indent$}{line}", "");
    };
    for item in text.split_inclusive(", ") {
        if !line.is_empty() && indent + line.len() + item.trim_end().len() > 90 {
            put(line.trim_end());
            line.clear();
        }
        line += item;
    }
    put(line.trim_end());
}

#[cfg(test)]
mod tests {
    use vc_config::{Catalogue, DEMO_BUS, DEMO_DEVICES, resolve, resolve_devices};

    use super::*;

    fn list(bus: &str, devices: &str, loopback: bool) -> String {
        let bus = resolve("bus.toml", bus, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
        sim_list(&bus, &devices, loopback)
    }

    #[test]
    fn the_demo_tools_list_names_its_parts_faults_and_what_is_left_out() {
        let text = list(DEMO_BUS, DEMO_DEVICES, true);
        for line in [
            "  do.ch1 (chamber.v_rough): 0.4 s from end to end\n",
            "      writes di.ch1 (actuated), di.ch2 (at rest)\n",
            "  do_h2.ch3 (chamber.v_fore): moves at once, no switches\n",
            "      vented by do_h2.ch2 (chamber.v_vent), roughed by do.ch1 (chamber.v_rough),\n",
            "takes that many times as long (only do.ch1, do.ch2, do.ch3)\n",
            "    leak=<0 to 1000 Torr·l/s>  ",
            "in place of the bus file's (set on ai_rf.reflected)\n",
            "    bus:lost  ",
            "    plant:air_lost  ",
            // The hydrogen valve moves nothing, and the arm is always home.
            "  do_h2.ch1 (chamber.v_h2)\n",
            "  di_rf.arm_home = 1\n",
            "  plasma, but for one that is lit or dark: ",
        ] {
            assert!(text.contains(line), "{line:?} is not in\n{text}");
        }
        assert!(!text.contains("underrange"), "{text}");
        // Every device with a signal is found somewhere in it.
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
        for d in &devices.devices {
            assert!(text.contains(&format!(".{})", d.name)), "{}", d.name);
        }
    }

    /// What the list says can be set is taken: on the part's own name, or
    /// for reflected power on the input the line names.
    #[test]
    fn every_listed_fault_is_taken_by_the_name_beside_it() {
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        let mut sim = SimBackend::new(&bus, true);
        for part in sim.describe(&bus).parts {
            for row in &part.faults {
                let target = match row.model {
                    Model::RfReflected => Target::Signal(bus.signal("ai_rf.reflected").unwrap()),
                    _ => part.target,
                };
                let value = match row.value {
                    FaultValue::Number { min, .. } => Some(min),
                    _ => None,
                };
                let kind = row.kind;
                let fault = vc_sim::Fault {
                    target,
                    kind,
                    value,
                };
                assert_eq!(sim.set_fault(fault), Ok(()), "{} {kind:?}", part.name);
                sim.clear_faults();
            }
        }
    }

    #[test]
    fn a_match_and_its_capacitors_are_listed_apart() {
        let text = list(DEMO_BUS, DEMO_DEVICES, true);
        for line in [
            "reflects 3 %, and more while its match is off; 95 % while its plasma is dark\n",
            "\nPlasmas\n  do.ch6 (chamber.rf): lights from 0.015 Torr and 2.4 % of full power after 0.2 s",
            "    strikes_at=<0 to 10 Torr>  ",
            "\nRF matches\n  relay_m.ch1 (chamber.match): tunes by itself from 0.5 % of full power",
            "on the generator of do.ch6 (chamber.rf)\n",
            "\nCapacitors of an RF match\n  ai_m.load (chamber.match): load, 3 s from end to end\n",
            "    no_auto  ",
            "    matched_pct=<0 to 100 %>  ",
        ] {
            assert!(text.contains(line), "{line:?} is not in\n{text}");
        }
    }

    #[test]
    fn the_bench_heater_and_a_bus_with_no_loopback() {
        let bus = include_str!("../../../tools/bench/heater/bus.toml");
        let devices = include_str!("../../../tools/bench/heater/devices.toml");
        let text = list(bus, devices, true);
        assert!(
            text.contains("      powered by do.ch6 (heater.k_heater)\n"),
            "{text}"
        );
        assert!(text.contains("    exception=<1 to 255>  "), "{text}");
        // It has no air to lose.
        assert!(!text.contains("air_lost"), "{text}");
        let text = list(DEMO_BUS, DEMO_DEVICES, false);
        assert!(
            !text.contains("Valves") && text.contains("bus:lost"),
            "{text}"
        );
    }
}
