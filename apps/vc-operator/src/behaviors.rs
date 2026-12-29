//! The Behaviors tab (Goal 7): one subtab per owner, the tool first, each
//! with its behaviors drawn as trees and their statuses live.
//!
//! A behavior is sequencing for equipment protection and process
//! correctness. It is not a safety function.

use eframe::egui::{
    self, Align, Align2, Button, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo,
};
use vc_api::behavior::{
    BehaviorAction, BehaviorDescription, BehaviorId, Condition, Leaf, Mode, Owner,
    OwnerDescription, OwnerStatus, ParamDescription, ParamId, RunStatus, SettingId, Time, Tree,
    Value,
};
use vc_api::registry::{BEHAVIOR_DELETE, BEHAVIOR_SAVE};
use vc_api::{Command, IoDescription, Snapshot};
use vc_bt::{Kind, NodeId, NodeStatus};
use vc_config::{BehaviorDef, FileDef};
use vc_device::BusTime;
use vc_gateway::{Denial, DraftProblem, Edit, EditError, Gateway, Session};
use vc_theme::Theme;

use crate::behavior_ribbon;
use crate::edit_panel::{self, Choices, Clipboard, Others};
use crate::editor::{self, Draft, KINDS, new_behavior, unique_name};
use crate::setting_decls::{self, SettingDecls};

/// How far a canvas zooms out and in.
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 2.0;
/// A line of text, as a share of its font size.
const LINE: f32 = 1.35;
/// The status mark, as a share of the small font.
const MARK: f32 = 0.9;

/// Where a canvas is looking.
#[derive(Clone, Copy, Debug)]
struct View {
    /// From the canvas's top left to the layout's origin, in points.
    offset: Vec2,
    zoom: f32,
    /// Fit the tree to the canvas at the next frame.
    fit: bool,
}

impl Default for View {
    fn default() -> Self {
        View {
            offset: Vec2::ZERO,
            zoom: 1.0,
            fit: true,
        }
    }
}

/// What is showing, per owner.
#[derive(Clone, Debug, Default)]
struct Shown {
    behavior: usize,
    node: Option<u16>,
    view: View,
    /// The behavior last seen starting, and when, to show a new start.
    seen: Option<(BehaviorId, BusTime)>,
}

/// A question asked before something that cannot be undone.
#[derive(Clone, Debug, PartialEq)]
enum Confirm {
    /// Drop a draft that has changes.
    Discard,
    /// Delete the owner's behavior of this name.
    Delete(String),
    /// Rename behavior `from`; the text is the new name.
    Rename { from: String, to: String },
}

/// The Behaviors tab.
#[derive(Debug, Default)]
pub struct Behaviors {
    /// The owner showing: its place in the description's owners.
    owner: usize,
    shown: Vec<Shown>,
    /// The behavior being edited, if any. One at a time.
    draft: Option<Draft>,
    /// Its view: a draft is drawn in a view of its own.
    draft_view: View,
    /// A field had the keyboard at the end of the last frame: Esc that
    /// leaves a field does not also clear the selection.
    field_had_keys: bool,
    /// The draft's last check, and the change it was made for.
    checked: Option<(u64, Result<(), DraftProblem>)>,
    /// A node being dragged to an insert point, by its place in the
    /// draft.
    dragging: Option<usize>,
    /// What a click on an insert point, or Enter, puts there (D153).
    armed: Option<behavior_ribbon::Armed>,
    clipboard: Clipboard,
    /// The states editor's text and the state it changes.
    state_text: String,
    state_picked: Option<String>,
    confirm: Option<Confirm>,
    /// What the last save, rename, or delete did.
    message: Option<Result<String, String>>,
    /// Show this behavior once the description has it.
    select: Option<String>,
    /// The name of the owner showing, as of this frame.
    shown_owner_name: Option<String>,
    /// The behavior whose Start asks which recipe (Goal 9): the owner's
    /// place and the behavior's.
    picking: Option<(usize, usize)>,
    /// A system's settings being declared anew, in their window (Goal
    /// 13).
    decls: Option<SettingDecls>,
}

/// What a click on the tab asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    Command(Command),
    /// Start a behavior on a recipe (Goal 9): the gateway reads, checks,
    /// and loads it first.
    StartRecipe {
        owner: Owner,
        behavior: BehaviorId,
        recipe: String,
    },
    /// A change to the behavior library, made by the gateway.
    Edit {
        owner: String,
        edit: Edit,
    },
}

impl From<Command> for Asked {
    fn from(c: Command) -> Self {
        Asked::Command(c)
    }
}

impl Behaviors {
    /// The draft being edited, for the screen tests.
    #[cfg(test)]
    pub(crate) fn draft(&self) -> Option<&Draft> {
        self.draft.as_ref()
    }

    /// A draft is open.
    pub fn editing(&self) -> bool {
        self.draft.is_some()
    }

    /// The gateway's answer to the last [`Asked::Edit`].
    pub fn edited(&mut self, result: Result<(), EditError>, what: &str) {
        match result {
            Ok(()) => {
                if let Some(draft) = self.draft.take() {
                    self.select = Some(draft.content().behavior.name.clone());
                }
                self.checked = None;
                self.decls = None;
                self.message = Some(Ok(what.to_owned()));
            }
            Err(e) => self.message = Some(Err(e.to_string())),
        }
    }

