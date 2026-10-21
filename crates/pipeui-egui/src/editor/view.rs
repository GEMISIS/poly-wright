//! A zoomable, pannable view of a grid (a picture's pixels, a grid's cells)
//! on a canvas: fitted until the user zooms or pans, then where they left
//! it. Cmd/Ctrl-scroll and pinch zoom around the pointer; dragging with
//! the right or middle button pans; the zoom buttons and `+`, `-` and `0`
//! zoom around the center and fit.

use egui::{Key, Modifiers, PointerButton, Pos2, Rect, Response, Ui, Vec2, pos2, vec2};

use super::{button, key};
use crate::elements::Cx;

/// The farthest out the view zooms, in screen points per grid unit.
pub const MIN_ZOOM: f32 = 0.25;
/// The farthest in.
pub const MAX_ZOOM: f32 = 64.0;
/// How much one zoom step zooms.
pub const STEP: f32 = 1.5;
/// The room kept around a fitted grid.
pub const MARGIN: f32 = 8.0;

/// What the zoom buttons say.
pub const ZOOM_IN: &str = "Zoom in";
/// See [`ZOOM_IN`].
pub const ZOOM_OUT: &str = "Zoom out";
/// See [`ZOOM_IN`].
pub const FIT: &str = "Fit";

/// Where the grid sits on the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct View {
    /// Screen points per grid unit.
    pub zoom: f32,
    /// Where the grid's top left is, from the canvas's top left.
    pub pan: Vec2,
}

impl View {
    /// The view showing all of a grid of `size` units on `canvas`,
    /// centred, at a whole zoom when it is at least 1 (crisp pixels).
    pub fn fit(canvas: Rect, size: Vec2) -> Self {
        let room = canvas.size() - Vec2::splat(2.0 * MARGIN);
        let zoom = (room.x / size.x.max(1.0)).min(room.y / size.y.max(1.0));
        let zoom = match zoom >= 1.0 {
            true => zoom.floor(),
            false => zoom,
        }
        .clamp(MIN_ZOOM, MAX_ZOOM);
        Self {
            zoom,
            pan: (canvas.size() - size * zoom) / 2.0,
        }
    }

    /// Where grid point `at` is on screen.
    pub fn screen(&self, canvas: Rect, at: Pos2) -> Pos2 {
        canvas.min + self.pan + at.to_vec2() * self.zoom
    }

    /// The grid point at screen `pos`.
    pub fn grid(&self, canvas: Rect, pos: Pos2) -> Pos2 {
        ((pos - canvas.min - self.pan) / self.zoom).to_pos2()
    }

    /// Where the grid rect from `min` to `max` is on screen.
    pub fn rect(&self, canvas: Rect, min: Pos2, max: Pos2) -> Rect {
        Rect::from_min_max(self.screen(canvas, min), self.screen(canvas, max))
    }

    /// It zoomed to `zoom`, keeping the grid point under `at` there.
    pub fn zoom_at(self, canvas: Rect, at: Pos2, zoom: f32) -> Self {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let under = self.grid(canvas, at);
        Self {
            zoom,
            pan: at - canvas.min - under.to_vec2() * zoom,
        }
    }
}

/// How the user moved the view this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Nudge {
    /// Zoom in a step around the center.
    In,
    /// Zoom out a step.
    Out,
    /// Back to fitted.
    Fit,
}

/// The zoom buttons; the one pressed.
pub(crate) fn buttons(ui: &mut Ui, cx: &Cx<'_>) -> Option<Nudge> {
    let mut nudge = None;
    for (label, hint, step) in [
        (ZOOM_OUT, "-", Nudge::Out),
        (ZOOM_IN, "+", Nudge::In),
        (FIT, "0", Nudge::Fit),
    ] {
        if button(ui, cx, label, hint, false, true) {
            nudge = Some(step);
        }
    }
    nudge
}

/// The zoom keys pressed while focused: `+` or `=` in, `-` out, `0` fit.
pub(crate) fn keys(ui: &Ui, focused: bool) -> Option<Nudge> {
    let none = Modifiers::NONE;
    if key(ui, focused, none, Key::Plus) || key(ui, focused, none, Key::Equals) {
        Some(Nudge::In)
    } else if key(ui, focused, none, Key::Minus) {
        Some(Nudge::Out)
    } else if key(ui, focused, none, Key::Num0) {
        Some(Nudge::Fit)
    } else {
        None
    }
}

