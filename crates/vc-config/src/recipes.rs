//! Recipe files (Goal 9, D99): one JSON file per recipe, of values for one
//! behavior's shape.
//!
//! A file goes through three stages. [`parse_recipe`] reads the JSON into
//! a [`RecipeDef`], refusing wrong types and unknown keys. [`check_recipe`]
//! checks it against the behavior it is `for`: every parameter of the
//! shape and nothing else, each value of its type and within its
//! effective range (D96), and the number of steps. A recipe that fails is
//! invalid, with every problem named by step and parameter; it is listed,
//! and it cannot be started. [`CheckedRecipe::table`] compiles a valid one
//! to the table the cyclic task reads.
//!
//! A recipe's limits are process correctness, not a safety function: the
//! devices and their interlocks still check every command.

use std::fmt;

use serde_json::{Map, Value};
use vc_api::behavior::{BehaviorId, MAX_STEPS, Owner, RecipeKey, RecipeTable};

use crate::ResolvedBehaviors;
use crate::behaviors::{ParamKind, ParamScope, ResolvedParam, ResolvedShape, valid_name};

/// One value in a recipe as written.
#[derive(Clone, Debug, PartialEq)]
pub enum RecipeCell {
    /// A `float` or a `time` (seconds).
    Number(f64),
    /// A `choice`'s option.
    Name(String),
    /// Asked for when a run starts, with what it runs with until the Run
    /// tab asks (D100): `{ "ask": true, "default": v }`.
    Ask(Box<RecipeCell>),
}

impl RecipeCell {
    /// The value it runs with: its own, or its default.
    pub fn value(&self) -> &RecipeCell {
        match self {
            RecipeCell::Ask(default) => default,
            other => other,
        }
    }

    pub fn is_ask(&self) -> bool {
        matches!(self, RecipeCell::Ask(_))
    }

    fn json(&self) -> Value {
        match self {
            RecipeCell::Number(v) => Value::from(*v),
            RecipeCell::Name(n) => Value::from(n.as_str()),
            RecipeCell::Ask(default) => {
                let mut map = Map::new();
                map.insert("ask".into(), Value::Bool(true));
                map.insert("default".into(), default.json());
                Value::Object(map)
            }
        }
    }
}

impl fmt::Display for RecipeCell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecipeCell::Number(v) => write!(f, "{v}"),
            RecipeCell::Name(n) => f.write_str(n),
            RecipeCell::Ask(default) => write!(f, "{default} (ask)"),
        }
    }
}

/// One step as written: its name, and a value per step parameter, in
/// file order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepDef {
    pub name: String,
    pub cells: Vec<(String, RecipeCell)>,
}

impl StepDef {
    pub fn cell(&self, param: &str) -> Option<&RecipeCell> {
        self.cells.iter().find(|(p, _)| p == param).map(|(_, c)| c)
    }
}

/// A recipe file as written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecipeDef {
    /// The behavior it is written for: `<system>.<behavior>`.
    pub behavior: String,
    pub title: Option<String>,
    pub note: Option<String>,
    /// A value per run parameter, in file order.
    pub run: Vec<(String, RecipeCell)>,
    pub steps: Vec<StepDef>,
}

impl RecipeDef {
    pub fn run_cell(&self, param: &str) -> Option<&RecipeCell> {
        self.run.iter().find(|(p, _)| p == param).map(|(_, c)| c)
    }

    /// The file as it is written to disk, keys in the order they are
    /// kept, so a saved file reads as it was typed: `for`, `title`,
    /// `note`, `run`, then `steps`, each step its `name` first.
    pub fn to_json(&self) -> String {
        let text = |s: &str| Value::from(s).to_string();
        let cells = |cells: &[(String, RecipeCell)]| -> String {
            cells
                .iter()
                .map(|(p, c)| format!("{}: {}", text(p), c.json()))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut out = format!("{{ \"for\": {}", text(&self.behavior));
        if let Some(title) = &self.title {
            out.push_str(&format!(",\n  \"title\": {}", text(title)));
        }
        if let Some(note) = &self.note {
            out.push_str(&format!(",\n  \"note\": {}", text(note)));
        }
        out.push_str(&format!(",\n  \"run\": {{ {} }}", cells(&self.run)));
        out.push_str(",\n  \"steps\": [");
        for (n, step) in self.steps.iter().enumerate() {
            let sep = if n == 0 { "" } else { "," };
            let mut fields = format!("\"name\": {}", text(&step.name));
            if !step.cells.is_empty() {
                fields.push_str(&format!(", {}", cells(&step.cells)));
            }
            out.push_str(&format!("{sep}\n    {{ {fields} }}"));
        }
        out.push_str(" ] }\n");
        out
    }
}

/// What is wrong with a recipe, and where: the step (from 1, with its
/// name) and the parameter, when it is in one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipeProblem {
    pub step: Option<(usize, String)>,
    pub param: Option<String>,
    pub text: String,
}

