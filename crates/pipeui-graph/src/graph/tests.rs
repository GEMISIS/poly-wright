//! The graph model: reading JSON, its checks and their errors, default edge
//! ids, and Mermaid read as a graph.

use serde_json::json;

use super::*;

/// The error reading `value` gives.
fn refused(value: Value) -> GraphError {
    Graph::from_value(value).unwrap_err()
}

#[test]
fn a_graph_reads_with_every_field_and_writes_back_the_same() {
    let value = json!({
        "direction": "LR",
        "nodes": [
            {"id": "a", "label": "A", "text": "more", "group": "g", "shape": "hexagon",
             "style": {"fill": "#fff", "stroke": "red"}, "position": {"x": 1.0, "y": 2.0},
             "data": {"k": 1}, "actions": [{"id": "run", "label": "Run"}],
             "open": {"target": "file", "path": "a.rs"}, "locked": true, "deletable": false},
            {"id": "b", "label": "B"}
        ],
        "edges": [
            {"id": "e", "from": "a", "to": "b", "label": "uses",
             "style": {"line": "dashed", "arrows": "both"}, "data": [1], "deletable": false},
            {"from": "a", "to": "b"}
        ],
        "groups": [{"id": "g", "label": "G"}, {"id": "h", "parent": "g"}]
    });
    let graph = Graph::from_value(value.clone()).unwrap();
    assert_eq!(graph.direction, Direction::LeftRight);
    assert_eq!(graph.nodes[0].shape, NodeShape::Hexagon);
    assert!(graph.nodes[0].locked && !graph.nodes[0].deletable);
    assert!(graph.nodes[1].deletable && graph.edges[1].deletable);
    assert_eq!(graph.edges[1].id, "a->b#2");
    assert_eq!(graph.edges[0].style.line, EdgeLine::Dashed);
    assert_eq!(graph.edges[1].style.arrows, EdgeArrows::End);
    assert_eq!(
        (graph.groups[0].title(), graph.groups[1].title()),
        ("G", "h")
    );
    assert_eq!((graph.node("b"), graph.node("c")), (Some(1), None));
    assert_eq!((graph.edge("a->b#2"), graph.edge("x")), (Some(1), None));
    assert_eq!((graph.group("h"), graph.group("x")), (Some(1), None));
    let mut expected = value;
    expected["edges"][1]["id"] = json!("a->b#2");
    assert_eq!(serde_json::to_value(&graph).unwrap(), expected);
    let text = serde_json::to_string(&graph).unwrap();
    assert_eq!(Graph::from_json(&text).unwrap(), graph);
}

