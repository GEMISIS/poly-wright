//! The canvas: how tall it is, where the view sits as the user pans and
//! zooms, the dotted grid behind everything, and the zoom controls.
//!
//! Zooming is direct, with no inertia: ⌘-scroll and pinch zoom around the
//! pointer, the buttons around the canvas's center, and a double click on
//! the background (or Fit) returns to the fitted view.

use eframe::egui::{
    self, Align, CornerRadius, CursorIcon, Layout, Mesh, Painter, Pos2, Rect, Response, Shadow,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};
use polywright_diagram::{Point, Rect as Box2, Size};

use crate::icons::Icon;
use crate::theme::{Palette, Text, colors, control, radius, space};
use crate::widgets::IconButton;

/// Where the diagram sits on the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct View {
    /// Screen points per diagram point.
    pub(super) zoom: f32,
    /// Where the diagram's top left is, from the canvas's top left.
    pub(super) pan: Vec2,
}

/// The farthest out and in the view zooms.
pub(super) const MIN_ZOOM: f32 = 0.2;
pub(super) const MAX_ZOOM: f32 = 3.0;

/// How much one press of a zoom button zooms.
const STEP: f32 = 1.25;

/// The most fitting enlarges a small diagram.
pub(super) const MAX_FIT: f32 = 1.25;

/// The zoom a tall diagram's canvas grows toward, so its text stays easy
/// to read, and how far past the view it may grow for that.
const READABLE: f32 = 0.85;
const GROW: f32 = 1.5;

/// The tallest a canvas gets.
const MAX_HEIGHT: f32 = 1200.0;

/// The room kept under a fitted diagram, beyond its margin, so the zoom
/// controls never cover it.
pub(super) const CONTROLS_ROOM: f32 = 24.0;

/// The grid's spacing at 100%, and the closest and farthest its dots may
/// be on screen before it halves or doubles.
const GRID: f32 = 20.0;
const GRID_MIN: f32 = 12.0;
const GRID_MAX: f32 = 36.0;

/// A grid dot's side.
const DOT: f32 = 1.5;

/// The zoom controls' width.
const CONTROLS_WIDTH: f32 = 150.0;

/// From diagram points to the screen.
pub(super) struct Transform {
    origin: Pos2,
    view: View,
}

impl Transform {
    /// The transform of `view` on `canvas`.
    pub(super) fn new(canvas: Rect, view: View) -> Self {
        Self {
            origin: canvas.min + view.pan,
            view,
        }
    }

    /// The view it shows.
    pub(super) fn view(&self) -> View {
        self.view
    }

    /// Where `point` is on screen.
    pub(super) fn pos(&self, point: Point) -> Pos2 {
        self.origin + vec2(point.x, point.y) * self.view.zoom
    }

    /// Where `rect` is on screen.
    pub(super) fn rect(&self, rect: Box2) -> Rect {
        Rect::from_min_max(self.pos(rect.min), self.pos(rect.max))
    }
}

/// How tall a canvas `width` wide is for a diagram of `size`, with
/// `margin` around it, when the view it sits in is `room` tall.
///
/// As tall as the diagram fitted to the width (at most [`MAX_FIT`]), so a
/// fitted diagram fills its canvas. That is no shorter than `min`, and no
/// taller than the view, except that a tall diagram may grow past it, up
/// to half again, as far as it takes to show its text at [`READABLE`].
pub(super) fn height(size: Size, width: f32, room: f32, margin: f32, min: f32) -> f32 {
    let scale = ((width - 2.0 * margin) / size.width).min(MAX_FIT);
    let natural = size.height * scale + 2.0 * margin + CONTROLS_ROOM;
    let readable = size.height * READABLE.min(scale) + 2.0 * margin + CONTROLS_ROOM;
    let most = room.max(readable.min(room * GROW)).clamp(min, MAX_HEIGHT);
    natural.clamp(min, most)
}

/// The view that shows all of a diagram of `size` on `canvas`, with
/// `margin` around it and the zoom controls' room below, centered, and
/// enlarged no more than [`MAX_FIT`].
pub(super) fn fit(canvas: Rect, size: Size, margin: f32) -> View {
    let area = canvas.size() - vec2(0.0, CONTROLS_ROOM);
    let room = area - Vec2::splat(2.0 * margin);
    let zoom = (room.x / size.width)
        .min(room.y / size.height)
        .min(MAX_FIT)
        .clamp(MIN_ZOOM, MAX_ZOOM);
    View {
        zoom,
        pan: (area - vec2(size.width, size.height) * zoom) / 2.0,
    }
}

