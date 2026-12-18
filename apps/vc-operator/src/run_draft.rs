//! A draft of the run screen in edit mode (Goal 10, D113): the screen as
//! a person changes it, one selected object, and undo. Every change is
//! checked by the placement check a save uses
//! (`RunScreen::place_problem`): a place or size that is not allowed is
//! refused with the reason and nothing is applied. Nothing is clamped or
//! nudged. Nothing here reaches the tool until the draft is saved through
//! the gateway, which checks it again.

use vc_config::{AskedPlace, Cell, ObjectKind, RunObject, RunScreen};

/// A corner of an object, by its anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];

    /// The grid point of this corner of an object at `at` of `size`.
    pub fn of(self, at: Cell, size: Cell) -> [i32; 2] {
        let (x, y) = (i32::from(at[0]), i32::from(at[1]));
        let (r, b) = (x + i32::from(size[0]), y + i32::from(size[1]));
        match self {
            Corner::TopLeft => [x, y],
            Corner::TopRight => [r, y],
            Corner::BottomLeft => [x, b],
            Corner::BottomRight => [r, b],
        }
    }

    /// The corner across from it, which stays where it is.
    pub(crate) fn opposite(self) -> Corner {
        match self {
            Corner::TopLeft => Corner::BottomRight,
            Corner::TopRight => Corner::BottomLeft,
            Corner::BottomLeft => Corner::TopRight,
            Corner::BottomRight => Corner::TopLeft,
        }
    }
}

/// One state of the draft, for undo: the screen, each object's id, and
/// the selection by id, so it follows its object and is dropped with it.
#[derive(Clone, Debug, PartialEq)]
struct State {
    screen: RunScreen,
    /// Beside `screen.objects`.
    ids: Vec<u64>,
    selected: Option<u64>,
}

/// The run screen in edit mode.
#[derive(Clone, Debug, PartialEq)]
pub struct RunDraft {
    /// As saved when the draft was opened, to tell whether it changed.
    original: RunScreen,
    now: State,
    undo: Vec<State>,
    redo: Vec<State>,
    next_id: u64,
}

impl RunDraft {
    pub fn open(screen: RunScreen) -> Self {
        let ids: Vec<u64> = (0..screen.objects.len() as u64).collect();
        let next_id = ids.len() as u64;
        RunDraft {
            original: screen.clone(),
            now: State {
                screen,
                ids,
                selected: None,
            },
            undo: Vec::new(),
            redo: Vec::new(),
            next_id,
        }
    }

    pub fn screen(&self) -> &RunScreen {
        &self.now.screen
    }

    /// The draft differs from the screen it was opened from.
    pub fn changed(&self) -> bool {
        self.now.screen != self.original
    }

    /// The selected object's place in the screen's list.
    pub fn selected(&self) -> Option<usize> {
        let id = self.now.selected?;
        self.now.ids.iter().position(|i| *i == id)
    }

