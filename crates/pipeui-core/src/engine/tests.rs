//! Engine tests: hand-built graphs driven input by input. Helpers here;
//! each kind of node has its own file under `tests/`.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};

use super::*;
use crate::compile::{Edge, Node, ResolvedPort};
use crate::diag::{Code, Report};
use crate::doc;
use crate::mime::{Mime, MimePattern};
use crate::payload::{PortMode, StreamEnd};

mod by_user;
mod commands;
pub(crate) mod hosted;
mod lifecycle;
mod open;
mod restart;
mod scenarios;
mod sinks;
mod sources;
mod surface;
mod transforms;

/// A port reference.
pub(crate) fn p(text: &str) -> PortRef {
    PortRef::parse(text).unwrap()
}

/// A project path.
pub(crate) fn path(text: &str) -> ProjectPath {
    ProjectPath::new(text).unwrap()
}

/// A graph under construction; nodes are ranked in the order added.
pub(crate) struct G(Compiled);

/// An empty graph for the panel `panel`, titled `Panel`.
pub(crate) fn graph() -> G {
    let doc = doc::parse_value(&json!({
        "pipeui": 1, "id": "panel", "title": "Panel", "ui": {"kind": "column"}
    }))
    .unwrap();
    G(Compiled {
        doc,
        nodes: BTreeMap::new(),
        edges: Vec::new(),
        order: Vec::new(),
        open_targets: vec![crate::open::FILE],
        warnings: Report::new(),
    })
}

/// A resolved port.
pub(crate) fn port(name: &str, mime: &str, mode: PortMode) -> ResolvedPort {
    ResolvedPort {
        name: name.to_owned(),
        mimes: vec![MimePattern::parse(mime).unwrap()],
        mode,
        schema: None,
        user_only: false,
    }
}

impl G {
    /// Add a node.
    pub(crate) fn node(mut self, id: &str, kind: NodeKind) -> Self {
        let node = Node {
            id: id.to_owned(),
            pointer: format!("/nodes/{id}"),
            kind,
            accepts: Vec::new(),
            emits: Vec::new(),
        };
        self.0.nodes.insert(id.to_owned(), node);
        self.0.order.push(id.to_owned());
        self
    }

    /// Add an element emitting `emits`.
    pub(crate) fn element(mut self, id: &str, emits: &[(&str, PortMode)]) -> Self {
        let kind = NodeKind::Element {
            kind: "probe".to_owned(),
        };
        self = self.node(id, kind);
        let node = self.0.nodes.get_mut(id).unwrap();
        node.emits = emits
            .iter()
            .map(|(name, mode)| port(name, "*/*", *mode))
            .collect();
        self
    }

    /// Declare that `id` accepts `name` as `mime`.
    pub(crate) fn accepts(mut self, id: &str, name: &str, mime: &str) -> Self {
        let node = self.0.nodes.get_mut(id).unwrap();
        node.accepts.push(port(name, mime, PortMode::Value));
        self
    }

    /// Add a source from its JSON.
    pub(crate) fn source(self, id: &str, def: Value) -> Self {
        self.node(id, NodeKind::Source(serde_json::from_value(def).unwrap()))
    }

    /// Add a transform from its JSON.
    pub(crate) fn transform(self, id: &str, def: Value) -> Self {
        self.node(
            id,
            NodeKind::Transform(serde_json::from_value(def).unwrap()),
        )
    }

    /// Add a command from its JSON.
    pub(crate) fn command(self, id: &str, def: Value) -> Self {
        self.node(id, NodeKind::Command(serde_json::from_value(def).unwrap()))
    }

    /// Add a sink from its JSON.
    pub(crate) fn sink(self, id: &str, def: Value) -> Self {
        self.node(id, NodeKind::Sink(serde_json::from_value(def).unwrap()))
    }

    /// Connect `from` to `to`.
    pub(crate) fn edge(self, from: &str, to: &str) -> Self {
        self.edge_with(from, to, |_| {})
    }

    /// Connect `from` to `to`, adjusting the edge.
    pub(crate) fn edge_with(
        mut self,
        from: &str,
        to: &str,
        adjust: impl FnOnce(&mut Edge),
    ) -> Self {
        let mut edge = Edge {
            from: p(from),
            to: p(to),
            collect: false,
            debounce_ms: None,
            min_interval_ms: None,
            pointer: "/pipes/0".to_owned(),
            fast: false,
        };
        adjust(&mut edge);
        self.0.edges.push(edge);
        self
    }

