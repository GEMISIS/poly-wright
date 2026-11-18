//! Drawing a laid-out flowchart: what `view.graph` (items and their links)
//! and `view.diagram` (Mermaid) share. Nodes are cards, edges are lines
//! with arrowheads, the layout is `pipeui-graph`'s, deterministic and
//! layered. The chart is scaled (boxes and every text in them by one
//! scale) to show whole across its canvas, down to a floor where its text
//! is still readable (the theme's caption over its body size), and never
//! up.
//!
//! Each chart is laid out its author's way and turned (across for down,
//! down for across); the turned way is drawn when it hides less across at
//! the floor. Alone in a pane, the view is told the pane's share of the
//! panel's first screen ([`ViewCx::screen`]), and when both ways show whole
//! across, the one that shows the whole chart largest in that share is
//! drawn: a long chain is turned rather than drawn as a thin column in a
//! wide, short pane. The document is never changed. Height is free in
//! every canvas (see `plan`): the canvas takes the whole height of the
//! layout it draws, one that fills a pane at least its pane's, and the
//! page or panel scrolls as a whole to reach it. So at rest nothing is
//! hidden above or below.
//!
//! A chart too wide both ways is drawn at the floor from its left and
//! moved by dragging or scrolling. Each edge it runs past fades and is
//! shaded, and a band along the canvas's top, kept clear of the chart,
//! offers [`SHOW_ALL`] (the whole chart across, however small) while part
//! of it is hidden and [`BACK`] once it was moved or zoomed. With
//! `ctl.navigate` attached it can also be zoomed (pinch), out no further
//! than the whole chart. Zoomed out, the chart keeps its top where it is
//! at rest and the canvas follows its height. While the panel is open, a
//! zoomed chart keeps the layout it was zoomed in while both ways show it
//! whole across (the layout drawn last is kept in the frame's memory, not
//! in the saved state, so a chart reopened zoomed may be laid out the other
//! way); one a resize must change (the way it is drawn no longer shows it
//! whole across) starts from rest.
//!
//! A chart that opens with part of its width hidden is measured as cut
//! off for the panel's look ([`CHART`]): how much of it doesn't show, and
//! whether the whole panel's width would show it. One the user moved or
//! zoomed is not.
//!
//! ```mermaid
//! flowchart LR
//!   width[Width of the canvas] --> pick{Both ways whole across?}
//!   pick -->|no| less[The one that hides less, the author's on a tie]
//!   pick -->|yes| share{Share of the first screen known?}
//!   share -->|no| author[Author's layout]
//!   share -->|yes| larger[The layout that shows it whole largest in it]
//!   less --> canvas[Canvas as tall as the chart, and its band]
//!   larger --> canvas
//!   author --> canvas
//!   canvas --> cut[Fade and shade each edge it runs past]
//! ```

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use pipeui_graph::{Arrows, Flowchart, Measure, Shape, Size, Stroke as EdgeStroke, Tone};
use serde_json::{Value, json};

use crate::fit;
use crate::theme::Theme;
use crate::view::{ComponentState, ViewCx, ViewResponse};

mod edges;
mod laid;
mod plan;
mod scale;
mod unseen;

pub use edges::{BACK, SHOW_ALL};
pub use unseen::CHART;

/// The least height of its canvas, however small the chart.
pub const MIN_HEIGHT: f32 = 140.0;
/// The most a diagram zooms in, and the least a zoom factor is kept to
/// (a chart shown whole goes under it, see [`LEAST_ZOOM`]).
pub const ZOOM: (f32, f32) = (0.25, 4.0);
/// The least zoom a chart is kept at: showing the whole of a very big
/// chart may take it far under [`ZOOM`]'s least.
pub const LEAST_ZOOM: f32 = 0.001;
/// The space between the canvas's edge and the diagram.
pub const MARGIN: f32 = 12.0;
/// A node's least width and its height with one line.
pub const NODE: (f32, f32) = (84.0, 34.0);

/// The pan (points) and zoom saved in a component's state, the zoom
/// within [`ZOOM`].
pub fn view_of(state: &ComponentState) -> ([f32; 2], f32) {
    let (pan, zoom) = chart_view(state);
    (pan, zoom.clamp(ZOOM.0, ZOOM.1))
}

