//! The view: applying updates, issues and their routing, UI state, reload.

use std::collections::BTreeMap;

use egui::Context;
use egui_kittest::kittest::Queryable;
use pipeui_core::compile::{Edge, Node};
use pipeui_core::diag::Code;
use pipeui_core::doc::{PortRef, Source};
use pipeui_core::payload::Payload;
use serde_json::json;

use super::*;
use crate::controls::Controls;
use crate::elements::ASK_FIX;
use crate::host::{Extension, ImageRequest, Picture, StandaloneHost, Surface};
use crate::tests::{apply, bench, compiled, compiled_doc, ev, harness, take, value};
use crate::theme::Theme;

/// A host that draws an approval strip and whose extensions emit.
#[derive(Default)]
struct Host {
    inner: StandaloneHost,
}

impl RenderHost for Host {
    fn controls(&self) -> &dyn Controls {
        self.inner.controls()
    }
    fn theme(&self) -> &Theme {
        self.inner.theme()
    }
    fn surface(&mut self, ui: &mut Ui, surface: Surface<'_>) -> Vec<(String, Payload)> {
        self.inner.surface(ui, surface)
    }
    fn image(&mut self, ctx: &Context, request: &ImageRequest<'_>) -> Picture {
        self.inner.image(ctx, request)
    }
    fn approvals(&mut self, ui: &mut Ui) {
        ui.label("Approve jest?");
        self.inner.approvals(ui);
    }
    fn ask_fix(&mut self, node: &str, issue: &Diagnostic) {
        self.inner.ask_fix(node, issue);
    }
    fn extension(&mut self, ui: &mut Ui, extension: Extension<'_>) -> Vec<(String, Payload)> {
        let key = extension_key(&extension);
        self.inner.extension(ui, extension);
        vec![("picked".into(), Payload::text(&key))]
    }
}

fn extension_key(extension: &Extension<'_>) -> String {
    format!("{}:{}", extension.key, extension.values.len())
}

fn diag(message: &str) -> Diagnostic {
    Diagnostic::new(Code::WrongType, "/x", message)
}

#[test]
fn custom_hosts_draw_approvals_and_extensions() {
    let view = PanelView::new(&compiled(json!({"kind": "diagram", "id": "d"})));
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(400.0, 300.0))
        .build_ui_state(
            |ui, state: &mut (PanelView, Host, Vec<ElementEvent>)| {
                let events = state.0.show(ui, &mut state.1);
                state.2.extend(events);
            },
            (view, Host::default(), Vec::new()),
        );
    harness.run_ok();
    harness.get_by_label("Approve jest?");
    let events = std::mem::take(&mut harness.state_mut().2);
    assert_eq!(events[0].port, "picked");
    assert_eq!(events[0].signal, Payload::text("d:0"));
}

#[test]
fn hosts_without_live_views_send_app_input_on_the_port() {
    let ui = json!({"kind": "live_view", "id": "view", "height": 200});
    let mut view = PanelView::new(&compiled(ui));
    let live = json!({
        "surface": "s1", "panel": "p", "producer": "game", "profile": "file", "width": 200,
        "height": 100, "scale": 1.0, "format": "bgra8", "generation": 1, "status": "live"
    });
    let mime = crate::decode::mime(pipeui_core::wellknown::SURFACE);
    view.apply(vec![value("view", "src", Payload::json_as(mime, &live))]);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(400.0, 300.0))
        .build_ui_state(
            |ui, state: &mut (PanelView, Host, Vec<ElementEvent>)| {
                let events = state.0.show(ui, &mut state.1);
                state.2.extend(events);
            },
            (view, Host::default(), Vec::new()),
        );
    harness.run_ok();
    harness.get_by_label("Waiting for the first frame");
    harness.get_by_label("game: Live").click();
    harness.run_ok();
    let events = std::mem::take(&mut harness.state_mut().2);
    let input: Vec<_> = events
        .iter()
        .filter(|event| event.port == "input")
        .collect();
    let focus = json!({"t": "focus", "focused": true});
    assert!(
        input
            .iter()
            .any(|event| event.signal.as_json().unwrap() == focus)
    );
}

