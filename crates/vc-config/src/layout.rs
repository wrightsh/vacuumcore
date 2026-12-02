//! The layout file: how each system is drawn. Read by the GUI only; the
//! cyclic task never sees it.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::{Error, ResolvedDevices};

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
}

/// Which side of its icon a device's reading goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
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

/// Parse a layout file and check it against `devices`. `file` is used in
/// messages.
pub fn resolve_layout(
    file: &str,
    text: &str,
    devices: &ResolvedDevices,
) -> Result<ResolvedLayout, Error> {
    let err = |problem: String| Error::Layout {
        file: file.to_owned(),
        problem,
    };
    let raw: RawFile = toml::from_str(text).map_err(|e| err(e.to_string()))?;
    build(raw, devices).map_err(err)
}

fn inside(at: &str, what: &str, cell: Cell, grid: Cell) -> Result<(), String> {
    if cell[0] > grid[0] || cell[1] > grid[1] {
        return Err(format!(
            "{at}: {what} [{}, {}] is outside the grid [{}, {}]",
            cell[0], cell[1], grid[0], grid[1]
        ));
    }
    Ok(())
}

fn build(mut raw: RawFile, devices: &ResolvedDevices) -> Result<ResolvedLayout, String> {
    if let Some(unknown) = raw
        .system
        .keys()
        .find(|k| !devices.systems.iter().any(|s| s.name == **k))
    {
        return Err(format!(
            "system `{unknown}`: the device file has no such system"
        ));
    }

    let mut out = ResolvedLayout::default();
    for system in &devices.systems {
        let Some(mut drawn) = raw.system.remove(&system.name) else {
            out.systems.push(plain_grid(&system.devices));
            continue;
        };
        let at = format!("system `{}`", system.name);
        let grid = drawn.grid;
        if grid[0] == 0 || grid[1] == 0 {
            return Err(format!("{at}: `grid` must be at least [1, 1]"));
        }

        let mut placed: Vec<Placement> = Vec::new();
        for d in &drawn.device {
            let here = format!("{at}, device `{}`", d.name);
            // Not an error: moving a device to another system is a change
            // to the device file alone, and must not stop the tool.
            let Some(device) = system
                .devices
                .iter()
                .copied()
                .find(|n| devices.devices[*n].name == d.name)
            else {
                out.warnings.push(format!(
                    "layout: {here}: the system has no such device; ignored"
                ));
                continue;
            };
            if placed.iter().any(|p| p.device == device) {
                return Err(format!("{here}: placed twice"));
            }
            inside(&here, "`at`", d.at, grid)?;
            if !matches!(d.rotate, 0 | 90 | 180 | 270) {
                return Err(format!(
                    "{here}: `rotate` is {}; use 0, 90, 180, or 270",
                    d.rotate
                ));
            }
            if let Some(other) = placed.iter().find(|p| p.at == d.at) {
                return Err(format!(
                    "{here}: `at` is the same cell as device `{}`",
                    devices.devices[other.device].name
                ));
            }
            placed.push(Placement {
                device,
                at: d.at,
                rotate: d.rotate,
                value: d.value,
            });
        }

        let mut shapes = Vec::new();
        for (n, s) in drawn.shape.drain(..).enumerate() {
            let here = format!("{at}, shape {}", n + 1);
            shapes.push(shape(&here, s, grid)?);
        }

        // A device with no place goes in a row below the drawing, so a
        // missing entry never hides it.
        let missing: Vec<usize> = system
            .devices
            .iter()
            .copied()
            .filter(|n| !placed.iter().any(|p| p.device == *n))
            .collect();
        let mut grid = grid;
        if !missing.is_empty() {
            let row = grid[1] + AUTO_PITCH / 2;
            for (i, device) in missing.iter().enumerate() {
                let i = u16::try_from(i).unwrap_or(u16::MAX);
                placed.push(Placement {
                    device: *device,
                    at: [AUTO_PITCH / 2 + i * AUTO_PITCH, row],
                    rotate: 0,
                    value: ValueSide::default(),
                });
                out.warnings.push(format!(
                    "layout: device `{}` has no place in system `{}`; drawn along the bottom",
                    devices.devices[*device].full_name(),
                    system.name
                ));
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
    Ok(out)
}

fn shape(at: &str, s: RawShape, grid: Cell) -> Result<Shape, String> {
    let refuse = |key: &str, given: bool, kind: &str| {
        if given {
            Err(format!("{at}: `{key}` does not apply to kind `{kind}`"))
        } else {
            Ok(())
        }
    };
    match s.kind.as_str() {
        "rect" => {
            refuse("at", s.at.is_some(), "rect")?;
            refuse("points", s.points.is_some(), "rect")?;
            let from = s.from.ok_or_else(|| format!("{at}: a rect needs `from`"))?;
            let to = s.to.ok_or_else(|| format!("{at}: a rect needs `to`"))?;
            inside(at, "`from`", from, grid)?;
            inside(at, "`to`", to, grid)?;
            if from[0] >= to[0] || from[1] >= to[1] {
                return Err(format!(
                    "{at}: `to` must be below and to the right of `from`"
                ));
            }
            Ok(Shape::Rect {
                from,
                to,
                label: s.label,
            })
        }
        "line" => {
            refuse("from", s.from.is_some(), "line")?;
            refuse("to", s.to.is_some(), "line")?;
            refuse("at", s.at.is_some(), "line")?;
            refuse("label", s.label.is_some(), "line")?;
            let points = s
                .points
                .ok_or_else(|| format!("{at}: a line needs `points`"))?;
            if points.len() < 2 {
                return Err(format!("{at}: a line needs at least two `points`"));
            }
            for point in &points {
                inside(at, "a point", *point, grid)?;
            }
            Ok(Shape::Line { points })
        }
        "text" => {
            refuse("from", s.from.is_some(), "text")?;
            refuse("to", s.to.is_some(), "text")?;
            refuse("points", s.points.is_some(), "text")?;
            let cell = s.at.ok_or_else(|| format!("{at}: text needs `at`"))?;
            let label = s
                .label
                .filter(|l| !l.is_empty())
                .ok_or_else(|| format!("{at}: text needs a `label`"))?;
            inside(at, "`at`", cell, grid)?;
            Ok(Shape::Text { at: cell, label })
        }
        other => Err(format!(
            "{at}: kind `{other}` is not \"rect\", \"line\", or \"text\""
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
        match resolve_layout("layout.toml", text, &demo()) {
            Err(Error::Layout { file, problem }) => {
                assert_eq!(file, "layout.toml");
                problem
            }
            other => panic!("expected a layout error, got {other:?}"),
        }
    }

    /// A chamber canvas with every device placed, plus `extra`.
    fn chamber(extra: &str) -> String {
        format!(
            "[system.chamber]\ngrid = [24, 14]\n\
             [[system.chamber.device]]\nname = \"v_rough\"\nat = [6, 6]\n\
             [[system.chamber.device]]\nname = \"v_gate\"\nat = [19, 6]\n\
             [[system.chamber.device]]\nname = \"g_chamber\"\nat = [13, 11]\n\
             [[system.chamber.device]]\nname = \"tmp\"\nat = [22, 6]\n\
             [[system.chamber.device]]\nname = \"rf\"\nat = [13, 1]\n\
             [[system.chamber.device]]\nname = \"v_vent\"\nat = [7, 12]\n\
             [[system.chamber.device]]\nname = \"v_fore\"\nat = [17, 12]\n\
             [[system.chamber.device]]\nname = \"g_fore\"\nat = [19, 12]\n{extra}"
        )
    }

    fn with_shape(body: &str) -> String {
        chamber(&format!("[[system.chamber.shape]]\n{body}\n"))
    }

    #[test]
    fn the_demo_layout_places_every_device() {
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
        let layout = resolve_layout("layout.toml", DEMO_LAYOUT, &devices).unwrap();
        assert!(layout.warnings.is_empty(), "{:?}", layout.warnings);
        // One system (D102), with the gas lines beside the chamber.
        assert_eq!(layout.systems.len(), 1);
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
    fn a_reading_can_go_on_any_side() {
        for (word, side) in [
            ("right", ValueSide::Right),
            ("left", ValueSide::Left),
            ("above", ValueSide::Above),
            ("below", ValueSide::Below),
        ] {
            let text = chamber("").replace(
                "at = [13, 11]",
                &format!("at = [13, 11]\nvalue = \"{word}\""),
            );
            let layout = resolve_layout("l.toml", &text, &demo()).unwrap();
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
        let layout = resolve_layout("l.toml", &chamber(""), &demo()).unwrap();
        assert_eq!(layout.systems[1].devices.len(), 5);
        assert!(layout.warnings.is_empty());
    }

    #[test]
    fn a_device_with_no_place_goes_along_the_bottom_and_is_reported() {
        let text = "[system.chamber]\ngrid = [24, 14]\n\
                    [[system.chamber.device]]\nname = \"v_rough\"\nat = [6, 6]\n\
                    [[system.chamber.device]]\nname = \"g_chamber\"\nat = [13, 11]\n\
                    [[system.chamber.device]]\nname = \"tmp\"\nat = [22, 6]\n\
                    [[system.chamber.device]]\nname = \"rf\"\nat = [13, 1]\n\
                    [[system.chamber.device]]\nname = \"v_vent\"\nat = [7, 12]\n\
                    [[system.chamber.device]]\nname = \"v_fore\"\nat = [17, 12]\n\
                    [[system.chamber.device]]\nname = \"g_fore\"\nat = [19, 12]\n";
        let layout = resolve_layout("l.toml", text, &demo()).unwrap();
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
        let layout = resolve_layout("layout.toml", TWO_SYSTEM_LAYOUT, &devices).unwrap();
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
        assert!(problem("[system.nope]\ngrid = [4, 4]\n").contains("no such system"));
        assert!(problem("[system.chamber]\ngrid = [0, 4]\n").contains("`grid`"));
        assert!(problem("colour = 1\n").contains("colour"));
        assert!(problem("[system.chamber]\n").contains("grid"));
        let device = |body: &str| chamber(&format!("[[system.chamber.device]]\n{body}\n"));
        assert!(problem(&device("name = \"v_gate\"\nat = [1, 1]")).contains("placed twice"));
        let bad_rotate = chamber("").replace("at = [6, 6]", "at = [6, 6]\nrotate = 45");
        assert!(problem(&bad_rotate).contains("`rotate`"));
        let outside = chamber("").replace("at = [6, 6]", "at = [99, 6]");
        assert!(problem(&outside).contains("outside the grid"));
        let same = chamber("").replace("at = [19, 6]", "at = [6, 6]");
        assert!(problem(&same).contains("same cell"));
        let bad_side = chamber("").replace("at = [13, 11]", "at = [13, 11]\nvalue = \"middle\"");
        assert!(problem(&bad_side).contains("middle"));
    }

    #[test]
    fn bad_shapes_say_what_is_wrong() {
        for (body, says) in [
            ("kind = \"circle\"", "kind `circle`"),
            ("kind = \"rect\"\nto = [2, 2]", "needs `from`"),
            ("kind = \"rect\"\nfrom = [1, 1]", "needs `to`"),
            (
                "kind = \"rect\"\nfrom = [5, 5]\nto = [2, 2]",
                "below and to the right",
            ),
            (
                "kind = \"rect\"\nfrom = [1, 1]\nto = [99, 2]",
                "outside the grid",
            ),
            (
                "kind = \"rect\"\nfrom = [1, 1]\nto = [2, 2]\nat = [1, 1]",
                "`at` does not apply",
            ),
            ("kind = \"line\"", "needs `points`"),
            ("kind = \"line\"\npoints = [[1, 1]]", "at least two"),
            (
                "kind = \"line\"\npoints = [[1, 1], [99, 1]]",
                "outside the grid",
            ),
            (
                "kind = \"line\"\npoints = [[1, 1], [2, 1]]\nlabel = \"x\"",
                "`label` does not apply",
            ),
            ("kind = \"text\"\nlabel = \"x\"", "needs `at`"),
            ("kind = \"text\"\nat = [1, 1]", "needs a `label`"),
        ] {
            let p = problem(&with_shape(body));
            assert!(p.contains("shape 1") && p.contains(says), "{body}: {p}");
        }
    }
}