    /// Select object `n`, or nothing. Not an undo step.
    pub fn select(&mut self, n: Option<usize>) {
        self.now.selected = n.and_then(|n| self.now.ids.get(n).copied());
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Back one change. The selection stays on its object while the
    /// object exists, and is dropped when it does not.
    pub fn undo(&mut self) {
        if let Some(mut before) = self.undo.pop() {
            before.selected = self.now.selected.filter(|id| before.ids.contains(id));
            self.redo.push(std::mem::replace(&mut self.now, before));
        }
    }

    pub fn redo(&mut self) {
        if let Some(mut after) = self.redo.pop() {
            after.selected = self.now.selected.filter(|id| after.ids.contains(id));
            self.undo.push(std::mem::replace(&mut self.now, after));
        }
    }

    /// One change, made only if `change` allows it: an undo step.
    fn change(
        &mut self,
        change: impl FnOnce(&mut State, &mut u64) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = self.now.clone();
        change(&mut next, &mut self.next_id)?;
        if next.screen == self.now.screen && next.ids == self.now.ids {
            self.now.selected = next.selected;
            return Ok(());
        }
        self.undo.push(std::mem::replace(&mut self.now, next));
        self.redo.clear();
        Ok(())
    }

    /// Why object `n` may not be at `at` with `size`, or `None`: for an
    /// outline while dragging, before anything is applied.
    pub fn place_problem(&self, n: usize, at: Cell, size: Cell) -> Option<String> {
        let object = self.now.screen.objects.get(n)?;
        self.now
            .screen
            .place_problem(Some(n), &object.kind, at, size)
    }

    /// Put object `n` at `at` and `size`, if it may be there.
    pub fn place(&mut self, n: usize, at: Cell, size: Cell) -> Result<(), String> {
        if let Some(problem) = self.place_problem(n, at, size) {
            return Err(problem);
        }
        self.change(|state, _| {
            let object = state
                .screen
                .objects
                .get_mut(n)
                .ok_or_else(|| "no such object".to_owned())?;
            object.at = at;
            object.size = size;
            Ok(())
        })
    }

    /// Where object `n` would be with its `corner` moved to grid point
    /// `to`, the opposite corner staying: `None` when the corner is not
    /// beyond the opposite one, so the object would have no cells.
    pub fn resized(&self, n: usize, corner: Corner, to: [i32; 2]) -> Option<(Cell, Cell)> {
        let object = self.now.screen.objects.get(n)?;
        let fixed = corner.opposite().of(object.at, object.size);
        let (x0, x1) = (fixed[0].min(to[0]), fixed[0].max(to[0]));
        let (y0, y1) = (fixed[1].min(to[1]), fixed[1].max(to[1]));
        // The corner stays on its own side: dragged past the opposite
        // corner, the object would turn inside out.
        let crossed = match corner {
            Corner::TopLeft => to[0] >= fixed[0] || to[1] >= fixed[1],
            Corner::TopRight => to[0] <= fixed[0] || to[1] >= fixed[1],
            Corner::BottomLeft => to[0] >= fixed[0] || to[1] <= fixed[1],
            Corner::BottomRight => to[0] <= fixed[0] || to[1] <= fixed[1],
        };
        if crossed || x0 < 0 || y0 < 0 {
            return None;
        }
        let cell = |v: i32| u16::try_from(v).ok();
        Some(([cell(x0)?, cell(y0)?], [cell(x1 - x0)?, cell(y1 - y0)?]))
    }

    /// Move object `n` by `dx`, `dy` cells (the arrow keys).
    pub fn nudge(&mut self, n: usize, dx: i32, dy: i32) -> Result<(), String> {
        let object = self.object(n)?;
        let at = offset(object.at, dx, dy).ok_or_else(|| outside(self.screen()))?;
        self.place(n, at, object.size)
    }

    /// Grow or shrink object `n` by `dw`, `dh` cells from its bottom
    /// right (Shift and the arrow keys).
    pub fn grow(&mut self, n: usize, dw: i32, dh: i32) -> Result<(), String> {
        let object = self.object(n)?;
        let size = offset(object.size, dw, dh).ok_or_else(|| {
            let min = object.kind.minimum();
            format!(
                "smaller than a {}'s {} × {} cells",
                object.kind.object_type().title(),
                min[0],
                min[1]
            )
        })?;
        self.place(n, object.at, size)
    }

    /// Give object `n` the settings `kind` (the panel, D113). Settings
    /// that need more room than the object has (a table's new row, asked
    /// values on the object) grow it downward and to the right to the
    /// least they need, if the cells are free; otherwise nothing changes
    /// and the reason is given. Nothing is placed anywhere else.
    pub fn set_kind(&mut self, n: usize, kind: ObjectKind) -> Result<(), String> {
        let object = self.object(n)?;
        // A recipe button's table goes under its button: two more rows,
        // for the table and its heading (D111); and back without it.
        let rows: i32 = match (object.kind.asked(), kind.asked(), &kind) {
            (
                Some(AskedPlace::Prompt),
                Some(AskedPlace::Table),
                ObjectKind::RecipeButton { .. },
            ) => 2,
            (
                Some(AskedPlace::Table),
                Some(AskedPlace::Prompt),
                ObjectKind::RecipeButton { .. },
            ) => -2,
            _ => 0,
        };
        let height = u16::try_from((i32::from(object.size[1]) + rows).max(1)).unwrap_or(u16::MAX);
        let min = kind.minimum();
        let size = [object.size[0].max(min[0]), height.max(min[1])];
        if let Some(problem) = self
            .now
            .screen
            .place_problem(Some(n), &kind, object.at, size)
        {
            return Err(if size == object.size {
                problem
            } else {
                format!("needs {} × {} cells: {problem}", size[0], size[1])
            });
        }
        self.change(|state, _| {
            let o = state
                .screen
                .objects
                .get_mut(n)
                .ok_or_else(|| "no such object".to_owned())?;
            o.kind = kind;
            o.size = size;
            Ok(())
        })
    }

    /// Make the grid `grid` (`[columns, rows]`), if every object is still
    /// on it.
    pub fn set_grid(&mut self, grid: Cell) -> Result<(), String> {
        let screen = RunScreen {
            grid,
            objects: self.now.screen.objects.clone(),
        };
        if let Some(problem) = screen.placement_problems().into_iter().next() {
            return Err(problem.to_string());
        }
        self.change(|state, _| {
            state.screen.grid = grid;
            Ok(())
        })
    }

    /// Remove object `n`. The selection goes with it.
    pub fn delete(&mut self, n: usize) -> Result<(), String> {
        self.change(|state, _| {
            if n >= state.screen.objects.len() {
                return Err("no such object".to_owned());
            }
            state.screen.objects.remove(n);
            let id = state.ids.remove(n);
            if state.selected == Some(id) {
                state.selected = None;
            }
            Ok(())
        })
    }

    /// Add `object` where it is, selected, if it may be there.
    pub fn add(&mut self, object: RunObject) -> Result<usize, String> {
        if let Some(problem) =
            self.now
                .screen
                .place_problem(None, &object.kind, object.at, object.size)
        {
            return Err(problem);
        }
        self.change(|state, next_id| {
            state.screen.objects.push(object);
            state.ids.push(*next_id);
            state.selected = Some(*next_id);
            *next_id += 1;
            Ok(())
        })?;
        Ok(self.now.screen.objects.len() - 1)
    }

    /// A copy of object `n` in the free space nearest to it, selected
    /// (Ctrl+D).
    pub fn duplicate(&mut self, n: usize) -> Result<usize, String> {
        let object = self.object(n)?;
        let at = self
            .nearest_free(&object)
            .ok_or_else(|| "there is no free space for a copy".to_owned())?;
        self.add(RunObject { at, ..object })
    }

    /// The free place for `object`'s size nearest its own, ring by ring
    /// outward; its own place is taken by itself.
    fn nearest_free(&self, object: &RunObject) -> Option<Cell> {
        let grid = self.now.screen.grid;
        let reach = i32::from(grid[0].max(grid[1]));
        for ring in 1..=reach {
            let mut best: Option<(i32, Cell)> = None;
            for dy in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs().max(dy.abs()) != ring {
                        continue;
                    }
                    let Some(at) = offset(object.at, dx, dy) else {
                        continue;
                    };
                    let free = self
                        .now
                        .screen
                        .place_problem(None, &object.kind, at, object.size)
                        .is_none();
                    // Of a ring, the place by the fewest cells' walk.
                    let walk = dx.abs() + dy.abs();
                    if free && best.is_none_or(|(w, _)| walk < w) {
                        best = Some((walk, at));
                    }
                }
            }
            if let Some((_, at)) = best {
                return Some(at);
            }
        }
        None
    }

    fn object(&self, n: usize) -> Result<RunObject, String> {
        self.now
            .screen
            .objects
            .get(n)
            .cloned()
            .ok_or_else(|| "no such object".to_owned())
    }
}

