//! The graph element: drawing, selection, clicks, the node menu, focus and
//! the keyboard.

use egui::{Modifiers, Pos2, Rect};
use egui_kittest::kittest::{NodeT, Queryable};
use pipeui_core::compile::Edge;
use pipeui_core::doc::PortRef;
use pipeui_core::payload::{Payload, Signal};
use pipeui_core::wellknown::{GRAPH, OPEN};
use pipeui_graph::{Direction, Point, Rect as Box2};
use serde_json::{Value, json};

use super::*;
use crate::graph::canvas::{self, FIT, Transform, View, ZOOM_IN, ZOOM_OUT};
use crate::graph::menu::OPEN as OPEN_ITEM;
use crate::graph::{CANT, Selection, card, count, edge, handle_pos, read};

/// The graph most tests draw: three nodes in a row, left to right.
pub(crate) fn three() -> Value {
    json!({"direction": "LR", "nodes": [
        {"id": "a", "label": "Alpha", "text": "entry", "actions": [{"id": "run", "label": "Run"}],
         "open": {"target": "file", "path": "src/a.rs"}},
        {"id": "b", "label": "Beta", "text": "more"},
        {"id": "c", "label": "Gamma", "locked": true, "deletable": false,
         "actions": [{"id": "zap", "label": "Zap"}]}
    ], "edges": [
        {"from": "a", "to": "b", "label": "uses"},
        {"id": "bc", "from": "b", "to": "c", "deletable": false}
    ]})
}

/// `graph` as a graph+json payload.
pub(crate) fn graph_payload(graph: &Value) -> Payload {
    Payload::json_as(decode::mime(GRAPH), graph)
}

/// A harness drawing the graph element `element` (id `g`) with its emit
/// `ports` piped somewhere.
pub(crate) fn piped(element: Value, ports: &[&str]) -> Harness<'static, Bench> {
    let mut doc = compiled(element);
    doc.edges = ports
        .iter()
        .map(|port| Edge {
            from: PortRef::new("g", port),
            to: PortRef::new("sink", "in"),
            collect: false,
            debounce_ms: None,
            min_interval_ms: None,
            pointer: String::new(),
            fast: false,
        })
        .collect();
    bench(PanelView::new(&doc), StandaloneHost::default())
}

/// A harness drawing `three` with `edit` and `ports` piped.
pub(crate) fn editing(edit: Value, ports: &[&str]) -> Harness<'static, Bench> {
    let mut harness = piped(
        json!({"kind": "graph", "id": "g", "edit": edit, "height": 400}),
        ports,
    );
    apply(
        &mut harness,
        vec![value("g", "value", graph_payload(&three()))],
    );
    harness
}

/// Node `label`'s box on screen.
pub(crate) fn node_rect(harness: &Harness<'static, Bench>, label: &str) -> Rect {
    harness.get_by_label(&format!("Node {label}")).rect()
}

/// The canvas on screen.
pub(crate) fn canvas_rect(harness: &Harness<'static, Bench>) -> Rect {
    harness.get_by_label_contains("Graph, ").rect()
}

/// Release the primary button at `pos`, the pointer staying there.
pub(crate) fn release_at(harness: &mut Harness<'static, Bench>, pos: Pos2) {
    harness.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    harness.run_ok();
}

/// Drag from `from` to `to` and let go there.
pub(crate) fn drag(harness: &mut Harness<'static, Bench>, from: Pos2, to: Pos2) {
    harness.hover_at(from);
    harness.run_ok();
    harness.drag_at(from);
    harness.run_ok();
    for step in 1..=4 {
        harness.hover_at(from + (to - from) * (step as f32 / 4.0));
        harness.run_ok();
    }
    release_at(harness, to);
}

/// Double click at `pos`.
pub(crate) fn double_click_at(harness: &mut Harness<'static, Bench>, pos: Pos2) {
    // A step takes two quarter-second passes, longer than a double
    // click's gap.
    harness
        .ctx
        .options_mut(|options| options.input_options.max_double_click_delay = 1.0);
    harness.hover_at(pos);
    harness.run_ok();
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        harness.step();
    }
    harness.run_ok();
}

