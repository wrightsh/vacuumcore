//! `cargo xtask <task>`. The single CI entry point is `cargo xtask ci`.

#![forbid(unsafe_code)]

use std::env;
use std::process::Command;

use anyhow::{Context, Result, bail};

const USAGE: &str = "\
usage: cargo xtask <task>

tasks:
  ci [--igh]   fmt check, clippy, tests, and the feature matrix.
               --igh adds the `igh` feature (Linux with libethercat only).";

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("ci") => ci(&args[1..]),
        Some("-h" | "--help") | None => {
            println!("{USAGE}");
            Ok(())
        }
        Some(other) => bail!("unknown task `{other}`\n\n{USAGE}"),
    }
}

fn ci(args: &[String]) -> Result<()> {
    let mut with_igh = false;
    for arg in args {
        match arg.as_str() {
            "--igh" => with_igh = true,
            other => bail!("unknown option `{other}` for `ci`\n\n{USAGE}"),
        }
    }
    if with_igh && !cfg!(target_os = "linux") {
        bail!("--igh needs Linux with libethercat installed");
    }

    cargo(&["fmt", "--all", "--check"])?;

    // Feature matrix. Each entry is checked with clippy and tested.
    let mut matrix: Vec<&[&str]> = vec![&[]];
    if with_igh {
        matrix.push(&["--features", "vc-ethercat/igh,vc-bench/igh"]);
    }
    for features in matrix {
        let mut clippy = vec!["clippy", "--workspace", "--all-targets", "--locked"];
        clippy.extend_from_slice(features);
        clippy.extend_from_slice(&["--", "-D", "warnings"]);
        cargo(&clippy)?;

        let mut test = vec!["test", "--workspace", "--locked"];
        test.extend_from_slice(features);
        cargo(&test)?;
    }

    println!("xtask ci: all checks passed");
    Ok(())
}

fn cargo(args: &[&str]) -> Result<()> {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    println!("$ cargo {}", args.join(" "));
    let status = Command::new(&cargo)
        .args(args)
        .status()
        .with_context(|| format!("failed to run {cargo}"))?;
    if !status.success() {
        bail!("`cargo {}` failed with {status}", args.join(" "));
    }
    Ok(())
}
