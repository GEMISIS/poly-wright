//! Drawing a laid-out flowchart: what `view.graph` (items and their links)
//! and `view.diagram` (Mermaid) share. Nodes are cards, edges are lines
//! with arrowheads, the layout is `pipeui-graph`'s, deterministic and
//! layered. The canvas takes the room its pane gives, in both axes, and
//! the chart is scaled (boxes and every text in them by one scale) to show
//! whole in it, down to a floor where its text is still readable (the
//! theme's caption over its body size). A chart that needs less than that
//! is drawn at the floor, centred on an axis it fits and starting at the
//! top or left of one it overflows, and is moved on the axes it overflows
//! by dragging or scrolling, with a "Fit" way back. With `ctl.navigate`
//! attached it can also be zoomed (pinch): the floor is the fit's, not
//! the zoom's, and zooming out goes under it, down to where the whole
//! chart shows (never under [`ZOOM`]'s least).

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use pipeui_graph::{Arrows, Flowchart, Measure, Shape, Size, Stroke as EdgeStroke, Tone};
use serde_json::{Value, json};

use crate::controls::{self, ButtonStyle};
use crate::fit;
use crate::theme::Theme;
use crate::view::{ComponentState, ViewCx, ViewResponse};

mod scale;

/// The button that brings a moved or zoomed chart back to its fit.
pub const FIT: &str = "Fit";

/// The most the least height of a diagram's canvas is: enough to be
/// useful, not the whole chart.
pub const LEAST_MAX: f32 = 260.0;
/// The least height of its canvas, however small the chart.
pub const MIN_HEIGHT: f32 = 140.0;
/// The most a diagram zooms in, and the least it zooms out.
pub const ZOOM: (f32, f32) = (0.25, 4.0);
/// The space between the canvas's edge and the diagram.
pub const MARGIN: f32 = 12.0;
/// A node's least width and its height with one line.
pub const NODE: (f32, f32) = (84.0, 34.0);

/// The pan (points) and zoom saved in a component's state.
pub fn view_of(state: &ComponentState) -> ([f32; 2], f32) {
    let pan = state
        .get("pan")
        .and_then(Value::as_array)
        .and_then(|pan| Some([pan.first()?.as_f64()? as f32, pan.get(1)?.as_f64()? as f32]))
        .unwrap_or([0.0, 0.0]);
    let zoom = state
        .get("zoom")
        .and_then(Value::as_f64)
        .map_or(1.0, |zoom| (zoom as f32).clamp(ZOOM.0, ZOOM.1));
    (pan, zoom)
}

/// Save a pan and zoom into a component's state.
pub fn save_view(state: &mut ComponentState, pan: [f32; 2], zoom: f32) {
    if !state.is_object() {
        *state = Value::Object(serde_json::Map::new());
    }
    state["pan"] = json!(pan);
    state["zoom"] = json!(zoom);
}

/// The size of what `measure` asks about, with `theme`'s type.
fn measured(ui: &Ui, theme: &Theme, what: Measure<'_>) -> Size {
    let body = theme.font(theme.body_size);
    let small = theme.font(theme.caption_size);
    match what {
        Measure::Node(node) => {
            let wide = fit::natural(ui, node.title(), body);
            let sub = node
                .subtitle()
                .map_or(0.0, |text| fit::natural(ui, text, small.clone()));
            let rows = if node.subtitle().is_some() { 2.0 } else { 1.0 };
            let text = wide.max(sub);
            let height = NODE.1 + (rows - 1.0) * 16.0;
            match node.shape {
                Shape::Diamond => diamond(text, height),
                _ => Size::new((text + 28.0).max(NODE.0).min(240.0), height),
            }
        }
        Measure::EdgeLabel(text) => Size::new(fit::natural(ui, text, small) + 10.0, 18.0),
        Measure::Title(text) => Size::new(fit::natural(ui, text, body) + 8.0, 18.0),
    }
}

