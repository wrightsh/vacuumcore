//! Where each part of the plant is drawn (D218): by fixed rules from the
//! simulator's description, so that one tool always gives one picture.
//!
//! A place is a column and a row of equal tiles. Down the middle of a
//! chamber's block is the way its gas leaves: the chamber, its throttle and
//! gate valves, its pump, the foreline. Gas comes in from the left; the vent
//! and RF are on the right.

use vc_sim::{End, FaultKind, Part, PartKind, PlantDescription, Seat};

/// The columns of a chamber's block.
const MFC: usize = 0;
const GAS_VALVE: usize = 1;
const GAS_LINE: usize = 2;
/// The chamber takes two columns: the pump is under the first, and the
/// roughing valve under the second.
const CHAMBER: usize = 3;
const ROUGH: usize = 4;
const RIGHT: usize = 5;
const FAR_RIGHT: usize = 6;
pub const COLUMNS: usize = 7;

/// What a heading and the space between two blocks take, in rows.
const HEADING: f32 = 0.3;
const BLOCK_GAP: f32 = 0.35;
/// Between a box and the tile beside it, and the tile under it: the middle of
/// what is seen there is this far from the line between the two places, since
/// a box is larger than a tile.
const BESIDE: f32 = 0.02;
const UNDER_BOX: f32 = 0.02;

/// A place in tiles from the top left.
pub type Place = [f32; 2];

/// One part, drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    /// Its place in [`PlantDescription::parts`].
    pub part: usize,
    pub at: Place,
    /// How many columns it takes.
    pub columns: f32,
}

/// Something that is no part, drawn: a name in a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// The foreline of the chamber that is this part.
    Foreline(usize),
    /// The pump behind it.
    RoughingPump(usize),
}

impl Mark {
    /// The chamber it is behind, by its place in the description.
    pub fn chamber(self) -> usize {
        match self {
            Mark::Foreline(n) | Mark::RoughingPump(n) => n,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Mark::Foreline(_) => "foreline",
            Mark::RoughingPump(_) => "roughing pump",
        }
    }

    /// Whether a chamber's fault of `kind` is this one's: the simulator keeps
    /// both under the chamber's name.
    pub fn has(self, kind: FaultKind) -> bool {
        matches!(self, Mark::RoughingPump(_)) && kind == FaultKind::PumpOff
    }
}

/// When a line between two tiles carries something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// While this part's first true value is above 0: a power.
    Above0(usize),
    /// While gas takes this one of [`PlantDescription::paths`].
    Gas(usize),
}

/// A line from one place to another, both in tiles; it bends once at most.
#[derive(Clone, Debug, PartialEq)]
pub struct Pipe {
    pub from: Place,
    pub to: Place,
    pub flow: Flow,
    /// Drawn the way its gas path goes, not against it.
    pub with_flow: bool,
    /// Where it is seen, between two tiles: for an arrow each.
    pub arrows: Vec<Place>,
}

/// How much a gas path carries, written at a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Label {
    pub path: usize,
    pub at: Place,
    /// The line goes across, not down.
    pub across: bool,
}

/// A box around several tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub at: Place,
    pub size: [f32; 2],
}

/// The whole picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub frames: Vec<Frame>,
    pub pipes: Vec<Pipe>,
    pub labels: Vec<Label>,
    pub tiles: Vec<Tile>,
    pub marks: Vec<(Mark, Place)>,
    pub headings: Vec<(&'static str, Place)>,
    /// Columns and rows.
    pub size: [f32; 2],
}