impl fmt::Display for RecipeProblem {
    /// `step 2 (Etch): rf_power 800 W is above 600 W`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((n, name)) = &self.step {
            if name.is_empty() {
                write!(f, "step {n}: ")?;
            } else {
                write!(f, "step {n} ({name}): ")?;
            }
        }
        match &self.param {
            Some(param) => write!(f, "{param} {}", self.text),
            None => f.write_str(&self.text),
        }
    }
}

/// Every problem of a recipe, as one line: `; ` between them.
pub fn problems_text(problems: &[RecipeProblem]) -> String {
    problems
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

fn problem(text: impl Into<String>) -> RecipeProblem {
    RecipeProblem {
        step: None,
        param: None,
        text: text.into(),
    }
}

/// Read a recipe file's JSON. Refuses a wrong type and an unknown key;
/// names are not looked up here.
pub fn parse_recipe(text: &str) -> Result<RecipeDef, RecipeProblem> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| problem(format!("not valid JSON: {e}")))?;
    let Value::Object(map) = value else {
        return Err(problem("must be an object, `{ … }`"));
    };
    if let Some(key) = map
        .keys()
        .find(|k| !["for", "title", "note", "run", "steps"].contains(&k.as_str()))
    {
        return Err(problem(format!("`{key}`: unknown key")));
    }
    let string = |key: &str| match map.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(problem(format!("`{key}` must be text in quotes"))),
    };
    let behavior = string("for")?.ok_or_else(|| {
        problem("`for` is missing; name the behavior, such as \"chamber.process\"")
    })?;
    let run = match map.get("run") {
        None => Vec::new(),
        Some(Value::Object(cells)) => cells_of(cells, None)?,
        Some(_) => return Err(problem("`run` must be an object, `{ … }`")),
    };
    let mut steps = Vec::new();
    match map.get("steps") {
        None => {}
        Some(Value::Array(items)) => {
            for (n, item) in items.iter().enumerate() {
                let at = |text: String| RecipeProblem {
                    step: Some((n + 1, String::new())),
                    param: None,
                    text,
                };
                let Value::Object(cells) = item else {
                    return Err(at("must be an object, `{ … }`".into()));
                };
                let name = match cells.get("name") {
                    Some(Value::String(s)) if !s.trim().is_empty() => s.clone(),
                    Some(Value::String(_)) => return Err(at("`name` is empty".into())),
                    Some(_) => return Err(at("`name` must be text in quotes".into())),
                    None => return Err(at("`name` is missing; a step has a name".into())),
                };
                steps.push(StepDef {
                    cells: cells_of(cells, Some((n + 1, name.clone())))?,
                    name,
                });
            }
        }
        Some(_) => return Err(problem("`steps` must be a list, `[ … ]`")),
    }
    Ok(RecipeDef {
        behavior,
        title: string("title")?,
        note: string("note")?,
        run,
        steps,
    })
}

/// The cells of `run` or of a step (`step`), in file order; a step's
/// `name` is not one.
fn cells_of(
    map: &Map<String, Value>,
    step: Option<(usize, String)>,
) -> Result<Vec<(String, RecipeCell)>, RecipeProblem> {
    let bad = |param: &str, text: &str| RecipeProblem {
        step: step.clone(),
        param: Some(param.to_owned()),
        text: text.to_owned(),
    };
    let plain = |param: &str, v: &Value| match v {
        Value::String(s) => Ok(RecipeCell::Name(s.clone())),
        v => v
            .as_f64()
            .map(RecipeCell::Number)
            .ok_or_else(|| bad(param, "must be a number, or an option's name in quotes")),
    };
    let mut out = Vec::new();
    for (param, value) in map {
        if step.is_some() && param == "name" {
            continue;
        }
        let cell = match value {
            Value::Object(ask) => {
                if let Some(key) = ask
                    .keys()
                    .find(|k| !["ask", "default"].contains(&k.as_str()))
                {
                    return Err(bad(param, &format!("`{key}`: unknown key")));
                }
                if ask.get("ask") != Some(&Value::Bool(true)) {
                    return Err(bad(param, "`ask` must be true, or the value given plainly"));
                }
                let default = ask
                    .get("default")
                    .ok_or_else(|| bad(param, "`default` is missing; an asked value needs one"))?;
                RecipeCell::Ask(Box::new(plain(param, default)?))
            }
            v => plain(param, v)?,
        };
        out.push((param.clone(), cell));
    }
    Ok(out)
}

