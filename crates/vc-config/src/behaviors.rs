//! Behavior files: one JSON file per owner (the tool, or one declared
//! system) with that owner's states and its behaviors (Goal 7, D78).
//!
//! A file goes through two stages. [`parse_behavior_file`] reads the JSON
//! into a [`FileDef`], refusing wrong types and unknown keys. The check
//! then resolves every name against the device file, the bus, and the
//! other owners, and compiles each behavior into a
//! [`Tree`](vc_api::behavior::Tree) for the cyclic task. A problem names
//! the behavior, the node by its path, and the key.
//!
//! Unlike a theme, an unknown key is an error: a behavior affects control.

use std::fmt;

use serde_json::{Map, Value};
use vc_api::behavior::{
    BehaviorId, Condition, Leaf, MAX_BEHAVIORS, MAX_COMMANDS, MAX_STATES, NodeCommand, Owner,
    StateId, TOOL, Tree, UNKNOWN,
};
use vc_api::{DeviceId, DeviceKind, SignalId};
use vc_bt::{MAX_CONDITIONS, Spec};
use vc_device::BusDuration;

use crate::{Direction, Error, ResolvedBus, ResolvedDevices, SignalKind};

/// A behavior file as written.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct FileDef {
    pub states: Vec<String>,
    pub behaviors: Vec<BehaviorDef>,
}

impl FileDef {
    /// The file as it is written to disk: JSON that
    /// [`parse_behavior_file`] reads back as this.
    pub fn to_json(&self) -> String {
        // Strings, numbers, and booleans in structs: it cannot fail.
        let mut text = serde_json::to_string_pretty(self).unwrap_or_default();
        text.push('\n');
        text
    }
}

/// One behavior as written.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct BehaviorDef {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `"fail"` (the default) or `"ignore"`; systems only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_device_fault: Option<String>,
    pub root: NodeDef,
}

/// One node as written. Which keys apply depends on `kind`; the check
/// refuses the others.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct NodeDef {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub times: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forever: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conditions: Option<Vec<ConditionDef>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<CommandDef>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behavior: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<NodeDef>>,
}

/// One condition as written.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct ConditionDef {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub below: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub above: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
}

/// One command of a `command` node as written.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct CommandDef {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
}

/// What is wrong with a behavior file, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BehaviorProblem {
    pub behavior: Option<String>,
    /// The node: child numbers from the root down, empty for the root.
    pub node: Option<Vec<usize>>,
    /// The key, such as `commands[1].device`.
    pub key: Option<String>,
    pub text: String,
}

impl fmt::Display for BehaviorProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut place = Vec::new();
        if let Some(behavior) = &self.behavior {
            place.push(format!("behavior `{behavior}`"));
        }
        if let Some(node) = &self.node {
            place.push(format!("node {}", path_text(node)));
        }
        if let Some(key) = &self.key {
            place.push(format!("key `{key}`"));
        }
        if place.is_empty() {
            f.write_str(&self.text)
        } else {
            write!(f, "{}: {}", place.join(", "), self.text)
        }
    }
}

/// `root.children[1].children[0]`.
pub fn path_text(path: &[usize]) -> String {
    path.iter().fold(String::from("root"), |mut text, n| {
        text.push_str(&format!(".children[{n}]"));
        text
    })
}

/// One behavior, checked and compiled.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedBehavior {
    pub name: String,
    pub title: Option<String>,
    /// `"on_device_fault": "ignore"`: a device of the system going to
    /// Fault does not fail it (D76).
    pub ignore_device_faults: bool,
    pub tree: Tree,
    /// A title per node, indexed like the tree's nodes: the file's, or
    /// one made from what the node does.
    pub titles: Vec<String>,
    /// As written, for the editor.
    pub def: BehaviorDef,
}

/// One owner's states and behaviors.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnerBehaviors {
    pub owner: Owner,
    /// `tool`, or the system's name.
    pub name: String,
    /// Declared states, in file order. `unknown` is not among them.
    pub states: Vec<String>,
    /// In file order; a [`BehaviorId`] is an index into it.
    pub behaviors: Vec<ResolvedBehavior>,
}

impl OwnerBehaviors {
    /// The owner's file as written: its states and each behavior's
    /// definition.
    pub fn file(&self) -> FileDef {
        FileDef {
            states: self.states.clone(),
            behaviors: self.behaviors.iter().map(|b| b.def.clone()).collect(),
        }
    }

    pub fn behavior(&self, name: &str) -> Option<BehaviorId> {
        let n = self.behaviors.iter().position(|b| b.name == name)?;
        u8::try_from(n).ok().map(BehaviorId)
    }

    pub fn state(&self, name: &str) -> Option<StateId> {
        let n = self.states.iter().position(|s| s == name)?;
        u8::try_from(n).ok().map(StateId)
    }
}

/// Every owner's behaviors: the tool first, then each declared system in
/// the device file's order. An owner with no file has no states and no
/// behaviors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedBehaviors {
    pub owners: Vec<OwnerBehaviors>,
}

