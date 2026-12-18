//! A draft of one behavior on the Behaviors tab (Goal 7 step 7.9): the
//! behavior as written, its owner's states, the edits a person makes, and
//! undo. Nothing here reaches the tool until the draft is saved through
//! the gateway.

use vc_config::{BehaviorDef, CommandDef, ConditionDef, NodeDef, NodePath, PathStep};

/// What a draft holds: the owner's states and the behavior.
#[derive(Clone, Debug, PartialEq)]
pub struct Content {
    pub states: Vec<String>,
    pub behavior: BehaviorDef,
}

/// Every kind a node can be, in the palette's order.
pub const KINDS: [&str; 16] = [
    "sequence",
    "selector",
    "parallel",
    "all",
    "repeat",
    "invert",
    "steps",
    "hold",
    "success",
    "failure",
    "wait",
    "check",
    "wait_until",
    "set_state",
    "command",
    "run",
];

/// The kinds that wrap another node.
pub const WRAPPERS: [&str; 8] = [
    "sequence", "selector", "parallel", "all", "repeat", "invert", "steps", "hold",
];

/// The kinds an owner's behaviors may have: a system's command devices
/// and never run another behavior; the tool's run system behaviors and
/// never command a device (D72). `steps` only in a behavior whose recipe
/// has step parameters (Goal 9). Neither `steps` nor `hold` in an
/// `on_abort` or an `on_hold` (`handler`, Goal 11).
pub fn kinds_for(tool: bool, steps: bool, handler: bool) -> impl Iterator<Item = &'static str> {
    KINDS.into_iter().filter(move |k| match *k {
        "command" => !tool,
        "run" => tool,
        "steps" => steps && !handler,
        "hold" => !handler,
        _ => true,
    })
}

/// How a person reads a kind: `Wait until`.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "sequence" => "Sequence",
        "selector" => "Selector",
        "parallel" => "Parallel",
        "all" => "All",
        "repeat" => "Repeat",
        "invert" => "Invert",
        "steps" => "Steps",
        "hold" => "Hold",
        "success" => "Success",
        "failure" => "Failure",
        "wait" => "Wait",
        "check" => "Check",
        "wait_until" => "Wait until",
        "set_state" => "Set state",
        "command" => "Command",
        "run" => "Run",
        _ => "Unknown",
    }
}

/// How many children a kind takes: `None` for any number. A `hold` takes
/// its `child` and its `on_hold`, kept apart ([`has_room`]).
fn room(kind: &str) -> Option<usize> {
    match kind {
        "sequence" | "selector" | "parallel" | "all" => None,
        "repeat" | "invert" | "steps" => Some(1),
        _ => Some(0),
    }
}

/// A node of `kind` as the palette makes it: valid where it can be, with
/// the first of the owner's states and so on, for the person to change.
/// A `hold` comes with one retry and an `on_hold` that succeeds at once,
/// so it waits for Retry or Abort as soon as it catches.
pub fn new_node(kind: &str, states: &[String]) -> NodeDef {
    let mut node = NodeDef {
        kind: kind.to_owned(),
        ..NodeDef::default()
    };
    match kind {
        "sequence" | "selector" | "parallel" | "all" | "repeat" | "invert" | "steps" => {
            node.children = Some(Vec::new());
            if kind == "repeat" {
                node.times = Some(2);
            }
        }
        "hold" => {
            node.max_retries = Some(1);
            node.on_hold = Some(Box::new(new_node("success", states)));
        }
        "wait" => node.ms = Some(vc_config::Number::Value(1000)),
        "check" | "wait_until" => node.conditions = Some(Vec::new()),
        "set_state" => node.state = states.first().cloned(),
        "command" => node.commands = Some(Vec::new()),
        _ => {}
    }
    node
}

/// A new behavior called `name`: a sequence that succeeds.
pub fn new_behavior(name: &str) -> BehaviorDef {
    let mut root = new_node("sequence", &[]);
    root.children = Some(vec![new_node("success", &[])]);
    BehaviorDef {
        name: name.to_owned(),
        title: None,
        on_device_fault: None,
        interruptible: None,
        recipe: None,
        log: None,
        results: Vec::new(),
        root,
        on_abort: None,
    }
}

/// A new `on_abort`: a sequence that succeeds, for the person to fill.
pub fn new_on_abort() -> NodeDef {
    new_behavior("").root
}

/// `base`, or `base_2`, `base_3` …, whichever is not in `taken`.
pub fn unique_name(base: &str, taken: &[&str]) -> String {
    if !taken.contains(&base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}_{n}"))
        .find(|name| !taken.contains(&name.as_str()))
        .unwrap_or_else(|| base.to_owned())
}

/// A node's parts, in the order of a compiled tree: its `children`, or a
/// `hold`'s `child` then its `on_hold`.
pub fn parts(node: &NodeDef) -> Vec<(PathStep, &NodeDef)> {
    let mut out: Vec<(PathStep, &NodeDef)> = node
        .children
        .iter()
        .flatten()
        .enumerate()
        .map(|(n, c)| (PathStep::Child(n), c))
        .collect();
    if let Some(child) = &node.child {
        out.push((PathStep::HoldChild, child));
    }
    if let Some(on_hold) = &node.on_hold {
        out.push((PathStep::OnHold, on_hold));
    }
    out
}

fn step(node: &NodeDef, step: PathStep) -> Option<&NodeDef> {
    match step {
        PathStep::Child(n) => node.children.as_ref()?.get(n),
        PathStep::HoldChild => node.child.as_deref(),
        PathStep::OnHold => node.on_hold.as_deref(),
    }
}

fn step_mut(node: &mut NodeDef, step: PathStep) -> Option<&mut NodeDef> {
    match step {
        PathStep::Child(n) => node.children.as_mut()?.get_mut(n),
        PathStep::HoldChild => node.child.as_deref_mut(),
        PathStep::OnHold => node.on_hold.as_deref_mut(),
    }
}