/// `cell` moved by `dx`, `dy`; `None` past the top or the left.
fn offset(cell: Cell, dx: i32, dy: i32) -> Option<Cell> {
    let x = u16::try_from(i32::from(cell[0]) + dx).ok()?;
    let y = u16::try_from(i32::from(cell[1]) + dy).ok()?;
    Some([x, y])
}

fn outside(screen: &RunScreen) -> String {
    format!(
        "outside the grid of {} × {} cells",
        screen.grid[0], screen.grid[1]
    )
}

#[cfg(test)]
mod tests {
    use vc_config::{ButtonDef, ObjectKind, parse_run_screen};

    use super::*;

    /// Two buttons on a 20 × 10 grid: A at (2, 2) 4 × 2, B at (10, 2).
    fn draft() -> RunDraft {
        let screen = parse_run_screen(
            r#"{ "grid": [20, 10], "objects": [
              { "type": "button", "at": [2, 2], "size": [4, 2], "behavior": "tool.a" },
              { "type": "button", "at": [10, 2], "size": [4, 2], "behavior": "tool.b" } ] }"#,
        )
        .unwrap();
        RunDraft::open(screen)
    }

    fn place(d: &RunDraft, n: usize) -> (Cell, Cell) {
        let o = &d.screen().objects[n];
        (o.at, o.size)
    }

    #[test]
    fn an_object_is_moved_by_whole_cells_and_not_onto_another() {
        let mut d = draft();
        d.place(0, [3, 5], [4, 2]).unwrap();
        assert_eq!(place(&d, 0), ([3, 5], [4, 2]));
        assert!(d.changed());
        assert_eq!(
            d.place(0, [8, 2], [4, 2]),
            Err("overlaps object 2 (button)".into())
        );
        assert_eq!(place(&d, 0), ([3, 5], [4, 2]), "nothing applied");
        assert_eq!(
            d.place(0, [17, 5], [4, 2]),
            Err("outside the grid of 20 × 10 cells".into())
        );
        assert_eq!(
            d.nudge(0, -4, 0),
            Err("outside the grid of 20 × 10 cells".into())
        );
        d.nudge(0, 1, -1).unwrap();
        assert_eq!(place(&d, 0), ([4, 4], [4, 2]));
    }

    #[test]
    fn each_corner_resizes_and_the_opposite_one_stays() {
        let d = draft();
        // A: (2, 2) to (6, 4).
        assert_eq!(
            d.resized(0, Corner::BottomRight, [8, 6]),
            Some(([2, 2], [6, 4]))
        );
        assert_eq!(
            d.resized(0, Corner::TopLeft, [0, 1]),
            Some(([0, 1], [6, 3]))
        );
        assert_eq!(
            d.resized(0, Corner::TopRight, [7, 0]),
            Some(([2, 0], [5, 4]))
        );
        assert_eq!(
            d.resized(0, Corner::BottomLeft, [1, 5]),
            Some(([1, 2], [5, 3]))
        );
        // Past the opposite corner: no object.
        assert_eq!(d.resized(0, Corner::BottomRight, [2, 6]), None);
        assert_eq!(d.resized(0, Corner::TopLeft, [6, 1]), None);
        assert_eq!(d.resized(0, Corner::TopLeft, [-1, 1]), None);
    }

    #[test]
    fn a_size_below_the_minimum_is_refused() {
        let mut d = draft();
        assert_eq!(
            d.place(0, [2, 2], [2, 2]),
            Err("smaller than a button's 3 × 2 cells".into())
        );
        // Two cells tall, for Retry above Abort (Goal 11).
        assert_eq!(d.grow(0, -1, 0), Ok(()), "4 × 2 to 3 × 2 is the minimum");
        assert_eq!(
            d.grow(0, -1, 0),
            Err("smaller than a button's 3 × 2 cells".into())
        );
        assert_eq!(
            d.grow(0, 0, -1),
            Err("smaller than a button's 3 × 2 cells".into())
        );
        assert_eq!(place(&d, 0), ([2, 2], [3, 2]));
        // Growing into B.
        assert_eq!(d.grow(0, 6, 0), Err("overlaps object 2 (button)".into()));
    }

    #[test]
    fn undo_and_redo_keep_the_selection_while_its_object_exists() {
        let mut d = draft();
        d.select(Some(1));
        d.nudge(1, 0, 3).unwrap();
        d.delete(0).unwrap();
        // B is now first in the list, and still selected.
        assert_eq!(d.selected(), Some(0));
        d.undo();
        assert_eq!(d.screen().objects.len(), 2);
        assert_eq!(d.selected(), Some(1), "follows B, not its place");
        d.undo();
        assert_eq!(place(&d, 1), ([10, 2], [4, 2]));
        assert!(!d.changed());
        assert!(!d.can_undo());
        d.redo();
        d.redo();
        assert_eq!(d.screen().objects.len(), 1);
        // Deleting the selected object drops the selection; undo does not
        // bring it back.
        d.select(Some(0));
        d.delete(0).unwrap();
        assert_eq!(d.selected(), None);
        d.undo();
        assert_eq!(d.selected(), None);
        // A refused change is no undo step and keeps the redo.
        d.undo();
        let redo = d.can_redo();
        assert!(d.place(0, [18, 9], [4, 2]).is_err());
        assert_eq!(d.can_redo(), redo);
    }

    #[test]
    fn a_copy_goes_in_the_nearest_free_space_selected() {
        let mut d = draft();
        let n = d.duplicate(0).unwrap();
        assert_eq!(n, 2);
        assert_eq!(d.selected(), Some(2));
        let (at, size) = place(&d, 2);
        assert_eq!(size, [4, 2]);
        // Next to A: one ring out, as few cells away as it can be.
        assert!(
            d.screen()
                .place_problem(Some(2), &d.screen().objects[2].kind, at, size)
                .is_none()
        );
        let away = (i32::from(at[0]) - 2).abs() + (i32::from(at[1]) - 2).abs();
        assert!(away <= 3, "{at:?} is near (2, 2)");
        d.undo();
        assert_eq!(d.screen().objects.len(), 2);
        // No room: refused.
        let mut full = RunDraft::open(RunScreen {
            grid: [4, 2],
            objects: vec![RunObject {
                at: [0, 0],
                size: [4, 2],
                kind: ObjectKind::Button(ButtonDef {
                    behavior: "tool.a".into(),
                    text: None,
                    confirm: false,
                    confirm_abort: false,
                    confirm_retry: false,
                }),
            }],
        });
        assert_eq!(
            full.duplicate(0),
            Err("there is no free space for a copy".into())
        );
    }

    #[test]
    fn settings_that_need_room_grow_the_object_where_the_cells_are_free() {
        let mut d = draft();
        let table = |rows: usize| ObjectKind::Variables {
            rows: (0..rows)
                .map(|r| vc_config::VariableRow {
                    name: format!("row {r}"),
                    setpoint: None,
                    readback: Some("chamber.g_chamber.pressure".into()),
                })
                .collect(),
        };
        d.place(1, [14, 2], [4, 2]).unwrap();
        // A as a table of one row: 9 wide, so it grows right.
        d.set_kind(0, table(1)).unwrap();
        assert_eq!(place(&d, 0), ([2, 2], [9, 2]));
        // Two more rows: down to 4 rows of cells.
        d.set_kind(0, table(3)).unwrap();
        assert_eq!(place(&d, 0), ([2, 2], [9, 4]));
        // Twelve: past the bottom of the grid; nothing changes.
        assert_eq!(
            d.set_kind(0, table(12)),
            Err("needs 9 × 13 cells: outside the grid of 20 × 10 cells".into())
        );
        assert_eq!(place(&d, 0), ([2, 2], [9, 4]));
        // B grown into A's way is refused too.
        let mut d = draft();
        d.place(0, [2, 2], [8, 2]).unwrap();
        d.place(1, [10, 2], [4, 2]).unwrap();
        assert_eq!(
            d.set_kind(0, table(1)),
            Err("needs 9 × 2 cells: overlaps object 2 (button)".into())
        );
    }

    #[test]
    fn the_grid_changes_only_while_every_object_stays_on_it() {
        let mut d = draft();
        d.set_grid([30, 12]).unwrap();
        assert_eq!(d.screen().grid, [30, 12]);
        assert_eq!(
            d.set_grid([12, 12]),
            Err("object 2 (button): outside the grid of 12 × 12 cells".into())
        );
        d.undo();
        assert_eq!(d.screen().grid, [20, 10]);
    }

    #[test]
    fn selecting_is_not_a_change() {
        let mut d = draft();
        d.select(Some(0));
        assert!(!d.can_undo());
        assert!(!d.changed());
        d.select(None);
        assert_eq!(d.selected(), None);
    }
}
