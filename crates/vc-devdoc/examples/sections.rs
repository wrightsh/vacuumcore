//! Print the built sections of a kind, from the root of the repository:
//! `cargo run -p vc-devdoc --example sections -- mfc`. `cargo xtask
//! device-docs` takes its place (step 16.7).

use vc_devdoc::{Facts, Runs, authored_path, parse_authored, parse_scenarios, sections};

fn main() -> Result<(), String> {
    let word = std::env::args().nth(1).unwrap_or_default();
    let kind = vc_api::DeviceKind::from_word(&word).ok_or(format!("no kind `{word}`"))?;
    let file = format!("docs/devices/{word}.scenarios.toml");
    let runs = match std::fs::read_to_string(&file) {
        Ok(text) => {
            let scenarios = parse_scenarios(kind, &text).map_err(|e| format!("{file}: {e}"))?;
            Some(Runs::of(kind, &scenarios)?)
        }
        Err(_) => None,
    };
    let file = authored_path(kind);
    let authored = match std::fs::read_to_string(&file) {
        Ok(text) => Some(parse_authored(&text).map_err(|e| format!("{file}: {e}"))?),
        Err(_) => None,
    };
    print!(
        "{}",
        sections(&Facts::of(kind), runs.as_ref(), authored.as_ref())
    );
    for problem in runs.iter().flat_map(Runs::uncovered) {
        eprintln!("{problem}");
    }
    Ok(())
}
