//! Node cards and group frames: measured once for the layout, then painted
//! at whatever zoom the view is at.
//!
//! A node is a card: raised, outlined with a hairline, with a colored top
//! border, its label, and its text in mono. The border's color says what
//! kind of node it is (a database, a decision, a step) unless its style
//! names one. Shapes keep their meaning in the card's outline: a stadium is
//! a pill, a decision a diamond, a circle a circle, a hexagon a hexagon, a
//! database a card with a lid, and a subroutine a card with rails. A
//! diamond has no top to band, so it shows its tone as a tint of its whole
//! fill, outlined in the tone.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

use egui::epaint::PathShape;
use egui::{
    Color32, CornerRadius, FontId, Galley, Mesh, Painter, Pos2, Rect, RichText, Shadow, Shape,
    Stroke, StrokeKind, TextWrapMode, Ui, Vec2, WidgetText, pos2, vec2,
};
use pipeui_graph::{Graph, GraphMeasure, GraphNode, Layout, NodeShape, Size};

use super::canvas::Transform;
use crate::theme::Theme;

/// A card's padding beside its text.
const PAD_X: f32 = 14.0;
/// A card's padding above its text, below the colored top border.
const PAD_TOP: f32 = 11.0;
/// A card's padding below its text.
const PAD_BOTTOM: f32 = 12.0;

/// The colored top border's thickness.
const BAND: f32 = 3.0;
/// The thinnest the top border gets on screen when zoomed out.
const BAND_MIN: f32 = 2.5;

/// The space between a label and its text.
const LINE_GAP: f32 = 2.0;

/// The widest a label or text runs before it wraps.
const WRAP: f32 = 200.0;

/// The narrowest card.
const MIN_WIDTH: f32 = 112.0;

/// How much of a circle's height its tone fills at the top.
const CIRCLE_CAP: f32 = 0.1;

/// How far a diamond's fill leans to its tone at rest.
const TINT: f32 = 0.15;
/// How much further it leans under the pointer.
const TINT_LIT: f32 = 0.06;
/// How far a diamond's outline leans to its tone.
const TINT_BORDER: f32 = 0.55;

/// How far a subroutine's rails sit inside its sides.
const RAIL: f32 = 7.0;

/// How far a hexagon's points stand out from its sides.
const POINT: f32 = 12.0;

/// How far a database's lid curves down.
const LID: f32 = 5.0;

/// An edge label chip's padding.
pub(crate) const CHIP: Vec2 = Vec2::new(7.0, 3.0);

/// The shadow under a card.
const SHADOW: Color32 = Color32::from_black_alpha(24);

/// How a card is shown this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Look {
    /// Under the pointer.
    pub hovered: bool,
    /// Selected.
    pub selected: bool,
    /// Holding the keyboard focus.
    pub focused: bool,
}

/// Proportional type of `size` at `zoom`.
pub(crate) fn font(size: f32, zoom: f32) -> FontId {
    FontId::proportional(size * zoom)
}

/// What screen readers and tests call `node`.
pub(crate) fn name(node: &GraphNode) -> String {
    format!("Node {}", node.label)
}

/// The size of something the layout places, at 100%.
pub(crate) fn measure(ui: &Ui, theme: &Theme, item: GraphMeasure<'_>) -> Size {
    let to_size = |size: Vec2| Size::new(size.x, size.y);
    match item {
        GraphMeasure::Node(node) => {
            let colors = (Color32::PLACEHOLDER, Color32::PLACEHOLDER);
            let (label, text) = texts(ui.painter(), theme, node, 1.0, colors);
            box_size(node.shape, content(&label, text.as_deref()))
        }
        GraphMeasure::EdgeLabel(text) => {
            let galley = ui.painter().layout_no_wrap(
                text.to_owned(),
                font(theme.caption_size, 1.0),
                Color32::PLACEHOLDER,
            );
            to_size(galley.size() + 2.0 * CHIP)
        }
        GraphMeasure::Title(text) => {
            to_size(title(ui, theme, text, 1.0, Color32::PLACEHOLDER).size())
        }
    }
}

/// A node's label and text, laid out at `zoom` in their colors.
fn texts(
    painter: &Painter,
    theme: &Theme,
    node: &GraphNode,
    zoom: f32,
    (label, text): (Color32, Color32),
) -> (Arc<Galley>, Option<Arc<Galley>>) {
    let wrap = WRAP * zoom;
    let label = painter.layout(node.label.clone(), font(theme.body_size, zoom), label, wrap);
    let text = node.text.as_ref().map(|more| {
        painter.layout(
            more.clone(),
            FontId::monospace(theme.caption_size * zoom),
            text,
            wrap,
        )
    });
    (label, text)
}

