//! The run screen file, `run.json` (Goal 10, D107): a grid and a list of
//! objects, each with a type, a place, and a size in whole cells. Read by
//! the GUI and the gateway only; the cyclic task never sees it.
//!
//! Two kinds of problem, kept apart (D107):
//!
//! - [`parse_run_screen`] refuses a file that is wrong in itself: bad
//!   JSON, an unknown key, an object outside the grid, below its type's
//!   minimum, or on another object. [`RunScreen::place_problem`] is the
//!   same placement check, for a draft (D113).
//! - [`check_run_screen`] looks the names up in the tool through a
//!   [`RunContext`]. What can change under a saved screen (a behavior,
//!   recipe, reading, or owner that has gone) marks the object, and the
//!   rest of the screen works. A button on the wrong kind of behavior is
//!   marked too, and [`ObjectProblem::refuses_save`] says a save refuses
//!   it.

use std::fmt;

use serde_json::{Map, Value};

use crate::Cell;

/// A recipe selector's list and button: at least this many cells wide.
pub const LIST_MIN: u16 = 5;
/// The asked values beside a selector's list: at least this many cells.
pub const VALUES_MIN: u16 = 8;

/// A recipe selector's rows: its list, and under it a button that
/// holds Retry above Abort (Goal 11).
pub const SELECT_ROWS: u16 = 4;

/// The grid of a new screen (D107).
pub const DEFAULT_GRID: Cell = [48, 27];

/// One run screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunScreen {
    /// `[columns, rows]`.
    pub grid: Cell,
    pub objects: Vec<RunObject>,
}

impl Default for RunScreen {
    fn default() -> Self {
        RunScreen {
            grid: DEFAULT_GRID,
            objects: Vec::new(),
        }
    }
}

/// One object on the canvas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunObject {
    /// The cell of its top left corner.
    pub at: Cell,
    /// `[width, height]` in cells.
    pub size: Cell,
    pub kind: ObjectKind,
}

/// What an object is, with its type's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    /// Starts one behavior that takes no recipe.
    Button(ButtonDef),
    /// Starts one behavior on one fixed recipe.
    RecipeButton {
        button: ButtonDef,
        recipe: String,
        asked: AskedPlace,
    },
    /// A button and a list of the behavior's recipes.
    RecipeSelect {
        button: ButtonDef,
        asked: AskedPlace,
        /// With its asked values on the object: the width, in cells, of
        /// the column of its list and button, the values having the rest.
        /// `None`: half each.
        list: Option<u16>,
    },
    /// A read-only table of readings (D112).
    Variables { rows: Vec<VariableRow> },
    /// What the tool or one system is doing (D108).
    Status { owner: String },
}

/// The five types, in the ribbon's order (D113).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectType {
    Button,
    RecipeButton,
    RecipeSelect,
    Variables,
    Status,
}

impl ObjectType {
    pub const ALL: [ObjectType; 5] = [
        ObjectType::Button,
        ObjectType::RecipeButton,
        ObjectType::RecipeSelect,
        ObjectType::Variables,
        ObjectType::Status,
    ];

    /// The name in the file.
    pub fn key(self) -> &'static str {
        match self {
            ObjectType::Button => "button",
            ObjectType::RecipeButton => "recipe_button",
            ObjectType::RecipeSelect => "recipe_select",
            ObjectType::Variables => "variables",
            ObjectType::Status => "status",
        }
    }

    /// The name a person reads: `recipe selector`, `variable table`.
    pub fn title(self) -> &'static str {
        match self {
            ObjectType::Button => "button",
            ObjectType::RecipeButton => "recipe button",
            ObjectType::RecipeSelect => "recipe selector",
            ObjectType::Variables => "variable table",
            ObjectType::Status => "status line",
        }
    }

    /// The name as a ribbon entry says it: `Recipe selector`.
    pub fn title_cap(self) -> &'static str {
        match self {
            ObjectType::Button => "Button",
            ObjectType::RecipeButton => "Recipe button",
            ObjectType::RecipeSelect => "Recipe selector",
            ObjectType::Variables => "Variables",
            ObjectType::Status => "Status",
        }
    }

    fn of_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == key)
    }

    /// The keys an object of this type may have, beside `type`, `at`,
    /// and `size`.
    fn keys(self) -> &'static [&'static str] {
        match self {
            ObjectType::Button => &BUTTON_KEYS,
            ObjectType::RecipeButton => &RECIPE_BUTTON_KEYS,
            ObjectType::RecipeSelect => &RECIPE_SELECT_KEYS,
            ObjectType::Variables => &["rows"],
            ObjectType::Status => &["owner"],
        }
    }
}