impl ResolvedBehaviors {
    /// What a client is told of each owner: the tool first, then each
    /// declared system.
    pub fn describe(&self) -> Vec<vc_api::behavior::OwnerDescription> {
        use vc_api::behavior::{BehaviorDescription, OwnerDescription};
        self.owners
            .iter()
            .map(|o| OwnerDescription {
                owner: o.owner,
                name: o.name.clone(),
                states: o.states.clone(),
                behaviors: o
                    .behaviors
                    .iter()
                    .map(|b| BehaviorDescription {
                        name: b.name.clone(),
                        title: b.title.clone(),
                        nodes: b.titles.clone(),
                        tree: b.tree.clone(),
                    })
                    .collect(),
            })
            .collect()
    }

    pub fn owner(&self, name: &str) -> Option<&OwnerBehaviors> {
        self.owners.iter().find(|o| o.name == name)
    }
}

/// One behavior file: whose it is, what to call it in messages, its text.
#[derive(Clone, Copy, Debug)]
pub struct BehaviorSource<'a> {
    /// `tool`, or a declared system's name.
    pub owner: &'a str,
    pub file: &'a str,
    pub text: &'a str,
}

/// Parse and check the behavior files of a tool together, against its
/// devices and bus. Files are checked together because a tool behavior
/// names the systems' behaviors and states.
pub fn resolve_behaviors(
    sources: &[BehaviorSource<'_>],
    devices: &ResolvedDevices,
    bus: &ResolvedBus,
) -> Result<ResolvedBehaviors, Error> {
    let err = |source: &BehaviorSource<'_>, problem: String| Error::Behaviors {
        file: source.file.to_owned(),
        problem,
        at: None,
    };
    // A problem inside an owner's file, with where it is.
    let at = |source: &BehaviorSource<'_>, p: BehaviorProblem| Error::Behaviors {
        file: source.file.to_owned(),
        problem: format!("owner `{}`, {p}", source.owner),
        at: Some(Box::new((source.owner.to_owned(), p))),
    };
    // The owners: the tool, then every declared system. The implicit group
    // of a device file with no systems has an empty name and no behaviors.
    let mut owners: Vec<(Owner, &str)> = vec![(Owner::Tool, TOOL)];
    for (n, system) in devices.systems.iter().enumerate() {
        if let (false, Ok(n)) = (system.name.is_empty(), u16::try_from(n)) {
            owners.push((Owner::System(n), &system.name));
        }
    }

    let mut files: Vec<Option<(&BehaviorSource<'_>, FileDef)>> = vec![None; owners.len()];
    for source in sources {
        let Some(slot) = owners.iter().position(|(_, name)| *name == source.owner) else {
            return Err(err(
                source,
                format!("there is no system `{}` in the device file", source.owner),
            ));
        };
        if files[slot].is_some() {
            return Err(err(
                source,
                format!("owner `{}` has a second file", source.owner),
            ));
        }
        let file = parse_behavior_file(source.text).map_err(|p| at(source, p))?;
        files[slot] = Some((source, file));
    }

    // What a tool behavior can name, per system index.
    let mut known = vec![Known::default(); devices.systems.len()];
    for ((owner, _), file) in owners.iter().zip(&files) {
        if let (Owner::System(n), Some((_, file))) = (owner, file) {
            known[usize::from(*n)] = Known {
                states: file.states.clone(),
                behaviors: file.behaviors.iter().map(|b| b.name.clone()).collect(),
            };
        }
    }

    let scope = Scope {
        devices,
        bus,
        cycle: BusDuration::from_millis(u64::from(bus.cycle_ms)),
        known: &known,
    };
    // The systems first, then the tool, so a problem in a system's own
    // file is reported before a tool behavior that names what it lacks.
    let mut out = ResolvedBehaviors::default();
    let tool_last = owners.iter().zip(&files).cycle().skip(1).take(owners.len());
    for ((owner, name), file) in tool_last {
        let resolved = match file {
            None => OwnerBehaviors {
                owner: *owner,
                name: (*name).to_owned(),
                states: Vec::new(),
                behaviors: Vec::new(),
            },
            Some((source, file)) => scope.owner(*owner, name, file).map_err(|p| at(source, p))?,
        };
        out.owners.push(resolved);
    }
    // Back to the tool first.
    out.owners.rotate_right(1);
    Ok(out)
}

// Stage 1: JSON to the file as written.

fn problem(key: impl Into<String>, text: impl Into<String>) -> BehaviorProblem {
    BehaviorProblem {
        behavior: None,
        node: None,
        key: Some(key.into()),
        text: text.into(),
    }
}

/// A JSON object and where it is, for messages: `prefix` goes before each
/// of its keys (`commands[1].`).
struct Object<'a> {
    map: &'a Map<String, Value>,
    prefix: String,
}

