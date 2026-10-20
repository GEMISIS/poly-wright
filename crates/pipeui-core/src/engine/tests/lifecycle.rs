//! Opening, closing, reloading, timers, the panel source, preview.

use super::*;

/// A graph with one of everything that opens with an effect.
fn everything() -> Compiled {
    graph()
        .source("cfg", json!({"kind": "file", "path": "cfg.json"}))
        .source("docs", json!({"kind": "files", "globs": ["docs/*.md"]}))
        .source("hist", json!({"kind": "state"}))
        .source(
            "last",
            json!({"kind": "state", "key": "deploy", "storage": "shared", "attach": "cfg.json"}),
        )
        .source("tick", json!({"kind": "timer", "every_ms": 10}))
        .source("panel", json!({"kind": "panel"}))
        .transform(
            "t",
            json!({"kind": "js", "src": "t.js", "in": {"x": "application/json"}, "out": {}}),
        )
        .command("cmd", json!({"argv": ["make"], "category": "build"}))
        .sink("write", json!({"kind": "file", "path": "cfg.json"}))
        .sink("save", json!({"kind": "state", "attach": "cfg.json"}))
        .sink("plain", json!({"kind": "state"}))
        .sink("chat", json!({"kind": "agent"}))
        .element("out", &[])
        .edge("panel.open", "out.open")
        .edge("panel.visible", "out.visible")
        .build()
}

#[test]
fn opening_starts_every_node() {
    let (mut engine, effects) = open(everything());
    let key = |key: &str, storage, attach: Option<&str>| StateKey {
        panel: "panel".to_owned(),
        key: key.to_owned(),
        attach: attach.map(path),
        storage,
    };
    let spec = TransformSpec {
        panel: "panel".to_owned(),
        node: "t".to_owned(),
        def: match &engine.compiled().nodes["t"].kind {
            NodeKind::Transform(def) => def.clone(),
            _ => unreachable!(),
        },
    };
    let watch = |node: &str, glob: &str| Effect::Watch {
        node: node.to_owned(),
        globs: vec![glob.to_owned()],
    };
    use crate::host::Storage::{Local, Shared};
    assert_eq!(
        asks(&effects),
        vec![
            Effect::ReadFile {
                node: "cfg".to_owned(),
                path: path("cfg.json")
            },
            watch("cfg", "cfg.json"),
            Effect::ListFiles {
                node: "docs".to_owned(),
                globs: vec!["docs/*.md".to_owned()]
            },
            watch("docs", "docs/*.md"),
            Effect::LoadState {
                node: "hist".to_owned(),
                key: key("hist", Local, None)
            },
            Effect::LoadState {
                node: "last".to_owned(),
                key: key("deploy", Shared, Some("cfg.json"))
            },
            watch("last", "cfg.json"),
            watch("save", "cfg.json"),
            Effect::PrepareTransform(spec),
            // The timer is raised to a second.
            Effect::SetTimer { at_ms: 1000 },
        ]
    );
    assert_eq!(json_at(&effects, "out.open"), vec![json!({"type": "open"})]);
    assert_eq!(json_at(&effects, "out.visible"), vec![json!(false)]);
    // Opening again does nothing.
    assert_eq!(engine.input(Input::Open), vec![]);
    let effects = engine.input(Input::Visible(true));
    assert_eq!(json_at(&effects, "out.visible"), vec![json!(true)]);
}

#[test]
fn closing_stops_runs_watches_and_transforms() {
    let (mut engine, _) = open(everything());
    engine.input(Input::TransformReady {
        node: "t".to_owned(),
        error: None,
    });
    let effects = engine.input(element_run());
    assert_eq!(effects, vec![]);
    // Start the command and a transform call.
    let compiled = graph()
        .element(
            "button",
            &[("click", PortMode::Event), ("v", PortMode::Value)],
        )
        .command("cmd", json!({"argv": ["make"], "category": "build"}))
        .transform(
            "t",
            json!({"kind": "js", "src": "t.js", "in": {"x": "application/json"}, "out": {}}),
        )
        .transform(
            "idle",
            json!({"kind": "js", "src": "i.js", "in": {}, "out": {}}),
        )
        .source("cfg", json!({"kind": "file", "path": "cfg.json"}))
        .edge("button.click", "cmd.run")
        .edge("button.v", "t.x")
        .build();
    let (mut engine, _) = open(compiled);
    engine.input(Input::TransformReady {
        node: "t".to_owned(),
        error: None,
    });
    engine.input(element("button", "click", json!({})));
    engine.input(element("button", "v", json!(1)));
    let effects = engine.input(Input::Close);
    assert_eq!(
        effects,
        vec![
            Effect::Unwatch {
                node: "cfg".to_owned()
            },
            Effect::CancelRun { run: RunId(1) },
            Effect::DropTransform {
                node: "idle".to_owned()
            },
            Effect::CancelRun { run: RunId(2) },
            Effect::DropTransform {
                node: "t".to_owned()
            },
        ]
    );
    assert!(!engine.is_open());
    assert_eq!(engine.input(Input::Close), vec![]);
    assert_eq!(engine.input(Input::Tick { now_ms: 5000 }), vec![]);
}

/// A click nobody listens to.
fn element_run() -> Input {
    element("out", "click", json!({}))
}