/// The size of a label over its text.
fn content(label: &Galley, text: Option<&Galley>) -> Vec2 {
    let below = text.map_or(Vec2::ZERO, |t| vec2(t.size().x, LINE_GAP + t.size().y));
    vec2(label.size().x.max(below.x), label.size().y + below.y)
}

/// The box a node of `shape` needs around `content`, at 100%.
fn box_size(shape: NodeShape, content: Vec2) -> Size {
    let card = |extra: f32, lid: f32| {
        Size::new(
            (content.x + 2.0 * PAD_X + extra).max(MIN_WIDTH),
            BAND + PAD_TOP + lid + content.y + PAD_BOTTOM,
        )
    };
    match shape {
        // A diamond's sides pass outside the padded text's corners.
        NodeShape::Diamond => {
            let half = content / 2.0 + vec2(10.0, 6.0);
            Size::new(2.0 * half.x / 0.64, 2.0 * half.y / 0.36)
        }
        NodeShape::Circle => {
            let side = (content + vec2(20.0, 16.0)).length();
            Size::new(side, side)
        }
        NodeShape::Stadium => {
            let height = content.y + 2.0 * PAD_TOP;
            Size::new(content.x + 2.0 * PAD_X + height / 2.0, height)
        }
        NodeShape::Subroutine => card(2.0 * RAIL, 0.0),
        NodeShape::Hexagon => card(2.0 * POINT, 0.0),
        NodeShape::Cylinder => card(0.0, LID),
        NodeShape::Rect | NodeShape::Round => card(0.0, 0.0),
    }
}

/// Where a node's text starts inside `rect`, for text `size` at `zoom`.
fn text_origin(shape: NodeShape, rect: Rect, size: Vec2, zoom: f32) -> Pos2 {
    let card = |left: f32, lid: f32| rect.min + vec2(left, BAND + PAD_TOP + lid) * zoom;
    match shape {
        NodeShape::Diamond | NodeShape::Circle => rect.center() - size / 2.0,
        NodeShape::Stadium => pos2(
            rect.left() + PAD_X * zoom + rect.height() / 4.0,
            rect.center().y - size.y / 2.0,
        ),
        NodeShape::Subroutine => card(PAD_X + RAIL, 0.0),
        NodeShape::Hexagon => card(PAD_X + POINT, 0.0),
        NodeShape::Cylinder => card(PAD_X, LID),
        NodeShape::Rect | NodeShape::Round => card(PAD_X, 0.0),
    }
}

/// The color a node's top border, cap or tint takes: its style's stroke or
/// fill, or else its shape's.
pub(crate) fn tone(theme: &Theme, node: &GraphNode) -> Color32 {
    let styled = node.style.stroke.as_deref().and_then(color);
    let styled = styled.or_else(|| node.style.fill.as_deref().and_then(color));
    styled.unwrap_or(match node.shape {
        NodeShape::Rect => theme.info,
        NodeShape::Round | NodeShape::Stadium => theme.ok,
        NodeShape::Diamond => theme.warn,
        NodeShape::Circle => theme.pending,
        NodeShape::Cylinder => theme.series(3),
        NodeShape::Subroutine => theme.series(4),
        NodeShape::Hexagon => theme.accent,
    })
}

/// A CSS color: `#rgb`, `#rrggbb`, or one of a few names.
pub(crate) fn color(css: &str) -> Option<Color32> {
    let css = css.trim().to_ascii_lowercase();
    let named = match css.as_str() {
        "red" => "#e5484d",
        "orange" => "#f2994a",
        "yellow" => "#f2c94c",
        "green" => "#30a46c",
        "teal" => "#12a594",
        "blue" => "#3e7bfa",
        "purple" => "#8e4ec6",
        "pink" => "#d6409f",
        "gray" | "grey" => "#8b8d98",
        other => other,
    };
    let hex = named.strip_prefix('#')?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    let nibble = |shift: u32| ((value >> shift) & 0xf) as u8 * 17;
    let byte = |shift: u32| (value >> shift) as u8;
    match hex.len() {
        3 => Some(Color32::from_rgb(nibble(8), nibble(4), nibble(0))),
        6 => Some(Color32::from_rgb(byte(16), byte(8), byte(0))),
        _ => None,
    }
}