const BUTTON_KEYS: [&str; 5] = [
    "behavior",
    "text",
    "confirm",
    "confirm_abort",
    "confirm_retry",
];
const RECIPE_BUTTON_KEYS: [&str; 7] = [
    "behavior",
    "recipe",
    "text",
    "confirm",
    "confirm_abort",
    "confirm_retry",
    "asked",
];
const RECIPE_SELECT_KEYS: [&str; 7] = [
    "behavior",
    "text",
    "confirm",
    "confirm_abort",
    "confirm_retry",
    "asked",
    "list",
];

/// What the three buttons share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonDef {
    /// `owner.behavior`: `tool.prepare`, `chamber.vent`.
    pub behavior: String,
    /// The Admin's text. `None`: the behavior's title, or its name.
    pub text: Option<String>,
    /// The start asks "Start …?" first (D108).
    pub confirm: bool,
    /// An abort asks "Abort …?" first (Goal 11).
    pub confirm_abort: bool,
    /// A retry asks "Retry …?" first (Goal 11).
    pub confirm_retry: bool,
}

/// Where a recipe's asked values are given (D111).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AskedPlace {
    /// A window that opens at the start.
    #[default]
    Prompt,
    /// A table on the object, under the button.
    Table,
}

/// One row of a variable table. At least one of the two readings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariableRow {
    pub name: String,
    /// `system.device.reading`.
    pub setpoint: Option<String>,
    pub readback: Option<String>,
}

impl ObjectKind {
    pub fn object_type(&self) -> ObjectType {
        match self {
            ObjectKind::Button(_) => ObjectType::Button,
            ObjectKind::RecipeButton { .. } => ObjectType::RecipeButton,
            ObjectKind::RecipeSelect { .. } => ObjectType::RecipeSelect,
            ObjectKind::Variables { .. } => ObjectType::Variables,
            ObjectKind::Status { .. } => ObjectType::Status,
        }
    }

    /// The button part of the three buttons.
    pub fn button(&self) -> Option<&ButtonDef> {
        match self {
            ObjectKind::Button(b)
            | ObjectKind::RecipeButton { button: b, .. }
            | ObjectKind::RecipeSelect { button: b, .. } => Some(b),
            _ => None,
        }
    }

    /// Where asked values are given, for the two recipe types.
    pub fn asked(&self) -> Option<AskedPlace> {
        match self {
            ObjectKind::RecipeButton { asked, .. } | ObjectKind::RecipeSelect { asked, .. } => {
                Some(*asked)
            }
            _ => None,
        }
    }

    /// The smallest size, in cells (goal 10, "The canvas and its grid"):
    /// a button 3 × 2, so Retry and Abort stack in it while its behavior
    /// is held (Goal 11, step 11.10; was 3 × 1), a status line 8 × 1, a
    /// selector 5 × 4 (its list above its button, which stacks the same
    /// way; was 5 × 2), a table 9 wide and a row of cells per row plus the
    /// heading. Asked values on a recipe button need 8 wide and two more
    /// rows under it, for a row of the table and its heading; on a
    /// selector they are beside the list and the button, as wide as the
    /// list, so 16 × 4 (D111).
    pub fn minimum(&self) -> Cell {
        let base = match self {
            ObjectKind::Button(_) | ObjectKind::RecipeButton { .. } => [3, 2],
            ObjectKind::RecipeSelect { .. } => [LIST_MIN, SELECT_ROWS],
            ObjectKind::Status { .. } => [8, 1],
            ObjectKind::Variables { rows } => [
                9,
                u16::try_from(rows.len())
                    .unwrap_or(u16::MAX)
                    .saturating_add(1),
            ],
        };
        match (self, self.asked()) {
            (ObjectKind::RecipeSelect { list, .. }, Some(AskedPlace::Table)) => [
                list.map_or(2 * VALUES_MIN, |l| l.saturating_add(VALUES_MIN))
                    .max(2 * VALUES_MIN),
                SELECT_ROWS,
            ],
            (_, Some(AskedPlace::Table)) => [base[0].max(8), base[1] + 2],
            _ => base,
        }
    }
}

