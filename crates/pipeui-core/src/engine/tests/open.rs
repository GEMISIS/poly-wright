//! The `open` sink: it opens only in answer to the user, directly or
//! through transforms, and refuses what no target opens.

use super::*;
use crate::host::Named;
use crate::open::OpenRequest;

/// The request to open `path`.
fn file(path: &str) -> OpenRequest {
    OpenRequest::file(super::path(path))
}

/// The `open` effects among `effects`.
fn opened(effects: &[Effect]) -> Vec<OpenRequest> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Open { node, request } if node == "go" => Some(request.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn an_element_event_opens_and_a_bad_request_is_an_issue() {
    let compiled = graph()
        .element("doc", &[("link", PortMode::Event)])
        .sink("go", json!({"kind": "open"}))
        .edge("doc.link", "go.open")
        .build();
    let (mut engine, _) = open(compiled);
    let link = |href: &str| {
        Input::Element(ElementEvent {
            node: "doc".to_owned(),
            port: "link".to_owned(),
            signal: Payload::json_as(
                Mime::parse(crate::wellknown::EVENT).unwrap(),
                &json!({"type": "link", "href": href}),
            ),
        })
    };
    let effects = engine.input(link(".git/HEAD"));
    assert_eq!(opened(&effects), vec![]);
    let issue = issues(&effects).remove(0);
    assert_eq!(issue.0, "go");
    assert!(issue.1.unwrap().starts_with("nothing was opened: "));
    let effects = engine.input(link("docs/a.md"));
    assert_eq!(opened(&effects), vec![file("docs/a.md")]);
    assert_eq!(issues(&effects), vec![("go".to_owned(), None)]);
    assert_eq!(
        opened(&engine.input(link("docs/a.md"))),
        vec![file("docs/a.md")]
    );
}

#[test]
fn an_open_the_user_didnt_cause_is_dropped() {
    let compiled = graph()
        .source(
            "tick",
            json!({"kind": "timer", "every_ms": 1000, "immediate": true}),
        )
        .sink("go", json!({"kind": "open"}))
        .edge("tick.tick", "go.open")
        .build();
    let (_, effects) = open(compiled);
    assert_eq!(opened(&effects), vec![]);
    let (node, issue) = issues(&effects).remove(0);
    assert_eq!(node, "go");
    assert!(issue.unwrap().contains("only in answer to the user"));
}

/// An element and a timer into a transform that fires on `a` and samples
/// `b`, whose output opens.
fn through_a_transform() -> Compiled {
    graph()
        .element("in", &[("a", PortMode::Event), ("b", PortMode::Value)])
        .source("tick", json!({"kind": "timer", "every_ms": 1000}))
        .transform(
            "t",
            json!({
                "kind": "js", "src": "t.js",
                "in": {"a": "application/json", "b": {"mime": "application/json", "optional": true}},
                "out": {"path": {"mime": "text/plain", "mode": "event"}},
                "fire": ["a"]
            }),
        )
        .sink("go", json!({"kind": "open"}))
        .edge("in.a", "t.a")
        .edge("in.b", "t.b")
        .edge("tick.tick", "t.a")
        .edge("t.path", "go.open")
        .build()
}

/// Finish the transform's call `run` with the path `a.md`.
fn done(run: RunId) -> Input {
    Input::TransformDone {
        run,
        result: Ok(vec![Named {
            port: "path".to_owned(),
            payload: Payload::text("a.md"),
        }]),
    }
}

/// The transform call among `effects`.
fn run_of(effects: &[Effect]) -> RunId {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::RunTransform { run, .. } => Some(*run),
            _ => None,
        })
        .unwrap()
}

#[test]
fn a_transform_the_user_ran_may_open_and_one_a_timer_ran_may_not() {
    let (mut engine, _) = open(through_a_transform());
    engine.input(Input::TransformReady {
        node: "t".to_owned(),
        error: None,
    });
    let run = run_of(&engine.input(element("in", "a", json!(1))));
    assert_eq!(opened(&engine.input(done(run))), vec![file("a.md")]);
    // A sampled input from the user doesn't make the timer's run the user's.
    engine.input(element("in", "b", json!(2)));
    let run = run_of(&engine.input(Input::Tick { now_ms: 1000 }));
    let effects = engine.input(done(run));
    assert_eq!(opened(&effects), vec![]);
    assert!(
        issues(&effects)[0]
            .1
            .as_ref()
            .unwrap()
            .contains("only in answer")
    );
}
