//! The Behaviors tab's ribbon while a draft is open (Goal 14, D153): Add
//! as three menus, Control, Decorator, and Leaf; Edit, with Undo, Redo,
//! Cut, Copy, Paste, Delete, Move left, Move right, and a Wrap menu; and
//! Draft, with Fit. Each action is here once, for its entry and its key,
//! with the reason it cannot be done now.
//!
//! A kind and Paste arm (D153): every place the node may go is then
//! marked on the tree ([`marks`]), and a click on a mark, or Enter for the
//! default one, puts it there. A node dragged on the tree is dropped on
//! the same marks.

pub(crate) use editor::Place;
use eframe::egui::{self, Event, Key, Modifiers, Ui};
use vc_config::{NodeDef, NodePath, PathStep};
use vc_theme::Theme;

use crate::edit_panel::{Choices, Clipboard, fill_defaults};
use crate::editor::{
    self, Draft, WRAPPERS, default_place, in_handler, insert, kind_label, kinds_for, move_to,
    new_node, node_at, parent, places, remove, shift, wrap,
};
use crate::icons::RibbonIcon as I;
use crate::ribbon;

/// What is armed, to be put at a mark (D153). One node per arming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Armed {
    /// A new node of this kind.
    Kind(&'static str),
    /// What was cut or copied.
    Paste,
}

/// One thing the ribbon or a key does to the draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Arm a new node of this kind.
    Add(&'static str),
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    MoveLeft,
    MoveRight,
    /// The selected node inside a new node of this kind.
    Wrap(&'static str),
}

/// The Add menus, in order, and their kinds in order (D153). The Leaf
/// menu has Command in a system's trees and Run in the tool's.
const ADD: [(I, &str, &[&str]); 3] = [
    (
        I::Control,
        "Control",
        &["sequence", "selector", "parallel", "all"],
    ),
    (
        I::Decorator,
        "Decorator",
        &["repeat", "invert", "steps", "hold"],
    ),
    (
        I::Leaf,
        "Leaf",
        &[
            "command",
            "run",
            "wait",
            "wait_until",
            "check",
            "set_state",
            "success",
            "failure",
        ],
    ),
];

/// The Edit group's plain entries, in order, before the Wrap menu.
const EDIT: [(Action, I, &str); 8] = [
    (Action::Undo, I::Undo, "Undo"),
    (Action::Redo, I::Redo, "Redo"),
    (Action::Cut, I::Cut, "Cut"),
    (Action::Copy, I::Copy, "Copy"),
    (Action::Paste, I::Paste, "Paste"),
    (Action::Delete, I::Delete, "Delete"),
    (Action::MoveLeft, I::MoveLeft, "Move left"),
    (Action::MoveRight, I::MoveRight, "Move right"),
];

const NONE: &str = "Nothing is selected";

/// The view entry of the Draft group.
const FIT: ribbon::View = ribbon::View {
    icon: I::Fit,
    word: "Fit",
};

/// Whether a menu lists `kind` for this owner: a system's trees command
/// devices and the tool's run behaviors (D72), so each has one of the
/// two and not the other.
fn listed(kind: &str, tool: bool) -> bool {
    match kind {
        "command" => !tool,
        "run" => tool,
        _ => true,
    }
}

/// The draft's recipe has step parameters, so it may have `steps`.
fn has_steps(draft: &Draft) -> bool {
    draft
        .content()
        .behavior
        .recipe
        .as_ref()
        .is_some_and(|s| !s.step.is_empty())
}

/// Why a node of `kind` may not be where `handler` says: in an
/// `on_abort` or `on_hold` or not.
fn kind_why(kind: &str, tool: bool, steps: bool, handler: bool) -> Option<String> {
    if kinds_for(tool, steps, handler).any(|k| k == kind) {
        return None;
    }
    let why = match kind {
        "steps" if !steps => "Steps needs step parameters in the recipe shape",
        "steps" | "hold" => "Not in an on_abort or an on_hold",
        "command" => "The tool's behaviors run behaviors; they command no device",
        "run" => "A system's behaviors command devices; they run no behavior",
        _ => "Not in this tree",
    };
    Some(why.to_owned())
}

/// What Paste would put: what was cut or copied in this owner.
fn pasteable<'c>(draft: &Draft, clipboard: &'c Clipboard) -> Option<&'c NodeDef> {
    clipboard
        .as_ref()
        .filter(|(owner, _)| *owner == draft.owner_name)
        .map(|(_, n)| n)
}

