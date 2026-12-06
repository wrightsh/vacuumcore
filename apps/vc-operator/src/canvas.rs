//! The dot grid the Manual and Run tabs draw on: grid cells mapped onto
//! the screen, fitted to the space with a margin.

use eframe::egui::{self, Pos2, Rect, Vec2};
use vc_config::Cell;
use vc_theme::Theme;

/// Empty cells kept around the drawing, in total on each axis.
pub const MARGIN_CELLS: f32 = 2.0;

/// Maps grid cells onto the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub origin: Pos2,
    /// One cell's side, in points.
    pub cell: f32,
}

impl Grid {
    /// `grid` (`[columns, rows]`) fitted into `rect`, centred, each cell
    /// at least `smallest` points.
    pub fn fit(rect: Rect, grid: Cell, smallest: f32) -> Self {
        let (columns, rows) = (f32::from(grid[0]), f32::from(grid[1]));
        let cell = (rect.width() / (columns + MARGIN_CELLS))
            .min(rect.height() / (rows + MARGIN_CELLS))
            .max(smallest)
            .max(1.0);
        let drawing = Vec2::new(columns, rows) * cell;
        let origin = if drawing.x <= rect.width() && drawing.y <= rect.height() {
            rect.center() - drawing / 2.0
        } else {
            // Larger than the space: from its top left, a margin in.
            rect.min + Vec2::splat(cell * MARGIN_CELLS / 2.0)
        };
        Grid { origin, cell }
    }

    /// The space `grid` needs with its margin at a cell of `cell` points.
    pub fn needs(grid: Cell, cell: f32) -> Vec2 {
        Vec2::new(
            f32::from(grid[0]) + MARGIN_CELLS,
            f32::from(grid[1]) + MARGIN_CELLS,
        ) * cell
    }

    /// The corner of cell `cell` (its top left).
    pub fn at(self, cell: Cell) -> Pos2 {
        self.origin + Vec2::new(f32::from(cell[0]), f32::from(cell[1])) * self.cell
    }

    /// The grid point nearest `pos`, which may be off the grid.
    pub fn nearest(self, pos: Pos2) -> [i32; 2] {
        let d = (pos - self.origin) / self.cell;
        [d.x.round() as i32, d.y.round() as i32]
    }

    /// The rectangle of `size` cells from `at`.
    pub fn rect(self, at: Cell, size: Cell) -> Rect {
        Rect::from_min_size(
            self.at(at),
            Vec2::new(f32::from(size[0]), f32::from(size[1])) * self.cell,
        )
    }
}

/// A dot at each corner of the grid's cells.
pub fn paint_dots(painter: &egui::Painter, grid: Grid, size: Cell, theme: &Theme) {
    for x in 0..=size[0] {
        for y in 0..=size[1] {
            painter.circle_filled(
                grid.at([x, y]),
                theme.size.border_width,
                theme.color.viewport.grid,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_is_fitted_and_centred_with_its_margin() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 300.0));
        let grid = Grid::fit(rect, [48, 27], 1.0);
        assert_eq!(grid.cell, 10.0, "300 / (27 + 2)");
        assert_eq!(grid.at([24, 0]).x, 250.0, "centred across");
        assert_eq!(grid.rect([2, 3], [4, 1]).size(), Vec2::new(40.0, 10.0));
    }

    #[test]
    fn below_the_smallest_cell_the_grid_keeps_its_size_from_the_top_left() {
        let rect = Rect::from_min_size(Pos2::new(5.0, 5.0), Vec2::new(500.0, 300.0));
        let grid = Grid::fit(rect, [48, 27], 24.0);
        assert_eq!(grid.cell, 24.0);
        assert_eq!(grid.origin, Pos2::new(29.0, 29.0));
        assert_eq!(Grid::needs([48, 27], 24.0), Vec2::new(1200.0, 696.0));
    }
}