/// A value an "ask at run" cell runs with (D100): its step (from 1) for a
/// step parameter, the parameter, and the default.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub step: Option<usize>,
    pub param: String,
    pub value: RecipeCell,
}

/// `def` as a run given `given` will use it (Goal 10, D111): each
/// given value takes the place of its asked cell's default, and the cell
/// stays asked, so [`check_recipe`] checks it against the range and the
/// compiled table and [`CheckedRecipe::asked`] carry it. A given value
/// for a cell that is not asked is refused, naming the step and
/// parameter; nothing is filled in.
pub fn with_asked(def: &RecipeDef, given: &[Asked]) -> Result<RecipeDef, RecipeProblem> {
    let mut out = def.clone();
    for g in given {
        let at = |text: &str| RecipeProblem {
            step: g.step.map(|n| {
                (
                    n,
                    def.steps
                        .get(n.wrapping_sub(1))
                        .map_or(String::new(), |s| s.name.clone()),
                )
            }),
            param: Some(g.param.clone()),
            text: text.to_owned(),
        };
        if g.value.is_ask() {
            return Err(at("must be given plainly"));
        }
        let cells = match g.step {
            None => &mut out.run,
            Some(n) => match n.checked_sub(1).and_then(|i| out.steps.get_mut(i)) {
                Some(step) => &mut step.cells,
                None => return Err(at("is in no step of the recipe")),
            },
        };
        match cells.iter_mut().find(|(p, _)| *p == g.param) {
            Some((_, cell)) if cell.is_ask() => {
                *cell = RecipeCell::Ask(Box::new(g.value.clone()));
            }
            Some(_) => return Err(at("is not asked at run")),
            None => return Err(at("is not in the recipe")),
        }
    }
    Ok(out)
}

/// A valid recipe, with what it compiles to.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedRecipe {
    /// The system's place in the device file, and the behavior's in its
    /// owner's list.
    pub system: u16,
    pub behavior: BehaviorId,
    /// A value per run parameter, then per step a value per step
    /// parameter, in the shape's order, as the table holds them: a time
    /// in milliseconds, a choice as its option's place.
    pub run: Vec<f64>,
    pub steps: Vec<Vec<f64>>,
    /// The cells marked "ask at run", which run with their default.
    pub asked: Vec<Asked>,
}

impl CheckedRecipe {
    /// The table for the cyclic task, under `key`. `None` only if the
    /// fixed numbers were broken, which the check does not allow.
    pub fn table(&self, key: RecipeKey) -> Option<Box<RecipeTable>> {
        RecipeTable::new(key, self.behavior, &self.run, &self.steps)
    }
}

/// The behavior `name` (`<system>.<behavior>`) names, if it takes a
/// recipe: its system's place, its place, and its shape.
pub fn recipe_behavior<'a>(
    behaviors: &'a ResolvedBehaviors,
    name: &str,
) -> Option<(u16, BehaviorId, &'a ResolvedShape)> {
    let (system, behavior) = name.split_once('.')?;
    let owner = behaviors.owner(system)?;
    let Owner::System(n) = owner.owner else {
        return None;
    };
    let id = owner.behavior(behavior)?;
    let shape = owner.behaviors[usize::from(id.0)].recipe.as_ref()?;
    Some((n, id, shape))
}