/// Why the node at `path` cannot move by `by` among its siblings.
fn move_why(draft: &Draft, path: &NodePath, by: isize) -> Option<String> {
    let why = match path.steps.last() {
        None => "A tree's top node has no siblings",
        Some(PathStep::Child(n)) => {
            let siblings = parent(path)
                .and_then(|up| node_at(&draft.content().behavior, &up))
                .and_then(|p| p.children.as_ref())
                .map_or(0, Vec::len);
            if by < 0 && *n == 0 {
                "Already the first of its siblings"
            } else if by > 0 && n + 1 >= siblings {
                "Already the last of its siblings"
            } else {
                return None;
            }
        }
        Some(_) => "A hold's child and on_hold keep their places",
    };
    Some(why.to_owned())
}

/// Why `action` cannot be done now; `None` when it can.
pub(crate) fn why(
    action: Action,
    draft: &Draft,
    choices: &Choices,
    clipboard: &Clipboard,
) -> Option<String> {
    let steps = has_steps(draft);
    match action {
        Action::Undo => return (!draft.can_undo()).then(|| "Nothing to undo".to_owned()),
        Action::Redo => return (!draft.can_redo()).then(|| "Nothing to redo".to_owned()),
        // Armed with nothing selected, and greyed only where it can go
        // nowhere in the tree.
        Action::Add(kind) => {
            let node = new_node(kind, &draft.content().states);
            return marks(draft, choices, &node, None).is_empty().then(|| {
                kind_why(kind, choices.tool, steps, false)
                    .unwrap_or_else(|| "There is no room for it in the tree".to_owned())
            });
        }
        Action::Paste => {
            let Some(node) = pasteable(draft, clipboard) else {
                return Some(format!(
                    "Nothing has been cut or copied in {}",
                    draft.owner_name
                ));
            };
            return marks(draft, choices, node, None)
                .is_empty()
                .then(|| "There is no place in the tree for what was cut or copied".to_owned());
        }
        _ => {}
    }
    let Some(path) = draft.selected_path() else {
        return Some(NONE.to_owned());
    };
    match action {
        Action::Wrap(kind) => kind_why(kind, choices.tool, steps, in_handler(&path)),
        Action::Cut => path
            .steps
            .is_empty()
            .then(|| "A tree's top node is not cut; delete or wrap it".to_owned()),
        Action::Copy => None,
        Action::Delete => (path.steps.is_empty() && !path.on_abort)
            .then(|| "A behavior keeps its root; wrap or replace its children".to_owned()),
        Action::MoveLeft => move_why(draft, &path, -1),
        Action::MoveRight => move_why(draft, &path, 1),
        Action::Undo | Action::Redo | Action::Add(_) | Action::Paste => None,
    }
}

/// The node `armed` puts at a mark.
pub(crate) fn armed_node(
    armed: Armed,
    draft: &Draft,
    choices: &Choices,
    clipboard: &Clipboard,
) -> Option<NodeDef> {
    match armed {
        Armed::Kind(kind) => {
            let mut node = new_node(kind, &draft.content().states);
            fill_defaults(&mut node, choices);
            Some(node)
        }
        Armed::Paste => pasteable(draft, clipboard).cloned(),
    }
}

/// Every place `node` may go on the draft's tree, in the tree's order:
/// the marks. With `moving`, it is the node at that path, being dragged.
pub(crate) fn marks(
    draft: &Draft,
    choices: &Choices,
    node: &NodeDef,
    moving: Option<&NodePath>,
) -> Vec<Place> {
    let behavior = &draft.content().behavior;
    places(behavior, node, choices.tool, has_steps(draft), moving)
}

/// The default mark among `marks`: the one after the selected node's last
/// child, or its empty place (D153).
pub(crate) fn default_mark(draft: &Draft, marks: &[Place]) -> Option<Place> {
    default_place(&draft.content().behavior, marks, &draft.selected_path()?)
}

/// Put what is armed at `place`, select it, and disarm.
pub(crate) fn place_armed(
    draft: &mut Draft,
    choices: &Choices,
    clipboard: &Clipboard,
    armed: &mut Option<Armed>,
    place: &Place,
) {
    let Some(node) = armed.and_then(|a| armed_node(a, draft, choices, clipboard)) else {
        return;
    };
    if let Ok(at) = draft.edit(|c| insert(&mut c.behavior, place, node)) {
        draft.select_path(&at);
    }
    *armed = None;
}

/// Move the node at `from` to `place`, and select it.
pub(crate) fn move_node(draft: &mut Draft, from: &NodePath, place: &Place) {
    if let Ok(at) = draft.edit(|c| move_to(&mut c.behavior, from, place)) {
        draft.select_path(&at);
    }
}

