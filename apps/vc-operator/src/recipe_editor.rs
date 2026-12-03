//! A draft of one recipe on the Recipe tab (Goal 9 step 9.7): the recipe as
//! written, fitted to its behavior's shape as it is now, the edits a person
//! makes, and undo. Nothing here reaches the tool until the draft is saved
//! through the gateway, which checks it again (D99).
//!
//! A recipe's limits are process correctness, not a safety function: the
//! devices and their interlocks still check every command.

use vc_config::{
    ParamKind, ParamScope, RecipeCell, RecipeDef, ResolvedParam, ResolvedShape, StepDef,
};

/// The value a new row, or a new step, starts with: the parameter's
/// default, a `choice` by its option's name.
pub fn default_cell(p: &ResolvedParam) -> RecipeCell {
    match &p.kind {
        ParamKind::Choice { options } => {
            let n = p.default.max(0.0) as usize;
            let name = options.get(n).or(options.first()).map(|(o, _)| o.clone());
            RecipeCell::Name(name.unwrap_or_default())
        }
        _ => RecipeCell::Number(p.default),
    }
}

/// How a cell reads in a table and in a notice: a choice by its title, a
/// number as written, a time with `s`, a float with its unit.
pub fn cell_text(p: &ResolvedParam, cell: &RecipeCell) -> String {
    match (&p.kind, cell.value()) {
        (ParamKind::Choice { options }, RecipeCell::Name(name)) => options
            .iter()
            .find(|(o, _)| o == name)
            .map_or_else(|| name.clone(), |(o, t)| t.clone().unwrap_or(o.clone())),
        (ParamKind::Time, RecipeCell::Number(v)) => format!("{v} s"),
        (ParamKind::Float { unit: Some(u) }, RecipeCell::Number(v)) => format!("{v} {u}"),
        (_, other) => other.to_string(),
    }
}

/// A step of defaults, called `name`.
pub fn default_step(shape: &ResolvedShape, name: &str) -> StepDef {
    StepDef {
        name: name.to_owned(),
        cells: shape
            .step()
            .map(|p| (p.name.clone(), default_cell(p)))
            .collect(),
    }
}

/// A new recipe for `behavior`: every run parameter at its default, and
/// one step of defaults.
pub fn new_recipe(behavior: &str, shape: &ResolvedShape) -> RecipeDef {
    RecipeDef {
        behavior: behavior.to_owned(),
        title: None,
        note: None,
        run: shape
            .run()
            .map(|p| (p.name.clone(), default_cell(p)))
            .collect(),
        steps: vec![default_step(shape, "Step 1")],
    }
}

/// What changed in the shape since a recipe was saved, as it was opened
/// (D99): shown above the tables until the recipe is saved or closed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notice {
    /// One line per change, for a person to read.
    pub lines: Vec<String>,
    /// Rows the shape has and the file did not: filled with the default,
    /// and marked.
    pub added: Vec<String>,
    /// Rows the file has and the shape does not, with whether each was a
    /// run parameter: shown struck through, and gone at the save.
    pub removed: Vec<(String, ParamScope)>,
}

