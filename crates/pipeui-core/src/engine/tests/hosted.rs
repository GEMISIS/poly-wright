//! Host sources and sinks: subscriptions, values handed to the host,
//! approvals, what comes back, cancelling, and the catalog the other
//! test modules check host nodes with.

use super::*;
use crate::catalog::shape::{Ty, opt, req};
use crate::catalog::{Catalog, HostKind, PortSpec};
use crate::host::{AssetReader, CommandCategory, PortErrorKind};
use crate::wellknown::EVENT;

/// The type the test host's records are.
pub(crate) const RECORDS_MIME: &str = "application/vnd.test.records+json";

/// A test host's source: its records of one kind.
pub(crate) const RECORDS: HostKind = HostKind {
    kind: "records",
    summary: "The host's records of one kind.",
    fields: &[
        req("of", Ty::Text, "Which kind."),
        opt("query", Ty::Json, "Which records."),
    ],
    accepts: &[],
    emits: &[
        PortSpec {
            name: "value",
            mimes: &[RECORDS_MIME],
            mode: PortMode::Value,
            doc: "The records.",
            user_only: false,
        },
        PortSpec {
            name: "changed",
            mimes: &[EVENT],
            mode: PortMode::Event,
            doc: "They changed.",
            user_only: false,
        },
        PortSpec {
            name: "log",
            mimes: &["text/plain"],
            mode: PortMode::Stream,
            doc: "What it did.",
            user_only: false,
        },
    ],
    category: None,
};

/// A test host's sink that saves a record at once.
pub(crate) const SAVE: HostKind = HostKind {
    kind: "save",
    summary: "Saves a record.",
    fields: &[],
    accepts: &[PortSpec {
        name: "save",
        mimes: &["application/json"],
        mode: PortMode::Event,
        doc: "The record.",
        user_only: false,
    }],
    emits: &[PortSpec {
        name: "saved",
        mimes: &["application/json"],
        mode: PortMode::Event,
        doc: "What was saved.",
        user_only: false,
    }],
    category: None,
};

/// A test host's sink that removes a record, asking first.
pub(crate) const REMOVE: HostKind = HostKind {
    kind: "remove",
    summary: "Removes a record.",
    fields: &[opt("title", Ty::Text, "What it asks to do.")],
    accepts: &[
        PortSpec {
            name: "remove",
            mimes: &["*/*"],
            mode: PortMode::Event,
            doc: "Which record.",
            user_only: false,
        },
        PortSpec {
            name: "open",
            mimes: &["*/*"],
            mode: PortMode::Value,
            doc: "The record open in the panel.",
            user_only: false,
        },
    ],
    emits: &[],
    category: Some(CommandCategory::Destructive),
};

/// A test host's sink that starts work (such as an agent), taking only
/// what the user does.
pub(crate) const START: HostKind = HostKind {
    kind: "start",
    summary: "Starts work on records.",
    fields: &[opt("title", Ty::Text, "What it starts.")],
    accepts: &[
        PortSpec {
            name: "go",
            mimes: &["*/*"],
            mode: PortMode::Event,
            doc: "Start it.",
            user_only: false,
        }
        .only_by_user(),
        PortSpec {
            name: "open",
            mimes: &["*/*"],
            mode: PortMode::Value,
            doc: "The record open in the panel.",
            user_only: false,
        },
    ],
    emits: &[
        PortSpec {
            name: "started",
            mimes: &["application/json"],
            mode: PortMode::Event,
            doc: "What it started.",
            user_only: false,
        },
        PortSpec {
            name: "state",
            mimes: &["application/json"],
            mode: PortMode::Value,
            doc: "How it stands.",
            user_only: false,
        },
    ],
    category: None,
};

/// The baseline with the test host's nodes.
pub(crate) fn host_catalog() -> Catalog {
    let mut catalog = Catalog::baseline();
    catalog.add_host_sources(&[RECORDS]);
    catalog.add_host_sinks(&[SAVE, REMOVE, START]);
    catalog
}

/// A panel with no assets.
pub(crate) struct NoAssets;

impl AssetReader for NoAssets {
    fn read(&self, _panel: &str, _path: &str) -> Result<Option<Arc<[u8]>>, PortError> {
        Ok(None)
    }
}