/// What is wrong with a run screen, and where: the object (from 0) when
/// it is in one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunProblem {
    pub object: Option<(usize, ObjectType)>,
    pub text: String,
}

impl fmt::Display for RunProblem {
    /// `object 3 (button): overlaps object 1 (status line)`, counting from 1.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((n, t)) = self.object {
            write!(f, "object {} ({}): ", n + 1, t.key())?;
        }
        f.write_str(&self.text)
    }
}

fn problem(text: impl Into<String>) -> RunProblem {
    RunProblem {
        object: None,
        text: text.into(),
    }
}

impl RunScreen {
    /// Why object `index` (or a new one, `None`) of kind `kind` may not
    /// be at `at` with `size`, or `None` if it may: the check a file, a
    /// drop, and a typed number share (D113). Nothing is clamped.
    pub fn place_problem(
        &self,
        index: Option<usize>,
        kind: &ObjectKind,
        at: Cell,
        size: Cell,
    ) -> Option<String> {
        let min = kind.minimum();
        // A selector's split: say what it is that does not fit.
        if let ObjectKind::RecipeSelect {
            asked: AskedPlace::Table,
            list: Some(list),
            ..
        } = kind
            && size[0] < list.saturating_add(VALUES_MIN)
            && size[1] >= min[1]
        {
            return Some(format!(
                "the asked values need {VALUES_MIN} cells beside a list of {list}"
            ));
        }
        if size[0] < min[0] || size[1] < min[1] {
            return Some(format!(
                "smaller than a {}'s {} × {} cells",
                kind.object_type().title(),
                min[0],
                min[1]
            ));
        }
        let end = [
            u32::from(at[0]) + u32::from(size[0]),
            u32::from(at[1]) + u32::from(size[1]),
        ];
        if end[0] > u32::from(self.grid[0]) || end[1] > u32::from(self.grid[1]) {
            return Some(format!(
                "outside the grid of {} × {} cells",
                self.grid[0], self.grid[1]
            ));
        }
        self.objects
            .iter()
            .enumerate()
            .filter(|(n, _)| Some(*n) != index)
            .find(|(_, o)| overlap(at, size, o.at, o.size))
            .map(|(n, o)| {
                format!(
                    "overlaps object {} ({})",
                    n + 1,
                    o.kind.object_type().title()
                )
            })
    }

    /// Every placement problem, one per object at most, and a grid of
    /// no cells.
    pub fn placement_problems(&self) -> Vec<RunProblem> {
        if self.grid[0] == 0 || self.grid[1] == 0 {
            return vec![problem("`grid` must be at least 1 × 1")];
        }
        self.objects
            .iter()
            .enumerate()
            .filter_map(|(n, o)| {
                // Each overlap once: only against the objects before.
                let before = RunScreen {
                    grid: self.grid,
                    objects: self.objects[..n].to_vec(),
                };
                before
                    .place_problem(None, &o.kind, o.at, o.size)
                    .map(|text| RunProblem {
                        object: Some((n, o.kind.object_type())),
                        text,
                    })
            })
            .collect()
    }

