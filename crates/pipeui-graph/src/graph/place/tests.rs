//! Laying graphs out: the layered layout by the graph's indexes, fixed
//! positions, nodes stepping clear of them, straight edges, redrawn frames,
//! and graphs that never passed the checks.

use serde_json::json;

use super::*;
use crate::{Direction, GraphEdge, Position};

/// Boxes 80 by 40 (a hexagon 100 wide), and text 7 points a character.
fn measure(item: GraphMeasure<'_>) -> Size {
    match item {
        GraphMeasure::Node(node) if node.shape == NodeShape::Hexagon => Size::new(100.0, 40.0),
        GraphMeasure::Node(_) => Size::new(80.0, 40.0),
        GraphMeasure::EdgeLabel(text) | GraphMeasure::Title(text) => {
            Size::new(7.0 * text.len() as f32, 16.0)
        }
    }
}

/// The graph `value` describes, checked.
fn graph(value: serde_json::Value) -> Graph {
    Graph::from_value(value).unwrap()
}

/// `node` with its id as its label, and `position` if given.
fn node(id: &str, position: Option<(f32, f32)>) -> serde_json::Value {
    let mut node = json!({"id": id, "label": id});
    if let Some((x, y)) = position {
        node["position"] = json!({"x": x, "y": y});
    }
    node
}

/// Whether any two of `rects` overlap.
fn overlapping(rects: &[Rect]) -> bool {
    rects
        .iter()
        .enumerate()
        .any(|(i, a)| rects.iter().skip(i + 1).any(|b| a.intersects(b)))
}

#[test]
fn without_positions_it_is_the_layered_layout() {
    let graph = graph(json!({
        "direction": "LR",
        "nodes": [node("a", None), {"id": "b", "label": "b", "shape": "hexagon", "group": "g"},
                  {"id": "c", "label": "c", "shape": "round"}, {"id": "d", "label": "d", "shape": "stadium"},
                  {"id": "e", "label": "e", "shape": "circle"}, {"id": "f", "label": "f", "shape": "diamond"},
                  {"id": "h", "label": "h", "shape": "cylinder"}, {"id": "i", "label": "i", "shape": "subroutine"}],
        "edges": [{"from": "a", "to": "b", "label": "uses"}, {"from": "b", "to": "c"}],
        "groups": [{"id": "g", "label": "Group"}, {"id": "empty"}]
    }));
    let placed = layout_graph(&graph, &measure);
    assert_eq!(placed.nodes.len(), 8);
    assert_eq!(placed.nodes[1].width(), 100.0);
    assert!(placed.nodes[0].max.x < placed.nodes[1].min.x);
    assert!(placed.edges[0].label.is_some() && placed.edges[1].label.is_none());
    assert!(placed.subgraphs[0].is_some() && placed.subgraphs[1].is_none());
    let (chart, _) = chart(&graph);
    let shapes: Vec<Shape> = chart.nodes.iter().map(|node| node.shape).collect();
    assert_eq!(
        shapes,
        [
            Shape::Box,
            Shape::Box,
            Shape::Rounded,
            Shape::Stadium,
            Shape::Circle,
            Shape::Diamond,
            Shape::Cylinder,
            Shape::Subroutine,
        ]
    );
    assert_eq!(
        placed,
        layout(&chart, &|item| match item {
            Measure::Node(node) => measure(GraphMeasure::Node(
                &graph.nodes[chart.node(&node.id).unwrap()]
            )),
            Measure::EdgeLabel(text) => measure(GraphMeasure::EdgeLabel(text)),
            Measure::Title(text) => measure(GraphMeasure::Title(text)),
        })
    );
}

