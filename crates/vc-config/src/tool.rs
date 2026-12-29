//! A tool folder's `tool.toml`, and the tools compiled into the
//! applications (Goal 15, D157).
//!
//! A tool is a folder holding its bus file, device file, layout, run
//! screen, behaviors, and recipes. `tool.toml` names the tool and, when
//! they are not the defaults, its bus and device files. It is the
//! folder's; `behaviors/tool.json` is the behaviors of the tool as an
//! owner, a different thing.

use serde::Deserialize;

use crate::Error;

/// The format of `tool.toml` this release reads; a file of another is
/// not read.
pub const TOOL_FORMAT: u32 = 1;

/// The name of the file that makes a folder a tool folder.
pub const TOOL_FILE: &str = "tool.toml";

/// A tool folder's `tool.toml`, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDef {
    /// Lower-case letters, digits, `-`, and `_`: it names the tool's
    /// station data folders.
    pub name: String,
    /// What the window's title and the header call the tool.
    pub title: String,
    /// The bus file, relative to the tool folder. It may name a file
    /// outside it, as bench set-ups that share one bus file do (D157).
    pub bus: String,
    /// The device file, relative to the tool folder.
    pub devices: String,
    /// Further catalogue folders, relative to the tool folder, read as
    /// `--catalog` folders are, beside the shared catalogue.
    pub catalog: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTool {
    format: u32,
    name: String,
    title: String,
    #[serde(default = "default_bus")]
    bus: String,
    #[serde(default = "default_devices")]
    devices: String,
    #[serde(default)]
    catalog: Vec<String>,
}

fn default_bus() -> String {
    "bus.toml".to_owned()
}

fn default_devices() -> String {
    "devices.toml".to_owned()
}

/// Whether `name` may name a tool: lower-case letters, digits, `-`, and
/// `_`, since it names a folder.
pub fn valid_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Read and check a `tool.toml`. `file` is the name the text was loaded
/// under, for the message. An unknown key is an error naming it.
pub fn parse_tool(file: &str, text: &str) -> Result<ToolDef, Error> {
    let err = |problem: String| Error::Tool {
        file: file.to_owned(),
        problem,
    };
    let raw: RawTool = toml::from_str(text).map_err(|e| err(e.message().to_owned()))?;
    if raw.format != TOOL_FORMAT {
        return Err(err(format!(
            "format {} is not read by this release, which reads format {TOOL_FORMAT}",
            raw.format
        )));
    }
    if !valid_tool_name(&raw.name) {
        return Err(err(format!(
            "`name` is `{}`; a tool's name is lower-case letters, digits, `-`, and `_`",
            raw.name
        )));
    }
    if raw.title.trim().is_empty() {
        return Err(err("`title` is empty".to_owned()));
    }
    let relative = |key: &str, path: &str| -> Result<(), Error> {
        if path.is_empty() {
            Err(err(format!("`{key}` is empty")))
        } else if path.starts_with('/') || path.starts_with('\\') || path.contains(':') {
            Err(err(format!(
                "`{key}` is `{path}`; a path in `tool.toml` is relative to the tool folder"
            )))
        } else {
            Ok(())
        }
    };
    relative("bus", &raw.bus)?;
    relative("devices", &raw.devices)?;
    for dir in &raw.catalog {
        relative("catalog", dir)?;
    }
    Ok(ToolDef {
        name: raw.name,
        title: raw.title,
        bus: raw.bus,
        devices: raw.devices,
        catalog: raw.catalog,
    })
}

/// `folder/path`, with `.` and `..` worked out by name, never on disk:
/// `test-two-systems` and `../rie/bus.toml` give
/// `rie/bus.toml`. `None` when it climbs out of the top.
pub fn join_relative(folder: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in folder.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

/// A tool compiled into the applications, for the simulator (D157).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltInTool {
    /// Its folder under the tools directory.
    pub folder: &'static str,
}