/// Check `def` against the behavior it is for. Every problem is listed.
pub fn check_recipe(
    def: &RecipeDef,
    behaviors: &ResolvedBehaviors,
) -> Result<CheckedRecipe, Vec<RecipeProblem>> {
    let Some((system, behavior, shape)) = recipe_behavior(behaviors, &def.behavior) else {
        return Err(vec![problem(format!(
            "`for`: there is no behavior `{}` that takes a recipe",
            def.behavior
        ))]);
    };
    let mut problems = Vec::new();
    let mut asked = Vec::new();
    let mut check =
        |cells: &[(String, RecipeCell)], scope: ParamScope, step: Option<(usize, &str)>| {
            let at = |param: Option<&str>, text: String| RecipeProblem {
                step: step.map(|(n, name)| (n, name.to_owned())),
                param: param.map(str::to_owned),
                text,
            };
            let mut row = Vec::new();
            let mut problems = Vec::new();
            for p in shape.params.iter().filter(|p| p.scope == scope) {
                match cells.iter().find(|(name, _)| *name == p.name) {
                    None => problems.push(at(Some(&p.name), "is missing".into())),
                    Some((_, cell)) => match value_of(p, cell.value()) {
                        Ok(v) => {
                            row.push(v);
                            if cell.is_ask() {
                                asked.push(Asked {
                                    step: step.map(|(n, _)| n),
                                    param: p.name.clone(),
                                    value: cell.value().clone(),
                                });
                            }
                        }
                        Err(text) => problems.push(at(Some(&p.name), text)),
                    },
                }
            }
            for (name, _) in cells {
                if shape
                    .params
                    .iter()
                    .any(|p| p.name == *name && p.scope == scope)
                {
                    continue;
                }
                let text = match (shape.param(name), scope) {
                    (Some(_), ParamScope::Run) => "is a step parameter; give it in each step",
                    (Some(_), ParamScope::Step) => "is a run parameter; give it once, in `run`",
                    (None, _) => "is not a parameter of this behavior",
                };
                problems.push(at(Some(name), text.into()));
            }
            (row, problems)
        };
    let (run, mut found) = check(&def.run, ParamScope::Run, None);
    problems.append(&mut found);
    let mut steps = Vec::new();
    for (n, step) in def.steps.iter().enumerate() {
        let (row, mut found) = check(&step.cells, ParamScope::Step, Some((n + 1, &step.name)));
        problems.append(&mut found);
        steps.push(row);
    }
    let max = usize::from(shape.max_steps).min(MAX_STEPS);
    if def.steps.is_empty() {
        problems.push(problem("has no steps; a recipe has at least one"));
    } else if def.steps.len() > max {
        problems.push(problem(format!(
            "{} steps; a recipe for `{}` has at most {max}",
            def.steps.len(),
            def.behavior
        )));
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(CheckedRecipe {
        system,
        behavior,
        run,
        steps,
        asked,
    })
}

/// A cell's value as the table holds it, or what is wrong with it: of the
/// parameter's type, finite, within its effective range, one of its
/// options.
fn value_of(p: &ResolvedParam, cell: &RecipeCell) -> Result<f64, String> {
    match (&p.kind, cell) {
        (ParamKind::Choice { options }, RecipeCell::Name(name)) => options
            .iter()
            .position(|(o, _)| o == name)
            .map(|n| n as f64)
            .ok_or_else(|| {
                let names: Vec<String> = options.iter().map(|(o, _)| format!("\"{o}\"")).collect();
                format!("`{name}` is not an option; use {}", names.join(" or "))
            }),
        (ParamKind::Choice { .. }, _) => Err("must be an option's name in quotes".into()),
        (_, RecipeCell::Number(v)) if !v.is_finite() => Err("must be a finite number".into()),
        (ParamKind::Float { unit }, RecipeCell::Number(v)) => {
            let unit = unit.as_deref().map_or(String::new(), |u| format!(" {u}"));
            let (lo, hi) = p.range.unwrap_or((f64::MIN, f64::MAX));
            // The device that set a side, when it is narrower than the
            // shape's limits (D96).
            let (min, max) = p.limits.unwrap_or((lo, hi));
            let device = || match p.narrowed_by.as_slice() {
                [] => String::new(),
                [one] => format!(", what `{one}` takes"),
                many => format!(", what {} take", many.join(" and ")),
            };
            if p.is_whole() && v.fract() != 0.0 {
                Err(format!("{v} is not a whole number"))
            } else if *v > hi {
                let by = if hi < max { device() } else { String::new() };
                Err(format!("{v}{unit} is above {hi}{unit}{by}"))
            } else if *v < lo {
                let by = if lo > min { device() } else { String::new() };
                Err(format!("{v}{unit} is below {lo}{unit}{by}"))
            } else {
                Ok(*v)
            }
        }
        (ParamKind::Time, RecipeCell::Number(v)) => {
            let (lo, hi) = p.limits.unwrap_or((0.0, f64::MAX));
            if *v > hi {
                Err(format!("{v} s is above {hi} s"))
            } else if *v < lo {
                Err(format!("{v} s is below {lo} s"))
            } else {
                Ok((v * 1000.0).round())
            }
        }
        (_, RecipeCell::Name(_)) => Err("must be a number".into()),
        (_, RecipeCell::Ask(_)) => Err("an asked value's default must be given plainly".into()),
    }
}

/// A recipe's name: its file's name without `.json`. The rule for names.
pub fn valid_recipe_name(name: &str) -> bool {
    valid_name(name)
}
