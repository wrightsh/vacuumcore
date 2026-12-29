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
//!
//! A system behavior can declare the shape of its recipe (Goal 9, D97):
//! its run and step parameters. A tree then reads a parameter where it had
//! a number, `{ "param": "ar_flow" }`, picks a branch with a `param`
//! condition, and runs a `steps` node once per step (D98). Where a tree
//! reads a parameter on a device, the device's range narrows what a
//! recipe may give it (D96).
//!
//! From Goal 11 a behavior can carry a second tree, `on_abort`, that brings
//! its system to rest when it is aborted or fails (D116); a file can give
//! one for every behavior without its own. A `hold` node catches a failure
//! and waits for a person (D118), and a `wait` with `while` counts only
//! while its conditions hold (D119). `on_abort` and `on_hold` hold no
//! `hold` and no `steps` node.
//!
//! From Goal 12 a system behavior can carry a `log` (D133): the readings
//! of its system's devices to record while it runs, as variables
//! (`mfc_ar.flow`), a sample period, and a period for while it is Held
//! (D134). The check resolves each to a device and a reading and turns
//! the periods into whole cycles.
//!
//! From Goal 13 a system's file can declare `settings` (D141): named
//! values with a unit and a range, valued in `settings.json` and edited
//! at Engineer. A tree reads one as `{ "setting": "volume" }` wherever
//! it reads a parameter of that type, `on_abort` and `on_hold` too. A
//! setting read on a device must lie inside what the device takes.
//!
//! From Goal 23 a file can say what a state means (`definitions`), and a
//! system behavior what it leaves when it fails or is aborted (`rest`), each
//! in conditions or a `none` with its reason (D222). They are checked here,
//! kept through a save, and compiled into nothing: the task never sees them.
//! Only the trials read them, and ask that none is missing.

use std::fmt;

use serde_json::{Map, Value};
use vc_api::behavior::{
    BehaviorId, Condition, LOG_HELD_PERIOD_MS, LOG_PERIOD_MS, Leaf, MAX_BEHAVIORS, MAX_COMMANDS,
    MAX_LOG_ENTRIES, MAX_LOG_PERIOD_MS, MAX_OPTIONS, MAX_RUN_PARAMS, MAX_SETTINGS, MAX_STATES,
    MAX_STEP_PARAMS, MAX_STEPS, NodeCommand, Owner, ParamId, RecipeTarget, SettingId, StateId,
    TOOL, Time, Tree, UNKNOWN, Value as TreeValue,
};
use vc_api::process_data::{LogEntry, LogSpec};
use vc_api::{DeviceId, DeviceKind, Reading, SignalId, ValuePlace};
use vc_bt::{MAX_CONDITIONS, MAX_RETRIES, Spec};
use vc_device::BusDuration;

use crate::interlocks::{STATE_AND_POSITION, pocket_of, state_and_threshold, wrong_threshold};
use crate::results::{MAX_RESULTS, ResolvedResult, ResultKind, Source, rate_scale, torr_per};
use crate::{Direction, Error, ResolvedBus, ResolvedDevices, SignalKind};

/// A behavior file as written.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct FileDef {
    pub states: Vec<String>,
    /// The system's settings (Goal 13, D141); none in the tool's file.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<SettingDef>,
    /// The `on_abort` of every behavior that has none of its own (Goal 11,
    /// D116). It reads no recipe parameter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_abort: Option<NodeDef>,
    /// What each state means, by its name (Goal 23, D222); in the order of
    /// `states`.
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "definitions_as_map"
    )]
    pub definitions: Vec<(String, ClaimDef)>,
    pub behaviors: Vec<BehaviorDef>,
}

/// As the file has them: an object with a key for each state.
fn definitions_as_map<S: serde::Serializer>(
    definitions: &[(String, ClaimDef)],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_map(definitions.iter().map(|(state, claim)| (state, claim)))
}

/// What a state means, or what a behavior leaves, as written (Goal 23, D222).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ClaimDef {
    /// These hold, all of them.
    Conditions(Vec<ConditionDef>),
    /// No condition can say it, for this reason.
    None(String),
}

/// One, checked.
#[derive(Clone, Debug, PartialEq)]
pub enum Claim {
    Conditions(Vec<Condition>),
    None(String),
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

/// One setting of a system as written (Goal 13, D141): a recipe
/// parameter's keys, of type `float` or `time`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct SettingDef {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `float` or `time`.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<f64>,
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
    /// `false`: nobody can abort it while it runs (Goal 11, D122).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interruptible: Option<bool>,
    /// The shape of its recipe (Goal 9, D97); systems only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipe: Option<ShapeDef>,
    /// What it records while it runs (Goal 12, D133); systems only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log: Option<LogDef>,
    /// What the recorder calculates from the log when a run ends (Goal
    /// 13, D144); only with a `log`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<ResultDef>,
    pub root: NodeDef,
    /// What brings its owner to rest when it is aborted or fails (Goal 11,
    /// D116); the file's, when this is left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_abort: Option<NodeDef>,
    /// What it leaves when it fails or is aborted (Goal 23, D222); systems
    /// only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rest: Option<ClaimDef>,
}

/// One result as written (Goal 13, D144). Which keys apply depends on
/// `kind`; the check refuses the others.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct ResultDef {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `rate` or `flow`.
    pub kind: String,
    /// An entry of the behavior's log, `device.reading`.
    pub variable: String,
    /// A window of the behavior.
    pub window: String,
    /// A rate's unit, such as `mTorr/min`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<Number<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<Number<f64>>,
    /// A flow's: the rate result whose slope it takes away.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtract: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<Number<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<Number<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_c: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<Number<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tolerance_pct: Option<Number<f64>>,
}

/// A behavior's log shape as written (Goal 12, D133).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct LogDef {
    /// The sample period; 100 ms when left out (D134).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_ms: Option<u64>,
    /// The period while Held with `on_hold` ended; 1 s when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held_period_ms: Option<u64>,
    pub entries: Vec<LogEntryDef>,
}

/// One entry of a log shape as written.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct LogEntryDef {
    /// `device.reading`, a device of the behavior's own system.
    pub variable: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// A number in a behavior file, or the recipe parameter (Goal 9, D98) or
/// system setting (Goal 13, D141) that stands in its place: `60000`,
/// `{ "param": "time" }`, or `{ "setting": "leak_time" }`.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub enum Number<T> {
    Value(T),
    Param { param: String },
    Setting { setting: String },
}

impl<T: Copy> Number<T> {
    /// The number written; `None` for a parameter or a setting.
    pub fn value(&self) -> Option<T> {
        match self {
            Number::Value(v) => Some(*v),
            Number::Param { .. } | Number::Setting { .. } => None,
        }
    }

    /// The parameter's name; `None` for a number or a setting.
    pub fn param(&self) -> Option<&str> {
        match self {
            Number::Param { param } => Some(param),
            Number::Value(_) | Number::Setting { .. } => None,
        }
    }

    /// The setting's name; `None` for a number or a parameter.
    pub fn setting(&self) -> Option<&str> {
        match self {
            Number::Setting { setting } => Some(setting),
            Number::Value(_) | Number::Param { .. } => None,
        }
    }
}

impl<T: fmt::Display> fmt::Display for Number<T> {
    /// The number, or the parameter's or setting's name.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Number::Value(v) => v.fmt(f),
            Number::Param { param } => f.write_str(param),
            Number::Setting { setting } => f.write_str(setting),
        }
    }
}

impl Number<u64> {
    /// A time in milliseconds as seconds, `2.5 s`, or the parameter's or
    /// setting's name.
    pub fn seconds_text(&self) -> String {
        match self {
            Number::Value(ms) => format!("{} s", *ms as f64 / 1000.0),
            Number::Param { param } => param.clone(),
            Number::Setting { setting } => setting.clone(),
        }
    }
}

/// The shape of a behavior's recipe as written: its run parameters, which
/// have one value for the whole run, and its step parameters, which have
/// one per step.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct ShapeDef {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_steps: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub run: Vec<ShapeParamDef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub step: Vec<ShapeParamDef>,
}

/// One parameter of a shape as written. Which keys apply depends on
/// `type`; the check refuses the others.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct ShapeParamDef {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `float`, `time`, or `choice`.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<OptionDef>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<DefaultDef>,
}

/// One option of a `choice` parameter as written.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct OptionDef {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// A parameter's `default` as written: a number, or an option's name.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub enum DefaultDef {
    Number(f64),
    Name(String),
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
    pub ms: Option<Number<u64>>,
    /// A `wait` that counts only while these hold (Goal 11, D119).
    #[serde(rename = "while", skip_serializing_if = "Option::is_none")]
    pub while_: Option<Vec<ConditionDef>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grace_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<Number<u64>>,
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
    /// A `hold` node's (Goal 11, D118).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_retries: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_hold: Option<Box<NodeDef>>,
    /// A `wait`'s window (Goal 13, D143): its rows are marked with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child: Option<Box<NodeDef>>,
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
    pub below: Option<Number<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub above: Option<Number<f64>>,
    /// The same of a temperature controller, in °C (Goal 17, D180).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature_below: Option<Number<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature_above: Option<Number<f64>>,
    /// The pocket an indexer must be at (Goal 21, D205).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// A `choice` parameter of the recipe, and the option it must be.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is: Option<String>,
}

impl ConditionDef {
    /// Every threshold key, and what the file gave it.
    pub fn thresholds(&self) -> [(&'static str, Option<&Number<f64>>); 4] {
        [
            ("below", self.below.as_ref()),
            ("above", self.above.as_ref()),
            ("temperature_below", self.temperature_below.as_ref()),
            ("temperature_above", self.temperature_above.as_ref()),
        ]
    }

    /// Its lower and its upper limit, whatever is measured.
    pub fn limits(&self) -> (Option<&Number<f64>>, Option<&Number<f64>>) {
        let above = self.above.as_ref().or(self.temperature_above.as_ref());
        let below = self.below.as_ref().or(self.temperature_below.as_ref());
        (above, below)
    }
}

/// One command of a `command` node as written.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct CommandDef {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Number<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
}

/// What is wrong with a behavior file, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BehaviorProblem {
    pub behavior: Option<String>,
    /// The node.
    pub node: Option<NodePath>,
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
            place.push(format!("node {node}"));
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

/// One step down from a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathStep {
    /// `children[n]`.
    Child(usize),
    /// A `hold` node's `child`.
    HoldChild,
    /// A `hold` node's `on_hold`.
    OnHold,
}

/// Where a node is in a behavior: in its root tree or its `on_abort`, and
/// the way down from there. Shown as `root.children[1].on_hold`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodePath {
    /// In the `on_abort` tree, the behavior's or the file's.
    pub on_abort: bool,
    pub steps: Vec<PathStep>,
}

impl NodePath {
    /// The `on_abort` tree's root.
    pub fn on_abort() -> Self {
        NodePath {
            on_abort: true,
            steps: Vec::new(),
        }
    }

    /// A node of the root tree reached through `children` alone.
    pub fn in_root(children: &[usize]) -> Self {
        NodePath {
            on_abort: false,
            steps: children.iter().map(|&n| PathStep::Child(n)).collect(),
        }
    }

    fn push(&mut self, step: PathStep) {
        self.steps.push(step);
    }

    fn pop(&mut self) {
        self.steps.pop();
    }
}

impl fmt::Display for NodePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.on_abort { "on_abort" } else { "root" })?;
        for step in &self.steps {
            match step {
                PathStep::Child(n) => write!(f, ".children[{n}]")?,
                PathStep::HoldChild => f.write_str(".child")?,
                PathStep::OnHold => f.write_str(".on_hold")?,
            }
        }
        Ok(())
    }
}

/// The path of the node the engine names by child numbers, where a `hold`
/// node's child is 0 and its `on_hold` 1.
fn engine_path(def: &NodeDef, on_abort: bool, numbers: &[usize]) -> NodePath {
    let mut path = NodePath {
        on_abort,
        steps: Vec::new(),
    };
    let mut at = Some(def);
    for &n in numbers {
        let node = at.take();
        let (step, next) = match (node.map(|d| d.kind.as_str()), n) {
            (Some("hold"), 0) => (PathStep::HoldChild, node.and_then(|d| d.child.as_deref())),
            (Some("hold"), _) => (PathStep::OnHold, node.and_then(|d| d.on_hold.as_deref())),
            _ => (
                PathStep::Child(n),
                node.and_then(|d| d.children.as_ref()?.get(n)),
            ),
        };
        path.push(step);
        at = next;
    }
    path
}

