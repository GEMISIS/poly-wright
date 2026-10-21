//! Sinks: file writes (validation, debounce, bases, conflicts), state,
//! agent, notify.

use super::*;
use crate::host::{Base, PortErrorKind, Storage, WriteError};

/// A config file bound to a form both ways, with probes on the sink.
fn form_graph(create: bool) -> Compiled {
    graph()
        .schema(
            "config",
            json!({"type": "object", "required": ["region"],
                   "properties": {"region": {"type": "string", "pattern": "^[a-z]+-[a-z]+-[0-9]$"}}}),
        )
        .source("cfg", json!({"kind": "file", "path": "deploy.json", "mime": "application/json; schema=config"}))
        .element("form", &[("submit", PortMode::Event), ("dirty", PortMode::Value)])
        .sink("save", json!({"kind": "file", "path": "deploy.json",
                              "mime": "application/json; schema=config", "create": create}))
        .element("out", &[])
        .edge("cfg.value", "form.value")
        .edge("form.submit", "save.write")
        .edge("save.conflict", "form.conflict")
        .edge("save.written", "out.written")
        .edge("save.error", "out.error")
        .build()
}

/// The disk content read for `node`.
fn read(node: &str, text: Option<&str>) -> Input {
    Input::FileRead {
        node: node.to_owned(),
        path: path("deploy.json"),
        result: Ok(text.map(|t| Arc::from(t.as_bytes()))),
    }
}

/// The one write the effects asked for.
fn written(effects: &[Effect]) -> (Arc<[u8]>, Base) {
    match &asks(effects)[..] {
        [Effect::WriteFile { data, base, .. }] => (data.clone(), *base),
        other => panic!("{other:?}"),
    }
}

/// The result of the write in flight.
fn landed(result: Result<ContentHash, WriteError>) -> Input {
    Input::FileWritten {
        node: "save".to_owned(),
        path: path("deploy.json"),
        result,
    }
}

const DISK: &str = "{\"region\":\"us-east-1\"}";

#[test]
fn a_save_is_validated_debounced_pretty_printed_and_based_on_what_was_read() {
    let (mut engine, _) = open(form_graph(false));
    engine.input(read("cfg", Some(DISK)));
    let effects = engine.input(element("form", "submit", json!({"region": "eu-west-1"})));
    assert_eq!(asks(&effects), vec![Effect::SetTimer { at_ms: 300 }]);
    let effects = engine.input(Input::Tick { now_ms: 300 });
    let (data, base) = written(&effects);
    assert_eq!(&*data, b"{\n  \"region\": \"eu-west-1\"\n}\n");
    assert_eq!(base, Base::Hash(ContentHash::of(DISK.as_bytes())));
    // Another save while writing waits for the write to land.
    engine.input(element("form", "submit", json!({"region": "eu-west-2"})));
    assert_eq!(asks(&engine.input(Input::Tick { now_ms: 700 })), vec![]);
    let hash = ContentHash::of(&data);
    let effects = engine.input(landed(Ok(hash)));
    assert_eq!(
        json_at(&effects, "out.written"),
        vec![json!({"path": "deploy.json"})]
    );
    assert_eq!(json_at(&effects, "form.conflict"), vec![json!(null)]);
    // The source took the written content without a read.
    assert_eq!(
        json_at(&effects, "form.value"),
        vec![json!({"region": "eu-west-1"})]
    );
    let (_, base) = written(&effects);
    assert_eq!(base, Base::Hash(hash));
    // The watcher's echo of our own write changes nothing.
    let echo = String::from_utf8(data.to_vec()).unwrap();
    assert_eq!(engine.input(read("cfg", Some(&echo))), vec![]);
}