/// A panel listing records, with buttons that save and remove one.
pub(crate) fn hosted_doc() -> Value {
    json!({
        "pipeui": 1, "id": "panel", "title": "Panel", "edits": ["shot"],
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "text", "id": "shown"},
            {"kind": "log", "id": "log"},
            {"kind": "button", "id": "save-it", "label": "Save"},
            {"kind": "button", "id": "drop-it", "label": "Remove"},
            {"kind": "button", "id": "drop-quietly", "label": "Remove"}
        ]},
        "sources": {"rows": {"kind": "records", "of": "shot"}},
        "sinks": {
            "keep": {"kind": "save"},
            "drop": {"kind": "remove", "title": "Remove the record"},
            "drop-plain": {"kind": "remove"}
        },
        "pipes": [
            {"from": "rows.value", "to": "list.value"},
            {"from": "rows.changed", "to": "shown.value"},
            {"from": "rows.log", "to": "log.append"},
            {"from": "save-it.click", "to": "keep.save"},
            {"from": "keep.saved", "to": "shown.value"},
            {"from": "drop-it.click", "to": "drop.remove"},
            {"from": "drop-quietly.click", "to": "drop-plain.remove"}
        ]
    })
}

/// [`hosted_doc`], compiled against [`host_catalog`].
pub(crate) fn hosted() -> Compiled {
    crate::compile::compile(&hosted_doc(), &host_catalog(), &NoAssets)
        .unwrap_or_else(|report| panic!("{report}"))
}

/// A named payload of JSON typed `mime`.
fn named(port: &str, mime: &str, value: Value) -> Named {
    Named {
        port: port.to_owned(),
        payload: Payload::json_as(Mime::parse(mime).unwrap(), &value),
    }
}

/// What the host source `rows` delivered.
fn rows(result: Result<Vec<Named>, PortError>) -> Input {
    Input::Host {
        node: "rows".to_owned(),
        result,
    }
}

/// The one host call the effects asked for.
fn sent(effects: &[Effect]) -> (RunId, HostCall, Named, Option<ResolvedCommand>) {
    match &asks(effects)[..] {
        [
            Effect::HostSend {
                run,
                call,
                input,
                approval,
            },
        ] => (*run, call.clone(), input.clone(), approval.clone()),
        other => panic!("{other:?}"),
    }
}

/// A click on `node`.
fn click(node: &str) -> Input {
    element(node, "click", json!({"type": "click"}))
}

#[test]
fn a_host_source_subscribes_at_open_and_ends_like_a_watch() {
    let (mut engine, effects) = open(hosted());
    let call = HostCall {
        panel: "panel".to_owned(),
        node: "rows".to_owned(),
        kind: "records".to_owned(),
        config: json!({"of": "shot"}).as_object().cloned().unwrap(),
        bound: Vec::new(),
        by_user: false,
    };
    assert_eq!(asks(&effects), vec![Effect::Subscribe(call)]);
    let effects = engine.input(Input::Close);
    assert_eq!(
        asks(&effects),
        vec![Effect::Unwatch {
            node: "rows".to_owned()
        }]
    );
    // A preview reads too.
    let effects = Engine::preview(hosted()).input(Input::Open);
    assert!(matches!(&asks(&effects)[..], [Effect::Subscribe(_)]));
}

#[test]
fn what_a_host_source_delivers_goes_out_on_its_ports() {
    let (mut engine, _) = open(hosted());
    let effects = engine.input(rows(Ok(vec![
        named("value", RECORDS_MIME, json!([{"key": "shot/a"}])),
        named("changed", EVENT, json!({"type": "changed"})),
        Named {
            port: "log".to_owned(),
            payload: Payload::text("read 1"),
        },
    ])));
    assert_eq!(
        json_at(&effects, "list.value"),
        vec![json!([{"key": "shot/a"}])]
    );
    assert_eq!(
        json_at(&effects, "shown.value"),
        vec![json!({"type": "changed"})]
    );
    assert_eq!(text_at(&effects, "log.append"), "read 1");
    assert!(states(&effects).contains(&("rows".to_owned(), NodeState::Ok)));
    // A port it doesn't have, or a type its port doesn't take, is an issue.
    let effects = engine.input(rows(Ok(vec![named("nope", RECORDS_MIME, json!([]))])));
    assert_eq!(
        issues(&effects),
        vec![(
            "rows".to_owned(),
            Some("rows emitted on \"nope\", which it doesn't have".to_owned())
        )]
    );
    let effects = engine.input(rows(Ok(vec![named(
        "value",
        "application/json",
        json!([]),
    )])));
    assert_eq!(
        issues(&effects).last(),
        Some(&(
            "rows".to_owned(),
            Some("rows emitted application/json on value, which doesn't take it".to_owned())
        ))
    );
    // A failure shows, and the next delivery clears it.
    let error = PortError::new(PortErrorKind::Io, "the records can't be read");
    let effects = engine.input(rows(Err(error)));
    assert!(states(&effects).contains(&(
        "rows".to_owned(),
        NodeState::Failed("the records can't be read".to_owned())
    )));
    let effects = engine.input(rows(Ok(Vec::new())));
    assert_eq!(issues(&effects), vec![("rows".to_owned(), None)]);
}

