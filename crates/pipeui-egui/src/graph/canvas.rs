//! The canvas: how tall it is, where the view sits as the user pans and
//! zooms, the dotted grid behind everything, and the zoom controls.
//!
//! Zooming is direct, with no inertia: ⌘-scroll and pinch zoom around the
//! pointer, the buttons around the canvas's center, and Fit (or a double
//! click on the background, unless that creates a node) returns to the
//! fitted view.

use egui::{
    Align, CornerRadius, CursorIcon, Layout, Mesh, Painter, Pos2, Rect, Response, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};
use pipeui_graph::{Point, Rect as Box2, Size};

use crate::controls::{ButtonSpec, ButtonStyle, Controls};
use crate::theme::Theme;

/// Where the graph sits on the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct View {
    /// Screen points per graph point.
    pub zoom: f32,
    /// Where the graph's top left is, from the canvas's top left.
    pub pan: Vec2,
}

/// The farthest out the view zooms.
pub(crate) const MIN_ZOOM: f32 = 0.2;
/// The farthest in the view zooms.
pub(crate) const MAX_ZOOM: f32 = 3.0;

/// How much one press of a zoom button zooms.
pub(crate) const STEP: f32 = 1.25;

/// The most fitting enlarges a small graph.
pub(crate) const MAX_FIT: f32 = 1.25;

/// The zoom a tall graph's canvas grows toward, so its text stays easy to
/// read.
const READABLE: f32 = 0.85;
/// How far past the view a tall graph's canvas may grow for that.
const GROW: f32 = 1.5;

/// The tallest a canvas gets.
const MAX_HEIGHT: f32 = 1200.0;

/// The room kept under a fitted graph, beyond its margin, so the zoom
/// controls never cover it.
pub(crate) const CONTROLS_ROOM: f32 = 32.0;

/// The grid's spacing at 100%.
const GRID: f32 = 20.0;
/// The closest the grid's dots get on screen before it doubles.
const GRID_MIN: f32 = 12.0;
/// The farthest the grid's dots get on screen before it halves.
const GRID_MAX: f32 = 36.0;

/// A grid dot's side.
const DOT: f32 = 1.5;

/// What the zoom buttons say.
pub(crate) const ZOOM_OUT: &str = "Zoom out";
/// See [`ZOOM_OUT`].
pub(crate) const ZOOM_IN: &str = "Zoom in";
/// See [`ZOOM_OUT`].
pub(crate) const FIT: &str = "Fit graph";

/// From graph points to the screen and back.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Transform {
    /// Where the graph's top left is on screen.
    origin: Pos2,
    /// The view it shows.
    view: View,
}

impl Transform {
    /// The transform of `view` on `canvas`.
    pub fn new(canvas: Rect, view: View) -> Self {
        Self {
            origin: canvas.min + view.pan,
            view,
        }
    }

    /// The view it shows.
    pub fn view(&self) -> View {
        self.view
    }

    /// Its zoom.
    pub fn zoom(&self) -> f32 {
        self.view.zoom
    }

    /// Where `point` is on screen.
    pub fn pos(&self, point: Point) -> Pos2 {
        self.origin + vec2(point.x, point.y) * self.view.zoom
    }

    /// Where `rect` is on screen.
    pub fn rect(&self, rect: Box2) -> Rect {
        Rect::from_min_max(self.pos(rect.min), self.pos(rect.max))
    }

    /// The graph point at `pos` on screen.
    pub fn point(&self, pos: Pos2) -> Point {
        let at = (pos - self.origin) / self.view.zoom;
        Point::new(at.x, at.y)
    }
}

/// How tall a canvas `width` wide is for a graph of `size`, with `margin`
/// around it, when the view it sits in is `room` tall.
///
/// As tall as the graph fitted to the width (at most [`MAX_FIT`]), so a
/// fitted graph fills its canvas. That is no shorter than `min`, and no
/// taller than the view, except that a tall graph may grow past it, up to
/// half again, as far as it takes to show its text at [`READABLE`].
pub(crate) fn height(size: Size, width: f32, room: f32, margin: f32, min: f32) -> f32 {
    let scale = ((width - 2.0 * margin) / size.width.max(1.0)).min(MAX_FIT);
    let natural = size.height * scale + 2.0 * margin + CONTROLS_ROOM;
    let readable = size.height * READABLE.min(scale) + 2.0 * margin + CONTROLS_ROOM;
    let most = room.max(readable.min(room * GROW)).clamp(min, MAX_HEIGHT);
    natural.clamp(min, most)
}

/// The view that shows all of a graph of `size` on `canvas`, with `margin`
/// around it and the zoom controls' room below, centered, and enlarged no
/// more than [`MAX_FIT`].
pub(crate) fn fit(canvas: Rect, size: Size, margin: f32) -> View {
    let area = canvas.size() - vec2(0.0, CONTROLS_ROOM);
    let room = area - Vec2::splat(2.0 * margin);
    let zoom = (room.x / size.width.max(1.0))
        .min(room.y / size.height.max(1.0))
        .min(MAX_FIT)
        .clamp(MIN_ZOOM, MAX_ZOOM);
    View {
        zoom,
        pan: (area - vec2(size.width, size.height) * zoom) / 2.0,
    }
}