/// A node's outline in `rect` at `zoom`, as points around it.
fn outline(shape: NodeShape, rect: Rect, zoom: f32, radius: f32) -> Vec<Pos2> {
    match shape {
        NodeShape::Diamond => vec![
            pos2(rect.center().x, rect.top()),
            pos2(rect.right(), rect.center().y),
            pos2(rect.center().x, rect.bottom()),
            pos2(rect.left(), rect.center().y),
        ],
        NodeShape::Circle => (0..48)
            .map(|i| rect.center() + Vec2::angled(i as f32 * TAU / 48.0) * rect.width() / 2.0)
            .collect(),
        NodeShape::Hexagon => {
            let point = POINT * zoom;
            vec![
                pos2(rect.left() + point, rect.top()),
                pos2(rect.right() - point, rect.top()),
                pos2(rect.right(), rect.center().y),
                pos2(rect.right() - point, rect.bottom()),
                pos2(rect.left() + point, rect.bottom()),
                pos2(rect.left(), rect.center().y),
            ]
        }
        NodeShape::Stadium => rounded(rect, rect.height() / 2.0),
        NodeShape::Round => rounded(rect, 14.0 * zoom),
        NodeShape::Cylinder => rounded(rect, 6.0 * zoom),
        NodeShape::Rect | NodeShape::Subroutine => rounded(rect, radius * zoom),
    }
}

/// The corner radius of the shadow under a node of `shape`, or `None` for
/// a shape a rectangle's shadow doesn't fit.
fn shadow_corner(shape: NodeShape, rect: Rect, zoom: f32, radius: f32) -> Option<u8> {
    let radius = match shape {
        NodeShape::Diamond | NodeShape::Circle | NodeShape::Hexagon => return None,
        NodeShape::Stadium => rect.height() / 2.0,
        _ => radius * zoom,
    };
    Some(radius.round().min(f32::from(u8::MAX)) as u8)
}

/// A rounded rectangle's outline, clockwise from its top left corner.
fn rounded(rect: Rect, radius: f32) -> Vec<Pos2> {
    let radius = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corners = [
        (rect.left_top() + vec2(radius, radius), PI),
        (rect.right_top() + vec2(-radius, radius), PI + FRAC_PI_2),
        (rect.right_bottom() + vec2(-radius, -radius), 0.0),
        (rect.left_bottom() + vec2(radius, -radius), FRAC_PI_2),
    ];
    let steps = 8;
    corners
        .iter()
        .flat_map(|&(center, start)| {
            (0..=steps).map(move |i| {
                center + Vec2::angled(start + i as f32 / steps as f32 * FRAC_PI_2) * radius
            })
        })
        .collect()
}

/// Fill the outline `points`, which every ray from `center` crosses once,
/// with `color`.
fn fill(painter: &Painter, points: &[Pos2], center: Pos2, color: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for &point in points {
        mesh.colored_vertex(point, color);
    }
    let count = points.len() as u32;
    for i in 0..count {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % count);
    }
    painter.add(Shape::mesh(mesh));
}

/// Paint `node` in `rect`, at `zoom`, as `look` says.
pub(crate) fn paint(
    ui: &Ui,
    painter: &Painter,
    theme: &Theme,
    node: &GraphNode,
    rect: Rect,
    zoom: f32,
    look: Look,
) {
    let accent = tone(theme, node);
    let radius = f32::from(theme.radius) * 0.75;
    let rect = crisp(rect, ui.pixels_per_point());
    let points = outline(node.shape, rect, zoom, radius);
    let center = rect.center();
    let lit = look.hovered || look.selected;
    let (fill_color, border) = match (look.selected, lit) {
        (true, _) => (theme.raised_hover, Stroke::new(1.5, theme.accent)),
        (false, true) => (theme.raised_hover, Stroke::new(1.0, theme.text_tertiary)),
        (false, false) => (theme.raised, Stroke::new(1.0, theme.border)),
    };
    let (fill_color, border) = match node.shape {
        NodeShape::Diamond => tinted(theme, accent, lit, look.selected),
        _ => (fill_color, border),
    };
    if let Some(corner) = shadow_corner(node.shape, rect, zoom, radius) {
        let shadow = Shadow {
            offset: [0, 1],
            blur: 3,
            spread: 0,
            color: SHADOW,
        };
        painter.add(shadow.as_shape(rect, CornerRadius::same(corner)));
    }
    if look.selected {
        let halo: Vec<Pos2> = points
            .iter()
            .map(|&point| point + (point - center).normalized() * 3.0)
            .collect();
        painter.add(PathShape::closed_line(
            halo,
            Stroke::new(3.0, theme.accent.gamma_multiply(0.25)),
        ));
    }
    fill(painter, &points, center, fill_color);
    painter.add(PathShape::closed_line(points.clone(), border));
    marks(painter, theme, node.shape, rect, zoom, accent, &points);
    if look.focused {
        painter.rect_stroke(
            rect.expand(3.0),
            CornerRadius::same(theme.radius),
            Stroke::new(2.0, theme.accent.gamma_multiply(0.55)),
            StrokeKind::Outside,
        );
    }
    let colors = (theme.text, theme.text_tertiary);
    let (label, text) = texts(painter, theme, node, zoom, colors);
    let size = content(&label, text.as_deref());
    let at = text_origin(node.shape, rect, size, zoom);
    let label_height = label.size().y;
    painter.galley(at, label, theme.text);
    if let Some(text) = text {
        let below = at + vec2(0.0, label_height + LINE_GAP * zoom);
        painter.galley(below, text, theme.text_tertiary);
    }
}

