//! A draft of one behavior on the Behaviors tab (Goal 7 step 7.9): the
//! behavior as written, its owner's states, the edits a person makes, and
//! undo. Nothing here reaches the tool until the draft is saved through
//! the gateway.

use vc_config::{BehaviorDef, CommandDef, ConditionDef, NodeDef};

/// What a draft holds: the owner's states and the behavior.
#[derive(Clone, Debug, PartialEq)]
pub struct Content {
    pub states: Vec<String>,
    pub behavior: BehaviorDef,
}

/// Every kind a node can be, in the palette's order.
pub const KINDS: [&str; 14] = [
    "sequence",
    "selector",
    "parallel",
    "repeat",
    "invert",
    "steps",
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
pub const WRAPPERS: [&str; 6] = [
    "sequence", "selector", "parallel", "repeat", "invert", "steps",
];

/// The kinds an owner's behaviors may have: a system's command devices
/// and never run another behavior; the tool's run system behaviors and
/// never command a device (D72). `steps` only in a behavior whose recipe
/// has step parameters (Goal 9).
pub fn kinds_for(tool: bool, steps: bool) -> impl Iterator<Item = &'static str> {
    KINDS.into_iter().filter(move |k| match *k {
        "command" => !tool,
        "run" => tool,
        "steps" => steps,
        _ => true,
    })
}

/// How a person reads a kind: `Wait until`.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "sequence" => "Sequence",
        "selector" => "Selector",
        "parallel" => "Parallel",
        "repeat" => "Repeat",
        "invert" => "Invert",
        "steps" => "Steps",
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

/// How many children a kind takes: `None` for any number.
fn room(kind: &str) -> Option<usize> {
    match kind {
        "sequence" | "selector" | "parallel" => None,
        "repeat" | "invert" | "steps" => Some(1),
        _ => Some(0),
    }
}

/// A node of `kind` as the palette makes it: valid where it can be, with
/// the first of the owner's states and so on, for the person to change.
pub fn new_node(kind: &str, states: &[String]) -> NodeDef {
    let mut node = NodeDef {
        kind: kind.to_owned(),
        ..NodeDef::default()
    };
    match kind {
        "sequence" | "selector" | "parallel" | "repeat" | "invert" | "steps" => {
            node.children = Some(Vec::new());
            if kind == "repeat" {
                node.times = Some(2);
            }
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
        root,
        on_abort: None,
    }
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

/// The node at `path` (child numbers from the root down).
pub fn node_at<'a>(root: &'a NodeDef, path: &[usize]) -> Option<&'a NodeDef> {
    path.iter()
        .try_fold(root, |node, n| node.children.as_ref()?.get(*n))
}

pub fn node_at_mut<'a>(root: &'a mut NodeDef, path: &[usize]) -> Option<&'a mut NodeDef> {
    path.iter()
        .try_fold(root, |node, n| node.children.as_mut()?.get_mut(*n))
}