impl Notice {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// `def` with one cell per parameter of the shape, in the shape's order:
/// a cell the file has kept as written, one it lacks filled with the
/// default, and one the shape no longer has left out. With what changed.
pub fn fit(def: &RecipeDef, shape: &ResolvedShape) -> (RecipeDef, Notice) {
    let mut notice = Notice::default();
    let added = |p: &ResolvedParam, notice: &mut Notice| {
        if !notice.added.contains(&p.name) {
            notice.added.push(p.name.clone());
            notice.lines.push(format!(
                "{} was added, set to {}",
                p.label(),
                cell_text(p, &default_cell(p))
            ));
        }
    };
    let row = |cells: &[(String, RecipeCell)], scope: ParamScope, notice: &mut Notice| {
        shape
            .params
            .iter()
            .filter(|p| p.scope == scope)
            .map(|p| match cells.iter().find(|(name, _)| *name == p.name) {
                Some((_, cell)) => (p.name.clone(), cell.clone()),
                None => {
                    added(p, notice);
                    (p.name.clone(), default_cell(p))
                }
            })
            .collect::<Vec<_>>()
    };
    let run = row(&def.run, ParamScope::Run, &mut notice);
    let steps: Vec<StepDef> = def
        .steps
        .iter()
        .map(|s| StepDef {
            name: s.name.clone(),
            cells: row(&s.cells, ParamScope::Step, &mut notice),
        })
        .collect();
    let gone = |name: &str, scope: ParamScope, notice: &mut Notice| {
        let kept = shape
            .params
            .iter()
            .any(|p| p.name == name && p.scope == scope);
        if !kept && !notice.removed.iter().any(|(n, s)| n == name && *s == scope) {
            notice.removed.push((name.to_owned(), scope));
            notice.lines.push(format!(
                "{name} is no longer part of this behavior and will be removed"
            ));
        }
    };
    for (name, _) in &def.run {
        gone(name, ParamScope::Run, &mut notice);
    }
    for step in &def.steps {
        for (name, _) in &step.cells {
            gone(name, ParamScope::Step, &mut notice);
        }
    }
    let fitted = RecipeDef {
        behavior: def.behavior.clone(),
        title: def.title.clone(),
        note: def.note.clone(),
        run,
        steps,
    };
    (fitted, notice)
}

/// Where a cell is: a run parameter, or a step's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The step's place in the list; `None` for a run parameter.
    pub step: Option<usize>,
    pub param: String,
}

/// The cell at `place`.
pub fn cell_at<'a>(def: &'a RecipeDef, place: &Place) -> Option<&'a RecipeCell> {
    match place.step {
        None => def.run_cell(&place.param),
        Some(n) => def.steps.get(n)?.cell(&place.param),
    }
}

fn cell_at_mut<'a>(def: &'a mut RecipeDef, place: &Place) -> Option<&'a mut RecipeCell> {
    let cells = match place.step {
        None => &mut def.run,
        Some(n) => &mut def.steps.get_mut(n)?.cells,
    };
    cells
        .iter_mut()
        .find(|(p, _)| *p == place.param)
        .map(|(_, c)| c)
}

/// Give the cell at `place` the value `value`, keeping its ask mark.
pub fn set_value(def: &mut RecipeDef, place: &Place, value: RecipeCell) {
    if let Some(cell) = cell_at_mut(def, place) {
        *cell = match cell {
            RecipeCell::Ask(_) => RecipeCell::Ask(Box::new(value)),
            _ => value,
        };
    }
}

/// Mark the cell at `place` to be asked for at the start of a run, with
/// its value as the default, or take the mark off (D100).
pub fn set_ask(def: &mut RecipeDef, place: &Place, ask: bool) {
    if let Some(cell) = cell_at_mut(def, place) {
        let value = cell.value().clone();
        *cell = if ask {
            RecipeCell::Ask(Box::new(value))
        } else {
            value
        };
    }
}

/// A name for a new step that no step has: `Step 3`.
fn new_step_name(def: &RecipeDef) -> String {
    (def.steps.len() + 1..)
        .map(|n| format!("Step {n}"))
        .find(|name| !def.steps.iter().any(|s| s.name == *name))
        .unwrap_or_default()
}

/// Add a step of defaults at the end; its place.
pub fn add_step(def: &mut RecipeDef, shape: &ResolvedShape) -> usize {
    let name = new_step_name(def);
    def.steps.push(default_step(shape, &name));
    def.steps.len() - 1
}

/// Put a copy of step `n` after it; the copy's place.
pub fn copy_step(def: &mut RecipeDef, n: usize) -> Option<usize> {
    let mut copy = def.steps.get(n)?.clone();
    copy.name = format!("{} copy", copy.name);
    def.steps.insert(n + 1, copy);
    Some(n + 1)
}

/// Take step `n` out. A recipe keeps at least one step.
pub fn remove_step(def: &mut RecipeDef, n: usize) -> bool {
    if def.steps.len() < 2 || n >= def.steps.len() {
        return false;
    }
    def.steps.remove(n);
    true
}

