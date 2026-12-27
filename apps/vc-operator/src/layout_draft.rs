//! A draft of the layout in the Manual tab's edit mode (Goal 14, D154):
//! the layout file as a person changes it, a selection in each system,
//! and undo. Every change is checked by the code a save and startup use
//! (`vc_config::check_layout`): a change that would add a problem is
//! refused with it and nothing is applied. Nothing is clamped or nudged
//! (D113). Nothing here reaches the tool until the draft is saved
//! through the gateway, which checks it again.
//!
//! A system is given by its place in the tool's systems, as the Manual
//! tab's subtabs are; an item by its place in that system's `devices`
//! or `shapes` as written.

use vc_config::{
    Cell, LayoutDef, LayoutPlace, LayoutProblem, LayoutShape, LayoutSystem, Placement,
    ResolvedDevices, ResolvedLayout, Shape, SystemLayout, ValueSide, check_layout,
};

use crate::run_draft::Corner;

/// A thing on a system's canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// A device's place, by its place in the system's `devices`.
    Device(usize),
    /// A shape, by its place in the system's `shapes`.
    Shape(usize),
}

/// What the ribbon's Add group puts on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum New {
    /// Drawn point by point: each click a vertex (D154).
    Line,
    Rect,
    Text,
    /// A device with no place, by its index in the tool's devices.
    Device(usize),
}

/// A new rectangle's size, in cells.
pub const NEW_RECT: Cell = [6, 4];
/// A new text's words, changed in the panel.
pub const NEW_TEXT: &str = "Text";

/// The selection, by what does not change when others are removed: a
/// device's name, a shape's id.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Selected {
    Device(String),
    Shape(u64),
}

/// One state of the draft, for undo.
#[derive(Clone, Debug, PartialEq)]
struct State {
    def: LayoutDef,
    /// Beside each system's `shapes`, by the system's place in `def`.
    ids: Vec<Vec<u64>>,
    /// By the system's place in the tool.
    selected: Vec<Option<Selected>>,
}

/// A system as drawn in edit mode: its places with a device, and its
/// shapes that can be drawn, each with where it is in the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub layout: SystemLayout,
    /// Beside `layout.devices`: the place in the system's `devices`.
    pub places: Vec<usize>,
    /// Beside `layout.shapes`: the place in the system's `shapes`.
    pub shapes: Vec<usize>,
}

/// The layout in edit mode.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutDraft {
    /// What the layout is checked against.
    devices: ResolvedDevices,
    /// As it was when the draft was opened, to tell whether it changed.
    original: LayoutDef,
    now: State,
    undo: Vec<State>,
    redo: Vec<State>,
    next_id: u64,
}

impl LayoutDraft {
    /// A draft of `def`, the layout file as written, or of the drawing
    /// `drawn` where it has no system: a tool with no file, or a system
    /// the file leaves out, is edited from its plain grid.
    pub fn open(
        def: Option<&LayoutDef>,
        drawn: &ResolvedLayout,
        devices: &ResolvedDevices,
    ) -> Self {
        let mut def = def.cloned().unwrap_or_default();
        for (k, system) in devices.systems.iter().enumerate() {
            if def.systems.iter().any(|(n, _)| *n == system.name) {
                continue;
            }
            let Some(plain) = drawn.systems.get(k) else {
                continue;
            };
            def.systems
                .push((system.name.clone(), written(plain, devices)));
        }
        let mut next_id = 0;
        let ids = def
            .systems
            .iter()
            .map(|(_, s)| {
                let ids: Vec<u64> = (next_id..next_id + s.shapes.len() as u64).collect();
                next_id += s.shapes.len() as u64;
                ids
            })
            .collect();
        LayoutDraft {
            original: def.clone(),
            now: State {
                def,
                ids,
                selected: vec![None; devices.systems.len()],
            },
            devices: devices.clone(),
            undo: Vec::new(),
            redo: Vec::new(),
            next_id,
        }
    }

    /// The layout as it is now, for a save.
    pub fn def(&self) -> &LayoutDef {
        &self.now.def
    }

    /// The draft differs from the layout it was opened from.
    pub fn changed(&self) -> bool {
        self.now.def != self.original
    }

    /// The tool's devices, which the layout places.
    pub fn devices(&self) -> &ResolvedDevices {
        &self.devices
    }

    /// Every problem the layout has: what a save refuses.
    pub fn problems(&self) -> Vec<LayoutProblem> {
        check_layout(&self.now.def, &self.devices).1
    }

    /// System `s` as written.
    pub fn system(&self, s: usize) -> Option<&LayoutSystem> {
        let k = self.in_def(s)?;
        self.now.def.systems.get(k).map(|(_, system)| system)
    }

    /// System `s`'s place in the file.
    fn in_def(&self, s: usize) -> Option<usize> {
        let name = &self.devices.systems.get(s)?.name;
        self.now.def.systems.iter().position(|(n, _)| n == name)
    }

    /// The device `name` of system `s`, by its index in the tool.
    pub fn device(&self, s: usize, name: &str) -> Option<usize> {
        self.devices
            .systems
            .get(s)?
            .devices
            .iter()
            .copied()
            .find(|k| self.devices.devices[*k].name == name)
    }

    /// The devices of system `s` with no place, by their index in the
    /// tool: what the Device menu lists. Not a problem, as at startup.
    pub fn unplaced(&self, s: usize) -> Vec<usize> {
        let Some(system) = self.devices.systems.get(s) else {
            return Vec::new();
        };
        let placed = self.system(s).map(|l| l.devices.as_slice()).unwrap_or(&[]);
        system
            .devices
            .iter()
            .copied()
            .filter(|k| {
                !placed
                    .iter()
                    .any(|p| p.name == self.devices.devices[*k].name)
            })
            .collect()
    }