#[test]
fn issues_show_on_their_element_and_downstream_with_ask_fix() {
    let mut doc = compiled_doc(
        json!({"pipeui": 1, "id": "t", "title": "T", "ui": {"kind": "column", "children": [
            {"kind": "badge", "id": "status"},
            {"kind": "text", "id": "other", "text": "Other"}
        ]}}),
    );
    let source = Node {
        id: "src".into(),
        pointer: "/sources/src".into(),
        kind: NodeKind::Source(Source::Panel {}),
        accepts: Vec::new(),
        emits: Vec::new(),
    };
    let middle = Node {
        id: "mid".into(),
        ..source.clone()
    };
    let element = Node {
        id: "status".into(),
        kind: NodeKind::Element {
            kind: "badge".into(),
        },
        ..source.clone()
    };
    doc.nodes = BTreeMap::from([
        ("src".into(), source),
        ("mid".into(), middle),
        ("status".into(), element),
    ]);
    let edge = |from: &str, to: &str| Edge {
        from: PortRef::new(from, "value"),
        to: PortRef::new(to, "value"),
        collect: false,
        debounce_ms: None,
        min_interval_ms: None,
        pointer: String::new(),
        fast: false,
    };
    doc.edges = vec![
        edge("src", "mid"),
        edge("mid", "status"),
        edge("src", "status"),
        edge("status", "src"),
    ];
    let mut harness = bench(PanelView::new(&doc), StandaloneHost::default());
    apply(
        &mut harness,
        vec![
            Update::Issue {
                node: "src".into(),
                issue: Some(diag("bad input").with_hint("fix the file")),
            },
            Update::Issue {
                node: "status".into(),
                issue: Some(diag("own problem")),
            },
            Update::State {
                node: "src".into(),
                state: NodeState::Ok,
            },
        ],
    );
    harness.get_by_label("own problem");
    harness.get_by_label("src: bad input");
    harness.get_by_label("fix the file");
    assert_eq!(harness.state().view.node_states()["src"], NodeState::Ok);
    assert_eq!(harness.state().view.issues().len(), 2);
    harness.get_all_by_label(ASK_FIX).last().unwrap().click();
    harness.run_ok();
    assert_eq!(
        harness.state().host.fixes,
        [(
            "src".to_owned(),
            diag("bad input").with_hint("fix the file")
        )]
    );
    apply(
        &mut harness,
        vec![Update::Issue {
            node: "src".into(),
            issue: None,
        }],
    );
    assert!(harness.query_by_label("src: bad input").is_none());
}

#[test]
fn a_node_feeding_many_elements_shows_its_issue_once_on_the_first() {
    let mut doc = compiled_doc(
        json!({"pipeui": 1, "id": "t", "title": "T", "ui": {"kind": "column", "children": [
            {"kind": "text", "id": "caption", "text": "Caption"},
            {"kind": "badge", "id": "status"},
            {"kind": "log", "id": "log"}
        ]}}),
    );
    let node = |id: &str, kind: NodeKind| Node {
        id: id.into(),
        pointer: format!("/x/{id}"),
        kind,
        accepts: Vec::new(),
        emits: Vec::new(),
    };
    let element = |id: &str, kind: &str| node(id, NodeKind::Element { kind: kind.into() });
    doc.nodes = BTreeMap::from([
        (
            "run".into(),
            node("run", NodeKind::Source(Source::Panel {})),
        ),
        ("caption".into(), element("caption", "text")),
        ("status".into(), element("status", "badge")),
        ("log".into(), element("log", "log")),
    ]);
    let edge = |to: &str| Edge {
        from: PortRef::new("run", "value"),
        to: PortRef::new(to, "value"),
        collect: false,
        debounce_ms: None,
        min_interval_ms: None,
        pointer: String::new(),
        fast: false,
    };
    // Fed in another order than the document's: the document's first wins.
    doc.edges = vec![edge("log"), edge("status"), edge("caption")];
    let mut harness = bench(PanelView::new(&doc), StandaloneHost::default());
    apply(
        &mut harness,
        vec![Update::Issue {
            node: "run".into(),
            issue: Some(diag("couldn't start")),
        }],
    );
    assert_eq!(harness.get_all_by_label("run: couldn't start").count(), 1);
    assert_eq!(harness.get_all_by_label(ASK_FIX).count(), 1);
    // Its strip is above the first element, the caption.
    let issue = harness.get_by_label("run: couldn't start").rect();
    let caption = harness.get_by_label("Caption").rect();
    assert!(issue.top() < caption.top(), "{issue:?} {caption:?}");
}