/// The node at `path`: in the root tree or the behavior's own
/// `on_abort`.
pub fn node_at<'a>(behavior: &'a BehaviorDef, path: &NodePath) -> Option<&'a NodeDef> {
    let top = if path.on_abort {
        behavior.on_abort.as_ref()?
    } else {
        &behavior.root
    };
    path.steps.iter().try_fold(top, |node, s| step(node, *s))
}

pub fn node_at_mut<'a>(behavior: &'a mut BehaviorDef, path: &NodePath) -> Option<&'a mut NodeDef> {
    let top = if path.on_abort {
        behavior.on_abort.as_mut()?
    } else {
        &mut behavior.root
    };
    path.steps
        .iter()
        .try_fold(top, |node, s| step_mut(node, *s))
}

/// Every node's path, depth first, a parent before its parts, the root
/// tree then the behavior's `on_abort`: the order of a compiled tree, so
/// index `n` here is node `n` there.
pub fn paths(behavior: &BehaviorDef) -> Vec<NodePath> {
    fn walk(node: &NodeDef, path: &mut NodePath, out: &mut Vec<NodePath>) {
        out.push(path.clone());
        for (s, part) in parts(node) {
            path.steps.push(s);
            walk(part, path, out);
            path.steps.pop();
        }
    }
    let mut out = Vec::new();
    walk(&behavior.root, &mut NodePath::default(), &mut out);
    if let Some(on_abort) = &behavior.on_abort {
        walk(on_abort, &mut NodePath::on_abort(), &mut out);
    }
    out
}

/// The node at `path` is in an `on_abort` or an `on_hold`, where neither
/// `hold` nor `steps` may go (Goal 11).
pub fn in_handler(path: &NodePath) -> bool {
    path.on_abort || path.steps.contains(&PathStep::OnHold)
}

/// The path of the node above `path`; `None` for a tree's top.
pub fn parent(path: &NodePath) -> Option<NodePath> {
    let (_, up) = path.steps.split_last()?;
    Some(NodePath {
        on_abort: path.on_abort,
        steps: up.to_vec(),
    })
}

/// Whether node `parent` can take one more child.
pub fn has_room(parent: &NodeDef) -> bool {
    if parent.kind == "hold" {
        return parent.child.is_none() || parent.on_hold.is_none();
    }
    let children = parent.children.as_ref().map_or(0, Vec::len);
    room(&parent.kind).is_none_or(|max| children < max)
}

/// Why a structural edit was not made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    NoSuchNode,
    /// The parent takes no more children.
    NoRoom,
    /// The root has no parent and no siblings.
    Root,
    /// A node cannot go inside itself.
    IntoItself,
    /// Already first or last among its siblings, or not among siblings
    /// (a `hold`'s `child` and `on_hold`).
    AtEnd,
}

/// Where under a parent a node goes (D153).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Before child `n` of a node with `children`; its child count for
    /// after the last.
    Index(usize),
    /// A `hold`'s empty `child`.
    HoldChild,
    /// A `hold`'s empty `on_hold`.
    OnHold,
}

/// An insert point: a place on the tree where a node may go (D153).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub parent: NodePath,
    pub slot: Slot,
}

impl Place {
    /// The path the node put here has.
    pub fn path(&self) -> NodePath {
        let mut path = self.parent.clone();
        path.steps.push(match self.slot {
            Slot::Index(n) => PathStep::Child(n),
            Slot::HoldChild => PathStep::HoldChild,
            Slot::OnHold => PathStep::OnHold,
        });
        path
    }
}

/// The empty places of node `parent`, at `parent_path`: before, between,
/// and after the children of a node that takes any number; the one place
/// of a node that takes one and has none; a `hold`'s empty `child` and
/// `on_hold`.
fn places_in(parent: &NodeDef, parent_path: &NodePath) -> Vec<Place> {
    let at = |slot| Place {
        parent: parent_path.clone(),
        slot,
    };
    if parent.kind == "hold" {
        let mut out = Vec::new();
        if parent.child.is_none() {
            out.push(at(Slot::HoldChild));
        }
        if parent.on_hold.is_none() {
            out.push(at(Slot::OnHold));
        }
        return out;
    }
    let count = parent.children.as_ref().map_or(0, Vec::len);
    match room(&parent.kind) {
        None => (0..=count).map(|n| at(Slot::Index(n))).collect(),
        Some(max) if count < max => vec![at(Slot::Index(count))],
        Some(_) => Vec::new(),
    }
}

/// The place after the last child of the node at `parent`, or its empty
/// place (a `hold`'s `child`, then its `on_hold`): where a node goes when
/// a place is not chosen, and the default mark with a node selected.
pub fn last_place(behavior: &BehaviorDef, parent: &NodePath) -> Result<Place, Refused> {
    let node = node_at(behavior, parent).ok_or(Refused::NoSuchNode)?;
    let all = places_in(node, parent).into_iter();
    // A hold's first empty part; any other node's last place.
    let pick = if node.kind == "hold" {
        all.take(1).next()
    } else {
        all.last()
    };
    pick.ok_or(Refused::NoRoom)
}

/// Every kind in `node` and under it may be in a tree at `place`: of the
/// owner (`tool`), with or without step parameters (`steps`), and in a
/// handler or not.
#[cfg_attr(not(test), allow(dead_code))] // the insert points, step 14.6
fn allowed(node: &NodeDef, place: &Place, tool: bool, steps: bool) -> bool {
    fn all(node: &NodeDef, ok: &dyn Fn(&str) -> bool) -> bool {
        ok(&node.kind) && parts(node).into_iter().all(|(_, p)| all(p, ok))
    }
    let handler = in_handler(&place.path());
    all(node, &|kind| {
        kinds_for(tool, steps, handler).any(|k| k == kind)
    })
}