#[test]
fn an_invalid_save_is_refused_with_errors() {
    let (mut engine, _) = open(form_graph(false));
    engine.input(read("cfg", Some(DISK)));
    let effects = engine.input(element("form", "submit", json!({"region": "Mars"})));
    assert_eq!(asks(&effects), vec![]);
    let error = &json_at(&effects, "out.error")[0];
    assert_eq!(error["node"], json!("save"));
    assert_eq!(error["errors"][0]["pointer"], json!("/region"));
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("deploy.json's schema")
    );
    assert_eq!(issues(&effects).len(), 1);
}

#[test]
fn a_save_over_an_outside_edit_is_a_conflict_while_the_form_is_dirty() {
    let (mut engine, _) = open(form_graph(false));
    engine.input(read("cfg", Some(DISK)));
    engine.input(element("form", "dirty", json!(true)));
    // An outside edit arrives while the form has unsaved edits.
    let outside = "{\"region\":\"ap-south-1\"}";
    let effects = engine.input(read("cfg", Some(outside)));
    assert_eq!(
        json_at(&effects, "form.value"),
        vec![json!({"region": "ap-south-1"})]
    );
    engine.input(element("form", "submit", json!({"region": "eu-west-1"})));
    let (_, base) = written(&engine.input(Input::Tick { now_ms: 300 }));
    // The base is what the form was editing, not the outside edit.
    assert_eq!(base, Base::Hash(ContentHash::of(DISK.as_bytes())));
    let current = ContentHash::of(outside.as_bytes());
    let effects = engine.input(landed(Err(WriteError::Conflict {
        current: Some(current),
    })));
    assert_eq!(
        asks(&effects),
        vec![Effect::ReadFile {
            node: "save".to_owned(),
            path: path("deploy.json")
        }]
    );
    assert_eq!(states(&effects)[0].0, "save");
    let effects = engine.input(read("save", Some(outside)));
    assert_eq!(
        json_at(&effects, "form.conflict"),
        vec![json!({"region": "ap-south-1"})]
    );
    // Saving again goes over the outside edit.
    engine.input(element("form", "submit", json!({"region": "eu-west-1"})));
    let (_, base) = written(&engine.input(Input::Tick { now_ms: 600 }));
    assert_eq!(base, Base::Hash(current));
}

#[test]
fn a_missing_file_is_created_only_when_allowed() {
    let (mut engine, _) = open(form_graph(true));
    engine.input(read("cfg", None));
    engine.input(element("form", "submit", json!({"region": "eu-west-1"})));
    let (_, base) = written(&engine.input(Input::Tick { now_ms: 300 }));
    assert_eq!(base, Base::Absent);
    // A conflict on a file that vanished: the next write expects it absent.
    engine.input(landed(Err(WriteError::Conflict { current: None })));
    let effects = engine.input(read("save", None));
    assert_eq!(
        signals(&effects, "form.conflict"),
        vec![Signal::Value(Payload::new(
            Mime::parse("application/json; schema=config").unwrap(),
            Arc::from(Vec::new()),
        ))]
    );
    let (mut engine, _) = open(form_graph(false));
    engine.input(read("cfg", None));
    engine.input(element("form", "submit", json!({"region": "eu-west-1"})));
    let effects = engine.input(Input::Tick { now_ms: 300 });
    assert_eq!(asks(&effects), vec![]);
    let error = &json_at(&effects, "out.error")[0];
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("may not create it")
    );
}

#[test]
fn write_failures_and_stray_results() {
    let (mut engine, _) = open(form_graph(false));
    // A result with no write in flight, or for a node that isn't a sink.
    assert_eq!(engine.input(landed(Ok(ContentHash(1)))), vec![]);
    let stray = Input::FileWritten {
        node: "out".to_owned(),
        path: path("x"),
        result: Ok(ContentHash(1)),
    };
    assert_eq!(engine.input(stray), vec![]);
    engine.input(element("form", "submit", json!({"region": "eu-west-1"})));
    let (_, base) = written(&engine.input(Input::Tick { now_ms: 300 }));
    // Nothing was read yet: write whatever is there.
    assert_eq!(base, Base::Any);
    let error = WriteError::Port(PortError::new(PortErrorKind::Denied, "fenced"));
    let effects = engine.input(landed(Err(error)));
    assert_eq!(
        json_at(&effects, "out.error")[0]["message"],
        json!("fenced")
    );
    // A failed read after a conflict shows on the sink.
    let failed = Input::FileRead {
        node: "save".to_owned(),
        path: path("deploy.json"),
        result: Err(PortError::new(PortErrorKind::Io, "disk")),
    };
    assert_eq!(
        issues(&engine.input(failed)),
        vec![("save".to_owned(), Some("disk".to_owned()))]
    );
}