    /// Add a named schema.
    pub(crate) fn schema(mut self, name: &str, schema: Value) -> Self {
        self.0.doc.schemas.insert(name.to_owned(), schema);
        self
    }

    /// Replace the evaluation order.
    pub(crate) fn order(mut self, ids: &[&str]) -> Self {
        self.0.order = ids.iter().map(|id| (*id).to_owned()).collect();
        self
    }

    /// The graph.
    pub(crate) fn build(self) -> Compiled {
        self.0
    }
}

/// A live engine for `compiled`, opened at time 0, and what opening asked.
pub(crate) fn open(compiled: Compiled) -> (Engine, Vec<Effect>) {
    let mut engine = Engine::new(compiled);
    let effects = engine.input(Input::Open);
    (engine, effects)
}

/// Every presented update.
pub(crate) fn updates(effects: &[Effect]) -> Vec<Update> {
    effects
        .iter()
        .flat_map(|effect| match effect {
            Effect::Present(updates) => updates.clone(),
            _ => Vec::new(),
        })
        .collect()
}

/// The signals presented to `node.port`.
pub(crate) fn signals(effects: &[Effect], at: &str) -> Vec<Signal> {
    let at = p(at);
    updates(effects)
        .into_iter()
        .filter_map(|update| match update {
            Update::Port { node, port, signal } if node == at.node && port == at.port => {
                Some(signal)
            }
            _ => None,
        })
        .collect()
}

/// The JSON of every value or event presented to `node.port`.
pub(crate) fn json_at(effects: &[Effect], at: &str) -> Vec<Value> {
    signals(effects, at)
        .iter()
        .filter_map(|signal| signal.payload())
        .map(|payload| payload.as_json().unwrap())
        .collect()
}

/// The text of every payload presented to `node.port`, joined.
pub(crate) fn text_at(effects: &[Effect], at: &str) -> String {
    signals(effects, at)
        .iter()
        .filter_map(|signal| signal.payload())
        .map(|payload| payload.as_text().unwrap().to_owned())
        .collect()
}

/// The effects other than presentations and diagnostics.
pub(crate) fn asks(effects: &[Effect]) -> Vec<Effect> {
    effects
        .iter()
        .filter(|e| !matches!(e, Effect::Present(_) | Effect::Diagnostic(_)))
        .cloned()
        .collect()
}

/// The issues set or cleared.
pub(crate) fn issues(effects: &[Effect]) -> Vec<(String, Option<String>)> {
    updates(effects)
        .into_iter()
        .filter_map(|update| match update {
            Update::Issue { node, issue } => Some((node, issue.map(|d| d.message))),
            _ => None,
        })
        .collect()
}

/// The states set.
pub(crate) fn states(effects: &[Effect]) -> Vec<(String, NodeState)> {
    updates(effects)
        .into_iter()
        .filter_map(|update| match update {
            Update::State { node, state } => Some((node, state)),
            _ => None,
        })
        .collect()
}

/// An element event carrying JSON.
pub(crate) fn element(node: &str, port: &str, value: Value) -> Input {
    Input::Element(ElementEvent {
        node: node.to_owned(),
        port: port.to_owned(),
        signal: Payload::json(&value),
    })
}

/// A stream chunk of text.
pub(crate) fn chunk(text: &str) -> Signal {
    Signal::Chunk(Payload::text(text))
}

/// A stream end.
pub(crate) fn end(error: Option<&str>) -> Signal {
    Signal::End(StreamEnd {
        error: error.map(str::to_owned),
    })
}

/// A JSON value signal.
pub(crate) fn value(json: Value) -> Signal {
    Signal::Value(Payload::json(&json))
}

// ── Flow ─────────────────────────────────────────────────────────────────────

#[test]
fn run_ids_are_shared_and_start_at_one() {
    let ids = RunIds::new();
    let other = ids.clone();
    assert_eq!(ids.next(), RunId(1));
    assert_eq!(other.next(), RunId(2));
    let engine = Engine::new(graph().build()).with_run_ids(ids.clone());
    assert_eq!(engine.mode(), EngineMode::Live);
    assert_eq!(engine.compiled().doc.id, "panel");
    assert_eq!(engine.now_ms(), 0);
    assert!(!engine.is_open());
    assert_eq!(Engine::preview(graph().build()).mode(), EngineMode::Preview);
}