impl Plan {
    /// The picture of the parts that are `shown`, by their places in the
    /// description. What belongs to a part is shown with it.
    pub fn new(plant: &PlantDescription, shown: &[bool]) -> Self {
        let mut plan = Plan::default();
        let mut y = 0.0;
        let chambers = plant.parts.iter().enumerate();
        for (n, _) in chambers.filter(|(n, p)| shown[*n] && p.kind == PartKind::Chamber) {
            y = plan.chamber(plant, n, y) + BLOCK_GAP;
        }
        y = plan.others(plant, shown, y);
        // Nothing is left of the first tile, whatever the tool lacks.
        let left = plan.tiles.iter().map(|t| t.at[0]);
        let left = left.fold(f32::INFINITY, f32::min);
        if left.is_finite() && left > 0.0 {
            plan.shift(left);
        }
        let tiles = plan.tiles.iter().map(|t| t.at[0] + t.columns);
        let marks = plan.marks.iter().map(|(_, at)| at[0] + 1.0);
        plan.size = [tiles.chain(marks).fold(0.0, f32::max), y];
        plan
    }

    fn shift(&mut self, left: f32) {
        let tiles = self.tiles.iter_mut().map(|t| &mut t.at);
        let marks = self.marks.iter_mut().map(|(_, at)| at);
        let headings = self.headings.iter_mut().map(|(_, at)| at);
        let frames = self.frames.iter_mut().map(|f| &mut f.at);
        let pipes = self.pipes.iter_mut();
        let pipes = pipes.flat_map(|p| [&mut p.from, &mut p.to].into_iter().chain(&mut p.arrows));
        let labels = self.labels.iter_mut().map(|l| &mut l.at);
        for at in tiles
            .chain(marks)
            .chain(headings)
            .chain(frames)
            .chain(pipes)
            .chain(labels)
        {
            at[0] -= left;
        }
    }

    fn tile(&mut self, part: usize, column: usize, row: f32) {
        self.tiles.push(Tile {
            part,
            at: [column as f32, row],
            columns: 1.0,
        });
    }

    fn pipe(&mut self, from: Place, to: Place, flow: Flow) {
        self.pipes.push(Pipe {
            from,
            to,
            flow,
            with_flow: true,
            arrows: Vec::new(),
        });
    }

    /// A line that gas path `path` takes, if there is one; `ahead` when it is
    /// drawn the way the path goes. Its arrows are at `arrows`, and how much
    /// it carries is written at the first when it is `told`.
    fn gas(
        &mut self,
        [from, to]: [Place; 2],
        path: Option<usize>,
        ahead: bool,
        arrows: &[Place],
        told: bool,
    ) {
        let Some(path) = path else {
            return;
        };
        self.pipes.push(Pipe {
            from,
            to,
            flow: Flow::Gas(path),
            with_flow: ahead,
            arrows: arrows.to_vec(),
        });
        let first = arrows.first().filter(|_| told);
        self.labels.extend(first.map(|at| Label {
            path,
            at: *at,
            across: from[1] == to[1],
        }));
    }