#[test]
fn timers_tick_each_period() {
    let compiled = graph()
        .source(
            "tick",
            json!({"kind": "timer", "every_ms": 2000, "immediate": true}),
        )
        .element("out", &[])
        .edge("tick.tick", "out.tick")
        .build();
    let (mut engine, effects) = open(compiled);
    assert_eq!(json_at(&effects, "out.tick"), vec![json!({"type": "tick"})]);
    assert_eq!(asks(&effects), vec![Effect::SetTimer { at_ms: 2000 }]);
    assert_eq!(engine.input(Input::Tick { now_ms: 1999 }), vec![]);
    let effects = engine.input(Input::Tick { now_ms: 2500 });
    assert_eq!(json_at(&effects, "out.tick").len(), 1);
    assert_eq!(asks(&effects), vec![Effect::SetTimer { at_ms: 4500 }]);
}

#[test]
fn preview_engines_read_but_never_write_or_run() {
    let compiled = graph()
        .element(
            "input",
            &[("value", PortMode::Value), ("click", PortMode::Event)],
        )
        .command("cmd", json!({"argv": ["make"], "category": "build"}))
        .sink("write", json!({"kind": "file", "path": "a.txt"}))
        .sink("chat", json!({"kind": "agent"}))
        .edge("input.click", "cmd.run")
        .edge("input.value", "write.write")
        .edge("input.click", "chat.send")
        .build();
    let mut engine = Engine::preview(compiled);
    let effects = engine.input(Input::Open);
    assert_eq!(
        states(&effects),
        vec![
            ("chat".to_owned(), NodeState::Disabled),
            ("cmd".to_owned(), NodeState::Disabled),
            ("write".to_owned(), NodeState::Disabled),
        ]
    );
    assert_eq!(engine.input(element("input", "click", json!({}))), vec![]);
    assert_eq!(engine.input(element("input", "value", json!("x"))), vec![]);
    assert_eq!(engine.input(Input::Tick { now_ms: 1000 }), vec![]);
}

/// The graph a reload starts from.
fn before() -> Compiled {
    graph()
        .element(
            "input",
            &[("value", PortMode::Value), ("click", PortMode::Event)],
        )
        .element("out", &[])
        .source("panel", json!({"kind": "panel"}))
        .source("gone", json!({"kind": "file", "path": "gone.txt"}))
        .source("tick", json!({"kind": "timer", "every_ms": 1000}))
        .command("cmd", json!({"argv": ["old"], "category": "build"}))
        .edge("input.value", "out.value")
        .edge_with("input.value", "out.held", |e| e.debounce_ms = Some(500))
        .edge("input.click", "cmd.run")
        .build()
}

#[test]
fn reloads_keep_values_and_replay_them_to_new_edges() {
    let (mut engine, _) = open(before());
    engine.input(element("input", "value", json!(7)));
    engine.input(element("input", "click", json!({})));
    let after = graph()
        .element(
            "input",
            &[("value", PortMode::Value), ("click", PortMode::Event)],
        )
        .element("out", &[])
        .element("more", &[])
        .source("panel", json!({"kind": "panel"}))
        .source("fresh", json!({"kind": "panel"}))
        .source("tick", json!({"kind": "timer", "every_ms": 1000}))
        .command("cmd", json!({"argv": ["new"], "category": "build"}))
        .edge("input.value", "out.value")
        .edge("input.value", "more.value")
        .edge("input.click", "more.click")
        .edge("panel.open", "more.open")
        .edge("fresh.open", "more.fresh")
        .build();
    let effects = engine.input(Input::Reload(Box::new(after.clone())));
    assert_eq!(
        asks(&effects),
        vec![
            // The changed command's run is cancelled; the removed file
            // source's watch dropped.
            Effect::CancelRun { run: RunId(1) },
            Effect::Unwatch {
                node: "gone".to_owned()
            },
            // The debounce hold on the removed edge went with it.
            Effect::SetTimer { at_ms: 1000 },
        ]
    );
    // The kept value reaches the new edge; the existing one already had it;
    // events aren't replayed.
    assert_eq!(json_at(&effects, "more.value"), vec![json!(7)]);
    assert_eq!(json_at(&effects, "out.value"), Vec::<Value>::new());
    assert_eq!(json_at(&effects, "more.click"), Vec::<Value>::new());
    assert_eq!(
        json_at(&effects, "more.open"),
        vec![json!({"type": "open"})]
    );
    assert_eq!(
        json_at(&effects, "more.fresh"),
        vec![json!({"type": "open"})]
    );
    assert_eq!(engine.compiled(), &after);
    assert_eq!(engine.input(Input::Tick { now_ms: 600 }), vec![]);
}

#[test]
fn reloading_a_closed_engine_only_swaps_the_graph() {
    let mut engine = Engine::new(before());
    let after = graph().build();
    assert_eq!(engine.input(Input::Reload(Box::new(after.clone()))), vec![]);
    assert_eq!(engine.compiled(), &after);
}

#[test]
fn dirty_elements_are_tracked() {
    let compiled = graph()
        .element("form", &[("dirty", PortMode::Value)])
        .build();
    let (mut engine, _) = open(compiled);
    engine.input(element("form", "dirty", json!(true)));
    assert!(engine.dirty.contains("form"));
    engine.input(element("form", "dirty", json!(false)));
    assert!(!engine.dirty.contains("form"));
}

#[test]
fn cancelling_a_node_that_runs_nothing_does_nothing() {
    let compiled = graph().element("out", &[]).build();
    let (mut engine, _) = open(compiled);
    assert_eq!(
        engine.input(Input::Cancel {
            node: "out".to_owned()
        }),
        vec![]
    );
}

#[test]
fn closing_forgets_the_timer() {
    let compiled = graph()
        .source("tick", json!({"kind": "timer", "every_ms": 1000}))
        .build();
    let (mut engine, effects) = open(compiled);
    assert_eq!(effects, vec![Effect::SetTimer { at_ms: 1000 }]);
    assert_eq!(engine.input(Input::Close), vec![]);
    assert_eq!(engine.timer_at, None);
}