/// A click event as the graph emits it.
pub(crate) fn clicked(on: &str, hit: Option<&str>) -> Value {
    let mut event = pointer("click", hit.map(|id| json!(id)));
    event["value"] = json!({"on": on});
    event
}

/// Whether node `label` is selected, as screen readers see it.
fn selected(harness: &Harness<'static, Bench>, label: &str) -> bool {
    harness
        .get_by_label(&format!("Node {label}"))
        .accesskit_node()
        .toggled()
        == Some(egui::accesskit::Toggled::True)
}

#[test]
fn a_graph_draws_from_its_source_its_value_or_says_why_not() {
    let mut harness = harness(json!({"kind": "graph", "id": "g",
        "source": "flowchart TD\n  subgraph outer [Outer]\n    subgraph inner [Inner]\n      ui[UI] --> core((Core))\n    end\n  end\n  core -.-> db[(DB)]\n  core ==> sub[[Sub]]\n  core <--> d{Choose}\n  core --- r(Round)\n  core --> s([Pill])\n  d --> d\n  style ui stroke:#f66\n  style r fill:#0a0"}));
    harness.get_by_label("Node UI");
    harness.get_by_label("Node Choose").click_accesskit();
    harness.run_ok();
    harness.get_by_label("Node Choose").hover();
    harness.run_ok();
    take(&mut harness);
    harness.get_by_label("Graph, 7 nodes and 7 edges");
    apply(
        &mut harness,
        vec![value(
            "g",
            "value",
            typed("text/plain", "graph LR\n  x --> y"),
        )],
    );
    harness.get_by_label("Node x");
    let hexagon = json!({"direction": "BT", "nodes": [
        {"id": "h", "label": "Hex", "shape": "hexagon", "style": {"fill": "purple"}},
        {"id": "k", "label": "Kept", "position": {"x": 10, "y": 10}, "group": "g1"}
    ], "edges": [{"from": "h", "to": "k", "style": {"line": "dashed", "arrows": "start"}}],
       "groups": [{"id": "g1", "label": "One"}, {"id": "empty"}]});
    apply(
        &mut harness,
        vec![value("g", "value", graph_payload(&hexagon))],
    );
    harness.get_by_label("Node Hex");
    apply(
        &mut harness,
        vec![value(
            "g",
            "value",
            graph_payload(&json!({"nodes": [{"id": "x"}]})),
        )],
    );
    harness.get_by_label_contains(CANT);
    apply(
        &mut harness,
        vec![value("g", "value", typed("application/json", "{"))],
    );
    harness.get_by_label_contains(CANT);
    apply(
        &mut harness,
        vec![value("g", "value", typed("text/plain", "sequenceDiagram"))],
    );
    harness.get_by_label_contains(CANT);
    let mut empty = super::harness(json!({"kind": "graph", "id": "g"}));
    empty.get_by_label("Graph, 0 nodes and 0 edges");
    assert!(take(&mut empty).is_empty());
    let mut fixed = super::harness(
        json!({"kind": "graph", "id": "g", "height": 200, "source": "graph RL\n  a --> b"}),
    );
    assert_eq!(canvas_rect(&fixed).height(), 200.0);
    fixed.set_pixels_per_point(2.0);
    fixed.run_ok();
    fixed.get_by_label("Node a");
}