#[test]
fn a_host_sink_hands_each_value_to_the_host_and_emits_what_comes_back() {
    let (mut engine, _) = open(hosted());
    let effects = engine.input(click("save-it"));
    let (run, call, input, approval) = sent(&effects);
    assert_eq!((call.node.as_str(), call.kind.as_str()), ("keep", "save"));
    assert_eq!(input.port, "save");
    assert_eq!(input.payload.as_json().unwrap(), json!({"type": "click"}));
    assert_eq!(approval, None);
    assert!(states(&effects).contains(&("keep".to_owned(), NodeState::Running(run))));
    let done = Input::HostDone {
        run,
        result: Ok(vec![named(
            "saved",
            "application/json",
            json!({"key": "shot/a"}),
        )]),
    };
    let effects = engine.input(done.clone());
    assert_eq!(
        json_at(&effects, "shown.value"),
        vec![json!({"key": "shot/a"})]
    );
    assert!(states(&effects).contains(&("keep".to_owned(), NodeState::Ok)));
    // A call already done is not done again.
    assert_eq!(asks(&engine.input(done)), vec![]);
    // A failure is an issue on the sink.
    let (run, ..) = sent(&engine.input(click("save-it")));
    let error = PortError::new(PortErrorKind::Invalid, "the record doesn't fit its kind");
    let effects = engine.input(Input::HostDone {
        run,
        result: Err(error),
    });
    assert_eq!(
        issues(&effects),
        vec![(
            "keep".to_owned(),
            Some("the record doesn't fit its kind".to_owned())
        )]
    );
}

#[test]
fn a_host_sink_with_a_category_asks_first_by_its_title() {
    let (mut engine, _) = open(hosted());
    let (run, _, _, approval) = sent(&engine.input(click("drop-it")));
    let command = approval.unwrap();
    assert_eq!(command.title, "Remove the record");
    assert_eq!(command.argv, vec!["remove", "{\"type\":\"click\"}"]);
    assert_eq!(command.category, CommandCategory::Destructive);
    assert_eq!(
        (command.panel.as_str(), command.node.as_str()),
        ("panel", "drop")
    );
    // Always allow is pinned to the declaration.
    let (_, _, _, plain) = sent(&engine.input(click("drop-quietly")));
    let plain = plain.unwrap();
    assert_eq!(plain.title, "drop-plain");
    assert_ne!(plain.template, command.template);
    let effects = engine.input(Input::Approval {
        run,
        approval: Approval::Ask,
    });
    assert_eq!(
        states(&effects),
        vec![("drop".to_owned(), NodeState::AwaitingApproval(run))]
    );
    let effects = engine.input(Input::Approval {
        run,
        approval: Approval::Allow,
    });
    assert_eq!(
        states(&effects),
        vec![("drop".to_owned(), NodeState::Running(run))]
    );
    // Allowed, it can't be cancelled any more; it runs to its end.
    let effects = engine.input(Input::Cancel {
        node: "drop".to_owned(),
    });
    assert_eq!(asks(&effects), vec![]);
    let effects = engine.input(Input::HostDone {
        run,
        result: Ok(Vec::new()),
    });
    assert_eq!(states(&effects), vec![("drop".to_owned(), NodeState::Ok)]);
}

#[test]
fn a_denied_host_call_is_an_issue_and_a_waiting_one_can_be_cancelled() {
    let (mut engine, _) = open(hosted());
    let (run, ..) = sent(&engine.input(click("drop-it")));
    let effects = engine.input(Input::Approval {
        run,
        approval: Approval::Deny {
            reason: "denied by the user".to_owned(),
        },
    });
    let message = "drop did nothing: denied by the user".to_owned();
    assert_eq!(
        issues(&effects),
        vec![("drop".to_owned(), Some(message.clone()))]
    );
    assert_eq!(
        states(&effects),
        vec![("drop".to_owned(), NodeState::Failed(message))]
    );
    let (run, ..) = sent(&engine.input(click("drop-it")));
    let effects = engine.input(Input::Cancel {
        node: "drop".to_owned(),
    });
    assert_eq!(asks(&effects), vec![Effect::CancelRun { run }]);
    assert_eq!(states(&effects), vec![("drop".to_owned(), NodeState::Idle)]);
    // An answer for a call that is gone is ignored.
    let effects = engine.input(Input::Approval {
        run,
        approval: Approval::Allow,
    });
    assert_eq!(effects, vec![]);
}