impl BuiltInTool {
    /// Its `tool.toml`, checked.
    pub fn def(&self) -> Result<ToolDef, Error> {
        let path = format!("{}/{TOOL_FILE}", self.folder);
        let text = built_in_file(&path).ok_or_else(|| Error::Tool {
            file: path.clone(),
            problem: "not in the list of built-in files".to_owned(),
        })?;
        parse_tool(&format!("{path} (built in)"), text)
    }

    /// A file of this tool, by its path relative to the tool folder.
    pub fn file(&self, path: &str) -> Option<&'static str> {
        built_in_file(&join_relative(self.folder, path)?)
    }

    /// The files in one of its folders (`behaviors`, `recipes`), as
    /// `(file name, text)`, in the list's order.
    pub fn files_in(&self, dir: &str) -> Vec<(&'static str, &'static str)> {
        let prefix = format!("{}/{dir}/", self.folder);
        BUILT_IN_FILES
            .iter()
            .filter_map(|(path, text)| {
                let name = path.strip_prefix(&prefix)?;
                (!name.contains('/')).then_some((name, *text))
            })
            .collect()
    }
}

/// The built-in tools, one entry per folder. A test holds this list and
/// [`BUILT_IN_FILES`] to the folders in the repository.
pub const BUILT_IN_TOOLS: [BuiltInTool; 3] = [
    BuiltInTool { folder: "rie" },
    BuiltInTool {
        folder: "evaporator",
    },
    BuiltInTool {
        folder: "test-two-systems",
    },
];

/// The built-in tool whose `tool.toml` names it `name`.
pub fn built_in_tool(name: &str) -> Option<BuiltInTool> {
    BUILT_IN_TOOLS
        .into_iter()
        .find(|t| t.def().is_ok_and(|d| d.name == name))
}

/// A built-in file by its path under the tools directory.
pub fn built_in_file(path: &str) -> Option<&'static str> {
    BUILT_IN_FILES
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, text)| *text)
}

