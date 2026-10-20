//! The graph element's edits: each one only when its `edit` flag is on and
//! its port is piped, and only where the item allows it.

use egui::{Pos2, vec2};
use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use serde_json::{Value, json};

use super::graph_tests::{
    canvas_rect, double_click_at, drag, editing, graph_payload, node_rect, three,
};
use super::*;
use crate::graph::menu::RENAME;

/// The events on `port` so far; every event is taken.
fn on(harness: &mut Harness<'static, Bench>, port: &str) -> Vec<Value> {
    take(harness)
        .into_iter()
        .filter(|event| event.1 == port)
        .map(|event| event.2)
        .collect()
}

/// The three ways an edit can be set up: allowed, not piped, and off.
fn setups(flag: &str, port: &'static str) -> [(Value, Vec<&'static str>, bool); 3] {
    [
        (json!({flag: true}), vec![port], true),
        (json!({flag: true}), vec![], false),
        (json!({flag: false}), vec![port], false),
    ]
}

/// Somewhere empty on the canvas.
fn empty_spot(harness: &Harness<'static, Bench>) -> Pos2 {
    let canvas = canvas_rect(harness);
    Pos2::new(node_rect(harness, "Alpha").center().x, canvas.top() + 12.0)
}

#[test]
fn nodes_move_only_when_allowed_and_piped() {
    for (edit, ports, allowed) in setups("move", "moved") {
        let mut harness = editing(edit, &ports);
        let (alpha, beta) = (node_rect(&harness, "Alpha"), node_rect(&harness, "Beta"));
        drag(
            &mut harness,
            alpha.center(),
            alpha.center() + vec2(0.0, 60.0),
        );
        let moved = on(&mut harness, "moved");
        match allowed {
            true => {
                assert_eq!(moved.len(), 1, "{moved:?}");
                assert_eq!(moved[0]["node"], json!("a"));
                assert!(moved[0]["y"].as_f64().unwrap() > 0.0);
                // It stays where it was dropped; the others don't move.
                assert!(node_rect(&harness, "Alpha").top() > alpha.top() + 30.0);
                assert_eq!(node_rect(&harness, "Beta"), beta);
                // A locked node doesn't move.
                let gamma = node_rect(&harness, "Gamma").center();
                drag(&mut harness, gamma, gamma + vec2(0.0, 40.0));
                assert!(on(&mut harness, "moved").is_empty());
                // New data puts it back where the data says.
                let mut next = three();
                next["nodes"][1]["label"] = json!("Beta");
                next["direction"] = json!("LR");
                next["edges"][0]["label"] = json!("calls");
                apply(
                    &mut harness,
                    vec![value("g", "value", graph_payload(&next))],
                );
                let back = node_rect(&harness, "Alpha");
                assert!((back.center().y - node_rect(&harness, "Beta").center().y).abs() < 1.0);
            }
            false => assert!(moved.is_empty()),
        }
    }
}

#[test]
fn edges_connect_only_when_allowed_and_piped() {
    for (edit, ports, allowed) in setups("connect", "connect") {
        let mut harness = editing(edit, &ports);
        let alpha = node_rect(&harness, "Alpha");
        harness.hover_at(alpha.center());
        harness.run_ok();
        let Some(handle) = harness.query_by_label("Connect from Alpha") else {
            assert!(!allowed);
            continue;
        };
        assert!(allowed);
        let handle = handle.rect().center();
        let beta = node_rect(&harness, "Beta").center();
        drag(&mut harness, handle, beta);
        assert_eq!(
            on(&mut harness, "connect"),
            [json!({"from": "a", "to": "b"})]
        );
        // Onto itself, or onto empty canvas without create: nothing.
        drag(&mut harness, handle, alpha.center());
        let spot = empty_spot(&harness);
        harness.hover_at(alpha.center());
        harness.run_ok();
        drag(&mut harness, handle, spot);
        assert!(on(&mut harness, "connect").is_empty());
        assert!(on(&mut harness, "create").is_empty());
        // The focused node shows its handle too.
        harness.remove_cursor();
        harness.get_by_label("Node Gamma").focus();
        harness.run_ok();
        harness.get_by_label("Connect from Gamma");
    }
}