    /// The right panel: the mode switch and state, the list of behaviors,
    /// and the selected node, or the draft's fields. Draw it before
    /// [`canvas`](Self::canvas).
    pub fn panel(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
    ) -> Option<Asked> {
        let description = gateway.description();
        let snapshot = gateway.snapshot();
        self.follow(description, snapshot);
        let owner = description.owners.get(self.owner)?;
        let status = snapshot.owners.get(self.owner).copied().unwrap_or_default();
        let mut asked = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading(owner_title(description, owner));
            if let Owner::System(system) = owner.owner {
                asked = mode_switch(ui, gateway, session, system, status.mode).map(Asked::from);
            }
            let state = status
                .state
                .and_then(|s| owner.states.get(usize::from(s.0)))
                .map_or("unknown", String::as_str);
            ui.label(format!("State: {state}"));
            if let Some(message) = &self.message {
                let (text, color) = match message {
                    Ok(t) => (t.as_str(), theme.color.success.text),
                    Err(t) => (t.as_str(), theme.color.error.text),
                };
                ui.label(RichText::new(text).color(color));
            }
            ui.add_space(theme.space.m);
            if self.draft.is_some() {
                self.draft_panel(ui, gateway, theme);
            } else {
                asked = asked.take().or(self.list(ui, gateway, session, theme));
            }
        });
        if let Some(confirmed) = self.confirm_window(ui.ctx(), theme) {
            asked = Some(confirmed);
        }
        self.field_had_keys = ui.ctx().egui_wants_keyboard_input();
        if let Some(decls) = self.decls.as_mut() {
            let failed = match &self.message {
                Some(Err(e)) => Some(e.as_str()),
                _ => None,
            };
            match decls.show(ui.ctx(), theme, gateway.library(), failed) {
                Some(setting_decls::Done::Save(settings)) => {
                    asked = Some(Asked::Edit {
                        owner: decls.owner.clone(),
                        edit: Edit::Settings { settings },
                    });
                }
                Some(setting_decls::Done::Cancel) => self.decls = None,
                None => {}
            }
        }
        asked
    }

    /// The Manual tab's panel while no device is selected: system `o`'s
    /// title, its mode switch and state, Start, Abort, Retry, and Halt
    /// of the behavior picked, what it runs, and the list of its
    /// behaviors to pick
    /// from. The pick is the Behaviors tab's, and a start on a recipe
    /// opens the same picker.
    pub fn system_panel(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
        o: usize,
    ) -> Option<Asked> {
        let description = gateway.description();
        let snapshot = gateway.snapshot();
        self.follow(description, snapshot);
        let owner = description.owners.get(o)?;
        let status = snapshot.owners.get(o).copied().unwrap_or_default();
        let mut asked = None;
        let mut pick = false;
        let index = self.shown.get(o).map_or(0, |s| s.behavior);
        let id = BehaviorId(u8::try_from(index).unwrap_or(u8::MAX));
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading(owner_title(description, owner));
            if let Owner::System(system) = owner.owner {
                asked = mode_switch(ui, gateway, session, system, status.mode).map(Asked::from);
            }
            let state = status
                .state
                .and_then(|s| owner.states.get(usize::from(s.0)))
                .map_or("unknown", String::as_str);
            ui.label(format!("State: {state}"));
            ui.add_space(theme.space.m);
            if let Some(behavior) = owner.behaviors.get(index) {
                let target = recipe_target(description, owner, behavior).is_some();
                ui.horizontal_wrapped(|ui| {
                    let (a, p) = run_buttons(ui, gateway, session, owner.owner, id, target, false);
                    asked = asked.take().or(a);
                    pick = p;
                });
            }
            // What it runs or ran last: the recipe and step, why it is
            // held, aborting, or ended, in its run's colour.
            run_line(ui, gateway, theme, o);
            ui.add_space(theme.space.m);
            ui.label(RichText::new("Behaviors").strong());
            if owner.behaviors.is_empty() {
                ui.label(
                    RichText::new("None in its behavior file.").color(theme.color.text.secondary),
                );
            }
            for (n, behavior) in owner.behaviors.iter().enumerate() {
                let run = run_of(&status, n);
                if list_row(ui, theme, &behavior.name, run, index == n)
                    && index != n
                    && let Some(shown) = self.shown.get_mut(o)
                {
                    shown.behavior = n;
                    shown.node = None;
                    shown.view.fit = true;
                }
            }
        });
        if pick {
            self.picking = Some((o, index));
        }
        if self.picking == Some((o, index))
            && let Some(behavior) = owner.behaviors.get(index)
            && let Some(target) = recipe_target(description, owner, behavior)
            && let Some(chosen) = self.recipe_picker(
                ui.ctx(),
                gateway,
                session,
                theme,
                owner.owner,
                id,
                behavior,
                &target,
            )
        {
            asked = Some(chosen);
        }
        asked
    }

    /// The list of the owner's behaviors, with New, Duplicate, Rename,
    /// and Delete; then the selected node.
    fn list(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
    ) -> Option<Asked> {
        let description = gateway.description();
        let snapshot = gateway.snapshot();
        let owner = description.owners.get(self.owner)?;
        let status = snapshot.owners.get(self.owner).copied().unwrap_or_default();
        ui.label(RichText::new("Behaviors").strong());
        let shown = self.shown_mut();
        if owner.behaviors.is_empty() {
            ui.label(RichText::new("None in its behavior file.").color(theme.color.text.secondary));
        }
        for (n, behavior) in owner.behaviors.iter().enumerate() {
            let run = run_of(&status, n);
            if list_row(ui, theme, &behavior.name, run, shown.behavior == n) && shown.behavior != n
            {
                shown.behavior = n;
                shown.node = None;
                shown.view.fit = true;
            }
        }
        let selected = owner.behaviors.get(shown.behavior).map(|b| b.name.clone());
        // Editing needs the level of a save; the gateway refuses a save of
        // a running behavior when it comes.
        let level = |name: &str, id| match gateway.check_edit(session, &owner.name, name, id) {
            Err(Denial::Refused(_)) => Ok(()),
            other => other,
        };
        let full = |name: &str, id| gateway.check_edit(session, &owner.name, name, id);
        let reason = |r: &Result<(), Denial>| (*r).err().map(|d| d.to_string()).unwrap_or_default();
        let taken: Vec<&str> = owner.behaviors.iter().map(|b| b.name.as_str()).collect();
        let mut asked = None;
        ui.horizontal_wrapped(|ui| {
            let new = unique_name("new_behavior", &taken);
            let can = level(&new, BEHAVIOR_SAVE);
            if ui
                .add_enabled(can.is_ok(), Button::new("New"))
                .on_disabled_hover_text(reason(&can))
                .clicked()
            {
                self.open(gateway, None, Some(new_behavior(&new)));
            }
            if let Some(name) = &selected {
                let can = level(name, BEHAVIOR_SAVE);
                if ui
                    .add_enabled(can.is_ok(), Button::new("Duplicate"))
                    .on_disabled_hover_text(reason(&can))
                    .clicked()
                {
                    let copy = unique_name(&format!("{name}_copy"), &taken);
                    if let Some(mut def) = saved_def(gateway, &owner.name, name) {
                        def.name = copy;
                        self.open(gateway, None, Some(def));
                    }
                }
                let can = full(name, BEHAVIOR_SAVE);
                if ui
                    .add_enabled(can.is_ok(), Button::new("Rename"))
                    .on_disabled_hover_text(reason(&can))
                    .clicked()
                {
                    self.confirm = Some(Confirm::Rename {
                        from: name.clone(),
                        to: name.clone(),
                    });
                }
                let can = full(name, BEHAVIOR_DELETE);
                if ui
                    .add_enabled(can.is_ok(), Button::new("Delete"))
                    .on_disabled_hover_text(reason(&can))
                    .clicked()
                {
                    self.confirm = Some(Confirm::Delete(name.clone()));
                }
            }
        });
        ui.add_space(theme.space.m);
        if matches!(owner.owner, Owner::System(_)) {
            let can = level("settings", BEHAVIOR_SAVE);
            self.settings_section(ui, gateway, theme, &owner.name, can);
            ui.add_space(theme.space.m);
        }

        let shown = self.shown.get(self.owner).cloned().unwrap_or_default();
        if let (Some(behavior), Some(node)) = (owner.behaviors.get(shown.behavior), shown.node) {
            let live = live(gateway, &status, self.owner, shown.behavior);
            node_panel(
                ui,
                description,
                &owner.settings,
                snapshot,
                theme,
                behavior,
                node,
                &status,
                live,
            );
        }
        asked.take()
    }

    /// A system's settings as declared (Goal 13), closed at first under a
    /// heading that counts them, and the button that declares them anew.
    fn settings_section(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        theme: &Theme,
        owner: &str,
        can: Result<(), Denial>,
    ) {
        let declared = gateway
            .library()
            .and_then(|l| l.behaviors().owner(owner))
            .map(|o| o.settings.clone())
            .unwrap_or_default();
        let summary = match declared.len() {
            0 => "Settings: none".to_owned(),
            1 => "Settings: 1".to_owned(),
            n => format!("Settings: {n}"),
        };
        egui::CollapsingHeader::new(RichText::new(summary).strong())
            .id_salt(("declared settings", owner))
            .default_open(false)
            .show(ui, |ui| {
                for s in &declared {
                    ui.label(setting_decls::line(s));
                }
                if declared.is_empty() {
                    ui.label(RichText::new("None declared.").color(theme.color.text.secondary));
                }
                let reason = can.err().map(|d| d.to_string()).unwrap_or_default();
                if ui
                    .add_enabled(can.is_ok(), Button::new("Declare settings"))
                    .on_disabled_hover_text(reason)
                    .clicked()
                {
                    self.decls = Some(SettingDecls::open(owner, &declared));
                    self.message = None;
                }
            });
    }

    /// Open a draft of the owner's behavior `name` as saved, or of `def`
    /// for one not yet saved.
    fn open(&mut self, gateway: &Gateway, name: Option<&str>, def: Option<BehaviorDef>) {
        let description = gateway.description();
        let Some(owner) = description.owners.get(self.owner) else {
            return;
        };
        let Some(library) = gateway.library() else {
            self.message = Some(Err("behaviors cannot be changed here".to_owned()));
            return;
        };
        let states = library
            .behaviors()
            .owner(&owner.name)
            .map(|o| o.states.clone())
            .unwrap_or_default();
        let behavior = match (name, def) {
            (_, Some(def)) => def,
            (Some(name), None) => match saved_def(gateway, &owner.name, name) {
                Some(def) => def,
                None => return,
            },
            (None, None) => return,
        };
        self.draft = Some(Draft::open(
            self.owner,
            &owner.name,
            name.map(str::to_owned),
            states,
            behavior,
        ));
        self.draft_view = View::default();
        self.checked = None;
        self.message = None;
        self.state_text.clear();
        self.state_picked = None;
    }

    /// The open draft's log shape: for the tests.
    #[cfg(test)]
    pub fn draft_log(&self) -> Option<&vc_config::LogDef> {
        self.draft.as_ref()?.content().behavior.log.as_ref()
    }

    /// The draft's problem, checked once per change.
    fn problem(&mut self, gateway: &Gateway) -> Option<DraftProblem> {
        let draft = self.draft.as_ref()?;
        if self.checked.as_ref().map(|c| c.0) != Some(draft.generation) {
            let result = match gateway.library() {
                Some(library) => library.check(&draft.owner_name, &draft_file(library, draft)),
                None => Ok(()),
            };
            self.checked = Some((draft.generation, result));
        }
        self.checked.as_ref().and_then(|(_, r)| r.clone().err())
    }

    /// The draft's panel: the selected node, or the behavior's own and
    /// the states (D153). A problem is shown with the node it is on, or
    /// with the behavior's own when it is on no node of the draft.
    fn draft_panel(&mut self, ui: &mut Ui, gateway: &Gateway, theme: &Theme) {
        let problem = self.problem(gateway);
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        let saved = gateway
            .library()
            .map(|l| l.behaviors().clone())
            .unwrap_or_default();
        let choices = draft_choices(gateway, draft);
        let own: Vec<BehaviorDef> = saved
            .owner(&draft.owner_name)
            .map(|o| {
                o.behaviors
                    .iter()
                    .filter(|b| Some(&b.name) != draft.original.as_ref())
                    .map(|b| b.def.clone())
                    .collect()
            })
            .unwrap_or_default();
        let tool: Vec<BehaviorDef> = saved
            .owner(vc_api::behavior::TOOL)
            .map(|o| o.behaviors.iter().map(|b| b.def.clone()).collect())
            .unwrap_or_default();
        let definitions = saved
            .owner(&draft.owner_name)
            .map(|o| o.file().definitions)
            .unwrap_or_default();
        if let Some(problem) = &problem {
            let on = problem_node(draft, problem);
            if on == draft.selected_path() {
                ui.label(RichText::new(&problem.text).color(theme.color.error.text));
                ui.add_space(theme.space.s);
            }
        }
        edit_panel::show(
            ui,
            theme,
            draft,
            &choices,
            &Others {
                owner: &own,
                tool: &tool,
                definitions: &definitions,
            },
            &mut self.state_text,
            &mut self.state_picked,
        );
    }

    /// The ribbon is drawn: a draft is open.
    pub fn ribbon_shown(&self) -> bool {
        self.draft.is_some()
    }

    /// The draft's ribbon across the tab (D153), and its keys.
    pub fn ribbon(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
    ) -> Option<Asked> {
        let problem = self.problem(gateway);
        let (confirming, field_had_keys) = (self.confirm.is_some(), self.field_had_keys);
        let draft = self.draft.as_mut()?;
        let choices = draft_choices(gateway, draft);
        let name = draft.content().behavior.name.clone();
        let check = gateway.check_edit(session, &draft.owner_name, &name, BEHAVIOR_SAVE);
        let mut editing = behavior_ribbon::Editing {
            draft,
            choices: &choices,
            clipboard: &mut self.clipboard,
            armed: &mut self.armed,
        };
        if !confirming && !field_had_keys {
            behavior_ribbon::keys(ui, &mut editing);
        }
        let why = match (&problem, &check, editing.draft.changed()) {
            (Some(p), _, _) => Some(p.text.clone()),
            (_, Err(d), _) => Some(d.to_string()),
            (_, _, false) => Some("Nothing has changed".to_owned()),
            _ => None,
        };
        let problems: Vec<String> = problem.iter().map(|p| p.text.clone()).collect();
        let pressed = behavior_ribbon::show(ui, theme, &mut editing, &problems, why.as_deref());
        let draft = editing.draft;
        let mut asked = None;
        if pressed.save {
            let content = draft.content().clone();
            asked = Some(Asked::Edit {
                owner: draft.owner_name.clone(),
                edit: Edit::Save {
                    states: content.states,
                    behavior: Box::new(content.behavior),
                },
            });
        }
        if pressed.view {
            self.draft_view.fit = true;
        }
        if pressed.discard {
            let changed = draft.changed();
            self.armed = None;
            if changed {
                self.confirm = Some(Confirm::Discard);
            } else {
                self.draft = None;
                self.checked = None;
            }
        }
        asked
    }

    /// The question before Discard, Delete, or Rename; what it asks for
    /// once answered.
    fn confirm_window(&mut self, ctx: &egui::Context, theme: &Theme) -> Option<Asked> {
        let confirm = self.confirm.clone()?;
        let owner = self
            .draft
            .as_ref()
            .map(|d| d.owner_name.clone())
            .or_else(|| self.shown_owner_name.clone())?;
        let mut answer: Option<bool> = None;
        let mut to = match &confirm {
            Confirm::Rename { to, .. } => to.clone(),
            _ => String::new(),
        };
        let title = match &confirm {
            Confirm::Discard => "Discard the changes?".to_owned(),
            Confirm::Delete(name) => format!("Delete {name}?"),
            Confirm::Rename { from, .. } => format!("Rename {from}"),
        };
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let (yes, text) = match &confirm {
                    Confirm::Discard => ("Discard changes", "The draft's changes are lost."),
                    Confirm::Delete(_) => (
                        "Delete behavior",
                        "Its owner's file is written without it. A delete cannot be undone.",
                    ),
                    Confirm::Rename { .. } => ("Rename behavior", "The new name:"),
                };
                ui.label(text);
                if let Confirm::Rename { .. } = confirm {
                    let label = ui.label("New name");
                    ui.text_edit_singleline(&mut to).labelled_by(label.id);
                }
                ui.add_space(theme.space.s);
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
        if let Confirm::Rename { from, .. } = &confirm {
            self.confirm = Some(Confirm::Rename {
                from: from.clone(),
                to: to.clone(),
            });
        }
        match answer {
            None => None,
            Some(false) => {
                self.confirm = None;
                None
            }
            Some(true) => {
                self.confirm = None;
                match confirm {
                    Confirm::Discard => {
                        self.draft = None;
                        self.checked = None;
                        None
                    }
                    Confirm::Delete(name) => Some(Asked::Edit {
                        owner,
                        edit: Edit::Delete { name },
                    }),
                    Confirm::Rename { from, .. } => {
                        self.select = Some(to.trim().to_owned());
                        Some(Asked::Edit {
                            owner,
                            edit: Edit::Rename {
                                from,
                                to: to.trim().to_owned(),
                            },
                        })
                    }
                }
            }
        }
    }

    /// The subtabs, the behavior's header with Start, Stop, and Edit, or
    /// the draft's with Save and Discard, and the tree.
    pub fn canvas(
        &mut self,
        ui: &mut Ui,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
    ) -> Option<Asked> {
        let description = gateway.description();
        let snapshot = gateway.snapshot();
        if description.owners.is_empty() {
            ui.label("This tool has no behaviors.");
            return None;
        }
        self.subtabs(ui, description, snapshot, theme);
        ui.add_space(theme.space.s);
        if self.draft.is_some() {
            return self.draft_canvas(ui, gateway, theme);
        }
        let owner = description.owners.get(self.owner)?;
        let status = snapshot.owners.get(self.owner).copied().unwrap_or_default();
        let index = self.shown_mut().behavior;
        let Some(behavior) = owner.behaviors.get(index) else {
            ui.label(format!(
                "{} has no behaviors yet.",
                owner_title(description, owner)
            ));
            return None;
        };
        let live = live(gateway, &status, self.owner, index);
        let id = BehaviorId(u8::try_from(index).unwrap_or(u8::MAX));
        // The recipe and the step being run (Goal 9).
        let step_text = live
            .then(|| recipe_progress(gateway, self.owner, behavior, &status))
            .flatten();
        // A behavior that runs on a recipe, its own or one it passes on.
        let recipe_target = recipe_target(description, owner, behavior);
        let mut asked = None;
        let mut edit = false;
        let mut pick = false;
        ui.horizontal(|ui| {
            let title = behavior.title.as_deref().unwrap_or(&behavior.name);
            ui.label(RichText::new(title).strong());
            let run = if live { status.run } else { RunStatus::Idle };
            let mut text = run_text(run).to_owned();
            if run == RunStatus::Running {
                let elapsed = snapshot.now.since(status.started).as_secs_f32();
                text.push_str(&format!(" {elapsed:.1} s"));
                if let Some(step) = &step_text {
                    text.push_str(&format!(" · {step}"));
                }
            }
            if live
                && let Some(detail) = vc_gateway::log::run_detail(description, behavior, &status)
            {
                text.push_str(&format!(": {detail}"));
            }
            ui.label(RichText::new(text).color(run_color(run, theme)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Fit").clicked() {
                    self.shown_mut().view.fit = true;
                }
                // Edit needs the level of a save, and opens a draft even
                // of a running behavior; the save waits for it to end.
                let can =
                    match gateway.check_edit(session, &owner.name, &behavior.name, BEHAVIOR_SAVE) {
                        Err(Denial::Refused(_)) => Ok(()),
                        other => other,
                    };
                if ui
                    .add_enabled(can.is_ok(), Button::new("Edit"))
                    .on_disabled_hover_text(can.err().map(|d| d.to_string()).unwrap_or_default())
                    .clicked()
                {
                    edit = true;
                }
                // Right to left: Start, Abort, Retry, Halt on screen.
                let (a, p) = run_buttons(
                    ui,
                    gateway,
                    session,
                    owner.owner,
                    id,
                    recipe_target.is_some(),
                    true,
                );
                asked = asked.take().or(a);
                pick |= p;
            });
        });
        if edit {
            let name = behavior.name.clone();
            self.open(gateway, Some(&name), None);
            return asked;
        }
        if pick {
            self.picking = Some((self.owner, index));
        }
        if let Some(target) = &recipe_target
            && self.picking == Some((self.owner, index))
            && let Some(chosen) = self.recipe_picker(
                ui.ctx(),
                gateway,
                session,
                theme,
                owner.owner,
                id,
                behavior,
                target,
            )
        {
            asked = Some(chosen);
        }
        ui.add_space(theme.space.s);
        let mut nodes = saved_nodes(
            description,
            &owner.settings,
            behavior,
            live.then_some(&status),
        );
        // The `steps` node says which step runs.
        if let Some(step) = &step_text {
            for (n, node) in nodes.iter_mut().enumerate() {
                if matches!(
                    behavior.tree.node(node_id(n)).map(|x| x.kind),
                    Some(Kind::Steps)
                ) {
                    node.text.lines.push(step.clone());
                }
            }
        }
        let label = format!("{} tree", behavior.name);
        let shown = self.shown_mut();
        let selected = shown.node.map(usize::from);
        let out = draw_tree(
            ui,
            theme,
            &label,
            &nodes,
            &mut shown.view,
            selected,
            None,
            &[],
        );
        if let Some(select) = out.select {
            shown.node = select.and_then(|n| u16::try_from(n).ok());
        }
        asked
    }

    /// The draft's name and tree; its actions are on the ribbon.
    fn draft_canvas(&mut self, ui: &mut Ui, gateway: &Gateway, theme: &Theme) -> Option<Asked> {
        let problem = self.problem(gateway);
        let draft = self.draft.as_mut()?;
        let name = draft.content().behavior.name.clone();
        ui.label(RichText::new(format!("Editing {name}")).strong());
        ui.add_space(theme.space.s);
        let nodes = draft_nodes(draft, problem.as_ref());
        let choices = draft_choices(gateway, draft);
        let paths = editor::paths(&draft.content().behavior);
        // A tree's top node is not dragged.
        if self
            .dragging
            .is_some_and(|n| paths.get(n).is_none_or(|p| p.steps.is_empty()))
        {
            self.dragging = None;
        }
        let moving = self.dragging.and_then(|n| paths.get(n)).cloned();
        let node = match &moving {
            Some(from) => editor::node_at(&draft.content().behavior, from).cloned(),
            None => self
                .armed
                .and_then(|a| behavior_ribbon::armed_node(a, draft, &choices, &self.clipboard)),
        };
        let places = node.map_or_else(Vec::new, |n| {
            behavior_ribbon::marks(draft, &choices, &n, moving.as_ref())
        });
        let default = moving
            .is_none()
            .then(|| behavior_ribbon::default_mark(draft, &places))
            .flatten();
        let marks = draw_marks(&paths, &nodes, &places, default.as_ref());
        let label = format!("{name} draft");
        let out = draw_tree(
            ui,
            theme,
            &label,
            &nodes,
            &mut self.draft_view,
            draft.selected,
            Some(&mut self.dragging),
            &marks,
        );
        if let Some(i) = out.mark
            && let Some(place) = places.get(i)
        {
            behavior_ribbon::place_armed(draft, &choices, &self.clipboard, &mut self.armed, place);
        } else if let Some(select) = out.select {
            draft.selected = select;
        }
        if let Some((from, i)) = out.dropped
            && let (Some(from), Some(place)) = (paths.get(from), places.get(i))
        {
            behavior_ribbon::move_node(draft, from, place);
        }
        None
    }

    /// The owners' subtabs, each with a mark while it runs a behavior and
    /// after one failed. Locked while a draft is open.
    fn subtabs(
        &mut self,
        ui: &mut Ui,
        description: &IoDescription,
        snapshot: &Snapshot,
        theme: &Theme,
    ) {
        let editing = self.draft.is_some();
        ui.horizontal(|ui| {
            for (n, owner) in description.owners.iter().enumerate() {
                let title = owner_title(description, owner);
                let tab = Button::selectable(self.owner == n, &title);
                if ui
                    .add_enabled(!editing || self.owner == n, tab)
                    .on_disabled_hover_text("Save or discard the draft first")
                    .clicked()
                {
                    self.owner = n;
                }
                let run = snapshot.owners.get(n).map_or(RunStatus::Idle, |s| s.run);
                let word = match run {
                    RunStatus::Running => Some("running"),
                    RunStatus::Held => Some("held"),
                    RunStatus::Aborting => Some("aborting"),
                    RunStatus::Failed => Some("failed"),
                    _ => None,
                };
                if let Some(word) = word {
                    let size = Vec2::splat(theme.font.small);
                    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
                    let label = format!("{title} {word}");
                    response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &label));
                    paint_run_mark(ui.painter(), rect.center(), rect.width() / 2.0, run, theme);
                }
            }
        });
        self.shown_owner_name = description.owners.get(self.owner).map(|o| o.name.clone());
    }

    /// When an owner starts a behavior, show it; after a save or a rename,
    /// show the behavior saved.
    fn follow(&mut self, description: &IoDescription, snapshot: &Snapshot) {
        self.shown
            .resize_with(description.owners.len(), Shown::default);
        if self.owner >= description.owners.len() {
            self.owner = 0;
        }
        self.shown_owner_name = description.owners.get(self.owner).map(|o| o.name.clone());
        if let Some(name) = self.select.take()
            && let Some(owner) = description.owners.get(self.owner)
            && let Some(n) = owner.behaviors.iter().position(|b| b.name == name)
            && let Some(shown) = self.shown.get_mut(self.owner)
        {
            shown.behavior = n;
            shown.node = None;
            shown.view.fit = true;
        }
        let count = |o: usize| description.owners.get(o).map_or(0, |o| o.behaviors.len());
        for (o, (shown, status)) in self
            .shown
            .iter_mut()
            .zip(snapshot.owners.iter())
            .enumerate()
        {
            // A delete can leave the selection past the end.
            if shown.behavior >= count(o) {
                shown.behavior = 0;
                shown.node = None;
            }
            let Some(behavior) = status.behavior else {
                continue;
            };
            let now = Some((behavior, status.started));
            if status.run == RunStatus::Running && shown.seen != now {
                if shown.behavior != usize::from(behavior.0) {
                    shown.behavior = usize::from(behavior.0);
                    shown.node = None;
                    shown.view.fit = true;
                }
                shown.seen = now;
            }
        }
    }

    /// The list Start opens on a behavior that runs on a recipe (Goal 9):
    /// the recipes written for `target`, each with what Start would say;
    /// an invalid one greyed, with its problem. The start asked for, once
    /// one is chosen.
    #[allow(clippy::too_many_arguments)]
    fn recipe_picker(
        &mut self,
        ctx: &egui::Context,
        gateway: &Gateway,
        session: &Session,
        theme: &Theme,
        owner: Owner,
        id: BehaviorId,
        behavior: &BehaviorDescription,
        target: &str,
    ) -> Option<Asked> {
        let title = behavior.title.as_deref().unwrap_or(&behavior.name);
        let mut chosen = None;
        let mut close = false;
        egui::Window::new(format!("Start {title}"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!("Choose a recipe for {target}:"));
                ui.add_space(theme.space.s);
                let files: Vec<&vc_gateway::RecipeFile> = gateway
                    .recipes()
                    .map(|r| r.for_behavior(target).collect())
                    .unwrap_or_default();
                if files.is_empty() {
                    ui.label(
                        RichText::new("No recipes yet: make one on the Recipe tab.")
                            .color(theme.color.text.secondary),
                    );
                }
                for file in files {
                    ui.horizontal_wrapped(|ui| {
                        let can = gateway.check_start_recipe(session, owner, id, &file.name);
                        let why = match (&can, file.is_valid()) {
                            (_, false) => Some(file.problem()),
                            (Err(d), _) => Some(d.to_string()),
                            _ => None,
                        };
                        if ui
                            .add_enabled(why.is_none(), Button::new(&file.name))
                            .on_disabled_hover_text(why.clone().unwrap_or_default())
                            .clicked()
                        {
                            chosen = Some(file.name.clone());
                        }
                        if let Some(title) = file.def.as_ref().and_then(|d| d.title.as_deref()) {
                            ui.label(RichText::new(title).color(theme.color.text.secondary));
                        }
                        if !file.is_valid() {
                            ui.label(RichText::new("invalid").color(theme.color.recipe.marked))
                                .on_hover_text(file.problem());
                        }
                        // Asked in a window when it is chosen (D111).
                        let asked = file.def.as_ref().map_or(0, |d| {
                            d.run.iter().filter(|(_, c)| c.is_ask()).count()
                                + d.steps
                                    .iter()
                                    .flat_map(|s| &s.cells)
                                    .filter(|(_, c)| c.is_ask())
                                    .count()
                        });
                        if asked > 0 {
                            let text = format!("{asked} asked at run");
                            ui.label(RichText::new(text).color(theme.color.recipe.ask));
                        }
                    });
                }
                ui.add_space(theme.space.s);
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        if close || chosen.is_some() {
            self.picking = None;
        }
        chosen.map(|recipe| Asked::StartRecipe {
            owner,
            behavior: id,
            recipe,
        })
    }

    fn shown_mut(&mut self) -> &mut Shown {
        if self.shown.len() <= self.owner {
            self.shown.resize_with(self.owner + 1, Shown::default);
        }
        &mut self.shown[self.owner]
    }
}