/// A diamond around a text `text` wide in a node `height` tall: its text
/// must sit inside its outline, clear of the edges meeting its tips. A
/// box `w` by `h` fits in a diamond `W` by `H` when `w/W + h/H <= 1`;
/// the diamond is made half as tall again, and as wide as that leaves.
pub fn diamond(text: f32, height: f32) -> Size {
    let tall = height * 1.5;
    let inner = (text + DIAMOND_PAD, height - 12.0);
    let wide = inner.0 / (1.0 - inner.1 / tall);
    Size::new(wide.max(NODE.0).min(320.0), tall)
}

/// The room a diamond leaves either side of its text.
pub const DIAMOND_PAD: f32 = 12.0;

/// The color a tone gives a node, over the theme.
fn tone(theme: &Theme, tone: Option<Tone>) -> Option<Color32> {
    tone.map(|tone| match tone {
        Tone::Red => theme.error,
        Tone::Orange | Tone::Yellow => theme.warn,
        Tone::Green => theme.ok,
        Tone::Blue => theme.info,
        Tone::Purple => theme.pending,
    })
}

/// The canvas's height: its least (a useful part of the chart, said to the
/// pane like any view that grows), and more when it has room. Alone in a
/// pane it takes the pane's; else the chart's own at the width it has, no
/// taller than the window less its card's padding (the rest is reached by
/// moving the chart). That cap is the window's, not what shows of the page
/// from here, so the height is the same wherever the page is scrolled.
fn canvas_height(ui: &Ui, cx: &ViewCx<'_>, size: Vec2, floor: f32, width: f32) -> f32 {
    let least = (size.y * floor + 2.0 * MARGIN).clamp(MIN_HEIGHT, LEAST_MAX);
    crate::view::keep_least_height(ui, cx, least);
    let room = ui.available_height();
    if cx.fill && room.is_finite() {
        return room.max(least);
    }
    let wide = scale::fitted(floor, size, vec2(width - 2.0 * MARGIN, f32::INFINITY));
    let natural = size.y * wide + 2.0 * MARGIN;
    let visible = ui.ctx().content_rect().height() - 2.0 * cx.theme.card_padding;
    natural.min(visible).max(least)
}

/// What the user asked of the canvas this frame, and the chart's size and
/// place as drawn: the pan (inside what it may be) and zoom it ends in.
struct Steer {
    /// The canvas.
    canvas: Rect,
    /// The room inside its margin.
    room: Vec2,
    /// The chart's size at scale 1.
    chart: Vec2,
    /// The scale that fits it, before the user's zoom.
    fit: f32,
    /// The pan and zoom it is drawn with.
    now: (Vec2, f32),
}

impl Steer {
    /// The pan and zoom the user moves it to this frame, none when they did
    /// not: a drag or a scroll moves it, a scroll taking only the axes it
    /// moves it on (so the page keeps what is left of it), and with
    /// navigation a pinch zooms about the pointer, in to [`ZOOM`]'s most
    /// and out to where the whole chart shows.
    fn to(&self, ui: &Ui, response: &egui::Response, navigate: bool) -> Option<(Vec2, f32)> {
        let (pan, zoom) = self.now;
        let pointer = response.hover_pos().filter(|_| response.hovered());
        let clamp =
            |pan: Vec2, zoom: f32| scale::clamp_pan(pan, self.room, self.chart * self.fit * zoom);
        let drag = response.drag_delta();
        let mut want = pan + drag;
        let mut moved = drag != Vec2::ZERO;
        if pointer.is_some() {
            let scroll = ui.input(|input| input.smooth_scroll_delta);
            for axis in [Vec2::X, Vec2::Y] {
                let part = scroll * axis;
                if part != Vec2::ZERO && clamp(want + part, zoom) != clamp(want, zoom) {
                    want += part;
                    moved = true;
                    ui.input_mut(|input| input.smooth_scroll_delta -= part);
                }
            }
        }
        let mut now = zoom;
        if let (true, Some(pointer)) = (navigate, pointer) {
            let pinch = ui.input(|input| input.zoom_delta());
            let lowest = (scale::whole(self.chart, self.room) / self.fit).clamp(ZOOM.0, 1.0);
            now = (zoom * pinch).clamp(lowest.min(zoom), ZOOM.1);
            if now != zoom {
                moved = true;
                want = scale::zoomed_pan(
                    (want, pointer - self.canvas.min - MARGINS),
                    self.room,
                    self.chart,
                    (self.fit * zoom, self.fit * now),
                );
            }
        }
        moved.then(|| (clamp(want, now), now))
    }
}