#[test]
fn clicks_select_and_open_the_node_menu() {
    let mut harness = editing(json!({}), &[]);
    harness.get_by_label("Node Alpha").click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [
            ev("g", "select", json!({"nodes": ["a"], "edges": []})),
            ev("g", "click", clicked("node", Some("a"))),
        ]
    );
    assert!(selected(&harness, "Alpha"));
    harness.get_by_label("Run").click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [ev("g", "action", json!({"node": "a", "action": "run"}))]
    );
    assert!(harness.query_by_label("Run").is_none());
    // The same node again: no new selection, but a click and the menu.
    harness.get_by_label("Node Alpha").click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [ev("g", "click", clicked("node", Some("a")))]
    );
    harness.get_by_label(OPEN_ITEM).click();
    harness.run_ok();
    let events = std::mem::take(&mut harness.state_mut().events);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].port, "open");
    assert_eq!(events[0].signal.mime.essence(), OPEN);
    assert_eq!(
        events[0].signal.as_json().unwrap(),
        json!({"target": "file", "path": "src/a.rs"})
    );
    // Shift adds and removes, with no menu.
    harness
        .get_by_label("Node Beta")
        .click_modifiers(Modifiers::SHIFT);
    harness.run_ok();
    let events = take(&mut harness);
    assert_eq!(
        events[0],
        ev("g", "select", json!({"nodes": ["a", "b"], "edges": []}))
    );
    assert_eq!(events[1].2["modifiers"]["shift"], json!(true));
    harness
        .get_by_label("Node Beta")
        .click_modifiers(Modifiers::COMMAND);
    harness.run_ok();
    assert_eq!(
        take(&mut harness)[0],
        ev("g", "select", json!({"nodes": ["a"], "edges": []}))
    );
    // Gamma sits at the right: its menu opens on its left.
    harness.get_by_label("Node Gamma").click();
    harness.run_ok();
    take(&mut harness);
    assert!(harness.get_by_label("Zap").rect().right() < node_rect(&harness, "Gamma").left());
    // An edge, between Alpha and Beta.
    let (a, b) = (node_rect(&harness, "Alpha"), node_rect(&harness, "Beta"));
    let middle = Pos2::new((a.right() + b.left()) / 2.0, a.center().y);
    click_at(&mut harness, middle);
    assert_eq!(
        take(&mut harness),
        [
            ev("g", "select", json!({"nodes": [], "edges": ["a->b#1"]})),
            ev("g", "click", clicked("edge", Some("a->b#1"))),
        ]
    );
    assert!(harness.query_by_label("Zap").is_none());
    // The background, with shift: the selection stays.
    let corner = canvas_rect(&harness).min + egui::vec2(6.0, 6.0);
    harness.hover_at(corner);
    harness.event(egui::Event::PointerButton {
        pos: corner,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::SHIFT,
    });
    harness.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    harness.event(egui::Event::PointerButton {
        pos: corner,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::SHIFT,
    });
    harness.run_ok();
    harness.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    let events = take(&mut harness);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].2["value"], json!({"on": "background"}));
    // Without: it clears.
    click_at(&mut harness, corner);
    assert_eq!(
        take(&mut harness),
        [
            ev("g", "select", json!({"nodes": [], "edges": []})),
            ev("g", "click", clicked("background", None)),
        ]
    );
    // Again: nothing to clear, still a click.
    click_at(&mut harness, corner);
    assert_eq!(
        take(&mut harness),
        [ev("g", "click", clicked("background", None))]
    );
}