/// The recipe a running behavior of owner `o` runs, and its step, with
/// the time counted and the step's time: `oxide_etch · step 2 of 2: Etch
/// (23.4 / 60 s)` (Goal 9). The time is counted from the start of the
/// wait in the `steps` node that reads a time parameter, the step's time
/// being that parameter's value; before that wait, `(setting up 3.2 s)`.
/// With no such wait, the time in the step. `None` for a run on no
/// recipe, or not running.
pub fn recipe_progress(
    gateway: &Gateway,
    o: usize,
    behavior: &BehaviorDescription,
    status: &OwnerStatus,
) -> Option<String> {
    // Held too: the step's time done is what the hold waits on.
    if !matches!(status.run, RunStatus::Running | RunStatus::Held) {
        return None;
    }
    let run = gateway
        .running_recipe(o)
        .filter(|_| status.recipe.is_some())?;
    let mut text = run.name.clone();
    let Some(step) = status.step.map(usize::from) else {
        return Some(text);
    };
    text.push_str(&format!(" · step {} of {}", step + 1, status.steps));
    if let Some(name) = run.steps.get(step) {
        text.push_str(&format!(": {name}"));
    }
    let tree = &behavior.tree;
    let steps = (0..tree.len())
        .find(|&n| matches!(tree.node(node_id(n)).map(|x| x.kind), Some(Kind::Steps)));
    // Its child starts again with each step. The step's time is counted
    // from the wait that reads its time parameter: what comes before it
    // (flows settling, RF coming on) is setting up.
    let child = steps.and_then(|n| tree.children(node_id(n)).next());
    if let Some(child) = child {
        let now = gateway.snapshot().now;
        let since = |n: NodeId| now.since(status.node_started[n.index()]).as_secs_f32();
        let timed = timed_wait(tree, child, &behavior.params, run, step);
        text.push_str(&match timed {
            // Started in this step: its subtree is reset to Idle each step.
            Some((wait, time)) if status.nodes[wait.index()] != NodeStatus::Idle => {
                // A counting wait's own count, kept across a retry (Goal
                // 11); a plain one's time since it started.
                let counting = matches!(
                    tree.node(wait).map(|x| x.kind),
                    Some(Kind::WaitWhile { .. })
                );
                let counted = if counting {
                    status.counted.as_secs_f32()
                } else {
                    since(wait)
                }
                .min(time as f32);
                match status.nodes[wait.index()] {
                    NodeStatus::Running => format!(" ({counted:.1} / {time} s)"),
                    _ => format!(" ({time} / {time} s)"),
                }
            }
            Some(_) => format!(" (setting up {:.1} s)", since(child)),
            None => format!(" ({:.1} s)", since(child)),
        });
    }
    Some(text)
}

