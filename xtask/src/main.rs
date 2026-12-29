//! `cargo xtask <task>`. The single CI entry point is `cargo xtask ci`.

#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result, bail};

mod device_docs;
mod layout;
mod trials;

const USAGE: &str = "\
usage: cargo xtask <task>

tasks:
  layout-json <layout.toml> <layout.json>
               convert a layout file of 0.13 to 0.14's (D155): each
               comment becomes the note of the entry after it.
  device-docs [--check] [--kind <kind> | --tool <name or folder>]
               build docs/devices/<kind>.md, docs/tools/<name>.md, and
               their index, or only one of them (Goal 16). --check writes
               nothing, and fails if a document is stale or what it is
               built from is incomplete.
  device-docs --tool <name or folder> --out <file>
               write a tool folder's sheet there, and nothing else.
  device-docs --approve <kind>
               record that the user has approved the assumptions in
               docs/devices/<kind>.toml (D169). Run by the user, never by
               an agent.
  trials [--check] [--tool <name>]
               run every trial of the built-in tools, or of one, and build
               docs/trials/<name>.md (Goal 23). It takes minutes, and is
               built in release for it. --check writes nothing, and fails
               if a cell's class is not the one approved, if the document
               is stale, or if an authored line is missing.
  trials --tool <name or folder> --cell '<id>'
               run one cell by its id, as the document has it, and print
               its timeline: 'chamber.vent / chamber.v_vent:stuck @ n4', or
               every point of it without the @.
  trials --approve <name>
               run every trial of the tool, and record that the user has
               approved its hazards, definitions, rests, and classes
               (D225). Run by the user, never by an agent.
  trials --tool <name or folder> --list
               print every true value of the simulated plant that a hazard
               can name, by device, and which conditions the plant can
               answer (Goal 23).
  trials --tool <name or folder> --authored
               print the tool's hazards, what its states mean, what each
               behavior leaves, and what is tried, in words; fails if a line
               is wrong or missing.
  ci [--igh] [--no-trials]
               fmt check, clippy, the device documents, tests, the feature
               matrix, and last the trials, which --no-trials leaves out.
               When the IgH master is installed, also compiles (never runs)
               the real-bus bench tests in apps/vc-bench/tests.
               --igh adds the `igh` feature (Linux with libethercat only).";

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("ci") => ci(&args[1..]),
        Some("device-docs") => device_docs::device_docs(&args[1..]),
        Some("trials") => trials::trials(&args[1..]),
        Some("layout-json") => layout::layout_json(&args[1..]),
        Some("-h" | "--help") | None => {
            println!("{USAGE}");
            Ok(())
        }
        Some(other) => bail!("unknown task `{other}`\n\n{USAGE}"),
    }
}

fn ci(args: &[String]) -> Result<()> {
    let mut with_igh = false;
    let mut with_trials = true;
    for arg in args {
        match arg.as_str() {
            "--igh" => with_igh = true,
            "--no-trials" => with_trials = false,
            other => bail!("unknown option `{other}` for `ci`\n\n{USAGE}"),
        }
    }
    if with_igh && !cfg!(target_os = "linux") {
        bail!("--igh needs Linux with libethercat installed");
    }

    cargo(&["fmt", "--all", "--check"])?;
    check_no_literals()?;

    // Feature matrix. Each entry is checked with clippy and tested.
    let mut matrix: Vec<&[&str]> = vec![&[]];
    if with_igh {
        matrix.push(&["--features", "vc-ethercat/igh,vc-bench/igh,vc-operator/igh"]);
    }
    for features in matrix {
        let mut clippy = vec!["clippy", "--workspace", "--all-targets", "--locked"];
        clippy.extend_from_slice(features);
        clippy.extend_from_slice(&["--", "-D", "warnings"]);
        cargo(&clippy)?;

        // Before the tests, which would stop at a stale document too, but
        // say less of what to do about it (Goal 16, D171).
        if features.is_empty() {
            println!("$ cargo xtask device-docs --check");
            device_docs::device_docs(&["--check".to_owned()])?;
        }

        let mut test = vec!["test", "--workspace", "--locked"];
        test.extend_from_slice(features);
        cargo(&test)?;
    }

    bench_tests_compile()?;

    // Last: they take the longest, and what they find is of another kind.
    if with_trials {
        trials::trials(&["--check".to_owned()])?;
    }

    println!("xtask ci: all checks passed");
    Ok(())
}