/// Do `action`, if it can be done now; the copy of a cut or copied node,
/// as text, for the system's clipboard.
pub(crate) fn apply(
    action: Action,
    draft: &mut Draft,
    choices: &Choices,
    clipboard: &mut Clipboard,
    armed: &mut Option<Armed>,
) -> Option<String> {
    if why(action, draft, choices, clipboard).is_some() {
        return None;
    }
    let path = draft.selected_path();
    let owner = draft.owner_name.clone();
    let states = draft.content().states.clone();
    match action {
        Action::Undo => draft.undo(),
        Action::Redo => draft.redo(),
        Action::Add(kind) => ribbon::toggle(armed, Armed::Kind(kind)),
        Action::Paste => ribbon::toggle(armed, Armed::Paste),
        Action::Wrap(kind) => {
            if let Some(path) = &path {
                let _ = draft.edit(|c| wrap(&mut c.behavior, path, kind, &states));
                draft.select_path(path);
            }
        }
        Action::Cut => {
            if let Some(path) = &path
                && let Ok(cut) = draft.edit(|c| remove(&mut c.behavior, path))
            {
                draft.selected = None;
                let text = serde_json::to_string_pretty(&cut).ok();
                *clipboard = Some((owner, cut));
                return text;
            }
        }
        Action::Copy => {
            if let Some(node) = path
                .as_ref()
                .and_then(|p| node_at(&draft.content().behavior, p))
            {
                let text = serde_json::to_string_pretty(node).ok();
                *clipboard = Some((owner, node.clone()));
                return text;
            }
        }
        Action::Delete => {
            if let Some(path) = &path
                && draft.edit(|c| remove(&mut c.behavior, path)).is_ok()
            {
                draft.selected = None;
            }
        }
        Action::MoveLeft | Action::MoveRight => {
            let by = if action == Action::MoveLeft { -1 } else { 1 };
            if let Some(path) = &path
                && let Ok(at) = draft.edit(|c| shift(&mut c.behavior, path, by))
            {
                draft.select_path(&at);
            }
        }
    }
    None
}

/// [`apply`], with a cut or copied node also put on the system's
/// clipboard as text, so Ctrl+V reaches the application.
fn act(ui: &Ui, action: Action, e: &mut Editing<'_>) {
    if let Some(text) = apply(action, e.draft, e.choices, e.clipboard, e.armed) {
        ui.ctx().copy_text(text);
    }
}

/// What the ribbon and the keys work on.
pub(crate) struct Editing<'a> {
    pub draft: &'a mut Draft,
    pub choices: &'a Choices,
    pub clipboard: &'a mut Clipboard,
    pub armed: &'a mut Option<Armed>,
}

/// The ribbon, in one row. Its Edit entries are drawn as icons alone when
/// the row would not fit with their words (D161). Returns what was
/// pressed in the Draft group.
pub(crate) fn show(
    ui: &mut Ui,
    theme: &Theme,
    e: &mut Editing<'_>,
    problems: &[String],
    save_why: Option<&str>,
) -> ribbon::DraftPressed {
    let add_words = ADD.iter().map(|(_, w, _)| *w);
    let edit_words = EDIT.iter().map(|(_, _, w)| *w).chain(["Wrap"]);
    let draft_width = ribbon::width(ui, theme, ribbon::draft_words(FIT.word));
    let add_width = ribbon::width(ui, theme, add_words);
    let full = add_width + ribbon::width(ui, theme, edit_words) + draft_width;
    let short = ui.available_width() < full;
    for (icon, word, kinds) in ADD {
        // The menu's entry is shown armed while one of its kinds is.
        let armed_here = matches!(*e.armed, Some(Armed::Kind(k)) if kinds.contains(&k));
        ribbon::menu(ui, theme, icon, word, false, armed_here, true, "", |ui| {
            for kind in kinds.iter().copied().filter(|k| listed(k, e.choices.tool)) {
                let action = Action::Add(kind);
                let why = why(action, e.draft, e.choices, e.clipboard);
                let label = kind_label(kind);
                let response = ribbon::entry(
                    ui,
                    theme,
                    icon,
                    label,
                    *e.armed == Some(Armed::Kind(kind)),
                    why.is_none(),
                    why.as_deref().unwrap_or_default(),
                    false,
                );
                if response.clicked() {
                    act(ui, action, e);
                    ui.close();
                }
            }
        });
    }
    ui.separator();
    for (action, icon, word) in EDIT {
        let why = why(action, e.draft, e.choices, e.clipboard);
        let (enabled, reason) = (why.is_none(), why.as_deref().unwrap_or_default());
        let on = action == Action::Paste && *e.armed == Some(Armed::Paste);
        let response = if short {
            ribbon::icon_entry(ui, theme, icon, word, on, enabled, reason)
        } else {
            ribbon::entry(ui, theme, icon, word, on, enabled, reason, false)
        };
        if response.clicked() {
            act(ui, action, e);
        }
    }
    let selected = e.draft.selected_path().is_some();
    ribbon::menu(
        ui,
        theme,
        I::Wrap,
        "Wrap",
        short,
        false,
        selected,
        NONE,
        |ui| {
            for kind in WRAPPERS {
                let action = Action::Wrap(kind);
                let why = why(action, e.draft, e.choices, e.clipboard);
                let response = ribbon::entry(
                    ui,
                    theme,
                    I::Wrap,
                    kind_label(kind),
                    false,
                    why.is_none(),
                    why.as_deref().unwrap_or_default(),
                    false,
                );
                if response.clicked() {
                    act(ui, action, e);
                    ui.close();
                }
            }
        },
    );
    ui.separator();
    ribbon::draft_group(ui, theme, problems, FIT, save_why)
}

