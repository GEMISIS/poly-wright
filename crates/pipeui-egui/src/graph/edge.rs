//! Edges: the layout's polylines smoothed into hairline curves, with
//! arrowheads and label chips, and how near the pointer is to one.
//!
//! A route is smoothed as a cubic B-spline through its points, with a short
//! stub along the flow at each end, so a curve leaves and enters its nodes
//! straight and its arrowhead points squarely at the node. An edge from a
//! node to itself is the layout's one Bézier curve.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};
use pipeui_graph::{EdgeArrows, EdgeLine, EdgeStyle, Point, Rect as Box2, Route, Size};

use super::canvas::Transform;
use super::card::font;
use crate::theme::Theme;

/// How far a curve runs straight along the flow at each end, at 100%.
const STUB: f32 = 10.0;

/// An arrowhead's length at 100%.
const ARROW: f32 = 8.0;
/// The smallest an arrowhead gets on screen.
const ARROW_MIN: f32 = 5.0;
/// The largest an arrowhead gets on screen.
const ARROW_MAX: f32 = 11.0;

/// A dashed edge's dashes and gaps, on screen.
const DASH: (f32, f32) = (6.0, 4.0);
/// A dotted edge's dots and gaps, on screen.
const DOT: (f32, f32) = (2.0, 3.0);

/// How near the pointer must be to an edge, on screen, to hit it.
pub(crate) const HIT: f32 = 6.0;

/// How an edge stands out this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Emphasis {
    /// Like every other edge.
    Quiet,
    /// It touches the node under the pointer.
    Hover,
    /// It is selected, or touches a selected node.
    Selected,
}

impl Emphasis {
    /// The emphasis of an edge that is or touches something selected
    /// (`selected`), or touches the hovered node.
    pub fn of(selected: bool, hovered: bool) -> Self {
        match (selected, hovered) {
            (true, _) => Self::Selected,
            (false, true) => Self::Hover,
            (false, false) => Self::Quiet,
        }
    }
}

/// The screen polyline of a route through `points`: smoothed, or for a
/// node's edge to itself (`looped`), its Bézier curve. `vertical` says
/// whether the graph flows up and down.
pub(crate) fn polyline(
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
    let along = match vertical {
        true => vec2(0.0, (last.y - first.y).signum()),
        false => vec2((last.x - first.x).signum(), 0.0),
    };
    let stub = along * STUB * transform.zoom();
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
        let curve = cubic(
            start,
            ((2.0 * a + b) / 3.0).to_pos2(),
            ((a + 2.0 * b) / 3.0).to_pos2(),
            end,
        );
        line.extend(curve.into_iter().skip(1));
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

/// `route` moved by `by`.
pub(crate) fn shifted(route: &Route, by: Point) -> Route {
    let shift = |p: &Point| Point::new(p.x + by.x, p.y + by.y);
    Route {
        points: route.points.iter().map(shift).collect(),
        label: route.label.map(|label| Box2 {
            min: shift(&label.min),
            max: shift(&label.max),
        }),
    }
}

/// The route from `from` to `to` in a straight line between their boxes,
/// with a label the size of `label` at its middle: an edge whose ends were
/// dragged apart.
pub(crate) fn straight(from: Box2, to: Box2, label: Option<Box2>) -> Route {
    let (start, end) = (edge_point(from, to.center()), edge_point(to, from.center()));
    let middle = Point::new((start.x + end.x) / 2.0, (start.y + end.y) / 2.0);
    Route {
        points: vec![start, end],
        label: label.map(|label| Box2::centered(middle, Size::new(label.width(), label.height()))),
    }
}

/// Where the line from `rect`'s center toward `toward` leaves `rect`.
fn edge_point(rect: Box2, toward: Point) -> Point {
    let center = rect.center();
    let (dx, dy) = (toward.x - center.x, toward.y - center.y);
    let scale = |half: f32, d: f32| {
        if d == 0.0 {
            f32::INFINITY
        } else {
            half / d.abs()
        }
    };
    let t = scale(rect.width() / 2.0, dx)
        .min(scale(rect.height() / 2.0, dy))
        .min(1.0);
    Point::new(center.x + dx * t, center.y + dy * t)
}

/// How far `at` is from the polyline `line`.
pub(crate) fn distance(line: &[Pos2], at: Pos2) -> f32 {
    line.windows(2)
        .map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            let ab = b - a;
            let t = ((at - a).dot(ab) / ab.length_sq().max(f32::EPSILON)).clamp(0.0, 1.0);
            (a + ab * t).distance(at)
        })
        .fold(f32::INFINITY, f32::min)
}

/// Paint an edge drawn as `style` along `line`, with its arrowheads, at
/// `zoom`.
pub(crate) fn paint(
    painter: &Painter,
    theme: &Theme,
    line: &[Pos2],
    style: EdgeStyle,
    emphasis: Emphasis,
    zoom: f32,
) {
    let color = match emphasis {
        Emphasis::Quiet => theme.text_tertiary,
        Emphasis::Hover => theme.text_secondary,
        Emphasis::Selected => theme.accent,
    };
    let lift = match emphasis {
        Emphasis::Quiet => 0.0,
        _ => 0.5,
    };
    let (width, head) = match style.line {
        EdgeLine::Thick => (2.5, 1.25),
        EdgeLine::Solid | EdgeLine::Dashed | EdgeLine::Dotted => (1.0, 1.0),
    };
    let size = (ARROW * zoom).clamp(ARROW_MIN, ARROW_MAX) * head;
    let at_end = matches!(style.arrows, EdgeArrows::End | EdgeArrows::Both);
    let at_start = matches!(style.arrows, EdgeArrows::Start | EdgeArrows::Both);
    // The line stops short inside each arrowhead, so a thick line never
    // blunts its point.
    let trim = size * 0.6;
    let mut drawn = line.to_vec();
    if at_end {
        drawn = trim_end(&drawn, trim);
    }
    drawn.reverse();
    if at_start {
        drawn = trim_end(&drawn, trim);
    }
    let stroke = Stroke::new(width + lift, color);
    match style.line {
        EdgeLine::Dashed => painter.extend(Shape::dashed_line(&drawn, stroke, DASH.0, DASH.1)),
        EdgeLine::Dotted => painter.extend(Shape::dashed_line(&drawn, stroke, DOT.0, DOT.1)),
        EdgeLine::Solid | EdgeLine::Thick => {
            painter.add(Shape::line(drawn, stroke));
        }
    }
    let count = line.len();
    if at_end {
        arrowhead(painter, line[count - 1], line[count - 2], size, color);
    }
    if at_start {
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
pub(crate) fn chip(
    painter: &Painter,
    theme: &Theme,
    text: &str,
    rect: Rect,
    zoom: f32,
    emphasis: Emphasis,
) {
    let (border, color) = match emphasis {
        Emphasis::Quiet => (theme.border, theme.text_secondary),
        Emphasis::Hover | Emphasis::Selected => (theme.text_tertiary, theme.text),
    };
    let corner = CornerRadius::same((4.0 * zoom).round() as u8);
    let stroke = Stroke::new(1.0, border);
    painter.rect(rect, corner, theme.raised, stroke, StrokeKind::Inside);
    let galley = painter.layout_no_wrap(text.to_owned(), font(theme.caption_size, zoom), color);
    let at = rect.min + (rect.size() - galley.size()) / 2.0;
    painter.galley(at, galley, color);
}