#[test]
fn closing_or_changing_a_host_sink_cancels_its_waiting_calls() {
    let (mut engine, _) = open(hosted());
    let (waiting, ..) = sent(&engine.input(click("drop-it")));
    let (running, ..) = sent(&engine.input(click("save-it")));
    let effects = engine.input(Input::Close);
    assert!(asks(&effects).contains(&Effect::CancelRun { run: waiting }));
    assert!(!asks(&effects).contains(&Effect::CancelRun { run: running }));
    // What a dropped call returns is dropped too.
    engine.input(Input::Open);
    let effects = engine.input(Input::HostDone {
        run: running,
        result: Ok(vec![named("saved", "application/json", json!(1))]),
    });
    assert!(json_at(&effects, "shown.value").is_empty());
    // A reload that changes the sink cancels what waits for it.
    let (waiting, ..) = sent(&engine.input(click("drop-it")));
    let mut doc = hosted_doc();
    doc["sinks"]["drop"]["title"] = json!("Remove it now");
    let changed = crate::compile::compile(&doc, &host_catalog(), &NoAssets).unwrap();
    let effects = engine.input(Input::Reload(Box::new(changed)));
    assert!(asks(&effects).contains(&Effect::CancelRun { run: waiting }));
}

#[test]
fn a_preview_never_hands_anything_to_the_host() {
    let mut engine = Engine::preview(hosted());
    engine.input(Input::Open);
    let effects = engine.input(click("save-it"));
    assert_eq!(asks(&effects), vec![]);
}

#[test]
fn approval_strips_show_a_line_of_the_value() {
    let mut compiled = graph()
        .element("in", &[("value", PortMode::Value)])
        .sink("drop", json!({"kind": "remove"}))
        .edge("in.value", "drop.remove")
        .build();
    if let Some(NodeKind::Sink(crate::doc::Sink::Host(host))) =
        compiled.nodes.get_mut("drop").map(|node| &mut node.kind)
    {
        host.category = REMOVE.category;
    }
    let (mut engine, _) = open(compiled);
    let shown = |engine: &mut Engine, signal: Payload| {
        let effects = engine.input(Input::Element(ElementEvent {
            node: "in".to_owned(),
            port: "value".to_owned(),
            signal,
        }));
        sent(&effects).3.unwrap().argv[1].clone()
    };
    let cap = crate::engine::hosted::SHOWN;
    let text = Payload::text(&format!("two\n{}", "x".repeat(cap + 5)));
    assert_eq!(
        shown(&mut engine, text),
        format!("two {}...", "x".repeat(cap - 4))
    );
    let bytes = Payload::new(
        Mime::parse("image/png").unwrap(),
        Arc::from(&[0xff_u8, 0][..]),
    );
    assert_eq!(shown(&mut engine, bytes), "2 bytes of image/png");
}

#[test]
fn a_value_port_of_a_sink_that_asks_first_is_handed_over_at_once() {
    let doc = json!({
        "pipeui": 1, "id": "panel", "title": "Panel",
        "ui": {"kind": "column", "children": [
            {"kind": "text_input", "id": "which", "label": "Which"},
            {"kind": "button", "id": "drop-it", "label": "Remove"}
        ]},
        "sinks": {"drop": {"kind": "remove", "title": "Remove the record"}},
        "pipes": [
            {"from": "which.value", "to": "drop.open"},
            {"from": "drop-it.click", "to": "drop.remove"}
        ]
    });
    let compiled = crate::compile::compile(&doc, &host_catalog(), &NoAssets)
        .unwrap_or_else(|report| panic!("{report}"));
    let (mut engine, _) = open(compiled);
    // What the sink is bound to is state: no approval.
    let (_, _, input, approval) = sent(&engine.input(element("which", "value", json!("a"))));
    assert_eq!((input.port.as_str(), approval), ("open", None));
    // Its action still asks first.
    let (_, _, input, approval) = sent(&engine.input(click("drop-it")));
    assert_eq!(input.port, "remove");
    assert!(approval.is_some());
}