#[test]
fn one_fixed_node_moves_everything_with_it() {
    let free = graph(json!({
        "nodes": [node("a", None), node("b", None)],
        "edges": [{"from": "a", "to": "b", "label": "x"}, {"from": "a", "to": "a"}],
        "groups": [{"id": "g"}]
    }));
    let mut fixed = free.clone();
    fixed.nodes[0].position = Some(Position { x: 400.0, y: 300.0 });
    let (before, after) = (
        layout_graph(&free, &measure),
        layout_graph(&fixed, &measure),
    );
    assert_eq!(after.nodes[0].min, Point::new(400.0, 300.0));
    let by = Point::new(400.0 - before.nodes[0].min.x, 300.0 - before.nodes[0].min.y);
    assert_eq!(after.nodes[1], shift(before.nodes[1], by));
    assert_eq!(after.edges[0], shift_route(&before.edges[0], by));
    assert_eq!(after.edges[1], shift_route(&before.edges[1], by));
    assert!(after.size.width >= after.nodes[1].max.x && after.size.height >= after.nodes[1].max.y);
    assert_eq!(after.subgraphs, [None]);
}

#[test]
fn free_nodes_step_clear_of_fixed_ones() {
    for direction in ["TD", "LR"] {
        // `b` would land right where `a` is pinned.
        let free = graph(json!({
            "direction": direction,
            "nodes": [node("a", None), node("b", None), node("c", None)],
            "edges": [{"from": "a", "to": "b", "label": "go"}, {"from": "b", "to": "c"}]
        }));
        let before = layout_graph(&free, &measure);
        let mut fixed = free.clone();
        let spot = before.nodes[1].min;
        fixed.nodes[0].position = Some(Position {
            x: spot.x,
            y: spot.y,
        });
        fixed.nodes[2].position = Some(Position {
            x: before.nodes[2].min.x,
            y: before.nodes[2].min.y,
        });
        let after = layout_graph(&fixed, &measure);
        assert!(!overlapping(&after.nodes), "{direction}: {:?}", after.nodes);
        let vertical = direction == "TD";
        if vertical {
            assert!(after.nodes[1].min.x >= after.nodes[0].max.x + CLEAR);
        } else {
            assert!(after.nodes[1].min.y >= after.nodes[0].max.y + CLEAR);
        }
        // Its edges now run straight, the label at the middle.
        let route = &after.edges[0];
        assert_eq!(route.points.len(), 2);
        let label = route.label.unwrap();
        assert_eq!((label.width(), label.height()), (14.0, 16.0));
        let middle = Point::new(
            (route.points[0].x + route.points[1].x) / 2.0,
            (route.points[0].y + route.points[1].y) / 2.0,
        );
        assert_eq!(label.center(), middle);
        assert_eq!(after.edges[1].label, None);
    }
}

#[test]
fn straight_edges_leave_their_nodes_outlines() {
    let rect = Rect::centered(Point::new(0.0, 0.0), Size::new(80.0, 40.0));
    assert_eq!(edge_point(rect, Point::new(0.0, 0.0)), Point::new(0.0, 0.0));
    assert_eq!(
        edge_point(rect, Point::new(0.0, 100.0)),
        Point::new(0.0, 20.0)
    );
    assert_eq!(
        edge_point(rect, Point::new(-100.0, 0.0)),
        Point::new(-40.0, 0.0)
    );
    assert_eq!(
        edge_point(rect, Point::new(100.0, 100.0)),
        Point::new(20.0, 20.0)
    );
    assert_eq!(
        edge_point(rect, Point::new(10.0, 0.0)),
        Point::new(10.0, 0.0)
    );
    let other = Rect::centered(Point::new(200.0, 0.0), Size::new(80.0, 40.0));
    let route = straight(rect, other, None);
    assert_eq!(
        route.points,
        [Point::new(40.0, 0.0), Point::new(160.0, 0.0)]
    );
    assert_eq!(route.label, None);
    assert_eq!(union(rect, other).max, Point::new(240.0, 20.0));
}

#[test]
fn a_position_left_of_everything_moves_it_all_right() {
    let graph = graph(json!({
        "nodes": [node("a", Some((-50.0, -20.0))), node("b", Some((100.0, 100.0)))],
        "edges": [{"from": "a", "to": "b"}]
    }));
    let placed = layout_graph(&graph, &measure);
    assert_eq!(placed.nodes[0].min, Point::new(0.0, 0.0));
    assert_eq!(placed.nodes[1].min, Point::new(150.0, 120.0));
    assert_eq!(placed.size, Size::new(230.0, 160.0));
    for point in &placed.edges[0].points {
        assert!(point.x >= 0.0 && point.y >= 0.0);
    }
}