/// Every node's path, depth first, a parent before its children: the
/// order of a compiled tree, so index `n` here is node `n` there.
pub fn paths(root: &NodeDef) -> Vec<Vec<usize>> {
    fn walk(node: &NodeDef, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        out.push(path.clone());
        for (n, child) in node.children.iter().flatten().enumerate() {
            path.push(n);
            walk(child, path, out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(root, &mut Vec::new(), &mut out);
    out
}

/// Whether node `parent` can take one more child.
pub fn has_room(parent: &NodeDef) -> bool {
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
    /// Already first or last among its siblings.
    AtEnd,
}

/// Add `node` as the last child of `parent`; the new node's path.
pub fn add_child(
    root: &mut NodeDef,
    parent: &[usize],
    node: NodeDef,
) -> Result<Vec<usize>, Refused> {
    let target = node_at_mut(root, parent).ok_or(Refused::NoSuchNode)?;
    if !has_room(target) {
        return Err(Refused::NoRoom);
    }
    let children = target.children.get_or_insert_with(Vec::new);
    children.push(node);
    let mut path = parent.to_vec();
    path.push(children.len() - 1);
    Ok(path)
}

/// Put the node at `path` inside a new node of `kind`, in its place.
pub fn wrap(
    root: &mut NodeDef,
    path: &[usize],
    kind: &str,
    states: &[String],
) -> Result<(), Refused> {
    if !WRAPPERS.contains(&kind) {
        return Err(Refused::NoRoom);
    }
    let target = node_at_mut(root, path).ok_or(Refused::NoSuchNode)?;
    let mut outer = new_node(kind, states);
    let inner = std::mem::take(target);
    outer.children = Some(vec![inner]);
    *target = outer;
    Ok(())
}

/// Take the node at `path` out, with its children; it is returned.
pub fn remove(root: &mut NodeDef, path: &[usize]) -> Result<NodeDef, Refused> {
    let (last, parent) = path.split_last().ok_or(Refused::Root)?;
    let parent = node_at_mut(root, parent).ok_or(Refused::NoSuchNode)?;
    let children = parent.children.as_mut().ok_or(Refused::NoSuchNode)?;
    if *last >= children.len() {
        return Err(Refused::NoSuchNode);
    }
    Ok(children.remove(*last))
}

/// Move the node at `path` one place left (`-1`) or right (`1`) among its
/// siblings; its new path.
pub fn shift(root: &mut NodeDef, path: &[usize], by: isize) -> Result<Vec<usize>, Refused> {
    let (last, parent) = path.split_last().ok_or(Refused::Root)?;
    let siblings = node_at_mut(root, parent)
        .and_then(|p| p.children.as_mut())
        .ok_or(Refused::NoSuchNode)?;
    let to = last.checked_add_signed(by).ok_or(Refused::AtEnd)?;
    if to >= siblings.len() || *last >= siblings.len() {
        return Err(Refused::AtEnd);
    }
    siblings.swap(*last, to);
    let mut new = parent.to_vec();
    new.push(to);
    Ok(new)
}

/// Move the node at `from` to be the last child of the node at `to`; its
/// new path.
pub fn move_to(root: &mut NodeDef, from: &[usize], to: &[usize]) -> Result<Vec<usize>, Refused> {
    if from.is_empty() {
        return Err(Refused::Root);
    }
    if to.starts_with(from) {
        return Err(Refused::IntoItself);
    }
    let target = node_at(root, to).ok_or(Refused::NoSuchNode)?;
    if !has_room(target) {
        return Err(Refused::NoRoom);
    }
    // Taking `from` out moves its later siblings, and so `to`, if `to` is
    // under one of them.
    let mut to = to.to_vec();
    let (last, parent) = from.split_last().ok_or(Refused::Root)?;
    if to.len() > parent.len() && to.starts_with(parent) && to[parent.len()] > *last {
        to[parent.len()] -= 1;
    }
    let node = remove(root, from)?;
    add_child(root, &to, node)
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
    pub fn selected_path(&self) -> Option<Vec<usize>> {
        paths(&self.content.behavior.root)
            .get(self.selected?)
            .cloned()
    }

    /// Select the node at `path`.
    pub fn select_path(&mut self, path: &[usize]) {
        self.selected = paths(&self.content.behavior.root)
            .iter()
            .position(|p| p == path);
    }

    /// A selection past the end of a smaller tree is dropped.
    fn keep_selection(&mut self) {
        let count = paths(&self.content.behavior.root).len();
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
        check(node) || node.children.iter().flatten().any(|c| names(c, check))
    }
    let mut out = Vec::new();
    let own = |n: &NodeDef| n.kind == "set_state" && n.state.as_deref() == Some(state);
    for b in behaviors {
        if names(&b.root, &own) {
            out.push(format!("{owner}.{}", b.name));
        }
    }
    if owner != vc_api::behavior::TOOL {
        let tool_names = |n: &NodeDef| {
            n.conditions.iter().flatten().any(|c: &ConditionDef| {
                c.system.as_deref() == Some(owner) && c.state.as_deref() == Some(state)
            })
        };
        for b in tool {
            if names(&b.root, &tool_names) {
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

    fn kinds(root: &NodeDef) -> Vec<String> {
        paths(root)
            .iter()
            .map(|p| node_at(root, p).unwrap().kind.clone())
            .collect()
    }

    #[test]
    fn paths_are_depth_first_like_a_compiled_tree() {
        let root = tree();
        assert_eq!(
            paths(&root),
            [vec![], vec![0], vec![1], vec![1, 0], vec![1, 1], vec![2]]
        );
        assert_eq!(node_at(&root, &[1, 1]).unwrap().kind, "wait");
        assert!(node_at(&root, &[1, 5]).is_none());
    }

    #[test]
    fn a_child_goes_last_only_where_there_is_room() {
        let mut root = tree();
        let path = add_child(&mut root, &[1], new_node("check", &[])).unwrap();
        assert_eq!(path, [1, 2]);
        assert_eq!(
            add_child(&mut root, &[0], new_node("check", &[])),
            Err(Refused::NoRoom),
            "a success takes no children"
        );
        let mut invert = new_node("invert", &[]);
        invert.children = Some(vec![new_node("success", &[])]);
        let at = add_child(&mut root, &[], invert).unwrap();
        assert_eq!(
            add_child(&mut root, &at, new_node("success", &[])),
            Err(Refused::NoRoom),
            "an invert takes one"
        );
    }

    #[test]
    fn wrap_delete_shift_and_move() {
        let mut root = tree();
        wrap(&mut root, &[0], "repeat", &[]).unwrap();
        assert_eq!(node_at(&root, &[0]).unwrap().kind, "repeat");
        assert_eq!(node_at(&root, &[0, 0]).unwrap().kind, "success");
        // The root can be wrapped too.
        wrap(&mut root, &[], "invert", &[]).unwrap();
        assert_eq!(root.kind, "invert");
        let mut root = node_at(&root, &[0]).unwrap().clone();

        assert_eq!(remove(&mut root, &[]), Err(Refused::Root));
        let removed = remove(&mut root, &[1]).unwrap();
        assert_eq!(removed.kind, "selector");
        assert_eq!(kinds(&root), ["sequence", "repeat", "success", "success"]);

        let mut root = tree();
        assert_eq!(shift(&mut root, &[0], -1), Err(Refused::AtEnd));
        assert_eq!(shift(&mut root, &[0], 1), Ok(vec![1]));
        assert_eq!(node_at(&root, &[0]).unwrap().kind, "selector");
        assert_eq!(shift(&mut root, &[2], 1), Err(Refused::AtEnd));

        // The last success into the selector, past its own earlier sibling.
        let mut root = tree();
        assert_eq!(move_to(&mut root, &[0], &[1]), Ok(vec![0, 2]));
        assert_eq!(
            kinds(&root),
            [
                "sequence", "selector", "failure", "wait", "success", "success"
            ]
        );
        let mut root = tree();
        assert_eq!(move_to(&mut root, &[1], &[1, 0]), Err(Refused::IntoItself));
        assert_eq!(move_to(&mut root, &[], &[1]), Err(Refused::Root));
        assert_eq!(move_to(&mut root, &[1, 0], &[0]), Err(Refused::NoRoom));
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
        d.select_path(&[0]);
        assert_eq!(d.selected, Some(1));
        d.edit(|c| remove(&mut c.behavior.root, &[0]).map(|_| ()))
            .unwrap();
        d.undo();
        assert_eq!(d.selected_path(), Some(vec![0]));
        d.redo();
        assert_eq!(d.selected, None);
    }

    #[test]
    fn a_state_is_named_by_its_owners_set_state_and_the_tools_conditions() {
        let mut own = new_behavior("pump_down");
        add_child(&mut own.root, &[], {
            let mut n = new_node("set_state", &[]);
            n.state = Some("high_vacuum".into());
            n
        })
        .unwrap();
        let mut tool = new_behavior("prepare");
        add_child(&mut tool.root, &[], {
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
            kinds_for(true, false).filter(|k| *k == "command").count(),
            0
        );
        assert_eq!(kinds_for(false, false).filter(|k| *k == "run").count(), 0);
        assert_eq!(kinds_for(false, false).filter(|k| *k == "steps").count(), 0);
        assert_eq!(kinds_for(false, true).filter(|k| *k == "steps").count(), 1);
    }
}
