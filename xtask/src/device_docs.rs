//! `cargo xtask device-docs`: the device documents (Goal 16). So far it
//! records an approval; building the documents comes with step 16.7.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use vc_api::DeviceKind;
use vc_devdoc::{
    Authored, Facts, References, approve, authored_path, parse_authored, parse_scenarios,
};

pub fn device_docs(args: &[String]) -> Result<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["--approve", word] => {
            let kind = DeviceKind::from_word(word)
                .ok_or_else(|| anyhow!("there is no device kind `{word}`"))?;
            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
            approve_kind(&root(), kind, &today)
        }
        _ => bail!("usage: cargo xtask device-docs --approve <kind>"),
    }
}

/// The repository, wherever the command is run.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Print the assumptions of `kind` and record them as approved. A file with
/// anything else wrong is refused, so what is approved is whole.
fn approve_kind(root: &Path, kind: DeviceKind, today: &str) -> Result<()> {
    let path = authored_path(kind);
    let text = read(root, &path)?;
    let authored = parse_authored(&text).map_err(|e| anyhow!("{path}: {e}"))?;
    let problems = problems(root, kind, &authored)?;
    if !problems.is_empty() {
        bail!("not approved:\n  {}", problems.join("\n  "));
    }
    if authored.not_approved(kind).is_none() {
        println!("{path}: already approved, and unchanged since");
        return Ok(());
    }
    for a in &authored.assumption {
        println!("{} ({}): {}", a.id, a.about.word(), a.text);
        match &a.not_checked {
            Some(why) => println!("  not checked: {why}"),
            None => println!("  checked by {}", a.checked_by.join("; ")),
        }
    }
    let approved = approve(kind, &text, today).map_err(|e| anyhow!("{path}: {e}"))?;
    fs::write(root.join(&path), approved).with_context(|| format!("writing {path}"))?;
    println!("{path}: these assumptions are approved, {today}");
    Ok(())
}

fn read(root: &Path, path: &str) -> Result<String> {
    fs::read_to_string(root.join(path)).with_context(|| format!("reading {path}"))
}

/// What is wrong with a kind's authored file, against the repository.
fn problems(root: &Path, kind: DeviceKind, authored: &Authored) -> Result<Vec<String>> {
    let path = format!("docs/devices/{}.scenarios.toml", kind.word());
    let scenarios =
        parse_scenarios(kind, &read(root, &path)?).map_err(|e| anyhow!("{path}: {e}"))?;
    let names: Vec<&str> = scenarios.iter().map(|s| s.name.as_str()).collect();
    let mut goals = Vec::new();
    for entry in fs::read_dir(root.join("docs/goals")).context("reading docs/goals")? {
        goals.push(entry?.file_name().to_string_lossy().into_owned());
    }
    Ok(authored.problems(
        &Facts::of(kind),
        &References {
            decisions: &read(root, "docs/decisions.md")?,
            goals: &goals,
            scenarios: &names,
            file: &|file| fs::read_to_string(root.join(file)).ok(),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What an approval reads, copied to a folder of its own, so that no
    /// test approves the repository's file.
    fn copy() -> PathBuf {
        let to = std::env::temp_dir().join(format!("vc-device-docs-{}", std::process::id()));
        for dir in [
            "docs",
            "docs/goals",
            "docs/devices",
            "crates/vc-device/src",
            "crates/vc-config/src",
            "crates/vc-rt/tests",
        ] {
            fs::create_dir_all(to.join(dir)).unwrap();
            for entry in fs::read_dir(root().join(dir)).unwrap() {
                let from = entry.unwrap().path();
                if from.is_file() {
                    fs::copy(&from, to.join(dir).join(from.file_name().unwrap())).unwrap();
                }
            }
        }
        to
    }

    #[test]
    fn an_approval_is_written_once_and_never_over_a_problem() {
        let root = copy();
        let kind = DeviceKind::Mfc;
        let file = root.join(authored_path(kind));
        let approved = |text: &str| parse_authored(text).unwrap().not_approved(kind).is_none();
        // Changed, so that it is not approved whatever the repository's is.
        let text = fs::read_to_string(&file).unwrap();
        let text = text.replacen("The MFC holds the flow", "An MFC holds the flow", 1);
        assert!(!approved(&text));

        let broken = text.replacen("\"D43\"", "\"D999\"", 1);
        fs::write(&file, &broken).unwrap();
        let why = approve_kind(&root, kind, "2026-01-02")
            .unwrap_err()
            .to_string();
        assert!(
            why.contains("not approved") && why.contains("D999"),
            "{why}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), broken);

        fs::write(&file, &text).unwrap();
        approve_kind(&root, kind, "2026-01-02").unwrap();
        let first = fs::read_to_string(&file).unwrap();
        assert!(approved(&first) && first.contains("approved = \"2026-01-02\""));
        // Again on another day: nothing changed, so the date stays.
        approve_kind(&root, kind, "2026-03-04").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), first);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_unknown_kind_or_option_is_refused() {
        let run = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            device_docs(&args).unwrap_err().to_string()
        };
        assert!(run(&["--approve", "pump"]).contains("no device kind `pump`"));
        assert!(run(&[]).starts_with("usage:"));
    }
}