impl<'a> Object<'a> {
    fn new(value: &'a Value, prefix: &str, allowed: &[&str]) -> Result<Self, BehaviorProblem> {
        let at = prefix.trim_end_matches('.');
        let Value::Object(map) = value else {
            return Err(BehaviorProblem {
                key: (!at.is_empty()).then(|| at.to_owned()),
                ..problem("", "must be an object, `{ … }`")
            });
        };
        if let Some(key) = map.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(problem(format!("{prefix}{key}"), "unknown key"));
        }
        Ok(Object {
            map,
            prefix: prefix.to_owned(),
        })
    }

    fn bad(&self, key: &str, text: &str) -> BehaviorProblem {
        problem(format!("{}{key}", self.prefix), text)
    }

    fn string(&self, key: &str) -> Result<Option<String>, BehaviorProblem> {
        match self.map.get(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(self.bad(key, "must be text in quotes")),
        }
    }

    fn whole(&self, key: &str) -> Result<Option<u64>, BehaviorProblem> {
        match self.map.get(key) {
            None => Ok(None),
            Some(v) => v
                .as_u64()
                .map(Some)
                .ok_or_else(|| self.bad(key, "must be a whole number, zero or above")),
        }
    }

    fn number(&self, key: &str) -> Result<Option<f64>, BehaviorProblem> {
        match self.map.get(key) {
            None => Ok(None),
            Some(v) => v
                .as_f64()
                .map(Some)
                .ok_or_else(|| self.bad(key, "must be a number")),
        }
    }

    fn boolean(&self, key: &str) -> Result<Option<bool>, BehaviorProblem> {
        match self.map.get(key) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(self.bad(key, "must be true or false")),
        }
    }

    fn list(&self, key: &str) -> Result<Option<&'a [Value]>, BehaviorProblem> {
        match self.map.get(key) {
            None => Ok(None),
            Some(Value::Array(items)) => Ok(Some(items)),
            Some(_) => Err(self.bad(key, "must be a list, `[ … ]`")),
        }
    }
}

/// Read a behavior file's JSON. Refuses a wrong type and an unknown key;
/// names are not looked up here.
pub fn parse_behavior_file(text: &str) -> Result<FileDef, BehaviorProblem> {
    let value: Value = serde_json::from_str(text).map_err(|e| BehaviorProblem {
        key: None,
        ..problem("", format!("not valid JSON: {e}"))
    })?;
    let file = Object::new(&value, "", &["states", "behaviors"])?;
    let mut out = FileDef::default();
    for (n, state) in file.list("states")?.unwrap_or(&[]).iter().enumerate() {
        let Value::String(state) = state else {
            return Err(problem(format!("states[{n}]"), "must be text in quotes"));
        };
        out.states.push(state.clone());
    }
    for (n, value) in file.list("behaviors")?.unwrap_or(&[]).iter().enumerate() {
        let prefix = format!("behaviors[{n}].");
        let behavior = Object::new(
            value,
            &prefix,
            &["name", "title", "on_device_fault", "root"],
        )?;
        let name = behavior
            .string("name")?
            .ok_or_else(|| behavior.bad("name", "missing"))?;
        let named = |p: BehaviorProblem| BehaviorProblem {
            behavior: Some(name.clone()),
            ..p
        };
        let root = behavior
            .map
            .get("root")
            .ok_or_else(|| named(problem("root", "missing; a behavior needs a root node")))?;
        let mut path = Vec::new();
        out.behaviors.push(BehaviorDef {
            title: behavior.string("title").map_err(named)?,
            on_device_fault: behavior.string("on_device_fault").map_err(named)?,
            root: parse_node(root, &mut path).map_err(named)?,
            name: name.clone(),
        });
    }
    Ok(out)
}

const NODE_KEYS: &[&str] = &[
    "kind",
    "title",
    "children",
    "times",
    "forever",
    "ms",
    "timeout_ms",
    "conditions",
    "commands",
    "state",
    "system",
    "behavior",
];

fn parse_node(value: &Value, path: &mut Vec<usize>) -> Result<NodeDef, BehaviorProblem> {
    let here = |p: BehaviorProblem, path: &[usize]| BehaviorProblem {
        node: Some(path.to_vec()),
        ..p
    };
    let node = Object::new(value, "", NODE_KEYS).map_err(|p| here(p, path))?;
    let fields = (|| -> Result<NodeDef, BehaviorProblem> {
        let mut def = NodeDef {
            kind: node
                .string("kind")?
                .ok_or_else(|| node.bad("kind", "missing"))?,
            title: node.string("title")?,
            times: node.whole("times")?,
            forever: node.boolean("forever")?,
            ms: node.whole("ms")?,
            timeout_ms: node.whole("timeout_ms")?,
            state: node.string("state")?,
            system: node.string("system")?,
            behavior: node.string("behavior")?,
            ..NodeDef::default()
        };
        if let Some(items) = node.list("conditions")? {
            let mut conditions = Vec::new();
            for (n, item) in items.iter().enumerate() {
                let c = Object::new(
                    item,
                    &format!("conditions[{n}]."),
                    &[
                        "device", "signal", "system", "state", "below", "above", "on",
                    ],
                )?;
                conditions.push(ConditionDef {
                    device: c.string("device")?,
                    signal: c.string("signal")?,
                    system: c.string("system")?,
                    state: c.string("state")?,
                    below: c.number("below")?,
                    above: c.number("above")?,
                    on: c.boolean("on")?,
                });
            }
            def.conditions = Some(conditions);
        }
        if let Some(items) = node.list("commands")? {
            let mut commands = Vec::new();
            for (n, item) in items.iter().enumerate() {
                let c = Object::new(
                    item,
                    &format!("commands[{n}]."),
                    &["device", "command", "value", "until"],
                )?;
                commands.push(CommandDef {
                    device: c.string("device")?,
                    command: c.string("command")?,
                    value: c.number("value")?,
                    until: c.string("until")?,
                });
            }
            def.commands = Some(commands);
        }
        Ok(def)
    })();
    let mut def = fields.map_err(|p| here(p, path))?;
    if let Some(items) = node.list("children").map_err(|p| here(p, path))? {
        let mut children = Vec::new();
        for (n, item) in items.iter().enumerate() {
            path.push(n);
            children.push(parse_node(item, path)?);
            path.pop();
        }
        def.children = Some(children);
    }
    Ok(def)
}

