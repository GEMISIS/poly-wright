//! Edges' routes: their pieces joined across levels, attached to their
//! nodes' sides and spread apart where several meet, and the loops of
//! edges from a node to itself. Everything here is in the laid-out axes,
//! where rows run down.

use std::collections::BTreeMap;

use crate::{Direction, FLAG_NOTCH, Flowchart, Point, Rect, Shape, Size};

/// How far apart edges meeting one side of a node are, at most.
const SPREAD: f32 = 18.0;

/// How far edges meeting a flat side keep from its corners, clear of the
/// rounding the UI draws.
const CORNER: f32 = 16.0;

/// How much of a round or pointed side's half width the edges meeting it
/// spread along, so they stay near its tip.
const TIP: f32 = 0.15;

/// How far a node's first loop to itself reaches past its side, and how
/// much further each next one reaches.
const LOOP: f32 = 22.0;
const LOOP_STEP: f32 = 14.0;

/// The space between a loop and its label.
const LOOP_LABEL_GAP: f32 = 6.0;

/// Where a piece of an edge ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum End {
    /// On a node's bottom side (`true`) or top side.
    Node(usize, bool),
    /// At a point: where the edge crosses a frame.
    Point(Point),
}

/// The part of an edge within one level, top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Piece {
    /// Its upper end.
    pub(super) start: End,
    /// Its bends, top to bottom.
    pub(super) bends: Vec<Point>,
    /// Its lower end.
    pub(super) end: End,
}

/// An edge between two nodes, in pieces from top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Edge {
    /// Its pieces.
    pub(super) pieces: Vec<Piece>,
    /// Whether it runs up, so its route reads bottom to top.
    pub(super) reversed: bool,
    /// Where its label goes.
    pub(super) label: Option<Rect>,
}

/// What attaching edges to nodes needs to know.
pub(super) struct Ends<'a> {
    /// The flowchart, for the nodes' shapes.
    pub(super) chart: &'a Flowchart,
    /// Which way the diagram flows, which decides which side of a node
    /// each row meets.
    pub(super) direction: Direction,
    /// Each node's box.
    pub(super) nodes: &'a [Rect],
}

/// A route, and where its label goes.
pub(super) type Routed = (Vec<Point>, Option<Rect>);

/// One end of one piece of one edge: the edge, the piece, and whether it
/// is the piece's start.
type EndKey = (usize, usize, bool);

/// Every edge's route: `edges` joined and attached, or `loops` for an
/// edge from a node to itself.
pub(super) fn routes(
    ends: &Ends<'_>,
    edges: &[Option<Edge>],
    loops: &[Option<Routed>],
) -> Vec<Routed> {
    let attached = attach(ends, edges);
    edges
        .iter()
        .zip(loops)
        .enumerate()
        .map(|(e, (edge, looped))| match edge {
            Some(edge) => {
                let resolve = |end: End, key| match end {
                    End::Node(..) => attached[&key],
                    End::Point(point) => point,
                };
                let mut points: Vec<Point> = Vec::new();
                for (p, piece) in edge.pieces.iter().enumerate() {
                    let start = resolve(piece.start, (e, p, true));
                    let end = resolve(piece.end, (e, p, false));
                    for next in std::iter::once(start)
                        .chain(piece.bends.iter().copied())
                        .chain([end])
                    {
                        // Pieces meet where an edge crosses a frame.
                        let repeat = points.last().is_some_and(|last| {
                            (last.x - next.x).abs() + (last.y - next.y).abs() < 0.01
                        });
                        if !repeat {
                            points.push(next);
                        }
                    }
                }
                if edge.reversed {
                    points.reverse();
                }
                (points, edge.label)
            }
            None => looped.clone().unwrap_or_default(),
        })
        .collect()
}

/// Where each node end of each piece meets its node, keyed by edge,
/// piece, and whether it is the piece's start. Ends meeting one side of a
/// node are spread along it in the order of where they go next, so they
/// don't cross.
fn attach(ends: &Ends<'_>, edges: &[Option<Edge>]) -> BTreeMap<EndKey, Point> {
    // Each side's ends: where the edge goes next, and its key.
    let mut sides: BTreeMap<(usize, bool), Vec<(f32, EndKey)>> = BTreeMap::new();
    for (e, edge) in edges.iter().enumerate() {
        let Some(edge) = edge else { continue };
        for (p, piece) in edge.pieces.iter().enumerate() {
            // Every piece has a bend: its port, or the row between its ends.
            let (first, last) = (piece.bends[0], piece.bends[piece.bends.len() - 1]);
            if let End::Node(node, bottom) = piece.start {
                sides
                    .entry((node, bottom))
                    .or_default()
                    .push((first.x, (e, p, true)));
            }
            if let End::Node(node, bottom) = piece.end {
                sides
                    .entry((node, bottom))
                    .or_default()
                    .push((last.x, (e, p, false)));
            }
        }
    }
    let mut attached = BTreeMap::new();
    for ((node, bottom), mut list) in sides {
        list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let rect = ends.nodes[node];
        let side = side(ends.chart.nodes[node].shape, rect, ends.direction, bottom);
        let room = match side {
            Side::Flat(flat) => flat,
            Side::Round(..) | Side::Pointed | Side::Notch => rect.width() / 2.0 * TIP,
        };
        let count = list.len() as f32;
        let step = if count > 1.0 {
            SPREAD.min(2.0 * room / (count - 1.0))
        } else {
            0.0
        };
        for (i, (_, key)) in list.into_iter().enumerate() {
            let dx = (i as f32 - (count - 1.0) / 2.0) * step;
            attached.insert(key, side_point(side, rect, dx, bottom));
        }
    }
    attached
}