/// The pan and zoom saved for a chart: the zoom down to [`LEAST_ZOOM`],
/// where showing all of it may have put it.
pub fn chart_view(state: &ComponentState) -> ([f32; 2], f32) {
    let pan = state
        .get("pan")
        .and_then(Value::as_array)
        .and_then(|pan| Some([pan.first()?.as_f64()? as f32, pan.get(1)?.as_f64()? as f32]))
        .unwrap_or([0.0, 0.0]);
    let zoom = state
        .get("zoom")
        .and_then(Value::as_f64)
        .map_or(1.0, |zoom| (zoom as f32).clamp(LEAST_ZOOM, ZOOM.1));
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

/// What the user asked of the canvas this frame, and the chart's size and
/// place as drawn: the pan (inside what it may be) and zoom it ends in.
struct Steer {
    /// Where the room starts: the canvas's corner past its band and margin.
    inner: Pos2,
    /// The room inside the band and the margins.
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
            now = (zoom * pinch).clamp(self.lowest().min(zoom), ZOOM.1);
            if now != zoom {
                moved = true;
                want = scale::zoomed_pan(
                    (want, pointer - self.inner),
                    self.room,
                    (self.chart, self.chart.y * self.fit),
                    (self.fit * zoom, self.fit * now),
                );
            }
        }
        moved.then(|| (clamp(want, now), now))
    }

    /// The zoom where the whole chart shows, however small (never under
    /// [`LEAST_ZOOM`], nor over 1): where zooming out stops, and what "Show
    /// all" asks. Height is free, so it is judged across alone: it does not
    /// follow the canvas's height, which follows the zoom.
    fn lowest(&self) -> f32 {
        (scale::whole(self.chart.x, self.room.x) / self.fit).clamp(LEAST_ZOOM, 1.0)
    }
}

/// The margin as a vector: the canvas's corner to the room.
const MARGINS: Vec2 = Vec2::splat(MARGIN);

/// Whether the layout drawn under `id` is another than last frame's
/// (`turned` or not), remembering this one. Nothing was drawn before the
/// first frame, which is no change.
fn relaid(ui: &Ui, id: egui::Id, turned: bool) -> bool {
    let before = drawn_turned(ui, id);
    ui.data_mut(|data| data.insert_temp(id.with(TURNED), turned));
    before.is_some_and(|before| before != turned)
}

/// Whether the chart under `id` was drawn turned last frame; `None` before
/// its first.
fn drawn_turned(ui: &Ui, id: egui::Id) -> Option<bool> {
    ui.data(|data| data.get_temp(id.with(TURNED)))
}

/// Where the layout a chart was drawn in last frame is kept, under its id.
const TURNED: &str = "flow turned";