    /// The file as it is written to disk: `grid`, then one object per
    /// line, its keys in a fixed order. Defaults are left out, so the
    /// file keeps nothing the Admin did not choose (D113).
    pub fn to_json(&self) -> String {
        let text = |s: &str| Value::from(s).to_string();
        let cell = |c: Cell| format!("[{}, {}]", c[0], c[1]);
        let mut out = format!("{{ \"grid\": {},\n  \"objects\": [", cell(self.grid));
        for (n, o) in self.objects.iter().enumerate() {
            let sep = if n == 0 { "" } else { "," };
            let t = o.kind.object_type();
            let mut fields = format!(
                "\"type\": {}, \"at\": {}, \"size\": {}",
                text(t.key()),
                cell(o.at),
                cell(o.size)
            );
            if let Some(b) = o.kind.button() {
                fields.push_str(&format!(", \"behavior\": {}", text(&b.behavior)));
            }
            if let ObjectKind::RecipeButton { recipe, .. } = &o.kind {
                fields.push_str(&format!(", \"recipe\": {}", text(recipe)));
            }
            if let Some(b) = o.kind.button() {
                if let Some(t) = &b.text {
                    fields.push_str(&format!(", \"text\": {}", text(t)));
                }
                for (on, key) in [
                    (b.confirm, "confirm"),
                    (b.confirm_abort, "confirm_abort"),
                    (b.confirm_retry, "confirm_retry"),
                ] {
                    if on {
                        fields.push_str(&format!(", \"{key}\": true"));
                    }
                }
            }
            if o.kind.asked() == Some(AskedPlace::Table) {
                fields.push_str(", \"asked\": \"table\"");
            }
            if let ObjectKind::RecipeSelect {
                list: Some(list), ..
            } = &o.kind
            {
                fields.push_str(&format!(", \"list\": {list}"));
            }
            match &o.kind {
                ObjectKind::Variables { rows } => {
                    let rows = rows
                        .iter()
                        .map(|r| {
                            let mut row = format!("\"name\": {}", text(&r.name));
                            if let Some(s) = &r.setpoint {
                                row.push_str(&format!(", \"setpoint\": {}", text(s)));
                            }
                            if let Some(s) = &r.readback {
                                row.push_str(&format!(", \"readback\": {}", text(s)));
                            }
                            format!("\n        {{ {row} }}")
                        })
                        .collect::<Vec<_>>()
                        .join(",");
                    fields.push_str(&format!(",\n      \"rows\": [{rows} ]"));
                }
                ObjectKind::Status { owner } => {
                    fields.push_str(&format!(", \"owner\": {}", text(owner)));
                }
                _ => {}
            }
            out.push_str(&format!("{sep}\n    {{ {fields} }}"));
        }
        out.push_str(" ] }\n");
        out
    }
}

/// Two rectangles share a cell.
fn overlap(a: Cell, a_size: Cell, b: Cell, b_size: Cell) -> bool {
    let apart = |a: u16, a_len: u16, b: u16, b_len: u16| {
        u32::from(a) + u32::from(a_len) <= u32::from(b)
            || u32::from(b) + u32::from(b_len) <= u32::from(a)
    };
    !(apart(a[0], a_size[0], b[0], b_size[0]) || apart(a[1], a_size[1], b[1], b_size[1]))
}

/// Read a run screen file and check its placement. Refuses a wrong type,
/// an unknown key, and every placement problem; names are not looked up
/// here (see [`check_run_screen`]). The first problem is returned.
pub fn parse_run_screen(text: &str) -> Result<RunScreen, RunProblem> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| problem(format!("not valid JSON: {e}")))?;
    let Value::Object(map) = value else {
        return Err(problem("must be an object, `{ … }`"));
    };
    if let Some(key) = map
        .keys()
        .find(|k| !["grid", "objects"].contains(&k.as_str()))
    {
        return Err(problem(format!("`{key}`: unknown key")));
    }
    let grid = match map.get("grid") {
        Some(v) => cell_of(v).ok_or_else(|| problem("`grid` must be `[columns, rows]`"))?,
        None => return Err(problem("`grid` is missing; give `[columns, rows]`")),
    };
    let objects = match map.get("objects") {
        None => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .enumerate()
            .map(|(n, item)| object_of(n, item))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(problem("`objects` must be a list, `[ … ]`")),
    };
    let screen = RunScreen { grid, objects };
    match screen.placement_problems().into_iter().next() {
        Some(p) => Err(p),
        None => Ok(screen),
    }
}

/// `[a, b]` of two whole numbers that fit a cell.
fn cell_of(value: &Value) -> Option<Cell> {
    let Value::Array(items) = value else {
        return None;
    };
    let [a, b] = items.as_slice() else {
        return None;
    };
    let n = |v: &Value| v.as_u64().and_then(|n| u16::try_from(n).ok());
    Some([n(a)?, n(b)?])
}

