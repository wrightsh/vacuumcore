//! Where the picture is looked at: dragged to move it, scrolled to zoom.

use egui::{CursorIcon, Rect, Response, Ui, Vec2};

/// How far the picture zooms out and in, as the Behaviors canvas does.
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 2.0;
/// How much one point of scrolling zooms, as on the Datalog chart.
const SCROLL_ZOOM: f32 = 0.002;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    /// From the canvas's top left to the picture's, in points.
    pub offset: Vec2,
    pub zoom: f32,
    /// All of the picture, however small, until it is moved or zoomed.
    pub fit: bool,
}

impl View {
    pub const FIT: View = View {
        offset: Vec2::ZERO,
        zoom: 1.0,
        fit: true,
    };
    pub const FULL_SIZE: View = View {
        fit: false,
        ..View::FIT
    };

    /// Follow the pointer on `canvas`, on which a picture is drawn that is
    /// `whole` at a zoom of 1. `keep` of it stays in sight.
    pub fn follow(&mut self, ui: &Ui, canvas: &Response, whole: Vec2, keep: f32) {
        let room = canvas.rect.size();
        if self.fit {
            let share = room / whole.max(Vec2::splat(f32::EPSILON));
            self.zoom = share.min_elem().clamp(f32::EPSILON, 1.0);
            self.offset = Vec2::ZERO;
        }
        if canvas.dragged() {
            self.offset += canvas.drag_delta();
            self.fit = false;
            ui.set_cursor_icon(CursorIcon::Grabbing);
        }
        // Over a tile too, which lies on the canvas.
        if canvas.contains_pointer() {
            let (scroll, pinch, pointer) = ui.input(|i| {
                (
                    i.smooth_scroll_delta().y,
                    i.zoom_delta(),
                    i.pointer.hover_pos(),
                )
            });
            let by = (scroll * SCROLL_ZOOM).exp() * pinch;
            if let Some(pointer) = pointer.filter(|_| by != 1.0) {
                // A picture that fits may be smaller than the least zoom.
                let least = self.zoom.min(MIN_ZOOM);
                let zoom = (self.zoom * by).clamp(least, MAX_ZOOM);
                // What is under the pointer stays there.
                let at = pointer - canvas.rect.min;
                self.offset = at - (at - self.offset) * (zoom / self.zoom);
                self.zoom = zoom;
                self.fit = false;
            }
        }
        let least = Vec2::splat(keep) - whole * self.zoom;
        let most = (room - Vec2::splat(keep)).max(least);
        self.offset = self.offset.clamp(least, most);
    }

    /// Bring `part` of the picture, at a zoom of 1, to the middle if it is
    /// not in sight.
    pub fn show(&mut self, part: Rect, room: Vec2) {
        let min = self.offset + part.min.to_vec2() * self.zoom;
        let max = self.offset + part.max.to_vec2() * self.zoom;
        if min.min_elem() < 0.0 || max.x > room.x || max.y > room.y {
            self.offset = room / 2.0 - part.center().to_vec2() * self.zoom;
            self.fit = false;
        }
    }
}