/// Draw `chart`. `keys` gives each node's reported key (the item it is),
/// by node index. Reports a click on a node (its key) and, with
/// navigation wanted, the pan and zoom the user asked for; without it, a
/// pan is kept in `state` here. While the panel is open, a zoomed chart
/// keeps its layout while both ways show it whole across; when a resize
/// must change it, the chart starts from rest.
pub fn draw(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    chart: &Flowchart,
    keys: &[String],
    state: &mut ComponentState,
) -> ViewResponse {
    let theme = cx.theme;
    let floor = scale::floor(theme);
    let laid = laid::laid(ui, theme, chart, cx.id);
    // In a panel, the width its canvas needs to show the chart whole at the
    // floor, laid out the narrower of its two ways: said to the split it is
    // in, so a pane beside it with width to spare gives it that. It depends
    // on the chart alone, never on the pane, so the layout settles.
    // With it, what a cut of it is made from (see `report_unseen`).
    let needs = crate::cutoff::here(ui).map(|here| {
        let other = laid::size_of(laid.other(ui, theme)).x;
        (
            laid::size_of(&laid.author).x.min(other) * floor + MARGIN,
            here,
        )
    });
    if let Some((needs, _)) = &needs {
        crate::view::keep_least_width(ui, cx, *needs);
    }
    let (stored, mut zoom) = chart_view(state);
    let mut stored = vec2(stored[0], stored[1]);
    let moved = stored != Vec2::ZERO || zoom != 1.0;
    // Only a zoom is a place of the person's to keep: at zoom 1 with both
    // ways whole across, a saved pan clamps to nothing (or to the margin).
    let before = drawn_turned(ui, cx.id);
    let turned = plan::turned(ui, cx, &laid, before.filter(|_| zoom != 1.0));
    let layout = if turned {
        laid.other(ui, theme)
    } else {
        &laid.author
    };
    let size = laid::size_of(layout);
    let mut out = ViewResponse::default();
    if relaid(ui, cx.id, turned) && moved {
        (stored, zoom) = (Vec2::ZERO, 1.0);
        if cx.needs.navigate {
            out.fit = true;
        } else {
            save_view(state, [0.0, 0.0], 1.0);
        }
    }
    let sizes = edges::sizes(ui);
    let gap = ui.spacing().item_spacing.x;
    let (height, band) = plan::height(ui, cx, size, zoom, sizes, gap);
    let width = ui.available_width();
    let (canvas, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
    let area = Rect::from_min_max(canvas.min + vec2(0.0, band), canvas.max);
    let room = area.size() - 2.0 * MARGINS;
    let fit = scale::fitted(floor, size.x, room.x);
    let scale = fit * zoom;
    let drawn = size * scale;
    let pan = scale::clamp_pan(stored, room, drawn);
    let steer = Steer {
        inner: area.min + MARGINS,
        room,
        chart: size,
        fit,
        now: (pan, zoom),
    };
    // The state is written (or the controller told) only by a gesture.
    if let Some((want, zoomed)) = steer.to(ui, &response, cx.needs.navigate) {
        if !cx.needs.navigate {
            save_view(state, [want.x, want.y], zoomed);
        } else if zoomed != zoom {
            out.view = Some(([want.x, want.y], zoomed));
        } else if want != stored {
            out.pan = Some([want.x - stored.x, want.y - stored.y]);
        }
    }
    ui.painter()
        .with_clip_rect(canvas)
        .rect_filled(canvas, theme.radius, theme.inset);
    let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    // Centred across while it fits, its top where it is at rest (also
    // when zoomed out), from its top-left on an axis it overflows, then
    // where the user moved it.
    let placed = scale::place(room, drawn, size.y * fit) + pan;
    let origin = area.min + MARGINS + placed;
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
    // The nodes out of view, wholly or in part.
    let mut out_of_view = 0;
    for (index, (node, rect)) in chart.nodes.iter().zip(&layout.nodes).enumerate() {
        let rect = Rect::from_min_max(at(rect.min), at(rect.max));
        out_of_view += usize::from(!area.expand(0.5).contains_rect(rect));
        let key = &keys[index];
        let picked = cx.selected.contains(key);
        let accent = tone(theme, node.tone);
        let by = node_card(ui, &painter, theme, node, rect, (picked, accent, scale));
        // A title cut under the floor is the user's zoom, not the panel's.
        if scale >= floor {
            report_cut(ui, key, by);
        }
        let hit = area.intersect(rect);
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
    let hidden = scale::hidden(room, drawn, placed, MARGIN);
    // Measured as it opens, where it is drawn (a saved pan the clamp
    // brings to nothing is at rest): a chart the user moved or zoomed is
    // not cut.
    let at_rest = pan == Vec2::ZERO && zoom == 1.0;
    if let (true, true, Some((needs, here))) = (at_rest, hidden.left || hidden.right, needs) {
        let seen = scale::seen(room.x, MARGIN);
        let measured = (drawn.x - seen, 1.0 - scale::shown(fit, size.x, seen));
        let counted = (out_of_view, chart.nodes.len());
        report_unseen(ui, here, measured, counted, (needs, width));
    }
    let radius = f32::from(theme.radius);
    let radii = (if band > 0.0 { 0.0 } else { radius }, radius);
    for fade in edges::fades(area, radii, edges::Veil::over(theme.inset), hidden) {
        painter.add(fade);
    }
    ui.painter().with_clip_rect(canvas).rect_stroke(
        canvas,
        theme.radius,
        Stroke::new(1.0, theme.hairline),
        egui::StrokeKind::Inside,
    );
    if band == 0.0 {
        return out;
    }
    let lowest = steer.lowest();
    let offer = (hidden.any(), pan != Vec2::ZERO || zoom != 1.0);
    let places = edges::band(canvas, sizes, gap).0;
    let to = match edges::buttons(ui, places, canvas, offer) {
        None => return out,
        Some(edges::Asked::Back) => 1.0,
        Some(edges::Asked::ShowAll) => lowest,
    };
    // What the button asks for; the controller is told it as one more
    // gesture when there is one.
    if !cx.needs.navigate {
        save_view(state, [0.0, 0.0], to);
    } else if to == 1.0 {
        out.fit = true;
    } else {
        out.view = Some(([0.0, 0.0], to));
    }
    out
}

/// Say that the chart drawn now opens with part of its width out of view:
/// `by` points of it, its `share` of its width, `nodes` of its `of` nodes.
/// Its canvas needs to be `needs` wide to show it whole, and is `has`
/// wide. `here` is the panel's view drawing it, as
/// [`crate::cutoff::here`] says it, with the widest a view of its panel
/// can be.
fn report_unseen(
    ui: &Ui,
    (cut, panel): (crate::cutoff::Cut, f32),
    (by, share): (f32, f32),
    (nodes, of): (usize, usize),
    (needs, has): (f32, f32),
) {
    let unseen = unseen::Unseen {
        share,
        by,
        nodes,
        of,
        needs,
        has,
        panel,
    };
    crate::cutoff::keep(ui, unseen.cut(cut));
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