/// The view after this frame's input: dragging the background pans,
/// ⌘-scroll and pinch zoom around the pointer, and a double click goes
/// back to fitting (`None`). `view` is `None` while fitted to `fit`.
pub(super) fn navigate(
    ui: &Ui,
    response: &Response,
    canvas: Rect,
    view: Option<View>,
    fit: View,
) -> Option<View> {
    if response.double_clicked() {
        return None;
    }
    let mut current = view.unwrap_or(fit);
    let mut moved = view.is_some();
    if response.dragged() {
        current.pan += response.drag_delta();
        moved = true;
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    let zoom = ui.input(|input| input.zoom_delta());
    if zoom != 1.0 && ui.rect_contains_pointer(canvas) {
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

/// `view` zoomed to `zoom`, keeping the diagram point under `at` there.
pub(super) fn zoom_at(view: View, canvas: Rect, at: Pos2, zoom: f32) -> View {
    let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    let origin = canvas.min + view.pan;
    let under = (at - origin) / view.zoom;
    View {
        zoom,
        pan: at - under * zoom - canvas.min,
    }
}

/// `view` moved so `rect`'s center is at the canvas's center.
pub(super) fn center_on(view: View, canvas: Rect, rect: Box2) -> View {
    let center = rect.center();
    View {
        zoom: view.zoom,
        pan: canvas.size() / 2.0 - vec2(center.x, center.y) * view.zoom,
    }
}

/// The canvas's fill and its dotted grid, which moves with the diagram and
/// keeps an even density at any zoom.
pub(super) fn background(painter: &Painter, canvas: Rect, view: View, p: &Palette) {
    painter.rect_filled(canvas, CornerRadius::same(radius::CARD), p.canvas);
    let mut step = GRID * view.zoom;
    while step < GRID_MIN {
        step *= 2.0;
    }
    while step > GRID_MAX {
        step /= 2.0;
    }
    let area = canvas.shrink(radius::CARD as f32 / 2.0);
    let origin = canvas.min + view.pan;
    let first = |edge: f32, origin: f32| edge + (origin - edge).rem_euclid(step);
    let mut mesh = Mesh::default();
    let mut y = first(area.top(), origin.y);
    while y < area.bottom() {
        let mut x = first(area.left(), origin.x);
        while x < area.right() {
            mesh.add_colored_rect(
                Rect::from_center_size(pos2(x, y), Vec2::splat(DOT)),
                p.border,
            );
            x += step;
        }
        y += step;
    }
    painter.add(mesh);
}

/// The canvas's hairline edge, drawn over whatever reaches it.
pub(super) fn border(painter: &Painter, canvas: Rect, p: &Palette) {
    painter.rect_stroke(
        canvas,
        CornerRadius::same(radius::CARD),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
}

/// The zoom controls at the bottom right of the canvas's visible part: zoom
/// out, the zoom, zoom in, and Fit. They change `view`, which is `None`
/// while fitted to `fit`.
pub(super) fn controls(ui: &mut Ui, canvas: Rect, view: &mut Option<View>, fit: View) {
    let p = colors(ui);
    let size = vec2(CONTROLS_WIDTH, control::SMALL + space::S8);
    let lowest = canvas.top() + size.y + 2.0 * space::S12;
    let bottom = canvas.bottom().min(ui.clip_rect().bottom()).max(lowest);
    let bar = Rect::from_min_size(
        pos2(canvas.right(), bottom) - size - Vec2::splat(space::S12),
        size,
    );
    let corner = CornerRadius::same(radius::CONTROL + 2);
    let shadow = Shadow {
        offset: [0, 2],
        blur: 8,
        spread: 0,
        color: p.card_shadow,
    };
    ui.painter().add(shadow.as_shape(bar, corner));
    ui.painter().rect(
        bar,
        corner,
        p.overlay,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(bar.shrink(space::S4))
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.spacing_mut().item_spacing.x = space::S2;
    let current = view.unwrap_or(fit);
    let center = canvas.center();
    if IconButton::new(Icon::Minus, "Zoom out")
        .enabled(current.zoom > MIN_ZOOM)
        .show(&mut row)
        .clicked()
    {
        *view = Some(zoom_at(current, canvas, center, current.zoom / STEP));
    }
    let percent = format!("{:.0}%", current.zoom * 100.0);
    row.add_sized(
        [44.0, control::SMALL],
        egui::Label::new(Text::MonoSmall.color(percent, p.text_secondary)),
    );
    if IconButton::new(Icon::Plus, "Zoom in")
        .enabled(current.zoom < MAX_ZOOM)
        .show(&mut row)
        .clicked()
    {
        *view = Some(zoom_at(current, canvas, center, current.zoom * STEP));
    }
    let (rule, _) = row.allocate_exact_size(vec2(space::S8, control::SMALL), egui::Sense::hover());
    row.painter().vline(
        rule.center().x,
        rule.y_range().shrink(space::S4),
        Stroke::new(1.0, p.hairline),
    );
    if IconButton::new(Icon::Fit, "Fit diagram")
        .selected(view.is_none())
        .show(&mut row)
        .clicked()
    {
        *view = None;
    }
}

#[cfg(test)]
mod tests;