/// Every place `node` may go in `behavior`, in the order of a compiled
/// tree: the root tree, then its `on_abort`. `tool` and `steps` as in
/// [`kinds_for`]. With `moving`, the node is the one at that path: no
/// place inside it, and not the two places either side of it, where it
/// already is. The tree's rules are here and in the file's check; a
/// screen draws only these.
#[cfg_attr(not(test), allow(dead_code))] // the insert points, step 14.6
pub fn places(
    behavior: &BehaviorDef,
    node: &NodeDef,
    tool: bool,
    steps: bool,
    moving: Option<&NodePath>,
) -> Vec<Place> {
    let mut out = Vec::new();
    for path in paths(behavior) {
        if let Some(from) = moving
            && path.on_abort == from.on_abort
            && path.steps.starts_with(&from.steps)
        {
            continue;
        }
        let Some(parent) = node_at(behavior, &path) else {
            continue;
        };
        for place in places_in(parent, &path) {
            if let Some(from) = moving
                && let (Some(up), Some(PathStep::Child(k))) =
                    (self::parent(from), from.steps.last().copied())
                && place.parent == up
                && (place.slot == Slot::Index(k) || place.slot == Slot::Index(k + 1))
            {
                continue;
            }
            if allowed(node, &place, tool, steps) {
                out.push(place);
            }
        }
    }
    out
}

/// The default mark with the node at `selected` selected: the place after
/// its last child, or its empty place, if it is among `places`.
#[cfg_attr(not(test), allow(dead_code))] // the insert points, step 14.6
pub fn default_place(
    behavior: &BehaviorDef,
    places: &[Place],
    selected: &NodePath,
) -> Option<Place> {
    last_place(behavior, selected)
        .ok()
        .filter(|p| places.contains(p))
}

/// Put `node` at `place`; its path.
pub fn insert(
    behavior: &mut BehaviorDef,
    place: &Place,
    node: NodeDef,
) -> Result<NodePath, Refused> {
    let parent = node_at(behavior, &place.parent).ok_or(Refused::NoSuchNode)?;
    if !places_in(parent, &place.parent).contains(place) {
        return Err(Refused::NoRoom);
    }
    let target = node_at_mut(behavior, &place.parent).ok_or(Refused::NoSuchNode)?;
    match place.slot {
        Slot::Index(n) => target.children.get_or_insert_with(Vec::new).insert(n, node),
        Slot::HoldChild => target.child = Some(Box::new(node)),
        Slot::OnHold => target.on_hold = Some(Box::new(node)),
    }
    Ok(place.path())
}

/// Add `node` at the last place of `parent` ([`last_place`]); its path.
pub fn add_child(
    behavior: &mut BehaviorDef,
    parent: &NodePath,
    node: NodeDef,
) -> Result<NodePath, Refused> {
    let place = last_place(behavior, parent)?;
    insert(behavior, &place, node)
}

/// Put the node at `path` inside a new node of `kind`, in its place: a
/// `hold`'s `child`, or the only child of any other wrapper.
pub fn wrap(
    behavior: &mut BehaviorDef,
    path: &NodePath,
    kind: &str,
    states: &[String],
) -> Result<(), Refused> {
    if !WRAPPERS.contains(&kind) {
        return Err(Refused::NoRoom);
    }
    let target = node_at_mut(behavior, path).ok_or(Refused::NoSuchNode)?;
    let mut outer = new_node(kind, states);
    let inner = std::mem::take(target);
    if kind == "hold" {
        outer.child = Some(Box::new(inner));
    } else {
        outer.children = Some(vec![inner]);
    }
    *target = outer;
    Ok(())
}

/// Take the node at `path` out, with its children; it is returned. The
/// root of the behavior's `on_abort` takes the `on_abort` away; the root
/// tree's root stays.
pub fn remove(behavior: &mut BehaviorDef, path: &NodePath) -> Result<NodeDef, Refused> {
    let Some(up) = parent(path) else {
        if path.on_abort {
            return behavior.on_abort.take().ok_or(Refused::NoSuchNode);
        }
        return Err(Refused::Root);
    };
    let last = *path.steps.last().ok_or(Refused::Root)?;
    let parent = node_at_mut(behavior, &up).ok_or(Refused::NoSuchNode)?;
    match last {
        PathStep::Child(n) => {
            let children = parent.children.as_mut().ok_or(Refused::NoSuchNode)?;
            if n >= children.len() {
                return Err(Refused::NoSuchNode);
            }
            Ok(children.remove(n))
        }
        PathStep::HoldChild => parent.child.take().map(|b| *b).ok_or(Refused::NoSuchNode),
        PathStep::OnHold => parent.on_hold.take().map(|b| *b).ok_or(Refused::NoSuchNode),
    }
}

/// Move the node at `path` one place left (`-1`) or right (`1`) among its
/// siblings; its new path.
pub fn shift(behavior: &mut BehaviorDef, path: &NodePath, by: isize) -> Result<NodePath, Refused> {
    let up = parent(path).ok_or(Refused::Root)?;
    let Some(PathStep::Child(last)) = path.steps.last().copied() else {
        return Err(Refused::AtEnd);
    };
    let siblings = node_at_mut(behavior, &up)
        .and_then(|p| p.children.as_mut())
        .ok_or(Refused::NoSuchNode)?;
    let to = last.checked_add_signed(by).ok_or(Refused::AtEnd)?;
    if to >= siblings.len() || last >= siblings.len() {
        return Err(Refused::AtEnd);
    }
    siblings.swap(last, to);
    let mut new = up;
    new.steps.push(PathStep::Child(to));
    Ok(new)
}