#[test]
fn text_files_are_written_as_they_are() {
    let compiled = graph()
        .element("editor", &[("value", PortMode::Value)])
        .sink("notes", json!({"kind": "file", "path": "notes.md"}))
        .edge("editor.value", "notes.write")
        .build();
    let (mut engine, _) = open(compiled);
    engine.input(Input::Element(ElementEvent {
        node: "editor".to_owned(),
        port: "value".to_owned(),
        signal: Payload::text("# Notes"),
    }));
    let effects = engine.input(Input::Tick { now_ms: 300 });
    let (data, _) = written(&effects);
    assert_eq!(&*data, b"# Notes");
}

#[test]
fn binary_files_are_written_byte_for_byte_when_type_signature_and_size_fit() {
    let compiled = graph()
        .element("editor", &[("sheet", PortMode::Event)])
        .sink(
            "png",
            json!({"kind": "file", "path": "art/sheet.png", "create": true}),
        )
        .sink(
            "blob",
            json!({"kind": "file", "path": "art/sheet.bin", "create": true}),
        )
        .sink("notes", json!({"kind": "file", "path": "notes.md"}))
        .edge("editor.sheet", "png.write")
        .edge("editor.sheet", "blob.write")
        .edge("editor.sheet", "notes.write")
        .build();
    let (mut engine, _) = open(compiled);
    let mut send = |mime: &str, bytes: &[u8]| {
        let mime = Mime::parse(mime).unwrap();
        engine.input(Input::Element(ElementEvent {
            node: "editor".to_owned(),
            port: "sheet".to_owned(),
            signal: Payload::new(mime, Arc::from(bytes)),
        }))
    };
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\xff\0";
    let effects = send("image/png", png);
    let refused = issues(&effects);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(
        refused[0].1.as_deref().is_some_and(|why| why
            == "notes.md is text/markdown, and image/png can't be written to it, so nothing \
                was written"),
        "{refused:?}"
    );
    let effects = engine.input(Input::Tick { now_ms: 300 });
    let mut wrote: Vec<(String, Vec<u8>)> = asks(&effects)
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::WriteFile { path, data, .. } => Some((path.to_string(), data.to_vec())),
            _ => None,
        })
        .collect();
    wrote.sort();
    assert_eq!(
        wrote,
        vec![
            ("art/sheet.bin".to_owned(), png.to_vec()),
            ("art/sheet.png".to_owned(), png.to_vec()),
        ]
    );
    let mut why = |mime: &str, bytes: &[u8]| {
        let effects = engine.input(Input::Element(ElementEvent {
            node: "editor".to_owned(),
            port: "sheet".to_owned(),
            signal: Payload::new(Mime::parse(mime).unwrap(), Arc::from(bytes)),
        }));
        issues(&effects)
            .into_iter()
            .filter(|(node, _)| node == "png")
            .find_map(|(_, why)| why)
    };
    // Raw bytes may be any binary file's, but must look like it.
    assert_eq!(
        why("application/octet-stream", b"not a png").as_deref(),
        Some("the bytes aren't image/png data, so nothing was written to art/sheet.png")
    );
    assert_eq!(
        why("image/jpeg", b"\xff\xd8\xff").as_deref(),
        Some(
            "art/sheet.png is image/png, and image/jpeg can't be written to it, so nothing was written"
        )
    );
    assert_eq!(
        why("text/plain", b"hello").as_deref(),
        Some(
            "art/sheet.png is image/png, and text/plain can't be written to it, so nothing was written"
        )
    );
    let huge = vec![0; crate::engine::MAX_WRITE + 1];
    assert_eq!(
        why("image/png", &huge),
        Some(format!(
            "{} bytes is more than a file sink writes ({}), so nothing was written to \
             art/sheet.png",
            huge.len(),
            crate::engine::MAX_WRITE
        ))
    );
}