/// The wait under `node` that reads a time parameter, and that
/// parameter's value in step `step` of `run`, in seconds: the part of a
/// step its time is counted in.
fn timed_wait(
    tree: &Tree,
    node: NodeId,
    params: &[ParamDescription],
    run: &vc_gateway::RecipeRun,
    step: usize,
) -> Option<(NodeId, f64)> {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if let Some(
            Kind::Wait(Time::Param(p))
            | Kind::WaitWhile {
                time: Time::Param(p),
                ..
            },
        ) = tree.node(n).map(|x| x.kind)
        {
            let name = &params.get(usize::from(p.0))?.name;
            let values = run.values.as_ref()?;
            let time = values["steps"][step][name.as_str()].as_f64()?;
            return Some((n, time));
        }
        stack.extend(tree.children(n));
    }
    None
}

/// What owner `o` is running or ran last, for a line outside the
/// Behaviors tab, drawn as the Behaviors tab draws it: the behavior's
/// title, then `Running 75.2 s · oxide_etch · step 2 of 2: Etch (23.4 /
/// 60 s)` in its run's colour. Nothing before its first run.
pub fn run_line(ui: &mut Ui, gateway: &Gateway, theme: &Theme, o: usize) {
    let Some(run) = run_summary(gateway, o) else {
        return;
    };
    ui.label(RichText::new(run.title).strong());
    ui.label(RichText::new(run.text).color(run_color(run.run, theme)));
}

/// What owner `o` is running or ran last, as [`run_line`] draws it.
pub struct RunSummary {
    /// The behavior's title, or its name.
    pub title: String,
    /// `Running 75.2 s · oxide_etch · step 2 of 2: Etch (23.4 / 60 s)`.
    pub text: String,
    pub run: RunStatus,
}

/// What owner `o` is running or ran last; `None` before its first run.
pub fn run_summary(gateway: &Gateway, o: usize) -> Option<RunSummary> {
    let status = gateway.snapshot().owners.get(o)?;
    let behavior = gateway
        .description()
        .owners
        .get(o)
        .and_then(|owner| owner.behaviors.get(usize::from(status.behavior?.0)))?;
    let title = behavior.title.as_deref().unwrap_or(&behavior.name);
    let mut text = run_text(status.run).to_owned();
    if status.run == RunStatus::Running {
        let elapsed = gateway.snapshot().now.since(status.started).as_secs_f32();
        text.push_str(&format!(" {elapsed:.1} s"));
        if let Some(progress) = recipe_progress(gateway, o, behavior, status) {
            text.push_str(&format!(" · {progress}"));
        }
    }
    // Why it is held and what is left, or why it aborts or ended
    // (Goal 11).
    let description = gateway.description();
    if let Some(detail) = vc_gateway::log::run_detail(description, behavior, status) {
        text.push_str(&format!(": {detail}"));
    }
    Some(RunSummary {
        title: title.to_owned(),
        text,
        run: status.run,
    })
}

/// The behavior a recipe for `behavior` of `owner` is written for, as
/// `<system>.<behavior>`: its own, for one with a shape, or the one a
/// tool behavior passes its recipe to (Goal 9). `None` for one that runs
/// on no recipe.
pub fn recipe_target(
    description: &IoDescription,
    owner: &OwnerDescription,
    behavior: &BehaviorDescription,
) -> Option<String> {
    if !behavior.params.is_empty() {
        return Some(format!("{}.{}", owner.name, behavior.name));
    }
    let target = behavior.passes?;
    let (_, system) = description.owner(Owner::System(target.system))?;
    let b = system.behaviors.get(usize::from(target.behavior.0))?;
    Some(format!("{}.{}", system.name, b.name))
}

/// The owner's behavior `name` as written, from the library.
fn saved_def(gateway: &Gateway, owner: &str, name: &str) -> Option<BehaviorDef> {
    let library = gateway.library()?;
    let owner = library.behaviors().owner(owner)?;
    owner
        .behaviors
        .iter()
        .find(|b| b.name == name)
        .map(|b| b.def.clone())
}

/// The draft owner's file with the draft in it: in place of the behavior
/// it was opened from, or added.
fn draft_file(library: &vc_gateway::Library, draft: &Draft) -> FileDef {
    let mut file = library
        .behaviors()
        .owner(&draft.owner_name)
        .map(|o| o.file())
        .unwrap_or_default();
    let content = draft.content();
    file.states = content.states.clone();
    match draft
        .original
        .as_ref()
        .and_then(|name| file.behaviors.iter().position(|b| b.name == *name))
    {
        Some(n) => file.behaviors[n] = content.behavior.clone(),
        None => file.behaviors.push(content.behavior.clone()),
    }
    file
}

/// One box to draw.
struct DrawNode {
    text: NodeText,
    children: Vec<usize>,
    /// Where it goes beside the others (Goal 11).
    place: Placed,
    status: NodeStatus,
    /// Why the draft cannot be saved, on the node it is about.
    problem: Option<String>,
}

/// Where a node goes, other than under its parent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placed {
    #[default]
    UnderParent,
    /// A `hold`'s `on_hold`: on its hold's row, to the right.
    BesideHold,
    /// The root of `on_abort`: under the whole root tree.
    AbortRoot,
}

/// A saved behavior's boxes, with their statuses when they are live.
fn saved_nodes(
    description: &IoDescription,
    settings: &[String],
    behavior: &BehaviorDescription,
    statuses: Option<&OwnerStatus>,
) -> Vec<DrawNode> {
    let tree = &behavior.tree;
    let on_holds: Vec<usize> = (0..tree.len())
        .filter_map(|n| tree.hold_parts(node_id(n)).map(|(_, h)| h.index()))
        .collect();
    let on_abort = tree.on_abort().map(|n| n.index());
    (0..tree.len())
        .map(|n| DrawNode {
            text: node_text(description, settings, behavior, n),
            children: tree.children(node_id(n)).map(|c| c.index()).collect(),
            place: if on_holds.contains(&n) {
                Placed::BesideHold
            } else if on_abort == Some(n) {
                Placed::AbortRoot
            } else {
                Placed::UnderParent
            },
            status: statuses.map_or(NodeStatus::Idle, |s| {
                s.nodes.get(n).copied().unwrap_or_default()
            }),
            problem: None,
        })
        .collect()
}

/// A draft's boxes, as written, with its problem on its node.
/// The insert points of `places`, where the drawn `nodes` (in the order
/// of `paths`) put them; each named "{title} {kind} place {n}", counted
/// under its parent.
fn draw_marks(
    paths: &[vc_config::NodePath],
    nodes: &[DrawNode],
    places: &[behavior_ribbon::Place],
    default: Option<&behavior_ribbon::Place>,
) -> Vec<Mark> {
    use editor::Slot;
    let index = |p: &vc_config::NodePath| paths.iter().position(|q| q == p);
    let child = |parent: &vc_config::NodePath, k: usize| {
        let mut path = parent.clone();
        path.steps.push(vc_config::PathStep::Child(k));
        index(&path)
    };
    let mut out = Vec::new();
    let mut counted: Vec<(usize, usize)> = Vec::new();
    for place in places {
        let Some(p) = index(&place.parent) else {
            continue;
        };
        let at = match place.slot {
            Slot::Index(k) => {
                let before = k.checked_sub(1).and_then(|j| child(&place.parent, j));
                let after = child(&place.parent, k);
                if before.is_none() && after.is_none() {
                    MarkAt::Under(p)
                } else {
                    MarkAt::Between { before, after }
                }
            }
            Slot::HoldChild => MarkAt::Under(p),
            Slot::OnHold => MarkAt::Beside(p),
        };
        let n = match counted.iter_mut().find(|(q, _)| *q == p) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                counted.push((p, 1));
                1
            }
        };
        let text = &nodes[p].text;
        out.push(Mark {
            at,
            label: format!("{} {} place {n}", text.title, text.kind),
            default: default == Some(place),
        });
    }
    out
}