#[test]
fn nodes_are_asked_for_only_when_allowed_and_piped() {
    for (edit, ports, allowed) in setups("create", "create") {
        let mut harness = editing(edit, &ports);
        let spot = empty_spot(&harness);
        double_click_at(&mut harness, spot);
        let created = on(&mut harness, "create");
        let alpha = node_rect(&harness, "Alpha");
        harness.hover_at(alpha.center());
        harness.run_ok();
        let handle = harness.query_by_label("Connect from Alpha");
        assert_eq!(handle.is_some(), allowed);
        if !allowed {
            assert!(created.is_empty());
            continue;
        }
        assert_eq!(created.len(), 1, "{created:?}");
        assert!(created[0].get("from").is_none());
        let handle = handle.unwrap().rect().center();
        drag(&mut harness, handle, spot);
        let created = on(&mut harness, "create");
        assert_eq!(created.len(), 1);
        assert_eq!(created[0]["from"], json!("a"));
        // Onto another node, without connect: nothing.
        harness.hover_at(alpha.center());
        harness.run_ok();
        let beta = node_rect(&harness, "Beta").center();
        drag(&mut harness, handle, beta);
        assert!(take(&mut harness).iter().all(|event| event.1 != "connect"));
    }
}

#[test]
fn the_selection_deletes_only_when_allowed_and_piped() {
    let everything = json!({"nodes": ["a", "c"], "edges": ["a->b#1", "bc"]});
    for (edit, ports, allowed) in setups("delete", "delete") {
        let mut harness = editing(edit, &ports);
        let center = canvas_rect(&harness).center();
        harness.hover_at(center);
        harness.key_press(egui::Key::Delete);
        harness.run_ok();
        assert!(on(&mut harness, "delete").is_empty(), "nothing selected");
        apply(
            &mut harness,
            vec![value("g", "select", Payload::json(&everything))],
        );
        harness.key_press(egui::Key::Delete);
        harness.run_ok();
        let deleted = on(&mut harness, "delete");
        if !allowed {
            assert!(deleted.is_empty());
            continue;
        }
        assert_eq!(deleted, [json!({"nodes": ["a"], "edges": ["a->b#1"]})]);
        // Only what may not be deleted: nothing.
        let kept = json!({"nodes": ["c"], "edges": ["bc"]});
        apply(
            &mut harness,
            vec![value("g", "select", Payload::json(&kept))],
        );
        harness.key_press(egui::Key::Backspace);
        harness.run_ok();
        assert!(on(&mut harness, "delete").is_empty());
        // From the keyboard, the pointer elsewhere.
        harness.remove_cursor();
        harness.get_by_label("Node Beta").click_accesskit();
        harness.run_ok();
        harness.get_by_label("Node Beta").focus();
        harness.run_ok();
        harness.key_press(egui::Key::Backspace);
        harness.run_ok();
        assert_eq!(
            on(&mut harness, "delete"),
            [json!({"nodes": ["b"], "edges": []})]
        );
        // Another widget holding the focus keeps the keys.
        harness.get_by_label("Zoom in").focus();
        harness.run_ok();
        harness.key_press(egui::Key::Delete);
        harness.run_ok();
        assert!(on(&mut harness, "delete").is_empty());
    }
}

#[test]
fn nodes_rename_only_when_allowed_and_piped() {
    for (edit, ports, allowed) in setups("rename", "rename") {
        let mut harness = editing(edit, &ports);
        let alpha = node_rect(&harness, "Alpha").center();
        double_click_at(&mut harness, alpha);
        let field = harness.query_all_by_label(RENAME).last().map(|f| f.rect());
        if !allowed {
            assert!(field.is_none());
            continue;
        }
        assert!(harness.query_by_label("Run").is_none(), "the menu closes");
        harness
            .get_all_by_label(RENAME)
            .last()
            .unwrap()
            .type_text(" one");
        harness.run_ok();
        harness.key_press(egui::Key::Enter);
        harness.run_ok();
        assert_eq!(
            on(&mut harness, "rename"),
            [json!({"node": "a", "label": "Alpha one"})]
        );
        assert!(harness.query_by_label(RENAME).is_none());
        // Escape cancels; Enter with the same name says nothing.
        double_click_at(&mut harness, alpha);
        harness
            .get_all_by_label(RENAME)
            .last()
            .unwrap()
            .type_text("x");
        harness.key_press(egui::Key::Escape);
        harness.run_ok();
        assert!(harness.query_by_label(RENAME).is_none());
        double_click_at(&mut harness, alpha);
        harness.key_press(egui::Key::Enter);
        harness.run_ok();
        assert!(on(&mut harness, "rename").is_empty());
        // A locked node can't be renamed.
        let gamma = node_rect(&harness, "Gamma").center();
        double_click_at(&mut harness, gamma);
        assert!(harness.query_by_label(RENAME).is_none());
        // Data that drops the node ends its rename.
        double_click_at(&mut harness, alpha);
        let mut fewer = three();
        fewer["nodes"].as_array_mut().unwrap().remove(0);
        fewer["edges"].as_array_mut().unwrap().remove(0);
        apply(
            &mut harness,
            vec![value("g", "value", graph_payload(&fewer))],
        );
        assert!(harness.query_by_label(RENAME).is_none());
    }
}