/// The margin as a vector: the canvas's corner to the room.
const MARGINS: Vec2 = Vec2::splat(MARGIN);

/// Draw `chart`. `keys` gives each node's reported key (the item it is),
/// by node index. Reports a click on a node (its key) and, with
/// navigation wanted, the pan and zoom the user asked for; without it, a
/// pan is kept in `state` here.
pub fn draw(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    chart: &Flowchart,
    keys: &[String],
    state: &mut ComponentState,
) -> ViewResponse {
    let theme = cx.theme;
    let layout = pipeui_graph::layout(chart, &|what| measured(ui, theme, what));
    let size = vec2(layout.size.width, layout.size.height);
    let floor = scale::floor(theme);
    let (stored, zoom) = view_of(state);
    let stored = vec2(stored[0], stored[1]);
    let width = ui.available_width();
    let height = canvas_height(ui, cx, size, floor, width);
    let (canvas, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
    let room = canvas.size() - 2.0 * MARGINS;
    let fit = scale::fitted(floor, size, room);
    let scale = fit * zoom;
    let drawn = size * scale;
    let pan = scale::clamp_pan(stored, room, drawn);
    let steer = Steer {
        canvas,
        room,
        chart: size,
        fit,
        now: (pan, zoom),
    };
    let mut out = ViewResponse::default();
    // The state is written (or the controller told) only by a gesture.
    if let Some((want, zoomed)) = steer.to(ui, &response, cx.needs.navigate) {
        if !cx.needs.navigate {
            save_view(state, [want.x, want.y], zoom);
        } else {
            if want != stored {
                out.pan = Some([want.x - stored.x, want.y - stored.y]);
            }
            if zoomed != zoom {
                out.zoom = Some(zoomed / zoom);
            }
        }
    }
    let painter = ui.painter().with_clip_rect(canvas);
    painter.rect_filled(canvas, theme.radius, theme.inset);
    // Centered in the canvas while it fits, from its top-left when it
    // doesn't, then where the user moved it.
    let origin = canvas.min + MARGINS + scale::spare(room, drawn) + pan;
    let at =
        |point: pipeui_graph::Point| -> Pos2 { origin + vec2(point.x * scale, point.y * scale) };
    for (index, frame) in layout.subgraphs.iter().enumerate() {
        let Some(frame) = frame else { continue };
        let rect = Rect::from_min_max(at(frame.rect.min), at(frame.rect.max));
        painter.rect_stroke(
            rect,
            theme.radius / 2,
            Stroke::new(1.0, theme.hairline),
            egui::StrokeKind::Inside,
        );
        let title = &chart.subgraphs[index].title;
        painter.text(
            at(frame.title.min),
            egui::Align2::LEFT_TOP,
            title,
            theme.font(scale::sized(theme.caption_size, scale)),
            theme.text_tertiary,
        );
    }
    for (edge, route) in chart.edges.iter().zip(&layout.edges) {
        edge_line(&painter, theme, edge, route, (&at, scale));
    }
    for (index, (node, rect)) in chart.nodes.iter().zip(&layout.nodes).enumerate() {
        let rect = Rect::from_min_max(at(rect.min), at(rect.max));
        let key = &keys[index];
        let picked = cx.selected.contains(key);
        let accent = tone(theme, node.tone);
        let by = node_card(ui, &painter, theme, node, rect, (picked, accent, scale));
        // A title cut under the floor is the user's zoom, not the panel's.
        if scale >= floor {
            report_cut(ui, key, by);
        }
        let hit = canvas.intersect(rect);
        if hit.is_positive() {
            let node_response = ui.interact(hit, cx.id.with(("node", index)), Sense::click());
            let name = node.title().to_owned();
            node_response.widget_info(move || {
                egui::WidgetInfo::selected(egui::Role::Button, true, picked, name.clone())
            });
            if node_response.clicked() {
                out.clicked = Some(key.clone());
            }
            if node_response.hovered() {
                out.hovered = Some(key.clone());
            }
        }
    }
    painter.rect_stroke(
        canvas,
        theme.radius,
        Stroke::new(1.0, theme.hairline),
        egui::StrokeKind::Inside,
    );
    if (pan != Vec2::ZERO || zoom != 1.0) && fit_button(ui, canvas).clicked() {
        out = ViewResponse {
            fit: cx.needs.navigate,
            ..out
        };
        if !cx.needs.navigate {
            save_view(state, [0.0, 0.0], 1.0);
        }
    }
    out
}

/// The "Fit" button in the canvas's top-right corner, offered once the
/// chart has been moved or zoomed.
fn fit_button(ui: &mut Ui, canvas: Rect) -> egui::Response {
    let corner = canvas.shrink(6.0);
    let mut at = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(corner)
            .layout(egui::Layout::top_down(egui::Align::Max)),
    );
    controls::button(&mut at, FIT, ButtonStyle::Secondary, true)
}