#[test]
fn values_flow_in_rank_order_and_equal_ones_stop() {
    let compiled = graph()
        .element("input", &[("value", PortMode::Value)])
        .element("out", &[])
        .edge("input.value", "out.value")
        .build();
    let (mut engine, effects) = open(compiled);
    assert_eq!(effects, vec![]);
    let effects = engine.input(element("input", "value", json!(1)));
    assert_eq!(json_at(&effects, "out.value"), vec![json!(1)]);
    // The same value again goes nowhere.
    assert_eq!(engine.input(element("input", "value", json!(1))), vec![]);
    let effects = engine.input(element("input", "value", json!(2)));
    assert_eq!(json_at(&effects, "out.value"), vec![json!(2)]);
}

#[test]
fn events_repeat_and_streams_pass_through() {
    let compiled = graph()
        .element(
            "button",
            &[("click", PortMode::Event), ("log", PortMode::Stream)],
        )
        .element("out", &[])
        .edge("button.click", "out.click")
        .edge("button.log", "out.append")
        .build();
    let (mut engine, _) = open(compiled);
    for _ in 0..2 {
        let effects = engine.input(element("button", "click", json!({"type": "click"})));
        assert_eq!(
            json_at(&effects, "out.click"),
            vec![json!({"type": "click"})]
        );
    }
    let effects = engine.input(Input::Element(ElementEvent {
        node: "button".to_owned(),
        port: "log".to_owned(),
        signal: Payload::text("line"),
    }));
    assert_eq!(signals(&effects, "out.append"), vec![chunk("line")]);
    // A port the element doesn't declare is an event.
    let effects = engine.input(element("button", "other", json!(1)));
    assert_eq!(effects, vec![]);
}

#[test]
fn inputs_for_unknown_nodes_or_closed_engines_are_ignored() {
    let compiled = graph()
        .element("input", &[("value", PortMode::Value)])
        .build();
    let mut engine = Engine::new(compiled);
    assert_eq!(engine.input(element("input", "value", json!(1))), vec![]);
    engine.input(Input::Open);
    assert!(engine.is_open());
    assert_eq!(engine.input(element("ghost", "value", json!(1))), vec![]);
    let read = Input::FileRead {
        node: "ghost".to_owned(),
        path: path("a.txt"),
        result: Ok(None),
    };
    assert_eq!(engine.input(read), vec![]);
    for input in [
        Input::FilesListed {
            node: "ghost".to_owned(),
            result: Ok(vec![]),
        },
        Input::FileWritten {
            node: "ghost".to_owned(),
            path: path("a"),
            result: Ok(ContentHash(1)),
        },
        Input::StateLoaded {
            node: "ghost".to_owned(),
            result: Ok(None),
        },
        Input::TransformReady {
            node: "ghost".to_owned(),
            error: None,
        },
        Input::Cancel {
            node: "ghost".to_owned(),
        },
    ] {
        assert_eq!(engine.input(input), vec![]);
    }
}

#[test]
fn edges_to_missing_nodes_and_into_sources_go_nowhere() {
    let compiled = graph()
        .element("input", &[("value", PortMode::Value)])
        .source("panel", json!({"kind": "panel"}))
        .edge("input.value", "nowhere.value")
        .edge("input.value", "panel.value")
        .build();
    let (mut engine, _) = open(compiled);
    let effects = engine.input(element("input", "value", json!(1)));
    assert_eq!(updates(&effects), vec![]);
}

#[test]
fn nodes_missing_from_the_order_never_fire() {
    let compiled = graph()
        .element("input", &[("value", PortMode::Value)])
        .element("out", &[])
        .edge("input.value", "out.value")
        .order(&["input", "ghost"])
        .build();
    let (mut engine, _) = open(compiled);
    assert_eq!(engine.input(element("input", "value", json!(1))), vec![]);
}

