//! Edges: the layout's polylines smoothed into hairline curves, with
//! arrowheads and label chips.
//!
//! A route is smoothed as a cubic B-spline through its points, with a short
//! stub along the flow at each end, so a curve leaves and enters its nodes
//! straight and its arrowhead points squarely at the node. An edge from a
//! node to itself is the layout's one Bézier curve.

use eframe::egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, vec2,
};
use polywright_diagram::{Arrows, Edge, Point, Stroke as Line};

use super::canvas::Transform;
use super::card::font;
use crate::theme::{Palette, Text, colors, radius};

/// How far a curve runs straight along the flow at each end, at 100%.
const STUB: f32 = 10.0;

/// An arrowhead's length at 100%, and the smallest and largest it gets
/// on screen.
const ARROW: f32 = 8.0;
const ARROW_MIN: f32 = 5.0;
const ARROW_MAX: f32 = 11.0;

/// A dotted edge's dashes and gaps, on screen.
const DASH: f32 = 4.0;
const GAP: f32 = 3.0;

/// How an edge stands out this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Emphasis {
    /// Like every other edge.
    Quiet,
    /// It touches the node under the pointer.
    Hover,
    /// It touches the selected node.
    Selected,
}

impl Emphasis {
    /// The emphasis of an edge touching the selected node (`selected`) or
    /// the hovered one.
    pub(super) fn of(selected: bool, hovered: bool) -> Self {
        match (selected, hovered) {
            (true, _) => Self::Selected,
            (false, true) => Self::Hover,
            (false, false) => Self::Quiet,
        }
    }
}

/// The screen polyline of a route through `points`: smoothed, or for a
/// node's edge to itself (`looped`), its Bézier curve. `vertical` says
/// whether the diagram flows up and down.
pub(super) fn polyline(
    points: &[Point],
    looped: bool,
    vertical: bool,
    transform: &Transform,
) -> Vec<Pos2> {
    let screen: Vec<Pos2> = points.iter().map(|&point| transform.pos(point)).collect();
    if looped {
        return cubic(screen[0], screen[1], screen[2], screen[3]);
    }
    let (first, last) = (screen[0], screen[screen.len() - 1]);
    let along = if vertical {
        vec2(0.0, (last.y - first.y).signum())
    } else {
        vec2((last.x - first.x).signum(), 0.0)
    };
    let stub = along * STUB * transform.view().zoom;
    let mut control = vec![first, first + stub];
    control.extend_from_slice(&screen[1..screen.len() - 1]);
    control.extend([last - stub, last]);
    basis(&control)
}

/// A uniform cubic B-spline through `points`' ends and near the rest, as
/// d3's `curveBasis` draws it, flattened.
fn basis(points: &[Pos2]) -> Vec<Pos2> {
    let v = |point: Pos2| point.to_vec2();
    let count = points.len();
    let mut line = vec![
        points[0],
        ((v(points[0]) * 5.0 + v(points[1])) / 6.0).to_pos2(),
    ];
    for k in 2..=count {
        let (a, b) = (v(points[k - 2]), v(points[k - 1]));
        let c = v(points[k.min(count - 1)]);
        let start = line[line.len() - 1];
        let end = ((a + 4.0 * b + c) / 6.0).to_pos2();
        line.extend(
            cubic(
                start,
                ((2.0 * a + b) / 3.0).to_pos2(),
                ((a + 2.0 * b) / 3.0).to_pos2(),
                end,
            )
            .into_iter()
            .skip(1),
        );
    }
    line.push(points[count - 1]);
    line
}