/// A diamond's fill and outline: a tint of its tone over the card's
/// surface, a little stronger under the pointer, outlined in the tone, or
/// in the accent while it is selected.
fn tinted(theme: &Theme, tone: Color32, lit: bool, selected: bool) -> (Color32, Stroke) {
    let lean = TINT + if lit { TINT_LIT } else { 0.0 };
    let fill = theme.raised.lerp_to_gamma(tone, lean);
    let border = match selected {
        true => Stroke::new(1.5, theme.accent),
        false => Stroke::new(1.0, theme.border.lerp_to_gamma(tone, TINT_BORDER)),
    };
    (fill, border)
}

/// What tells a node's kind at a glance: the top of its outline filled in
/// its tone (a band on a card or a pill, a cap on a circle; none on a
/// diamond, whose whole fill is tinted), a database's lid and a
/// subroutine's rails.
fn marks(
    painter: &Painter,
    theme: &Theme,
    shape: NodeShape,
    rect: Rect,
    zoom: f32,
    accent: Color32,
    points: &[Pos2],
) {
    let depth = match shape {
        NodeShape::Diamond => 0.0,
        NodeShape::Circle => rect.height() * CIRCLE_CAP,
        _ => (BAND * zoom).max(BAND_MIN),
    };
    let band = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + depth));
    if depth > 0.0 {
        let clipped = painter.with_clip_rect(band.intersect(painter.clip_rect()));
        fill(&clipped, points, rect.center(), accent);
    }
    let hairline = Stroke::new(1.0, theme.border);
    match shape {
        NodeShape::Subroutine => {
            for x in [rect.left() + RAIL * zoom, rect.right() - RAIL * zoom] {
                painter.vline(x, band.bottom()..=rect.bottom(), hairline);
            }
        }
        NodeShape::Cylinder => {
            let lid_top = rect.top() + 6.0 * zoom;
            let arc: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let angle = i as f32 / 24.0 * PI;
                    pos2(
                        rect.center().x - angle.cos() * (rect.width() / 2.0),
                        lid_top + angle.sin() * LID * zoom,
                    )
                })
                .collect();
            painter.add(PathShape::line(arc, hairline));
        }
        _ => {}
    }
}

/// `rect` on whole pixels, so a hairline along its edge stays sharp.
fn crisp(rect: Rect, pixels_per_point: f32) -> Rect {
    let round = |value: f32| (value * pixels_per_point).round() / pixels_per_point;
    let half = 0.5 / pixels_per_point;
    Rect::from_min_max(
        pos2(round(rect.min.x) + half, round(rect.min.y) + half),
        pos2(round(rect.max.x) - half, round(rect.max.y) - half),
    )
}

/// A group's title: small capitals, spaced, at `zoom`.
fn title(ui: &Ui, theme: &Theme, text: &str, zoom: f32, color: Color32) -> Arc<Galley> {
    let font = font(theme.caption_size, zoom);
    let rich = RichText::new(text.to_uppercase())
        .font(font.clone())
        .extra_letter_spacing(0.6 * zoom)
        .color(color);
    WidgetText::from(rich).into_galley(ui, Some(TextWrapMode::Extend), f32::INFINITY, font)
}

/// Every group's frame, outermost first, nested frames alternating between
/// two quiet fills.
pub(crate) fn frames(
    ui: &Ui,
    painter: &Painter,
    theme: &Theme,
    graph: &Graph,
    layout: &Layout,
    transform: &Transform,
) {
    let zoom = transform.zoom();
    for (index, frame) in layout.subgraphs.iter().enumerate() {
        let Some(frame) = frame else { continue };
        let mut depth = 0;
        let mut parent = graph.groups[index].parent.as_deref();
        while let Some(outer) = parent.and_then(|id| graph.group(id)) {
            depth += 1;
            parent = graph.groups[outer].parent.as_deref();
        }
        let fill = match depth % 2 {
            0 => theme.raised.gamma_multiply(0.5),
            _ => theme.raised_hover.gamma_multiply(0.5),
        };
        let rect = crisp(transform.rect(frame.rect), ui.pixels_per_point());
        let corner = CornerRadius::same((f32::from(theme.radius) * zoom).round() as u8);
        let stroke = Stroke::new(1.0, theme.border);
        painter.rect(rect, corner, fill, stroke, StrokeKind::Middle);
        let text = graph.groups[index].title();
        let galley = title(ui, theme, text, zoom, theme.text_tertiary);
        painter.galley(transform.pos(frame.title.min), galley, theme.text_tertiary);
    }
}