/// What the draft's owner can pick, with its settings as saved.
fn draft_choices(gateway: &Gateway, draft: &Draft) -> Choices {
    let settings = gateway.library().and_then(|l| {
        l.behaviors()
            .owner(&draft.owner_name)
            .map(|o| o.settings.clone())
    });
    Choices::new(gateway.description(), draft.owner)
        .with_settings(settings.as_deref().unwrap_or(&[]))
}

/// The node of the draft `problem` is on, if it is on one.
fn problem_node(draft: &Draft, problem: &DraftProblem) -> Option<vc_config::NodePath> {
    let at = problem.at.as_ref()?;
    let ours = problem.owner.as_deref() == Some(draft.owner_name.as_str())
        && at.behavior.as_deref() == Some(draft.content().behavior.name.as_str());
    at.node.clone().filter(|_| ours)
}

fn draft_nodes(draft: &Draft, problem: Option<&DraftProblem>) -> Vec<DrawNode> {
    let behavior = &draft.content().behavior;
    let paths = editor::paths(behavior);
    let on = problem.and_then(|p| {
        let path = problem_node(draft, p)?;
        let n = paths.iter().position(|q| *q == path)?;
        Some((n, p.at.as_ref()?.to_string()))
    });
    paths
        .iter()
        .enumerate()
        .filter_map(|(n, path)| {
            let node = editor::node_at(behavior, path)?;
            let (title, lines) = editor::written_text(node);
            let children = editor::parts(node)
                .into_iter()
                .filter_map(|(step, _)| {
                    let mut child = path.clone();
                    child.steps.push(step);
                    paths.iter().position(|p| *p == child)
                })
                .collect();
            let place = match path.steps.last() {
                Some(vc_config::PathStep::OnHold) => Placed::BesideHold,
                None if path.on_abort => Placed::AbortRoot,
                _ => Placed::UnderParent,
            };
            let kind = KINDS
                .iter()
                .find(|k| **k == node.kind)
                .copied()
                .unwrap_or("unknown");
            Some(DrawNode {
                text: NodeText {
                    kind,
                    kind_label: editor::kind_label(&node.kind),
                    title,
                    lines,
                },
                children,
                place,
                status: NodeStatus::Idle,
                problem: on
                    .as_ref()
                    .filter(|(at, _)| *at == n)
                    .map(|(_, text)| text.clone()),
            })
        })
        .collect()
}

/// What a click or a drag on the tree did.
#[derive(Default)]
struct TreeOut {
    /// A node was clicked (`Some`), or the background (`None`).
    select: Option<Option<usize>>,
    /// An insert point was clicked.
    mark: Option<usize>,
    /// A node was dragged and dropped on an insert point.
    dropped: Option<(usize, usize)>,
}

/// Where an insert point is drawn, by the drawn nodes around it (D153).
#[derive(Clone, Copy, Debug, PartialEq)]
enum MarkAt {
    /// In a row of children: after `before`, before `after`.
    Between {
        before: Option<usize>,
        after: Option<usize>,
    },
    /// Under a node with nothing there yet.
    Under(usize),
    /// Beside a hold, for its empty `on_hold`.
    Beside(usize),
}

/// An insert point on the tree: where it is, its name for the screen
/// reader, and whether it is the default, where Enter places.
#[derive(Clone, Debug)]
struct Mark {
    at: MarkAt,
    label: String,
    default: bool,
}

/// Draw `nodes`, laid out, with pan, zoom, and selection; with
/// `dragging`, a node can be dragged and dropped on one of `marks`, the
/// insert points, which are drawn over the tree.
#[allow(clippy::too_many_arguments)]
fn draw_tree(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    nodes: &[DrawNode],
    view: &mut View,
    selected: Option<usize>,
    mut dragging: Option<&mut Option<usize>>,
    marks: &[Mark],
) -> TreeOut {
    let mut out = TreeOut::default();
    let rect = ui.available_rect_before_wrap();
    let canvas = ui.allocate_rect(rect, Sense::click_and_drag());
    canvas.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, label));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, theme.radius.m, theme.color.viewport.background);

    let heights: Vec<f32> = nodes
        .iter()
        .map(|n| n.text.height(theme) + n.problem.as_ref().map_or(0.0, |_| theme.font.small * LINE))
        .collect();
    let children: Vec<Vec<usize>> = nodes.iter().map(|n| n.children.clone()).collect();
    let places: Vec<Placed> = nodes.iter().map(|n| n.place).collect();
    let boxes = arrange(
        &children,
        &places,
        &heights,
        theme.size.behavior_node,
        theme.size.behavior_gap,
    );
    let bounds = boxes.iter().fold(Rect::NOTHING, |b, r| b.union(*r));

    if view.fit && bounds.is_positive() {
        let margin = theme.size.behavior_gap;
        let room = rect.shrink(margin).size();
        view.zoom = (room.x / bounds.width())
            .min(room.y / bounds.height())
            .clamp(MIN_ZOOM, 1.0);
        let drawn = bounds.size() * view.zoom;
        view.offset =
            Vec2::new((rect.width() - drawn.x) / 2.0, margin) - bounds.min.to_vec2() * view.zoom;
        view.fit = false;
    }
    if canvas.dragged() {
        view.offset += canvas.drag_delta();
    }
    if canvas.hovered() {
        let zoom = ui.input(|i| i.zoom_delta());
        if zoom != 1.0 {
            let pointer = ui.input(|i| i.pointer.hover_pos()).unwrap_or(rect.center());
            let at = pointer - rect.min;
            let new = (view.zoom * zoom).clamp(MIN_ZOOM, MAX_ZOOM);
            // Keep the point under the pointer where it is.
            view.offset = at - (at - view.offset) * (new / view.zoom);
            view.zoom = new;
        }
    }
    let (offset, zoom) = (view.offset, view.zoom);
    let to_screen =
        |r: Rect| Rect::from_min_size(rect.min + offset + r.min.to_vec2() * zoom, r.size() * zoom);

    // Links first, under the boxes. An on_hold hangs from its hold's
    // side on a dashed line; on_abort has a caption above it (Goal 11).
    let link = Stroke::new(theme.size.border_width, theme.color.behavior.link);
    let caption = |at: Pos2, align: Align2, text: &str| {
        painter.text(
            at,
            align,
            text,
            FontId::proportional(theme.font.small * zoom),
            theme.color.viewport.label,
        );
    };
    for (parent, node) in boxes.iter().zip(nodes) {
        let parent = to_screen(*parent);
        for child in &node.children {
            let (Some(place), Some(drawn)) = (boxes.get(*child), nodes.get(*child)) else {
                continue;
            };
            let child = to_screen(*place);
            if drawn.place == Placed::BesideHold {
                let middle = (parent.right() + child.left()) / 2.0;
                let points = [
                    parent.right_center(),
                    Pos2::new(middle, parent.center().y),
                    Pos2::new(middle, child.center().y),
                    child.left_center(),
                ];
                for pair in points.windows(2) {
                    painter.extend(egui::Shape::dashed_line(
                        pair,
                        link,
                        theme.space.s * zoom,
                        theme.space.xs * zoom,
                    ));
                }
                caption(
                    Pos2::new(middle, parent.center().y - theme.space.xs * zoom),
                    Align2::CENTER_BOTTOM,
                    "on_hold",
                );
                continue;
            }
            let middle = (parent.bottom() + child.top()) / 2.0;
            let points = vec![
                parent.center_bottom(),
                Pos2::new(parent.center().x, middle),
                Pos2::new(child.center().x, middle),
                child.center_top(),
            ];
            painter.add(egui::Shape::line(points, link));
        }
    }
    for (place, node) in boxes.iter().zip(nodes) {
        if node.place == Placed::AbortRoot {
            let at = to_screen(*place).left_top() - Vec2::Y * theme.space.xs * zoom;
            caption(at, Align2::LEFT_BOTTOM, "on_abort");
        }
    }

    if canvas.clicked() {
        out.select = Some(None);
    }
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let released = ui.input(|i| i.pointer.any_released());
    let sense = if dragging.is_some() {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    for (n, (place, node)) in boxes.iter().zip(nodes).enumerate() {
        let screen = to_screen(*place);
        let response = ui.interact(
            screen.intersect(rect),
            ui.scope_id().with(("behavior node", n)),
            sense,
        );
        let word = if node.problem.is_some() {
            "problem"
        } else {
            status_word(node.status)
        };
        let accessible = format!("{} {} {}", node.text.title, node.text.kind, word);
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &accessible));
        if response.clicked() {
            out.select = Some(Some(n));
        }
        if let Some(drag) = dragging.as_deref_mut()
            && response.drag_started()
        {
            *drag = Some(n);
        }
        let moving = dragging.as_deref().and_then(|d| *d) == Some(n);
        paint_node(
            &painter,
            screen,
            &node.text,
            node.status,
            node.problem.as_deref(),
            selected == Some(n) || moving,
            response.hovered(),
            theme,
            zoom,
        );
    }

    // The insert points, over the tree, each a finger's size at any zoom.
    let size = theme.size.behavior_insert;
    let gap = theme.size.behavior_gap;
    let mut over = None;
    for (i, mark) in marks.iter().enumerate() {
        let near = |n: usize| boxes.get(n).copied();
        let at = match mark.at {
            MarkAt::Between {
                before: Some(a),
                after: Some(b),
            } => near(a)
                .zip(near(b))
                .map(|(a, b)| Pos2::new((a.right() + b.left()) / 2.0, b.top() + size / 2.0)),
            MarkAt::Between {
                before: Some(a),
                after: None,
            } => near(a).map(|a| Pos2::new(a.right() + gap / 2.0, a.top() + size / 2.0)),
            MarkAt::Between {
                before: None,
                after: Some(b),
            } => near(b).map(|b| Pos2::new(b.left() - gap / 2.0, b.top() + size / 2.0)),
            MarkAt::Between { .. } => None,
            MarkAt::Under(p) => near(p).map(|p| Pos2::new(p.center().x, p.bottom() + gap / 2.0)),
            MarkAt::Beside(p) => near(p).map(|p| Pos2::new(p.right() + gap / 2.0, p.center().y)),
        };
        let Some(at) = at else {
            continue;
        };
        let center = rect.min + offset + at.to_vec2() * zoom;
        let hit = Rect::from_center_size(center, Vec2::splat(size));
        let response = ui.interact(
            hit.intersect(rect),
            ui.scope_id().with(("insert point", i)),
            Sense::click(),
        );
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &mark.label));
        if response.clicked() {
            out.mark = Some(i);
        }
        let hovered = response.hovered() || pointer.is_some_and(|p| hit.contains(p));
        if hovered {
            over = Some(i);
        }
        paint_insert(&painter, hit, mark.default || hovered, theme);
    }
    if let Some(drag) = dragging
        && released
        && let Some(from) = drag.take()
        && let Some(to) = over
    {
        out.dropped = Some((from, to));
    }
    out
}

