//! Edges' routes: their pieces joined across levels, attached to their
//! nodes' sides and spread apart where several meet, and the loops of
//! edges from a node to itself. Everything here is in the laid-out axes,
//! where rows run down.

use std::collections::BTreeMap;

use crate::{Flowchart, Point, Rect, Shape, Size};

/// How far apart edges meeting one side of a node are.
const SPREAD: f32 = 14.0;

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
    /// Whether the diagram is turned: left to right or right to left.
    pub(super) turned: bool,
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
        let shape = ends.chart.nodes[node].shape;
        let half = rect.width() * spread_share(shape);
        let count = list.len() as f32;
        let step = if count > 1.0 {
            SPREAD.min(2.0 * half / (count - 1.0))
        } else {
            0.0
        };
        for (i, (_, key)) in list.into_iter().enumerate() {
            let dx = (i as f32 - (count - 1.0) / 2.0) * step;
            attached.insert(key, side_point(shape, rect, dx, bottom, ends.turned));
        }
    }
    attached
}

/// How much of a node's half width edges may spread along.
fn spread_share(shape: Shape) -> f32 {
    match shape {
        Shape::Circle | Shape::Diamond => 0.18,
        _ => 0.32,
    }
}

/// The point on `rect`'s top or bottom side, `dx` across from its center,
/// on the outline of `shape`.
fn side_point(shape: Shape, rect: Rect, dx: f32, bottom: bool, turned: bool) -> Point {
    let half_width = rect.width() / 2.0;
    let half_height = rect.height() / 2.0;
    let inset = match shape {
        Shape::Circle => {
            let across = (dx / half_width).clamp(-1.0, 1.0);
            half_height * (1.0 - (1.0 - across * across).sqrt())
        }
        Shape::Diamond => half_height * (dx.abs() / half_width).min(1.0),
        // A stadium's ends are round, and a turned diagram's rows meet them.
        Shape::Stadium if turned => {
            let radius = half_width;
            radius - (radius * radius - dx * dx).max(0.0).sqrt()
        }
        _ => 0.0,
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
