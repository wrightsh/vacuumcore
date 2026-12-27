//! The layout file, `layout.json`: how each system is drawn (D155). Read
//! by the GUI only; the cyclic task never sees it. Written by the gateway
//! alone, so it is JSON, as `run.json` is; a device's place and a shape
//! may carry a `note`, kept through a save and never drawn, and the
//! file's order is kept.

use std::fmt;

use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::{Error, ResolvedDevices};

/// The file's format; a file of another is not read.
pub const LAYOUT_FORMAT: u32 = 1;

/// A cell on a system's canvas, `[x, y]` from the top left.
pub type Cell = [u16; 2];

/// One device on a canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// Index into [`ResolvedDevices::devices`].
    pub device: usize,
    pub at: Cell,
    /// 0, 90, 180, or 270 degrees.
    pub rotate: u16,
    /// Where the device's reading is drawn, for a device that has one.
    pub value: ValueSide,
    /// How wide and high its icon is on the screen, in cells, whichever way
    /// it is turned. `None` is the size every icon has.
    pub size: Option<Cell>,
}

/// Which side of its icon a device's reading goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValueSide {
    #[default]
    Right,
    Left,
    Above,
    Below,
}

/// Static drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    Rect {
        from: Cell,
        to: Cell,
        label: Option<String>,
    },
    Line {
        points: Vec<Cell>,
    },
    Text {
        at: Cell,
        label: String,
    },
}

/// One system's canvas. Every device of the system has a placement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemLayout {
    /// `[columns, rows]`.
    pub grid: Cell,
    pub devices: Vec<Placement>,
    pub shapes: Vec<Shape>,
}

/// A canvas per system, in the order of [`ResolvedDevices::systems`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedLayout {
    pub systems: Vec<SystemLayout>,
    /// Devices the file gave no place, to report once at startup.
    pub warnings: Vec<String>,
}

/// The layout file as written: what is read, edited, and saved. Its
/// systems, devices, and shapes are in the file's order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutDef {
    pub systems: Vec<(String, LayoutSystem)>,
}

/// One system's canvas, as written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutSystem {
    /// `[columns, rows]`.
    pub grid: Cell,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<LayoutPlace>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<LayoutShape>,
}

/// A device's place, as written. A default is left out of the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutPlace {
    pub name: String,
    pub at: Cell,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rotate: u16,
    #[serde(default, skip_serializing_if = "is_right")]
    pub value: ValueSide,
    /// `[width, height]` in cells, as it is seen on the screen (D211). Left
    /// out, it has the size every icon has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Cell>,
    /// Kept through a save, never drawn (D155).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A shape, as written: `rect` (`from`, `to`, `label`), `line`
/// (`points`), or `text` (`at`, `label`). The keys that do not apply to
/// its kind are problems.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutShape {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Cell>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Cell>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Cell>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<Cell>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Kept through a save, never drawn (D155).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn is_zero(n: &u16) -> bool {
    *n == 0
}

fn is_right(side: &ValueSide) -> bool {
    *side == ValueSide::Right
}

/// What a layout problem is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutItem {
    /// A device's place, from 0 in its system's `devices`.
    Device(usize),
    /// A shape, from 0 in its system's `shapes`.
    Shape(usize),
}

/// What is wrong with a layout, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutProblem {
    pub system: Option<String>,
    pub item: Option<LayoutItem>,
    /// Said of the item; [`Display`](fmt::Display) puts where it is first.
    pub text: String,
    /// A device's name, for where it is.
    pub name: Option<String>,
}

impl fmt::Display for LayoutProblem {
    /// "system `chamber`, device `v_gate`: placed twice"; a shape is
    /// counted from 1.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(system) = &self.system {
            write!(f, "system `{system}`")?;
            match (self.item, &self.name) {
                (Some(LayoutItem::Device(_)), Some(name)) => write!(f, ", device `{name}`")?,
                (Some(LayoutItem::Shape(n)), _) => write!(f, ", shape {}", n + 1)?,
                _ => {}
            }
            f.write_str(": ")?;
        }
        f.write_str(&self.text)
    }
}

/// Cells between icons placed automatically.
const AUTO_PITCH: u16 = 4;