/// The outline of the side of a node that a row meets.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Side {
    /// Straight, this far either way from its center before its corners.
    Flat(f32),
    /// Part of an ellipse with these half axes, along the side and across.
    Round(f32, f32),
    /// Two edges meeting at a point: a diamond's.
    Pointed,
    /// A notch cut into it: a flag's left side.
    Notch,
}

/// The outline of `rect`'s bottom side (`bottom`) or top side, for a node of
/// `shape` in a diagram flowing in `direction`, in the laid-out axes.
fn side(shape: Shape, rect: Rect, direction: Direction, bottom: bool) -> Side {
    let (half_width, half_height) = (rect.width() / 2.0, rect.height() / 2.0);
    let turned = !direction.is_vertical();
    // A turned diagram's top side is drawn on the left, or for one flowing
    // right to left, its bottom side is.
    let left = turned && bottom == (direction == Direction::RightLeft);
    match shape {
        Shape::Circle => Side::Round(half_width, half_height),
        Shape::Diamond => Side::Pointed,
        // A stadium's ends are round, and a turned diagram's rows meet them.
        Shape::Stadium if turned => Side::Round(half_width, half_width),
        Shape::Stadium => Side::Flat((half_width - half_height).max(0.0)),
        Shape::Flag if left => Side::Notch,
        _ => Side::Flat((half_width - CORNER).max(0.0)),
    }
}

/// The point on `rect`'s bottom side (`bottom`) or top side, `dx` across
/// from its center, on the outline `side`.
fn side_point(side: Side, rect: Rect, dx: f32, bottom: bool) -> Point {
    let (half_width, half_height) = (rect.width() / 2.0, rect.height() / 2.0);
    let inset = match side {
        Side::Flat(_) => 0.0,
        Side::Round(along, across) => {
            let at = (dx / along).clamp(-1.0, 1.0);
            across * (1.0 - (1.0 - at * at).sqrt())
        }
        Side::Pointed => half_height * (dx.abs() / half_width).min(1.0),
        Side::Notch => FLAG_NOTCH * (1.0 - dx.abs() / half_width).max(0.0),
    };
    let center = rect.center();
    let y = if bottom {
        rect.max.y - inset
    } else {
        rect.min.y + inset
    };
    Point::new(center.x + dx, y)
}

/// The room to keep free right of `node` for its loops and their labels.
pub(super) fn loop_room(chart: &Flowchart, node: usize, labels: &[Option<Size>]) -> f32 {
    chart
        .edges
        .iter()
        .enumerate()
        .filter(|(_, edge)| edge.from == node && edge.to == node)
        .enumerate()
        .map(|(k, (e, _))| {
            let label = labels[e].map_or(0.0, |size| size.width + LOOP_LABEL_GAP);
            reach(k) + label + LOOP_LABEL_GAP
        })
        .fold(0.0, f32::max)
}

/// How far a node's `k`th loop reaches past its side.
fn reach(k: usize) -> f32 {
    LOOP + LOOP_STEP * k as f32
}

/// Each edge from a node to itself: a cubic Bézier curve's start, two
/// control points and end, looping out of the node's right side, and its
/// label beside the loop.
pub(super) fn loops(
    chart: &Flowchart,
    nodes: &[Rect],
    labels: &[Option<Size>],
) -> Vec<Option<Routed>> {
    let mut counts = vec![0; nodes.len()];
    chart
        .edges
        .iter()
        .enumerate()
        .map(|(e, edge)| {
            if edge.from != edge.to {
                return None;
            }
            let k = counts[edge.from];
            counts[edge.from] += 1;
            let rect = nodes[edge.from];
            let center = rect.center();
            let reach = reach(k);
            let rise = (rect.height() * 0.25).min(10.0);
            // A cubic reaches three quarters of the way to its control
            // points, so they sit a third further out than the loop does.
            let out = rect.max.x + reach * 4.0 / 3.0;
            let points = vec![
                Point::new(rect.max.x, center.y - rise),
                Point::new(out, center.y - rise - reach),
                Point::new(out, center.y + rise + reach),
                Point::new(rect.max.x, center.y + rise),
            ];
            let label = labels[e].map(|size| {
                let left = rect.max.x + reach + LOOP_LABEL_GAP;
                Rect::centered(Point::new(left + size.width / 2.0, center.y), size)
            });
            Some((points, label))
        })
        .collect()
}

#[cfg(test)]
mod tests;
