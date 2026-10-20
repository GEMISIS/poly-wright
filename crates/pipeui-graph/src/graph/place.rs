//! Laying a [`Graph`] out: the layered layout places every node, then the
//! nodes with a `position` move there and the rest follow, clear of them.
//!
//! The free nodes keep their layered places relative to each other, moved
//! by the average of the fixed nodes' moves, so they stay near what they
//! connect to. One that would overlap a fixed node, or a free node already
//! settled, steps across the flow until it is clear. An edge whose two ends
//! moved together keeps its route; any other runs straight between its
//! nodes. A group whose nodes moved together keeps its frame; any other is
//! drawn again around what is in it.

use std::collections::BTreeMap;

use super::{Graph, GraphNode, NodeShape};
use crate::layout::{PAD, TITLE_GAP, TITLE_TOP};
use crate::{
    Arrows, Edge, Flowchart, Frame, Layout, Measure, Node, Point, Rect, Route, Shape, Size, Stroke,
    Subgraph, layout,
};

/// The space a node that steps aside keeps from what it steps past.
const CLEAR: f32 = 24.0;

/// Something [`layout_graph`] needs the size of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GraphMeasure<'a> {
    /// A node's whole box: label, text, padding and shape.
    Node(&'a GraphNode),
    /// An edge label's chip.
    EdgeLabel(&'a str),
    /// A group's title.
    Title(&'a str),
}

/// Lay `graph` out, asking `measure` for the size of each node's box, each
/// edge label and each group title. The layout's nodes, edges and frames
/// are by the graph's node, edge and group indexes.
///
/// A node with a `position` has its box's top left corner there, and the
/// others are laid out around it. When a position lies left of or above
/// everything else, the whole layout moves right or down so it starts at
/// zero. An edge naming a node that isn't there, a group or parent that
/// isn't there, and groups nested in a loop are left out of the layout.
pub fn layout_graph(graph: &Graph, measure: &dyn Fn(GraphMeasure<'_>) -> Size) -> Layout {
    let (chart, edges) = chart(graph);
    let mut placed = layout(&chart, &|item| match item {
        Measure::Node(node) => measure(GraphMeasure::Node(
            &graph.nodes[chart.node(&node.id).unwrap_or_default()],
        )),
        Measure::EdgeLabel(text) => measure(GraphMeasure::EdgeLabel(text)),
        Measure::Title(text) => measure(GraphMeasure::Title(text)),
    });
    let mut routes = vec![Route::default(); graph.edges.len()];
    for (route, at) in placed.edges.drain(..).zip(edges) {
        routes[at] = route;
    }
    placed.edges = routes;
    if graph.nodes.iter().any(|node| node.position.is_some()) {
        pin(graph, &chart, &mut placed);
    }
    placed
}

/// `graph` as a flowchart, and the graph index of each of its edges.
fn chart(graph: &Graph) -> (Flowchart, Vec<usize>) {
    let groups: BTreeMap<&str, usize> = graph
        .groups
        .iter()
        .enumerate()
        .map(|(at, group)| (group.id.as_str(), at))
        .collect();
    let index = |id: &Option<String>| id.as_deref().and_then(|id| groups.get(id).copied());
    let mut parents: Vec<Option<usize>> = graph.groups.iter().map(|g| index(&g.parent)).collect();
    for at in 0..parents.len() {
        // A loop never reaches the top: cut it where it is found.
        let mut parent = parents[at];
        for _ in 0..parents.len() {
            parent = parent.and_then(|p| parents[p]);
        }
        if parent.is_some() {
            parents[at] = None;
        }
    }
    let nodes: BTreeMap<&str, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(at, node)| (node.id.as_str(), at))
        .collect();
    let mut kept = Vec::new();
    let chart = Flowchart {
        direction: graph.direction,
        nodes: graph
            .nodes
            .iter()
            .map(|node| Node {
                id: node.id.clone(),
                label: node.label.clone(),
                shape: shape(node.shape),
                tone: None,
                subgraph: index(&node.group),
                link: None,
            })
            .collect(),
        edges: graph
            .edges
            .iter()
            .enumerate()
            .filter_map(|(at, edge)| {
                let (from, to) = (
                    *nodes.get(edge.from.as_str())?,
                    *nodes.get(edge.to.as_str())?,
                );
                kept.push(at);
                Some(Edge {
                    from,
                    to,
                    label: edge.label.clone(),
                    stroke: Stroke::Solid,
                    arrows: Arrows::End,
                    length: 1,
                })
            })
            .collect(),
        subgraphs: graph
            .groups
            .iter()
            .zip(parents)
            .map(|(group, parent)| Subgraph {
                id: group.id.clone(),
                title: group.title().to_owned(),
                parent,
            })
            .collect(),
    };
    (chart, kept)
}

/// The outline the layered layout attaches edges to.
fn shape(shape: NodeShape) -> Shape {
    match shape {
        NodeShape::Rect | NodeShape::Hexagon => Shape::Box,
        NodeShape::Round => Shape::Rounded,
        NodeShape::Stadium => Shape::Stadium,
        NodeShape::Circle => Shape::Circle,
        NodeShape::Diamond => Shape::Diamond,
        NodeShape::Cylinder => Shape::Cylinder,
        NodeShape::Subroutine => Shape::Subroutine,
    }
}

/// Move the nodes with a position there, and everything else after them.
fn pin(graph: &Graph, chart: &Flowchart, placed: &mut Layout) {
    let fixed: Vec<usize> = (0..graph.nodes.len())
        .filter(|&at| graph.nodes[at].position.is_some())
        .collect();
    let to = |at: usize| {
        let position = graph.nodes[at].position.unwrap_or_default();
        let min = placed.nodes[at].min;
        Point::new(position.x - min.x, position.y - min.y)
    };
    let count = fixed.len() as f32;
    let offset = fixed.iter().fold(Point::default(), |sum, &at| {
        let by = to(at);
        Point::new(sum.x + by.x / count, sum.y + by.y / count)
    });
    let mut moves = vec![offset; graph.nodes.len()];
    let mut settled: Vec<Rect> = Vec::new();
    for &at in &fixed {
        moves[at] = to(at);
        settled.push(shift(placed.nodes[at], moves[at]));
    }
    let vertical = graph.direction.is_vertical();
    for at in (0..graph.nodes.len()).filter(|at| !fixed.contains(at)) {
        let mut rect = shift(placed.nodes[at], offset);
        while let Some(block) = settled.iter().find(|block| grow(**block).intersects(&rect)) {
            let step = if vertical {
                Point::new(block.max.x + CLEAR - rect.min.x, 0.0)
            } else {
                Point::new(0.0, block.max.y + CLEAR - rect.min.y)
            };
            rect = shift(rect, step);
            moves[at] = Point::new(moves[at].x + step.x, moves[at].y + step.y);
        }
        settled.push(rect);
    }
    let nodes: Vec<Rect> = placed
        .nodes
        .iter()
        .zip(&moves)
        .map(|(&rect, &by)| shift(rect, by))
        .collect();
    for (route, edge) in placed.edges.iter_mut().zip(&graph.edges) {
        let (Some(from), Some(to)) = (graph.node(&edge.from), graph.node(&edge.to)) else {
            continue;
        };
        if moves[from] == moves[to] {
            *route = shift_route(route, moves[from]);
        } else {
            *route = straight(nodes[from], nodes[to], route.label);
        }
    }
    placed.nodes = nodes;
    frames(chart, &moves, placed);
    settle(placed);
}

/// Move or redraw each group's frame: innermost first, each around its
/// nodes and the frames inside it.
fn frames(chart: &Flowchart, moves: &[Point], placed: &mut Layout) {
    let depth = |mut at: Option<usize>| {
        let mut depth = 0;
        while let Some(index) = at {
            depth += 1;
            at = chart.subgraphs[index].parent;
        }
        depth
    };
    let mut order: Vec<usize> = (0..chart.subgraphs.len()).collect();
    order.sort_by_key(|&at| std::cmp::Reverse(depth(Some(at))));
    // Each group's move, when everything in it moved the same way.
    let mut together: Vec<Option<Point>> = vec![None; chart.subgraphs.len()];
    for group in order {
        let Some(frame) = placed.subgraphs[group] else {
            continue;
        };
        let mut inside: Vec<Rect> = Vec::new();
        let mut moved = Vec::new();
        for (at, node) in chart.nodes.iter().enumerate() {
            if node.subgraph == Some(group) {
                inside.push(placed.nodes[at]);
                moved.push(Some(moves[at]));
            }
        }
        for (at, subgraph) in chart.subgraphs.iter().enumerate() {
            if subgraph.parent == Some(group)
                && let Some(child) = placed.subgraphs[at]
            {
                inside.push(child.rect);
                moved.push(together[at]);
            }
        }
        let first = moved[0];
        if first.is_some() && moved.iter().all(|by| *by == first) {
            let by = first.unwrap_or_default();
            together[group] = first;
            placed.subgraphs[group] = Some(Frame {
                rect: shift(frame.rect, by),
                title: shift(frame.title, by),
            });
            continue;
        }
        let bounds = inside
            .iter()
            .skip(1)
            .fold(inside[0], |all, rect| union(all, *rect));
        let band = TITLE_TOP + frame.title.height() + TITLE_GAP;
        let rect = Rect {
            min: Point::new(bounds.min.x - PAD, bounds.min.y - band),
            max: Point::new(
                bounds.max.x.max(bounds.min.x + frame.title.width()) + PAD,
                bounds.max.y + PAD,
            ),
        };
        let corner = Point::new(rect.min.x + PAD, rect.min.y + TITLE_TOP);
        placed.subgraphs[group] = Some(Frame {
            rect,
            title: Rect {
                min: corner,
                max: Point::new(
                    corner.x + frame.title.width(),
                    corner.y + frame.title.height(),
                ),
            },
        });
    }
}

/// Move everything right and down so nothing is left of or above zero,
/// and size the layout to hold it all.
fn settle(placed: &mut Layout) {
    let mut rects: Vec<Rect> = placed.nodes.clone();
    for frame in placed.subgraphs.iter().flatten() {
        rects.push(frame.rect);
    }
    for route in &placed.edges {
        rects.extend(route.label);
        rects.extend(route.points.iter().map(|&p| Rect { min: p, max: p }));
    }
    let all = rects
        .iter()
        .skip(1)
        .fold(rects[0], |all, rect| union(all, *rect));
    let by = Point::new((-all.min.x).max(0.0), (-all.min.y).max(0.0));
    if by != Point::default() {
        for rect in &mut placed.nodes {
            *rect = shift(*rect, by);
        }
        for frame in placed.subgraphs.iter_mut().flatten() {
            frame.rect = shift(frame.rect, by);
            frame.title = shift(frame.title, by);
        }
        for route in &mut placed.edges {
            *route = shift_route(route, by);
        }
    }
    placed.size = Size::new(all.max.x + by.x, all.max.y + by.y);
}

/// The route from `from` to `to` in a straight line, between their
/// outlines, with a label of `label`'s size at its middle.
fn straight(from: Rect, to: Rect, label: Option<Rect>) -> Route {
    let (start, end) = (edge_point(from, to.center()), edge_point(to, from.center()));
    let middle = Point::new((start.x + end.x) / 2.0, (start.y + end.y) / 2.0);
    Route {
        points: vec![start, end],
        label: label.map(|label| Rect::centered(middle, Size::new(label.width(), label.height()))),
    }
}

/// Where the line from `rect`'s center toward `toward` leaves `rect`.
fn edge_point(rect: Rect, toward: Point) -> Point {
    let center = rect.center();
    let (dx, dy) = (toward.x - center.x, toward.y - center.y);
    if dx == 0.0 && dy == 0.0 {
        return center;
    }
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

/// `rect` moved by `by`.
fn shift(rect: Rect, by: Point) -> Rect {
    Rect {
        min: Point::new(rect.min.x + by.x, rect.min.y + by.y),
        max: Point::new(rect.max.x + by.x, rect.max.y + by.y),
    }
}

/// `route` moved by `by`.
fn shift_route(route: &Route, by: Point) -> Route {
    Route {
        points: route
            .points
            .iter()
            .map(|p| Point::new(p.x + by.x, p.y + by.y))
            .collect(),
        label: route.label.map(|label| shift(label, by)),
    }
}

/// `rect` with room around it for what steps past it.
fn grow(rect: Rect) -> Rect {
    Rect {
        min: Point::new(rect.min.x - CLEAR, rect.min.y - CLEAR),
        max: Point::new(rect.max.x + CLEAR, rect.max.y + CLEAR),
    }
}

/// The smallest rectangle holding `a` and `b`.
fn union(a: Rect, b: Rect) -> Rect {
    Rect {
        min: Point::new(a.min.x.min(b.min.x), a.min.y.min(b.min.y)),
        max: Point::new(a.max.x.max(b.max.x), a.max.y.max(b.max.y)),
    }
}

#[cfg(test)]
mod tests;
