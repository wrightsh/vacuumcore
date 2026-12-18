//! The Behaviors tab's ribbon while a draft is open (Goal 14, D153): Add
//! as three menus, Control, Decorator, and Leaf; Edit, with Undo, Redo,
//! Cut, Copy, Paste, Delete, Move left, Move right, and a Wrap menu; and
//! Draft, with Fit. Each action is here once, for its entry and its key,
//! with the reason it cannot be done now.
//!
//! Until the insert points (step 14.6), a kind and Paste go after the
//! selected node's last child, or in its empty place.

use eframe::egui::{self, Event, Key, Modifiers, Ui};
use vc_config::{NodeDef, NodePath, PathStep};
use vc_theme::Theme;

use crate::edit_panel::{Choices, Clipboard, fill_defaults};
use crate::editor::{
    self, Draft, WRAPPERS, add_child, in_handler, kind_label, kinds_for, last_place, new_node,
    node_at, parent, remove, shift, wrap,
};
use crate::icons::RibbonIcon as I;
use crate::ribbon;

/// One thing the ribbon or a key does to the draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// A node of this kind, under the selected node.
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
    match action {
        Action::Undo => return (!draft.can_undo()).then(|| "Nothing to undo".to_owned()),
        Action::Redo => return (!draft.can_redo()).then(|| "Nothing to redo".to_owned()),
        _ => {}
    }
    let Some(path) = draft.selected_path() else {
        return Some(NONE.to_owned());
    };
    let behavior = &draft.content().behavior;
    let steps = has_steps(draft);
    let no_room = || "The selected node takes no more children".to_owned();
    match action {
        Action::Add(kind) => match last_place(behavior, &path) {
            Ok(place) => kind_why(kind, choices.tool, steps, in_handler(&place.path())),
            Err(_) => Some(no_room()),
        },
        Action::Paste => {
            let Some(node) = pasteable(draft, clipboard) else {
                return Some(format!(
                    "Nothing has been cut or copied in {}",
                    draft.owner_name
                ));
            };
            match last_place(behavior, &path) {
                Ok(place) if editor::allowed(node, &place, choices.tool, steps) => None,
                Ok(_) => {
                    Some("What was cut or copied may not go under the selected node".to_owned())
                }
                Err(_) => Some(no_room()),
            }
        }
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
        Action::Undo | Action::Redo => None,
    }
}

/// Do `action`, if it can be done now; the copy of a cut or copied node,
/// as text, for the system's clipboard.
pub(crate) fn apply(
    action: Action,
    draft: &mut Draft,
    choices: &Choices,
    clipboard: &mut Clipboard,
) -> Option<String> {
    if why(action, draft, choices, clipboard).is_some() {
        return None;
    }
    let path = draft.selected_path();
    let owner = draft.owner_name.clone();
    let states = draft.content().states.clone();
    let put = |draft: &mut Draft, node: NodeDef| {
        if let Some(path) = &path
            && let Ok(at) = draft.edit(|c| add_child(&mut c.behavior, path, node))
        {
            draft.select_path(&at);
        }
    };
    match action {
        Action::Undo => draft.undo(),
        Action::Redo => draft.redo(),
        Action::Add(kind) => {
            let mut node = new_node(kind, &states);
            fill_defaults(&mut node, choices);
            put(draft, node);
        }
        Action::Paste => {
            if let Some(node) = pasteable(draft, clipboard).cloned() {
                put(draft, node);
            }
        }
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
fn act(ui: &Ui, action: Action, draft: &mut Draft, choices: &Choices, clipboard: &mut Clipboard) {
    if let Some(text) = apply(action, draft, choices, clipboard) {
        ui.ctx().copy_text(text);
    }
}

/// The ribbon, in one row. Its Edit entries are drawn as icons alone when
/// the row would not fit with their words (D161). Returns what was
/// pressed in the Draft group.
pub(crate) fn show(
    ui: &mut Ui,
    theme: &Theme,
    draft: &mut Draft,
    choices: &Choices,
    clipboard: &mut Clipboard,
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
        ribbon::menu(ui, theme, icon, word, false, true, "", |ui| {
            for kind in kinds.iter().copied().filter(|k| listed(k, choices.tool)) {
                let action = Action::Add(kind);
                let why = why(action, draft, choices, clipboard);
                let label = kind_label(kind);
                let response = ribbon::entry(
                    ui,
                    theme,
                    icon,
                    label,
                    false,
                    why.is_none(),
                    why.as_deref().unwrap_or_default(),
                    false,
                );
                if response.clicked() {
                    act(ui, action, draft, choices, clipboard);
                    ui.close();
                }
            }
        });
    }
    ui.separator();
    for (action, icon, word) in EDIT {
        let why = why(action, draft, choices, clipboard);
        let (enabled, reason) = (why.is_none(), why.as_deref().unwrap_or_default());
        let response = if short {
            ribbon::icon_entry(ui, theme, icon, word, enabled, reason)
        } else {
            ribbon::entry(ui, theme, icon, word, false, enabled, reason, false)
        };
        if response.clicked() {
            act(ui, action, draft, choices, clipboard);
        }
    }
    let selected = draft.selected_path().is_some();
    ribbon::menu(ui, theme, I::Wrap, "Wrap", short, selected, NONE, |ui| {
        for kind in WRAPPERS {
            let action = Action::Wrap(kind);
            let why = why(action, draft, choices, clipboard);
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
                act(ui, action, draft, choices, clipboard);
                ui.close();
            }
        }
    });
    ui.separator();
    ribbon::draft_group(ui, theme, problems, FIT, save_why)
}

/// The keys (D153), unless a field has the keyboard or a menu is open
/// (Esc closes the menu, and only that): Delete; Ctrl+X, C,
/// and V; Ctrl+Z and Y; Alt+Left and Alt+Right move the selection among
/// its siblings; Esc clears the selection. Ctrl+X, C, and V come as the
/// window's cut, copy, and paste as well as keys.
pub(crate) fn keys(ui: &mut Ui, draft: &mut Draft, choices: &Choices, clipboard: &mut Clipboard) {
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
        draft.selected = None;
    }
    for action in asked {
        act(ui, action, draft, choices, clipboard);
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