#[test]
fn collect_gathers_a_stream_into_one_value() {
    let compiled = graph()
        .element("cmd", &[("stdout", PortMode::Stream)])
        .element("json", &[])
        .accepts("json", "value", "application/json")
        .element("any", &[])
        .accepts("any", "value", "*/*")
        .element("plain", &[])
        .edge_with("cmd.stdout", "json.value", |e| e.collect = true)
        .edge_with("cmd.stdout", "any.value", |e| e.collect = true)
        .edge_with("cmd.stdout", "plain.value", |e| e.collect = true)
        .build();
    let (mut engine, _) = open(compiled);
    let stream = |text: &str| {
        Input::Element(ElementEvent {
            node: "cmd".to_owned(),
            port: "stdout".to_owned(),
            signal: Payload::text(text),
        })
    };
    assert_eq!(updates(&engine.input(stream("{\"a\":"))), vec![]);
    engine.input(stream("1}"));
    // Values and ends are sent by engines' own nodes; reach in for the end.
    engine.emit("cmd", "stdout", end(None));
    engine.settle();
    let effects = engine.finish();
    let json = signals(&effects, "json.value");
    assert_eq!(json.len(), 1);
    assert_eq!(json[0].payload().unwrap().mime, Mime::json());
    assert_eq!(
        json[0].payload().unwrap().as_json().unwrap(),
        json!({"a": 1})
    );
    assert_eq!(
        signals(&effects, "any.value")[0].payload().unwrap().mime,
        Mime::text_plain()
    );
    assert_eq!(text_at(&effects, "plain.value"), "{\"a\":1}");
}

#[test]
fn collect_drops_streams_that_end_badly_or_overflow_and_passes_values() {
    let compiled = graph()
        .element("cmd", &[("stdout", PortMode::Stream)])
        .element("out", &[])
        .accepts("out", "value", "*/*")
        .edge_with("cmd.stdout", "out.value", |e| e.collect = true)
        .build();
    let (mut engine, _) = open(compiled);
    // An empty stream is an empty text value.
    engine.emit("cmd", "stdout", end(None));
    engine.settle();
    let effects = engine.finish();
    assert_eq!(
        signals(&effects, "out.value"),
        vec![Signal::Value(Payload::text(""))]
    );
    // A stream ending in an error delivers nothing.
    engine.emit("cmd", "stdout", chunk("partial"));
    engine.emit("cmd", "stdout", end(Some("cancelled")));
    engine.settle();
    assert_eq!(signals(&engine.finish(), "out.value"), vec![]);
    // A value passes a collect edge unchanged.
    engine.emit("cmd", "stdout", value(json!(5)));
    engine.settle();
    assert_eq!(json_at(&engine.finish(), "out.value"), vec![json!(5)]);
    // Past the cap, the run's output is dropped with an issue.
    let big = Payload::new(
        Mime::text_plain(),
        Arc::from(vec![b'x'; crate::payload::MAX_COLLECT]),
    );
    engine.emit("cmd", "stdout", Signal::Chunk(big));
    engine.emit("cmd", "stdout", chunk("more"));
    engine.emit("cmd", "stdout", chunk("and more"));
    engine.emit("cmd", "stdout", end(None));
    engine.settle();
    let effects = engine.finish();
    assert_eq!(signals(&effects, "out.value"), Vec::<Signal>::new());
    let issues = issues(&effects);
    assert_eq!(issues.len(), 1);
    assert!(
        issues[0].1.as_ref().unwrap().contains("16 MB"),
        "{issues:?}"
    );
}

#[test]
fn debounce_holds_the_latest_value_until_quiet() {
    let compiled = graph()
        .element(
            "input",
            &[("value", PortMode::Value), ("log", PortMode::Stream)],
        )
        .element("out", &[])
        .edge_with("input.value", "out.value", |e| e.debounce_ms = Some(100))
        .edge_with("input.log", "out.append", |e| e.debounce_ms = Some(100))
        .build();
    let (mut engine, _) = open(compiled);
    let effects = engine.input(element("input", "value", json!(1)));
    assert_eq!(effects, vec![Effect::SetTimer { at_ms: 100 }]);
    engine.input(Input::Tick { now_ms: 50 });
    let effects = engine.input(element("input", "value", json!(2)));
    assert_eq!(effects, vec![Effect::SetTimer { at_ms: 150 }]);
    // Streams aren't held.
    let effects = engine.input(Input::Element(ElementEvent {
        node: "input".to_owned(),
        port: "log".to_owned(),
        signal: Payload::text("x"),
    }));
    assert_eq!(signals(&effects, "out.append"), vec![chunk("x")]);
    assert_eq!(engine.input(Input::Tick { now_ms: 120 }), vec![]);
    let effects = engine.input(Input::Tick { now_ms: 150 });
    assert_eq!(json_at(&effects, "out.value"), vec![json!(2)]);
    // Nothing is due any more; a stale tick does nothing.
    assert_eq!(engine.input(Input::Tick { now_ms: 900 }), vec![]);
}