// Stage 2: names resolved, rules checked, trees compiled.

/// What one system's file declares, for the tool's behaviors to name.
#[derive(Clone, Debug, Default)]
struct Known {
    states: Vec<String>,
    behaviors: Vec<String>,
}

struct Scope<'a> {
    devices: &'a ResolvedDevices,
    bus: &'a ResolvedBus,
    cycle: BusDuration,
    /// Indexed like `devices.systems`.
    known: &'a [Known],
}

/// Lower-case letters, digits, and `_`.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

const NAME_RULE: &str = "a name is lower-case letters, digits, and `_`";

impl Scope<'_> {
    fn owner(
        &self,
        owner: Owner,
        name: &str,
        file: &FileDef,
    ) -> Result<OwnerBehaviors, BehaviorProblem> {
        if file.states.len() > MAX_STATES {
            return Err(problem(
                "states",
                format!(
                    "{} states; an owner can have at most {MAX_STATES}",
                    file.states.len()
                ),
            ));
        }
        for (n, state) in file.states.iter().enumerate() {
            let key = format!("states[{n}]");
            if state == UNKNOWN {
                return Err(problem(key, "`unknown` is built in and cannot be declared"));
            }
            if !valid_name(state) {
                return Err(problem(key, format!("`{state}`: {NAME_RULE}")));
            }
            if file.states[..n].contains(state) {
                return Err(problem(key, format!("`{state}` is declared twice")));
            }
        }
        if file.behaviors.len() > MAX_BEHAVIORS {
            return Err(problem(
                "behaviors",
                format!(
                    "{} behaviors; an owner can have at most {MAX_BEHAVIORS}",
                    file.behaviors.len()
                ),
            ));
        }
        let mut behaviors = Vec::new();
        for (n, def) in file.behaviors.iter().enumerate() {
            let named = |p: BehaviorProblem| BehaviorProblem {
                behavior: Some(def.name.clone()),
                ..p
            };
            if !valid_name(&def.name) {
                let key = format!("behaviors[{n}].name");
                return Err(problem(key, format!("`{}`: {NAME_RULE}", def.name)));
            }
            if file.behaviors[..n].iter().any(|b| b.name == def.name) {
                return Err(named(problem("name", "the name is used twice")));
            }
            if def.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
                return Err(named(problem("title", "empty; leave it out")));
            }
            let ignore_device_faults = match (def.on_device_fault.as_deref(), owner) {
                (None, _) => false,
                (Some(_), Owner::Tool) => {
                    return Err(named(problem(
                        "on_device_fault",
                        "applies only to a system's behavior; the tool has no devices",
                    )));
                }
                (Some("fail"), _) => false,
                (Some("ignore"), _) => true,
                (Some(other), _) => {
                    return Err(named(problem(
                        "on_device_fault",
                        format!("`{other}`; use \"fail\" or \"ignore\""),
                    )));
                }
            };
            let mut check = Check {
                scope: self,
                owner,
                states: &file.states,
                path: Vec::new(),
                titles: Vec::new(),
            };
            let spec = check.node(&def.root).map_err(named)?;
            let tree = Tree::build(spec).map_err(|e| {
                named(BehaviorProblem {
                    node: Some(e.path.clone()),
                    key: None,
                    ..problem("", e.problem.to_string())
                })
            })?;
            behaviors.push(ResolvedBehavior {
                name: def.name.clone(),
                title: def.title.clone(),
                ignore_device_faults,
                tree,
                titles: check.titles,
                def: def.clone(),
            });
        }
        Ok(OwnerBehaviors {
            owner,
            name: name.to_owned(),
            states: file.states.clone(),
            behaviors,
        })
    }
}

/// The keys each kind takes, besides `kind` and `title`.
fn keys_of(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "sequence" | "selector" | "parallel" | "invert" => &["children"],
        "repeat" => &["children", "times", "forever"],
        "success" | "failure" => &[],
        "wait" => &["ms"],
        "check" => &["conditions"],
        "wait_until" => &["conditions", "timeout_ms"],
        "set_state" => &["state"],
        "command" => &["commands", "timeout_ms"],
        "run" => &["system", "behavior"],
        _ => return None,
    })
}