#[test]
fn a_bare_graph_leaves_its_defaults_out() {
    let graph =
        Graph::from_json(r#"{"direction": "TB", "nodes": [{"id": "a", "label": "A"}]}"#).unwrap();
    assert_eq!(graph.direction, Direction::TopDown);
    assert_eq!(
        serde_json::to_value(&graph).unwrap(),
        json!({"direction": "TD", "nodes": [{"id": "a", "label": "A"}], "edges": []})
    );
    assert_eq!(Graph::from_json("{}").unwrap(), Graph::default());
    for (direction, text) in [(Direction::BottomUp, "BT"), (Direction::RightLeft, "RL")] {
        assert_eq!(serde_json::to_value(direction).unwrap(), json!(text));
    }
    assert!(GraphNode::default().deletable);
    assert_eq!(GraphEdge::default().style, EdgeStyle::default());
    assert_eq!(GRAPH, "application/vnd.pipeui.graph+json");
}

#[test]
fn edge_ids_count_each_pair_and_skip_ids_in_use() {
    let graph = Graph::from_value(json!({
        "nodes": [{"id": "a", "label": "A"}, {"id": "b", "label": "B"}],
        "edges": [
            {"from": "a", "to": "b"},
            {"id": "a->b#2", "from": "b", "to": "a"},
            {"from": "a", "to": "b"},
            {"from": "b", "to": "a"},
            {"from": "a", "to": "a"}
        ]
    }))
    .unwrap();
    let ids: Vec<&str> = graph.edges.iter().map(|edge| edge.id.as_str()).collect();
    assert_eq!(ids, ["a->b#1", "a->b#2", "a->b#3", "b->a#2", "a->a#1"]);
}

#[test]
fn json_errors_say_what_a_graph_is() {
    let error = Graph::from_json("{").unwrap_err();
    assert_eq!(error.pointer, "");
    assert!(error.message.starts_with("This isn't JSON: "), "{error}");
    assert_eq!(error.to_string(), error.message);
    let error = refused(json!({"nodes": [{"id": "a"}]}));
    assert!(error.message.contains("missing field `label`"), "{error}");
    assert!(
        error.message.contains("A graph is {\"direction\""),
        "{error}"
    );
    let error = refused(json!({"nodes": [], "colour": 1}));
    assert!(error.message.contains("unknown field `colour`"), "{error}");
    let error = refused(json!({"direction": "up"}));
    assert!(error.message.contains("unknown variant `up`"), "{error}");
}

#[test]
fn checks_point_at_the_problem() {
    let node = |id: &str| json!({"id": id, "label": id});
    for (value, pointer, message) in [
        (
            json!({"nodes": [node("a"), node("a")]}),
            "/nodes/1/id",
            "Another node already has the id `a`. Ids are unique.",
        ),
        (
            json!({"nodes": [node("")]}),
            "/nodes/0/id",
            "A node's `id` can't be empty.",
        ),
        (
            json!({"groups": [{"id": "g"}, {"id": "g"}]}),
            "/groups/1/id",
            "Another group already has the id `g`. Ids are unique.",
        ),
        (
            json!({"nodes": [node("a")], "edges": [
                {"id": "e", "from": "a", "to": "a"}, {"from": "a", "to": "a"},
                {"id": "e", "from": "a", "to": "a"}]}),
            "/edges/2/id",
            "Another edge already has the id `e`. Ids are unique. Leave `id` out to get \
             `from->to#n`.",
        ),
        (
            json!({"nodes": [node("a")], "edges": [{"from": "a", "to": "b"}]}),
            "/edges/0/to",
            "There is no node `b`. Add it, or fix the id.",
        ),
        (
            json!({"nodes": [{"id": "a", "label": "A", "group": "g"}]}),
            "/nodes/0/group",
            "There is no group `g`. Add it, or fix the id.",
        ),
        (
            json!({"groups": [{"id": "g", "parent": "x"}]}),
            "/groups/0/parent",
            "There is no group `x`. Add it, or fix the id.",
        ),
        (
            json!({"groups": [{"id": "g", "parent": "h"}, {"id": "h", "parent": "g"}]}),
            "/groups/0/parent",
            "Group `g` ends up inside itself. Groups nest like folders: give one of them no \
             `parent`.",
        ),
        (
            json!({"nodes": [{"id": "a", "label": "A",
                "actions": [{"id": "x", "label": "X"}, {"id": "x", "label": "Y"}]}]}),
            "/nodes/0/actions/1/id",
            "Another action already has the id `x`. Ids are unique.",
        ),
    ] {
        let error = refused(value);
        assert_eq!(
            (error.pointer.as_str(), error.message.as_str()),
            (pointer, message)
        );
        assert_eq!(error.to_string(), format!("at {pointer}: {message}"));
    }
}

#[test]
fn positions_are_finite() {
    let mut graph = Graph {
        nodes: vec![GraphNode {
            id: "a".to_owned(),
            label: "A".to_owned(),
            position: Some(Position {
                x: f32::NAN,
                y: 0.0,
            }),
            ..GraphNode::default()
        }],
        ..Graph::default()
    };
    let error = graph.check().unwrap_err();
    assert_eq!(error.pointer, "/nodes/0/position");
    graph.nodes[0].position = Some(Position {
        x: 0.0,
        y: f32::INFINITY,
    });
    assert!(graph.check().is_err());
    graph.nodes[0].position = Some(Position { x: 0.0, y: 0.0 });
    assert!(graph.check().is_ok());
}

#[test]
fn limits_hold() {
    for (list, max) in [
        ("nodes", MAX_NODES),
        ("edges", MAX_EDGES),
        ("groups", MAX_SUBGRAPHS),
    ] {
        let mut graph = Graph::default();
        match list {
            "nodes" => graph.nodes = vec![GraphNode::default(); max + 1],
            "edges" => graph.edges = vec![GraphEdge::default(); max + 1],
            _ => graph.groups = vec![GraphGroup::default(); max + 1],
        }
        let error = graph.check().unwrap_err();
        assert_eq!(error.pointer, format!("/{list}"));
        assert_eq!(
            error.message,
            format!(
                "A graph has at most {max} {list}; this one has {}. Split it.",
                max + 1
            )
        );
    }
}

#[test]
fn mermaid_reads_as_a_graph() {
    let graph = Graph::from_mermaid(
        "flowchart LR
  classDef db fill:#fd6,stroke:#a80 !important
  classDef default stroke:gray
  subgraph back [Backend]
    subgraph inner
      api[\"API<br/>node · express\"] -->|REST| db[(Postgres)]:::db
    end
  end
  web([Web]) -.-> api
  api ==> q((Queue))
  q --- d{Choose}
  d <--> s[[Sub]]
  s --> r(Round) --> f>Flag]
  web --> api
  style api fill:blue,color:#fff,bold
  style api stroke:none
  style web fill:
  click api \"./src/server.ts\" \"Serves the API\"
  click db \"https://example.com\"
  click q \"src/q.rs\"",
    )
    .unwrap();
    assert_eq!(graph.direction, Direction::LeftRight);
    let api = &graph.nodes[0];
    assert_eq!(
        (api.label.as_str(), api.text.as_deref()),
        ("API", Some("node · express"))
    );
    assert_eq!(api.group.as_deref(), Some("inner"));
    assert_eq!(
        api.style,
        NodeStyle {
            fill: Some("blue".to_owned()),
            stroke: Some("none".to_owned())
        }
    );
    assert_eq!(
        api.open,
        Some(json!({"target": "file", "path": "src/server.ts"}))
    );
    assert_eq!(api.data, Some(json!({"tooltip": "Serves the API"})));
    let db = &graph.nodes[1];
    assert_eq!(db.shape, NodeShape::Cylinder);
    assert_eq!(
        db.style,
        NodeStyle {
            fill: Some("#fd6".to_owned()),
            stroke: Some("#a80".to_owned())
        }
    );
    assert_eq!((db.open.as_ref(), db.data.as_ref()), (None, None));
    let web = &graph.nodes[2];
    assert_eq!(web.shape, NodeShape::Stadium);
    assert_eq!(web.style.stroke.as_deref(), Some("gray"));
    assert_eq!(web.style.fill, None);
    let q = &graph.nodes[3];
    assert_eq!(q.open, Some(json!({"target": "file", "path": "src/q.rs"})));
    assert_eq!(q.data, None);
    let shapes: Vec<NodeShape> = graph.nodes.iter().map(|node| node.shape).collect();
    assert_eq!(
        shapes,
        [
            NodeShape::Rect,
            NodeShape::Cylinder,
            NodeShape::Stadium,
            NodeShape::Circle,
            NodeShape::Diamond,
            NodeShape::Subroutine,
            NodeShape::Round,
            NodeShape::Rect,
        ]
    );
    let edges: Vec<(&str, EdgeLine, EdgeArrows)> = graph
        .edges
        .iter()
        .map(|edge| (edge.id.as_str(), edge.style.line, edge.style.arrows))
        .collect();
    assert_eq!(
        edges,
        [
            ("api->db#1", EdgeLine::Solid, EdgeArrows::End),
            ("web->api#1", EdgeLine::Dotted, EdgeArrows::End),
            ("api->q#1", EdgeLine::Thick, EdgeArrows::End),
            ("q->d#1", EdgeLine::Solid, EdgeArrows::None),
            ("d->s#1", EdgeLine::Solid, EdgeArrows::Both),
            ("s->r#1", EdgeLine::Solid, EdgeArrows::End),
            ("r->f#1", EdgeLine::Solid, EdgeArrows::End),
            ("web->api#2", EdgeLine::Solid, EdgeArrows::End),
        ]
    );
    assert_eq!(graph.edges[0].label.as_deref(), Some("REST"));
    assert_eq!(
        graph.groups,
        [
            GraphGroup {
                id: "back".to_owned(),
                label: Some("Backend".to_owned()),
                parent: None
            },
            GraphGroup {
                id: "inner".to_owned(),
                label: Some("inner".to_owned()),
                parent: Some("back".to_owned())
            },
        ]
    );
    // A graph from Mermaid passes its own checks.
    let value = serde_json::to_value(&graph).unwrap();
    assert_eq!(Graph::from_value(value).unwrap(), graph);
}

#[test]
fn mermaid_errors_come_through() {
    let error = Graph::from_mermaid("flowchart LR\n  a -->").unwrap_err();
    assert_eq!(error.line, 2);
}