/// An insert point: a triangle pointing up at the place, filled when it
/// is the default or under the pointer, else an outline.
fn paint_insert(painter: &egui::Painter, r: Rect, strong: bool, theme: &Theme) {
    let color = theme.color.behavior.insert;
    let points = vec![
        Pos2::new(r.center().x, r.top()),
        r.right_bottom(),
        r.left_bottom(),
    ];
    let stroke = Stroke::new(theme.size.border_width * 2.0, color);
    let fill = if strong {
        color
    } else {
        theme.color.viewport.background
    };
    painter.add(egui::Shape::convex_polygon(points, fill, stroke));
}

/// Start, Abort, Retry, and Halt of behavior `id` of `owner` (Goal 11),
/// each enabled by the gateway's check at its own level, with its reason
/// on hover; in that order on screen, so added the other way round in a
/// right-to-left layout (`reversed`). A start on a recipe (`on_recipe`)
/// is checked as if it had one, and its press is returned as `true`, for
/// the recipe picker, rather than as a command.
fn run_buttons(
    ui: &mut Ui,
    gateway: &Gateway,
    session: &Session,
    owner: Owner,
    id: BehaviorId,
    on_recipe: bool,
    reversed: bool,
) -> (Option<Asked>, bool) {
    let mut buttons = [
        ("Start", BehaviorAction::Start),
        ("Abort", BehaviorAction::Abort),
        ("Retry", BehaviorAction::Retry),
        ("Halt", BehaviorAction::Halt),
    ];
    if reversed {
        buttons.reverse();
    }
    let (mut asked, mut pick) = (None, false);
    for (label, action) in buttons {
        let recipe = action == BehaviorAction::Start && on_recipe;
        let command = Command::Behavior {
            owner,
            behavior: id,
            action,
            recipe: None,
        };
        let check = if recipe {
            gateway.check_start_on_recipe(session, owner, id)
        } else {
            gateway.check(session, Some(vc_gateway::Tab::Behaviors), &command)
        };
        let response = ui
            .add_enabled(check.is_ok(), Button::new(label))
            .on_disabled_hover_text(check.err().map(|d| d.to_string()).unwrap_or_default());
        if response.clicked() {
            if recipe {
                pick = true;
            } else {
                asked = Some(Asked::Command(command));
            }
        }
    }
    (asked, pick)
}

/// The Manual / Behavior switch for system `system` (D75), each side
/// enabled by the gateway's check, with its reason on hover.
pub fn mode_switch(
    ui: &mut Ui,
    gateway: &Gateway,
    session: &Session,
    system: u16,
    mode: Mode,
) -> Option<Command> {
    let mut asked = None;
    ui.horizontal(|ui| {
        for (label, side) in [
            ("Manual mode", Mode::Manual),
            ("Behavior mode", Mode::Behavior),
        ] {
            let command = Command::System { system, mode: side };
            let on = mode == side;
            let check = if on {
                Ok(())
            } else {
                gateway.check(session, Some(vc_gateway::Tab::Behaviors), &command)
            };
            let response = ui
                .add_enabled(check.is_ok(), Button::selectable(on, label))
                .on_disabled_hover_text(check.err().map(|d| d.to_string()).unwrap_or_default());
            if response.clicked() && !on {
                asked = Some(command);
            }
        }
    });
    asked
}

/// The statuses in the snapshot are of behavior `index` as drawn.
fn live(gateway: &Gateway, status: &OwnerStatus, owner: usize, index: usize) -> bool {
    status.behavior.map(|b| usize::from(b.0)) == Some(index) && gateway.statuses_current(owner)
}

/// How behavior `n` of an owner stands: the owner's run status if it is
/// the one running or last run, otherwise idle.
fn run_of(status: &OwnerStatus, n: usize) -> RunStatus {
    match status.behavior {
        Some(b) if usize::from(b.0) == n => status.run,
        _ => RunStatus::Idle,
    }
}

/// `Tool`, or the system's title.
fn owner_title(description: &IoDescription, owner: &OwnerDescription) -> String {
    match owner.owner {
        Owner::Tool => "Tool".to_owned(),
        Owner::System(n) => description
            .systems
            .get(usize::from(n))
            .map_or_else(|| owner.name.clone(), |s| s.title.clone()),
    }
}

fn run_text(run: RunStatus) -> &'static str {
    match run {
        RunStatus::Idle => "Idle",
        RunStatus::Running => "Running",
        RunStatus::Held => "Held",
        RunStatus::Aborting => "Aborting",
        RunStatus::Succeeded => "Succeeded",
        RunStatus::Failed => "Failed",
        RunStatus::Aborted => "Aborted",
        RunStatus::Halted => "Halted",
    }
}

pub fn run_color(run: RunStatus, theme: &Theme) -> egui::Color32 {
    let b = &theme.color.behavior;
    match run {
        RunStatus::Idle => b.idle,
        RunStatus::Running => b.running,
        RunStatus::Held => b.held,
        RunStatus::Aborting => b.aborting,
        RunStatus::Succeeded => b.succeeded,
        RunStatus::Failed => b.failed,
        RunStatus::Aborted => b.aborted,
        RunStatus::Halted => b.halted,
    }
}

fn status_word(status: NodeStatus) -> &'static str {
    match status {
        NodeStatus::Idle => "idle",
        NodeStatus::Running => "running",
        NodeStatus::Success => "success",
        NodeStatus::Failure => "failure",
    }
}

fn status_color(status: NodeStatus, theme: &Theme) -> egui::Color32 {
    let b = &theme.color.behavior;
    match status {
        NodeStatus::Idle => b.idle,
        NodeStatus::Running => b.running,
        NodeStatus::Success => b.succeeded,
        NodeStatus::Failure => b.failed,
    }
}

/// One row of the list: the name, and the run status by mark and word.
/// Its accessible label is `<name> <run status>`.
fn list_row(ui: &mut Ui, theme: &Theme, name: &str, run: RunStatus, selected: bool) -> bool {
    let height = theme.size.control_height;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let label = format!("{name} {}", run_text(run));
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, selected, &label));
    let painter = ui.painter();
    let visuals = &theme.color;
    if selected {
        painter.rect_filled(rect, theme.radius.s, visuals.selection.background);
    } else if response.hovered() {
        painter.rect_filled(rect, theme.radius.s, visuals.control.hovered);
    }
    let text = if selected {
        visuals.selection.text
    } else {
        visuals.text.primary
    };
    painter.text(
        rect.left_center() + Vec2::X * theme.space.m,
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(theme.font.body),
        text,
    );
    let word = painter.text(
        rect.right_center() - Vec2::X * theme.space.m,
        Align2::RIGHT_CENTER,
        run_text(run),
        FontId::proportional(theme.font.small),
        run_color(run, theme),
    );
    if run != RunStatus::Idle {
        let radius = theme.font.small * MARK / 2.0;
        let at = word.left_center() - Vec2::X * (radius + theme.space.s);
        paint_run_mark(painter, at, radius, run, theme);
    }
    response.clicked()
}

/// What a node's box says.
#[derive(Clone, Debug, PartialEq)]
struct NodeText {
    /// The kind as a behavior file writes it: `wait_until`.
    kind: &'static str,
    /// The kind as a person reads it: `Wait until`.
    kind_label: &'static str,
    title: String,
    /// What it does, a line each: its commands, conditions, or target.
    lines: Vec<String>,
}

impl NodeText {
    /// The box's height at a zoom of 1.
    fn height(&self, theme: &Theme) -> f32 {
        let small = theme.font.small * LINE;
        let kind = if self.shows_kind() { small } else { 0.0 };
        theme.space.m * 2.0 + kind + theme.font.body * LINE + small * self.lines.len() as f32
    }

    /// A made title that only repeats the kind leaves the kind out.
    fn shows_kind(&self) -> bool {
        self.title != self.kind_label
    }
}

fn node_id(n: usize) -> NodeId {
    NodeId(u16::try_from(n).unwrap_or(u16::MAX))
}

/// The text of node `n` of `behavior`, of an owner with `settings`.
fn node_text(
    description: &IoDescription,
    settings: &[String],
    behavior: &BehaviorDescription,
    n: usize,
) -> NodeText {
    let tree = &behavior.tree;
    let id = node_id(n);
    let title = behavior.nodes.get(n).cloned().unwrap_or_default();
    let Some(node) = tree.node(id) else {
        return NodeText {
            kind: "",
            kind_label: "",
            title,
            lines: Vec::new(),
        };
    };
    let names = Names {
        params: &behavior.params,
        settings,
    };
    let conditions = |tree: &Tree| -> Vec<String> {
        tree.conditions(id)
            .iter()
            .map(|c| condition_text(description, &names, c))
            .collect()
    };
    // The window a wait names (Goal 13).
    let window = match tree.window(id) {
        0 => None,
        w => Some(format!(
            "window {}",
            behavior
                .windows
                .get(usize::from(w) - 1)
                .map_or("?", String::as_str)
        )),
    };
    let (kind, kind_label, lines) = match node.kind {
        Kind::Sequence => ("sequence", "Sequence", Vec::new()),
        Kind::Selector => ("selector", "Selector", Vec::new()),
        Kind::Parallel => ("parallel", "Parallel", Vec::new()),
        Kind::All => ("all", "All", Vec::new()),
        Kind::Hold { max_retries } => {
            ("hold", "Hold", vec![format!("up to {max_retries} retries")])
        }
        Kind::Repeat { .. } => ("repeat", "Repeat", Vec::new()),
        Kind::Invert => ("invert", "Invert", Vec::new()),
        Kind::Steps => ("steps", "Steps", Vec::new()),
        Kind::Success => ("success", "Success", Vec::new()),
        Kind::Failure => ("failure", "Failure", Vec::new()),
        Kind::Wait(_) => ("wait", "Wait", window.into_iter().collect()),
        Kind::WaitWhile { .. } => {
            let lines = conditions(tree).into_iter().map(|c| format!("while {c}"));
            ("wait", "Wait", lines.chain(window).collect())
        }
        Kind::Check { .. } => ("check", "Check", conditions(tree)),
        Kind::WaitUntil { timeout, .. } => {
            let mut lines = conditions(tree);
            if let Some(t) = timeout {
                lines.push(format!("up to {}", time_text(&names, t)));
            }
            ("wait_until", "Wait until", lines)
        }
        Kind::Leaf(Leaf::SetState(_)) => ("set_state", "Set state", Vec::new()),
        Kind::Leaf(ref leaf @ Leaf::Command { timeout, .. }) => {
            let mut lines: Vec<String> = leaf
                .commands()
                .map(|c| {
                    let device = description.devices.get(c.device.index());
                    let name = device.map_or("?", |d| short(&d.name));
                    let id = device
                        .and_then(|d| vc_api::registry::device_command_id(d.kind, c.command))
                        .map_or("?", |id| id.as_str());
                    let unit = device.map_or("", |d| d.unit.as_str());
                    let value = match (c.param, c.command.value()) {
                        (Some(p), _) => format!(" {} {unit}", param_name(names.params, p)),
                        (None, Some(v)) => format!(" {v} {unit}"),
                        (None, None) => String::new(),
                    };
                    let until = c
                        .until
                        .map(|u| format!(" until {}", u.name()))
                        .unwrap_or_default();
                    format!("{name} {id}{}{until}", value.trim_end())
                })
                .collect();
            if let Some(t) = timeout {
                lines.push(format!("up to {}", time_text(&names, t)));
            }
            ("command", "Command", lines)
        }
        Kind::Leaf(Leaf::Run { system, behavior }) => {
            let target = description
                .owner(Owner::System(system))
                .map(|(_, o)| {
                    let b = o.behaviors.get(usize::from(behavior.0));
                    format!("{}.{}", o.name, b.map_or("?", |b| b.name.as_str()))
                })
                .unwrap_or_default();
            ("run", "Run", vec![target])
        }
    };
    NodeText {
        kind,
        kind_label,
        title,
        lines,
    }
}