/// One behavior, checked and compiled.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedBehavior {
    pub name: String,
    pub title: Option<String>,
    /// `"on_device_fault": "ignore"`: a device of the system going to
    /// Fault does not fail it (D76).
    pub ignore_device_faults: bool,
    /// `"interruptible": false`: nobody can abort it (Goal 11, D122).
    pub interruptible: bool,
    /// The root tree, and after it the `on_abort` tree if it has one, its
    /// own or the file's ([`Tree::on_abort`](vc_bt::Tree::on_abort)).
    pub tree: Tree,
    /// A title per node, indexed like the tree's nodes: the file's, or
    /// one made from what the node does.
    pub titles: Vec<String>,
    /// Its recipe's shape, checked (Goal 9); `None` for a behavior that
    /// takes no recipe.
    pub recipe: Option<ResolvedShape>,
    /// A tool behavior with a `run` node on a recipe behavior: the one
    /// its recipe goes to (Goal 9, D97).
    pub passes: Option<RecipeTarget>,
    /// Its log shape, checked (Goal 12); `None` for a behavior that
    /// records nothing.
    pub log: Option<ResolvedLog>,
    /// The windows its waits name, in order: window `n` is
    /// `windows[n - 1]` (Goal 13, D143).
    pub windows: Vec<String>,
    /// Its results, checked (Goal 13, D144); none without a log.
    pub results: Vec<ResolvedResult>,
    /// Its `rest`, checked (Goal 23). For the trials alone.
    pub rest: Option<Claim>,
    /// As written, for the editor.
    pub def: BehaviorDef,
}

/// A behavior's log shape, checked against its system's devices and the
/// bus cycle (Goal 12, D133, D134).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedLog {
    /// The sample period, in ms and in cycles.
    pub period_ms: u64,
    pub period_cycles: u32,
    /// The period while Held with `on_hold` ended, in ms and in cycles.
    pub held_period_ms: u64,
    pub held_period_cycles: u32,
    /// At most [`MAX_LOG_ENTRIES`], in the file's order: the columns of a
    /// run file.
    pub entries: Vec<ResolvedLogEntry>,
    /// What the cyclic task records by: the entries' devices and readings,
    /// and the two periods in cycles.
    pub spec: LogSpec,
}

/// One entry of a log shape: one column of a run file.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedLogEntry {
    /// `device.reading`, the device by its name in its system, whether
    /// the file named it so or by its full name. Runs are matched by it.
    pub name: String,
    /// The file's, or the device's name and the reading's title.
    pub title: String,
    /// The reading's unit ([`Reading::unit`]), else the device's.
    pub unit: Option<String>,
    pub device: DeviceId,
    pub reading: Reading,
}

impl ResolvedBehavior {
    /// What the cyclic task runs: the tree, and the size of the recipe it
    /// needs.
    pub fn behavior(&self) -> vc_api::behavior::Behavior {
        vc_api::behavior::Behavior {
            tree: self.tree.clone(),
            ignore_device_faults: self.ignore_device_faults,
            interruptible: self.interruptible,
            recipe: self.recipe.as_ref().map(ResolvedShape::needs),
            passes: self.passes,
            log: self.log.as_ref().map(|l| l.spec),
        }
    }
}

impl ResolvedShape {
    /// The size of table a behavior of this shape needs (Goal 9).
    pub fn needs(&self) -> vc_api::behavior::RecipeShape {
        // The fixed numbers bound all three, so they fit.
        vc_api::behavior::RecipeShape {
            run: self.run().count() as u8,
            step: self.step().count() as u8,
            max_steps: self.max_steps,
        }
    }
}

/// A behavior's recipe shape, checked against its tree and the devices
/// the tree reads its parameters on (Goal 9, D96 to D98).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedShape {
    /// The most steps a recipe for it may have.
    pub max_steps: u8,
    /// The run parameters, then the step parameters: a
    /// [`ParamId`] is an index into it.
    pub params: Vec<ResolvedParam>,
}

impl ResolvedShape {
    pub fn param(&self, name: &str) -> Option<&ResolvedParam> {
        self.params.iter().find(|p| p.name == name)
    }

    /// The run parameters.
    pub fn run(&self) -> impl Iterator<Item = &ResolvedParam> {
        self.params.iter().filter(|p| p.scope == ParamScope::Run)
    }

    /// The step parameters.
    pub fn step(&self) -> impl Iterator<Item = &ResolvedParam> {
        self.params.iter().filter(|p| p.scope == ParamScope::Step)
    }
}

/// Whether a parameter has one value for the run or one per step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamScope {
    Run,
    Step,
}

/// A parameter's type.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamKind {
    /// A number, with its unit if the shape gives one.
    Float { unit: Option<String> },
    /// A time in seconds.
    Time,
    /// One of a list, by name; `(name, title)` in file order.
    Choice {
        options: Vec<(String, Option<String>)>,
    },
}

/// One parameter of a shape, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedParam {
    pub name: String,
    pub title: Option<String>,
    pub scope: ParamScope,
    pub kind: ParamKind,
    /// The shape's `min` and `max`, for a `float` or a `time` (seconds).
    pub limits: Option<(f64, f64)>,
    /// A number, or for a `choice` the option's place in its list.
    pub default: f64,
    /// What a recipe's value must be within: the limits, made narrower by
    /// every device the tree reads it on (D96). `None` for a `choice`.
    pub range: Option<(f64, f64)>,
    /// The devices that made `range` narrower than the limits, by full
    /// name, in the order the tree reads them.
    pub narrowed_by: Vec<String>,
    /// Where the tree reads it on a device.
    pub bindings: Vec<Binding>,
}

impl ResolvedParam {
    /// It is read where only a whole number will do, such as a pocket.
    pub fn is_whole(&self) -> bool {
        self.bindings.iter().any(|b| b.place.is_whole())
    }

    /// The name shown on screen: the title, or the name.
    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }
}

/// A place where a tree reads a parameter on a device: what ties the
/// parameter to the device, for its range and, later, its process data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Binding {
    /// The node, as an index into the behavior's tree.
    pub node: u16,
    pub device: DeviceId,
    pub place: ValuePlace,
}

/// A setting's type (Goal 13, D141).
#[derive(Clone, Debug, PartialEq)]
pub enum SettingKind {
    /// A number, with its unit if the declaration gives one.
    Float { unit: Option<String> },
    /// A time in seconds.
    Time,
}

/// One setting of a system, checked (Goal 13, D141).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedSetting {
    pub name: String,
    pub title: Option<String>,
    pub kind: SettingKind,
    /// `min` and `max`; a time's in seconds. Inside what every device it
    /// is read on takes.
    pub limits: (f64, f64),
    /// The value when `settings.json` gives none.
    pub default: f64,
    /// Where the system's trees read it on a device, with the behavior's
    /// name, in file order.
    pub bindings: Vec<(String, Binding)>,
    /// As written, for the editor.
    pub def: SettingDef,
}

impl ResolvedSetting {
    /// It is read where only a whole number will do, such as a pocket.
    pub fn is_whole(&self) -> bool {
        self.bindings.iter().any(|(_, b)| b.place.is_whole())
    }

    /// The name shown on screen: the title, or the name.
    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }

    /// Its unit: a `float`'s, if it has one, and `s` for a `time`.
    pub fn unit(&self) -> Option<&str> {
        match &self.kind {
            SettingKind::Float { unit } => unit.as_deref(),
            SettingKind::Time => Some("s"),
        }
    }
}

/// One owner's states and behaviors.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnerBehaviors {
    pub owner: Owner,
    /// `tool`, or the system's name.
    pub name: String,
    /// Declared states, in file order. `unknown` is not among them.
    pub states: Vec<String>,
    /// Declared settings, in file order: a [`SettingId`] is an index into
    /// it (Goal 13). None for the tool.
    pub settings: Vec<ResolvedSetting>,
    /// The file's `on_abort`, as written.
    pub on_abort: Option<NodeDef>,
    /// The file's `definitions`, as written and checked (Goal 23). For the
    /// trials alone.
    pub definitions: Vec<Definition>,
    /// In file order; a [`BehaviorId`] is an index into it.
    pub behaviors: Vec<ResolvedBehavior>,
}

/// What a state of an owner means (Goal 23, D222).
#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    pub state: StateId,
    pub claim: Claim,
    pub def: ClaimDef,
}

impl OwnerBehaviors {
    /// What `state` means, if the file says so.
    pub fn definition(&self, state: StateId) -> Option<&Definition> {
        self.definitions.iter().find(|d| d.state == state)
    }