/// Move step `n` one place left (`-1`) or right (`1`); its new place.
pub fn move_step(def: &mut RecipeDef, n: usize, by: isize) -> Option<usize> {
    let to = n.checked_add_signed(by)?;
    if n >= def.steps.len() || to >= def.steps.len() {
        return None;
    }
    def.steps.swap(n, to);
    Some(to)
}

/// A draft of one recipe.
#[derive(Clone, Debug)]
pub struct RecipeDraft {
    /// The name it is saved under: its file's name.
    pub name: String,
    /// The saved recipe's name; `None` for one not yet saved.
    pub original: Option<String>,
    content: RecipeDef,
    /// The file as opened, fitted to the shape: in the shape's order, so
    /// a file written in another order is not a change.
    opened: RecipeDef,
    undo: Vec<RecipeDef>,
    redo: Vec<RecipeDef>,
    /// What changed in the shape since the recipe was saved.
    pub notice: Notice,
    /// The cell last put into focus, for Ask and the step buttons.
    pub selected: Option<Place>,
    /// Counts the changes, so a check is made once per change.
    pub generation: u64,
}

impl RecipeDraft {
    /// A draft of recipe `name` as saved (`original`), or of a new one,
    /// fitted to `shape`.
    pub fn open(
        name: &str,
        original: Option<String>,
        def: &RecipeDef,
        shape: &ResolvedShape,
    ) -> Self {
        let (content, notice) = fit(def, shape);
        RecipeDraft {
            name: name.to_owned(),
            original,
            opened: content.clone(),
            content,
            undo: Vec::new(),
            redo: Vec::new(),
            notice,
            selected: None,
            generation: 0,
        }
    }

    pub fn content(&self) -> &RecipeDef {
        &self.content
    }

    /// Something differs from the file as opened, the shape changed since
    /// it was saved, or it was never saved.
    pub fn changed(&self) -> bool {
        self.original.is_none() || self.content != self.opened || !self.notice.is_empty()
    }