const KINDS: &str = "sequence, selector, parallel, repeat, invert, success, failure, wait, \
                     check, wait_until, set_state, command, run";

type TreeSpec = Spec<Leaf, Condition>;

struct Check<'a> {
    scope: &'a Scope<'a>,
    owner: Owner,
    states: &'a [String],
    path: Vec<usize>,
    titles: Vec<String>,
}

impl Check<'_> {
    fn bad(&self, key: impl Into<String>, text: impl Into<String>) -> BehaviorProblem {
        BehaviorProblem {
            node: Some(self.path.clone()),
            ..problem(key, text)
        }
    }

    /// The system this tree belongs to, as an index and a name.
    fn system(&self) -> Option<(usize, &str)> {
        match self.owner {
            Owner::Tool => None,
            Owner::System(n) => {
                let n = usize::from(n);
                self.scope
                    .devices
                    .systems
                    .get(n)
                    .map(|s| (n, s.name.as_str()))
            }
        }
    }

    fn node(&mut self, def: &NodeDef) -> Result<TreeSpec, BehaviorProblem> {
        let kind = def.kind.as_str();
        let Some(allowed) = keys_of(kind) else {
            return Err(self.bad("kind", format!("there is no kind `{kind}`; use {KINDS}")));
        };
        match (kind, self.owner) {
            ("command", Owner::Tool) => {
                return Err(self.bad(
                    "kind",
                    "a tool behavior cannot have a `command` node: the tool commands no \
                     device; run a system's behavior with a `run` node",
                ));
            }
            ("run", Owner::System(_)) => {
                return Err(self.bad(
                    "kind",
                    "a system behavior cannot have a `run` node; only the tool runs behaviors",
                ));
            }
            _ => {}
        }
        let given = [
            ("children", def.children.is_some()),
            ("times", def.times.is_some()),
            ("forever", def.forever.is_some()),
            ("ms", def.ms.is_some()),
            ("timeout_ms", def.timeout_ms.is_some()),
            ("conditions", def.conditions.is_some()),
            ("commands", def.commands.is_some()),
            ("state", def.state.is_some()),
            ("system", def.system.is_some()),
            ("behavior", def.behavior.is_some()),
        ];
        if let Some((key, _)) = given
            .iter()
            .find(|(k, given)| *given && !allowed.contains(k))
        {
            return Err(self.bad(*key, format!("does not apply to a `{kind}` node")));
        }
        if def.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
            return Err(self.bad("title", "empty; leave it out to have one made"));
        }

        // The tree's nodes are in this order too: a node, then its children.
        let slot = self.titles.len();
        self.titles.push(String::new());

        let (spec, made) = match kind {
            "sequence" | "selector" | "parallel" | "repeat" | "invert" => {
                let children = def.children.as_deref().unwrap_or(&[]);
                let count = match kind {
                    "parallel" if children.len() < 2 => Some("needs at least two children"),
                    "repeat" | "invert" if children.len() != 1 => Some("needs exactly one child"),
                    _ if children.is_empty() => Some("needs at least one child"),
                    _ => None,
                };
                if let Some(text) = count {
                    return Err(self.bad("children", text));
                }
                let repeat = match kind {
                    "repeat" => Some(self.times(def)?),
                    _ => None,
                };
                let mut specs = Vec::with_capacity(children.len());
                for (n, child) in children.iter().enumerate() {
                    self.path.push(n);
                    specs.push(self.node(child)?);
                    self.path.pop();
                }
                let only = |mut specs: Vec<TreeSpec>| Box::new(specs.remove(0));
                match (kind, repeat) {
                    ("sequence", _) => (Spec::Sequence(specs), "Sequence".to_owned()),
                    ("selector", _) => (Spec::Selector(specs), "Selector".to_owned()),
                    ("parallel", _) => (Spec::Parallel(specs), "Parallel".to_owned()),
                    ("invert", _) => (Spec::Invert(only(specs)), "Invert".to_owned()),
                    (_, times) => {
                        let times = times.flatten();
                        let made = match times {
                            Some(1) => "Repeat once".to_owned(),
                            Some(n) => format!("Repeat {n} times"),
                            None => "Repeat forever".to_owned(),
                        };
                        let child = only(specs);
                        (Spec::Repeat { times, child }, made)
                    }
                }
            }
            "success" => (Spec::Success, "Success".to_owned()),
            "failure" => (Spec::Failure, "Failure".to_owned()),
            "wait" => {
                let ms = def.ms.ok_or_else(|| self.bad("ms", "missing"))?;
                let made = format!("Wait {} s", ms as f64 / 1000.0);
                (Spec::Wait(self.duration("ms", ms)?), made)
            }
            "check" => (Spec::Check(self.conditions(def)?), "Check".to_owned()),
            "wait_until" => {
                let conditions = self.conditions(def)?;
                let timeout = self.timeout(def)?;
                let spec = Spec::WaitUntil {
                    conditions,
                    timeout,
                };
                (spec, "Wait until".to_owned())
            }
            "set_state" => {
                let name = def
                    .state
                    .as_deref()
                    .ok_or_else(|| self.bad("state", "missing"))?;
                let state = self.own_state(name)?;
                (
                    Spec::Leaf(Leaf::SetState(state)),
                    format!("Set state {name}"),
                )
            }
            "command" => self.command(def)?,
            _ => self.run(def)?,
        };
        self.titles[slot] = def.title.clone().unwrap_or(made);
        Ok(spec)
    }

    /// `times` or `forever` of a repeat: `Some(n)`, or `None` for forever.
    fn times(&self, def: &NodeDef) -> Result<Option<u32>, BehaviorProblem> {
        match (def.times, def.forever == Some(true)) {
            (Some(_), true) => Err(self.bad(
                "forever",
                "`times` and `forever` are both given; a repeat has one",
            )),
            (None, false) => {
                Err(self.bad("times", "missing; give `times`, or `\"forever\": true`"))
            }
            (None, true) => Ok(None),
            (Some(0), false) => Err(self.bad("times", "must be at least 1")),
            (Some(n), false) => u32::try_from(n)
                .map(Some)
                .map_err(|_| self.bad("times", "too large")),
        }
    }

    /// A time in a file: above zero and at least one cycle, since a tree
    /// is ticked once a cycle.
    fn duration(&self, key: &str, ms: u64) -> Result<BusDuration, BehaviorProblem> {
        let duration = BusDuration::from_millis(ms);
        if ms == 0 {
            return Err(self.bad(key, "must be above zero"));
        }
        if duration < self.scope.cycle {
            let cycle = self.scope.cycle.as_nanos() / 1_000_000;
            return Err(self.bad(key, format!("{ms} ms is below one cycle ({cycle} ms)")));
        }
        Ok(duration)
    }

    fn timeout(&self, def: &NodeDef) -> Result<Option<BusDuration>, BehaviorProblem> {
        def.timeout_ms
            .map(|ms| self.duration("timeout_ms", ms))
            .transpose()
    }

    fn own_state(&self, name: &str) -> Result<StateId, BehaviorProblem> {
        if name == UNKNOWN {
            return Err(self.bad(
                "state",
                "`unknown` cannot be named; it is what the state is when no behavior has set it",
            ));
        }
        let n = self.states.iter().position(|s| s == name).ok_or_else(|| {
            self.bad(
                "state",
                format!("`{name}` is not a state of this owner; declare it in `states`"),
            )
        })?;
        // At most MAX_STATES, so it fits.
        Ok(StateId(n as u8))
    }

    /// The device called `name` from this system: a short name in the
    /// system, or a full name. Returns its index.
    fn device(&self, key: &str, name: &str) -> Result<usize, BehaviorProblem> {
        let devices = &self.scope.devices.devices;
        let own = self.system().map(|(_, name)| name);
        let found = if name.contains('.') {
            devices.iter().position(|d| d.full_name() == name)
        } else {
            devices
                .iter()
                .position(|d| d.system.as_deref() == own && d.name == name)
        };
        found.ok_or_else(|| {
            let elsewhere = !name.contains('.') && devices.iter().any(|d| d.name == name);
            let text = if elsewhere {
                format!(
                    "there is no device `{name}` in this system; name one in another system \
                     by its full name, `<system>.{name}`"
                )
            } else {
                format!("there is no device `{name}`")
            };
            self.bad(key, text)
        })
    }

    fn conditions(&self, def: &NodeDef) -> Result<Vec<Condition>, BehaviorProblem> {
        let defs = def
            .conditions
            .as_deref()
            .ok_or_else(|| self.bad("conditions", "missing"))?;
        if defs.is_empty() {
            return Err(self.bad("conditions", "empty; give at least one condition"));
        }
        if defs.len() > MAX_CONDITIONS {
            return Err(self.bad(
                "conditions",
                format!(
                    "{} conditions; a node can have at most {MAX_CONDITIONS}",
                    defs.len()
                ),
            ));
        }
        defs.iter()
            .enumerate()
            .map(|(n, c)| self.condition(n, c))
            .collect()
    }

    fn condition(&self, n: usize, c: &ConditionDef) -> Result<Condition, BehaviorProblem> {
        let key = |k: &str| format!("conditions[{n}].{k}");
        let subjects = [
            ("device", c.device.is_some()),
            ("signal", c.signal.is_some()),
            ("system", c.system.is_some()),
        ];
        let mut named = subjects.iter().filter(|(_, given)| *given);
        let subject = match (named.next(), named.next()) {
            (Some((first, _)), None) => *first,
            (Some(_), Some((second, _))) => {
                return Err(self.bad(
                    key(second),
                    "a condition names one of `device`, `signal`, or `system`",
                ));
            }
            (None, _) => {
                let text = match self.owner {
                    Owner::Tool => "missing; a tool condition names a `system` and its `state`",
                    Owner::System(_) => "missing; a condition names a `device` or a `signal`",
                };
                let k = if self.owner == Owner::Tool {
                    "system"
                } else {
                    "device"
                };
                return Err(self.bad(key(k), text));
            }
        };
        // What does not go with each subject.
        let refuse = |keys: &[(&str, bool)], text: &str| match keys.iter().find(|(_, g)| *g) {
            Some((k, _)) => Err(self.bad(key(k), text)),
            None => Ok(()),
        };
        let pressure = [("below", c.below.is_some()), ("above", c.above.is_some())];
        match (subject, self.owner) {
            ("system", Owner::System(_)) => Err(self.bad(
                key("system"),
                "applies only to the tool's behaviors; a system reads devices and signals",
            )),
            ("device" | "signal", Owner::Tool) => Err(self.bad(
                key(subject),
                "a tool behavior reads system states only, never a device or a signal; \
                 use `system` and `state`",
            )),
            ("system", _) => {
                refuse(&pressure, "does not apply to a system; use `state`")?;
                refuse(
                    &[("on", c.on.is_some())],
                    "does not apply to a system; use `state`",
                )?;
                let name = c.system.as_deref().unwrap_or_default();
                let system = self.declared_system(&key("system"), name)?;
                let state = c
                    .state
                    .as_deref()
                    .ok_or_else(|| self.bad(key("state"), "missing"))?;
                if state == UNKNOWN {
                    return Err(self.bad(
                        key("state"),
                        "`unknown` cannot be named; a condition holds only for a state a \
                         behavior has set",
                    ));
                }
                let known = &self.scope.known[system];
                let n = known
                    .states
                    .iter()
                    .position(|s| s == state)
                    .ok_or_else(|| {
                        self.bad(
                            key("state"),
                            format!("`{state}` is not a state of system `{name}`"),
                        )
                    })?;
                Ok(Condition::SystemState {
                    // Both fit: the owner list and MAX_STATES bound them.
                    system: system as u16,
                    state: StateId(n as u8),
                })
            }
            ("signal", _) => {
                refuse(&pressure, "does not apply to a signal; use `on`")?;
                refuse(
                    &[("state", c.state.is_some())],
                    "does not apply to a signal; use `on`",
                )?;
                let name = c.signal.as_deref().unwrap_or_default();
                let bus = self.scope.bus;
                let signal = bus.signal(name).ok_or_else(|| {
                    self.bad(
                        key("signal"),
                        format!("there is no signal `{name}` on the bus"),
                    )
                })?;
                let sig = &bus.signals[signal];
                if sig.kind() != SignalKind::Digital || sig.direction != Direction::Input {
                    return Err(self.bad(key("signal"), format!("`{name}` is not a digital input")));
                }
                let on =
                    c.on.ok_or_else(|| self.bad(key("on"), "missing; true or false"))?;
                let signal =
                    signal_id(signal).ok_or_else(|| self.bad(key("signal"), "too many signals"))?;
                Ok(Condition::Signal { signal, on })
            }
            _ => {
                refuse(&[("on", c.on.is_some())], "applies only to a `signal`")?;
                let name = c.device.as_deref().unwrap_or_default();
                let index = self.device(&key("device"), name)?;
                let device =
                    device_id(index).ok_or_else(|| self.bad(key("device"), "too many devices"))?;
                let kind = self.scope.devices.devices[index].kind();
                let has_pressure = pressure.iter().any(|(_, given)| *given);
                if kind == DeviceKind::Gauge {
                    refuse(
                        &[("state", c.state.is_some())],
                        &format!("`{name}` is a gauge; use `below` or `above`"),
                    )?;
                    if !has_pressure {
                        return Err(self.bad(
                            key("below"),
                            format!("missing; give `below`, `above`, or both for `{name}`"),
                        ));
                    }
                    let side = |k: &str, v: Option<f64>| match v.map(|v| v as f32) {
                        Some(v) if !v.is_finite() => {
                            Err(self.bad(key(k), "must be a finite number"))
                        }
                        v => Ok(v),
                    };
                    let (above, below) = (side("above", c.above)?, side("below", c.below)?);
                    if let (Some(a), Some(b)) = (above, below)
                        && a >= b
                    {
                        return Err(
                            self.bad(key("above"), format!("{a} must be below `below` ({b})"))
                        );
                    }
                    return Ok(Condition::Pressure {
                        device,
                        above,
                        below,
                    });
                }
                refuse(
                    &pressure,
                    &format!("`{name}` is not a gauge; name a `state`"),
                )?;
                let state_name = c.state.as_deref().ok_or_else(|| {
                    self.bad(key("state"), format!("missing; {}", states_text(kind)))
                })?;
                let state = kind.condition_state(state_name).ok_or_else(|| {
                    self.bad(
                        key("state"),
                        format!(
                            "`{state_name}` is not a state of `{name}`; {}",
                            states_text(kind)
                        ),
                    )
                })?;
                Ok(Condition::State { device, state })
            }
        }
    }

    /// The declared system called `name`, as an index into the systems.
    fn declared_system(&self, key: &str, name: &str) -> Result<usize, BehaviorProblem> {
        self.scope
            .devices
            .systems
            .iter()
            .position(|s| !s.name.is_empty() && s.name == name)
            .ok_or_else(|| self.bad(key, format!("there is no system `{name}`")))
    }

    fn command(&self, def: &NodeDef) -> Result<(TreeSpec, String), BehaviorProblem> {
        let defs = def
            .commands
            .as_deref()
            .ok_or_else(|| self.bad("commands", "missing"))?;
        if defs.is_empty() {
            return Err(self.bad("commands", "empty; give at least one command"));
        }
        if defs.len() > MAX_COMMANDS {
            return Err(self.bad(
                "commands",
                format!(
                    "{} commands; a node can have at most {MAX_COMMANDS}",
                    defs.len()
                ),
            ));
        }
        let own = self.system().map(|(_, name)| name.to_owned());
        let mut commands = [None; MAX_COMMANDS];
        let mut made = String::new();
        for (n, c) in defs.iter().enumerate() {
            let key = |k: &str| format!("commands[{n}].{k}");
            let name = c
                .device
                .as_deref()
                .ok_or_else(|| self.bad(key("device"), "missing; name the device"))?;
            let index = self.device(&key("device"), name)?;
            let target = &self.scope.devices.devices[index];
            if target.system != own {
                return Err(self.bad(
                    key("device"),
                    format!(
                        "`{name}` belongs to another system; a behavior commands only its \
                         own system's devices"
                    ),
                ));
            }
            let device =
                device_id(index).ok_or_else(|| self.bad(key("device"), "too many devices"))?;
            if commands[..n]
                .iter()
                .flatten()
                .any(|c: &NodeCommand| c.device == device)
            {
                return Err(self.bad(
                    key("device"),
                    format!("`{name}` is named twice; a device takes one command a cycle"),
                ));
            }
            let kind = target.kind();
            let id = c
                .command
                .as_deref()
                .ok_or_else(|| self.bad(key("command"), "missing; give a command id"))?;
            let command = kind.command_with_id(id).ok_or_else(|| {
                let text = match vc_api::spec(id) {
                    Some(_) => format!("`{id}` is not a command of `{name}`"),
                    None => format!("there is no command `{id}`"),
                };
                self.bad(key("command"), text)
            })?;
            let command = match (command.value().is_some(), c.value) {
                (false, None) => command,
                (false, Some(_)) => {
                    return Err(self.bad(key("value"), format!("`{id}` takes no value")));
                }
                (true, None) => {
                    return Err(self.bad(key("value"), format!("missing; `{id}` takes a value")));
                }
                (true, Some(v)) if !(v as f32).is_finite() => {
                    return Err(self.bad(key("value"), "must be a finite number"));
                }
                (true, Some(v)) => command.with_value(v as f32),
            };
            let until = match c.until.as_deref() {
                None => None,
                Some(state) => Some(kind.condition_state(state).ok_or_else(|| {
                    self.bad(
                        key("until"),
                        format!(
                            "`{state}` is not a state of `{name}`; {}",
                            states_text(kind)
                        ),
                    )
                })?),
            };
            if n == 0 {
                let label = vc_api::spec(id).map_or(id, |s| s.label);
                made = format!("{label} {name}");
            }
            commands[n] = Some(NodeCommand {
                device,
                command,
                until,
            });
        }
        if defs.len() > 1 {
            made = format!("{} commands", defs.len());
        }
        let timeout = self.timeout(def)?;
        Ok((Spec::Leaf(Leaf::Command { commands, timeout }), made))
    }

    fn run(&self, def: &NodeDef) -> Result<(TreeSpec, String), BehaviorProblem> {
        let name = def
            .system
            .as_deref()
            .ok_or_else(|| self.bad("system", "missing; name the system"))?;
        let system = self.declared_system("system", name)?;
        let behavior = def
            .behavior
            .as_deref()
            .ok_or_else(|| self.bad("behavior", "missing; name the behavior"))?;
        let known = &self.scope.known[system];
        let n = known
            .behaviors
            .iter()
            .position(|b| b == behavior)
            .ok_or_else(|| {
                self.bad(
                    "behavior",
                    format!("system `{name}` has no behavior `{behavior}`"),
                )
            })?;
        let leaf = Leaf::Run {
            // Both fit: the owner list and MAX_BEHAVIORS bound them.
            system: system as u16,
            behavior: BehaviorId(n.min(usize::from(u8::MAX)) as u8),
        };
        Ok((Spec::Leaf(leaf), format!("Run {name}.{behavior}")))
    }
}

fn device_id(index: usize) -> Option<DeviceId> {
    u16::try_from(index).ok().map(DeviceId)
}

fn signal_id(index: usize) -> Option<SignalId> {
    u16::try_from(index).ok().map(SignalId)
}

fn states_text(kind: DeviceKind) -> String {
    let names: Vec<String> = kind
        .condition_states()
        .iter()
        .map(|s| format!("\"{}\"", s.name()))
        .collect();
    if names.is_empty() {
        "this device has no states to name".to_owned()
    } else {
        format!("use {}", names.join(" or "))
    }
}