    /// The owner's file as written: its states and each behavior's
    /// definition.
    pub fn file(&self) -> FileDef {
        FileDef {
            states: self.states.clone(),
            settings: self.settings.iter().map(|s| s.def.clone()).collect(),
            on_abort: self.on_abort.clone(),
            definitions: self
                .definitions
                .iter()
                .filter_map(|d| {
                    let state = self.states.get(usize::from(d.state.0))?;
                    Some((state.clone(), d.def.clone()))
                })
                .collect(),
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

    pub fn setting(&self, name: &str) -> Option<SettingId> {
        let n = self.settings.iter().position(|s| s.name == name)?;
        u8::try_from(n).ok().map(SettingId)
    }

    /// `values`, one per setting in order, as the cyclic task takes them:
    /// a time in ms (D142).
    pub fn task_numbers(&self, values: &[f64]) -> Vec<f64> {
        self.settings
            .iter()
            .zip(values)
            .map(|(s, v)| match s.kind {
                SettingKind::Time => v * 1000.0,
                SettingKind::Float { .. } => *v,
            })
            .collect()
    }

    /// Every setting's default, as the cyclic task takes them: what a
    /// system reads until a settings file's values are loaded.
    pub fn default_numbers(&self) -> Vec<f64> {
        let defaults: Vec<f64> = self.settings.iter().map(|s| s.default).collect();
        self.task_numbers(&defaults)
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
                settings: o.settings.iter().map(|s| s.name.clone()).collect(),
                behaviors: o
                    .behaviors
                    .iter()
                    .map(|b| BehaviorDescription {
                        name: b.name.clone(),
                        title: b.title.clone(),
                        nodes: b.titles.clone(),
                        tree: b.tree.clone(),
                        params: b.recipe.as_ref().map_or_else(Vec::new, |r| {
                            r.params
                                .iter()
                                .map(|p| vc_api::behavior::ParamDescription {
                                    name: p.name.clone(),
                                    options: match &p.kind {
                                        ParamKind::Choice { options } => {
                                            options.iter().map(|(o, _)| o.clone()).collect()
                                        }
                                        _ => Vec::new(),
                                    },
                                })
                                .collect()
                        }),
                        passes: b.passes,
                        interruptible: b.interruptible,
                        has_on_abort: b.tree.on_abort().is_some(),
                        windows: b.windows.clone(),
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
                recipes: file.behaviors.iter().map(|b| b.recipe.is_some()).collect(),
                settings: file.settings.iter().map(|s| s.name.clone()).collect(),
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
                settings: Vec::new(),
                on_abort: None,
                definitions: Vec::new(),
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

    /// `{ "param": "<name>" }` or `{ "setting": "<name>" }` at `key`, if
    /// that is what is there, as a [`Number`] with no value.
    fn named_at<T>(&self, key: &str) -> Result<Option<Number<T>>, BehaviorProblem> {
        let Some(value @ Value::Object(_)) = self.map.get(key) else {
            return Ok(None);
        };
        let at = Object::new(
            value,
            &format!("{}{key}.", self.prefix),
            &["param", "setting"],
        )?;
        match (at.string("param")?, at.string("setting")?) {
            (Some(param), None) => Ok(Some(Number::Param { param })),
            (None, Some(setting)) => Ok(Some(Number::Setting { setting })),
            (Some(_), Some(_)) => Err(at.bad("setting", "give `param` or `setting`, not both")),
            (None, None) => Err(at.bad(
                "param",
                "missing; name a parameter of the recipe, or `setting` and a setting of the \
                 system",
            )),
        }
    }

    /// A whole number, or a parameter or setting in its place.
    fn whole_or_param(&self, key: &str) -> Result<Option<Number<u64>>, BehaviorProblem> {
        if let Some(named) = self.named_at(key)? {
            return Ok(Some(named));
        }
        match self.map.get(key) {
            None => Ok(None),
            Some(v) => v.as_u64().map(|v| Some(Number::Value(v))).ok_or_else(|| {
                self.bad(
                    key,
                    "must be a whole number, zero or above, `{ \"param\": … }`, or \
                     `{ \"setting\": … }`",
                )
            }),
        }
    }

    /// A number, or a parameter or setting in its place.
    fn number_or_param(&self, key: &str) -> Result<Option<Number<f64>>, BehaviorProblem> {
        if let Some(named) = self.named_at(key)? {
            return Ok(Some(named));
        }
        match self.map.get(key) {
            None => Ok(None),
            Some(v) => v.as_f64().map(|v| Some(Number::Value(v))).ok_or_else(|| {
                self.bad(
                    key,
                    "must be a number, `{ \"param\": … }`, or `{ \"setting\": … }`",
                )
            }),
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
    let file = Object::new(
        &value,
        "",
        &["states", "settings", "on_abort", "definitions", "behaviors"],
    )?;
    let mut out = FileDef::default();
    for (n, state) in file.list("states")?.unwrap_or(&[]).iter().enumerate() {
        let Value::String(state) = state else {
            return Err(problem(format!("states[{n}]"), "must be text in quotes"));
        };
        out.states.push(state.clone());
    }
    for (n, item) in file.list("settings")?.unwrap_or(&[]).iter().enumerate() {
        let s = Object::new(
            item,
            &format!("settings[{n}]."),
            &["name", "title", "type", "unit", "min", "max", "default"],
        )?;
        out.settings.push(SettingDef {
            name: s.string("name")?.ok_or_else(|| s.bad("name", "missing"))?,
            title: s.string("title")?,
            kind: s
                .string("type")?
                .ok_or_else(|| s.bad("type", "missing; use \"float\" or \"time\""))?,
            unit: s.string("unit")?,
            min: s.number("min")?,
            max: s.number("max")?,
            default: s.number("default")?,
        });
    }
    if let Some(value) = file.map.get("on_abort") {
        out.on_abort = Some(parse_node(value, &mut NodePath::on_abort())?);
    }
    match file.map.get("definitions") {
        None => {}
        Some(Value::Object(all)) => {
            for (state, value) in all {
                let claim = parse_claim(value, &format!("definitions.{state}"))?;
                out.definitions.push((state.clone(), claim));
            }
            // Always in one order, whatever the file's: a save changes no
            // line that nobody changed.
            let place = |state: &String| out.states.iter().position(|s| s == state);
            out.definitions
                .sort_by_key(|(state, _)| place(state).unwrap_or(usize::MAX));
        }
        Some(_) => {
            return Err(problem(
                "definitions",
                "must be an object with a key for each state, `{ … }`",
            ));
        }
    }
    for (n, value) in file.list("behaviors")?.unwrap_or(&[]).iter().enumerate() {
        let prefix = format!("behaviors[{n}].");
        let behavior = Object::new(
            value,
            &prefix,
            &[
                "name",
                "title",
                "on_device_fault",
                "interruptible",
                "recipe",
                "log",
                "results",
                "root",
                "on_abort",
                "rest",
            ],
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
        let recipe = match behavior.map.get("recipe") {
            None => None,
            Some(value) => Some(parse_shape(value).map_err(named)?),
        };
        let log = match behavior.map.get("log") {
            None => None,
            Some(value) => Some(parse_log(value).map_err(named)?),
        };
        let on_abort = match behavior.map.get("on_abort") {
            None => None,
            Some(value) => Some(parse_node(value, &mut NodePath::on_abort()).map_err(named)?),
        };
        let rest = match behavior.map.get("rest") {
            None => None,
            Some(value) => Some(parse_claim(value, "rest").map_err(named)?),
        };
        let results = match behavior.list("results").map_err(named)? {
            None => Vec::new(),
            Some(items) => items
                .iter()
                .enumerate()
                .map(|(n, item)| parse_result(item, n))
                .collect::<Result<_, _>>()
                .map_err(named)?,
        };
        out.behaviors.push(BehaviorDef {
            title: behavior.string("title").map_err(named)?,
            on_device_fault: behavior.string("on_device_fault").map_err(named)?,
            interruptible: behavior.boolean("interruptible").map_err(named)?,
            recipe,
            log,
            results,
            root: parse_node(root, &mut NodePath::default()).map_err(named)?,
            on_abort,
            rest,
            name: name.clone(),
        });
    }
    Ok(out)
}

/// A definition or a `rest` as written, at `key`.
fn parse_claim(value: &Value, key: &str) -> Result<ClaimDef, BehaviorProblem> {
    let claim = Object::new(value, &format!("{key}."), &["conditions", "none"])?;
    match (claim.list("conditions")?, claim.string("none")?) {
        (Some(items), None) => {
            let item = |(n, item)| parse_condition(item, &format!("{key}.conditions[{n}]."));
            let all: Result<_, _> = items.iter().enumerate().map(item).collect();
            Ok(ClaimDef::Conditions(all?))
        }
        (None, Some(why)) => Ok(ClaimDef::None(why)),
        (Some(_), Some(_)) => Err(claim.bad("none", "give `conditions` or `none`, not both")),
        (None, None) => Err(claim.bad(
            "conditions",
            "missing; give `conditions`, or `none` and the reason",
        )),
    }
}

/// One of `results` as written. Keys are named from `results[n].`.
fn parse_result(value: &Value, n: usize) -> Result<ResultDef, BehaviorProblem> {
    let r = Object::new(
        value,
        &format!("results[{n}]."),
        &[
            "name",
            "title",
            "kind",
            "variable",
            "window",
            "unit",
            "min",
            "max",
            "subtract",
            "volume",
            "temperature",
            "reference_c",
            "expected",
            "tolerance_pct",
        ],
    )?;
    let needed = |key: &str, text: &str| -> Result<String, BehaviorProblem> {
        r.string(key)?.ok_or_else(|| r.bad(key, text))
    };
    Ok(ResultDef {
        name: needed("name", "missing")?,
        title: r.string("title")?,
        kind: needed("kind", "missing; use \"rate\" or \"flow\"")?,
        variable: needed("variable", "missing; name an entry of the behavior's `log`")?,
        window: needed("window", "missing; name a window of the behavior")?,
        unit: r.string("unit")?,
        min: r.number_or_param("min")?,
        max: r.number_or_param("max")?,
        subtract: r.string("subtract")?,
        volume: r.number_or_param("volume")?,
        temperature: r.number_or_param("temperature")?,
        reference_c: r.number("reference_c")?,
        expected: r.number_or_param("expected")?,
        tolerance_pct: r.number_or_param("tolerance_pct")?,
    })
}

/// A `log` as written. Keys are named from `log.`, such as
/// `log.entries[2].variable`.
fn parse_log(value: &Value) -> Result<LogDef, BehaviorProblem> {
    let log = Object::new(value, "log.", &["period_ms", "held_period_ms", "entries"])?;
    let mut out = LogDef {
        period_ms: log.whole("period_ms")?,
        held_period_ms: log.whole("held_period_ms")?,
        entries: Vec::new(),
    };
    let entries = log
        .list("entries")?
        .ok_or_else(|| log.bad("entries", "missing; list the readings to record"))?;
    for (n, item) in entries.iter().enumerate() {
        let entry = Object::new(item, &format!("log.entries[{n}]."), &["variable", "title"])?;
        out.entries.push(LogEntryDef {
            variable: entry.string("variable")?.ok_or_else(|| {
                entry.bad(
                    "variable",
                    "missing; name a reading of a device, `<device>.<reading>`",
                )
            })?,
            title: entry.string("title")?,
        });
    }
    Ok(out)
}

/// A `recipe` as written. Keys are named from `recipe.`, such as
/// `recipe.step[1].min`.
fn parse_shape(value: &Value) -> Result<ShapeDef, BehaviorProblem> {
    let shape = Object::new(value, "recipe.", &["max_steps", "run", "step"])?;
    let mut out = ShapeDef {
        max_steps: shape.whole("max_steps")?,
        ..ShapeDef::default()
    };
    for (list, into) in [("run", &mut out.run), ("step", &mut out.step)] {
        for (n, item) in shape.list(list)?.unwrap_or(&[]).iter().enumerate() {
            let p = Object::new(
                item,
                &format!("recipe.{list}[{n}]."),
                &[
                    "name", "title", "type", "unit", "min", "max", "options", "default",
                ],
            )?;
            let options = match p.list("options")? {
                None => None,
                Some(items) => {
                    let mut options = Vec::new();
                    for (k, item) in items.iter().enumerate() {
                        let o = Object::new(
                            item,
                            &format!("recipe.{list}[{n}].options[{k}]."),
                            &["name", "title"],
                        )?;
                        options.push(OptionDef {
                            name: o.string("name")?.ok_or_else(|| o.bad("name", "missing"))?,
                            title: o.string("title")?,
                        });
                    }
                    Some(options)
                }
            };
            let default = match p.map.get("default") {
                None => None,
                Some(Value::String(s)) => Some(DefaultDef::Name(s.clone())),
                Some(v) => Some(DefaultDef::Number(v.as_f64().ok_or_else(|| {
                    p.bad("default", "must be a number, or an option's name in quotes")
                })?)),
            };
            into.push(ShapeParamDef {
                name: p.string("name")?.ok_or_else(|| p.bad("name", "missing"))?,
                title: p.string("title")?,
                kind: p.string("type")?.ok_or_else(|| {
                    p.bad("type", "missing; use \"float\", \"time\", or \"choice\"")
                })?,
                unit: p.string("unit")?,
                min: p.number("min")?,
                max: p.number("max")?,
                options,
                default,
            });
        }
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
    "while",
    "grace_ms",
    "max_retries",
    "on_hold",
    "child",
    "window",
];

/// One condition as written, its keys named from `prefix`.
fn parse_condition(item: &Value, prefix: &str) -> Result<ConditionDef, BehaviorProblem> {
    let c = Object::new(
        item,
        prefix,
        &[
            "device",
            "signal",
            "system",
            "state",
            "below",
            "above",
            "temperature_below",
            "temperature_above",
            "position",
            "on",
            "param",
            "is",
        ],
    )?;
    Ok(ConditionDef {
        device: c.string("device")?,
        signal: c.string("signal")?,
        system: c.string("system")?,
        state: c.string("state")?,
        below: c.number_or_param("below")?,
        above: c.number_or_param("above")?,
        temperature_below: c.number_or_param("temperature_below")?,
        temperature_above: c.number_or_param("temperature_above")?,
        position: c.whole("position")?,
        on: c.boolean("on")?,
        param: c.string("param")?,
        is: c.string("is")?,
    })
}

fn parse_node(value: &Value, path: &mut NodePath) -> Result<NodeDef, BehaviorProblem> {
    let here = |p: BehaviorProblem, path: &NodePath| BehaviorProblem {
        node: Some(path.clone()),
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
            ms: node.whole_or_param("ms")?,
            timeout_ms: node.whole_or_param("timeout_ms")?,
            state: node.string("state")?,
            system: node.string("system")?,
            behavior: node.string("behavior")?,
            grace_ms: node.whole("grace_ms")?,
            max_retries: node.whole("max_retries")?,
            window: node.string("window")?,
            ..NodeDef::default()
        };
        for list in ["conditions", "while"] {
            if let Some(items) = node.list(list)? {
                let conditions = items
                    .iter()
                    .enumerate()
                    .map(|(n, item)| parse_condition(item, &format!("{list}[{n}].")))
                    .collect::<Result<Vec<_>, _>>()?;
                match list {
                    "conditions" => def.conditions = Some(conditions),
                    _ => def.while_ = Some(conditions),
                }
            }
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
                    value: c.number_or_param("value")?,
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
            path.push(PathStep::Child(n));
            children.push(parse_node(item, path)?);
            path.pop();
        }
        def.children = Some(children);
    }
    for (key, step) in [
        ("child", PathStep::HoldChild),
        ("on_hold", PathStep::OnHold),
    ] {
        let Some(item) = node.map.get(key) else {
            continue;
        };
        if !item.is_object() {
            return Err(here(
                node.bad(key, "must be one node, `{ \"kind\": … }`"),
                path,
            ));
        }
        path.push(step);
        let parsed = Box::new(parse_node(item, path)?);
        path.pop();
        match step {
            PathStep::HoldChild => def.child = Some(parsed),
            _ => def.on_hold = Some(parsed),
        }
    }
    Ok(def)
}

// Stage 2: names resolved, rules checked, trees compiled.

/// What one system's file declares, for the tool's behaviors to name.
#[derive(Clone, Debug, Default)]
struct Known {
    states: Vec<String>,
    behaviors: Vec<String>,
    /// For each behavior, whether it declares a recipe.
    recipes: Vec<bool>,
    /// Its settings' names (Goal 13).
    settings: Vec<String>,
}

struct Scope<'a> {
    devices: &'a ResolvedDevices,
    bus: &'a ResolvedBus,
    cycle: BusDuration,
    /// Indexed like `devices.systems`.
    known: &'a [Known],
}

/// Lower-case letters, digits, and `_`.
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

const NAME_RULE: &str = "a name is lower-case letters, digits, and `_`";

/// `5 to 150 sccm`.
fn range_text(lo: f64, hi: f64, unit: Option<&str>) -> String {
    match unit {
        Some(unit) => format!("{lo} to {hi} {unit}"),
        None => format!("{lo} to {hi}"),
    }
}

impl Scope<'_> {
    /// A behavior's `recipe`, checked on its own: names, types, limits,
    /// defaults, and the fixed numbers (D98). Its tree is checked against
    /// it afterwards.
    fn shape(
        &self,
        owner: Owner,
        def: Option<&ShapeDef>,
    ) -> Result<Option<ResolvedShape>, BehaviorProblem> {
        let Some(def) = def else {
            return Ok(None);
        };
        if owner == Owner::Tool {
            return Err(problem(
                "recipe",
                "a tool behavior has no recipe; a system behavior declares one, and a tool \
                 behavior passes a recipe on to it (D97)",
            ));
        }
        if def.run.is_empty() && def.step.is_empty() {
            return Err(problem(
                "recipe",
                "no parameters; give at least one in `run` or `step`",
            ));
        }
        for (list, params, most) in [
            ("run", &def.run, MAX_RUN_PARAMS),
            ("step", &def.step, MAX_STEP_PARAMS),
        ] {
            if params.len() > most {
                return Err(problem(
                    format!("recipe.{list}"),
                    format!(
                        "{} parameters; a recipe can have at most {most} {list} parameters",
                        params.len()
                    ),
                ));
            }
        }
        let max_steps = match def.max_steps {
            None => MAX_STEPS,
            Some(0) => return Err(problem("recipe.max_steps", "must be at least 1")),
            Some(n) if n > MAX_STEPS as u64 => {
                return Err(problem(
                    "recipe.max_steps",
                    format!("{n}; a recipe can have at most {MAX_STEPS} steps"),
                ));
            }
            Some(n) => n as usize,
        };
        let mut params: Vec<ResolvedParam> = Vec::new();
        let lists = [
            ("run", ParamScope::Run, &def.run),
            ("step", ParamScope::Step, &def.step),
        ];
        for (list, scope, defs) in lists {
            for (n, p) in defs.iter().enumerate() {
                let at = format!("recipe.{list}[{n}]");
                params.push(self.param(&at, scope, p, &params)?);
            }
        }
        Ok(Some(ResolvedShape {
            // At most MAX_STEPS, so it fits.
            max_steps: max_steps as u8,
            params,
        }))
    }

    /// A behavior's `log`, checked against its own system's devices and
    /// the bus cycle (D133, D134).
    fn log(
        &self,
        owner: Owner,
        def: Option<&LogDef>,
    ) -> Result<Option<ResolvedLog>, BehaviorProblem> {
        let Some(def) = def else {
            return Ok(None);
        };
        let system = match owner {
            Owner::Tool => {
                return Err(problem(
                    "log",
                    "a tool behavior has no log; it names no device. Give the log to the \
                     system behavior it runs (D133)",
                ));
            }
            Owner::System(n) => &self.devices.systems[usize::from(n)],
        };
        let cycle_ns = self.cycle.as_nanos().max(1);
        let cycle_ms = cycle_ns / 1_000_000;
        // A period in ms and in whole cycles, from one cycle to 60 s.
        let period = |key: &str, ms: Option<u64>, default: u64| {
            let ms = ms.unwrap_or(default);
            let key = format!("log.{key}");
            let ns = BusDuration::from_millis(ms).as_nanos();
            if ns < cycle_ns || ms > MAX_LOG_PERIOD_MS {
                return Err(problem(
                    key,
                    format!(
                        "{ms} ms; a period is from one cycle ({cycle_ms} ms) to \
                         {MAX_LOG_PERIOD_MS} ms"
                    ),
                ));
            }
            if ns % cycle_ns != 0 {
                return Err(problem(
                    key,
                    format!("{ms} ms is not a whole number of cycles ({cycle_ms} ms)"),
                ));
            }
            // 60 000 cycles of a 1 ms bus at most, so it fits.
            Ok((ms, u32::try_from(ns / cycle_ns).unwrap_or(u32::MAX)))
        };
        let (period_ms, period_cycles) = period("period_ms", def.period_ms, LOG_PERIOD_MS)?;
        let (held_period_ms, held_period_cycles) =
            period("held_period_ms", def.held_period_ms, LOG_HELD_PERIOD_MS)?;
        if def.entries.is_empty() {
            return Err(problem(
                "log.entries",
                "empty; give at least one reading, or leave `log` out",
            ));
        }
        if def.entries.len() > MAX_LOG_ENTRIES {
            return Err(problem(
                "log.entries",
                format!(
                    "{} entries; a log can have at most {MAX_LOG_ENTRIES}",
                    def.entries.len()
                ),
            ));
        }
        let devices = &self.devices.devices;
        let mut entries: Vec<ResolvedLogEntry> = Vec::with_capacity(def.entries.len());
        for (n, e) in def.entries.iter().enumerate() {
            let key = |k: &str| format!("log.entries[{n}].{k}");
            let bad = |text: String| problem(key("variable"), format!("`{}`: {text}", e.variable));
            let Some((device, reading)) = e.variable.rsplit_once('.') else {
                return Err(bad(
                    "name a reading of a device, `<device>.<reading>`".to_owned()
                ));
            };
            let found = if device.contains('.') {
                devices.iter().position(|d| d.full_name() == device)
            } else {
                system
                    .devices
                    .iter()
                    .copied()
                    .find(|&i| devices[i].name == device)
            };
            let Some(index) = found else {
                let elsewhere = devices.iter().any(|d| d.name == device);
                return Err(bad(if elsewhere {
                    format!(
                        "there is no device `{device}` in system `{}`; a log records its own \
                         system's devices (D133)",
                        system.name
                    )
                } else {
                    format!("there is no device `{device}`")
                }));
            };
            let d = &devices[index];
            if d.system.as_deref() != Some(system.name.as_str()) {
                return Err(bad(format!(
                    "`{device}` is in another system; a log records its own system's devices \
                     (D133)"
                )));
            }
            let kind = d.kind();
            let readings = kind.readings();
            let Some(reading) = Reading::of_name(reading).filter(|r| readings.contains(r)) else {
                let names: Vec<&str> = readings.iter().map(|r| r.name()).collect();
                return Err(bad(if names.is_empty() {
                    format!("`{}` has no readings", d.name)
                } else {
                    format!(
                        "`{}` has no reading `{reading}`; it has {}",
                        d.name,
                        names.join(", ")
                    )
                }));
            };
            let name = format!("{}.{}", d.name, reading.name());
            if entries.iter().any(|x| x.name == name) {
                return Err(bad(format!("`{name}` is in the log twice")));
            }
            if e.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
                return Err(problem(key("title"), "empty; leave it out"));
            }
            entries.push(ResolvedLogEntry {
                title: e
                    .title
                    .clone()
                    .unwrap_or_else(|| format!("{} {}", d.name, reading.title())),
                unit: reading.unit().or(d.unit()).map(str::to_owned),
                // At most 65 536 devices, so it fits.
                device: DeviceId(index as u16),
                reading,
                name,
            });
        }
        let compiled: Vec<LogEntry> = entries
            .iter()
            .map(|e| LogEntry {
                device: e.device,
                reading: e.reading,
            })
            .collect();
        // The checks above are what `new` asks; this is only a backstop.
        let spec = LogSpec::new(&compiled, period_cycles, held_period_cycles)
            .ok_or_else(|| problem("log", "does not fit the cyclic task's log"))?;
        Ok(Some(ResolvedLog {
            spec,
            period_ms,
            period_cycles,
            held_period_ms,
            held_period_cycles,
            entries,
        }))
    }

    /// One parameter of a shape at `at` (`recipe.step[1]`), with the ones
    /// before it.
    fn param(
        &self,
        at: &str,
        scope: ParamScope,
        p: &ShapeParamDef,
        before: &[ResolvedParam],
    ) -> Result<ResolvedParam, BehaviorProblem> {
        let key = |k: &str| format!("{at}.{k}");
        if !valid_name(&p.name) {
            return Err(problem(key("name"), format!("`{}`: {NAME_RULE}", p.name)));
        }
        if scope == ParamScope::Step && p.name == "name" {
            return Err(problem(
                key("name"),
                "`name` is a step's own name in a recipe; call the parameter something else",
            ));
        }
        if before.iter().any(|b| b.name == p.name) {
            return Err(problem(
                key("name"),
                format!("`{}` is used twice in this recipe", p.name),
            ));
        }
        if p.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
            return Err(problem(key("title"), "empty; leave it out"));
        }
        // What does not go with each type.
        let refuse = |keys: &[(&str, bool)], text: &str| match keys.iter().find(|(_, g)| *g) {
            Some((k, _)) => Err(problem(key(k), format!("{text} (`{}`)", p.name))),
            None => Ok(()),
        };
        let unit = ("unit", p.unit.is_some());
        let limits = [("min", p.min.is_some()), ("max", p.max.is_some())];
        let options = ("options", p.options.is_some());
        let default = p
            .default
            .as_ref()
            .ok_or_else(|| problem(key("default"), "missing; a new recipe starts with it"))?;
        let number = |default: &DefaultDef| match default {
            DefaultDef::Number(v) => Ok(*v),
            DefaultDef::Name(_) => Err(problem(key("default"), "must be a number")),
        };
        // `min` and `max` of a `float` or a `time`.
        let bounds = || -> Result<(f64, f64), BehaviorProblem> {
            let side = |k: &str, v: Option<f64>| match v {
                None => Err(problem(key(k), "missing")),
                Some(v) if !v.is_finite() => Err(problem(key(k), "must be a finite number")),
                Some(v) => Ok(v),
            };
            let (lo, hi) = (side("min", p.min)?, side("max", p.max)?);
            if lo > hi {
                return Err(problem(key("min"), format!("{lo} is above `max` ({hi})")));
            }
            Ok((lo, hi))
        };
        let (kind, limits, default) = match p.kind.as_str() {
            "float" => {
                refuse(&[options], "applies only to a `choice`")?;
                if p.unit.as_deref().is_some_and(|u| u.trim().is_empty()) {
                    return Err(problem(key("unit"), "empty; leave it out"));
                }
                let (lo, hi) = bounds()?;
                let v = number(default)?;
                if !(lo..=hi).contains(&v) {
                    return Err(problem(
                        key("default"),
                        format!(
                            "{v} is outside the limits, {}",
                            range_text(lo, hi, p.unit.as_deref())
                        ),
                    ));
                }
                let unit = p.unit.clone();
                (ParamKind::Float { unit }, Some((lo, hi)), v)
            }
            "time" => {
                refuse(&[options], "applies only to a `choice`")?;
                refuse(&[unit], "a time is in seconds and has no `unit`")?;
                let (lo, hi) = bounds()?;
                let cycle = self.scope_cycle_s();
                if lo < cycle {
                    return Err(problem(
                        key("min"),
                        format!(
                            "{lo} s is below one cycle ({} ms); a tree is ticked once a cycle",
                            cycle * 1000.0
                        ),
                    ));
                }
                let v = number(default)?;
                if !(lo..=hi).contains(&v) {
                    return Err(problem(
                        key("default"),
                        format!(
                            "{v} is outside the limits, {}",
                            range_text(lo, hi, Some("s"))
                        ),
                    ));
                }
                (ParamKind::Time, Some((lo, hi)), v)
            }
            "choice" => {
                refuse(&[unit], "applies only to a `float`")?;
                refuse(&limits, "applies only to a `float` or a `time`")?;
                let defs = p.options.as_deref().ok_or_else(|| {
                    problem(key("options"), "missing; a choice lists its options")
                })?;
                if !(2..=MAX_OPTIONS).contains(&defs.len()) {
                    return Err(problem(
                        key("options"),
                        format!("{} options; a choice has 2 to {MAX_OPTIONS}", defs.len()),
                    ));
                }
                let mut options: Vec<(String, Option<String>)> = Vec::new();
                for (k, o) in defs.iter().enumerate() {
                    let okey = |x: &str| key(&format!("options[{k}].{x}"));
                    if !valid_name(&o.name) {
                        return Err(problem(okey("name"), format!("`{}`: {NAME_RULE}", o.name)));
                    }
                    if options.iter().any(|(name, _)| *name == o.name) {
                        return Err(problem(
                            okey("name"),
                            format!("`{}` is listed twice", o.name),
                        ));
                    }
                    if o.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
                        return Err(problem(okey("title"), "empty; leave it out"));
                    }
                    options.push((o.name.clone(), o.title.clone()));
                }
                let DefaultDef::Name(name) = default else {
                    return Err(problem(
                        key("default"),
                        "must be an option's name in quotes",
                    ));
                };
                let n = options.iter().position(|(o, _)| o == name).ok_or_else(|| {
                    problem(
                        key("default"),
                        format!(
                            "`{name}` is not one of the options; {}",
                            options_text(&options)
                        ),
                    )
                })?;
                (ParamKind::Choice { options }, None, n as f64)
            }
            other => {
                return Err(problem(
                    key("type"),
                    format!("there is no type `{other}`; use \"float\", \"time\", or \"choice\""),
                ));
            }
        };
        Ok(ResolvedParam {
            name: p.name.clone(),
            title: p.title.clone(),
            scope,
            range: limits.filter(|_| matches!(kind, ParamKind::Float { .. })),
            kind,
            limits,
            default,
            narrowed_by: Vec::new(),
            bindings: Vec::new(),
        })
    }

    /// A system's `settings`, checked on their own: names, types, limits,
    /// and defaults (Goal 13, D141). Where the trees read them is checked
    /// with the trees.
    fn settings(
        &self,
        owner: Owner,
        defs: &[SettingDef],
    ) -> Result<Vec<ResolvedSetting>, BehaviorProblem> {
        if defs.is_empty() {
            return Ok(Vec::new());
        }
        if owner == Owner::Tool {
            return Err(problem(
                "settings",
                "the tool has no settings; a system declares its own in its file",
            ));
        }
        if defs.len() > MAX_SETTINGS {
            return Err(problem(
                "settings",
                format!(
                    "{} settings; a system can have at most {MAX_SETTINGS}",
                    defs.len()
                ),
            ));
        }
        let mut out: Vec<ResolvedSetting> = Vec::new();
        for (n, s) in defs.iter().enumerate() {
            let key = |k: &str| format!("settings[{n}].{k}");
            if !valid_name(&s.name) {
                return Err(problem(key("name"), format!("`{}`: {NAME_RULE}", s.name)));
            }
            if out.iter().any(|o| o.name == s.name) {
                return Err(problem(
                    key("name"),
                    format!("`{}` is declared twice", s.name),
                ));
            }
            if s.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
                return Err(problem(key("title"), "empty; leave it out"));
            }
            let side = |k: &str, v: Option<f64>| match v {
                None => Err(problem(key(k), "missing")),
                Some(v) if !v.is_finite() => Err(problem(key(k), "must be a finite number")),
                Some(v) => Ok(v),
            };
            let (lo, hi) = (side("min", s.min)?, side("max", s.max)?);
            if lo > hi {
                return Err(problem(key("min"), format!("{lo} is above `max` ({hi})")));
            }
            let kind = match s.kind.as_str() {
                "float" => {
                    if s.unit.as_deref().is_some_and(|u| u.trim().is_empty()) {
                        return Err(problem(key("unit"), "empty; leave it out"));
                    }
                    SettingKind::Float {
                        unit: s.unit.clone(),
                    }
                }
                "time" => {
                    if s.unit.is_some() {
                        return Err(problem(
                            key("unit"),
                            format!("a time is in seconds and has no `unit` (`{}`)", s.name),
                        ));
                    }
                    let cycle = self.scope_cycle_s();
                    if lo < cycle {
                        return Err(problem(
                            key("min"),
                            format!(
                                "{lo} s is below one cycle ({} ms); a tree is ticked once a \
                                 cycle",
                                cycle * 1000.0
                            ),
                        ));
                    }
                    SettingKind::Time
                }
                other => {
                    return Err(problem(
                        key("type"),
                        format!("there is no setting type `{other}`; use \"float\" or \"time\""),
                    ));
                }
            };
            let default = s.default.ok_or_else(|| {
                problem(
                    key("default"),
                    "missing; a setting has it until one is saved",
                )
            })?;
            let unit = match &kind {
                SettingKind::Float { unit } => unit.as_deref(),
                SettingKind::Time => Some("s"),
            };
            if !(lo..=hi).contains(&default) {
                return Err(problem(
                    key("default"),
                    format!(
                        "{default} is outside the limits, {}",
                        range_text(lo, hi, unit)
                    ),
                ));
            }
            out.push(ResolvedSetting {
                name: s.name.clone(),
                title: s.title.clone(),
                kind,
                limits: (lo, hi),
                default,
                bindings: Vec::new(),
                def: s.clone(),
            });
        }
        Ok(out)
    }

    /// One cycle in seconds.
    fn scope_cycle_s(&self) -> f64 {
        self.cycle.as_nanos() as f64 / 1e9
    }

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
        let mut settings = self.settings(owner, &file.settings)?;
        // The file's `on_abort` is checked once here, so its problems name
        // no behavior; each behavior then compiles it into its own tree.
        if let Some(on_abort) = &file.on_abort {
            let mut check = self.check(owner, &file.states, &settings, None);
            check.start_on_abort(true);
            check.node(on_abort)?;
        }
        let mut definitions: Vec<Definition> = Vec::new();
        for (state, def) in &file.definitions {
            let key = format!("definitions.{state}");
            let Some(n) = file.states.iter().position(|s| s == state) else {
                return Err(problem(key, format!("`{state}` is not among `states`")));
            };
            let mut check = self.check(owner, &file.states, &settings, None);
            definitions.push(Definition {
                // At most MAX_STATES, so it fits.
                state: StateId(n as u8),
                claim: check.claim(&key, def)?,
                def: def.clone(),
            });
        }
        let mut behaviors = Vec::new();
        // Where each behavior reads a setting on a device, kept for after.
        let mut bound: Vec<(SettingId, String, Binding)> = Vec::new();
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
            let shape = self.shape(owner, def.recipe.as_ref()).map_err(named)?;
            let log = self.log(owner, def.log.as_ref()).map_err(named)?;
            let mut check = self.check(owner, &file.states, &settings, shape);
            let spec = check.node(&def.root).map_err(named)?;
            let (on_abort, from_file) = match &def.on_abort {
                Some(own) => (Some(own), false),
                None => (file.on_abort.as_ref(), true),
            };
            let abort_spec = match on_abort {
                Some(on_abort) => {
                    check.start_on_abort(from_file);
                    Some(check.node(on_abort).map_err(named)?)
                }
                None => None,
            };
            let tree = Tree::build_with(spec, abort_spec).map_err(|e| {
                let def = match (e.on_abort, on_abort) {
                    (true, Some(on_abort)) => on_abort,
                    _ => &def.root,
                };
                named(BehaviorProblem {
                    node: Some(engine_path(def, e.on_abort, &e.path)),
                    key: None,
                    ..problem("", e.problem.to_string())
                })
            })?;
            let results = check.results(&def.results, log.as_ref()).map_err(named)?;
            let rest = match (&def.rest, owner) {
                (None, _) => None,
                (Some(_), Owner::Tool) => {
                    return Err(named(problem(
                        "rest",
                        "applies only to a system's behavior: when the tool's fails, the \
                         `rest` of the system behavior that ran is what has to hold",
                    )));
                }
                (Some(rest), _) => {
                    let mut check = self.check(owner, &file.states, &settings, None);
                    Some(check.claim("rest", rest).map_err(named)?)
                }
            };
            let recipe = check.finish(def.recipe.as_ref()).map_err(named)?;
            bound.extend(
                check
                    .setting_binds
                    .drain(..)
                    .map(|(id, b)| (id, def.name.clone(), b)),
            );
            behaviors.push(ResolvedBehavior {
                name: def.name.clone(),
                title: def.title.clone(),
                ignore_device_faults,
                interruptible: def.interruptible.unwrap_or(true),
                tree,
                titles: check.titles,
                recipe,
                passes: check.passes.map(|(target, _)| target),
                windows: std::mem::take(&mut check.windows),
                results,
                rest,
                log,
                def: def.clone(),
            });
        }
        for (id, behavior, binding) in bound {
            settings[usize::from(id.0)]
                .bindings
                .push((behavior, binding));
        }
        Ok(OwnerBehaviors {
            owner,
            name: name.to_owned(),
            states: file.states.clone(),
            settings,
            on_abort: file.on_abort.clone(),
            definitions,
            behaviors,
        })
    }