/// Devices in a row-by-row grid, for a tool with no layout file.
fn plain_grid(devices: &[usize]) -> SystemLayout {
    let count = u16::try_from(devices.len()).unwrap_or(u16::MAX);
    let mut columns = 1;
    while columns * columns < count {
        columns += 1;
    }
    let rows = count.div_ceil(columns).max(1);
    let placed = devices.iter().enumerate().map(|(n, device)| {
        let n = u16::try_from(n).unwrap_or(u16::MAX);
        Placement {
            device: *device,
            at: [
                AUTO_PITCH / 2 + (n % columns) * AUTO_PITCH,
                AUTO_PITCH / 2 + (n / columns) * AUTO_PITCH,
            ],
            rotate: 0,
            value: ValueSide::default(),
            size: None,
        }
    });
    SystemLayout {
        grid: [columns * AUTO_PITCH, rows * AUTO_PITCH],
        devices: placed.collect(),
        shapes: Vec::new(),
    }
}

impl ResolvedLayout {
    /// No layout file: every system is a plain grid of icons.
    pub fn plain(devices: &ResolvedDevices) -> Self {
        ResolvedLayout {
            systems: devices
                .systems
                .iter()
                .map(|s| plain_grid(&s.devices))
                .collect(),
            warnings: Vec::new(),
        }
    }
}

/// The systems of a file, in its order.
struct Systems(Vec<(String, LayoutSystem)>);

impl<'de> Deserialize<'de> for Systems {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct InOrder;
        impl<'de> Visitor<'de> for InOrder {
            type Value = Systems;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object of systems")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Systems, A::Error> {
                let mut out: Vec<(String, LayoutSystem)> = Vec::new();
                while let Some((name, value)) = map.next_entry::<String, serde_json::Value>()? {
                    if out.iter().any(|(n, _)| *n == name) {
                        return Err(serde::de::Error::custom(format!(
                            "system `{name}` is given twice"
                        )));
                    }
                    // A problem in it names the system.
                    let system = serde_json::from_value(value)
                        .map_err(|e| serde::de::Error::custom(format!("system `{name}`: {e}")))?;
                    out.push((name, system));
                }
                Ok(Systems(out))
            }
        }
        d.deserialize_map(InOrder)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    format: u32,
    #[serde(default)]
    systems: Option<Systems>,
}

/// The command that converts a layout file of 0.13 (D155).
pub const LAYOUT_CONVERTER: &str = "cargo xtask layout-json";

/// Read a layout file. A file of 0.13, in TOML, is named as one, with the
/// converter's command.
pub fn parse_layout(text: &str) -> Result<LayoutDef, String> {
    let raw: RawFile = serde_json::from_str(text).map_err(|e| {
        let first = text.trim_start().chars().next();
        if matches!(first, Some('#' | '[')) && toml::from_str::<toml::Table>(text).is_ok() {
            format!(
                "a layout file of 0.13, in TOML; convert it with \
                 `{LAYOUT_CONVERTER} <file.toml> <file.json>`"
            )
        } else if e.is_syntax() || e.is_eof() {
            format!("not valid JSON: {e}")
        } else {
            e.to_string()
        }
    })?;
    if raw.format != LAYOUT_FORMAT {
        return Err(format!(
            "format {} is not read by this release, which reads format {LAYOUT_FORMAT}",
            raw.format
        ));
    }
    Ok(LayoutDef {
        systems: raw.systems.map_or_else(Vec::new, |s| s.0),
    })
}

impl LayoutDef {
    /// The file as it is written: one device or shape per line, in their
    /// order, defaults left out.
    pub fn to_json(&self) -> String {
        let mut out = format!("{{\n  \"format\": {LAYOUT_FORMAT},\n  \"systems\": {{");
        for (n, (name, system)) in self.systems.iter().enumerate() {
            let sep = if n == 0 { "" } else { "," };
            out.push_str(&format!(
                "{sep}\n    {}: {{\n      \"grid\": [{}, {}]",
                compact(name),
                system.grid[0],
                system.grid[1]
            ));
            let list = |out: &mut String, key: &str, items: Vec<String>| {
                if items.is_empty() {
                    return;
                }
                out.push_str(&format!(",\n      \"{key}\": [\n        "));
                out.push_str(&items.join(",\n        "));
                out.push_str("\n      ]");
            };
            list(
                &mut out,
                "devices",
                system.devices.iter().map(compact).collect(),
            );
            list(
                &mut out,
                "shapes",
                system.shapes.iter().map(compact).collect(),
            );
            out.push_str("\n    }");
        }
        if !self.systems.is_empty() {
            out.push_str("\n  ");
        }
        out.push_str("}\n}\n");
        out
    }
}