/// `chamber.v_rough` is `v_rough` within its system.
fn short(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// `0.5`, `60`.
fn seconds(s: f32) -> String {
    let text = format!("{s:.1}");
    text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
}

/// A recipe parameter's name (Goal 9).
fn param_name(params: &[ParamDescription], param: ParamId) -> &str {
    params
        .get(usize::from(param.0))
        .map_or("?", |p| p.name.as_str())
}

/// What a behavior's numbers can name in place of a number: its
/// recipe's parameters and its system's settings.
struct Names<'a> {
    params: &'a [ParamDescription],
    settings: &'a [String],
}

/// A system setting (Goal 13), by its name in the declaration.
fn setting_text(settings: &[String], setting: SettingId) -> String {
    match settings.get(usize::from(setting.0)) {
        Some(name) => format!("setting {name}"),
        None => format!("setting {}", u16::from(setting.0) + 1),
    }
}

/// `30 s`, or the parameter or setting that gives the time.
fn time_text(names: &Names<'_>, time: Time) -> String {
    match time {
        Time::Fixed(d) => format!("{} s", seconds(d.as_secs_f32())),
        Time::Param(p) => param_name(names.params, p).to_owned(),
        Time::Setting(s) => setting_text(names.settings, s),
    }
}

/// A threshold: the number, or the parameter or setting that gives it.
fn value_text(names: &Names<'_>, value: Value) -> String {
    match value {
        Value::Fixed(v) => v.to_string(),
        Value::Param(p) => param_name(names.params, p).to_owned(),
        Value::Setting(s) => setting_text(names.settings, s),
    }
}

fn condition_text(description: &IoDescription, names: &Names<'_>, condition: &Condition) -> String {
    let params = names.params;
    let device = |d: vc_api::DeviceId| description.devices.get(d.index());
    match *condition {
        Condition::State { device: d, state } => {
            format!(
                "{} {}",
                device(d).map_or("?", |d| short(&d.name)),
                state.name()
            )
        }
        Condition::Threshold {
            device: d,
            above,
            below,
        } => {
            let info = device(d);
            let name = info.map_or("?", |d| short(&d.name));
            let unit = info.map_or("", |d| d.unit.as_str());
            let side = |v: Value| value_text(names, v);
            match (above, below) {
                (Some(a), Some(b)) => format!("{name} between {} and {} {unit}", side(a), side(b)),
                (Some(a), None) => format!("{name} above {} {unit}", side(a)),
                (None, Some(b)) => format!("{name} below {} {unit}", side(b)),
                (None, None) => name.to_owned(),
            }
        }
        Condition::Position {
            device: d,
            position,
        } => {
            let name = device(d).map_or("?", |d| short(&d.name));
            format!("{name} at pocket {position}")
        }
        Condition::Param { param, is } => {
            let p = params.get(usize::from(param.0));
            let option = p
                .and_then(|p| p.options.get(usize::from(is)))
                .map_or("?", String::as_str);
            format!("{} is {option}", param_name(params, param))
        }
        Condition::Signal { signal, on } => {
            let name = description
                .signals
                .get(signal.index())
                .map_or("?", |s| s.name.as_str());
            format!("{name} {}", if on { "on" } else { "off" })
        }
        Condition::SystemState { system, state } => {
            match description.owner(Owner::System(system)) {
                Some((_, o)) => {
                    let state = o
                        .states
                        .get(usize::from(state.0))
                        .map_or("?", String::as_str);
                    format!("{} is {state}", o.name)
                }
                None => "?".to_owned(),
            }
        }
    }
}

/// Whether `condition` holds as of `snapshot`, by the rules the cyclic
/// task uses (D65).
fn condition_holds(
    description: &IoDescription,
    snapshot: &Snapshot,
    condition: &Condition,
) -> bool {
    match *condition {
        Condition::State { device, state } => snapshot
            .devices
            .get(device.index())
            .is_some_and(|s| state.holds(s)),
        Condition::Threshold {
            device,
            above,
            below,
        } => {
            // A threshold that is a parameter has no value here until a
            // run's recipe is shown (Goal 9): not positively true.
            let (Some(above), Some(below)) = (
                above.map_or(Some(None), |v| v.fixed().map(Some)),
                below.map_or(Some(None), |v| v.fixed().map(Some)),
            ) else {
                return false;
            };
            snapshot
                .devices
                .get(device.index())
                .is_some_and(|s| s.within(above, below))
        }
        Condition::Position { device, position } => snapshot
            .devices
            .get(device.index())
            .is_some_and(|s| s.at_pocket(position)),
        Condition::Param { .. } => false,
        Condition::Signal { signal, on } => {
            let n = signal.index();
            snapshot.valid.get(n) == Some(&true) && snapshot.raw.get(n).map(|r| *r != 0) == Some(on)
        }
        Condition::SystemState { system, state } => description
            .owner(Owner::System(system))
            .and_then(|(n, _)| snapshot.owners.get(n))
            .is_some_and(|s| s.state == Some(state)),
    }
}

/// The tree laid out at a zoom of 1: the root at the top, each node's
/// children left to right in their order, a row per depth as tall as its
/// tallest box. Each leaf has a column of its own and each parent is
/// centred over its children, so no two boxes overlap. Rect `n` is node
/// `n`'s. Nothing about positions is saved.
///
/// With the places of Goal 11 (`places`, empty for none): an `on_hold` on its hold's
/// row, its columns after the hold's child's, and the hold centred over
/// its child alone; `on_abort` in rows of its own under the rest, from
/// the first column again.
pub fn arrange(
    children: &[Vec<usize>],
    places: &[Placed],
    heights: &[f32],
    width: f32,
    gap: f32,
) -> Vec<Rect> {
    let n = children.len();
    let place = |id: usize| places.get(id).copied().unwrap_or_default();
    let mut depth = vec![0usize; n];
    let mut x = vec![0.0f32; n];
    let mut next = 0.0f32;
    // The children it is centred over: not an on_hold.
    let under: Vec<Vec<usize>> = children
        .iter()
        .map(|c| {
            c.iter()
                .copied()
                .filter(|&c| place(c) != Placed::BesideHold)
                .collect()
        })
        .collect();
    // Nodes are in depth-first order, a parent before its children, so one
    // pass sets depths and a pass backwards sets each parent from its
    // children; leaves take columns in order on the way.
    for id in 0..n {
        for child in &children[id] {
            let d = match place(*child) {
                Placed::BesideHold => depth[id],
                _ => depth[id] + 1,
            };
            if let Some(slot) = depth.get_mut(*child) {
                *slot = d;
            }
        }
    }
    let abort = (0..n).find(|&id| place(id) == Placed::AbortRoot);
    if let Some(a) = abort {
        let below = depth[..a].iter().max().map_or(0, |d| d + 1);
        for d in &mut depth[a..] {
            *d += below;
        }
    }
    for (id, x) in x.iter_mut().enumerate() {
        if Some(id) == abort {
            next = 0.0;
        }
        if under[id].is_empty() {
            *x = next;
            next += width + gap;
        }
    }
    for id in (0..n).rev() {
        if let (Some(first), Some(last)) = (under[id].first(), under[id].last()) {
            x[id] = (x[*first] + x[*last]) / 2.0;
        }
    }
    let rows = depth.iter().max().map_or(0, |d| d + 1);
    let mut row_height = vec![0.0f32; rows];
    for id in 0..n {
        let h = heights.get(id).copied().unwrap_or(0.0);
        row_height[depth[id]] = row_height[depth[id]].max(h);
    }
    let mut row_top = vec![0.0f32; rows];
    for r in 1..rows {
        row_top[r] = row_top[r - 1] + row_height[r - 1] + gap;
    }
    (0..n)
        .map(|id| {
            let h = heights.get(id).copied().unwrap_or(0.0);
            Rect::from_min_size(Pos2::new(x[id], row_top[depth[id]]), Vec2::new(width, h))
        })
        .collect()
}

/// A run status by shape as well as colour (Goal 11): a dot for
/// running, two bars for held, a filled square for aborting, an open one
/// for aborted, a bar for halted, a tick for succeeded, a cross for
/// failed; nothing for idle.
fn paint_run_mark(painter: &egui::Painter, at: Pos2, radius: f32, run: RunStatus, theme: &Theme) {
    let color = run_color(run, theme);
    let stroke = Stroke::new(theme.size.focus_width, color);
    let d = radius * SQUARE;
    let square = Rect::from_center_size(at, Vec2::splat(2.0 * d));
    match run {
        RunStatus::Idle => {}
        RunStatus::Running => paint_mark(painter, at, radius, NodeStatus::Running, theme, 1.0),
        RunStatus::Succeeded => paint_mark(painter, at, radius, NodeStatus::Success, theme, 1.0),
        RunStatus::Failed => paint_mark(painter, at, radius, NodeStatus::Failure, theme, 1.0),
        RunStatus::Held => {
            for side in [-1.0, 1.0] {
                let x = at.x + side * d * BAR_APART;
                let bar = Rect::from_min_max(
                    Pos2::new(x - d * BAR_WIDTH, at.y - d),
                    Pos2::new(x + d * BAR_WIDTH, at.y + d),
                );
                painter.rect_filled(bar, 0.0, color);
            }
        }
        RunStatus::Aborting => {
            painter.rect_filled(square, 0.0, color);
        }
        RunStatus::Aborted => {
            painter.rect_stroke(square, 0.0, stroke, egui::StrokeKind::Inside);
        }
        RunStatus::Halted => {
            painter.line_segment([at - Vec2::X * d, at + Vec2::X * d], stroke);
        }
    }
}

/// Shares of a run mark's radius: the half-side of its squares and bars,
/// and how far apart and how wide the two bars of Held are.
const SQUARE: f32 = 0.75;
const BAR_APART: f32 = 0.55;
const BAR_WIDTH: f32 = 0.25;