    /// A check of one behavior's trees, from its root.
    fn check<'b>(
        &'b self,
        owner: Owner,
        states: &'b [String],
        settings: &'b [ResolvedSetting],
        shape: Option<ResolvedShape>,
    ) -> Check<'b> {
        Check {
            scope: self,
            owner,
            states,
            settings,
            setting_binds: Vec::new(),
            windows: Vec::new(),
            window_in_steps: Vec::new(),
            path: NodePath::default(),
            titles: Vec::new(),
            reads: shape
                .as_ref()
                .map_or_else(Vec::new, |s| vec![0; s.params.len()]),
            shape,
            in_steps: false,
            steps: 0,
            passes: None,
            rest: None,
            file_on_abort: false,
            parallels: 0,
            in_hold: false,
        }
    }
}

/// The keys each kind takes, besides `kind` and `title`.
fn keys_of(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "sequence" | "selector" | "parallel" | "all" | "invert" | "steps" => &["children"],
        "hold" => &["max_retries", "on_hold", "child"],
        "repeat" => &["children", "times", "forever"],
        "success" | "failure" => &[],
        "wait" => &["ms", "while", "grace_ms", "window"],
        "check" => &["conditions"],
        "wait_until" => &["conditions", "timeout_ms"],
        "set_state" => &["state"],
        "command" => &["commands", "timeout_ms"],
        "run" => &["system", "behavior"],
        _ => return None,
    })
}

