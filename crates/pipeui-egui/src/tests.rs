//! The shared bench every element test draws through, and the completeness
//! test.

use std::collections::BTreeMap;
use std::sync::Arc;

use egui_kittest::Harness;
use pipeui_core::catalog::Catalog;
use pipeui_core::compile::Compiled;
use pipeui_core::diag::Report;
use pipeui_core::engine::{ElementEvent, Update};
use pipeui_core::payload::{Payload, Signal};
use serde_json::{Value, json};

use super::*;

mod animation_tests;
mod bounds_tests;
mod controls_tests;
mod data_tests;
mod editing;
mod form_tests;
mod graph_edit_tests;
mod graph_tests;
mod grid_tests;
mod kind_form_tests;
mod lanes_tests;
mod layout_tests;
mod live;
mod live_input_tests;
mod live_view_tests;
mod media_tests;
mod overflow_tests;
mod picker_tests;
mod polish_tests;
mod raster_tests;
mod recipe_tests;
mod subject_tests;
mod text_tests;
mod tree_tests;

/// A panel under test, its host, and every event it emitted.
pub(crate) struct Bench {
    pub view: PanelView,
    pub host: StandaloneHost,
    pub events: Vec<ElementEvent>,
}

/// A document with `ui` as its element tree.
pub(crate) fn compiled(ui: Value) -> Compiled {
    compiled_doc(json!({"pipeui": 1, "id": "t", "title": "T", "ui": ui}))
}

/// A compiled document, with no graph.
pub(crate) fn compiled_doc(doc: Value) -> Compiled {
    Compiled {
        doc: pipeui_core::doc::parse_value(&doc).unwrap(),
        nodes: BTreeMap::new(),
        edges: Vec::new(),
        order: Vec::new(),
        open_targets: Vec::new(),
        warnings: Report::new(),
    }
}

/// A harness drawing `ui`.
pub(crate) fn harness(ui: Value) -> Harness<'static, Bench> {
    bench(PanelView::new(&compiled(ui)), StandaloneHost::default())
}

/// A harness drawing `view` with `host`.
pub(crate) fn bench(view: PanelView, host: StandaloneHost) -> Harness<'static, Bench> {
    sized(view, host, egui::vec2(800.0, 600.0))
}

/// A harness of `size` drawing `view` with `host`.
pub(crate) fn sized(
    view: PanelView,
    host: StandaloneHost,
    size: egui::Vec2,
) -> Harness<'static, Bench> {
    let mut harness = Harness::builder()
        .with_size(size)
        .with_max_steps(64)
        .build_ui_state(
            |ui, bench: &mut Bench| {
                let events = bench.view.show(ui, &mut bench.host);
                bench.events.extend(events);
            },
            Bench {
                view,
                host,
                events: Vec::new(),
            },
        );
    harness
        .ctx
        .all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
    harness.run_ok();
    harness
}

/// A value for `node.port`.
pub(crate) fn value(node: &str, port: &str, payload: Payload) -> Update {
    Update::Port {
        node: node.to_owned(),
        port: port.to_owned(),
        signal: Signal::Value(payload),
    }
}

/// A payload of `mime` holding `text`.
pub(crate) fn typed(mime: &str, text: &str) -> Payload {
    Payload::new(decode::mime(mime), Arc::from(text.as_bytes()))
}

/// Apply `updates` and settle.
pub(crate) fn apply(harness: &mut Harness<'static, Bench>, updates: Vec<Update>) {
    harness.state_mut().view.apply(updates);
    harness.run_ok();
}

/// Every event so far as `(node, port, value)`: JSON as JSON, text as a
/// string; the list is emptied.
pub(crate) fn take(harness: &mut Harness<'static, Bench>) -> Vec<(String, String, Value)> {
    std::mem::take(&mut harness.state_mut().events)
        .into_iter()
        .map(|event| {
            let value = match event.signal.mime.is_json() {
                true => event.signal.as_json().unwrap(),
                false => Value::String(event.signal.as_text().unwrap().to_owned()),
            };
            (event.node, event.port, value)
        })
        .collect()
}

/// Click at `pos` and settle.
pub(crate) fn click_at(harness: &mut Harness<'static, Bench>, pos: egui::Pos2) {
    harness.hover_at(pos);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run_ok();
}

/// `(node, port, value)` as `take` returns it.
pub(crate) fn ev(node: &str, port: &str, value: Value) -> (String, String, Value) {
    (node.to_owned(), port.to_owned(), value)
}

/// A pointer event with no modifiers.
pub(crate) fn pointer(kind: &str, hit: Option<Value>) -> Value {
    let mut event = json!({"type": kind, "modifiers": {"shift": false, "ctrl": false, "alt": false, "meta": false}});
    if let Some(hit) = hit {
        event["hit"] = hit;
    }
    event
}

#[test]
fn every_baseline_kind_has_a_renderer() {
    let catalog = Catalog::baseline();
    for kind in catalog.kinds() {
        assert!(renders(kind), "no renderer for {kind}");
    }
    assert_eq!(elements::RENDERERS.len(), catalog.kinds().len());
    assert!(!renders("diagram"));
}

#[test]
fn every_baseline_example_draws() {
    for spec in Catalog::baseline().specs() {
        let example: Value = serde_json::from_str(spec.example).unwrap();
        let mut harness = harness(example);
        harness.run_steps(2);
        let events = take(&mut harness);
        // An app view offers its size from the start, for the app to open
        // at; an editing primitive says where it starts.
        let offered = |(_, port, value): &(String, String, Value)| {
            (spec.kind == "live_view" && port == "size")
                || (["dirty", "can_undo", "can_redo"].contains(&port.as_str())
                    && *value == json!(false))
                || ["layers", "value", "state"].contains(&port.as_str())
        };
        assert!(events.iter().all(offered), "{}", spec.kind);
    }
}