#[test]
fn reload_keeps_the_state_of_elements_that_remain() {
    let first = compiled(json!({"kind": "column", "children": [
        {"kind": "tabs", "id": "t", "labels": ["A", "B"], "children": [{"kind": "text", "text": "a"}, {"kind": "text", "text": "b"}]},
        {"kind": "text_input", "id": "gone", "label": "Gone"},
        {"kind": "card", "title": "Card", "collapsible": true, "children": []}
    ]}));
    let mut view = PanelView::new(&first);
    view.restore(UiState {
        elements: BTreeMap::from([
            (
                "t".into(),
                SavedElement {
                    tab: Some(1),
                    ..SavedElement::default()
                },
            ),
            (
                "gone".into(),
                SavedElement {
                    draft: Some("x".into()),
                    ..SavedElement::default()
                },
            ),
            (
                "/ui/children/2".into(),
                SavedElement {
                    collapsed: Some(true),
                    ..SavedElement::default()
                },
            ),
        ]),
    });
    view.apply(vec![
        value("gone", "value", Payload::text("y")),
        value("ghost", "value", Payload::text("z")),
    ]);
    let second = compiled(json!({"kind": "column", "children": [
        {"kind": "tabs", "id": "t", "labels": ["A", "B"], "children": [{"kind": "text", "text": "a"}, {"kind": "text", "text": "b"}]}
    ]}));
    view.reload(&second);
    let saved = view.ui_state();
    assert_eq!(saved.elements.keys().collect::<Vec<_>>(), ["t"]);
    assert_eq!(view.root().kind, "column");
    assert!(!view.fills());
    let filled = PanelView::new(&compiled(json!({"kind": "webview", "fill": true})));
    assert!(filled.fills());
    let json = serde_json::to_value(&saved).unwrap();
    assert_eq!(json, json!({"elements": {"t": {"tab": 1}}}));
    assert_eq!(
        serde_json::from_value::<UiState>(json!({})).unwrap(),
        UiState::default()
    );
}

#[test]
fn updates_before_the_first_frame_are_kept() {
    let mut view = PanelView::new(&compiled(json!({"kind": "column", "children": [
        {"kind": "log", "id": "log"},
        {"kind": "form", "id": "f", "schema": {"type": "object", "properties": {"x": {"type": "string"}}}}
    ]})));
    view.apply(vec![
        Update::Port {
            node: "log".into(),
            port: "append".into(),
            signal: Signal::Chunk(Payload::text("early\n")),
        },
        value("f", "value", Payload::json(&json!({"x": "set"}))),
    ]);
    let harness = bench(view, StandaloneHost::default());
    harness.get_by_label("early");
    assert_eq!(harness.get_by_label("x").value().as_deref(), Some("set"));
}

#[test]
fn stream_chunks_for_non_logs_go_to_the_inbox() {
    let mut harness = harness(json!({"kind": "text", "id": "t", "text": "Hello"}));
    apply(
        &mut harness,
        vec![Update::Port {
            node: "t".into(),
            port: "value".into(),
            signal: Signal::Chunk(Payload::text("x")),
        }],
    );
    harness.get_by_label("Hello");
    assert!(take(&mut harness).is_empty());
    assert_eq!(ev("a", "b", json!(1)).0, "a");
}