const KINDS: &str = "sequence, selector, parallel, all, hold, repeat, invert, steps, success, \
                     failure, wait, check, wait_until, set_state, command, run";

type TreeSpec = Spec<Leaf, Condition>;

struct Check<'a> {
    scope: &'a Scope<'a>,
    owner: Owner,
    states: &'a [String],
    /// The system's settings (Goal 13).
    settings: &'a [ResolvedSetting],
    /// Where this behavior reads a setting on a device.
    setting_binds: Vec<(SettingId, Binding)>,
    /// The windows its `wait` nodes name, in order (Goal 13), and for
    /// each whether it is under the `steps` node.
    windows: Vec<String>,
    window_in_steps: Vec<bool>,
    path: NodePath,
    titles: Vec<String>,
    /// The behavior's recipe shape; its parameters' bindings are added
    /// as the tree is checked.
    shape: Option<ResolvedShape>,
    /// How many nodes read each parameter.
    reads: Vec<usize>,
    /// Inside the `steps` node, where step parameters can be read.
    in_steps: bool,
    /// `steps` nodes so far.
    steps: usize,
    /// A tool tree: the recipe behavior its `run` nodes name, and how.
    passes: Option<(RecipeTarget, String)>,
    /// Inside `on_abort` or an `on_hold`, by that name: a tree that brings
    /// things to rest, with no `hold` and no `steps` (Goal 11).
    rest: Option<&'static str>,
    /// Checking the file's `on_abort`, which reads no parameter.
    file_on_abort: bool,
    /// `parallel` nodes above this one.
    parallels: usize,
    /// Inside a `hold` node.
    in_hold: bool,
}

/// What a place in a tree needs a parameter to be.
#[derive(Clone, Copy, PartialEq)]
enum Want {
    Float,
    Time,
    Choice,
}

impl Want {
    fn of(kind: &ParamKind) -> Want {
        match kind {
            ParamKind::Float { .. } => Want::Float,
            ParamKind::Time => Want::Time,
            ParamKind::Choice { .. } => Want::Choice,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Want::Float => "float",
            Want::Time => "time",
            Want::Choice => "choice",
        }
    }
}