/// One value as compact JSON, its keys in their declared order.
fn compact<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// Parse a layout file and check it against `devices`. `file` is used in
/// messages; every problem is given, one per line.
pub fn resolve_layout(
    file: &str,
    text: &str,
    devices: &ResolvedDevices,
) -> Result<ResolvedLayout, Error> {
    let err = |problem: String| Error::Layout {
        file: file.to_owned(),
        problem,
    };
    let def = parse_layout(text).map_err(err)?;
    let (layout, problems) = check_layout(&def, devices);
    if problems.is_empty() {
        Ok(layout)
    } else {
        let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
        Err(err(lines.join("\n")))
    }
}

fn inside(what: &str, cell: Cell, grid: Cell) -> Result<(), String> {
    if cell[0] > grid[0] || cell[1] > grid[1] {
        return Err(format!(
            "{what} [{}, {}] is outside the grid [{}, {}]",
            cell[0], cell[1], grid[0], grid[1]
        ));
    }
    Ok(())
}

/// Check `def` against `devices`: the layout to draw, and every problem
/// (D155). What has a problem is left out of the drawing; a device then
/// goes along the bottom, so it is never hidden.
pub fn check_layout(
    def: &LayoutDef,
    devices: &ResolvedDevices,
) -> (ResolvedLayout, Vec<LayoutProblem>) {
    let mut problems = Vec::new();
    for (name, _) in &def.systems {
        if !devices.systems.iter().any(|s| s.name == *name) {
            problems.push(LayoutProblem {
                system: Some(name.clone()),
                item: None,
                text: "the device file has no such system".to_owned(),
                name: None,
            });
        }
    }

    let mut out = ResolvedLayout::default();
    for system in &devices.systems {
        let Some((_, drawn)) = def.systems.iter().find(|(n, _)| *n == system.name) else {
            out.systems.push(plain_grid(&system.devices));
            continue;
        };
        let problem = |item: Option<LayoutItem>, name: Option<&str>, text: String| LayoutProblem {
            system: Some(system.name.clone()),
            item,
            text,
            name: name.map(str::to_owned),
        };
        let mut grid = drawn.grid;
        if grid[0] == 0 || grid[1] == 0 {
            problems.push(problem(
                None,
                None,
                "`grid` must be at least [1, 1]".to_owned(),
            ));
            grid = [grid[0].max(1), grid[1].max(1)];
        }

        let mut placed: Vec<Placement> = Vec::new();
        for (n, d) in drawn.devices.iter().enumerate() {
            let item = Some(LayoutItem::Device(n));
            // Not a problem: moving a device to another system is a change
            // to the device file alone, and must not stop the tool.
            let Some(device) = system
                .devices
                .iter()
                .copied()
                .find(|k| devices.devices[*k].name == d.name)
            else {
                out.warnings.push(format!(
                    "layout: system `{}`, device `{}`: the system has no such device; ignored",
                    system.name, d.name
                ));
                continue;
            };
            let wrong = if placed.iter().any(|p| p.device == device) {
                Some("placed twice".to_owned())
            } else if let Err(e) = inside("`at`", d.at, grid) {
                Some(e)
            } else if !matches!(d.rotate, 0 | 90 | 180 | 270) {
                Some(format!("`rotate` is {}; use 0, 90, 180, or 270", d.rotate))
            } else if let Some(e) = d.size.and_then(|s| wrong_size(s, grid)) {
                Some(e)
            } else {
                placed.iter().find(|p| p.at == d.at).map(|other| {
                    format!(
                        "`at` is the same cell as device `{}`",
                        devices.devices[other.device].name
                    )
                })
            };
            if let Some(text) = wrong {
                problems.push(problem(item, Some(&d.name), text));
                continue;
            }
            placed.push(Placement {
                device,
                at: d.at,
                rotate: d.rotate,
                value: d.value,
                size: d.size,
            });
        }

        let mut shapes = Vec::new();
        for (n, s) in drawn.shapes.iter().enumerate() {
            match shape(s, grid) {
                Ok(s) => shapes.push(s),
                Err(text) => problems.push(problem(Some(LayoutItem::Shape(n)), None, text)),
            }
        }

        // A device with no place goes in a row below the drawing, so a
        // missing entry never hides it.
        let missing: Vec<usize> = system
            .devices
            .iter()
            .copied()
            .filter(|n| !placed.iter().any(|p| p.device == *n))
            .collect();
        if !missing.is_empty() {
            let row = grid[1] + AUTO_PITCH / 2;
            for (i, device) in missing.iter().enumerate() {
                let i = u16::try_from(i).unwrap_or(u16::MAX);
                placed.push(Placement {
                    device: *device,
                    at: [AUTO_PITCH / 2 + i * AUTO_PITCH, row],
                    rotate: 0,
                    value: ValueSide::default(),
                    size: None,
                });
                // A device left out of the file, not one with a problem.
                if !drawn
                    .devices
                    .iter()
                    .any(|d| devices.devices[*device].name == d.name)
                {
                    out.warnings.push(format!(
                        "layout: device `{}` has no place in system `{}`; drawn along the bottom",
                        devices.devices[*device].full_name(),
                        system.name
                    ));
                }
            }
            let count = u16::try_from(missing.len()).unwrap_or(u16::MAX);
            grid = [grid[0].max(count * AUTO_PITCH), grid[1] + AUTO_PITCH];
        }
        out.systems.push(SystemLayout {
            grid,
            devices: placed,
            shapes,
        });
    }
    (out, problems)
}

