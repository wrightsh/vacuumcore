//! `--list`: every actual value that a hazard can name, and which conditions
//! the plant can answer (step 23.2).

use std::fmt::Write as _;

use vc_config::{ResolvedBus, ResolvedDevices};
use vc_sim::PlantDescription;

use crate::Actuals;
use crate::actual::full_name;

/// The list for one tool, device by device in the device file's order.
pub fn list(bus: &ResolvedBus, devices: &ResolvedDevices, plant: &PlantDescription) -> String {
    let actuals = Actuals::new(bus, devices, plant);
    let mut out = "What a trial can ask of the plant, by device.\n\
                   A hazard names an actual value: { actual = \"<name>\", above = <number> }.\n\
                   A definition or a rest is asked of the plant where it says so, and else by\n\
                   the tool's reading only.\n"
        .to_owned();
    let mut nothing = Vec::new();
    for (n, device) in devices.devices.iter().enumerate() {
        let name = full_name(device);
        if actuals.of(n).is_empty() {
            nothing.push(name);
            continue;
        }
        let kind = device.kind();
        let _ = writeln!(out, "\n{name} ({})", kind.word().replace('_', " "));
        for actual in actuals.of(n) {
            let path = format!("{name}.{}", actual.name);
            let _ = writeln!(out, "  {path:<38}{}", unit(actual.name, &actual.unit));
        }
        let (mut plant, mut reading) = (Vec::new(), Vec::new());
        for state in kind.condition_states() {
            match actuals.state_on_plant(devices, n, *state) {
                Some(_) => plant.push(state.name()),
                None => reading.push(state.name()),
            }
        }
        if let Some((below, above)) = kind.threshold_keys() {
            match actuals.threshold_on_plant(devices, n, None, None) {
                Some(_) => plant.extend([below, above]),
                None => reading.extend([below, above]),
            }
        }
        if kind.has_pockets() {
            match actuals.pocket_on_plant(n, 1) {
                Some(_) => plant.push("position"),
                None => reading.push("position"),
            }
        }
        for (how, words) in [("asked of the plant", plant), ("by reading only", reading)] {
            if !words.is_empty() {
                let _ = writeln!(out, "    {how}: {}", words.join(", "));
            }
        }
    }
    if !nothing.is_empty() {
        let _ = writeln!(
            out,
            "\nNothing is simulated behind these. Their conditions are by reading only, and a\n\
             hazard can name only what the tool drives: {{ output = \"<name>\", on = true }}."
        );
        for name in nothing {
            let _ = writeln!(out, "  {name}");
        }
    }
    let _ = writeln!(out, "\nA condition on a digital input is by reading only.");
    out
}

/// What a value is given in, in words where it has no unit.
fn unit<'a>(name: &str, unit: &'a str) -> &'a str {
    match name {
        _ if !unit.is_empty() => unit,
        "position" => "0 to 1, moved by its output",
        "speed" => "0 to 1, of full speed",
        "lit" => "0 or 1",
        "pocket" => "a pocket's number",
        _ => "",
    }
}