/// Say that the title of the node `key` was cut by `by` points though it
/// fits its card at full size, when it was.
fn report_cut(ui: &Ui, key: &str, by: Option<f32>) {
    if let Some(by) = by {
        crate::cutoff::report_current(ui, format!("The title of node `{key}`"), by);
    }
}

/// One node: a card, its shape's silhouette, its title (and subtitle), all
/// at `scale`. By how much its title was cut, when it was though it fits
/// its card at full size (a title too long for any card is cut, as it is
/// meant to).
fn node_card(
    ui: &Ui,
    painter: &egui::Painter,
    theme: &Theme,
    node: &pipeui_graph::Node,
    rect: Rect,
    look: (bool, Option<Color32>, f32),
) -> Option<f32> {
    let (picked, accent, scale) = look;
    let stroke = Stroke::new(
        if picked { 2.0 } else { 1.0 },
        if picked {
            theme.accent
        } else {
            accent.unwrap_or(theme.border)
        },
    );
    let fill = if picked {
        theme.accent.gamma_multiply(0.18)
    } else {
        theme.raised
    };
    match node.shape {
        Shape::Circle => {
            painter.circle(
                rect.center(),
                rect.height().min(rect.width()) / 2.0,
                fill,
                stroke,
            );
        }
        Shape::Diamond => {
            let c = rect.center();
            let points = vec![
                pos2(c.x, rect.top()),
                pos2(rect.right(), c.y),
                pos2(c.x, rect.bottom()),
                pos2(rect.left(), c.y),
            ];
            painter.add(egui::Shape::convex_polygon(points, fill, stroke));
        }
        Shape::Stadium | Shape::Rounded => {
            let radius = if node.shape == Shape::Stadium {
                rect.height() / 2.0
            } else {
                10.0 * scale
            };
            painter.rect(rect, radius, fill, stroke, egui::StrokeKind::Inside);
        }
        Shape::Box | Shape::Subroutine | Shape::Cylinder | Shape::Flag => {
            painter.rect(rect, 6.0 * scale, fill, stroke, egui::StrokeKind::Inside);
        }
    }
    // The text is measured at full size and follows the card's scale, so
    // what fits the card at full size fits it at every scale.
    let room = rect.width() - 8.0 * scale;
    let font = |size: f32| theme.font(scale::sized(size, scale));
    let (title, cut) = fit::line(ui, node.title(), font(theme.body_size), room);
    let whole = || fit::natural(ui, node.title(), theme.font(theme.body_size));
    let by = lost(cut, whole, (title.size().x, room, scale));
    let sub = node
        .subtitle()
        .map(|text| fit::line(ui, text, font(theme.caption_size), room).0);
    let gap = 2.0 * scale;
    let total = title.size().y + sub.as_ref().map_or(0.0, |sub| sub.size().y + gap);
    let top = rect.center().y - total / 2.0;
    let title_height = title.size().y;
    painter.galley(
        pos2(rect.center().x - title.size().x / 2.0, top),
        title,
        theme.text,
    );
    if let Some(sub) = sub {
        painter.galley(
            pos2(
                rect.center().x - sub.size().x / 2.0,
                top + title_height + gap,
            ),
            sub,
            theme.text_tertiary,
        );
    }
    by
}