/// Move the node at `from` to `to`; its new path. Never into itself.
pub fn move_to(
    behavior: &mut BehaviorDef,
    from: &NodePath,
    to: &Place,
) -> Result<NodePath, Refused> {
    let up = parent(from).ok_or(Refused::Root)?;
    if to.parent.on_abort == from.on_abort && to.parent.steps.starts_with(&from.steps) {
        return Err(Refused::IntoItself);
    }
    let target = node_at(behavior, &to.parent).ok_or(Refused::NoSuchNode)?;
    if !places_in(target, &to.parent).contains(to) {
        return Err(Refused::NoRoom);
    }
    // Taking `from` out moves its later siblings: the place itself, if it
    // is among them, and `to`'s parent, if it is under one of them.
    let mut to = to.clone();
    let depth = up.steps.len();
    if let Some(PathStep::Child(last)) = from.steps.last().copied()
        && to.parent.on_abort == from.on_abort
    {
        if to.parent == up
            && let Slot::Index(k) = &mut to.slot
            && *k > last
        {
            *k -= 1;
        }
        if to.parent.steps.len() > depth
            && to.parent.steps.starts_with(&up.steps)
            && let PathStep::Child(k) = &mut to.parent.steps[depth]
            && *k > last
        {
            *k -= 1;
        }
    }
    let node = remove(behavior, from)?;
    insert(behavior, &to, node)
}

/// A draft of one behavior and its owner's states.
#[derive(Clone, Debug)]
pub struct Draft {
    /// The owner's place in the description's owners, and its name.
    pub owner: usize,
    pub owner_name: String,
    /// The saved behavior's name; `None` for one not yet saved.
    pub original: Option<String>,
    content: Content,
    opened: Content,
    undo: Vec<Content>,
    redo: Vec<Content>,
    /// The selected node, by its place in [`paths`].
    pub selected: Option<usize>,
    /// Counts the changes, so a check is made once per change.
    pub generation: u64,
}

impl Draft {
    pub fn open(
        owner: usize,
        owner_name: &str,
        original: Option<String>,
        states: Vec<String>,
        behavior: BehaviorDef,
    ) -> Self {
        let content = Content { states, behavior };
        Draft {
            owner,
            owner_name: owner_name.to_owned(),
            original,
            opened: content.clone(),
            content,
            undo: Vec::new(),
            redo: Vec::new(),
            selected: None,
            generation: 0,
        }
    }

    pub fn content(&self) -> &Content {
        &self.content
    }

    /// Something differs from what was opened, or it was never saved.
    pub fn changed(&self) -> bool {
        self.original.is_none() || self.content != self.opened
    }

    /// Make an edit; it can be undone. An edit that changes nothing is not
    /// kept.
    pub fn edit<T>(&mut self, change: impl FnOnce(&mut Content) -> T) -> T {
        let before = self.content.clone();
        let out = change(&mut self.content);
        if self.content != before {
            self.undo.push(before);
            self.redo.clear();
            self.generation += 1;
        }
        out
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(before) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.content, before));
            self.generation += 1;
            self.keep_selection();
        }
    }

    pub fn redo(&mut self) {
        if let Some(after) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.content, after));
            self.generation += 1;
            self.keep_selection();
        }
    }

    /// The selected node's path.
    pub fn selected_path(&self) -> Option<NodePath> {
        paths(&self.content.behavior).get(self.selected?).cloned()
    }

    /// Select the node at `path`.
    pub fn select_path(&mut self, path: &NodePath) {
        self.selected = paths(&self.content.behavior).iter().position(|p| p == path);
    }

    /// A selection past the end of a smaller tree is dropped.
    fn keep_selection(&mut self) {
        let count = paths(&self.content.behavior).len();
        if self.selected.is_some_and(|n| n >= count) {
            self.selected = None;
        }
    }
}

/// Who names state `state` of owner `owner`: `set_state` nodes of the
/// owner's behaviors, and for a system the tool's conditions on it.
/// `behaviors` are the owner's, `tool` the tool's.
pub fn state_users(
    owner: &str,
    state: &str,
    behaviors: &[&BehaviorDef],
    tool: &[&BehaviorDef],
) -> Vec<String> {
    fn names(node: &NodeDef, check: &dyn Fn(&NodeDef) -> bool) -> bool {
        check(node) || parts(node).into_iter().any(|(_, c)| names(c, check))
    }
    let in_behavior = |b: &BehaviorDef, check: &dyn Fn(&NodeDef) -> bool| {
        names(&b.root, check) || b.on_abort.as_ref().is_some_and(|a| names(a, check))
    };
    let mut out = Vec::new();
    let own = |n: &NodeDef| n.kind == "set_state" && n.state.as_deref() == Some(state);
    for b in behaviors {
        if in_behavior(b, &own) {
            out.push(format!("{owner}.{}", b.name));
        }
    }
    if owner != vc_api::behavior::TOOL {
        let tool_names = |n: &NodeDef| {
            let both = n
                .conditions
                .iter()
                .flatten()
                .chain(n.while_.iter().flatten());
            both.into_iter().any(|c: &ConditionDef| {
                c.system.as_deref() == Some(owner) && c.state.as_deref() == Some(state)
            })
        };
        for b in tool {
            if in_behavior(b, &tool_names) {
                out.push(format!("tool.{}", b.name));
            }
        }
    }
    out
}