    /// The devices with no place in every system.
    pub fn unplaced_count(&self) -> usize {
        (0..self.devices.systems.len())
            .map(|s| self.unplaced(s).len())
            .sum()
    }

    /// System `s` as edit mode draws it. A place whose device the system
    /// does not have, and a shape that cannot be drawn, are left out; a
    /// device with no place is in the Device menu, not on the canvas.
    pub fn drawn(&self, s: usize) -> Option<Drawn> {
        let system = self.system(s)?;
        let mut out = Drawn {
            layout: SystemLayout {
                grid: [system.grid[0].max(1), system.grid[1].max(1)],
                devices: Vec::new(),
                shapes: Vec::new(),
            },
            places: Vec::new(),
            shapes: Vec::new(),
        };
        for (n, place) in system.devices.iter().enumerate() {
            if let Some(device) = self.device(s, &place.name) {
                out.layout.devices.push(Placement {
                    device,
                    at: place.at,
                    rotate: place.rotate,
                    value: place.value,
                    size: place.size,
                });
                out.places.push(n);
            }
        }
        for (n, shape) in system.shapes.iter().enumerate() {
            if let Some(shape) = drawable(shape) {
                out.layout.shapes.push(shape);
                out.shapes.push(n);
            }
        }
        Some(out)
    }

    /// What is selected in system `s`.
    pub fn selected(&self, s: usize) -> Option<Item> {
        let k = self.in_def(s)?;
        let system = &self.now.def.systems[k].1;
        match self.now.selected.get(s)?.as_ref()? {
            Selected::Device(name) => system
                .devices
                .iter()
                .position(|p| p.name == *name)
                .map(Item::Device),
            Selected::Shape(id) => self.now.ids[k]
                .iter()
                .position(|i| i == id)
                .map(Item::Shape),
        }
    }

    /// Select `item` in system `s`, or nothing. Not an undo step.
    pub fn select(&mut self, s: usize, item: Option<Item>) {
        let chosen = item.and_then(|item| self.selecting(s, item));
        if let Some(slot) = self.now.selected.get_mut(s) {
            *slot = chosen;
        }
    }