    /// Make an edit; it can be undone. An edit that changes nothing is not
    /// kept.
    pub fn edit<T>(&mut self, change: impl FnOnce(&mut RecipeDef) -> T) -> T {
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

    /// The selected step, if the selection is in one.
    pub fn selected_step(&self) -> Option<usize> {
        self.selected.as_ref()?.step
    }

    /// A selection past the last step is dropped.
    fn keep_selection(&mut self) {
        if self
            .selected_step()
            .is_some_and(|n| n >= self.content.steps.len())
        {
            self.selected = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vc_config::{ParamKind, ParamScope, ResolvedParam};

    fn param(name: &str, scope: ParamScope, kind: ParamKind, default: f64) -> ResolvedParam {
        ResolvedParam {
            name: name.into(),
            title: Some(name.to_uppercase()),
            scope,
            kind,
            limits: Some((0.0, 100.0)),
            default,
            range: Some((0.0, 100.0)),
            narrowed_by: Vec::new(),
            bindings: Vec::new(),
        }
    }

    fn shape() -> ResolvedShape {
        let mode = ParamKind::Choice {
            options: vec![
                ("forward".into(), Some("Forward".into())),
                ("load".into(), None),
            ],
        };
        let flow = ParamKind::Float {
            unit: Some("sccm".into()),
        };
        ResolvedShape {
            max_steps: 4,
            params: vec![
                param("mode", ParamScope::Run, mode, 0.0),
                param("time", ParamScope::Step, ParamKind::Time, 5.0),
                param("flow", ParamScope::Step, flow, 50.0),
            ],
        }
    }

    fn place(step: Option<usize>, param: &str) -> Place {
        Place {
            step,
            param: param.into(),
        }
    }

    #[test]
    fn a_new_recipe_is_every_default_and_one_step() {
        let def = new_recipe("chamber.process", &shape());
        assert_eq!(
            def.run,
            [("mode".into(), RecipeCell::Name("forward".into()))]
        );
        assert_eq!(def.steps.len(), 1);
        assert_eq!(def.steps[0].name, "Step 1");
        assert_eq!(def.steps[0].cell("flow"), Some(&RecipeCell::Number(50.0)));
        assert_eq!(def.steps[0].cell("time"), Some(&RecipeCell::Number(5.0)));
        let (fitted, notice) = fit(&def, &shape());
        assert_eq!(fitted, def);
        assert!(notice.is_empty());
    }

    #[test]
    fn fit_fills_a_new_row_drops_an_old_one_and_says_so() {
        let mut def = new_recipe("chamber.process", &shape());
        // Saved before `flow` was in the shape, with `bias` since removed.
        for step in &mut def.steps {
            step.cells.retain(|(p, _)| p != "flow");
            step.cells.push(("bias".into(), RecipeCell::Number(30.0)));
        }
        def.steps.push(def.steps[0].clone());
        let (fitted, notice) = fit(&def, &shape());
        assert_eq!(notice.added, ["flow"]);
        assert_eq!(notice.removed, [("bias".to_owned(), ParamScope::Step)]);
        assert_eq!(
            notice.lines,
            [
                "FLOW was added, set to 50 sccm",
                "bias is no longer part of this behavior and will be removed",
            ]
        );
        for step in &fitted.steps {
            let names: Vec<&str> = step.cells.iter().map(|(p, _)| p.as_str()).collect();
            assert_eq!(names, ["time", "flow"], "in the shape's order");
        }
    }

    #[test]
    fn steps_are_added_copied_removed_and_moved() {
        let shape = shape();
        let mut def = new_recipe("chamber.process", &shape);
        assert_eq!(add_step(&mut def, &shape), 1);
        assert_eq!(def.steps[1].name, "Step 2");
        set_value(&mut def, &place(Some(1), "flow"), RecipeCell::Number(80.0));
        assert_eq!(copy_step(&mut def, 1), Some(2));
        assert_eq!(def.steps[2].name, "Step 2 copy");
        assert_eq!(def.steps[2].cell("flow"), Some(&RecipeCell::Number(80.0)));
        assert_eq!(move_step(&mut def, 2, -1), Some(1));
        assert_eq!(def.steps[1].name, "Step 2 copy");
        assert_eq!(
            move_step(&mut def, 0, -1),
            None,
            "nothing left of the first"
        );
        assert_eq!(move_step(&mut def, 2, 1), None, "nothing right of the last");
        assert!(remove_step(&mut def, 0));
        assert!(remove_step(&mut def, 0));
        assert!(!remove_step(&mut def, 0), "the last step stays");
        assert_eq!(def.steps.len(), 1);
    }

    #[test]
    fn ask_keeps_the_value_as_its_default_and_a_new_value_keeps_the_ask() {
        let mut def = new_recipe("chamber.process", &shape());
        let time = place(Some(0), "time");
        set_ask(&mut def, &time, true);
        assert_eq!(
            cell_at(&def, &time),
            Some(&RecipeCell::Ask(Box::new(RecipeCell::Number(5.0))))
        );
        set_value(&mut def, &time, RecipeCell::Number(7.0));
        assert_eq!(
            cell_at(&def, &time),
            Some(&RecipeCell::Ask(Box::new(RecipeCell::Number(7.0))))
        );
        set_ask(&mut def, &time, false);
        assert_eq!(cell_at(&def, &time), Some(&RecipeCell::Number(7.0)));
    }

    #[test]
    fn undo_and_redo_and_what_counts_as_changed() {
        let shape = shape();
        let def = new_recipe("chamber.process", &shape);
        let mut draft = RecipeDraft::open("etch", Some("etch".into()), &def, &shape);
        assert!(!draft.changed());
        draft.edit(|d| add_step(d, &shape));
        draft.selected = Some(place(Some(1), "flow"));
        assert!(draft.changed());
        draft.edit(|_| ());
        assert_eq!(
            draft.generation, 1,
            "an edit that changes nothing is not kept"
        );
        draft.undo();
        assert!(!draft.changed());
        assert_eq!(draft.selected, None, "the step went with the undo");
        draft.redo();
        assert_eq!(draft.content().steps.len(), 2);
        // A new recipe is a change until it is saved.
        let new = RecipeDraft::open("new_recipe", None, &def, &shape);
        assert!(new.changed());
    }
}