/// Why an icon cannot be of `size` in a grid of `grid`.
fn wrong_size(size: Cell, grid: Cell) -> Option<String> {
    let fits = (1..=grid[0]).contains(&size[0]) && (1..=grid[1]).contains(&size[1]);
    (!fits).then(|| {
        format!("`size` is {size:?}; its width and height are 1 up to the grid's, {grid:?}")
    })
}

fn shape(s: &LayoutShape, grid: Cell) -> Result<Shape, String> {
    let refuse = |key: &str, given: bool, kind: &str| {
        if given {
            Err(format!("`{key}` does not apply to kind `{kind}`"))
        } else {
            Ok(())
        }
    };
    match s.kind.as_str() {
        "rect" => {
            refuse("at", s.at.is_some(), "rect")?;
            refuse("points", s.points.is_some(), "rect")?;
            let from = s.from.ok_or("a rect needs `from`")?;
            let to = s.to.ok_or("a rect needs `to`")?;
            inside("`from`", from, grid)?;
            inside("`to`", to, grid)?;
            if from[0] >= to[0] || from[1] >= to[1] {
                return Err("`to` must be below and to the right of `from`".to_owned());
            }
            Ok(Shape::Rect {
                from,
                to,
                label: s.label.clone(),
            })
        }
        "line" => {
            refuse("from", s.from.is_some(), "line")?;
            refuse("to", s.to.is_some(), "line")?;
            refuse("at", s.at.is_some(), "line")?;
            refuse("label", s.label.is_some(), "line")?;
            let points = s.points.clone().ok_or("a line needs `points`")?;
            if points.len() < 2 {
                return Err("a line needs at least two `points`".to_owned());
            }
            for point in &points {
                inside("a point", *point, grid)?;
            }
            Ok(Shape::Line { points })
        }
        "text" => {
            refuse("from", s.from.is_some(), "text")?;
            refuse("to", s.to.is_some(), "text")?;
            refuse("points", s.points.is_some(), "text")?;
            let cell = s.at.ok_or("text needs `at`")?;
            let label = s
                .label
                .clone()
                .filter(|l| !l.is_empty())
                .ok_or("text needs a `label`")?;
            inside("`at`", cell, grid)?;
            Ok(Shape::Text { at: cell, label })
        }
        other => Err(format!(
            "kind `{other}` is not \"rect\", \"line\", or \"text\""
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Catalogue, DEMO_BUS, DEMO_DEVICES, DEMO_LAYOUT, TWO_SYSTEM_DEVICES, TWO_SYSTEM_LAYOUT,
        resolve, resolve_devices,
    };

    /// The two-system fixture (the demo tool before Goal 9, D102): most of
    /// these tests are about one system's canvas beside another's.
    fn demo() -> ResolvedDevices {
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        resolve_devices("devices.toml", TWO_SYSTEM_DEVICES, &bus).unwrap()
    }

    fn problem(text: &str) -> String {
        match resolve_layout("layout.json", text, &demo()) {
            Err(Error::Layout { file, problem }) => {
                assert_eq!(file, "layout.json");
                problem
            }
            other => panic!("expected a layout error, got {other:?}"),
        }
    }

    /// A file of `systems`, a JSON object's members.
    fn file(systems: &str) -> String {
        format!("{{ \"format\": 1, \"systems\": {{ {systems} }} }}")
    }

    /// A chamber canvas with every device placed, then `devices` and
    /// `shapes` more.
    fn chamber_with(devices: &str, shapes: &str) -> String {
        file(&format!(
            "\"chamber\": {{ \"grid\": [24, 14], \"devices\": [
               {{ \"name\": \"v_rough\", \"at\": [6, 6] }},
               {{ \"name\": \"v_gate\", \"at\": [19, 6] }},
               {{ \"name\": \"g_chamber\", \"at\": [13, 11] }},
               {{ \"name\": \"tmp\", \"at\": [22, 6] }},
               {{ \"name\": \"rf\", \"at\": [13, 1] }},
               {{ \"name\": \"v_vent\", \"at\": [7, 12] }},
               {{ \"name\": \"v_fore\", \"at\": [17, 12] }},
               {{ \"name\": \"g_fore\", \"at\": [19, 12] }} {devices} ],
               \"shapes\": [ {shapes} ] }}"
        ))
    }

    fn chamber() -> String {
        chamber_with("", "")
    }

    fn with_shape(body: &str) -> String {
        chamber_with("", &format!("{{ {body} }}"))
    }

    #[test]
    fn the_demo_layout_places_every_device() {
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
        let layout = resolve_layout("layout.json", DEMO_LAYOUT, &devices).unwrap();
        assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
        // The process chamber (D102) and the load lock (D104).
        assert_eq!(layout.systems.len(), 2);
        for (system, drawn) in devices.systems.iter().zip(&layout.systems) {
            let mut placed: Vec<usize> = drawn.devices.iter().map(|p| p.device).collect();
            placed.sort_unstable();
            assert_eq!(placed, system.devices);
            assert!(!drawn.shapes.is_empty());
        }
        assert_eq!(layout.systems[0].grid, [32, 31]);
        // In file order: the argon MFC first, its reading below it; the
        // vent valve sixth, turned to its vertical line.
        let drawn = &layout.systems[0].devices;
        assert_eq!(drawn[0].value, ValueSide::Below);
        assert_eq!(drawn[1].value, ValueSide::Right, "the default");
        assert_eq!(drawn[5].rotate, 90);
    }

    #[test]
    fn a_file_is_written_back_equal_with_its_notes_and_order() {
        for text in [DEMO_LAYOUT, TWO_SYSTEM_LAYOUT] {
            let def = parse_layout(text).unwrap();
            assert_eq!(def.to_json(), text, "written as it was read");
            assert_eq!(parse_layout(&def.to_json()).unwrap(), def);
        }
        let def = parse_layout(DEMO_LAYOUT).unwrap();
        let names: Vec<&str> = def.systems.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["chamber", "loadlock"]);
        let chamber = &def.systems[0].1;
        assert_eq!(
            chamber.shapes[1].note.as_deref(),
            Some("Gas lines, from the top.")
        );
        // A size is kept, and there is none in a file without (D211).
        assert!(!DEMO_LAYOUT.contains("size"));
        let mut sized = def.clone();
        sized.systems[0].1.devices[1].size = Some([14, 3]);
        let text = sized.to_json();
        assert!(text.contains("\"size\":[14,3]"));
        assert_eq!(parse_layout(&text).unwrap(), sized);
        let drawn = check_layout(&sized, &demo_devices()).0;
        assert_eq!(drawn.systems[0].devices[1].size, Some([14, 3]));
        assert_eq!(drawn.systems[0].devices[0].size, None);
        // A note is kept and never drawn; a default is left out.
        let mut edited = def.clone();
        edited.systems[0].1.devices[1].note = Some("Argon's own valve".to_owned());
        let text = edited.to_json();
        assert!(text.contains("\"note\":\"Argon's own valve\""));
        assert!(!text.contains("\"rotate\":0"));
        assert!(!text.contains("\"value\":\"right\""));
        assert_eq!(parse_layout(&text).unwrap(), edited);
        let devices = demo_devices();
        assert_eq!(
            check_layout(&edited, &devices).0,
            check_layout(&def, &devices).0
        );
    }

    fn demo_devices() -> ResolvedDevices {
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap()
    }

    #[test]
    fn a_file_of_0_13_or_of_another_format_is_not_read() {
        let p = problem("# How it is drawn.\n[system.chamber]\ngrid = [4, 4]\n");
        assert!(p.contains("0.13") && p.contains(LAYOUT_CONVERTER), "{p}");
        let p = problem("{ \"format\": 2, \"systems\": {} }");
        assert!(p.contains("format 2"), "{p}");
        assert!(problem("{ \"systems\": {} }").contains("format"));
    }

    #[test]
    fn an_unknown_key_names_its_system_and_the_key() {
        let p = problem(&file("\"chamber\": { \"grid\": [4, 4], \"colour\": 1 }"));
        assert!(
            p.contains("system `chamber`") && p.contains("colour"),
            "{p}"
        );
        let p = problem(&chamber_with(
            ", { \"name\": \"x\", \"at\": [1, 1], \"tint\": 2 }",
            "",
        ));
        assert!(p.contains("system `chamber`") && p.contains("tint"), "{p}");
        assert!(problem("{ \"format\": 1, \"colour\": 1 }").contains("colour"));
    }

    #[test]
    fn a_reading_can_go_on_any_side() {
        for (word, side) in [
            ("right", ValueSide::Right),
            ("left", ValueSide::Left),
            ("above", ValueSide::Above),
            ("below", ValueSide::Below),
        ] {
            let text = chamber().replace(
                "\"at\": [13, 11]",
                &format!("\"at\": [13, 11], \"value\": \"{word}\""),
            );
            let layout = resolve_layout("l.json", &text, &demo()).unwrap();
            assert_eq!(layout.systems[0].devices[2].value, side);
        }
    }

    #[test]
    fn no_layout_is_a_plain_grid_of_every_device() {
        let devices = demo();
        let layout = ResolvedLayout::plain(&devices);
        for (system, drawn) in devices.systems.iter().zip(&layout.systems) {
            assert_eq!(drawn.devices.len(), system.devices.len());
            assert!(drawn.shapes.is_empty());
            for p in &drawn.devices {
                assert!(
                    p.at[0] <= drawn.grid[0] && p.at[1] <= drawn.grid[1],
                    "{p:?}"
                );
            }
        }
    }

    #[test]
    fn a_system_left_out_is_a_plain_grid() {
        let layout = resolve_layout("l.json", &chamber(), &demo()).unwrap();
        assert_eq!(layout.systems[1].devices.len(), 5);
        assert!(layout.warnings.is_empty());
    }

    #[test]
    fn a_device_with_no_place_goes_along_the_bottom_and_is_reported() {
        let text = chamber().replace("{ \"name\": \"v_gate\", \"at\": [19, 6] },", "");
        let layout = resolve_layout("l.json", &text, &demo()).unwrap();
        let drawn = &layout.systems[0];
        assert_eq!(drawn.devices.len(), 8);
        assert_eq!(drawn.grid, [24, 18]);
        assert!(drawn.devices[7].at[1] > 14, "below the drawing");
        assert_eq!(layout.warnings.len(), 1);
        assert!(layout.warnings[0].contains("chamber.v_gate"));
    }

    #[test]
    fn a_device_moved_to_another_system_keeps_the_layout_loading() {
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        // Its interlock's gauge is then in another system, so it needs
        // the gauge's full name.
        let moved = TWO_SYSTEM_DEVICES
            .replacen(
                "name = \"v_gate\"\nsystem = \"chamber\"",
                "name = \"v_gate\"\nsystem = \"gasbox\"",
                1,
            )
            .replacen(
                "device = \"g_chamber\"",
                "device = \"chamber.g_chamber\"",
                1,
            );
        let devices = resolve_devices("devices.toml", &moved, &bus).unwrap();
        let layout = resolve_layout("layout.json", TWO_SYSTEM_LAYOUT, &devices).unwrap();
        assert_eq!(layout.systems[0].devices.len(), 7);
        assert_eq!(
            layout.systems[1].devices.len(),
            6,
            "drawn in its new system"
        );
        assert_eq!(layout.warnings.len(), 2, "{:?}", layout.warnings);
        assert!(layout.warnings[0].contains("no such device"));
        assert!(layout.warnings[1].contains("gasbox.v_gate"));
    }

    #[test]
    fn bad_files_say_what_is_wrong() {
        assert!(problem(&file("\"nope\": { \"grid\": [4, 4] }")).contains("no such system"));
        assert!(problem(&file("\"chamber\": { \"grid\": [0, 4] }")).contains("`grid`"));
        assert!(problem(&file("\"chamber\": {}")).contains("grid"));
        let device = |body: &str| chamber_with(&format!(", {{ {body} }}"), "");
        assert!(problem(&device("\"name\": \"v_gate\", \"at\": [1, 1]")).contains("placed twice"));
        let bad_rotate = chamber().replace("\"at\": [6, 6]", "\"at\": [6, 6], \"rotate\": 45");
        assert!(problem(&bad_rotate).contains("`rotate`"));
        let outside = chamber().replace("\"at\": [6, 6]", "\"at\": [99, 6]");
        assert!(problem(&outside).contains("outside the grid"));
        let same = chamber().replace("\"at\": [19, 6]", "\"at\": [6, 6]");
        assert!(problem(&same).contains("same cell"));
        let bad_side = chamber().replace(
            "\"at\": [13, 11]",
            "\"at\": [13, 11], \"value\": \"middle\"",
        );
        assert!(problem(&bad_side).contains("middle"));
        for size in ["[0, 2]", "[2, 0]", "[200, 2]", "[2, 200]"] {
            let sized = format!("\"at\": [6, 6], \"size\": {size}");
            let bad = chamber().replace("\"at\": [6, 6]", &sized);
            assert!(problem(&bad).contains("`size` is"), "{size}");
        }
    }

    #[test]
    fn every_problem_is_listed_with_where_it_is() {
        let text = chamber_with(
            ", { \"name\": \"v_gate\", \"at\": [1, 1] }",
            "{ \"kind\": \"circle\" }, { \"kind\": \"line\", \"points\": [[1, 1]] }",
        )
        .replace("\"at\": [6, 6]", "\"at\": [6, 6], \"rotate\": 45");
        let def = parse_layout(&text).unwrap();
        let (layout, problems) = check_layout(&def, &demo());
        let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
        assert_eq!(
            lines,
            [
                "system `chamber`, device `v_rough`: `rotate` is 45; use 0, 90, 180, or 270",
                "system `chamber`, device `v_gate`: placed twice",
                "system `chamber`, shape 1: kind `circle` is not \"rect\", \"line\", or \"text\"",
                "system `chamber`, shape 2: a line needs at least two `points`",
            ]
        );
        assert_eq!(problems[0].item, Some(LayoutItem::Device(0)));
        assert_eq!(problems[3].item, Some(LayoutItem::Shape(1)));
        // What has a problem is left out of the drawing, and a device
        // with no good place goes along the bottom.
        let drawn = &layout.systems[0];
        assert!(drawn.shapes.is_empty());
        assert_eq!(drawn.devices.len(), 8);
        assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
    }

    #[test]
    fn bad_shapes_say_what_is_wrong() {
        for (body, says) in [
            ("\"kind\": \"circle\"", "kind `circle`"),
            ("\"kind\": \"rect\", \"to\": [2, 2]", "needs `from`"),
            ("\"kind\": \"rect\", \"from\": [1, 1]", "needs `to`"),
            (
                "\"kind\": \"rect\", \"from\": [5, 5], \"to\": [2, 2]",
                "below and to the right",
            ),
            (
                "\"kind\": \"rect\", \"from\": [1, 1], \"to\": [99, 2]",
                "outside the grid",
            ),
            (
                "\"kind\": \"rect\", \"from\": [1, 1], \"to\": [2, 2], \"at\": [1, 1]",
                "`at` does not apply",
            ),
            ("\"kind\": \"line\"", "needs `points`"),
            ("\"kind\": \"line\", \"points\": [[1, 1]]", "at least two"),
            (
                "\"kind\": \"line\", \"points\": [[1, 1], [99, 1]]",
                "outside the grid",
            ),
            (
                "\"kind\": \"line\", \"points\": [[1, 1], [2, 1]], \"label\": \"x\"",
                "`label` does not apply",
            ),
            ("\"kind\": \"text\", \"label\": \"x\"", "needs `at`"),
            ("\"kind\": \"text\", \"at\": [1, 1]", "needs a `label`"),
        ] {
            let p = problem(&with_shape(body));
            assert!(p.contains("shape 1") && p.contains(says), "{body}: {p}");
        }
    }
}