#[test]
fn state_sinks_store_json_and_refuse_anything_else() {
    let compiled = graph()
        .element("input", &[("value", PortMode::Value)])
        .sink("save", json!({"kind": "state", "storage": "shared"}))
        .source("other", json!({"kind": "state", "key": "save"}))
        .edge("input.value", "save.set")
        .build();
    let (mut engine, _) = open(compiled);
    let effects = engine.input(element("input", "value", json!({"a": 1})));
    let key = StateKey {
        panel: "panel".to_owned(),
        key: "save".to_owned(),
        attach: None,
        storage: Storage::Shared,
    };
    assert_eq!(
        asks(&effects),
        vec![Effect::SaveState {
            key,
            value: json!({"a": 1})
        }]
    );
    let effects = engine.input(Input::Element(ElementEvent {
        node: "input".to_owned(),
        port: "value".to_owned(),
        signal: Payload::text("not json"),
    }));
    assert_eq!(asks(&effects), vec![]);
    assert_eq!(issues(&effects).len(), 1);
}

#[test]
fn agent_and_notify_sinks_become_effects() {
    let compiled = graph()
        .element("button", &[("click", PortMode::Event)])
        .sink("chat", json!({"kind": "agent", "label": "Fix"}))
        .sink("apply", json!({"kind": "agent", "mode": "change"}))
        .sink("titled", json!({"kind": "notify", "title": "Tests"}))
        .sink("plain", json!({"kind": "notify"}))
        .edge("button.click", "chat.send")
        .edge("button.click", "apply.send")
        .edge("button.click", "titled.send")
        .edge("button.click", "plain.send")
        .build();
    let (mut engine, _) = open(compiled);
    let message = json!({"title": "Done", "body": "All green"});
    let effects = engine.input(element("button", "click", message.clone()));
    let notify = |node: &str, title: &str, body: &str| Effect::Notify {
        node: node.to_owned(),
        title: title.to_owned(),
        body: body.to_owned(),
    };
    assert_eq!(
        effects,
        vec![
            Effect::Agent {
                node: "chat".to_owned(),
                mode: AgentMode::Ask,
                message: Payload::json(&message)
            },
            Effect::Agent {
                node: "apply".to_owned(),
                mode: AgentMode::Change,
                message: Payload::json(&message)
            },
            notify("titled", "Done", "All green"),
            notify("plain", "Done", "All green"),
        ]
    );
    let effects = engine.input(Input::Element(ElementEvent {
        node: "button".to_owned(),
        port: "click".to_owned(),
        signal: Payload::text("3 failed"),
    }));
    assert_eq!(
        asks(&effects)[2..],
        [
            notify("titled", "Tests", "3 failed"),
            notify("plain", "Panel", "3 failed")
        ]
    );
    let effects = engine.input(element("button", "click", json!({"body": 1})));
    assert_eq!(asks(&effects)[3], notify("plain", "Panel", ""));
}

#[test]
fn a_stream_end_alone_writes_nothing() {
    let compiled = graph()
        .element("cmd", &[("out", PortMode::Stream)])
        .sink("file", json!({"kind": "file", "path": "a.txt"}))
        .sink("state", json!({"kind": "state"}))
        .edge("cmd.out", "file.write")
        .edge("cmd.out", "state.set")
        .build();
    let (mut engine, _) = open(compiled);
    engine.emit("cmd", "out", end(None));
    engine.settle();
    assert_eq!(engine.finish(), vec![]);
}