#[test]
fn select_and_focus_arrive_on_ports() {
    let mut harness = editing(json!({}), &[]);
    let select = Payload::json(&json!({"nodes": ["b", "ghost"], "edges": ["bc"]}));
    apply(&mut harness, vec![value("g", "select", select.clone())]);
    assert!(selected(&harness, "Beta"));
    // The same value again changes nothing the user did since.
    harness.get_by_label("Node Alpha").click();
    harness.run_ok();
    apply(&mut harness, vec![value("g", "select", select)]);
    assert!(selected(&harness, "Alpha"));
    assert!(!selected(&harness, "Beta"));
    apply(
        &mut harness,
        vec![value("g", "select", Payload::text("not a selection"))],
    );
    assert!(!selected(&harness, "Alpha"));
    take(&mut harness);
    // Zoom in, then focus Gamma: it comes to the canvas's centre.
    for _ in 0..3 {
        harness.get_by_label(ZOOM_IN).click();
        harness.run_ok();
    }
    let canvas = canvas_rect(&harness);
    apply(
        &mut harness,
        vec![Update::Port {
            node: "g".into(),
            port: "focus".into(),
            signal: Signal::Event(Payload::text(" c ")),
        }],
    );
    let gamma = node_rect(&harness, "Gamma");
    assert!(
        (gamma.center() - canvas.center()).length() < 1.0,
        "{gamma:?}"
    );
    // An unknown node, or a stream's end, leaves the view.
    apply(
        &mut harness,
        vec![
            Update::Port {
                node: "g".into(),
                port: "focus".into(),
                signal: Signal::Event(Payload::text("ghost")),
            },
            Update::Port {
                node: "g".into(),
                port: "other".into(),
                signal: Signal::Event(Payload::text("a")),
            },
        ],
    );
    assert_eq!(node_rect(&harness, "Gamma"), gamma);
    // New data keeps the selection that is still there.
    harness.get_by_label("Node Beta").click_accesskit();
    harness.run_ok();
    let mut fewer = three();
    fewer["nodes"].as_array_mut().unwrap().remove(0);
    fewer["edges"].as_array_mut().unwrap().remove(0);
    apply(
        &mut harness,
        vec![value("g", "value", graph_payload(&fewer))],
    );
    assert!(selected(&harness, "Beta"));
    assert!(take(&mut harness).iter().all(|event| event.1 != "delete"));
}

#[test]
fn the_keyboard_moves_between_nodes_and_opens_the_menu() {
    let mut harness = editing(json!({}), &[]);
    harness.get_by_label("Node Alpha").focus();
    harness.run_ok();
    harness.key_press(egui::Key::ArrowRight);
    harness.run_ok();
    assert!(harness.get_by_label("Node Beta").is_focused());
    harness.key_press(egui::Key::ArrowLeft);
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    assert_eq!(
        take(&mut harness)[0],
        ev("g", "select", json!({"nodes": ["a"], "edges": []}))
    );
    harness.get_by_label("Run");
    harness.key_press(egui::Key::Escape);
    harness.run_ok();
    assert!(harness.query_by_label("Run").is_none());
    // A node off the canvas comes into view when it takes the focus.
    for _ in 0..4 {
        harness.get_by_label(ZOOM_IN).click();
        harness.run_ok();
    }
    let canvas = canvas_rect(&harness);
    harness.get_by_label("Node Gamma").focus();
    harness.run_ok();
    let gamma = node_rect(&harness, "Gamma");
    assert!(
        (gamma.center() - canvas.center()).length() < 1.0,
        "{gamma:?}"
    );
    // Escape with no menu open is left alone.
    harness.key_press(egui::Key::Escape);
    harness.run_ok();
    let left = take(&mut harness);
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn the_view_pans_zooms_and_fits() {
    let mut harness = editing(json!({}), &[]);
    let before = node_rect(&harness, "Alpha");
    harness.get_by_label(ZOOM_IN).click();
    harness.run_ok();
    assert!(node_rect(&harness, "Alpha").width() > before.width());
    harness.get_by_label(ZOOM_OUT).click();
    harness.run_ok();
    for _ in 0..6 {
        harness.get_by_label(ZOOM_OUT).click();
        harness.run_ok();
    }
    assert!(node_rect(&harness, "Alpha").width() < before.width());
    harness.get_by_label(FIT).click();
    harness.run_ok();
    assert_eq!(node_rect(&harness, "Alpha"), before);
    // Dragging the background pans; dragging a node that can't move does too.
    let canvas = canvas_rect(&harness);
    let from = canvas.min + egui::vec2(10.0, 10.0);
    drag(&mut harness, from, from + egui::vec2(40.0, 0.0));
    let panned = node_rect(&harness, "Alpha");
    assert!((panned.left() - before.left() - 40.0).abs() < 1.0);
    let gamma = node_rect(&harness, "Gamma").center();
    drag(&mut harness, gamma, gamma + egui::vec2(0.0, 30.0));
    assert!(node_rect(&harness, "Alpha").top() > panned.top() + 20.0);
    // ⌘-scroll zooms around the pointer.
    harness.hover_at(canvas.center());
    harness.event(egui::Event::Zoom(1.5));
    harness.run_ok();
    assert!(node_rect(&harness, "Alpha").width() > before.width());
    // A double click on the background fits again.
    double_click_at(&mut harness, from);
    assert_eq!(node_rect(&harness, "Alpha"), before);
    // New data keeps the view, unless `fit` asks.
    harness.get_by_label(ZOOM_IN).click();
    harness.run_ok();
    let zoomed = node_rect(&harness, "Alpha");
    let mut more = three();
    more["nodes"][1]["label"] = json!("Beta 2");
    apply(
        &mut harness,
        vec![value("g", "value", graph_payload(&more))],
    );
    assert_eq!(node_rect(&harness, "Alpha"), zoomed);
    let mut fitting = harness_fit();
    let fitted = node_rect(&fitting, "Alpha");
    fitting.get_by_label(ZOOM_IN).click();
    fitting.run_ok();
    apply(
        &mut fitting,
        vec![value("g", "value", graph_payload(&more))],
    );
    assert_eq!(node_rect(&fitting, "Alpha"), fitted);
    take(&mut harness);
}

/// A harness drawing `three` with `fit` on.
fn harness_fit() -> Harness<'static, Bench> {
    let mut harness = super::harness(json!({"kind": "graph", "id": "g", "fit": true}));
    apply(
        &mut harness,
        vec![value("g", "value", graph_payload(&three()))],
    );
    harness
}