fn object_of(n: usize, item: &Value) -> Result<RunObject, RunProblem> {
    let Value::Object(map) = item else {
        return Err(problem(format!(
            "object {}: must be an object, `{{ … }}`",
            n + 1
        )));
    };
    let t = match map.get("type") {
        Some(Value::String(s)) => ObjectType::of_key(s).ok_or_else(|| {
            problem(format!(
                "object {}: `type` \"{s}\" is not one of button, recipe_button, \
                 recipe_select, variables, status",
                n + 1
            ))
        })?,
        Some(_) => {
            return Err(problem(format!(
                "object {}: `type` must be text in quotes",
                n + 1
            )));
        }
        None => return Err(problem(format!("object {}: `type` is missing", n + 1))),
    };
    let at_object = |text: String| RunProblem {
        object: Some((n, t)),
        text,
    };
    if let Some(key) = map
        .keys()
        .find(|k| !["type", "at", "size"].contains(&k.as_str()) && !t.keys().contains(&k.as_str()))
    {
        return Err(at_object(format!(
            "`{key}`: unknown key for a {}",
            t.title()
        )));
    }
    let cell = |key: &str, what: &str| match map.get(key) {
        Some(v) => cell_of(v).ok_or_else(|| at_object(format!("`{key}` must be `[{what}]`"))),
        None => Err(at_object(format!("`{key}` is missing"))),
    };
    let at = cell("at", "column, row")?;
    let size = cell("size", "width, height")?;
    let text_key = |key: &str| -> Result<Option<String>, RunProblem> {
        match map.get(key) {
            None => Ok(None),
            Some(Value::String(s)) if !s.trim().is_empty() => Ok(Some(s.clone())),
            Some(Value::String(_)) => Err(at_object(format!("`{key}` is empty"))),
            Some(_) => Err(at_object(format!("`{key}` must be text in quotes"))),
        }
    };
    let required = |key: &str, hint: &str| -> Result<String, RunProblem> {
        text_key(key)?.ok_or_else(|| at_object(format!("`{key}` is missing; {hint}")))
    };
    let dotted = |key: &str, value: String, parts: usize, hint: &str| {
        if value.split('.').count() == parts && value.split('.').all(|p| !p.is_empty()) {
            Ok(value)
        } else {
            Err(at_object(format!("`{key}` \"{value}\" must be {hint}")))
        }
    };
    let button = || -> Result<ButtonDef, RunProblem> {
        let behavior = required("behavior", "name one, such as \"tool.prepare\"")?;
        let behavior = dotted(
            "behavior",
            behavior,
            2,
            "`owner.behavior`, such as \"tool.prepare\"",
        )?;
        let flag = |key: &str| match map.get(key) {
            None => Ok(false),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(at_object(format!("`{key}` must be true or false"))),
        };
        Ok(ButtonDef {
            behavior,
            text: text_key("text")?,
            confirm: flag("confirm")?,
            confirm_abort: flag("confirm_abort")?,
            confirm_retry: flag("confirm_retry")?,
        })
    };
    let asked = || match map.get("asked") {
        None => Ok(AskedPlace::Prompt),
        Some(Value::String(s)) if s == "prompt" => Ok(AskedPlace::Prompt),
        Some(Value::String(s)) if s == "table" => Ok(AskedPlace::Table),
        Some(_) => Err(at_object("`asked` must be \"prompt\" or \"table\"".into())),
    };
    let kind = match t {
        ObjectType::Button => ObjectKind::Button(button()?),
        ObjectType::RecipeButton => ObjectKind::RecipeButton {
            button: button()?,
            recipe: required("recipe", "name the recipe it starts")?,
            asked: asked()?,
        },
        ObjectType::RecipeSelect => {
            let asked = asked()?;
            let list =
                match map.get("list") {
                    None => None,
                    Some(v) => Some(v.as_u64().and_then(|n| u16::try_from(n).ok()).ok_or_else(
                        || at_object("`list` must be a whole number of cells".into()),
                    )?),
                };
            if let Some(l) = list {
                if asked != AskedPlace::Table {
                    return Err(at_object(
                        "`list` goes with `\"asked\": \"table\"`: it is the list's share beside the values".into(),
                    ));
                }
                if l < LIST_MIN {
                    return Err(at_object(format!(
                        "`list` must be at least {LIST_MIN} cells"
                    )));
                }
            }
            ObjectKind::RecipeSelect {
                button: button()?,
                asked,
                list,
            }
        }
        ObjectType::Variables => {
            let Some(Value::Array(items)) = map.get("rows") else {
                return Err(at_object(
                    "`rows` must be a list of rows, `[ { \"name\": … } ]`".into(),
                ));
            };
            if items.is_empty() {
                return Err(at_object("`rows` is empty; a table has a row".into()));
            }
            let rows = items
                .iter()
                .enumerate()
                .map(|(r, item)| row_of(item).map_err(|e| at_object(format!("row {}: {e}", r + 1))))
                .collect::<Result<_, _>>()?;
            ObjectKind::Variables { rows }
        }
        ObjectType::Status => ObjectKind::Status {
            owner: required("owner", "give \"tool\" or a system's name")?,
        },
    };
    Ok(RunObject { at, size, kind })
}

