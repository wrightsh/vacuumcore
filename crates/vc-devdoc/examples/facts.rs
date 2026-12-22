//! Print the fact sections of a kind: `cargo run -p vc-devdoc --example
//! facts -- mfc`. `cargo xtask device-docs` takes its place (step 16.7).

fn main() -> Result<(), String> {
    let word = std::env::args().nth(1).unwrap_or_default();
    let kind = vc_api::DeviceKind::from_word(&word).ok_or(format!("no kind `{word}`"))?;
    print!("{}", vc_devdoc::fact_sections(&vc_devdoc::Facts::of(kind)));
    Ok(())
}
