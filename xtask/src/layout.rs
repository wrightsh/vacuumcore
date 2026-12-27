//! `cargo xtask layout-json <in.toml> <out.json>`: a layout file of 0.13,
//! in TOML, to 0.14's `layout.json` (D155). The comments before a device
//! or a shape become its `note`; the order of the file is kept. A comment
//! before a system's first entry is the note of that entry; one before a
//! system's heading describes the file and is left out.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use vc_config::{Cell, LayoutDef, LayoutPlace, LayoutShape, LayoutSystem, ValueSide};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    #[serde(default)]
    system: BTreeMap<String, RawSystem>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSystem {
    grid: Cell,
    #[serde(default)]
    device: Vec<RawDevice>,
    #[serde(default)]
    shape: Vec<RawShape>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDevice {
    name: String,
    at: Cell,
    #[serde(default)]
    rotate: u16,
    #[serde(default)]
    value: ValueSide,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShape {
    kind: String,
    from: Option<Cell>,
    to: Option<Cell>,
    at: Option<Cell>,
    points: Option<Vec<Cell>>,
    label: Option<String>,
}

/// The comments of a file: the note of each entry, by system, table
/// (`device` or `shape`), and place, and the systems in the file's order.
#[derive(Default)]
struct Notes {
    systems: Vec<String>,
    notes: BTreeMap<(String, String, usize), String>,
}

fn notes(text: &str) -> Notes {
    let mut out = Notes::default();
    let mut pending: Vec<String> = Vec::new();
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(comment) = line.strip_prefix('#') {
            pending.push(comment.trim().to_owned());
        } else if let Some(table) = line
            .strip_prefix("[[system.")
            .and_then(|h| h.strip_suffix("]]"))
            && let Some((system, kind)) = table.rsplit_once('.')
        {
            let key = (system.to_owned(), kind.to_owned());
            let n = counts.entry(key).or_default();
            if !pending.is_empty() {
                out.notes
                    .insert((system.to_owned(), kind.to_owned(), *n), pending.join(" "));
            }
            *n += 1;
            pending.clear();
        } else if let Some(system) = line
            .strip_prefix("[system.")
            .and_then(|h| h.strip_suffix(']'))
        {
            out.systems.push(system.to_owned());
            pending.clear();
        }
    }
    out
}

/// Convert the text of a layout file of 0.13.
pub fn convert(text: &str) -> Result<LayoutDef, String> {
    let mut raw: RawFile = toml::from_str(text).map_err(|e| e.to_string())?;
    let notes = notes(text);
    let note = |system: &str, kind: &str, n: usize| {
        notes
            .notes
            .get(&(system.to_owned(), kind.to_owned(), n))
            .cloned()
    };
    let mut def = LayoutDef::default();
    for name in &notes.systems {
        let Some(system) = raw.system.remove(name) else {
            continue;
        };
        let devices = system
            .device
            .into_iter()
            .enumerate()
            .map(|(n, d)| LayoutPlace {
                note: note(name, "device", n),
                name: d.name,
                at: d.at,
                rotate: d.rotate,
                value: d.value,
                size: None,
            })
            .collect();
        let shapes = system
            .shape
            .into_iter()
            .enumerate()
            .map(|(n, s)| LayoutShape {
                note: note(name, "shape", n),
                kind: s.kind,
                from: s.from,
                to: s.to,
                at: s.at,
                points: s.points,
                label: s.label,
            })
            .collect();
        def.systems.push((
            name.clone(),
            LayoutSystem {
                grid: system.grid,
                devices,
                shapes,
            },
        ));
    }
    if let Some(name) = raw.system.keys().next() {
        return Err(format!("system `{name}`: its heading was not found"));
    }
    Ok(def)
}

/// The task: read `args[0]`, write `args[1]`, which must not exist yet.
pub fn layout_json(args: &[String]) -> Result<()> {
    let [from, to] = args else {
        bail!("usage: cargo xtask layout-json <layout.toml> <layout.json>");
    };
    if Path::new(to).exists() {
        bail!("{to} exists; give a new file");
    }
    let text = std::fs::read_to_string(from).with_context(|| format!("reading {from}"))?;
    let def = convert(&text).map_err(|e| anyhow::anyhow!("{from}: {e}"))?;
    let json = def.to_json();
    // What is written reads back as what was converted.
    let back = vc_config::parse_layout(&json).map_err(|e| anyhow::anyhow!("{to}: {e}"))?;
    if back != def {
        bail!("{to}: the file written does not read back the same");
    }
    std::fs::write(to, json).with_context(|| format!("writing {to}"))?;
    let notes: usize = def
        .systems
        .iter()
        .map(|(_, s)| {
            s.devices.iter().filter(|d| d.note.is_some()).count()
                + s.shapes.iter().filter(|s| s.note.is_some()).count()
        })
        .sum();
    println!("wrote {to}: {} systems, {notes} notes", def.systems.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [(&str, &str); 2] = [
        (
            include_str!("../fixtures/demo-tool-layout-0.13.toml"),
            include_str!("../fixtures/demo-tool-layout-0.13.json"),
        ),
        (
            include_str!("../fixtures/test-two-systems-layout-0.13.toml"),
            include_str!("../../tools/test-two-systems/layout.json"),
        ),
    ];

    /// The demo tool's own has an RF match since (Goal 19), and is still
    /// written as the converter writes.
    #[test]
    fn the_demo_layout_is_written_as_the_converter_writes() {
        let json = include_str!("../../tools/rie/layout.json");
        assert_eq!(vc_config::parse_layout(json).unwrap().to_json(), json);
    }

    #[test]
    fn the_layouts_of_0_13_are_converted() {
        for (toml, json) in FILES {
            let converted = convert(toml).unwrap();
            assert_eq!(converted, vc_config::parse_layout(json).unwrap());
            assert_eq!(converted.to_json(), json, "written as the converter writes");
        }
    }

    #[test]
    fn comments_become_notes_and_the_order_is_kept() {
        let text = "# The file.\n\
                    [system.b]\ngrid = [9, 9]\n\
                    # The gauge,\n# on the right.\n\
                    [[system.b.device]]\nname = \"g\"\nat = [1, 1]\nvalue = \"below\"\n\
                    [[system.b.shape]]\nkind = \"text\"\nat = [2, 2]\nlabel = \"x\"\n\
                    # A line.\n\
                    [[system.b.shape]]\nkind = \"line\"\npoints = [[1, 1], [2, 1]]\n\
                    [system.a]\ngrid = [4, 4]\n";
        let def = convert(text).unwrap();
        let names: Vec<&str> = def.systems.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["b", "a"], "the file's order, not the alphabet's");
        let b = &def.systems[0].1;
        assert_eq!(
            b.devices[0].note.as_deref(),
            Some("The gauge, on the right.")
        );
        assert_eq!(b.devices[0].value, ValueSide::Below);
        assert_eq!(b.shapes[0].note, None);
        assert_eq!(b.shapes[1].note.as_deref(), Some("A line."));
        let json = def.to_json();
        assert!(
            !json.contains("The file."),
            "a file's own comment is left out"
        );
        assert_eq!(vc_config::parse_layout(&json).unwrap(), def);
    }
}