/// What a node as written says: its title, or one made as a saved node's
/// is, and a line for each command, condition, or target.
pub fn written_text(node: &NodeDef) -> (String, Vec<String>) {
    let label = kind_label(&node.kind);
    let commands: &[CommandDef] = node.commands.as_deref().unwrap_or_default();
    let made = match node.kind.as_str() {
        "repeat" => match (node.forever, node.times) {
            (Some(true), _) => "Repeat forever".to_owned(),
            (_, Some(1)) => "Repeat once".to_owned(),
            (_, Some(n)) => format!("Repeat {n} times"),
            _ => label.to_owned(),
        },
        "wait" => match &node.ms {
            Some(ms) => format!("Wait {}", ms.seconds_text()),
            None => label.to_owned(),
        },
        "set_state" => format!("Set state {}", node.state.as_deref().unwrap_or("?")),
        "hold" => match node.max_retries {
            Some(1) => "Hold, 1 retry".to_owned(),
            Some(n) => format!("Hold, {n} retries"),
            None => label.to_owned(),
        },
        "command" => match commands {
            [one] => {
                let id = one.command.as_deref().unwrap_or("?");
                let verb = vc_api::spec(id).map_or(id, |s| s.label);
                format!("{verb} {}", one.device.as_deref().unwrap_or("?"))
            }
            [] => label.to_owned(),
            many => format!("{} commands", many.len()),
        },
        "run" => format!(
            "Run {}.{}",
            node.system.as_deref().unwrap_or("?"),
            node.behavior.as_deref().unwrap_or("?")
        ),
        _ => label.to_owned(),
    };
    let title = node.title.clone().unwrap_or(made);
    let mut lines: Vec<String> = commands
        .iter()
        .map(|c| {
            let mut line = format!(
                "{} {}",
                c.device.as_deref().unwrap_or("?"),
                c.command.as_deref().unwrap_or("?")
            );
            if let Some(v) = &c.value {
                line.push_str(&format!(" {v}"));
            }
            if let Some(u) = &c.until {
                line.push_str(&format!(" until {u}"));
            }
            line
        })
        .collect();
    lines.extend(node.conditions.iter().flatten().map(condition_line));
    // A counting wait (Goal 11, D119).
    lines.extend(
        node.while_
            .iter()
            .flatten()
            .map(|c| format!("while {}", condition_line(c))),
    );
    if let Some(grace) = node.grace_ms {
        lines.push(format!("grace {grace} ms"));
    }
    if let Some(window) = &node.window {
        lines.push(format!("window {window}"));
    }
    if node.kind == "run" {
        lines.push(format!(
            "{}.{}",
            node.system.as_deref().unwrap_or("?"),
            node.behavior.as_deref().unwrap_or("?")
        ));
    }
    if let Some(t) = &node.timeout_ms {
        lines.push(format!("up to {}", t.seconds_text()));
    }
    (title, lines)
}

