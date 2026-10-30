//! Drawing a laid-out flowchart: what `view.graph` (items and their links)
//! and `view.diagram` (Mermaid) share. Nodes are cards, edges are lines
//! with arrowheads, the layout is `pipeui-graph`'s, deterministic and
//! layered. The diagram fits the room, never wider; with `ctl.navigate`
//! attached it can be panned (drag) and zoomed (pinch, scroll).

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use pipeui_graph::{Arrows, Flowchart, Measure, Shape, Size, Stroke as EdgeStroke, Tone};
use serde_json::{Value, json};

use crate::fit;
use crate::theme::Theme;
use crate::view::{ComponentState, ViewCx, ViewResponse};

/// The tallest a diagram's canvas gets.
pub const MAX_HEIGHT: f32 = 480.0;
/// The shortest.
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

/// Draw `chart`. `keys` gives each node's reported key (the item it is),
/// by node index. Reports a click on a node (its key) and, with
/// navigation wanted, the pan and zoom the user asked for.
pub fn draw(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    chart: &Flowchart,
    keys: &[String],
    state: &mut ComponentState,
) -> ViewResponse {
    let theme = cx.theme;
    let layout = pipeui_graph::layout(chart, &|what| measured(ui, theme, what));
    let width = ui.available_width();
    let (pan, zoom) = view_of(state);
    // The diagram fits inside the canvas's margin on both sides.
    let fit_scale = ((width - 2.0 * MARGIN) / layout.size.width.max(1.0)).clamp(0.0, 1.0);
    let scale = fit_scale * zoom;
    let natural_height = layout.size.height * scale;
    let height = if cx.needs.navigate {
        MAX_HEIGHT.min(layout.size.height.max(MIN_HEIGHT))
    } else {
        natural_height.clamp(MIN_HEIGHT, MAX_HEIGHT)
    };
    let (canvas, response) = ui.allocate_exact_size(
        vec2(width, height),
        if cx.needs.navigate {
            Sense::click_and_drag()
        } else {
            Sense::click()
        },
    );
    let mut out = ViewResponse::default();
    if cx.needs.navigate {
        let drag = response.drag_delta();
        if drag != vec2(0.0, 0.0) {
            out.pan = Some([drag.x, drag.y]);
        }
        let zoomed = if response.hovered() {
            ui.input(|input| input.zoom_delta())
        } else {
            1.0
        };
        if (zoomed - 1.0).abs() > f32::EPSILON {
            out.zoom = Some(zoomed);
        }
    }
    let painter = ui.painter().with_clip_rect(canvas);
    painter.rect_filled(canvas, theme.radius, theme.inset);
    painter.rect_stroke(
        canvas,
        theme.radius,
        Stroke::new(1.0, theme.hairline),
        egui::StrokeKind::Inside,
    );
    // Centered in the canvas while it fits, then where the user panned it.
    let drawn = vec2(layout.size.width, layout.size.height) * scale;
    let room = canvas.size() - vec2(2.0 * MARGIN, 2.0 * MARGIN);
    let centered = ((room - drawn) / 2.0).max(vec2(0.0, 0.0));
    let origin = canvas.min + vec2(pan[0], pan[1]) + vec2(MARGIN, MARGIN) + centered;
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
            theme.font(theme.caption_size),
            theme.text_tertiary,
        );
    }
    for (edge, route) in chart.edges.iter().zip(&layout.edges) {
        edge_line(&painter, theme, edge, route, &at);
    }
    for (index, (node, rect)) in chart.nodes.iter().zip(&layout.nodes).enumerate() {
        let rect = Rect::from_min_max(at(rect.min), at(rect.max));
        let key = &keys[index];
        let picked = cx.selected.contains(key);
        let accent = tone(theme, node.tone);
        node_card(ui, &painter, theme, node, rect, (picked, accent, scale));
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
    out
}

/// One node: a card, its shape's silhouette, its title (and subtitle).
fn node_card(
    ui: &Ui,
    painter: &egui::Painter,
    theme: &Theme,
    node: &pipeui_graph::Node,
    rect: Rect,
    look: (bool, Option<Color32>, f32),
) {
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
    let size = (theme.body_size * scale.max(0.6)).max(9.0);
    let (title, _) = fit::line(ui, node.title(), theme.font(size), rect.width() - 8.0);
    let sub = node.subtitle().map(|text| {
        fit::line(
            ui,
            text,
            theme.font((size - 2.0).max(8.0)),
            rect.width() - 8.0,
        )
        .0
    });
    let total = title.size().y + sub.as_ref().map_or(0.0, |sub| sub.size().y + 2.0);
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
                top + title_height + 2.0,
            ),
            sub,
            theme.text_tertiary,
        );
    }
}

/// One edge: its route as a line (dotted or thick as styled), an
/// arrowhead, its label.
fn edge_line(
    painter: &egui::Painter,
    theme: &Theme,
    edge: &pipeui_graph::Edge,
    route: &pipeui_graph::Route,
    at: &dyn Fn(pipeui_graph::Point) -> Pos2,
) {
    let points: Vec<Pos2> = route.points.iter().map(|point| at(*point)).collect();
    let width = if edge.stroke == EdgeStroke::Thick {
        2.5
    } else {
        1.5
    };
    let stroke = Stroke::new(width, theme.text_tertiary);
    if edge.stroke == EdgeStroke::Dotted {
        painter.extend(egui::Shape::dashed_line(&points, stroke, 4.0, 4.0));
    } else {
        painter.line(points.clone(), stroke);
    }
    // The first and last segments, if the route has any.
    if edge.arrows != Arrows::None {
        for end in points.windows(2).last().into_iter() {
            arrowhead(painter, stroke, end[1], end[0]);
        }
    }
    if edge.arrows == Arrows::Both {
        for start in points.windows(2).next().into_iter() {
            arrowhead(painter, stroke, start[0], start[1]);
        }
    }
    if let Some(label) = route.label.filter(|_| edge.label.is_some()) {
        let rect = Rect::from_min_max(at(label.min), at(label.max));
        painter.rect_filled(rect, 4.0, theme.inset);
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            edge.label.as_deref().unwrap_or_default(),
            theme.font(theme.caption_size),
            theme.text_secondary,
        );
    }
}

/// An arrowhead at `tip`, pointing away from `from`.
fn arrowhead(painter: &egui::Painter, stroke: Stroke, tip: Pos2, from: Pos2) {
    let direction = (tip - from).normalized();
    let side = vec2(-direction.y, direction.x);
    let back = tip - direction * 8.0;
    painter.add(egui::Shape::convex_polygon(
        vec![tip, back + side * 4.0, back - side * 4.0],
        stroke.color,
        Stroke::NONE,
    ));
}

#[cfg(test)]
mod tests;