    /// The block of the chamber that is part `n`, from row `top`; the row
    /// after it.
    fn chamber(&mut self, plant: &PlantDescription, n: usize, top: f32) -> f32 {
        let of = |owner: usize, seat: Seat| seated(plant, owner, seat);
        let first = |owner: usize, seat: Seat| of(owner, seat).next();
        // The path through a part of chamber `n`; two chambers can share one.
        let path = |part: usize| {
            let here = |end: End| match end {
                End::Chamber(m) | End::Foreline(m) => m == n,
                End::CryoPump(m) => root(plant, m) == n,
                _ => false,
            };
            let mut paths = plant.paths.iter();
            paths.position(|p| p.through.contains(&part) && (here(p.from) || here(p.to)))
        };
        let edge = CHAMBER as f32;
        let right_edge = RIGHT as f32;

        // Gas, from the left, a row for each line.
        let mut rows = 1.0_f32;
        for (row, line) in of(n, Seat::GasLine).enumerate() {
            let y = top + row as f32;
            let middle = y + 0.5;
            self.tile(line, GAS_LINE, y);
            let (path, at) = (path(line), [edge - BESIDE, middle]);
            let ends = [[edge - 0.5, middle], [edge, middle]];
            self.gas(ends, path, true, &[at], true);
            if let Some(valve) = first(line, Seat::GasValve) {
                self.tile(valve, GAS_VALVE, y);
                let from = GAS_VALVE as f32 + 0.5;
                let ends = [[from, middle], [from + 1.0, middle]];
                self.gas(ends, path, true, &[[from + 0.5, middle]], false);
            }
            if let Some(mfc) = first(line, Seat::Mfc) {
                self.tile(mfc, MFC, y);
                let from = MFC as f32 + 0.5;
                let ends = [[from, middle], [from + 1.0, middle]];
                self.gas(ends, path, true, &[[from + 0.5, middle]], false);
            }
            rows = rows.max(row as f32 + 1.0);
        }

        // The vent and RF, on the right.
        let mut y = top;
        for vent in of(n, Seat::Vent) {
            self.tile(vent, RIGHT, y);
            let middle = y + 0.5;
            let ends = [[right_edge, middle], [right_edge + 0.5, middle]];
            let at = [right_edge + BESIDE, middle];
            self.gas(ends, path(vent), false, &[at], true);
            y += 1.0;
        }
        for generator in of(n, Seat::Generator) {
            let middle = y + 0.5;
            let power = Flow::Above0(generator);
            if let Some(tuner) = first(generator, Seat::Match) {
                self.tile(tuner, RIGHT, y);
                self.tile(generator, FAR_RIGHT, y);
                let to = [FAR_RIGHT as f32 + 0.5, middle];
                self.pipe([right_edge, middle], to, power);
                let mut capacitors = of(tuner, Seat::Capacitor).peekable();
                if capacitors.peek().is_some() {
                    y += 1.0;
                }
                for (column, capacitor) in capacitors.enumerate() {
                    self.tile(capacitor, RIGHT + column, y);
                }
            } else {
                self.tile(generator, RIGHT, y);
                self.pipe([right_edge, middle], [right_edge + 0.5, middle], power);
            }
            y += 1.0;
        }
        rows = rows.max(y - top);

        // The chamber: its own line, then what is on it and in it.
        self.tiles.push(Tile {
            part: n,
            at: [edge, top],
            columns: 2.0,
        });
        let inside: Vec<usize> = of(n, Seat::Gauge).chain(of(n, Seat::Plasma)).collect();
        for (k, part) in inside.iter().enumerate() {
            let row = 1 + k / 2;
            self.tile(*part, CHAMBER + k % 2, top + row as f32);
        }
        rows = rows.max(1.0 + inside.len().div_ceil(2) as f32);
        self.frames.push(Frame {
            at: [edge, top],
            size: [2.0, rows],
        });

        // Down to the pump.
        let below = top + rows;
        let down = edge + 0.5;
        let mut y = below;
        let gate = first(n, Seat::Gate);
        for part in first(n, Seat::Throttle).into_iter().chain(gate) {
            self.tile(part, CHAMBER, y);
            y += 1.0;
        }
        let pump = first(n, Seat::Pump);
        if let Some(pump) = pump {
            self.tile(pump, CHAMBER, y);
            // At each space from the chamber's box down.
            let spaces = (0..).map(|k| below + k as f32);
            let mut arrows: Vec<Place> = spaces
                .take_while(|at| *at <= y)
                .map(|at| [down, at])
                .collect();
            arrows[0][1] += UNDER_BOX;
            let ends = [[down, below], [down, y + 0.5]];
            self.gas(ends, path(gate.unwrap_or(pump)), true, &arrows, true);
            // A cryo pump has a room inside, with a gauge on it.
            let mut left = edge;
            for gauge in of(pump, Seat::Gauge) {
                left -= 1.0;
                self.tile(gauge, left as usize, y);
            }
            if left < edge {
                self.frames.push(Frame {
                    at: [left, y],
                    size: [edge + 1.0 - left, 1.0],
                });
            }
            for purge in of(pump, Seat::Purge) {
                self.tile(purge, left as usize - 1, y);
                let middle = y + 0.5;
                let ends = [[left - 0.5, middle], [left, middle]];
                self.gas(ends, path(purge), true, &[[left - BESIDE, middle]], true);
            }
            y += 1.0;
        }
        let after = first(n, Seat::Fore).or_else(|| first(pump?, Seat::Regen));
        let mut foreline = y;
        if let Some(valve) = after {
            self.tile(valve, CHAMBER, y);
            foreline = y + 1.0;
            let into = [down, foreline - UNDER_BOX];
            let ends = [[down, y], [down, foreline]];
            // Behind a turbo it is the path that is told above.
            let told = path(valve) != gate.and_then(path);
            self.gas(ends, path(valve), true, &[into, [down, y]], told);
        }

        // And past it, through the roughing valve, to the foreline.
        if let Some(rough) = first(n, Seat::Rough) {
            self.tile(rough, ROUGH, below);
            foreline = foreline.max(below + 1.0);
            let down = ROUGH as f32 + 0.5;
            let first = [down, below + UNDER_BOX];
            let into = [down, foreline - UNDER_BOX];
            let ends = [[down, below], [down, foreline]];
            self.gas(ends, path(rough), true, &[first, into], true);
        }
        self.frames.push(Frame {
            at: [edge, foreline],
            size: [2.0, 1.0],
        });
        self.marks.push((Mark::Foreline(n), [edge, foreline]));
        for gauge in of(n, Seat::ForelineGauge) {
            self.tile(gauge, ROUGH, foreline);
        }
        let middle = foreline + 0.5;
        let pump_at = [right_edge, foreline];
        self.marks.push((Mark::RoughingPump(n), pump_at));
        let ends = [[right_edge, middle], [right_edge + 0.5, middle]];
        let is_pump = |p: &vc_sim::Path| matches!(p.to, End::RoughingPump(m, _) if m == n);
        let out = plant.paths.iter().position(is_pump);
        let at = [right_edge + BESIDE, middle];
        self.gas(ends, out, true, &[at], true);
        foreline + 1.0
    }