/// Compile the real-bus bench tests (`apps/vc-bench/tests/bench_*.rs`,
/// behind `igh` and `#[ignore]`) and run clippy over them, so they cannot
/// rot unnoticed. `--no-run`: nothing here opens the bus. Skipped, with one
/// line, where the IgH master is not installed.
fn bench_tests_compile() -> Result<()> {
    let header = match igh_header() {
        Ok(header) => header,
        Err(why) => {
            println!("xtask ci: skipping the igh bench test build: {why}");
            return Ok(());
        }
    };
    println!(
        "xtask ci: IgH master found ({}), building the igh bench tests",
        header.display()
    );
    let features = ["-p", "vc-bench", "--features", "igh", "--locked"];
    let mut test = vec!["test", "--release", "--no-run"];
    test.extend_from_slice(&features);
    cargo(&test)?;
    let mut clippy = vec!["clippy", "--tests"];
    clippy.extend_from_slice(&features);
    clippy.extend_from_slice(&["--", "-D", "warnings"]);
    cargo(&clippy)
}

/// Where `ecrt.h` is, looked up as `vc-igh-sys/build.rs` does:
/// `IGH_INCLUDE_DIR`, then `pkg-config libethercat`, then
/// `/usr/local/include` and `/usr/include`. `Err` says why it is not used.
fn igh_header() -> Result<PathBuf, String> {
    if !cfg!(target_os = "linux") {
        return Err("the IgH master is Linux only".to_owned());
    }
    let pkg_config = || {
        let output = Command::new("pkg-config")
            .args(["--variable=includedir", "libethercat"])
            .output()
            .ok()?;
        let dir = String::from_utf8(output.stdout).ok()?;
        let dir = dir.trim();
        (output.status.success() && !dir.is_empty()).then(|| PathBuf::from(dir))
    };
    // As in the build script, the first of these that gives a directory
    // is the only one it uses.
    let candidates: Vec<PathBuf> = match env::var_os("IGH_INCLUDE_DIR")
        .map(PathBuf::from)
        .or_else(pkg_config)
    {
        Some(dir) => vec![dir],
        None => ["/usr/local/include", "/usr/include"]
            .map(PathBuf::from)
            .to_vec(),
    };
    candidates
        .iter()
        .map(|dir| dir.join("ecrt.h"))
        .find(|header| header.is_file())
        .ok_or_else(|| {
            let looked: Vec<String> = candidates.iter().map(|d| d.display().to_string()).collect();
            format!(
                "no ecrt.h in {} (IgH master not installed)",
                looked.join(", ")
            )
        })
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

/// What is drawn from theme tokens alone.
const THEMED: [&str; 2] = ["apps/vc-operator/src", "crates/vc-simview/src"];

/// The operator application and the simulator window are drawn from theme
/// tokens: no colour and no spacing literal in their source. A line-based
/// check, so it is approximate by design; test code (from `#[cfg(test)]` on, and a `tests.rs`) is not
/// checked.
fn check_no_literals() -> Result<()> {
    let mut found = Vec::new();
    let mut files: Vec<_> = THEMED.iter().map(std::path::PathBuf::from).collect();
    while let Some(path) = files.pop() {
        if path.is_dir() {
            for entry in
                std::fs::read_dir(&path).with_context(|| format!("reading {}", path.display()))?
            {
                files.push(entry?.path());
            }
        } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("tests.rs") {
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("reading {}", path.display()))?;
            for (line, problem) in literals_in(&text) {
                found.push(format!("{}:{line}: {problem}", path.display()));
            }
        }
    }
    if found.is_empty() {
        return Ok(());
    }
    bail!(
        "colour or size literals in what is themed (use a token from vc-theme):\n  {}",
        found.join("\n  ")
    )
}

/// `(line number, what was found)` for each literal in the non-test part of
/// `text`.
fn literals_in(text: &str) -> Vec<(usize, &'static str)> {
    // A call is a literal when its argument starts with a digit.
    const NUMERIC_CALLS: [&str; 7] = [
        "add_space(",
        "Vec2::new(",
        "Vec2::splat(",
        "CornerRadius::same(",
        "Margin::same(",
        "FontId::new(",
        ".size(",
    ];
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.contains("#[cfg(test)]") {
            break;
        }
        let code = line.split("//").next().unwrap_or("");
        if code.contains("Color32::") || code.contains("Rgba") {
            out.push((n + 1, "a colour literal"));
        }
        for call in NUMERIC_CALLS {
            let numeric = code.match_indices(call).any(|(at, _)| {
                code[at + call.len()..]
                    .trim_start()
                    .starts_with(|c: char| c.is_ascii_digit())
            });
            if numeric {
                out.push((n + 1, "a numeric size or spacing"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::literals_in;

    #[test]
    fn colours_and_numeric_sizes_are_found_and_tokens_are_not() {
        let text = "let a = Color32::from_rgb(1, 2, 3);\n\
                    ui.add_space(4.0);\n\
                    ui.add_space(theme.space.m);\n\
                    let v = Vec2::new(10.0, 2.0); // not this: Color32::RED\n\
                    let w = Vec2::splat(theme.space.s);\n\
                    #[cfg(test)]\n\
                    ui.add_space(9.0);\n";
        let found: Vec<usize> = literals_in(text).into_iter().map(|(n, _)| n).collect();
        assert_eq!(found, [1, 2, 4]);
    }
}