    fn selecting(&self, s: usize, item: Item) -> Option<Selected> {
        let k = self.in_def(s)?;
        match item {
            Item::Device(n) => Some(Selected::Device(
                self.now.def.systems[k].1.devices.get(n)?.name.clone(),
            )),
            Item::Shape(n) => self.now.ids[k].get(n).copied().map(Selected::Shape),
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Back one change. A selection stays on its thing while it exists.
    pub fn undo(&mut self) {
        if let Some(mut before) = self.undo.pop() {
            before.selected = self.now.selected.clone();
            self.redo.push(std::mem::replace(&mut self.now, before));
        }
    }

    pub fn redo(&mut self) {
        if let Some(mut after) = self.redo.pop() {
            after.selected = self.now.selected.clone();
            self.undo.push(std::mem::replace(&mut self.now, after));
        }
    }

    /// System `s` with `change` made, if it adds no problem: the problem
    /// it would add, said of its thing, is the reason it is refused.
    fn tried(
        &self,
        s: usize,
        change: impl FnOnce(&mut LayoutSystem, &mut Vec<u64>, &mut u64) -> Result<(), String>,
    ) -> Result<(State, u64), String> {
        let k = self.in_def(s).ok_or("no such system")?;
        let mut next = self.now.clone();
        let mut next_id = self.next_id;
        let (_, system) = &mut next.def.systems[k];
        change(system, &mut next.ids[k], &mut next_id)?;
        let before: Vec<String> = self.problems().iter().map(ToString::to_string).collect();
        let after = check_layout(&next.def, &self.devices).1;
        if let Some(added) = after.iter().find(|p| !before.contains(&p.to_string())) {
            return Err(said(added));
        }
        Ok((next, next_id))
    }

    /// One change to system `s`, made only if it adds no problem: an
    /// undo step.
    fn change(
        &mut self,
        s: usize,
        change: impl FnOnce(&mut LayoutSystem, &mut Vec<u64>, &mut u64) -> Result<(), String>,
    ) -> Result<(), String> {
        let (next, next_id) = self.tried(s, change)?;
        self.next_id = next_id;
        if next.def == self.now.def {
            self.now.selected = next.selected;
            return Ok(());
        }
        self.undo.push(std::mem::replace(&mut self.now, next));
        self.redo.clear();
        Ok(())
    }

    /// Why `item` may not move by `dx`, `dy` cells, or `None`: for the
    /// outline while dragging, before anything is applied.
    pub fn move_problem(&self, s: usize, item: Item, dx: i32, dy: i32) -> Option<String> {
        self.tried(s, |system, _, _| shift_item(system, item, dx, dy))
            .err()
    }

    /// Move `item` by `dx`, `dy` cells: a drag, or an arrow key.
    pub fn move_by(&mut self, s: usize, item: Item, dx: i32, dy: i32) -> Result<(), String> {
        self.change(s, |system, _, _| shift_item(system, item, dx, dy))
    }

    /// Where rectangle `n` would be with `corner` moved to grid point
    /// `to`, the opposite corner staying: `None` when the corner is not
    /// beyond the opposite one.
    pub fn resized(
        &self,
        s: usize,
        n: usize,
        corner: Corner,
        to: [i32; 2],
    ) -> Option<(Cell, Cell)> {
        let shape = self.system(s)?.shapes.get(n)?;
        let (from, end) = (shape.from?, shape.to?);
        let size = [end[0].checked_sub(from[0])?, end[1].checked_sub(from[1])?];
        let fixed = corner.opposite().of(from, size);
        let crossed = match corner {
            Corner::TopLeft => to[0] >= fixed[0] || to[1] >= fixed[1],
            Corner::TopRight => to[0] <= fixed[0] || to[1] >= fixed[1],
            Corner::BottomLeft => to[0] >= fixed[0] || to[1] <= fixed[1],
            Corner::BottomRight => to[0] <= fixed[0] || to[1] <= fixed[1],
        };
        if crossed {
            return None;
        }
        let cell = |v: i32| u16::try_from(v).ok();
        let a = [cell(fixed[0].min(to[0]))?, cell(fixed[1].min(to[1]))?];
        let b = [cell(fixed[0].max(to[0]))?, cell(fixed[1].max(to[1]))?];
        Some((a, b))
    }

    /// Why rectangle `n` may not be from `from` to `to`, or `None`.
    pub fn rect_problem(&self, s: usize, n: usize, from: Cell, to: Cell) -> Option<String> {
        self.tried(s, |system, _, _| set_rect(system, n, from, to))
            .err()
    }

    /// Put rectangle `n` from `from` to `to`: a corner anchor dragged.
    pub fn set_rect(&mut self, s: usize, n: usize, from: Cell, to: Cell) -> Result<(), String> {
        self.change(s, |system, _, _| set_rect(system, n, from, to))
    }

    /// Turn device place `n` a quarter turn clockwise, its size with it.
    pub fn rotate(&mut self, s: usize, n: usize) -> Result<(), String> {
        self.change(s, |system, _, _| {
            let place = system.devices.get_mut(n).ok_or("only a device turns")?;
            place.rotate = (place.rotate / 90 * 90 + 90) % 360;
            place.size = place.size.map(|[w, h]| [h, w]);
            Ok(())
        })
    }

    /// Remove `item`: a shape is gone, and a device has no place, so it is
    /// in the Device menu again.
    pub fn delete(&mut self, s: usize, item: Item) -> Result<(), String> {
        self.change(s, |system, ids, _| {
            match item {
                Item::Device(n) if n < system.devices.len() => {
                    system.devices.remove(n);
                }
                Item::Shape(n) if n < system.shapes.len() => {
                    system.shapes.remove(n);
                    ids.remove(n);
                }
                _ => return Err("nothing to delete".to_owned()),
            }
            Ok(())
        })
    }

    /// A copy of shape `n`, on the nearest place it may be, selected. A
    /// device has one place, so it has no copy.
    pub fn duplicate(&mut self, s: usize, n: usize) -> Result<usize, String> {
        let shape = self
            .system(s)
            .and_then(|l| l.shapes.get(n))
            .cloned()
            .ok_or("a device has one place, so it has no copy")?;
        let grid = self.system(s).map_or([0, 0], |l| l.grid);
        let reach = i32::from(grid[0].max(grid[1])).max(1);
        for ring in 1..=reach {
            for (dx, dy) in ring_offsets(ring) {
                let Ok(copy) = shifted(&shape, dx, dy) else {
                    continue;
                };
                if self.add_problem(s, &copy).is_none() {
                    return self.add_shape(s, copy);
                }
            }
        }
        Err("there is no free place for a copy".to_owned())
    }

    fn add_problem(&self, s: usize, shape: &LayoutShape) -> Option<String> {
        self.tried(s, |system, ids, next_id| {
            system.shapes.push(shape.clone());
            ids.push(*next_id);
            Ok(())
        })
        .err()
    }

    /// Add `shape` to system `s` at the end, and select it.
    pub fn add_shape(&mut self, s: usize, shape: LayoutShape) -> Result<usize, String> {
        let mut added = 0;
        self.change(s, |system, ids, next_id| {
            system.shapes.push(shape);
            ids.push(*next_id);
            *next_id += 1;
            added = system.shapes.len() - 1;
            Ok(())
        })?;
        self.select(s, Some(Item::Shape(added)));
        Ok(added)
    }

    /// What `new` would be at grid point `at`, as written.
    fn written_new(&self, new: New, at: Cell) -> Result<Written, String> {
        match new {
            New::Line => Err("a line is drawn point by point".to_owned()),
            New::Rect => {
                let to = [
                    at[0].checked_add(NEW_RECT[0]).ok_or("outside the grid")?,
                    at[1].checked_add(NEW_RECT[1]).ok_or("outside the grid")?,
                ];
                Ok(Written::Shape(LayoutShape {
                    kind: "rect".to_owned(),
                    from: Some(at),
                    to: Some(to),
                    ..LayoutShape::default()
                }))
            }
            New::Text => Ok(Written::Shape(LayoutShape {
                kind: "text".to_owned(),
                at: Some(at),
                label: Some(NEW_TEXT.to_owned()),
                ..LayoutShape::default()
            })),
            New::Device(k) => {
                let device = self.devices.devices.get(k).ok_or("no such device")?;
                Ok(Written::Place(LayoutPlace {
                    name: device.name.clone(),
                    at,
                    rotate: 0,
                    value: ValueSide::default(),
                    size: None,
                    note: None,
                }))
            }
        }
    }

    /// Why `new` may not go at grid point `at`, or `None`: for the
    /// outline that follows the pointer while it is armed.
    pub fn new_problem(&self, s: usize, new: New, at: Cell) -> Option<String> {
        let written = match self.written_new(new, at) {
            Ok(w) => w,
            Err(e) => return Some(e),
        };
        self.tried(s, |system, ids, next_id| {
            push(system, ids, *next_id, written)?;
            Ok(())
        })
        .err()
    }

    /// Put `new` at grid point `at` and select it.
    pub fn add(&mut self, s: usize, new: New, at: Cell) -> Result<Item, String> {
        let written = self.written_new(new, at)?;
        let mut item = Item::Shape(0);
        self.change(s, |system, ids, next_id| {
            item = push(system, ids, *next_id, written)?;
            *next_id += 1;
            Ok(())
        })?;
        self.select(s, Some(item));
        Ok(item)
    }

    /// Give system `s` a grid of `grid` columns and rows, if nothing is
    /// left outside it.
    pub fn set_grid(&mut self, s: usize, grid: Cell) -> Result<(), String> {
        self.change(s, |system, _, _| {
            system.grid = grid;
            Ok(())
        })
    }

    /// Replace device place `n` with `place`, from the panel.
    pub fn set_place(&mut self, s: usize, n: usize, place: LayoutPlace) -> Result<(), String> {
        self.change(s, |system, _, _| {
            let slot = system.devices.get_mut(n).ok_or("no such device")?;
            *slot = place;
            Ok(())
        })
    }

    /// Why a vertex may not go at grid point `at`, or `None`: for the
    /// outline while a line is drawn. Off the top or left of the grid is
    /// outside it, as the check says of the right and the bottom.
    pub fn point_problem(&self, s: usize, at: [i32; 2]) -> Option<String> {
        let cell = |v: i32| u16::try_from(v).ok();
        let Some(at) = cell(at[0]).zip(cell(at[1])).map(|(x, y)| [x, y]) else {
            return Some("outside the grid".to_owned());
        };
        self.add_problem(s, &line(vec![at, at]))
    }

    /// Add a line through `points`, drawn, and select it. A line needs
    /// two vertices.
    pub fn add_line(&mut self, s: usize, points: Vec<Cell>) -> Result<usize, String> {
        if points.len() < 2 {
            return Err("a line needs two vertices".to_owned());
        }
        self.add_shape(s, line(points))
    }

    /// Line `n`'s vertices.
    pub fn points(&self, s: usize, n: usize) -> Option<&[Cell]> {
        let shape = self.system(s)?.shapes.get(n)?;
        (shape.kind == "line").then_some(shape.points.as_deref()?)
    }

    /// Line `n` with `edit` made to its vertices.
    fn with_points(
        system: &mut LayoutSystem,
        n: usize,
        edit: impl FnOnce(&mut Vec<Cell>) -> Result<(), String>,
    ) -> Result<(), String> {
        let shape = system
            .shapes
            .get_mut(n)
            .filter(|s| s.kind == "line")
            .ok_or("only a line has vertices")?;
        let points = shape.points.get_or_insert_with(Vec::new);
        edit(points)
    }

    fn vertex_set(k: usize, to: [i32; 2]) -> impl FnOnce(&mut Vec<Cell>) -> Result<(), String> {
        move |points| {
            let at = shift([0, 0], to[0], to[1])?;
            *points.get_mut(k).ok_or("no such vertex")? = at;
            Ok(())
        }
    }

    fn vertex_inserted(
        k: usize,
        to: [i32; 2],
    ) -> impl FnOnce(&mut Vec<Cell>) -> Result<(), String> {
        move |points| {
            let at = shift([0, 0], to[0], to[1])?;
            if k == 0 || k > points.len() {
                return Err("a vertex goes between two others".to_owned());
            }
            points.insert(k, at);
            Ok(())
        }
    }

    /// Why vertex `k` of line `n` may not go to grid point `to`, or `None`.
    pub fn vertex_problem(&self, s: usize, n: usize, k: usize, to: [i32; 2]) -> Option<String> {
        self.tried(s, |system, _, _| {
            Self::with_points(system, n, Self::vertex_set(k, to))
        })
        .err()
    }

    /// Move vertex `k` of line `n` to grid point `to`: nothing pulls it
    /// level with a neighbour; the guide only shows it.
    pub fn move_vertex(
        &mut self,
        s: usize,
        n: usize,
        k: usize,
        to: [i32; 2],
    ) -> Result<(), String> {
        self.change(s, |system, _, _| {
            Self::with_points(system, n, Self::vertex_set(k, to))
        })
    }

    /// Why a new vertex may not go at grid point `to` as vertex `k` of
    /// line `n`, or `None`.
    pub fn insert_problem(&self, s: usize, n: usize, k: usize, to: [i32; 2]) -> Option<String> {
        self.tried(s, |system, _, _| {
            Self::with_points(system, n, Self::vertex_inserted(k, to))
        })
        .err()
    }

    /// A new vertex `k` of line `n` at grid point `to`, between vertices
    /// `k - 1` and `k`: a middle handle dragged.
    pub fn insert_vertex(
        &mut self,
        s: usize,
        n: usize,
        k: usize,
        to: [i32; 2],
    ) -> Result<(), String> {
        self.change(s, |system, _, _| {
            Self::with_points(system, n, Self::vertex_inserted(k, to))
        })
    }

    /// Remove vertex `k` of line `n`; a line left with one is removed.
    pub fn delete_vertex(&mut self, s: usize, n: usize, k: usize) -> Result<(), String> {
        self.change(s, |system, ids, _| {
            let mut gone = false;
            Self::with_points(system, n, |points| {
                if k >= points.len() {
                    return Err("no such vertex".to_owned());
                }
                points.remove(k);
                gone = points.len() < 2;
                Ok(())
            })?;
            if gone {
                system.shapes.remove(n);
                ids.remove(n);
            }
            Ok(())
        })
    }

    /// A vertex at the end of line `n`, one cell on from its last along
    /// the last segment's way, or right of it: the panel's Add point.
    pub fn append_vertex(&mut self, s: usize, n: usize) -> Result<(), String> {
        self.change(s, |system, _, _| {
            Self::with_points(system, n, |points| {
                let last = *points.last().ok_or("no vertices")?;
                let before = points.len().checked_sub(2).map(|k| points[k]);
                let (dx, dy) = match before {
                    Some(b) => (
                        (i32::from(last[0]) - i32::from(b[0])).signum(),
                        (i32::from(last[1]) - i32::from(b[1])).signum(),
                    ),
                    None => (1, 0),
                };
                let (dx, dy) = if (dx, dy) == (0, 0) { (1, 0) } else { (dx, dy) };
                points.push(shift(last, dx, dy)?);
                Ok(())
            })
        })
    }

    /// Replace shape `n` with `shape`, from the panel.
    pub fn set_shape(&mut self, s: usize, n: usize, shape: LayoutShape) -> Result<(), String> {
        self.change(s, |system, _, _| {
            let slot = system.shapes.get_mut(n).ok_or("no such shape")?;
            *slot = shape;
            Ok(())
        })
    }
}

/// A line through `points`, as written.
fn line(points: Vec<Cell>) -> LayoutShape {
    LayoutShape {
        kind: "line".to_owned(),
        points: Some(points),
        ..LayoutShape::default()
    }
}

/// Where the next vertex of a line goes, from its last vertex `last`, for
/// the pointer at `at` (in cells, from the grid's corner): the segment is
/// held horizontal or vertical, whichever the pointer is nearer; `free`
/// (Shift or Alt held, D163) lets it go to the nearest grid point at any angle. With no
/// vertex yet, the nearest grid point.
pub fn next_vertex(last: Option<Cell>, at: [f32; 2], free: bool) -> [i32; 2] {
    let near = [at[0].round() as i32, at[1].round() as i32];
    let Some(last) = last else {
        return near;
    };
    if free {
        return near;
    }
    let (dx, dy) = (at[0] - f32::from(last[0]), at[1] - f32::from(last[1]));
    if dx.abs() >= dy.abs() {
        [near[0], i32::from(last[1])]
    } else {
        [i32::from(last[0]), near[1]]
    }
}

/// A new thing as written.
enum Written {
    Place(LayoutPlace),
    Shape(LayoutShape),
}

fn push(
    system: &mut LayoutSystem,
    ids: &mut Vec<u64>,
    id: u64,
    written: Written,
) -> Result<Item, String> {
    Ok(match written {
        Written::Place(place) => {
            if system.devices.iter().any(|p| p.name == place.name) {
                return Err(format!("device `{}` has a place already", place.name));
            }
            system.devices.push(place);
            Item::Device(system.devices.len() - 1)
        }
        Written::Shape(shape) => {
            system.shapes.push(shape);
            ids.push(id);
            Item::Shape(system.shapes.len() - 1)
        }
    })
}

/// A problem said of its thing, without its system: the panel and the
/// ribbon are in the system already.
pub fn said(problem: &LayoutProblem) -> String {
    match (problem.item, &problem.name) {
        (Some(vc_config::LayoutItem::Device(_)), Some(name)) => {
            format!("device `{name}`: {}", problem.text)
        }
        (Some(vc_config::LayoutItem::Shape(n)), _) => format!("shape {}: {}", n + 1, problem.text),
        _ => problem.text.clone(),
    }
}

/// Each offset `ring` cells out, the nearest walk first.
fn ring_offsets(ring: i32) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    for dy in -ring..=ring {
        for dx in -ring..=ring {
            if dx.abs().max(dy.abs()) == ring {
                out.push((dx, dy));
            }
        }
    }
    out.sort_by_key(|(dx, dy)| (dx.abs() + dy.abs(), -dy, -dx));
    out
}

/// `cell` moved by `dx`, `dy`; off the top or left of the grid is an
/// error, as the right and bottom are for the check.
fn shift(cell: Cell, dx: i32, dy: i32) -> Result<Cell, String> {
    let x = u16::try_from(i32::from(cell[0]) + dx);
    let y = u16::try_from(i32::from(cell[1]) + dy);
    match (x, y) {
        (Ok(x), Ok(y)) => Ok([x, y]),
        _ => Err("outside the grid".to_owned()),
    }
}

fn shifted(shape: &LayoutShape, dx: i32, dy: i32) -> Result<LayoutShape, String> {
    let move_one = |c: Option<Cell>| c.map(|c| shift(c, dx, dy)).transpose();
    Ok(LayoutShape {
        from: move_one(shape.from)?,
        to: move_one(shape.to)?,
        at: move_one(shape.at)?,
        points: shape
            .points
            .as_ref()
            .map(|ps| {
                ps.iter()
                    .map(|p| shift(*p, dx, dy))
                    .collect::<Result<_, _>>()
            })
            .transpose()?,
        ..shape.clone()
    })
}

fn shift_item(system: &mut LayoutSystem, item: Item, dx: i32, dy: i32) -> Result<(), String> {
    match item {
        Item::Device(n) => {
            let place = system.devices.get_mut(n).ok_or("no such device")?;
            place.at = shift(place.at, dx, dy)?;
        }
        Item::Shape(n) => {
            let shape = system.shapes.get_mut(n).ok_or("no such shape")?;
            *shape = shifted(shape, dx, dy)?;
        }
    }
    Ok(())
}

fn set_rect(system: &mut LayoutSystem, n: usize, from: Cell, to: Cell) -> Result<(), String> {
    let shape = system
        .shapes
        .get_mut(n)
        .filter(|s| s.kind == "rect")
        .ok_or("only a rectangle has corners")?;
    shape.from = Some(from);
    shape.to = Some(to);
    Ok(())
}

/// A shape as drawn, leniently: what a save would refuse is shown by the
/// problem count, and a shape with too little to draw is left out.
fn drawable(shape: &LayoutShape) -> Option<Shape> {
    match shape.kind.as_str() {
        "rect" => Some(Shape::Rect {
            from: shape.from?,
            to: shape.to?,
            label: shape.label.clone(),
        }),
        "line" => Some(Shape::Line {
            points: shape.points.clone()?,
        }),
        "text" => Some(Shape::Text {
            at: shape.at?,
            label: shape.label.clone().unwrap_or_default(),
        }),
        _ => None,
    }
}

/// A drawn system as written: a plain grid, opened for editing.
fn written(drawn: &SystemLayout, devices: &ResolvedDevices) -> LayoutSystem {
    LayoutSystem {
        grid: drawn.grid,
        devices: drawn
            .devices
            .iter()
            .filter_map(|p| {
                Some(LayoutPlace {
                    name: devices.devices.get(p.device)?.name.clone(),
                    at: p.at,
                    rotate: p.rotate,
                    value: p.value,
                    size: p.size,
                    note: None,
                })
            })
            .collect(),
        shapes: drawn
            .shapes
            .iter()
            .map(|shape| match shape {
                Shape::Rect { from, to, label } => LayoutShape {
                    kind: "rect".to_owned(),
                    from: Some(*from),
                    to: Some(*to),
                    label: label.clone(),
                    ..LayoutShape::default()
                },
                Shape::Line { points } => LayoutShape {
                    kind: "line".to_owned(),
                    points: Some(points.clone()),
                    ..LayoutShape::default()
                },
                Shape::Text { at, label } => LayoutShape {
                    kind: "text".to_owned(),
                    at: Some(*at),
                    label: Some(label.clone()),
                    ..LayoutShape::default()
                },
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vc_config::{Catalogue, DEMO_BUS, DEMO_DEVICES, DEMO_LAYOUT, resolve, resolve_devices};

    fn devices() -> ResolvedDevices {
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap()
    }

    /// The demo tool's layout, opened.
    fn demo() -> LayoutDraft {
        let devices = devices();
        let def = vc_config::parse_layout(DEMO_LAYOUT).unwrap();
        let drawn = check_layout(&def, &devices).0;
        LayoutDraft::open(Some(&def), &drawn, &devices)
    }

    /// The chamber is the first system.
    const CHAMBER: usize = 0;

    fn place<'a>(draft: &'a LayoutDraft, name: &str) -> (usize, &'a LayoutPlace) {
        let system = draft.system(CHAMBER).unwrap();
        let n = system.devices.iter().position(|p| p.name == name).unwrap();
        (n, &system.devices[n])
    }

    #[test]
    fn opened_it_is_the_file_unchanged_with_no_problems() {
        let draft = demo();
        assert!(!draft.changed());
        assert!(draft.problems().is_empty());
        assert_eq!(draft.def(), &vc_config::parse_layout(DEMO_LAYOUT).unwrap());
        let drawn = draft.drawn(CHAMBER).unwrap();
        assert_eq!(drawn.layout.devices.len(), drawn.places.len());
        assert_eq!(drawn.layout.shapes.len(), 17);
    }

    #[test]
    fn a_tool_with_no_file_is_edited_from_its_plain_grid() {
        let devices = devices();
        let plain = ResolvedLayout::plain(&devices);
        let draft = LayoutDraft::open(None, &plain, &devices);
        assert!(!draft.changed());
        assert_eq!(draft.def().systems.len(), devices.systems.len());
        assert_eq!(check_layout(draft.def(), &devices).0, plain);
        assert_eq!(draft.unplaced_count(), 0);
    }

    #[test]
    fn a_device_moves_by_whole_cells_and_undo_puts_it_back() {
        let mut draft = demo();
        let (n, before) = place(&draft, "v_vent");
        let at = before.at;
        draft.move_by(CHAMBER, Item::Device(n), 2, -1).unwrap();
        assert_eq!(place(&draft, "v_vent").1.at, [at[0] + 2, at[1] - 1]);
        assert!(draft.changed());
        draft.undo();
        assert_eq!(place(&draft, "v_vent").1.at, at);
        assert!(!draft.changed());
        draft.redo();
        assert_eq!(place(&draft, "v_vent").1.at, [at[0] + 2, at[1] - 1]);
    }

    #[test]
    fn a_move_outside_the_grid_or_onto_a_device_is_refused_and_nothing_changes() {
        let mut draft = demo();
        let (n, _) = place(&draft, "v_vent");
        let before = draft.def().clone();
        // Off the left, off the right.
        assert!(
            draft
                .move_problem(CHAMBER, Item::Device(n), -40, 0)
                .is_some()
        );
        let e = draft.move_by(CHAMBER, Item::Device(n), 40, 0).unwrap_err();
        assert!(e.contains("outside the grid"), "{e}");
        // Onto v_ar's cell.
        let (_, v_ar) = place(&draft, "v_ar");
        let (to, from) = (v_ar.at, place(&draft, "v_vent").1.at);
        let e = draft
            .move_by(
                CHAMBER,
                Item::Device(n),
                i32::from(to[0]) - i32::from(from[0]),
                i32::from(to[1]) - i32::from(from[1]),
            )
            .unwrap_err();
        assert!(e.contains("same cell as device `v_ar`"), "{e}");
        assert_eq!(draft.def(), &before);
        assert!(!draft.can_undo());
    }

    #[test]
    fn a_shape_moves_whole() {
        let mut draft = demo();
        // Shape 3 is the argon line.
        draft.move_by(CHAMBER, Item::Shape(2), 1, 1).unwrap();
        let line = &draft.system(CHAMBER).unwrap().shapes[2];
        assert_eq!(
            line.points.as_deref(),
            Some(&[[3, 2], [18, 2], [18, 11]][..])
        );
    }

    #[test]
    fn rotate_turns_a_quarter_and_comes_round() {
        let mut draft = demo();
        let (n, _) = place(&draft, "v_ar");
        for want in [90, 180, 270, 0] {
            draft.rotate(CHAMBER, n).unwrap();
            assert_eq!(place(&draft, "v_ar").1.rotate, want);
        }
    }

    /// What is wide is high once it is turned (D211).
    #[test]
    fn a_size_turns_with_its_device_and_undo_takes_it_back() {
        let mut draft = demo();
        let (n, p) = place(&draft, "tmp");
        let sized = LayoutPlace {
            size: Some([6, 2]),
            ..p.clone()
        };
        draft.set_place(CHAMBER, n, sized).unwrap();
        draft.rotate(CHAMBER, n).unwrap();
        assert_eq!(place(&draft, "tmp").1.size, Some([2, 6]));
        draft.undo();
        assert_eq!(place(&draft, "tmp").1.size, Some([6, 2]));
        let drawn = draft.drawn(CHAMBER).unwrap();
        assert!(drawn.layout.devices.iter().any(|d| d.size == Some([6, 2])));
    }

    #[test]
    fn a_deleted_device_is_unplaced_and_placing_it_again_takes_it_out() {
        let mut draft = demo();
        let (n, _) = place(&draft, "v_ar");
        draft.select(CHAMBER, Some(Item::Device(n)));
        draft.delete(CHAMBER, Item::Device(n)).unwrap();
        assert_eq!(draft.selected(CHAMBER), None, "gone with it");
        let k = draft.device(CHAMBER, "v_ar").unwrap();
        assert_eq!(draft.unplaced(CHAMBER), vec![k]);
        assert!(draft.problems().is_empty(), "no place is not a problem");
        // Onto a taken cell: refused, still unplaced.
        let taken = place(&draft, "mfc_ar").1.at;
        assert!(draft.new_problem(CHAMBER, New::Device(k), taken).is_some());
        assert!(draft.add(CHAMBER, New::Device(k), taken).is_err());
        let item = draft.add(CHAMBER, New::Device(k), [30, 30]).unwrap();
        assert_eq!(draft.selected(CHAMBER), Some(item));
        assert!(draft.unplaced(CHAMBER).is_empty());
        // Undo twice: unplaced, then back where it was.
        draft.undo();
        assert_eq!(draft.unplaced(CHAMBER), vec![k]);
        draft.undo();
        assert!(!draft.changed());
    }

    #[test]
    fn a_rectangle_and_a_text_are_added_where_clicked_and_selected() {
        let mut draft = demo();
        let shapes = draft.system(CHAMBER).unwrap().shapes.len();
        let item = draft.add(CHAMBER, New::Rect, [1, 20]).unwrap();
        assert_eq!(item, Item::Shape(shapes));
        let rect = &draft.system(CHAMBER).unwrap().shapes[shapes];
        assert_eq!((rect.from, rect.to), (Some([1, 20]), Some([7, 24])));
        assert_eq!(draft.selected(CHAMBER), Some(item));
        // A rectangle that would reach past the grid is refused.
        assert!(draft.add(CHAMBER, New::Rect, [30, 30]).is_err());
        draft.add(CHAMBER, New::Text, [30, 30]).unwrap();
        let text = draft.system(CHAMBER).unwrap().shapes.last().unwrap();
        assert_eq!(text.label.as_deref(), Some(NEW_TEXT));
    }

    #[test]
    fn a_duplicate_goes_beside_its_shape() {
        let mut draft = demo();
        let n = draft.duplicate(CHAMBER, 0).unwrap();
        let shapes = &draft.system(CHAMBER).unwrap().shapes;
        assert_eq!(shapes[n].label.as_deref(), Some("Chamber"));
        assert_ne!(shapes[n].from, shapes[0].from);
        assert_eq!(draft.selected(CHAMBER), Some(Item::Shape(n)));
    }

    #[test]
    fn a_corner_resizes_with_the_opposite_staying() {
        let mut draft = demo();
        // The chamber rectangle, [14, 10] to [24, 16].
        let (from, to) = draft
            .resized(CHAMBER, 0, Corner::BottomRight, [26, 18])
            .unwrap();
        assert_eq!((from, to), ([14, 10], [26, 18]));
        draft.set_rect(CHAMBER, 0, from, to).unwrap();
        // Past the opposite corner: no rectangle.
        assert_eq!(draft.resized(CHAMBER, 0, Corner::TopLeft, [30, 20]), None);
        // Outside the grid: refused.
        let e = draft.set_rect(CHAMBER, 0, [14, 10], [40, 18]).unwrap_err();
        assert!(e.contains("outside the grid"), "{e}");
    }

    #[test]
    fn a_grid_that_leaves_something_outside_is_refused() {
        let mut draft = demo();
        let e = draft.set_grid(CHAMBER, [20, 31]).unwrap_err();
        assert!(e.contains("outside the grid"), "{e}");
        assert_eq!(draft.system(CHAMBER).unwrap().grid, [32, 31]);
        draft.set_grid(CHAMBER, [40, 31]).unwrap();
        assert_eq!(draft.system(CHAMBER).unwrap().grid, [40, 31]);
    }

    #[test]
    fn a_note_typed_is_kept_in_the_file() {
        let mut draft = demo();
        let (n, p) = place(&draft, "v_ar");
        let place = LayoutPlace {
            note: Some("The argon valve.".to_owned()),
            ..p.clone()
        };
        draft.set_place(CHAMBER, n, place).unwrap();
        let json = draft.def().to_json();
        assert!(json.contains("The argon valve."));
        assert_eq!(&vc_config::parse_layout(&json).unwrap(), draft.def());
    }

    #[test]
    fn the_selection_is_per_system_and_follows_its_shape() {
        let mut draft = demo();
        draft.select(CHAMBER, Some(Item::Shape(3)));
        draft.select(1, Some(Item::Shape(0)));
        assert_eq!(draft.selected(CHAMBER), Some(Item::Shape(3)));
        // Shape 1 removed: the selected one is now shape 2.
        draft.delete(CHAMBER, Item::Shape(1)).unwrap();
        assert_eq!(draft.selected(CHAMBER), Some(Item::Shape(2)));
        assert_eq!(draft.selected(1), Some(Item::Shape(0)));
    }

    #[test]
    fn a_line_is_held_horizontal_or_vertical_and_free_with_shift() {
        // The first vertex: the nearest grid point.
        assert_eq!(next_vertex(None, [2.4, 3.6], false), [2, 4]);
        let last = Some([2, 4]);
        // Nearer horizontal: the row is kept.
        assert_eq!(next_vertex(last, [9.2, 5.1], false), [9, 4]);
        // Nearer vertical: the column is kept.
        assert_eq!(next_vertex(last, [3.1, 12.7], false), [2, 13]);
        // With Shift: any angle.
        assert_eq!(next_vertex(last, [9.2, 5.1], true), [9, 5]);
    }

    #[test]
    fn a_line_drawn_is_added_selected_and_one_vertex_is_not_a_line() {
        let mut draft = demo();
        let shapes = draft.system(CHAMBER).unwrap().shapes.len();
        assert!(draft.add_line(CHAMBER, vec![[1, 20]]).is_err());
        assert!(draft.point_problem(CHAMBER, [-1, 3]).is_some());
        assert!(draft.point_problem(CHAMBER, [33, 3]).is_some());
        assert!(draft.point_problem(CHAMBER, [32, 31]).is_none());
        let points = vec![[1, 20], [8, 20], [8, 26], [12, 26]];
        let n = draft.add_line(CHAMBER, points.clone()).unwrap();
        assert_eq!(n, shapes);
        assert_eq!(draft.points(CHAMBER, n), Some(&points[..]));
        assert_eq!(draft.selected(CHAMBER), Some(Item::Shape(n)));
        draft.undo();
        assert_eq!(draft.system(CHAMBER).unwrap().shapes.len(), shapes);
    }

    #[test]
    fn a_vertex_is_moved_added_and_removed_and_each_undone() {
        let mut draft = demo();
        // The argon line, shape 3: [2, 1], [17, 1], [17, 10].
        let n = 2;
        draft.move_vertex(CHAMBER, n, 1, [18, 1]).unwrap();
        assert_eq!(
            draft.points(CHAMBER, n),
            Some(&[[2, 1], [18, 1], [17, 10]][..])
        );
        // Off the grid: put back, with why.
        assert!(draft.vertex_problem(CHAMBER, n, 1, [40, 1]).is_some());
        assert!(draft.move_vertex(CHAMBER, n, 1, [-1, 1]).is_err());
        // A middle handle: a new vertex between the first two.
        draft.insert_vertex(CHAMBER, n, 1, [9, 1]).unwrap();
        assert_eq!(draft.points(CHAMBER, n).unwrap().len(), 4);
        draft.delete_vertex(CHAMBER, n, 1).unwrap();
        assert_eq!(
            draft.points(CHAMBER, n),
            Some(&[[2, 1], [18, 1], [17, 10]][..])
        );
        draft.append_vertex(CHAMBER, n).unwrap();
        // One cell on along the last segment, which runs down and left.
        assert_eq!(draft.points(CHAMBER, n).unwrap()[3], [16, 11]);
        for _ in 0..4 {
            draft.undo();
        }
        assert_eq!(
            draft.points(CHAMBER, n),
            Some(&[[2, 1], [17, 1], [17, 10]][..])
        );
        assert!(!draft.changed());
    }

    #[test]
    fn a_line_left_with_one_vertex_is_removed() {
        let mut draft = demo();
        // The oxygen line, shape 5: two vertices.
        let shapes = draft.system(CHAMBER).unwrap().shapes.len();
        draft.delete_vertex(CHAMBER, 4, 0).unwrap();
        assert_eq!(draft.system(CHAMBER).unwrap().shapes.len(), shapes - 1);
        draft.undo();
        assert_eq!(draft.points(CHAMBER, 4), Some(&[[2, 5], [17, 5]][..]));
    }

    #[test]
    fn a_line_dragged_whole_off_the_grid_is_put_back() {
        let mut draft = demo();
        assert!(draft.move_by(CHAMBER, Item::Shape(2), -3, 0).is_err());
        assert!(!draft.changed());
    }
}