fn row_of(item: &Value) -> Result<VariableRow, String> {
    let Value::Object(map): &Value = item else {
        return Err("must be an object, `{ … }`".into());
    };
    if let Some(key) = map
        .keys()
        .find(|k| !["name", "setpoint", "readback"].contains(&k.as_str()))
    {
        return Err(format!("`{key}`: unknown key"));
    }
    let text = |map: &Map<String, Value>, key: &str| match map.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("`{key}` must be text in quotes")),
    };
    let name = text(map, "name")?.ok_or("`name` is missing")?;
    let reading = |key: &str| -> Result<Option<String>, String> {
        match text(map, key)? {
            Some(r) if r.split('.').count() != 3 || r.split('.').any(str::is_empty) => {
                Err(format!("`{key}` \"{r}\" must be `system.device.reading`"))
            }
            r => Ok(r),
        }
    };
    let setpoint = reading("setpoint")?;
    let readback = reading("readback")?;
    if setpoint.is_none() && readback.is_none() {
        return Err("give a `setpoint`, a `readback`, or both".into());
    }
    Ok(VariableRow {
        name,
        setpoint,
        readback,
    })
}

/// What a check of the names needs from the tool. The gateway answers
/// from its behaviors, recipes, and device readings; the run screen code
/// names no device kind (D112).
pub trait RunContext {
    /// `Some(takes_recipe)` for a behavior `owner.behavior` the tool has.
    fn behavior(&self, behavior: &str) -> Option<bool>;
    /// Why `recipe` cannot be started from `behavior`: it is gone, it is
    /// invalid (with its problems), or it is for another behavior.
    fn recipe_problem(&self, behavior: &str, recipe: &str) -> Option<String>;
    /// The tool has reading `system.device.reading`.
    fn has_reading(&self, reading: &str) -> bool;
    /// `tool`, or a system that has a state.
    fn has_owner(&self, owner: &str) -> bool;
}

/// A problem with one object's names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectProblem {
    /// From 0.
    pub object: usize,
    pub text: String,
    /// A save refuses it: a button on a behavior that takes a recipe, or
    /// a recipe type on one that takes none. Everything else can change
    /// under a saved screen, so it marks the object and is saved as it is.
    pub refuses_save: bool,
}

/// Every object whose names do not match the tool, at most one problem
/// per object. Never stops a load (D107).
pub fn check_run_screen(screen: &RunScreen, tool: &dyn RunContext) -> Vec<ObjectProblem> {
    screen
        .objects
        .iter()
        .enumerate()
        .filter_map(|(n, o)| {
            object_problem(&o.kind, tool).map(|(text, refuses_save)| ObjectProblem {
                object: n,
                text,
                refuses_save,
            })
        })
        .collect()
}

fn object_problem(kind: &ObjectKind, tool: &dyn RunContext) -> Option<(String, bool)> {
    if let Some(b) = kind.button() {
        let Some(takes_recipe) = tool.behavior(&b.behavior) else {
            return Some((format!("there is no behavior `{}`", b.behavior), false));
        };
        let wants_recipe = kind.object_type() != ObjectType::Button;
        if takes_recipe && !wants_recipe {
            return Some((
                format!(
                    "`{}` runs a recipe; use a recipe button or a recipe selector",
                    b.behavior
                ),
                true,
            ));
        }
        if !takes_recipe && wants_recipe {
            return Some((format!("`{}` takes no recipe", b.behavior), true));
        }
    }
    match kind {
        ObjectKind::RecipeButton { button, recipe, .. } => tool
            .recipe_problem(&button.behavior, recipe)
            .map(|p| (p, false)),
        ObjectKind::Variables { rows } => rows.iter().enumerate().find_map(|(r, row)| {
            [&row.setpoint, &row.readback]
                .into_iter()
                .flatten()
                .find(|reading| !tool.has_reading(reading))
                .map(|reading| {
                    (
                        format!(
                            "row {} ({}): there is no reading `{reading}`",
                            r + 1,
                            row.name
                        ),
                        false,
                    )
                })
        }),
        ObjectKind::Status { owner } => {
            (!tool.has_owner(owner)).then(|| (format!("there is no system `{owner}`"), false))
        }
        _ => None,
    }
}