impl Check<'_> {
    /// Go on to the `on_abort` tree; `from_file` when it is the file's.
    fn start_on_abort(&mut self, from_file: bool) {
        self.path = NodePath::on_abort();
        self.rest = Some("on_abort");
        self.file_on_abort = from_file;
        self.in_steps = false;
    }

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

    /// Parameter `name` read at `key` of this node, which needs it to be
    /// `want`. Counts the read.
    fn param(&mut self, key: &str, name: &str, want: Want) -> Result<ParamId, BehaviorProblem> {
        if self.file_on_abort {
            return Err(self.bad(
                key,
                format!(
                    "`{name}`: the file's `on_abort` serves behaviors with different recipes \
                     and reads no parameter; give a behavior that needs one an `on_abort` of \
                     its own"
                ),
            ));
        }
        let Some(shape) = &self.shape else {
            let text = match self.owner {
                Owner::Tool => "a tool behavior has no recipe and reads no parameter".to_owned(),
                Owner::System(_) => {
                    format!("`{name}`: this behavior has no `recipe`; declare its parameters there")
                }
            };
            return Err(self.bad(key, text));
        };
        let n = shape
            .params
            .iter()
            .position(|p| p.name == name)
            .ok_or_else(|| {
                self.bad(
                    key,
                    format!("there is no parameter `{name}` in this behavior's recipe"),
                )
            })?;
        let param = &shape.params[n];
        let is = Want::of(&param.kind);
        if is != want {
            return Err(self.bad(
                key,
                format!(
                    "`{name}` is a {} parameter; this needs a {}",
                    is.name(),
                    want.name()
                ),
            ));
        }
        if param.scope == ParamScope::Step && !self.in_steps {
            return Err(self.bad(
                key,
                format!("`{name}` is a step parameter; read it inside the `steps` node"),
            ));
        }
        self.reads[n] += 1;
        // At most MAX_RUN_PARAMS + MAX_STEP_PARAMS, so it fits.
        Ok(ParamId(n as u8))
    }

    /// The tree reads `param` on device `index` at `place`, here: check its
    /// unit against the device's, and keep the binding.
    fn bind(
        &mut self,
        key: &str,
        param: ParamId,
        index: usize,
        place: ValuePlace,
    ) -> Result<(), BehaviorProblem> {
        let device = &self.scope.devices.devices[index];
        let node = self.titles.len().saturating_sub(1);
        let Some(shape) = &self.shape else {
            return Ok(());
        };
        let p = &shape.params[usize::from(param.0)];
        let unit = match &p.kind {
            ParamKind::Float { unit } => unit.as_deref(),
            _ => None,
        };
        let name = device.full_name();
        match (place, unit, device.unit()) {
            (ValuePlace::Threshold, None, Some(theirs)) => {
                return Err(self.bad(
                    key,
                    format!(
                        "`{}` has no `unit`; a threshold of `{name}` is in {theirs}, so give it \
                         \"unit\": \"{theirs}\"",
                        p.name
                    ),
                ));
            }
            (_, Some(ours), Some(theirs)) if ours != theirs => {
                return Err(self.bad(
                    key,
                    format!(
                        "`{}` is in {ours}, but `{name}` is in {theirs}; give the parameter \
                         the device's unit",
                        p.name
                    ),
                ));
            }
            _ => {}
        }
        if device.value_range(place).is_none() {
            return Err(self.bad(key, format!("`{name}` has no range for this value")));
        }
        let device = device_id(index).ok_or_else(|| self.bad(key, "too many devices"))?;
        let binding = Binding {
            // At most MAX_NODES, so it fits.
            node: node as u16,
            device,
            place,
        };
        if let Some(shape) = &mut self.shape {
            shape.params[usize::from(param.0)].bindings.push(binding);
        }
        Ok(())
    }

    /// Setting `name` read at `key` of this node, which needs it to be
    /// `want` (Goal 13, D141). A tree reads only its own system's.
    fn setting(&self, key: &str, name: &str, want: Want) -> Result<SettingId, BehaviorProblem> {
        let Some((own, _)) = self.system() else {
            return Err(self.bad(
                key,
                format!("`{name}`: the tool has no settings; a system's behavior reads its own"),
            ));
        };
        let Some(n) = self.settings.iter().position(|s| s.name == name) else {
            let elsewhere = self
                .scope
                .devices
                .systems
                .iter()
                .zip(self.scope.known)
                .enumerate()
                .find(|(n, (_, k))| *n != own && k.settings.iter().any(|s| s == name))
                .map(|(_, (s, _))| s.name.as_str());
            let text = match elsewhere {
                Some(system) => format!(
                    "`{name}` is a setting of system `{system}`; a behavior reads only its own \
                     system's settings"
                ),
                None => {
                    format!("there is no setting `{name}` in this system; declare it in `settings`")
                }
            };
            return Err(self.bad(key, text));
        };
        let is = match self.settings[n].kind {
            SettingKind::Float { .. } => Want::Float,
            SettingKind::Time => Want::Time,
        };
        if is != want {
            return Err(self.bad(
                key,
                format!(
                    "`{name}` is a {} setting; this needs a {}",
                    is.name(),
                    want.name()
                ),
            ));
        }
        // At most MAX_SETTINGS, so it fits.
        Ok(SettingId(n as u8))
    }

    /// The tree reads `setting` on device `index` at `place`, here: its
    /// unit must be the device's, and its limits inside what the device
    /// takes, since nothing is clamped (D99).
    fn bind_setting(
        &mut self,
        key: &str,
        setting: SettingId,
        index: usize,
        place: ValuePlace,
    ) -> Result<(), BehaviorProblem> {
        let device = &self.scope.devices.devices[index];
        let s = &self.settings[usize::from(setting.0)];
        let name = device.full_name();
        match (place, s.unit(), device.unit()) {
            (ValuePlace::Threshold, None, Some(theirs)) => {
                return Err(self.bad(
                    key,
                    format!(
                        "setting `{}` has no `unit`; a threshold of `{name}` is in {theirs}, so \
                         give it \"unit\": \"{theirs}\"",
                        s.name
                    ),
                ));
            }
            (_, Some(ours), Some(theirs)) if ours != theirs => {
                return Err(self.bad(
                    key,
                    format!(
                        "setting `{}` is in {ours}, but `{name}` is in {theirs}; give the \
                         setting the device's unit",
                        s.name
                    ),
                ));
            }
            _ => {}
        }
        let Some((dlo, dhi)) = device.value_range(place) else {
            return Err(self.bad(key, format!("`{name}` has no range for this value")));
        };
        if place.is_whole() && s.default.fract() != 0.0 {
            return Err(self.bad(
                key,
                format!(
                    "`{name}` takes a whole number here, and the default of setting `{}` is {}",
                    s.name, s.default
                ),
            ));
        }
        let (dlo, dhi) = (f64::from(dlo), f64::from(dhi));
        let (lo, hi) = s.limits;
        if lo < dlo || hi > dhi {
            return Err(self.bad(
                key,
                format!(
                    "setting `{}` may be {}, but `{name}` takes {}; narrow the setting's `min` \
                     and `max`",
                    s.name,
                    range_text(lo, hi, s.unit()),
                    range_text(dlo, dhi, device.unit()),
                ),
            ));
        }
        let device = device_id(index).ok_or_else(|| self.bad(key, "too many devices"))?;
        let binding = Binding {
            // At most MAX_NODES, so it fits.
            node: self.titles.len().saturating_sub(1) as u16,
            device,
            place,
        };
        self.setting_binds.push((setting, binding));
        Ok(())
    }

    /// After the tree: every parameter is read, a shape with step
    /// parameters has its `steps` node, and each `float` has a range that
    /// every device it is read on accepts (D96).
    fn finish(&mut self, def: Option<&ShapeDef>) -> Result<Option<ResolvedShape>, BehaviorProblem> {
        let Some(mut shape) = self.shape.take() else {
            return Ok(None);
        };
        let at = |p: &ResolvedParam| {
            let (list, defs) = match p.scope {
                ParamScope::Run => ("run", def.map(|d| &d.run)),
                ParamScope::Step => ("step", def.map(|d| &d.step)),
            };
            let n = defs
                .and_then(|d| d.iter().position(|x| x.name == p.name))
                .unwrap_or(0);
            format!("recipe.{list}[{n}]")
        };
        if shape.step().next().is_some() && self.steps == 0 {
            return Err(problem(
                "recipe.step",
                "the recipe has step parameters, but the tree has no `steps` node to run \
                 its steps",
            ));
        }
        for (p, reads) in shape.params.iter().zip(&self.reads) {
            if *reads == 0 {
                return Err(problem(
                    at(p),
                    format!(
                        "`{}` is not read by any node; read it with `{{ \"param\": \"{}\" }}`, \
                         or leave it out",
                        p.name, p.name
                    ),
                ));
            }
        }
        let devices = &self.scope.devices.devices;
        for p in &mut shape.params {
            let (Some((min, max)), ParamKind::Float { unit }) = (p.limits, &p.kind) else {
                continue;
            };
            let (mut lo, mut hi) = (min, max);
            let mut narrowed_by: Vec<String> = Vec::new();
            for b in &p.bindings {
                let device = &devices[b.device.index()];
                let Some((dlo, dhi)) = device.value_range(b.place) else {
                    continue;
                };
                let (dlo, dhi) = (f64::from(dlo), f64::from(dhi));
                let name = device.full_name();
                if dlo > lo || dhi < hi {
                    if !narrowed_by.contains(&name) {
                        narrowed_by.push(name.clone());
                    }
                    lo = lo.max(dlo);
                    hi = hi.min(dhi);
                }
                if lo > hi {
                    return Err(problem(
                        at(p),
                        format!(
                            "no value of `{}` is within both its limits, {}, and what \
                             `{name}` takes, {}",
                            p.name,
                            range_text(min, max, unit.as_deref()),
                            range_text(dlo, dhi, device.unit()),
                        ),
                    ));
                }
            }
            if p.is_whole() && p.default.fract() != 0.0 {
                return Err(problem(
                    at(p),
                    format!(
                        "`{}` is a whole number, and its default is {}",
                        p.name, p.default
                    ),
                ));
            }
            p.range = Some((lo, hi));
            p.narrowed_by = narrowed_by;
        }
        Ok(Some(shape))
    }

    fn node(&mut self, def: &NodeDef) -> Result<TreeSpec, BehaviorProblem> {
        let kind = def.kind.as_str();
        let Some(allowed) = keys_of(kind) else {
            return Err(self.bad("kind", format!("there is no kind `{kind}`; use {KINDS}")));
        };
        let refused = match (kind, self.rest) {
            ("hold", Some("on_abort")) => Some(
                "a `hold` cannot be in `on_abort`: an abort brings things to rest and waits \
                 for nobody",
            ),
            ("hold", Some(_)) => Some("a `hold` cannot be inside another `hold`"),
            ("hold", None) if self.in_hold => Some("a `hold` cannot be inside another `hold`"),
            ("hold", None) if self.parallels > 0 => {
                Some("a `hold` cannot be inside a `parallel`: at most one `hold` runs at a time")
            }
            ("steps", Some("on_abort")) => {
                Some("`on_abort` runs once to bring things to rest; it has no `steps` node")
            }
            ("steps", Some(_)) => {
                Some("`on_hold` runs once to bring things to rest; it has no `steps` node")
            }
            _ => None,
        };
        if let Some(text) = refused {
            return Err(self.bad("kind", text));
        }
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
            ("steps", Owner::Tool) => {
                return Err(self.bad(
                    "kind",
                    "a tool behavior cannot have a `steps` node; it has no recipe",
                ));
            }
            ("steps", _) => {
                let text = match &self.shape {
                    None => {
                        Some("this behavior has no `recipe`; a `steps` node runs a recipe's steps")
                    }
                    Some(s) if s.step().next().is_none() => {
                        Some("the recipe has no step parameters; a `steps` node runs its steps")
                    }
                    Some(_) if self.steps > 0 => Some("a behavior has at most one `steps` node"),
                    Some(_) => None,
                };
                if let Some(text) = text {
                    return Err(self.bad("kind", text));
                }
            }
            _ => {}
        }
        let given = [
            ("children", def.children.is_some()),
            ("times", def.times.is_some()),
            ("forever", def.forever.is_some()),
            ("ms", def.ms.is_some()),
            ("timeout_ms", def.timeout_ms.is_some()),
            ("while", def.while_.is_some()),
            ("grace_ms", def.grace_ms.is_some()),
            ("max_retries", def.max_retries.is_some()),
            ("on_hold", def.on_hold.is_some()),
            ("child", def.child.is_some()),
            ("conditions", def.conditions.is_some()),
            ("commands", def.commands.is_some()),
            ("state", def.state.is_some()),
            ("system", def.system.is_some()),
            ("behavior", def.behavior.is_some()),
            ("window", def.window.is_some()),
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
            "sequence" | "selector" | "parallel" | "all" | "repeat" | "invert" | "steps" => {
                let children = def.children.as_deref().unwrap_or(&[]);
                let count = match kind {
                    "parallel" if children.len() < 2 => Some("needs at least two children"),
                    "repeat" | "invert" | "steps" if children.len() != 1 => {
                        Some("needs exactly one child")
                    }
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
                let steps = kind == "steps";
                if steps {
                    self.steps += 1;
                    self.in_steps = true;
                }
                let parallel = usize::from(kind == "parallel");
                self.parallels += parallel;
                let mut specs = Vec::with_capacity(children.len());
                for (n, child) in children.iter().enumerate() {
                    self.path.push(PathStep::Child(n));
                    specs.push(self.node(child)?);
                    self.path.pop();
                }
                self.parallels -= parallel;
                if steps {
                    self.in_steps = false;
                }
                let only = |mut specs: Vec<TreeSpec>| Box::new(specs.remove(0));
                match (kind, repeat) {
                    ("sequence", _) => (Spec::Sequence(specs), "Sequence".to_owned()),
                    ("selector", _) => (Spec::Selector(specs), "Selector".to_owned()),
                    ("parallel", _) => (Spec::Parallel(specs), "Parallel".to_owned()),
                    ("all", _) => (Spec::All(specs), "All".to_owned()),
                    ("invert", _) => (Spec::Invert(only(specs)), "Invert".to_owned()),
                    ("steps", _) => (Spec::Steps(only(specs)), "Steps".to_owned()),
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
            "hold" => self.hold(def)?,
            "success" => (Spec::Success, "Success".to_owned()),
            "failure" => (Spec::Failure, "Failure".to_owned()),
            "wait" => {
                let ms = def.ms.as_ref().ok_or_else(|| self.bad("ms", "missing"))?;
                let made = format!("Wait {}", ms.seconds_text());
                let time = self.time("ms", ms)?;
                let window = self.window(def)?;
                let (spec, made) = match def.while_.as_deref() {
                    None if def.grace_ms.is_some() => {
                        return Err(self.bad("grace_ms", "applies only to a wait with `while`"));
                    }
                    None => (Spec::Wait(time), made),
                    Some(defs) => {
                        let conditions = self.condition_list("while", Some(defs))?;
                        let grace = match def.grace_ms {
                            None | Some(0) => BusDuration::ZERO,
                            Some(ms) => self.duration("grace_ms", ms)?,
                        };
                        let spec = Spec::WaitWhile {
                            time,
                            conditions,
                            grace,
                        };
                        (spec, made)
                    }
                };
                match window {
                    Some(window) => (
                        Spec::Window {
                            window,
                            wait: Box::new(spec),
                        },
                        made,
                    ),
                    None => (spec, made),
                }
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

    /// A `hold` node: its child, then its `on_hold`, in the tree's order.
    fn hold(&mut self, def: &NodeDef) -> Result<(TreeSpec, String), BehaviorProblem> {
        let max = def.max_retries.ok_or_else(|| {
            self.bad(
                "max_retries",
                format!("missing; give 0 to {MAX_RETRIES}, 0 for none"),
            )
        })?;
        let max_retries = u8::try_from(max)
            .ok()
            .filter(|m| *m <= MAX_RETRIES)
            .ok_or_else(|| self.bad("max_retries", format!("{max}; at most {MAX_RETRIES}")))?;
        let child = def
            .child
            .as_deref()
            .ok_or_else(|| self.bad("child", "missing; give the node it runs and holds"))?;
        let on_hold = def.on_hold.as_deref().ok_or_else(|| {
            self.bad(
                "on_hold",
                "missing; give what brings things to rest when it holds",
            )
        })?;
        self.in_hold = true;
        self.path.push(PathStep::HoldChild);
        let child = self.node(child)?;
        self.path.pop();
        let outer = self.rest.replace("on_hold");
        self.path.push(PathStep::OnHold);
        let on_hold = self.node(on_hold)?;
        self.path.pop();
        self.rest = outer;
        self.in_hold = false;
        let made = match max_retries {
            0 => "Hold, no retry".to_owned(),
            1 => "Hold, 1 retry".to_owned(),
            n => format!("Hold, {n} retries"),
        };
        let spec = Spec::Hold {
            max_retries,
            child: Box::new(child),
            on_hold: Box::new(on_hold),
        };
        Ok((spec, made))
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

    /// A `wait`'s `window` (Goal 13, D143): its number from 1, in the
    /// order the behavior names them. A name is used by one `wait` only,
    /// which under `steps` names a window of each step; none in
    /// `on_abort` or `on_hold`, nor in the tool's trees, which have no
    /// rows.
    fn window(&mut self, def: &NodeDef) -> Result<Option<u8>, BehaviorProblem> {
        let Some(name) = def.window.as_deref() else {
            return Ok(None);
        };
        if let Some(rest) = self.rest {
            return Err(self.bad(
                "window",
                format!("`{rest}` brings things to rest and measures nothing; it names no window"),
            ));
        }
        if self.owner == Owner::Tool {
            return Err(self.bad(
                "window",
                "a tool behavior records no rows; a system's behavior names a window",
            ));
        }
        if !valid_name(name) {
            return Err(self.bad("window", format!("`{name}`: {NAME_RULE}")));
        }
        if self.windows.iter().any(|w| w == name) {
            return Err(self.bad(
                "window",
                format!("`{name}` is named by another `wait`; a window is one wait's"),
            ));
        }
        if self.windows.len() >= usize::from(vc_bt::MAX_WINDOWS) {
            return Err(self.bad(
                "window",
                format!("a behavior names at most {} windows", vc_bt::MAX_WINDOWS),
            ));
        }
        self.windows.push(name.to_owned());
        self.window_in_steps.push(self.in_steps);
        // At most MAX_WINDOWS, so it fits.
        Ok(Some(self.windows.len() as u8))
    }

    /// A number a result needs at `key`, in `unit`: written, a `float`
    /// setting in that unit, or, where `param_ok`, a `float` parameter in
    /// it, a step parameter only for a result under `steps` (`per_step`).
    /// A limit is never a parameter (D146).
    fn result_source(
        &mut self,
        key: &str,
        number: Option<&Number<f64>>,
        unit: &str,
        per_step: bool,
        param_ok: bool,
    ) -> Result<Option<Source>, BehaviorProblem> {
        let unit_problem = |what: String, theirs: Option<&str>| match theirs {
            Some(theirs) if theirs == unit => None,
            Some(theirs) => Some(format!("{what} is in {theirs}; this needs {unit}")),
            None => Some(format!(
                "{what} has no `unit`; this needs {unit}, so give it \"unit\": \"{unit}\""
            )),
        };
        match number {
            None => Ok(None),
            Some(Number::Value(v)) if !v.is_finite() => {
                Err(problem(key, "must be a finite number"))
            }
            Some(Number::Value(v)) => Ok(Some(Source::Number(*v))),
            Some(Number::Setting { setting }) => {
                let id = self
                    .setting(key, setting, Want::Float)
                    .map_err(|p| BehaviorProblem { node: None, ..p })?;
                let theirs = self.settings[usize::from(id.0)].unit();
                match unit_problem(format!("setting `{setting}`"), theirs) {
                    Some(text) => Err(problem(key, text)),
                    None => Ok(Some(Source::Setting(setting.clone()))),
                }
            }
            Some(Number::Param { param }) => {
                if !param_ok {
                    return Err(problem(
                        key,
                        format!(
                            "`{param}`: a limit is a number or a setting, read when the run \
                             starts (D146), never a recipe parameter"
                        ),
                    ));
                }
                let was = std::mem::replace(&mut self.in_steps, per_step);
                let id = self.param(key, param, Want::Float);
                self.in_steps = was;
                let id = id.map_err(|p| BehaviorProblem { node: None, ..p })?;
                let theirs =
                    self.shape
                        .as_ref()
                        .and_then(|s| match &s.params[usize::from(id.0)].kind {
                            ParamKind::Float { unit } => unit.clone(),
                            _ => None,
                        });
                match unit_problem(format!("parameter `{param}`"), theirs.as_deref()) {
                    Some(text) => Err(problem(key, text)),
                    None => Ok(Some(Source::Param(param.clone()))),
                }
            }
        }
    }

    /// The behavior's `results`, checked against its `log`, its windows,
    /// its system's settings, and its recipe (Goal 13, D144 to D147).
    /// After its trees, so every window is known.
    fn results(
        &mut self,
        defs: &[ResultDef],
        log: Option<&ResolvedLog>,
    ) -> Result<Vec<ResolvedResult>, BehaviorProblem> {
        if defs.is_empty() {
            return Ok(Vec::new());
        }
        let Some(log) = log else {
            return Err(problem(
                "results",
                "the behavior has no `log`; a result is calculated from the rows it records",
            ));
        };
        if defs.len() > MAX_RESULTS {
            return Err(problem(
                "results",
                format!(
                    "{} results; a behavior can have at most {MAX_RESULTS}",
                    defs.len()
                ),
            ));
        }
        let system = self
            .system()
            .map_or_else(String::new, |(_, n)| n.to_owned());
        let mut out: Vec<ResolvedResult> = Vec::new();
        for (n, d) in defs.iter().enumerate() {
            let key = |k: &str| format!("results[{n}].{k}");
            if !valid_name(&d.name) {
                return Err(problem(key("name"), format!("`{}`: {NAME_RULE}", d.name)));
            }
            if out.iter().any(|r| r.name == d.name) {
                return Err(problem(key("name"), format!("`{}` is used twice", d.name)));
            }
            if d.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
                return Err(problem(key("title"), "empty; leave it out"));
            }
            let column = log
                .entries
                .iter()
                .position(|e| e.name == d.variable || format!("{system}.{}", e.name) == d.variable)
                .ok_or_else(|| {
                    problem(
                        key("variable"),
                        format!(
                            "`{}` is not in this behavior's `log`; a result reads the rows it \
                             records",
                            d.variable
                        ),
                    )
                })?;
            let entry = &log.entries[column];
            let w = self
                .windows
                .iter()
                .position(|w| *w == d.window)
                .ok_or_else(|| {
                    problem(
                        key("window"),
                        format!(
                            "`{}` is not a window of this behavior; name one on a `wait`",
                            d.window
                        ),
                    )
                })?;
            let per_step = self.window_in_steps[w];
            let given = [
                ("unit", d.unit.is_some()),
                ("min", d.min.is_some()),
                ("max", d.max.is_some()),
                ("subtract", d.subtract.is_some()),
                ("volume", d.volume.is_some()),
                ("temperature", d.temperature.is_some()),
                ("reference_c", d.reference_c.is_some()),
                ("expected", d.expected.is_some()),
                ("tolerance_pct", d.tolerance_pct.is_some()),
            ];
            let allowed: &[&str] = match d.kind.as_str() {
                "rate" => &["unit", "min", "max"],
                "flow" => &[
                    "subtract",
                    "volume",
                    "temperature",
                    "reference_c",
                    "expected",
                    "tolerance_pct",
                ],
                other => {
                    return Err(problem(
                        key("kind"),
                        format!("there is no result kind `{other}`; use \"rate\" or \"flow\""),
                    ));
                }
            };
            if let Some((k, _)) = given.iter().find(|(k, g)| *g && !allowed.contains(k)) {
                return Err(problem(
                    key(k),
                    format!("does not apply to a `{}` result", d.kind),
                ));
            }
            let variable_unit = entry.unit.as_deref();
            let (kind, unit) = if d.kind == "rate" {
                let unit = d
                    .unit
                    .clone()
                    .ok_or_else(|| problem(key("unit"), "missing; such as \"mTorr/min\""))?;
                if rate_scale(&unit, variable_unit).is_none() {
                    let theirs = variable_unit.unwrap_or("no unit");
                    let tops = if torr_per(theirs).is_some() {
                        "Torr or mTorr".to_owned()
                    } else {
                        theirs.to_owned()
                    };
                    return Err(problem(
                        key("unit"),
                        format!(
                            "`{unit}` is not a rate of `{}`, which is in {theirs}; use {tops} \
                             per `s` or `min`",
                            entry.name
                        ),
                    ));
                }
                let min =
                    self.result_source(&key("min"), d.min.as_ref(), &unit, per_step, false)?;
                let max =
                    self.result_source(&key("max"), d.max.as_ref(), &unit, per_step, false)?;
                if let (Some(Source::Number(lo)), Some(Source::Number(hi))) = (&min, &max)
                    && lo > hi
                {
                    return Err(problem(key("min"), format!("{lo} is above `max` ({hi})")));
                }
                (ResultKind::Rate { min, max }, unit)
            } else {
                if variable_unit.and_then(torr_per).is_none() {
                    return Err(problem(
                        key("variable"),
                        format!(
                            "`{}` is in {}; a flow by rate of rise needs a pressure in Torr or \
                             mTorr",
                            entry.name,
                            variable_unit.unwrap_or("no unit")
                        ),
                    ));
                }
                let needed = |k: &str, s: Option<Source>, text: &str| {
                    s.ok_or_else(|| problem(key(k), format!("missing; {text}")))
                };
                let volume =
                    self.result_source(&key("volume"), d.volume.as_ref(), "l", per_step, true)?;
                let volume = needed("volume", volume, "the chamber's volume in litres")?;
                if matches!(volume, Source::Number(v) if v <= 0.0) {
                    return Err(problem(key("volume"), "must be above zero"));
                }
                let temperature = self.result_source(
                    &key("temperature"),
                    d.temperature.as_ref(),
                    "°C",
                    per_step,
                    true,
                )?;
                let temperature = needed("temperature", temperature, "the gas's in °C")?;
                if matches!(temperature, Source::Number(t) if t <= -273.15) {
                    return Err(problem(key("temperature"), "must be above -273.15 °C"));
                }
                let reference_c = d.reference_c.unwrap_or(0.0);
                if !reference_c.is_finite() || reference_c <= -273.15 {
                    return Err(problem(key("reference_c"), "must be above -273.15 °C"));
                }
                let expected = self.result_source(
                    &key("expected"),
                    d.expected.as_ref(),
                    "sccm",
                    per_step,
                    true,
                )?;
                let tolerance_pct = self.result_source(
                    &key("tolerance_pct"),
                    d.tolerance_pct.as_ref(),
                    "%",
                    per_step,
                    false,
                )?;
                if tolerance_pct.is_some() && expected.is_none() {
                    return Err(problem(
                        key("tolerance_pct"),
                        "applies only with `expected`: it limits the error against it",
                    ));
                }
                if matches!(tolerance_pct, Some(Source::Number(t)) if t <= 0.0) {
                    return Err(problem(key("tolerance_pct"), "must be above zero"));
                }
                let kind = ResultKind::Flow {
                    subtract: d.subtract.clone(),
                    volume,
                    temperature,
                    reference_c,
                    expected,
                    tolerance_pct,
                };
                (kind, "sccm".to_owned())
            };
            out.push(ResolvedResult {
                name: d.name.clone(),
                title: d.title.clone(),
                kind,
                variable: entry.name.clone(),
                column,
                variable_unit: entry.unit.clone(),
                window: d.window.clone(),
                // At most MAX_WINDOWS, so it fits.
                window_number: (w + 1) as u8,
                per_step,
                unit,
            });
        }
        // What a flow takes away: a rate of a pressure in the same
        // behavior, for the whole run or for the same step.
        for (n, r) in out.iter().enumerate() {
            let ResultKind::Flow {
                subtract: Some(name),
                ..
            } = &r.kind
            else {
                continue;
            };
            let key = format!("results[{n}].subtract");
            let Some(rate) = out
                .iter()
                .find(|o| o.name == *name && matches!(o.kind, ResultKind::Rate { .. }))
            else {
                return Err(problem(
                    key,
                    format!("`{name}` is not a `rate` result of this behavior"),
                ));
            };
            if rate
                .unit
                .split_once('/')
                .and_then(|(top, _)| torr_per(top))
                .is_none()
            {
                return Err(problem(
                    key,
                    format!(
                        "`{name}` is in {}; a flow takes away a pressure's rate",
                        rate.unit
                    ),
                ));
            }
            if rate.per_step && !r.per_step {
                return Err(problem(
                    key,
                    format!(
                        "`{name}` has a value per step, and `{}` one for the run; take away a \
                         rate of the run, or move the window under `steps`",
                        r.name
                    ),
                ));
            }
        }
        Ok(out)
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

    /// A time in a file, or a `time` parameter in its place.
    fn time(&mut self, key: &str, ms: &Number<u64>) -> Result<Time, BehaviorProblem> {
        match ms {
            Number::Value(ms) => Ok(Time::Fixed(self.duration(key, *ms)?)),
            Number::Param { param } => Ok(Time::Param(self.param(key, param, Want::Time)?)),
            Number::Setting { setting } => {
                Ok(Time::Setting(self.setting(key, setting, Want::Time)?))
            }
        }
    }

    fn timeout(&mut self, def: &NodeDef) -> Result<Option<Time>, BehaviorProblem> {
        def.timeout_ms
            .as_ref()
            .map(|ms| self.time("timeout_ms", ms))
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

    fn conditions(&mut self, def: &NodeDef) -> Result<Vec<Condition>, BehaviorProblem> {
        self.condition_list("conditions", def.conditions.as_deref())
    }

    /// A definition or a `rest`, at `key`: the conditions a `check` takes, by
    /// the same code, but for a recipe's parameters, which are gone when it is
    /// asked.
    fn claim(&mut self, key: &str, def: &ClaimDef) -> Result<Claim, BehaviorProblem> {
        let defs = match def {
            ClaimDef::Conditions(defs) => defs,
            ClaimDef::None(why) if why.trim().is_empty() => {
                return Err(problem(
                    format!("{key}.none"),
                    "empty; say why no condition can say it",
                ));
            }
            ClaimDef::None(why) => return Ok(Claim::None(why.clone())),
        };
        let list = format!("{key}.conditions");
        for (n, c) in defs.iter().enumerate() {
            let limits = c.thresholds();
            let mut limits = limits.iter().filter_map(|(k, v)| Some((*k, (*v)?)));
            let read = limits.find_map(|(k, v)| v.param().map(|_| k));
            if let Some(k) = c.param.as_ref().map(|_| "param").or(read) {
                return Err(problem(
                    format!("{list}[{n}].{k}"),
                    "a definition or a `rest` reads no recipe parameter",
                ));
            }
        }
        // It is on no node, so a node's most does not count: it is compiled
        // into nothing.
        let conditions = self.conditions_at(&list, defs);
        let conditions = conditions.map_err(|p| BehaviorProblem { node: None, ..p })?;
        // A tree may read another system's device; what this system's state
        // means, and what its behavior leaves, is said of its own.
        if let Some((n, system)) = self.system() {
            let own = &self.scope.devices.systems[n].devices;
            for (k, condition) in conditions.iter().enumerate() {
                let device = match condition {
                    Condition::State { device, .. }
                    | Condition::Threshold { device, .. }
                    | Condition::Position { device, .. } => usize::from(device.0),
                    _ => continue,
                };
                if !own.contains(&device) {
                    let name = self.scope.devices.devices[device].full_name();
                    return Err(problem(
                        format!("{list}[{k}].device"),
                        format!("`{name}` is not a device of `{system}`"),
                    ));
                }
            }
        }
        Ok(Claim::Conditions(conditions))
    }

    /// The conditions at key `list`, `conditions` or `while`.
    fn condition_list(
        &mut self,
        list: &str,
        defs: Option<&[ConditionDef]>,
    ) -> Result<Vec<Condition>, BehaviorProblem> {
        let defs = defs.ok_or_else(|| self.bad(list, "missing"))?;
        if defs.len() > MAX_CONDITIONS {
            return Err(self.bad(
                list,
                format!(
                    "{} conditions; a node can have at most {MAX_CONDITIONS}",
                    defs.len()
                ),
            ));
        }
        self.conditions_at(list, defs)
    }

    /// Those at key `list`, however many.
    fn conditions_at(
        &mut self,
        list: &str,
        defs: &[ConditionDef],
    ) -> Result<Vec<Condition>, BehaviorProblem> {
        if defs.is_empty() {
            return Err(self.bad(list, "empty; give at least one condition"));
        }
        let mut out = Vec::with_capacity(defs.len());
        for (n, c) in defs.iter().enumerate() {
            out.push(self.condition(list, n, c)?);
        }
        Ok(out)
    }

    fn condition(
        &mut self,
        list: &str,
        n: usize,
        c: &ConditionDef,
    ) -> Result<Condition, BehaviorProblem> {
        let key = |k: &str| format!("{list}[{n}].{k}");
        let subjects = [
            ("device", c.device.is_some()),
            ("signal", c.signal.is_some()),
            ("system", c.system.is_some()),
            ("param", c.param.is_some()),
        ];
        let mut named = subjects.iter().filter(|(_, given)| *given);
        let subject = match (named.next(), named.next()) {
            (Some((first, _)), None) => *first,
            (Some(_), Some((second, _))) => {
                return Err(self.bad(
                    key(second),
                    "a condition names one of `device`, `signal`, `system`, or `param`",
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
        let thresholds = c.thresholds();
        let pressure = thresholds.map(|(k, v)| (k, v.is_some()));
        if subject != "param" {
            refuse(
                &[("is", c.is.is_some())],
                "applies only to a `param` condition",
            )?;
        }
        if subject != "device" {
            refuse(
                &[("position", c.position.is_some())],
                "applies only to a `device`",
            )?;
        }
        match (subject, self.owner) {
            ("param", _) => {
                refuse(&pressure, "does not apply to a `param` condition; use `is`")?;
                refuse(
                    &[("on", c.on.is_some()), ("state", c.state.is_some())],
                    "does not apply to a `param` condition; use `is`",
                )?;
                let name = c.param.as_deref().unwrap_or_default();
                let param = self.param(&key("param"), name, Want::Choice)?;
                let options = match self
                    .shape
                    .as_ref()
                    .map(|s| &s.params[usize::from(param.0)].kind)
                {
                    Some(ParamKind::Choice { options }) => options.clone(),
                    _ => Vec::new(),
                };
                let is = c.is.as_deref().ok_or_else(|| {
                    self.bad(
                        key("is"),
                        format!("missing; name an option, {}", options_text(&options)),
                    )
                })?;
                let n = options.iter().position(|(o, _)| o == is).ok_or_else(|| {
                    self.bad(
                        key("is"),
                        format!(
                            "`{is}` is not an option of `{name}`; {}",
                            options_text(&options)
                        ),
                    )
                })?;
                Ok(Condition::Param {
                    param,
                    // At most MAX_OPTIONS, so it fits.
                    is: n as u8,
                })
            }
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
                let wrong = pressure
                    .iter()
                    .filter(|(_, given)| *given)
                    .find_map(|(k, _)| Some((*k, wrong_threshold(kind, name, k)?)));
                if let Some((k, problem)) = wrong {
                    return Err(self.bad(key(k), problem));
                }
                if let Some((below_key, above_key)) = kind.threshold_keys() {
                    let gauge = kind.condition_states().is_empty();
                    let some = pressure.iter().any(|(_, given)| *given);
                    if gauge || some {
                        refuse(
                            &[("state", c.state.is_some())],
                            &state_and_threshold(kind, name),
                        )?;
                    }
                    if gauge && !some {
                        return Err(self.bad(
                            key(below_key),
                            format!(
                                "missing; give `{below_key}`, `{above_key}`, or both for `{name}`"
                            ),
                        ));
                    }
                    let mut side = |k: &str| {
                        let given = thresholds.iter().find(|(name, _)| *name == k);
                        match given.and_then(|(_, v)| *v) {
                            None => Ok(None),
                            Some(Number::Value(v)) => {
                                let v = *v as f32;
                                if v.is_finite() {
                                    Ok(Some(TreeValue::Fixed(v)))
                                } else {
                                    Err(self.bad(key(k), "must be a finite number"))
                                }
                            }
                            Some(Number::Param { param }) => {
                                let p = self.param(&key(k), param, Want::Float)?;
                                self.bind(&key(k), p, index, ValuePlace::Threshold)?;
                                Ok(Some(TreeValue::Param(p)))
                            }
                            Some(Number::Setting { setting }) => {
                                let s = self.setting(&key(k), setting, Want::Float)?;
                                self.bind_setting(&key(k), s, index, ValuePlace::Threshold)?;
                                Ok(Some(TreeValue::Setting(s)))
                            }
                        }
                    };
                    let (above, below) = (side(above_key)?, side(below_key)?);
                    if let (Some(a), Some(b)) = (
                        above.and_then(TreeValue::fixed),
                        below.and_then(TreeValue::fixed),
                    ) && a >= b
                    {
                        return Err(self.bad(
                            key(above_key),
                            format!("{a} must be below `{below_key}` ({b})"),
                        ));
                    }
                    if some {
                        return Ok(Condition::Threshold {
                            device,
                            above,
                            below,
                        });
                    }
                }
                if let Some(position) = c.position {
                    if c.state.is_some() {
                        return Err(self.bad(key("state"), STATE_AND_POSITION));
                    }
                    let target = &self.scope.devices.devices[index];
                    let position = i64::try_from(position).unwrap_or(i64::MAX);
                    let position = pocket_of(target, name, position)
                        .map_err(|p| self.bad(key("position"), p))?;
                    return Ok(Condition::Position { device, position });
                }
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

    fn command(&mut self, def: &NodeDef) -> Result<(TreeSpec, String), BehaviorProblem> {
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
            let (mut param, mut setting) = (None, None);
            let command = match (command.value().is_some(), &c.value) {
                (false, None) => command,
                (false, Some(_)) => {
                    return Err(self.bad(key("value"), format!("`{id}` takes no value")));
                }
                (true, None) => {
                    return Err(self.bad(key("value"), format!("missing; `{id}` takes a value")));
                }
                (true, Some(Number::Value(v))) if !(*v as f32).is_finite() => {
                    return Err(self.bad(key("value"), "must be a finite number"));
                }
                (true, Some(Number::Value(v))) if command.refuses_out_of_range() => {
                    let range = target.value_range(ValuePlace::Command(command));
                    let (lo, hi) = range.unwrap_or_default();
                    let v = *v as f32;
                    if !(lo..=hi).contains(&v) || (command.is_whole() && v.fract() != 0.0) {
                        let problem = if command.is_whole() {
                            format!("{v} is not a pocket of `{name}`; it has {lo} to {hi}")
                        } else {
                            let range = range_text(lo.into(), hi.into(), target.unit());
                            format!("{v} is not a speed `{name}` turns at; it takes {range}")
                        };
                        return Err(self.bad(key("value"), problem));
                    }
                    command.with_value(v)
                }
                (true, Some(Number::Value(v))) => command.with_value(*v as f32),
                (true, Some(Number::Param { param: name })) => {
                    let p = self.param(&key("value"), name, Want::Float)?;
                    self.bind(&key("value"), p, index, ValuePlace::Command(command))?;
                    param = Some(p);
                    command
                }
                (true, Some(Number::Setting { setting: name })) => {
                    let s = self.setting(&key("value"), name, Want::Float)?;
                    let place = ValuePlace::Command(command);
                    self.bind_setting(&key("value"), s, index, place)?;
                    setting = Some(s);
                    command
                }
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
                param,
                setting,
                until,
            });
        }
        if defs.len() > 1 {
            made = format!("{} commands", defs.len());
        }
        let timeout = self.timeout(def)?;
        Ok((Spec::Leaf(Leaf::Command { commands, timeout }), made))
    }

    fn run(&mut self, def: &NodeDef) -> Result<(TreeSpec, String), BehaviorProblem> {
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
        // Both fit: the owner list and MAX_BEHAVIORS bound them.
        let target = RecipeTarget {
            system: system as u16,
            behavior: BehaviorId(n.min(usize::from(u8::MAX)) as u8),
        };
        let named = format!("{name}.{behavior}");
        let recipe = known.recipes.get(n).copied().unwrap_or(false);
        if let (true, Some(rest)) = (recipe, self.rest) {
            return Err(self.bad(
                "behavior",
                format!("`{named}` takes a recipe; `{rest}` runs no behavior that takes one"),
            ));
        }
        // The recipe the tool behavior is started with goes to one recipe
        // behavior (Goal 9).
        if recipe {
            match &self.passes {
                Some((other, other_name)) if *other != target => {
                    return Err(self.bad(
                        "behavior",
                        format!(
                            "`{named}` takes a recipe, and so does `{other_name}`, run \
                             earlier; a tool behavior passes its recipe to one behavior"
                        ),
                    ));
                }
                Some(_) => {}
                None => self.passes = Some((target, named.clone())),
            }
        }
        let leaf = Leaf::Run {
            system: target.system,
            behavior: target.behavior,
        };
        Ok((Spec::Leaf(leaf), format!("Run {named}")))
    }
}

fn device_id(index: usize) -> Option<DeviceId> {
    u16::try_from(index).ok().map(DeviceId)
}

fn signal_id(index: usize) -> Option<SignalId> {
    u16::try_from(index).ok().map(SignalId)
}

/// `use "forward" or "load"`.
fn options_text(options: &[(String, Option<String>)]) -> String {
    let names: Vec<String> = options.iter().map(|(o, _)| format!("\"{o}\"")).collect();
    format!("use {}", names.join(" or "))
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