/// The view after this frame's input on `response` and any `nudge`;
/// `None` while fitted to `fit`.
pub(crate) fn navigate(
    ui: &Ui,
    response: &Response,
    canvas: Rect,
    view: Option<View>,
    fit: View,
    nudge: Option<Nudge>,
) -> Option<View> {
    let mut current = view.unwrap_or(fit);
    let mut moved = view.is_some();
    match nudge {
        Some(Nudge::Fit) => return None,
        Some(Nudge::In) => {
            current = current.zoom_at(canvas, canvas.center(), current.zoom * STEP);
            moved = true;
        }
        Some(Nudge::Out) => {
            current = current.zoom_at(canvas, canvas.center(), current.zoom / STEP);
            moved = true;
        }
        None => {}
    }
    if response.dragged_by(PointerButton::Secondary) || response.dragged_by(PointerButton::Middle) {
        current.pan += response.drag_delta();
        moved = true;
    }
    let zoom = ui.input(|input| input.zoom_delta());
    if zoom != 1.0 && response.contains_pointer() {
        let at = ui
            .input(|input| input.pointer.hover_pos())
            .unwrap_or(canvas.center());
        current = current.zoom_at(canvas, at, current.zoom * zoom);
        moved = true;
    }
    moved.then_some(current)
}

/// The whole grid cell under screen `pos`, if it is inside a grid of
/// `size` cells.
pub(crate) fn cell(view: &View, canvas: Rect, pos: Pos2, size: [usize; 2]) -> Option<[usize; 2]> {
    let at = view.grid(canvas, pos);
    let inside = at.x >= 0.0 && at.y >= 0.0;
    let [x, y] = [at.x.floor() as usize, at.y.floor() as usize];
    (inside && x < size[0] && y < size[1]).then_some([x, y])
}

/// The grid cell nearest screen `pos`, clamped into a grid of `size`
/// cells, for a drag that leaves the grid.
pub(crate) fn clamped(view: &View, canvas: Rect, pos: Pos2, size: [usize; 2]) -> [usize; 2] {
    let at = view.grid(canvas, pos);
    let clamp = |v: f32, n: usize| (v.floor().max(0.0) as usize).min(n.saturating_sub(1));
    [clamp(at.x, size[0]), clamp(at.y, size[1])]
}

/// The grid lines between cells of a grid of `size` cells, when cells are
/// at least `min` points on screen.
pub(crate) fn grid_lines(view: &View, canvas: Rect, size: [usize; 2], min: f32) -> Vec<[Pos2; 2]> {
    if view.zoom < min {
        return Vec::new();
    }
    let (w, h) = (size[0] as f32, size[1] as f32);
    let columns = (1..size[0]).map(|x| {
        let x = x as f32;
        [
            view.screen(canvas, pos2(x, 0.0)),
            view.screen(canvas, pos2(x, h)),
        ]
    });
    let rows = (1..size[1]).map(|y| {
        let y = y as f32;
        [
            view.screen(canvas, pos2(0.0, y)),
            view.screen(canvas, pos2(w, y)),
        ]
    });
    columns.chain(rows).collect()
}

/// Every cell on the straight line from `a` to `b` (Bresenham), both ends
/// included.
pub(crate) fn line(a: [usize; 2], b: [usize; 2]) -> Vec<[usize; 2]> {
    let wide = |[x, y]: [usize; 2]| [x as i64, y as i64];
    line_between(wide(a), wide(b))
        .into_iter()
        .map(|[x, y]| [x as usize, y as usize])
        .collect()
}

/// [`line`] between any two cells, either of which may be off the grid.
pub(crate) fn line_between(a: [i64; 2], b: [i64; 2]) -> Vec<[i64; 2]> {
    let [mut x, mut y] = a;
    let [x1, y1] = b;
    let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs());
    let (sx, sy) = ((x1 - x).signum(), (y1 - y).signum());
    let mut error = dx + dy;
    let mut cells = vec![[x, y]];
    while x != x1 || y != y1 {
        let twice = 2 * error;
        if twice >= dy {
            error += dy;
            x += sx;
        }
        if twice <= dx {
            error += dx;
            y += sy;
        }
        cells.push([x, y]);
    }
    cells
}

/// The cells from corner `a` to corner `b`, inclusive, as `[x, y, w, h]`.
pub(crate) fn span(a: [usize; 2], b: [usize; 2]) -> [usize; 4] {
    let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
    [x, y, a[0].max(b[0]) - x + 1, a[1].max(b[1]) - y + 1]
}

/// The screen size of the canvas for an editing area `height` tall in
/// `ui`.
pub(crate) fn canvas_size(ui: &Ui, height: f32) -> Vec2 {
    vec2(ui.available_width().max(1.0), height)
}
