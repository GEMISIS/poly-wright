//! Node cards and subgraph frames: measured once for the layout, then
//! painted at whatever zoom the view is at.
//!
//! A node is a card: raised, outlined with a hairline, with a colored top
//! border, its title, and its subtitle in mono. The border's color says
//! what kind of node it is (a database, a decision, a step) unless the
//! source styled it. Shapes keep their meaning in the card's outline: a
//! stadium is a pill with a colored dot, a decision a diamond, a circle a
//! circle, a database a card with a lid, a subroutine a card with rails,
//! and a flag a card with a notch. A diamond has no top to band, so it
//! shows its tone as a tint of its whole fill, outlined in the tone.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

use eframe::egui::{
    Color32, CornerRadius, FontId, Galley, Mesh, Painter, Pos2, Rect, RichText, Shadow, Shape,
    Stroke, StrokeKind, TextWrapMode, Ui, Vec2, WidgetText, epaint::PathShape, pos2, vec2,
};
use polywright_diagram::{
    FLAG_NOTCH, Flowchart, Layout, Measure, Node, Shape as Outline, Size, Tone as Hue,
};

use super::canvas::Transform;
use crate::theme::palette::MONOGRAM_HUES;
use crate::theme::{Palette, Text, colors, radius};

/// A card's padding: beside its text, above it (below the colored top
/// border) and below it.
const PAD_X: f32 = 14.0;
const PAD_TOP: f32 = 11.0;
const PAD_BOTTOM: f32 = 12.0;

/// The colored top border's thickness, and the thinnest it gets on screen
/// when zoomed out.
const BAND: f32 = 3.0;
const BAND_MIN: f32 = 2.5;

/// The space between a title and its subtitle.
const LINE_GAP: f32 = 2.0;

/// The widest a title or subtitle runs before it wraps.
const WRAP: f32 = 200.0;

/// The narrowest card.
const MIN_WIDTH: f32 = 112.0;

/// How much of a circle's height its tone fills at the top: a cap, the
/// way a card's top border shows it.
const CIRCLE_CAP: f32 = 0.1;

/// How far a diamond's fill leans to its tone, in light and in dark, at
/// rest; under the pointer it leans [`TINT_LIT`] further. Dark surfaces
/// need more of the tone to show it; the text stays the body color either
/// way, so it reads in both themes.
const TINT_LIGHT: f32 = 0.13;
const TINT_DARK: f32 = 0.16;
const TINT_LIT: f32 = 0.06;

/// How far a diamond's outline leans to its tone.
const TINT_BORDER: f32 = 0.55;

/// How far a subroutine's rails sit inside its sides.
const RAIL: f32 = 7.0;

/// How far a database's lid curves down.
const LID: f32 = 5.0;

/// An edge label chip's padding.
pub(super) const CHIP: Vec2 = Vec2::new(7.0, 3.0);

/// How a card is shown this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct State {
    /// Under the pointer.
    pub(super) hovered: bool,
    /// Selected, its details open.
    pub(super) selected: bool,
    /// Holding the keyboard focus.
    pub(super) focused: bool,
}

/// `style` at `zoom`.
pub(super) fn font(style: Text, zoom: f32) -> FontId {
    let font = style.font();
    FontId::new(font.size * zoom, font.family)
}

/// What screen readers and tests call `node`: its label's lines, joined.
pub(super) fn name(node: &Node) -> String {
    node.label.replace('\n', ", ")
}

/// The size of something the layout places, at 100%.
pub(super) fn measure(ui: &Ui, item: Measure<'_>) -> Size {
    let to_size = |size: Vec2| Size::new(size.x, size.y);
    match item {
        Measure::Node(node) => {
            let (title, subtitle) = texts(
                ui.painter(),
                node,
                1.0,
                (Color32::PLACEHOLDER, Color32::PLACEHOLDER),
            );
            box_size(node.shape, content(&title, subtitle.as_deref()))
        }
        Measure::EdgeLabel(text) => {
            let galley = ui.painter().layout_no_wrap(
                text.to_string(),
                font(Text::Caption, 1.0),
                Color32::PLACEHOLDER,
            );
            to_size(galley.size() + 2.0 * CHIP)
        }
        Measure::Title(text) => to_size(title(ui, text, 1.0, Color32::PLACEHOLDER).size()),
    }
}