/// Every file of every built-in tool, as `(path under the tools
/// directory, text)`.
pub const BUILT_IN_FILES: [(&str, &str); 26] = [
    (
        "rie/tool.toml",
        include_str!("../../../tools/rie/tool.toml"),
    ),
    ("rie/bus.toml", crate::DEMO_BUS),
    ("rie/devices.toml", crate::DEMO_DEVICES),
    ("rie/layout.json", crate::DEMO_LAYOUT),
    ("rie/run.json", crate::DEMO_RUN_SCREEN),
    (
        "rie/trials.toml",
        include_str!("../../../tools/rie/trials.toml"),
    ),
    ("rie/behaviors/tool.json", crate::DEMO_BEHAVIORS[0].1),
    ("rie/behaviors/chamber.json", crate::DEMO_BEHAVIORS[1].1),
    ("rie/behaviors/loadlock.json", crate::DEMO_BEHAVIORS[2].1),
    ("rie/recipes/oxide_etch.json", crate::DEMO_RECIPES[0].1),
    ("rie/recipes/descum.json", crate::DEMO_RECIPES[1].1),
    ("rie/recipes/ar_points.json", crate::DEMO_RECIPES[2].1),
    ("rie/recipes/o2_points.json", crate::DEMO_RECIPES[3].1),
    (
        "evaporator/tool.toml",
        include_str!("../../../tools/evaporator/tool.toml"),
    ),
    ("evaporator/bus.toml", crate::EVAPORATOR_BUS),
    ("evaporator/devices.toml", crate::EVAPORATOR_DEVICES),
    (
        "evaporator/layout.json",
        include_str!("../../../tools/evaporator/layout.json"),
    ),
    (
        "evaporator/run.json",
        include_str!("../../../tools/evaporator/run.json"),
    ),
    (
        "evaporator/trials.toml",
        include_str!("../../../tools/evaporator/trials.toml"),
    ),
    (
        "evaporator/behaviors/chamber.json",
        crate::EVAPORATOR_BEHAVIORS[0].1,
    ),
    (
        "test-two-systems/tool.toml",
        include_str!("../../../tools/test-two-systems/tool.toml"),
    ),
    ("test-two-systems/devices.toml", crate::TWO_SYSTEM_DEVICES),
    ("test-two-systems/layout.json", crate::TWO_SYSTEM_LAYOUT),
    (
        "test-two-systems/behaviors/tool.json",
        crate::TWO_SYSTEM_BEHAVIORS[0].1,
    ),
    (
        "test-two-systems/behaviors/chamber.json",
        crate::TWO_SYSTEM_BEHAVIORS[1].1,
    ),
    (
        "test-two-systems/behaviors/gasbox.json",
        crate::TWO_SYSTEM_BEHAVIORS[2].1,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(text: &str) -> String {
        match parse_tool("tool.toml", text) {
            Err(Error::Tool { file, problem }) => {
                assert_eq!(file, "tool.toml");
                problem
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn the_defaults() {
        let def = parse_tool(
            "tool.toml",
            "format = 1\nname = \"rie\"\ntitle = \"RIE (demo)\"\n",
        )
        .unwrap();
        assert_eq!(
            def,
            ToolDef {
                name: "rie".into(),
                title: "RIE (demo)".into(),
                bus: "bus.toml".into(),
                devices: "devices.toml".into(),
                catalog: vec![],
            }
        );
    }

    #[test]
    fn every_key() {
        let def = parse_tool(
            "tool.toml",
            "format = 1\nname = \"bench-mfc\"\ntitle = \"Bench\"\n\
             bus = \"../bus.toml\"\ndevices = \"d.toml\"\ncatalog = [\"terminals\"]\n",
        )
        .unwrap();
        assert_eq!(def.bus, "../bus.toml");
        assert_eq!(def.devices, "d.toml");
        assert_eq!(def.catalog, ["terminals"]);
    }

    #[test]
    fn an_unknown_key_is_named() {
        let p = problem("format = 1\nname = \"a\"\ntitle = \"A\"\nlayout = \"x.json\"\n");
        assert!(p.contains("layout"), "{p}");
    }

    #[test]
    fn a_missing_key_is_named() {
        let p = problem("format = 1\nname = \"a\"\n");
        assert!(p.contains("title"), "{p}");
    }

    #[test]
    fn another_format_is_refused() {
        let p = problem("format = 2\nname = \"a\"\ntitle = \"A\"\n");
        assert!(p.contains("format 2"), "{p}");
    }

    #[test]
    fn a_name_that_cannot_name_a_folder_is_refused() {
        for name in ["", "RIE", "a b", "a/b", "a.b", ".."] {
            let p = problem(&format!("format = 1\nname = \"{name}\"\ntitle = \"A\"\n"));
            assert!(p.contains("`name`"), "{name}: {p}");
        }
        assert!(valid_tool_name("track-coater_2"));
    }

    #[test]
    fn an_empty_title_is_refused() {
        let p = problem("format = 1\nname = \"a\"\ntitle = \"  \"\n");
        assert!(p.contains("title"), "{p}");
    }

    #[test]
    fn a_path_is_relative() {
        for (key, value) in [
            ("bus", "/etc/bus.toml"),
            ("devices", ""),
            ("bus", "C:\\bus.toml"),
        ] {
            let p = problem(&format!(
                "format = 1\nname = \"a\"\ntitle = \"A\"\n{key} = '{value}'\n"
            ));
            assert!(p.contains(&format!("`{key}`")), "{p}");
        }
        let p = problem("format = 1\nname = \"a\"\ntitle = \"A\"\ncatalog = [\"/opt/t\"]\n");
        assert!(p.contains("`catalog`"), "{p}");
    }

    #[test]
    fn join_relative_works_by_name() {
        assert_eq!(
            join_relative("test-two-systems", "../rie/bus.toml").as_deref(),
            Some("rie/bus.toml")
        );
        assert_eq!(
            join_relative("bench/mfc", "./bus.toml").as_deref(),
            Some("bench/mfc/bus.toml")
        );
        assert_eq!(join_relative("rie", "../../x"), None);
    }
}