fn condition_line(c: &ConditionDef) -> String {
    if let Some(system) = &c.system {
        return format!("{system} is {}", c.state.as_deref().unwrap_or("?"));
    }
    if let Some(signal) = &c.signal {
        let on = if c.on == Some(false) { "off" } else { "on" };
        return format!("{signal} {on}");
    }
    if let Some(param) = &c.param {
        return format!("{param} is {}", c.is.as_deref().unwrap_or("?"));
    }
    let device = c.device.as_deref().unwrap_or("?");
    match (&c.above, &c.below, &c.state) {
        (Some(a), Some(b), _) => format!("{device} between {a} and {b}"),
        (Some(a), None, _) => format!("{device} above {a}"),
        (None, Some(b), _) => format!("{device} below {b}"),
        (None, None, Some(s)) => format!("{device} {s}"),
        (None, None, None) => device.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> NodeDef {
        // sequence(success, selector(failure, wait), success)
        let mut root = new_node("sequence", &[]);
        let mut selector = new_node("selector", &[]);
        selector.children = Some(vec![new_node("failure", &[]), new_node("wait", &[])]);
        root.children = Some(vec![
            new_node("success", &[]),
            selector,
            new_node("success", &[]),
        ]);
        root
    }

    /// A behavior whose root is [`tree`].
    fn behavior() -> BehaviorDef {
        let mut b = new_behavior("b");
        b.root = tree();
        b
    }

    fn at(children: &[usize]) -> NodePath {
        NodePath::in_root(children)
    }

    fn place(parent: &[usize], n: usize) -> Place {
        Place {
            parent: at(parent),
            slot: Slot::Index(n),
        }
    }

    fn kinds(b: &BehaviorDef) -> Vec<String> {
        paths(b)
            .iter()
            .map(|p| node_at(b, p).unwrap().kind.clone())
            .collect()
    }

    #[test]
    fn paths_are_depth_first_like_a_compiled_tree() {
        let b = behavior();
        assert_eq!(
            paths(&b),
            [
                at(&[]),
                at(&[0]),
                at(&[1]),
                at(&[1, 0]),
                at(&[1, 1]),
                at(&[2])
            ]
        );
        assert_eq!(node_at(&b, &at(&[1, 1])).unwrap().kind, "wait");
        assert!(node_at(&b, &at(&[1, 5])).is_none());
    }

    #[test]
    fn a_child_goes_last_only_where_there_is_room() {
        let mut b = behavior();
        let path = add_child(&mut b, &at(&[1]), new_node("check", &[])).unwrap();
        assert_eq!(path, at(&[1, 2]));
        assert_eq!(
            add_child(&mut b, &at(&[0]), new_node("check", &[])),
            Err(Refused::NoRoom),
            "a success takes no children"
        );
        let mut invert = new_node("invert", &[]);
        invert.children = Some(vec![new_node("success", &[])]);
        let inv = add_child(&mut b, &at(&[]), invert).unwrap();
        assert_eq!(
            add_child(&mut b, &inv, new_node("success", &[])),
            Err(Refused::NoRoom),
            "an invert takes one"
        );
    }

    #[test]
    fn wrap_delete_shift_and_move() {
        let mut b = behavior();
        wrap(&mut b, &at(&[0]), "repeat", &[]).unwrap();
        assert_eq!(node_at(&b, &at(&[0])).unwrap().kind, "repeat");
        assert_eq!(node_at(&b, &at(&[0, 0])).unwrap().kind, "success");
        // The root can be wrapped too.
        wrap(&mut b, &at(&[]), "invert", &[]).unwrap();
        assert_eq!(b.root.kind, "invert");
        b.root = node_at(&b, &at(&[0])).unwrap().clone();

        assert_eq!(remove(&mut b, &at(&[])), Err(Refused::Root));
        let removed = remove(&mut b, &at(&[1])).unwrap();
        assert_eq!(removed.kind, "selector");
        assert_eq!(kinds(&b), ["sequence", "repeat", "success", "success"]);

        let mut b = behavior();
        assert_eq!(shift(&mut b, &at(&[0]), -1), Err(Refused::AtEnd));
        assert_eq!(shift(&mut b, &at(&[0]), 1), Ok(at(&[1])));
        assert_eq!(node_at(&b, &at(&[0])).unwrap().kind, "selector");
        assert_eq!(shift(&mut b, &at(&[2]), 1), Err(Refused::AtEnd));

        // The last success into the selector, past its own earlier sibling.
        let mut b = behavior();
        assert_eq!(move_to(&mut b, &at(&[0]), &place(&[1], 2)), Ok(at(&[0, 2])));
        assert_eq!(
            kinds(&b),
            [
                "sequence", "selector", "failure", "wait", "success", "success"
            ]
        );
        let mut b = behavior();
        assert_eq!(
            move_to(&mut b, &at(&[1]), &place(&[1, 0], 0)),
            Err(Refused::IntoItself)
        );
        assert_eq!(
            move_to(&mut b, &at(&[]), &place(&[1], 0)),
            Err(Refused::Root)
        );
        assert_eq!(
            move_to(&mut b, &at(&[1, 0]), &place(&[0], 0)),
            Err(Refused::NoRoom)
        );
    }

    /// Goal 14: a node is put before, between, or after siblings, or in an
    /// empty place, and nowhere else.
    #[test]
    fn a_node_is_inserted_at_each_place() {
        for n in 0..=3 {
            let mut b = behavior();
            assert_eq!(
                insert(&mut b, &place(&[], n), new_node("wait", &[])),
                Ok(at(&[n]))
            );
            assert_eq!(node_at(&b, &at(&[n])).unwrap().kind, "wait");
            assert_eq!(b.root.children.as_ref().unwrap().len(), 4);
        }
        let mut b = behavior();
        assert_eq!(
            insert(&mut b, &place(&[], 4), new_node("wait", &[])),
            Err(Refused::NoRoom),
            "past the last child"
        );
        assert_eq!(
            insert(&mut b, &place(&[0], 0), new_node("wait", &[])),
            Err(Refused::NoRoom),
            "a success takes no children"
        );
        // An invert takes one: its empty place, then none.
        let inv = add_child(&mut b, &at(&[]), new_node("invert", &[])).unwrap();
        assert_eq!(
            insert(&mut b, &place(&[3], 1), new_node("wait", &[])),
            Err(Refused::NoRoom)
        );
        assert_eq!(
            insert(&mut b, &place(&[3], 0), new_node("wait", &[])),
            Ok(at(&[3, 0]))
        );
        assert_eq!(last_place(&b, &inv), Err(Refused::NoRoom));
    }

    fn only(b: &BehaviorDef, kind: &str, tool: bool, steps: bool) -> Vec<Place> {
        places(b, &new_node(kind, &[]), tool, steps, None)
    }

    /// Goal 14: the places each kind may go, in a system tree and a tool
    /// tree; a sequence of three children has four marks under it.
    #[test]
    fn the_places_a_kind_may_go_in_a_system_and_a_tool_tree() {
        let b = behavior();
        let all = only(&b, "wait", false, false);
        assert_eq!(
            all,
            [
                place(&[], 0),
                place(&[], 1),
                place(&[], 2),
                place(&[], 3),
                place(&[1], 0),
                place(&[1], 1),
                place(&[1], 2),
            ]
        );
        assert_eq!(only(&b, "command", false, false), all);
        assert!(
            only(&b, "run", false, false).is_empty(),
            "a system runs no behavior"
        );
        assert_eq!(only(&b, "run", true, false), all);
        assert!(
            only(&b, "command", true, false).is_empty(),
            "the tool commands no device"
        );
        assert!(
            only(&b, "steps", false, false).is_empty(),
            "no step parameters"
        );
        assert_eq!(only(&b, "steps", false, true), all);
        // A sequence holding a command may not go into a tool's tree.
        let mut seq = new_node("sequence", &[]);
        seq.children = Some(vec![new_node("command", &[])]);
        assert!(places(&b, &seq, true, false, None).is_empty());
        assert_eq!(places(&b, &seq, false, false, None), all);
    }

    /// Goal 14: an `on_abort` and a `hold`'s `on_hold` take no `hold` and
    /// no `steps`, nor a node with one inside it.
    #[test]
    fn the_places_a_kind_may_go_in_an_on_abort_and_a_hold() {
        let mut b = behavior();
        b.on_abort = Some(new_on_abort());
        let abort = |n| Place {
            parent: NodePath::on_abort(),
            slot: Slot::Index(n),
        };
        let wait = only(&b, "wait", false, true);
        assert_eq!(wait.len(), 9);
        assert_eq!(wait[7..], [abort(0), abort(1)]);
        for kind in ["hold", "steps"] {
            let p = only(&b, kind, false, true);
            assert_eq!(p.len(), 7, "{kind}");
            assert!(p.iter().all(|p| !p.parent.on_abort), "{kind}");
        }

        // A hold with its on_hold taken out: its empty on_hold is a place,
        // for a wait and not for a hold or a sequence with a hold in it.
        let mut b = behavior();
        wrap(&mut b, &at(&[1]), "hold", &[]).unwrap();
        let on_hold = NodePath {
            on_abort: false,
            steps: vec![PathStep::Child(1), PathStep::OnHold],
        };
        remove(&mut b, &on_hold).unwrap();
        let empty = Place {
            parent: at(&[1]),
            slot: Slot::OnHold,
        };
        assert!(only(&b, "wait", false, false).contains(&empty));
        assert!(!only(&b, "hold", false, false).contains(&empty));
        let mut seq = new_node("sequence", &[]);
        seq.children = Some(vec![new_node("hold", &[])]);
        assert!(!places(&b, &seq, false, false, None).contains(&empty));
        assert_eq!(last_place(&b, &at(&[1])), Ok(empty.clone()));
        // With the child gone too, the child's place comes first.
        let child = NodePath {
            on_abort: false,
            steps: vec![PathStep::Child(1), PathStep::HoldChild],
        };
        remove(&mut b, &child).unwrap();
        let first = Place {
            parent: at(&[1]),
            slot: Slot::HoldChild,
        };
        assert_eq!(last_place(&b, &at(&[1])), Ok(first.clone()));
        assert_eq!(
            only(&b, "wait", false, false)
                .into_iter()
                .filter(|p| p.parent == at(&[1]))
                .collect::<Vec<_>>(),
            [first, empty]
        );
    }

    /// Goal 14: a dragged node has no place inside itself, nor either side
    /// of where it is; dropped on a place, it goes there.
    #[test]
    fn a_node_is_never_moved_into_itself() {
        let b = behavior();
        let selector = node_at(&b, &at(&[1])).unwrap().clone();
        assert_eq!(
            places(&b, &selector, false, false, Some(&at(&[1]))),
            [place(&[], 0), place(&[], 3)]
        );
        let first = node_at(&b, &at(&[0])).unwrap().clone();
        let to = places(&b, &first, false, false, Some(&at(&[0])));
        assert_eq!(
            to,
            [
                place(&[], 2),
                place(&[], 3),
                place(&[1], 0),
                place(&[1], 1),
                place(&[1], 2),
            ]
        );
        // Between the selector's two children.
        let mut moved = b.clone();
        assert_eq!(
            move_to(&mut moved, &at(&[0]), &place(&[1], 1)),
            Ok(at(&[0, 1]))
        );
        assert_eq!(
            kinds(&moved),
            [
                "sequence", "selector", "failure", "success", "wait", "success"
            ]
        );
        // After the last: the first child is now last.
        let mut moved = b.clone();
        assert_eq!(move_to(&mut moved, &at(&[0]), &place(&[], 3)), Ok(at(&[2])));
        assert_eq!(
            kinds(&moved),
            [
                "sequence", "selector", "failure", "wait", "success", "success"
            ]
        );
        // The selector before the first child.
        let mut moved = b.clone();
        assert_eq!(move_to(&mut moved, &at(&[1]), &place(&[], 0)), Ok(at(&[0])));
        assert_eq!(
            kinds(&moved),
            [
                "sequence", "selector", "failure", "wait", "success", "success"
            ]
        );
        // Into itself, from any depth, is refused.
        let mut b = behavior();
        assert_eq!(
            move_to(&mut b, &at(&[1]), &place(&[1], 0)),
            Err(Refused::IntoItself)
        );
    }

    /// Goal 14: with a node selected, the default mark is after its last
    /// child; arm, Enter, arm, Enter adds two children at the end, in order.
    #[test]
    fn the_default_place_is_after_the_selected_nodes_last_child() {
        let mut b = behavior();
        let marks = only(&b, "wait", false, false);
        assert_eq!(default_place(&b, &marks, &at(&[])), Some(place(&[], 3)));
        assert_eq!(default_place(&b, &marks, &at(&[1])), Some(place(&[1], 2)));
        assert_eq!(default_place(&b, &marks, &at(&[0])), None, "a success");
        for kind in ["wait", "check"] {
            let marks = only(&b, kind, false, false);
            let p = default_place(&b, &marks, &at(&[])).unwrap();
            insert(&mut b, &p, new_node(kind, &[])).unwrap();
        }
        assert_eq!(
            kinds(&b)[5..],
            ["success", "wait", "check"],
            "after the last success"
        );
        // A kind this tree may not have has no default either.
        let marks = only(&b, "steps", false, false);
        assert_eq!(default_place(&b, &marks, &at(&[])), None);
    }

    /// Goal 14: an insert and a move are each one undo.
    #[test]
    fn an_insert_and_a_move_are_each_undone() {
        let opened = behavior();
        let mut draft = Draft::open(0, "chamber", Some("b".into()), Vec::new(), opened.clone());
        let at_1 = draft
            .edit(|c| insert(&mut c.behavior, &place(&[], 1), new_node("wait", &[])))
            .unwrap();
        draft.select_path(&at_1);
        assert_eq!(kinds(&draft.content().behavior)[2], "wait");
        draft.undo();
        assert_eq!(draft.content().behavior, opened);
        draft.redo();
        assert_eq!(kinds(&draft.content().behavior)[2], "wait");
        draft.undo();
        draft
            .edit(|c| move_to(&mut c.behavior, &at(&[2]), &place(&[1], 0)))
            .unwrap();
        assert_ne!(draft.content().behavior, opened);
        draft.undo();
        assert_eq!(draft.content().behavior, opened);
        assert!(!draft.changed());
        // A refused move is not an edit and leaves nothing to undo.
        let _ = draft.edit(|c| move_to(&mut c.behavior, &at(&[1]), &place(&[1], 0)));
        assert!(!draft.can_undo());
    }

    /// Goal 11: a `hold`'s `child` and `on_hold`, and the behavior's
    /// `on_abort`, are edited like any tree, in the compiled order.
    #[test]
    fn a_hold_and_an_on_abort_are_edited_like_any_tree() {
        let mut b = behavior();
        // Wrapping makes the node the hold's child; its on_hold succeeds.
        wrap(&mut b, &at(&[1]), "hold", &[]).unwrap();
        let hold = at(&[1]);
        let child = NodePath {
            on_abort: false,
            steps: vec![PathStep::Child(1), PathStep::HoldChild],
        };
        let on_hold = NodePath {
            on_abort: false,
            steps: vec![PathStep::Child(1), PathStep::OnHold],
        };
        assert_eq!(node_at(&b, &child).unwrap().kind, "selector");
        assert_eq!(node_at(&b, &on_hold).unwrap().kind, "success");
        assert_eq!(
            kinds(&b),
            [
                "sequence", "success", "hold", "selector", "failure", "wait", "success", "success"
            ]
        );
        assert!(in_handler(&on_hold) && !in_handler(&child));
        // Full; the on_hold goes, and the next add fills it again.
        assert_eq!(
            add_child(&mut b, &hold, new_node("check", &[])),
            Err(Refused::NoRoom)
        );
        assert_eq!(remove(&mut b, &on_hold).unwrap().kind, "success");
        assert_eq!(
            add_child(&mut b, &hold, new_node("set_state", &[])),
            Ok(on_hold.clone())
        );
        // A hold's parts are not siblings to shift among.
        assert_eq!(shift(&mut b, &child, 1), Err(Refused::AtEnd));
        // Into the on_hold's place, which a cut left empty.
        remove(&mut b, &on_hold).unwrap();
        let empty = Place {
            parent: hold.clone(),
            slot: Slot::OnHold,
        };
        assert_eq!(move_to(&mut b, &at(&[2]), &empty), Ok(on_hold.clone()));

        // The on_abort after the root tree; its root takes it away.
        b.on_abort = Some(new_on_abort());
        let top = NodePath::on_abort();
        let n = paths(&b).iter().position(|p| *p == top).unwrap();
        assert_eq!(n, paths(&b).len() - 2, "its sequence, then its success");
        assert!(in_handler(&top));
        let added = add_child(&mut b, &top, new_node("wait", &[])).unwrap();
        assert_eq!(
            added,
            NodePath {
                on_abort: true,
                steps: vec![PathStep::Child(1)]
            }
        );
        assert_eq!(remove(&mut b, &top).unwrap().kind, "sequence");
        assert_eq!(b.on_abort, None);
        assert_eq!(
            kinds_for(false, true, true)
                .filter(|k| ["hold", "steps"].contains(k))
                .count(),
            0
        );
    }

    #[test]
    fn undo_and_redo_follow_each_change_and_skip_none() {
        let mut d = Draft::open(
            1,
            "chamber",
            Some("b".into()),
            vec!["a".into()],
            new_behavior("b"),
        );
        assert!(!d.changed());
        d.edit(|c| c.behavior.title = Some("B".into()));
        d.edit(|c| c.states.push("z".into()));
        d.edit(|_| ());
        assert!(d.changed());
        assert_eq!(d.generation, 2);
        d.undo();
        assert_eq!(d.content().states, ["a"]);
        d.undo();
        assert!(!d.changed());
        assert!(!d.can_undo());
        d.redo();
        assert_eq!(d.content().behavior.title.as_deref(), Some("B"));
        // A new change drops what could be redone.
        d.edit(|c| c.behavior.title = None);
        assert!(!d.can_redo());
        // A new behavior is changed from the start: it has never been saved.
        let n = Draft::open(0, "tool", None, Vec::new(), new_behavior("n"));
        assert!(n.changed());
    }

    #[test]
    fn a_selection_follows_paths_and_is_dropped_when_the_node_goes() {
        let mut d = Draft::open(
            1,
            "chamber",
            Some("b".into()),
            Vec::new(),
            new_behavior("b"),
        );
        d.select_path(&at(&[0]));
        assert_eq!(d.selected, Some(1));
        d.edit(|c| remove(&mut c.behavior, &at(&[0])).map(|_| ()))
            .unwrap();
        d.undo();
        assert_eq!(d.selected_path(), Some(at(&[0])));
        d.redo();
        assert_eq!(d.selected, None);
    }

    #[test]
    fn a_state_is_named_by_its_owners_set_state_and_the_tools_conditions() {
        let mut own = new_behavior("pump_down");
        add_child(&mut own, &at(&[]), {
            let mut n = new_node("set_state", &[]);
            n.state = Some("high_vacuum".into());
            n
        })
        .unwrap();
        let mut tool = new_behavior("prepare");
        add_child(&mut tool, &at(&[]), {
            let mut n = new_node("check", &[]);
            n.conditions = Some(vec![ConditionDef {
                system: Some("chamber".into()),
                state: Some("vented".into()),
                ..ConditionDef::default()
            }]);
            n
        })
        .unwrap();
        let users = |state| state_users("chamber", state, &[&own], &[&tool]);
        assert_eq!(users("high_vacuum"), ["chamber.pump_down"]);
        assert_eq!(users("vented"), ["tool.prepare"]);
        assert!(users("venting").is_empty());
    }

    #[test]
    fn a_written_node_reads_as_a_saved_one_would() {
        let mut command = new_node("command", &[]);
        command.commands = Some(vec![CommandDef {
            device: Some("v_rough".into()),
            command: Some("valve.open".into()),
            value: None,
            until: Some("open".into()),
        }]);
        assert_eq!(
            written_text(&command),
            (
                "Open v_rough".to_owned(),
                vec!["v_rough valve.open until open".to_owned()]
            )
        );
        let mut wait = new_node("wait_until", &[]);
        wait.conditions = Some(vec![ConditionDef {
            device: Some("g_chamber".into()),
            below: Some(vc_config::Number::Value(0.1)),
            ..ConditionDef::default()
        }]);
        wait.timeout_ms = Some(vc_config::Number::Value(60_000));
        wait.title = Some("Wait for 0.1 Torr".into());
        let (title, lines) = written_text(&wait);
        assert_eq!(title, "Wait for 0.1 Torr");
        assert_eq!(lines, ["g_chamber below 0.1", "up to 60 s"]);
        assert_eq!(unique_name("a", &["a", "a_2"]), "a_3");
        assert_eq!(unique_name("b", &["a"]), "b");
        assert_eq!(
            kinds_for(true, false, false)
                .filter(|k| *k == "command")
                .count(),
            0
        );
        assert_eq!(
            kinds_for(false, false, false)
                .filter(|k| *k == "run")
                .count(),
            0
        );
        assert_eq!(
            kinds_for(false, false, false)
                .filter(|k| *k == "steps")
                .count(),
            0
        );
        assert_eq!(
            kinds_for(false, true, false)
                .filter(|k| *k == "steps")
                .count(),
            1
        );
    }
}