/// A node's title and subtitle, laid out at `zoom` in their colors.
fn texts(
    painter: &Painter,
    node: &Node,
    zoom: f32,
    (title, subtitle): (Color32, Color32),
) -> (Arc<Galley>, Option<Arc<Galley>>) {
    let wrap = WRAP * zoom;
    let title = painter.layout(
        node.title().to_string(),
        font(Text::BodyStrong, zoom),
        title,
        wrap,
    );
    let subtitle = node.subtitle().map(|text| {
        painter.layout(
            text.to_string(),
            font(Text::MonoSmall, zoom),
            subtitle,
            wrap,
        )
    });
    (title, subtitle)
}

/// The size of a title over its subtitle.
fn content(title: &Galley, subtitle: Option<&Galley>) -> Vec2 {
    let below = subtitle.map_or(Vec2::ZERO, |s| vec2(s.size().x, LINE_GAP + s.size().y));
    vec2(title.size().x.max(below.x), title.size().y + below.y)
}

/// The box a node of `shape` needs around `content`, at 100%.
fn box_size(shape: Outline, content: Vec2) -> Size {
    let card = |extra: f32, lid: f32| {
        Size::new(
            (content.x + 2.0 * PAD_X + extra).max(MIN_WIDTH),
            BAND + PAD_TOP + lid + content.y + PAD_BOTTOM,
        )
    };
    match shape {
        // A diamond's sides pass outside the padded text's corners.
        Outline::Diamond => {
            let half = content / 2.0 + vec2(10.0, 6.0);
            Size::new(2.0 * half.x / 0.64, 2.0 * half.y / 0.36)
        }
        Outline::Circle => {
            let side = (content + vec2(20.0, 16.0)).length();
            Size::new(side, side)
        }
        Outline::Stadium => {
            let height = content.y + 2.0 * PAD_TOP;
            Size::new(content.x + 2.0 * PAD_X + height / 2.0, height)
        }
        Outline::Subroutine => card(2.0 * RAIL, 0.0),
        Outline::Flag => card(FLAG_NOTCH, 0.0),
        Outline::Cylinder => card(0.0, LID),
        Outline::Box | Outline::Rounded => card(0.0, 0.0),
    }
}

/// Where a node's text starts inside `rect`, for text `size` at `zoom`.
fn text_origin(shape: Outline, rect: Rect, size: Vec2, zoom: f32) -> Pos2 {
    let card = |left: f32, lid: f32| rect.min + vec2(left, BAND + PAD_TOP + lid) * zoom;
    match shape {
        Outline::Diamond | Outline::Circle => rect.center() - size / 2.0,
        Outline::Stadium => pos2(
            rect.left() + PAD_X * zoom + rect.height() / 4.0,
            rect.center().y - size.y / 2.0,
        ),
        Outline::Subroutine => card(PAD_X + RAIL, 0.0),
        Outline::Flag => card(PAD_X + FLAG_NOTCH, 0.0),
        Outline::Cylinder => card(PAD_X, LID),
        Outline::Box | Outline::Rounded => card(PAD_X, 0.0),
    }
}

/// The color a node's top border, dot or cap takes: its style's tone, or
/// else its shape's.
pub(super) fn tone(p: &Palette, dark: bool, node: &Node) -> Color32 {
    let hue = |index: usize| MONOGRAM_HUES[index][usize::from(!dark)].1;
    match (node.tone, node.shape) {
        (Some(Hue::Red), _) => p.accent,
        (Some(Hue::Orange), _) | (None, Outline::Cylinder) => hue(0),
        (Some(Hue::Yellow), _) | (None, Outline::Diamond) => p.warning,
        (Some(Hue::Green), _) | (None, Outline::Rounded | Outline::Stadium) => p.secondary,
        (Some(Hue::Blue), _) | (None, Outline::Box) => p.info,
        (Some(Hue::Purple), _) | (None, Outline::Circle) => hue(3),
        (None, Outline::Subroutine) => hue(4),
        (None, Outline::Flag) => hue(5),
    }
}