/// A status by shape as well as colour: a ring for idle, a dot for
/// running, a tick for success, a cross for failure.
fn paint_mark(
    painter: &egui::Painter,
    at: Pos2,
    radius: f32,
    status: NodeStatus,
    theme: &Theme,
    zoom: f32,
) {
    let color = status_color(status, theme);
    let stroke = Stroke::new(theme.size.focus_width * zoom.max(MIN_ZOOM * 2.0), color);
    match status {
        NodeStatus::Idle => {
            painter.circle_stroke(
                at,
                radius * 0.8,
                Stroke::new(theme.size.border_width, color),
            );
        }
        NodeStatus::Running => {
            painter.circle_filled(at, radius, color);
        }
        NodeStatus::Success => {
            let points = vec![
                at + Vec2::new(-radius, 0.0),
                at + Vec2::new(-radius * 0.3, radius * 0.7),
                at + Vec2::new(radius, -radius * 0.7),
            ];
            painter.add(egui::Shape::line(points, stroke));
        }
        NodeStatus::Failure => {
            let d = radius * 0.8;
            painter.line_segment([at + Vec2::new(-d, -d), at + Vec2::new(d, d)], stroke);
            painter.line_segment([at + Vec2::new(-d, d), at + Vec2::new(d, -d)], stroke);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_node(
    painter: &egui::Painter,
    rect: Rect,
    text: &NodeText,
    status: NodeStatus,
    problem: Option<&str>,
    selected: bool,
    hovered: bool,
    theme: &Theme,
    zoom: f32,
) {
    let c = &theme.color;
    painter.rect_filled(rect, theme.radius.m * zoom, c.panel.raised);
    let (width, color) = match (selected, status) {
        (true, _) => (theme.size.focus_width, c.selection.border),
        (false, _) if problem.is_some() => (theme.size.focus_width, c.behavior.failed),
        (false, NodeStatus::Idle) if hovered => (theme.size.border_width, c.border.focus),
        (false, NodeStatus::Idle) => (theme.size.border_width, c.border.strong),
        (false, status) => (theme.size.focus_width, status_color(status, theme)),
    };
    painter.rect_stroke(
        rect,
        theme.radius.m * zoom,
        Stroke::new(width, color),
        StrokeKind::Inside,
    );

    let pad = theme.space.m * zoom;
    let small = FontId::proportional(theme.font.small * zoom);
    let body = FontId::proportional(theme.font.body * zoom);
    let radius = theme.font.small * MARK * zoom / 2.0;
    // A problem is marked as a failure would be, so it does not rest on
    // colour alone.
    let mark = if problem.is_some() {
        NodeStatus::Failure
    } else {
        status
    };
    paint_mark(
        painter,
        rect.right_top() + Vec2::new(-pad - radius, pad + radius),
        radius,
        mark,
        theme,
        zoom,
    );
    let mut y = rect.top() + pad;
    let left = rect.left() + pad;
    let clip = painter.with_clip_rect(rect.shrink(pad / 2.0));
    if text.shows_kind() {
        clip.text(
            Pos2::new(left, y),
            Align2::LEFT_TOP,
            text.kind_label,
            small.clone(),
            c.text.secondary,
        );
        y += theme.font.small * LINE * zoom;
    }
    clip.text(
        Pos2::new(left, y),
        Align2::LEFT_TOP,
        &text.title,
        body,
        c.text.primary,
    );
    y += theme.font.body * LINE * zoom;
    for line in &text.lines {
        clip.text(
            Pos2::new(left, y),
            Align2::LEFT_TOP,
            line,
            small.clone(),
            c.text.secondary,
        );
        y += theme.font.small * LINE * zoom;
    }
    if let Some(problem) = problem {
        clip.text(
            Pos2::new(left, y),
            Align2::LEFT_TOP,
            problem,
            small,
            c.behavior.failed,
        );
    }
}

/// What the selected node is doing, or why it failed.
#[allow(clippy::too_many_arguments)]
fn node_panel(
    ui: &mut Ui,
    description: &IoDescription,
    settings: &[String],
    snapshot: &Snapshot,
    theme: &Theme,
    behavior: &BehaviorDescription,
    node: u16,
    status: &OwnerStatus,
    live: bool,
) {
    let n = usize::from(node);
    let tree = &behavior.tree;
    let Some(info) = tree.node(NodeId(node)) else {
        return;
    };
    let text = node_text(description, settings, behavior, n);
    let state = if live {
        status.nodes.get(n).copied().unwrap_or_default()
    } else {
        NodeStatus::Idle
    };
    ui.label(RichText::new("Node").strong());
    ui.label(RichText::new(&text.title).strong());
    ui.label(format!("{} · {}", text.kind_label, status_word(state)));

    // Elapsed, against its timeout if it has one.
    let limit = match info.kind {
        Kind::Wait(d) | Kind::WaitWhile { time: d, .. } => Some(d),
        Kind::WaitUntil { timeout, .. } => timeout,
        Kind::Leaf(Leaf::Command { timeout, .. }) => timeout,
        _ => None,
    };
    // A time that is a parameter is not known here (Goal 9).
    let limit = match limit {
        Some(Time::Fixed(d)) => Some(d),
        _ => None,
    };
    if state == NodeStatus::Running {
        let started = status.node_started.get(n).copied().unwrap_or_default();
        let elapsed = snapshot.now.since(started).as_secs_f32();
        let text = match limit {
            Some(l) => format!("{elapsed:.1} / {:.1} s", l.as_secs_f32()),
            None => format!("{elapsed:.1} s"),
        };
        ui.label(text);
    }

    let names = Names {
        params: &behavior.params,
        settings,
    };
    let met = |holds: bool| if holds { "met" } else { "not met" };
    for condition in tree.conditions(NodeId(node)) {
        let holds = condition_holds(description, snapshot, condition);
        ui.label(format!(
            "{}: {}",
            condition_text(description, &names, condition),
            met(holds)
        ));
    }
    if let Kind::Leaf(ref leaf @ Leaf::Command { .. }) = info.kind {
        for (c, line) in leaf.commands().zip(&text.lines) {
            let reached = match c.until {
                Some(until) => snapshot
                    .devices
                    .get(c.device.index())
                    .is_some_and(|s| until.holds(s)),
                None => true,
            };
            let word = if c.until.is_none() {
                "sent"
            } else if reached {
                "reached"
            } else {
                "not yet"
            };
            ui.label(format!("{line}: {word}"));
        }
    }
    if let Kind::Leaf(Leaf::Run { system, .. }) = info.kind
        && let Some((o, owner)) = description.owner(Owner::System(system))
    {
        let run = snapshot.owners.get(o).map_or(RunStatus::Idle, |s| s.run);
        ui.label(format!("{}: {}", owner.name, run_text(run)));
    }
    if live
        && status.run == RunStatus::Failed
        && let Some(failure) = status.failure
        && failure.node == node
    {
        let why = vc_gateway::log::failure_text(description, failure.reason);
        ui.label(RichText::new(format!("Failed: {why}")).color(theme.color.behavior.failed));
    }
}

#[cfg(test)]
mod tests {
    use vc_bt::Spec;

    use super::*;

    fn children(tree: &Tree) -> Vec<Vec<usize>> {
        (0..tree.len())
            .map(|n| tree.children(node_id(n)).map(|c| c.index()).collect())
            .collect()
    }

    fn leaf() -> Spec<Leaf, Condition> {
        Spec::Success
    }

    #[test]
    fn the_root_is_on_top_and_children_go_left_to_right_without_overlap() {
        // sequence(success, selector(success, success, success), success)
        let tree = Tree::build(Spec::Sequence(vec![
            leaf(),
            Spec::Selector(vec![leaf(), leaf(), leaf()]),
            leaf(),
        ]))
        .unwrap();
        let heights = vec![40.0; tree.len()];
        let boxes = arrange(&children(&tree), &[], &heights, 100.0, 20.0);
        assert_eq!(boxes.len(), tree.len());
        // The root is above everything, and centred over its children.
        let root = boxes[0];
        assert!(boxes[1..].iter().all(|b| b.top() > root.bottom()));
        let children: Vec<Rect> = tree.children(NodeId(0)).map(|c| boxes[c.index()]).collect();
        assert_eq!(children.len(), 3);
        assert!(children.windows(2).all(|w| w[0].right() < w[1].left()));
        let span = (children[0].center().x + children[2].center().x) / 2.0;
        assert!((root.center().x - span).abs() < 0.01);
        // The selector's three children are a row further down.
        let selector = tree.children(NodeId(0)).nth(1).unwrap();
        for grandchild in tree.children(selector) {
            assert!(boxes[grandchild.index()].top() > boxes[selector.index()].bottom());
        }
        // No two boxes overlap.
        for (a, ra) in boxes.iter().enumerate() {
            for rb in &boxes[a + 1..] {
                assert!(!ra.intersects(*rb), "{ra:?} {rb:?}");
            }
        }
    }

    /// Goal 11: an `on_hold` on its hold's row to the right, the hold over
    /// its child alone; `on_abort` under the whole root tree.
    #[test]
    fn an_on_hold_goes_beside_its_hold_and_on_abort_under_the_root() {
        let tree = Tree::build_with(
            Spec::Sequence(vec![
                leaf(),
                Spec::Hold {
                    max_retries: 1,
                    child: Box::new(Spec::Sequence(vec![leaf(), leaf()])),
                    on_hold: Box::new(Spec::Sequence(vec![leaf()])),
                },
                leaf(),
            ]),
            Some(Spec::Sequence(vec![leaf(), leaf()])),
        )
        .unwrap();
        let hold = tree.children(NodeId(0)).nth(1).unwrap();
        let (child, on_hold) = tree.hold_parts(hold).unwrap();
        let abort = tree.on_abort().unwrap();
        let mut places = vec![Placed::UnderParent; tree.len()];
        places[on_hold.index()] = Placed::BesideHold;
        places[abort.index()] = Placed::AbortRoot;
        let boxes = arrange(
            &children(&tree),
            &places,
            &vec![40.0; tree.len()],
            100.0,
            20.0,
        );
        let [h, c, o, a] = [hold, child, on_hold, abort].map(|n| boxes[n.index()]);
        assert_eq!(o.top(), h.top(), "on its hold's row");
        assert!(o.left() > h.right(), "to its right");
        assert!(c.top() > h.bottom());
        assert!((h.center().x - c.center().x).abs() < 0.01, "over its child");
        let root_tree = boxes[..abort.index()]
            .iter()
            .fold(Rect::NOTHING, |b, r| b.union(*r));
        assert!(a.top() > root_tree.bottom(), "under the root tree");
        assert!(boxes[abort.index()..].iter().all(|b| b.top() >= a.top()));
        for (n, ra) in boxes.iter().enumerate() {
            for rb in &boxes[n + 1..] {
                assert!(!ra.intersects(*rb), "{ra:?} {rb:?}");
            }
        }
    }

    #[test]
    fn a_row_is_as_tall_as_its_tallest_box() {
        let tree = Tree::build(Spec::Sequence(vec![leaf(), leaf()])).unwrap();
        let boxes = arrange(&children(&tree), &[], &[30.0, 50.0, 80.0], 100.0, 10.0);
        assert_eq!(boxes[1].top(), boxes[2].top());
        assert_eq!(boxes[1].top(), 40.0);
        assert_eq!(boxes[2].height(), 80.0);
        // One node alone is at the origin.
        let one = Tree::build(leaf()).unwrap();
        assert_eq!(
            arrange(&children(&one), &[], &[30.0], 100.0, 10.0)[0].min,
            Pos2::ZERO
        );
    }
}