#[test]
fn groups_move_with_their_nodes_or_are_drawn_again() {
    let graph = graph(json!({
        "nodes": [
            {"id": "a", "label": "a", "group": "inner", "position": {"x": 300.0, "y": 300.0}},
            {"id": "b", "label": "b", "group": "inner"},
            {"id": "c", "label": "c", "group": "outer", "position": {"x": 0.0, "y": 0.0}},
            {"id": "d", "label": "d", "group": "still"},
            {"id": "e", "label": "e", "group": "mixed", "position": {"x": 600.0, "y": 0.0}},
            {"id": "f", "label": "f", "group": "mixed", "position": {"x": 600.0, "y": 400.0}}
        ],
        "edges": [{"from": "a", "to": "b"}, {"from": "c", "to": "a"}, {"from": "c", "to": "d"}],
        "groups": [
            {"id": "outer", "label": "Outer"},
            {"id": "inner", "label": "Inner", "parent": "outer"},
            {"id": "still", "parent": "outer"},
            {"id": "mixed", "parent": "top"},
            {"id": "top"},
            {"id": "empty"}
        ]
    }));
    let placed = layout_graph(&graph, &measure);
    assert!(!overlapping(&placed.nodes[..6]), "{:?}", placed.nodes);
    let frame = |at: usize| placed.subgraphs[at].unwrap();
    for (group, nodes) in [
        (0, &[0, 1, 2, 3][..]),
        (1, &[0, 1]),
        (3, &[4, 5]),
        (4, &[4, 5]),
    ] {
        for &node in nodes {
            assert!(
                frame(group).rect.contains(&placed.nodes[node]),
                "{group} {node}"
            );
        }
        assert!(frame(group).rect.contains(&frame(group).title));
    }
    assert!(frame(0).rect.contains(&frame(1).rect));
    assert!(frame(4).rect.contains(&frame(3).rect));
    assert_eq!(frame(1).title.height(), 16.0);
    assert_eq!(placed.subgraphs[5], None);
}

#[test]
fn graphs_that_never_passed_the_checks_still_lay_out() {
    let mut graph = graph(json!({
        "nodes": [node("a", Some((100.0, 100.0))), node("b", None)],
        "edges": [{"from": "a", "to": "b"}],
        "groups": [{"id": "g"}, {"id": "h"}, {"id": "k"}]
    }));
    graph.edges.push(GraphEdge {
        id: "lost".to_owned(),
        from: "a".to_owned(),
        to: "nowhere".to_owned(),
        ..GraphEdge::default()
    });
    graph.edges.push(GraphEdge {
        id: "lost too".to_owned(),
        from: "nowhere".to_owned(),
        to: "a".to_owned(),
        ..GraphEdge::default()
    });
    graph.groups[0].parent = Some("h".to_owned());
    graph.groups[1].parent = Some("g".to_owned());
    graph.groups[2].parent = Some("g".to_owned());
    graph.nodes[1].group = Some("k".to_owned());
    graph.nodes[0].group = Some("missing".to_owned());
    let (chart, kept) = chart(&graph);
    assert_eq!(kept, [0]);
    let parents: Vec<Option<usize>> = chart.subgraphs.iter().map(|s| s.parent).collect();
    assert_eq!(parents, [None, Some(0), Some(0)]);
    assert_eq!(chart.nodes[0].subgraph, None);
    let placed = layout_graph(&graph, &measure);
    assert_eq!(placed.edges.len(), 3);
    assert_eq!(placed.edges[2], Route::default());
    assert_eq!(placed.edges[1], Route::default());
    assert_eq!(placed.nodes[0].min, Point::new(100.0, 100.0));
    assert_eq!(Graph::default().direction, Direction::TopDown);
    assert_eq!(layout_graph(&Graph::default(), &measure), Layout::default());
}