#[test]
fn the_loop_guard_spaces_runs_from_the_last_pass_and_the_last_end() {
    let compiled = graph()
        .element("src", &[("changed", PortMode::Event)])
        .command("cmd", json!({"argv": ["true"], "category": "check"}))
        .edge_with("src.changed", "cmd.run", |e| e.min_interval_ms = Some(1000))
        .build();
    let (mut engine, _) = open(compiled);
    let poke = || element("src", "changed", json!({"type": "changed"}));
    let effects = engine.input(poke());
    let run = match &asks(&effects)[..] {
        [Effect::RequestRun { run, .. }] => *run,
        other => panic!("{other:?}"),
    };
    engine.input(Input::Approval {
        run,
        approval: Approval::Allow,
    });
    // Within a second of the last pass: dropped.
    engine.input(Input::Tick { now_ms: 500 });
    assert_eq!(asks(&engine.input(poke())), vec![]);
    engine.input(Input::Tick { now_ms: 900 });
    let exit = Exit {
        success: true,
        code: Some(0),
        ..Exit::default()
    };
    engine.input(Input::CommandExit { run, exit });
    // A second after the pass, but within a second of the end: dropped.
    engine.input(Input::Tick { now_ms: 1200 });
    assert_eq!(asks(&engine.input(poke())), vec![]);
    // Past both.
    engine.input(Input::Tick { now_ms: 2000 });
    let effects = engine.input(poke());
    assert_eq!(asks(&effects).len(), 1, "{effects:?}");
}

#[test]
fn a_loop_through_a_sink_that_never_settles_is_stopped() {
    let compiled = graph()
        .schema("strict", json!({"type": "string"}))
        .sink(
            "save",
            json!({"kind": "file", "path": "a.json", "mime": "application/json; schema=strict"}),
        )
        .element("input", &[("value", PortMode::Value)])
        .edge("input.value", "save.write")
        .edge("save.error", "save.write")
        .order(&["save", "input"])
        .build();
    let (mut engine, _) = open(compiled);
    let effects = engine.input(element("input", "value", json!(1)));
    let loops: Vec<_> = effects
        .iter()
        .filter(|e| matches!(e, Effect::Diagnostic(d) if d.code == Code::Cycle))
        .collect();
    assert_eq!(loops.len(), 1, "{effects:?}");
}

#[test]
fn a_state_sink_reaches_its_source_on_the_next_round() {
    let compiled = graph()
        .source("history", json!({"kind": "state", "initial": []}))
        .element("out", &[])
        .element("input", &[("value", PortMode::Value)])
        .sink("save", json!({"kind": "state", "key": "history"}))
        .edge("history.value", "out.value")
        .edge("input.value", "save.set")
        .build();
    let (mut engine, effects) = open(compiled);
    let key = StateKey {
        panel: "panel".to_owned(),
        key: "history".to_owned(),
        attach: None,
        storage: crate::host::Storage::Local,
    };
    assert_eq!(
        effects,
        vec![Effect::LoadState {
            node: "history".to_owned(),
            key: key.clone()
        }]
    );
    let effects = engine.input(element("input", "value", json!([1])));
    assert_eq!(
        asks(&effects),
        vec![Effect::SaveState {
            key,
            value: json!([1])
        }]
    );
    assert_eq!(json_at(&effects, "out.value"), vec![json!([1])]);
}

#[test]
fn snapshots_hold_element_values_issues_and_states() {
    let compiled = graph()
        .element(
            "input",
            &[("value", PortMode::Value), ("click", PortMode::Event)],
        )
        .element("out", &[])
        .transform(
            "t",
            json!({"kind": "js", "src": "t.js", "in": {"x": "application/json"}, "out": {}}),
        )
        .edge("input.value", "out.value")
        .edge("input.click", "out.click")
        .edge("input.value", "t.x")
        .build();
    let (mut engine, _) = open(compiled);
    engine.input(element("input", "value", json!(1)));
    engine.input(element("input", "click", json!({"type": "click"})));
    let error = crate::host::TransformError::new(crate::host::TransformErrorKind::Syntax, "bad");
    engine.input(Input::TransformReady {
        node: "t".to_owned(),
        error: Some(error),
    });
    let message = "the transform couldn't be prepared: bad".to_owned();
    assert_eq!(
        engine.snapshot(),
        vec![
            Update::Port {
                node: "out".to_owned(),
                port: "value".to_owned(),
                signal: value(json!(1))
            },
            Update::Issue {
                node: "t".to_owned(),
                issue: Some(Diagnostic::new(Code::Runtime, "/nodes/t", message.clone())),
            },
            Update::State {
                node: "t".to_owned(),
                state: NodeState::Failed(message)
            },
        ]
    );
}