/// By how much a title was lost: it was `cut` to `shown` points though it
/// is `whole()` wide at full size (laid out only when it was cut) and its
/// card at `scale` leaves `room`, which fits it at every scale. Nothing
/// when it was not cut, or when it was too long for any card.
fn lost(
    cut: bool,
    whole: impl FnOnce() -> f32,
    (shown, room, scale): (f32, f32, f32),
) -> Option<f32> {
    if !cut {
        return None;
    }
    let whole = whole();
    (whole <= room / scale).then(|| (whole * scale - shown).max(1.0))
}

/// One edge: its route as a line (dotted or thick as styled), an
/// arrowhead, its label, `at` placing the chart's points at `scale`.
fn edge_line(
    painter: &egui::Painter,
    theme: &Theme,
    edge: &pipeui_graph::Edge,
    route: &pipeui_graph::Route,
    (at, scale): (&dyn Fn(pipeui_graph::Point) -> Pos2, f32),
) {
    let points: Vec<Pos2> = route.points.iter().map(|point| at(*point)).collect();
    let width = if edge.stroke == EdgeStroke::Thick {
        2.5
    } else {
        1.5
    };
    let stroke = Stroke::new(width, theme.text_tertiary);
    if edge.stroke == EdgeStroke::Dotted {
        painter.extend(egui::Shape::dashed_line(
            &points,
            stroke,
            4.0 * scale,
            4.0 * scale,
        ));
    } else {
        painter.line(points.clone(), stroke);
    }
    // The first and last segments, if the route has any.
    if edge.arrows != Arrows::None {
        for end in points.windows(2).last().into_iter() {
            arrowhead(painter, stroke, end[1], end[0], scale);
        }
    }
    if edge.arrows == Arrows::Both {
        for start in points.windows(2).next().into_iter() {
            arrowhead(painter, stroke, start[0], start[1], scale);
        }
    }
    if let Some(label) = route.label.filter(|_| edge.label.is_some()) {
        let rect = Rect::from_min_max(at(label.min), at(label.max));
        painter.rect_filled(rect, 4.0 * scale, theme.inset);
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            edge.label.as_deref().unwrap_or_default(),
            theme.font(scale::sized(theme.caption_size, scale)),
            theme.text_secondary,
        );
    }
}

/// An arrowhead at `tip`, pointing away from `from`, at `scale`.
fn arrowhead(painter: &egui::Painter, stroke: Stroke, tip: Pos2, from: Pos2, scale: f32) {
    let direction = (tip - from).normalized();
    let side = vec2(-direction.y, direction.x);
    let back = tip - direction * 8.0 * scale;
    painter.add(egui::Shape::convex_polygon(
        vec![tip, back + side * 4.0 * scale, back - side * 4.0 * scale],
        stroke.color,
        Stroke::NONE,
    ));
}

#[cfg(test)]
mod tests;