/// `node`'s outline in `rect` at `zoom`, as points around it.
fn outline(shape: Outline, rect: Rect, zoom: f32) -> Vec<Pos2> {
    match shape {
        Outline::Diamond => vec![
            pos2(rect.center().x, rect.top()),
            pos2(rect.right(), rect.center().y),
            pos2(rect.center().x, rect.bottom()),
            pos2(rect.left(), rect.center().y),
        ],
        Outline::Circle => (0..48)
            .map(|i| rect.center() + Vec2::angled(i as f32 * TAU / 48.0) * rect.width() / 2.0)
            .collect(),
        Outline::Flag => vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
            pos2(rect.left() + FLAG_NOTCH * zoom, rect.center().y),
        ],
        Outline::Stadium => rounded(rect, rect.height() / 2.0),
        Outline::Rounded => rounded(rect, 14.0 * zoom),
        Outline::Cylinder => rounded(rect, 6.0 * zoom),
        Outline::Box | Outline::Subroutine => rounded(rect, f32::from(radius::CONTROL) * zoom),
    }
}

/// The corner radius of the shadow under a node of `shape`, or `None` for
/// a shape a rectangle's shadow doesn't fit.
fn shadow_corner(shape: Outline, rect: Rect, zoom: f32) -> Option<u8> {
    let radius = match shape {
        Outline::Diamond | Outline::Circle => return None,
        Outline::Stadium => rect.height() / 2.0,
        _ => f32::from(radius::CONTROL) * zoom,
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

/// Paint `node` in `rect`, at `zoom`, as `state` says.
pub(super) fn paint(ui: &Ui, painter: &Painter, node: &Node, rect: Rect, zoom: f32, state: State) {
    let p = colors(ui);
    let accent = tone(p, ui.visuals().dark_mode, node);
    let rect = crisp(rect, ui.pixels_per_point());
    let points = outline(node.shape, rect, zoom);
    let center = rect.center();
    let lit = state.hovered || state.selected;
    let (fill_color, border) = match (state.selected, lit) {
        (true, _) => (p.raised_hover, Stroke::new(1.5, p.accent)),
        (false, true) => (p.raised_hover, Stroke::new(1.0, p.border_strong)),
        (false, false) => (p.raised, Stroke::new(1.0, p.border)),
    };
    let (fill_color, border) = match node.shape {
        Outline::Diamond => tinted(p, ui.visuals().dark_mode, accent, lit, state.selected),
        _ => (fill_color, border),
    };
    // In light, a whisper of shadow lifts the boxy shapes.
    if let Some(corner) = shadow_corner(node.shape, rect, zoom) {
        let shadow = Shadow {
            offset: [0, 1],
            blur: 3,
            spread: 0,
            color: p.card_shadow,
        };
        painter.add(shadow.as_shape(rect, CornerRadius::same(corner)));
    }
    if state.selected {
        let halo: Vec<Pos2> = points
            .iter()
            .map(|&point| point + (point - center).normalized() * 3.0)
            .collect();
        painter.add(PathShape::closed_line(
            halo,
            Stroke::new(3.0, p.accent.gamma_multiply(0.25)),
        ));
    }
    fill(painter, &points, center, fill_color);
    painter.add(PathShape::closed_line(points.clone(), border));
    marks(painter, node.shape, rect, zoom, accent, &points, p);
    if state.focused {
        painter.rect_stroke(
            rect.expand(3.0),
            CornerRadius::same(radius::CONTROL + 3),
            Stroke::new(2.0, p.accent.gamma_multiply(0.55)),
            StrokeKind::Outside,
        );
    }
    let (title, subtitle) = texts(painter, node, zoom, (p.text, p.text_tertiary));
    let size = content(&title, subtitle.as_deref()) * zoom;
    let at = text_origin(node.shape, rect, size, zoom);
    let title_height = title.size().y;
    painter.galley(at, title, p.text);
    if let Some(subtitle) = subtitle {
        painter.galley(
            at + vec2(0.0, title_height + LINE_GAP * zoom),
            subtitle,
            p.text_tertiary,
        );
    }
}

/// A diamond's fill and outline: a tint of its tone over the card's
/// surface, a little stronger under the pointer, outlined in the tone, or
/// in the accent while it is selected.
pub(super) fn tinted(
    p: &Palette,
    dark: bool,
    tone: Color32,
    lit: bool,
    selected: bool,
) -> (Color32, Stroke) {
    let lean = match dark {
        true => TINT_DARK,
        false => TINT_LIGHT,
    } + if lit { TINT_LIT } else { 0.0 };
    let fill = p.raised.lerp_to_gamma(tone, lean);
    let border = match selected {
        true => Stroke::new(1.5, p.accent),
        false => Stroke::new(1.0, p.border.lerp_to_gamma(tone, TINT_BORDER)),
    };
    (fill, border)
}

/// What tells a node's kind at a glance, the same way on every shape but
/// the diamond, whose whole fill is tinted: the top of its outline filled
/// in its tone, a band on a card or a pill and a cap on a circle; and a
/// database's lid and a subroutine's rails.
fn marks(
    painter: &Painter,
    shape: Outline,
    rect: Rect,
    zoom: f32,
    accent: Color32,
    points: &[Pos2],
    p: &Palette,
) {
    let depth = match shape {
        Outline::Diamond => 0.0,
        Outline::Circle => rect.height() * CIRCLE_CAP,
        _ => (BAND * zoom).max(BAND_MIN),
    };
    let band = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + depth));
    if depth > 0.0 {
        let clipped = painter.with_clip_rect(band.intersect(painter.clip_rect()));
        fill(&clipped, points, rect.center(), accent);
    }
    let hairline = Stroke::new(1.0, p.border);
    match shape {
        Outline::Subroutine => {
            for x in [rect.left() + RAIL * zoom, rect.right() - RAIL * zoom] {
                painter.vline(x, (band.bottom())..=rect.bottom(), hairline);
            }
        }
        Outline::Cylinder => {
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

/// A subgraph's title: small capitals, spaced, at `zoom`.
fn title(ui: &Ui, text: &str, zoom: f32, color: Color32) -> Arc<Galley> {
    let style = Text::Label;
    let rich = RichText::new(text.to_uppercase())
        .font(font(style, zoom))
        .extra_letter_spacing(style.letter_spacing() * zoom)
        .color(color);
    WidgetText::from(rich).into_galley(
        ui,
        Some(TextWrapMode::Extend),
        f32::INFINITY,
        font(style, zoom),
    )
}

/// Every subgraph's frame, outermost first, nested frames alternating
/// between two quiet fills.
pub(super) fn frames(
    ui: &Ui,
    painter: &Painter,
    chart: &Flowchart,
    layout: &Layout,
    transform: &Transform,
) {
    let p = colors(ui);
    let zoom = transform.view().zoom;
    for (index, frame) in layout.subgraphs.iter().enumerate() {
        let Some(frame) = frame else { continue };
        let mut depth = 0;
        let mut parent = chart.subgraphs[index].parent;
        while let Some(outer) = parent {
            depth += 1;
            parent = chart.subgraphs[outer].parent;
        }
        let fill = if depth % 2 == 0 { p.base } else { p.sidebar };
        let rect = crisp(transform.rect(frame.rect), ui.pixels_per_point());
        let corner = CornerRadius::same((f32::from(radius::CARD) * zoom).round() as u8);
        painter.rect(
            rect,
            corner,
            fill,
            Stroke::new(1.0, p.border),
            StrokeKind::Middle,
        );
        let galley = title(ui, &chart.subgraphs[index].title, zoom, p.text_tertiary);
        painter.galley(transform.pos(frame.title.min), galley, p.text_tertiary);
    }
}

#[cfg(test)]
mod tests;