/// The view after this frame's input: dragging the background pans, and
/// ⌘-scroll and pinch zoom around the pointer. `view` is `None` while
/// fitted to `fit`.
pub(crate) fn navigate(
    ui: &Ui,
    response: &Response,
    canvas: Rect,
    view: Option<View>,
    fit: View,
) -> Option<View> {
    let mut current = view.unwrap_or(fit);
    let mut moved = view.is_some();
    if response.dragged() {
        current.pan += response.drag_delta();
        moved = true;
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    let zoom = ui.input(|input| input.zoom_delta());
    if zoom != 1.0 && response.contains_pointer() {
        let pointer = ui.input(|input| input.pointer.hover_pos());
        current = zoom_at(
            current,
            canvas,
            pointer.unwrap_or(canvas.center()),
            current.zoom * zoom,
        );
        moved = true;
    }
    moved.then_some(current)
}

/// `view` zoomed to `zoom`, keeping the graph point under `at` there.
pub(crate) fn zoom_at(view: View, canvas: Rect, at: Pos2, zoom: f32) -> View {
    let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    let origin = canvas.min + view.pan;
    let under = (at - origin) / view.zoom;
    View {
        zoom,
        pan: at - under * zoom - canvas.min,
    }
}

/// `view` moved so `rect`'s center is at the canvas's center.
pub(crate) fn center_on(view: View, canvas: Rect, rect: Box2) -> View {
    let center = rect.center();
    View {
        zoom: view.zoom,
        pan: canvas.size() / 2.0 - vec2(center.x, center.y) * view.zoom,
    }
}

/// The canvas's fill and its dotted grid, which moves with the graph and
/// keeps an even density at any zoom.
pub(crate) fn background(painter: &Painter, canvas: Rect, view: View, theme: &Theme) {
    painter.rect_filled(canvas, CornerRadius::same(theme.radius), theme.inset);
    let mut step = GRID * view.zoom;
    while step < GRID_MIN {
        step *= 2.0;
    }
    while step > GRID_MAX {
        step /= 2.0;
    }
    let area = canvas.shrink(f32::from(theme.radius) / 2.0);
    let origin = canvas.min + view.pan;
    let first = |edge: f32, origin: f32| edge + (origin - edge).rem_euclid(step);
    let mut mesh = Mesh::default();
    let mut y = first(area.top(), origin.y);
    while y < area.bottom() {
        let mut x = first(area.left(), origin.x);
        while x < area.right() {
            mesh.add_colored_rect(
                Rect::from_center_size(pos2(x, y), Vec2::splat(DOT)),
                theme.hairline,
            );
            x += step;
        }
        y += step;
    }
    painter.add(mesh);
}

/// The canvas's hairline edge, drawn over whatever reaches it.
pub(crate) fn border(painter: &Painter, canvas: Rect, theme: &Theme) {
    painter.rect_stroke(
        canvas,
        CornerRadius::same(theme.radius),
        Stroke::new(1.0, theme.border),
        StrokeKind::Inside,
    );
}

/// The zoom controls at the bottom right of the canvas: zoom out, the zoom,
/// zoom in, and Fit, drawn through the host's `controls`. They change
/// `view`, which is `None` while fitted to `fit`.
pub(crate) fn controls(
    ui: &mut Ui,
    controls: &dyn Controls,
    theme: &Theme,
    canvas: Rect,
    view: &mut Option<View>,
    fit: View,
) {
    let bar = Rect::from_min_max(
        pos2(canvas.left() + 8.0, canvas.bottom() - CONTROLS_ROOM),
        canvas.right_bottom() - vec2(8.0, 4.0),
    );
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(bar)
            .layout(Layout::right_to_left(Align::Center)),
    );
    let current = view.unwrap_or(fit);
    let center = canvas.center();
    let button = |row: &mut Ui, label, icon, enabled| {
        let spec = ButtonSpec {
            label,
            style: ButtonStyle::Plain,
            icon: Some(icon),
            busy: false,
            enabled,
        };
        controls.button(row, &spec).clicked()
    };
    if button(&mut row, FIT, "fit", view.is_some()) {
        *view = None;
    }
    if button(&mut row, ZOOM_IN, "plus", current.zoom < MAX_ZOOM) {
        *view = Some(zoom_at(current, canvas, center, current.zoom * STEP));
    }
    let percent = format!("{:.0}%", current.zoom * 100.0);
    row.label(
        egui::RichText::new(percent)
            .font(theme.mono())
            .color(theme.text_secondary),
    );
    if button(&mut row, ZOOM_OUT, "minus", current.zoom > MIN_ZOOM) {
        *view = Some(zoom_at(current, canvas, center, current.zoom / STEP));
    }
}