/// The keys (D153), unless a field has the keyboard or a menu is open
/// (Esc closes the menu, and only that): Delete; Ctrl+X, C, and V (which
/// arms); Ctrl+Z and Y; Alt+Left and Alt+Right move the selection among
/// its siblings; Enter puts what is armed at the default mark; Esc
/// disarms, then clears the selection. Ctrl+X, C, and V come as the
/// window's cut, copy, and paste as well as keys.
pub(crate) fn keys(ui: &mut Ui, e: &mut Editing<'_>) {
    if ui.ctx().egui_wants_keyboard_input() || egui::Popup::is_any_open(ui.ctx()) {
        return;
    }
    let pressed = |ui: &mut Ui, m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
    let event = |ui: &mut Ui, wanted: fn(&Event) -> bool| {
        ui.input_mut(|i| {
            let before = i.events.len();
            i.events.retain(|e| !wanted(e));
            i.events.len() != before
        })
    };
    let mut asked = Vec::new();
    if pressed(ui, Modifiers::COMMAND, Key::Z) {
        asked.push(Action::Undo);
    }
    if pressed(ui, Modifiers::COMMAND, Key::Y)
        || pressed(ui, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
    {
        asked.push(Action::Redo);
    }
    if pressed(ui, Modifiers::COMMAND, Key::X) || event(ui, |e| matches!(e, Event::Cut)) {
        asked.push(Action::Cut);
    }
    if pressed(ui, Modifiers::COMMAND, Key::C) || event(ui, |e| matches!(e, Event::Copy)) {
        asked.push(Action::Copy);
    }
    if pressed(ui, Modifiers::COMMAND, Key::V) || event(ui, |e| matches!(e, Event::Paste(_))) {
        asked.push(Action::Paste);
    }
    if pressed(ui, Modifiers::NONE, Key::Delete) || pressed(ui, Modifiers::NONE, Key::Backspace) {
        asked.push(Action::Delete);
    }
    if pressed(ui, Modifiers::ALT, Key::ArrowLeft) {
        asked.push(Action::MoveLeft);
    }
    if pressed(ui, Modifiers::ALT, Key::ArrowRight) {
        asked.push(Action::MoveRight);
    }
    if pressed(ui, Modifiers::NONE, Key::Escape) {
        if e.armed.is_some() {
            *e.armed = None;
        } else {
            e.draft.selected = None;
        }
    }
    if pressed(ui, Modifiers::NONE, Key::Enter)
        && let Some(armed) = *e.armed
        && let Some(node) = armed_node(armed, e.draft, e.choices, e.clipboard)
        && let Some(place) = default_mark(e.draft, &marks(e.draft, e.choices, &node, None))
    {
        place_armed(e.draft, e.choices, e.clipboard, e.armed, &place);
    }
    for action in asked {
        act(ui, action, e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::KINDS;

    #[test]
    fn every_kind_is_in_one_add_menu() {
        let listed: Vec<&str> = ADD.iter().flat_map(|(_, _, k)| k.iter().copied()).collect();
        let mut sorted = listed.clone();
        sorted.sort_unstable();
        let mut all = KINDS.to_vec();
        all.sort_unstable();
        assert_eq!(sorted, all, "each kind once");
    }
}