    /// What belongs to no chamber, and what a chamber's block has not taken,
    /// by kind, from row `top`. So a part is never left out.
    fn others(&mut self, plant: &PlantDescription, shown: &[bool], top: f32) -> f32 {
        let taken: Vec<usize> = self.tiles.iter().map(|t| t.part).collect();
        let parts = plant.parts.iter().enumerate();
        let left: Vec<(usize, &Part)> = parts
            .filter(|(n, _)| shown[*n] && !taken.contains(n))
            .collect();
        let first = self.tiles.iter().map(|t| t.at[0]);
        let first = first.fold(f32::INFINITY, f32::min);
        let start = if first.is_finite() { first as usize } else { 0 };
        let mut kinds: Vec<PartKind> = Vec::new();
        for (_, part) in &left {
            if !kinds.contains(&part.kind) {
                kinds.push(part.kind);
            }
        }
        // Kinds stand side by side while there is room for them.
        let (mut y, mut column) = (top, start);
        for kind in kinds {
            let parts: Vec<usize> = left
                .iter()
                .filter(|(_, p)| p.kind == kind)
                .map(|(n, _)| *n)
                .collect();
            if column > start && column + parts.len() > COLUMNS {
                y += HEADING + 1.0;
                column = start;
            }
            self.headings.push((kind.title(), [column as f32, y]));
            for part in parts {
                if column == COLUMNS {
                    y += 1.0;
                    column = start;
                }
                self.tile(part, column, y + HEADING);
                column += 1;
            }
        }
        if left.is_empty() {
            // The last gap was for nothing.
            return (top - BLOCK_GAP).max(0.0);
        }
        y + HEADING + 1.0
    }
}

/// The part that part `n` belongs to in the end: its chamber, or itself.
pub fn root(plant: &PlantDescription, n: usize) -> usize {
    let mut at = n;
    // It ends: a part belongs to one of another kind, and none to itself.
    while let Some((owner, _)) = plant.parts[at].belongs_to {
        at = owner;
    }
    at
}

/// The parts that are `seat` to part `owner`, in order.
pub fn seated(
    plant: &PlantDescription,
    owner: usize,
    seat: Seat,
) -> impl Iterator<Item = usize> + '_ {
    let parts = plant.parts.iter().enumerate();
    parts
        .filter(move |(_, p)| p.belongs_to == Some((owner, seat)))
        .map(|(n, _)| n)
}