#[test]
fn the_pieces_measure_and_place() {
    assert_eq!(count(1, "node"), "1 node");
    assert_eq!(count(2, "edge"), "2 edges");
    let rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(10.0, 20.0));
    assert_eq!(
        handle_pos(rect, Direction::LeftRight),
        Pos2::new(10.0, 10.0)
    );
    assert_eq!(handle_pos(rect, Direction::RightLeft), Pos2::new(0.0, 10.0));
    assert_eq!(handle_pos(rect, Direction::TopDown), Pos2::new(5.0, 20.0));
    assert_eq!(handle_pos(rect, Direction::BottomUp), Pos2::new(5.0, 0.0));
    assert_eq!(card::color("#fff"), Some(egui::Color32::WHITE));
    assert_eq!(card::color(" Grey "), card::color("#8b8d98"));
    for name in [
        "red", "orange", "yellow", "green", "teal", "blue", "pink", "gray",
    ] {
        assert!(card::color(name).is_some(), "{name}");
    }
    assert_eq!(card::color("#12"), None);
    assert_eq!(card::color("#ggg"), None);
    assert_eq!(card::color("tomato"), None);
    let line = [Pos2::new(0.0, 0.0), Pos2::new(10.0, 0.0)];
    assert_eq!(edge::distance(&line, Pos2::new(5.0, 3.0)), 3.0);
    assert_eq!(
        edge::distance(&line[..1], Pos2::new(5.0, 3.0)),
        f32::INFINITY
    );
    let unit = Box2 {
        min: Point::new(0.0, 0.0),
        max: Point::new(10.0, 10.0),
    };
    let same = edge::straight(unit, unit, None);
    assert_eq!(same.points, [Point::new(5.0, 5.0), Point::new(5.0, 5.0)]);
    let view = View {
        zoom: 2.0,
        pan: egui::vec2(10.0, 0.0),
    };
    let transform = Transform::new(rect, view);
    assert_eq!(
        transform.point(Pos2::new(30.0, 40.0)),
        Point::new(10.0, 20.0)
    );
    assert_eq!(
        canvas::zoom_at(view, rect, Pos2::ZERO, 99.0).zoom,
        canvas::MAX_ZOOM
    );
    let mut selection = Selection::default();
    selection.pick("a", false, false);
    selection.pick("e", true, true);
    selection.pick("a", true, false);
    assert_eq!(
        selection,
        Selection {
            nodes: Vec::new(),
            edges: vec!["e".into()]
        }
    );
    assert_eq!(read(None, None).unwrap().nodes.len(), 0);
}