/// The cubic Bézier curve from `a` to `d` through controls `b` and `c`,
/// flattened into short enough segments to look smooth.
fn cubic(a: Pos2, b: Pos2, c: Pos2, d: Pos2) -> Vec<Pos2> {
    let reach = (b - a).length() + (c - b).length() + (d - c).length();
    let steps = (reach / 6.0).clamp(2.0, 24.0) as usize;
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let point = a.to_vec2() * (u * u * u)
                + b.to_vec2() * (3.0 * u * u * t)
                + c.to_vec2() * (3.0 * u * t * t)
                + d.to_vec2() * (t * t * t);
            point.to_pos2()
        })
        .collect()
}

/// Paint `edge` along `line`, with its arrowheads, at `zoom`.
pub(super) fn paint(
    painter: &Painter,
    line: &[Pos2],
    edge: &Edge,
    emphasis: Emphasis,
    zoom: f32,
    p: &Palette,
) {
    let color = match emphasis {
        Emphasis::Quiet => p.text_tertiary,
        Emphasis::Hover => p.text_secondary,
        Emphasis::Selected => p.text,
    };
    let lift = if emphasis == Emphasis::Quiet {
        0.0
    } else {
        0.5
    };
    let (width, head) = match edge.stroke {
        Line::Thick => (2.5, 1.25),
        Line::Solid | Line::Dotted => (1.0, 1.0),
    };
    let size = (ARROW * zoom).clamp(ARROW_MIN, ARROW_MAX) * head;
    // The line stops short inside each arrowhead, so a thick line never
    // blunts its point.
    let trim = size * 0.6;
    let mut drawn = line.to_vec();
    if edge.arrows != Arrows::None {
        drawn = trim_end(&drawn, trim);
    }
    if edge.arrows == Arrows::Both {
        drawn.reverse();
        drawn = trim_end(&drawn, trim);
    }
    let stroke = Stroke::new(width + lift, color);
    if edge.stroke == Line::Dotted {
        painter.extend(Shape::dashed_line(&drawn, stroke, DASH, GAP));
    } else {
        painter.add(Shape::line(drawn, stroke));
    }
    let count = line.len();
    if edge.arrows != Arrows::None {
        arrowhead(painter, line[count - 1], line[count - 2], size, color);
    }
    if edge.arrows == Arrows::Both {
        arrowhead(painter, line[0], line[1], size, color);
    }
}

/// `line` with `length` taken off its end.
fn trim_end(line: &[Pos2], length: f32) -> Vec<Pos2> {
    let mut left = length;
    let mut kept = line.to_vec();
    while kept.len() > 1 {
        let end = kept[kept.len() - 1];
        let before = kept[kept.len() - 2];
        let segment = (end - before).length();
        if segment > left {
            let last = kept.len() - 1;
            kept[last] = end + (before - end) * (left / segment);
            break;
        }
        left -= segment;
        kept.pop();
    }
    kept
}

/// A filled arrowhead `size` long, pointing at `tip` from `from`.
fn arrowhead(painter: &Painter, tip: Pos2, from: Pos2, size: f32, color: Color32) {
    let direction = (tip - from).normalized();
    let across = direction.rot90() * size * 0.42;
    let base = tip - direction * size;
    painter.add(Shape::convex_polygon(
        vec![tip, base + across, base - across],
        color,
        Stroke::NONE,
    ));
}

/// Paint an edge's label `text` on a chip filling `rect`, at `zoom`.
pub(super) fn chip(
    ui: &Ui,
    painter: &Painter,
    text: &str,
    rect: Rect,
    zoom: f32,
    emphasis: Emphasis,
) {
    let p = colors(ui);
    let (border, color) = match emphasis {
        Emphasis::Quiet => (p.border, p.text_secondary),
        Emphasis::Hover | Emphasis::Selected => (p.border_strong, p.text),
    };
    painter.rect(
        rect,
        CornerRadius::same((f32::from(radius::TAG) * zoom).round() as u8),
        p.raised,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(text.to_string(), font(Text::Caption, zoom), color);
    let at = rect.min + (rect.size() - galley.size()) / 2.0;
    painter.galley(at, galley, color);
}

#[cfg(test)]
mod tests;
