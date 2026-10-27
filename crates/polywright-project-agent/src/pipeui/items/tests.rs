//! The project's items as pipeui's host nodes, over a real project folder
//! and a polling watch.

use polywright_context::testing::Seed;
use std::time::Duration;

use std::sync::mpsc::{self, Receiver};

use pipeui_core::path::ProjectPath;
use polywright_core::item::ItemKey;
use polywright_core::kind::{KindDef, KindId};
use polywright_core::store::FsStateStore;
use polywright_core::{ItemId, TaskId};
use polywright_testkit::{TempProject, tracing_guard};

use super::*;
use crate::pipeui::watch::Hub;

/// The service, as the sinks see it: it starts every agent but `nobody`,
/// and `busy` is always going already.
#[derive(Default)]
struct Host(Mutex<Vec<(String, PanelDispatch)>>);

impl ItemHost for Host {
    fn dispatch(&self, panel: &str, dispatch: PanelDispatch) -> Result<Dispatched, String> {
        let agent = dispatch.agent.clone();
        self.0.lock().unwrap().push((panel.to_owned(), dispatch));
        let task = TaskId("t1".to_owned());
        match agent.as_str() {
            "nobody" => Err("There is no agent called \"nobody\".".to_owned()),
            "busy" => Ok(Dispatched::Going(task, "Make it".to_owned())),
            _ => Ok(Dispatched::Started(task, "Made".to_owned())),
        }
    }

    fn agent_status(&self, agent: &str) -> AgentStatus {
        AgentStatus::missing(agent)
    }
}

/// Items over a project with cards, a polling watch and a runtime.
struct Setup {
    temp: TempProject,
    items: PolyItems,
    host: Arc<Host>,
    hub: Arc<Hub>,
    _runtime: tokio::runtime::Runtime,
}

impl Drop for Setup {
    fn drop(&mut self) {
        self.hub.stop();
    }
}

fn setup() -> Setup {
    let temp = TempProject::named("p")
        .with_marker()
        .with_file("art/a.png", "png");
    let store = Arc::new(FsStateStore::new(temp.path()));
    let card: KindDef = toml::from_str(
        r#"
id = "card"
name = "Card"
fields = { type = "object", properties = { title = { type = "string" } }, required = ["title"] }
[[parts]]
name = "picture"
accepts = ["image/*"]
[[parts]]
name = "script"
accepts = ["text/markdown"]
"#,
    )
    .unwrap();
    store.save_kind(&card).unwrap();
    let mut a = record("a", "First");
    a.parts = vec![picture("art/a.png")];
    store.save_item(&a).unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let hub = Hub::start(
        temp.path(),
        Arc::new(|_| {}),
        Some(Duration::from_millis(20)),
    );
    let host = Arc::new(Host::default());
    let items = PolyItems {
        root: temp.path().to_path_buf(),
        store,
        watcher: hub.watcher(),
        jobs: crate::pipeui::Jobs::untold(runtime.handle().clone()),
        host: host.clone(),
        statuses: Arc::default(),
        targets: Mutex::default(),
        subjects: Mutex::default(),
    };
    Setup {
        temp,
        items,
        host,
        hub,
        _runtime: runtime,
    }
}

/// A three-byte PNG picture at `file`, as a part records it.
fn picture(file: &str) -> PartRef {
    serde_json::from_value(json!({
        "slot": "picture", "path": file, "sha256": "0".repeat(64),
        "mime_type": "image/png", "size": 3
    }))
    .unwrap()
}

fn record(id: &str, title: &str) -> ItemRecord {
    let mut record = ItemRecord::new(KindId::new("card").unwrap(), ItemId(id.to_owned()));
    record.fields = json!({"title": title}).as_object().cloned().unwrap();
    record
}

fn call(kind: &str, config: Value) -> HostCall {
    HostCall {
        panel: "board".to_owned(),
        node: "n".to_owned(),
        kind: kind.to_owned(),
        config: config.as_object().cloned().unwrap(),
        bound: Vec::new(),
        by_user: true,
    }
}

/// A subscription's output, as a channel.
fn output() -> (HostOutput, Receiver<Result<Vec<Named>, PortError>>) {
    let (tx, rx) = mpsc::channel();
    let output: HostOutput = Arc::new(move |result| {
        let _ = tx.send(result);
    });
    (output, rx)
}

/// The next items value delivered.
fn next(rx: &Receiver<Result<Vec<Named>, PortError>>) -> Value {
    let delivered = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    assert_eq!(delivered[0].port, "value");
    assert_eq!(delivered[0].payload.mime.essence(), ITEMS);
    delivered[0].payload.as_json().unwrap()
}

/// `value` as JSON reaching a sink.
fn input(value: Value) -> Named {
    Named {
        port: "in".to_owned(),
        payload: Payload::json(&value),
    }
}

#[test]
fn an_items_source_reads_its_kind_and_follows_its_records_and_files() {
    let _trace = tracing_guard();
    let setup = setup();
    let (out, rx) = output();
    let source = setup
        .items
        .subscribe(&call("items", json!({"of": "card"})), out)
        .unwrap();
    let first = next(&rx);
    assert_eq!(first["kind"], json!("card"));
    assert_eq!(first["items"][0]["key"], json!("card/a"));
    assert_eq!(first["items"][0]["parts"][0]["status"], json!("present"));
    // A new record shows.
    setup.items.store.save_item(&record("b", "Second")).unwrap();
    let mut seen = next(&rx);
    while seen["items"].as_array().unwrap().len() < 2 {
        seen = next(&rx);
    }
    // Another file changing reads nothing again.
    std::fs::write(setup.temp.path().join("notes.md"), "notes").unwrap();
    std::thread::sleep(Duration::from_millis(100));
    // A part's file that changes shows as changed.
    std::fs::write(setup.temp.path().join("art/a.png"), "a bigger png").unwrap();
    while seen["items"][0]["parts"][0]["status"] != json!("changed") {
        seen = next(&rx);
    }
    source.cancel();
    std::thread::sleep(Duration::from_millis(100));
    while rx.try_recv().is_ok() {}
    setup.items.store.save_item(&record("c", "Third")).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    assert!(rx.try_recv().is_err(), "nothing after the source ends");
}

#[test]
fn a_query_keeps_some_items_and_bad_sources_are_refused() {
    let setup = setup();
    let (out, rx) = output();
    let only = call("items", json!({"of": "card", "query": {"title": "Nope"}}));
    let _source = setup.items.subscribe(&only, out.clone()).unwrap();
    assert_eq!(next(&rx)["items"], json!([]));
    let no_kind = setup
        .items
        .subscribe(&call("items", json!({})), out.clone());
    assert_eq!(no_kind.err().unwrap().message, "n needs \"of\"");
    let bad_query = call("items", json!({"of": "card", "query": []}));
    assert!(setup.items.subscribe(&bad_query, out.clone()).is_err());
    // A kind that can't be read fails on the source.
    let (out, rx) = output();
    let _bad = setup
        .items
        .subscribe(&call("items", json!({"of": "Card"})), out)
        .unwrap();
    let failed = rx
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap_err();
    assert_eq!(failed.kind, PortErrorKind::Io);
}

#[test]
fn a_source_wakes_for_its_records_and_parts_only() {
    let setup = setup();
    let (out, rx) = output();
    let reader = Reader {
        root: setup.temp.path().to_path_buf(),
        store: Arc::clone(&setup.items.store),
        kind: "card".to_owned(),
        query: None,
        output: out,
        records: ".polywright/items/card/".to_owned(),
        parts: Mutex::new(BTreeSet::from(["art/a.png".to_owned()])),
        reading: Mutex::new(()),
        live: AtomicBool::new(true),
    };
    let change = |path: &str, kind: ChangeKind| FileChange {
        path: ProjectPath::new(path).unwrap(),
        kind,
    };
    assert!(reader.touched(&[change(".polywright/items/card/x.yaml", ChangeKind::Created)]));
    assert!(reader.touched(&[change("art/a.png", ChangeKind::Modified)]));
    let moved = ChangeKind::Renamed {
        from: ProjectPath::new("art/a.png").unwrap(),
    };
    assert!(reader.touched(&[change("art/b.png", moved)]));
    assert!(!reader.touched(&[change("src/main.rs", ChangeKind::Modified)]));
    // An ended source reads nothing more.
    reader.live.store(false, Ordering::SeqCst);
    reader.read();
    assert!(rx.try_recv().is_err());
}

#[test]
fn parts_compare_by_size() {
    let temp = TempProject::new().with_file("a.png", "png");
    assert_eq!(
        part_status(temp.path(), &picture("a.png")),
        PartStatus::Present
    );
    assert_eq!(
        part_status(temp.path(), &picture("b.png")),
        PartStatus::Missing
    );
    std::fs::write(temp.path().join("a.png"), "longer").unwrap();
    assert!(matches!(
        part_status(temp.path(), &picture("a.png")),
        PartStatus::Changed { .. }
    ));
}

#[test]
fn item_sinks_change_records_checked_against_their_kinds() {
    let setup = setup();
    let items = &setup.items;
    let updated = items
        .send(
            &call("item_update", json!({"of": "card"})),
            &input(json!({"key": "card/a", "fields": {"title": "Renamed"}})),
        )
        .unwrap();
    assert_eq!(updated[0].port, "updated");
    assert_eq!(updated[0].payload.mime.essence(), ITEM);
    assert_eq!(
        updated[0].payload.as_json().unwrap()["fields"]["title"],
        json!("Renamed")
    );
    let unfit = items.send(
        &call("item_update", json!({})),
        &input(json!({"key": "card/a", "fields": {"title": null}})),
    );
    assert_eq!(unfit.unwrap_err().kind, PortErrorKind::Invalid);
    assert!(
        items
            .send(&call("item_update", json!({})), &input(json!({"x": 1})))
            .is_err()
    );
    let created = items
        .send(
            &call("item_create", json!({"of": "card"})),
            &input(json!({"id": "c", "fields": {"title": "Third"}})),
        )
        .unwrap();
    assert_eq!(
        created[0].payload.as_json().unwrap()["key"],
        json!("card/c")
    );
    let nowhere = items.send(&call("item_create", json!({})), &input(json!({})));
    assert_eq!(nowhere.unwrap_err().message, "n needs \"of\"");
    let untitled = items.send(
        &call("item_create", json!({"of": "card"})),
        &input(json!({})),
    );
    assert!(untitled.is_err());
    assert!(
        items
            .send(
                &call("item_create", json!({"of": "card"})),
                &input(json!(1))
            )
            .is_err()
    );
    // A delete takes the key as text too.
    let text = Named {
        port: "delete".to_owned(),
        payload: Payload::text("card/c"),
    };
    let deleted = items.send(&call("item_delete", json!({})), &text).unwrap();
    assert_eq!(deleted[0].port, "deleted");
    assert!(items.send(&call("item_delete", json!({})), &text).is_err());
    assert!(
        items
            .send(&call("item_delete", json!({})), &input(json!(1)))
            .is_err()
    );
    let unknown = items.send(&call("item_move", json!({})), &input(json!({})));
    assert_eq!(unknown.unwrap_err().kind, PortErrorKind::Unsupported);
}

#[test]
fn what_reaches_a_sink_must_read_as_json_or_text() {
    let setup = setup();
    let broken = Named {
        port: "in".to_owned(),
        payload: Payload::new(
            Mime::parse("application/json").unwrap(),
            Arc::from(&b"{"[..]),
        ),
    };
    assert!(
        setup
            .items
            .send(&call("item_update", json!({})), &broken)
            .is_err()
    );
    let bytes = Named {
        port: "in".to_owned(),
        payload: Payload::new(
            Mime::parse("text/plain").unwrap(),
            Arc::from(&[0xff_u8][..]),
        ),
    };
    assert!(
        setup
            .items
            .send(&call("item_delete", json!({})), &bytes)
            .is_err()
    );
}

#[test]
fn kinds_that_cant_be_read_refuse_every_change() {
    let setup = setup();
    let kinds = setup.temp.path().join(".polywright/kinds");
    std::fs::remove_dir_all(&kinds).unwrap();
    std::fs::write(&kinds, "not a folder").unwrap();
    let refused = setup.items.send(
        &call("item_update", json!({})),
        &input(json!({"key": "card/a"})),
    );
    assert_eq!(refused.unwrap_err().kind, PortErrorKind::Invalid);
    let unmade = setup.items.send(
        &call("item_create", json!({"of": "card"})),
        &input(json!({"fields": {"title": "x"}})),
    );
    assert_eq!(unmade.unwrap_err().kind, PortErrorKind::Invalid);
}

#[test]
fn a_dispatch_sink_starts_its_agent_on_the_items_it_is_sent() {
    let setup = setup();
    let sink = call(
        "dispatch",
        json!({"agent": "painter", "title": "Paint it", "prompt": "Paint."}),
    );
    let started = setup
        .items
        .send(
            &sink,
            &input(json!({"items": ["card/a"], "prompt": "Brighter.", "target": "card/a"})),
        )
        .unwrap();
    assert_eq!(
        started[0].payload.as_json().unwrap(),
        json!({"task": "t1", "title": "Made"})
    );
    assert_eq!(started[1].port, "state");
    assert_eq!(started[1].payload.mime.essence(), STATUS);
    assert_eq!(
        started[1].payload.as_json().unwrap(),
        json!({"level": "pending", "text": "Started Made"})
    );
    let asked = setup.host.0.lock().unwrap()[0].clone();
    assert_eq!(asked.0, "board");
    let key = ItemKey {
        kind: KindId::new("card").unwrap(),
        id: ItemId("a".to_owned()),
    };
    assert_eq!(
        asked.1,
        PanelDispatch {
            agent: "painter".to_owned(),
            title: Some("Paint it".to_owned()),
            prompt: Some("Paint.".to_owned()),
            request: Dispatch {
                items: vec![key.clone()],
                prompt: Some("Brighter.".to_owned()),
                target: Some(key),
                animation: None,
            },
        }
    );
    // An agent that can't start says why on `error`, and its state.
    let refused = setup
        .items
        .send(
            &call("dispatch", json!({"agent": "nobody"})),
            &input(json!({"type": "click"})),
        )
        .unwrap();
    assert_eq!(refused[0].port, "state");
    assert_eq!(refused[0].payload.as_json().unwrap()["level"], "warn");
    assert_eq!(refused[1].port, "error");
    assert!(refused[1].payload.as_text().unwrap().contains("nobody"));
    // A run on the same items going already is never started again.
    let going = setup
        .items
        .send(
            &call("dispatch", json!({"agent": "busy"})),
            &input(json!({"type": "click"})),
        )
        .unwrap();
    let said = going[1].payload.as_text().unwrap();
    assert_eq!(
        said,
        "Make it is still going: wait for it to finish, or stop it, before starting busy again."
    );
    assert_eq!(going[0].payload.as_json().unwrap()["text"], said);
    // On items, it says so.
    let going = setup
        .items
        .send(
            &call("dispatch", json!({"agent": "busy"})),
            &input(json!({"items": ["shot/a"]})),
        )
        .unwrap();
    let said = going[1].payload.as_text().unwrap();
    assert!(
        said.starts_with("Make it is still going on these items: ")
            && said.ends_with("starting busy on them again."),
        "{said}"
    );
    let no_agent = setup
        .items
        .send(&call("dispatch", json!({})), &input(json!({})));
    assert!(no_agent.is_err());
    let bad = setup.items.send(&sink, &input(json!({"items": 1})));
    assert!(bad.is_err());
}

#[test]
fn a_sink_refuses_to_start_work_the_user_did_not_ask_for() {
    let setup = setup();
    let unasked = |kind: &str, config: Value| HostCall {
        by_user: false,
        ..call(kind, config)
    };
    let named = |port: &str, value: Value| Named {
        port: port.to_owned(),
        payload: Payload::json(&value),
    };
    let dispatch = named("dispatch", json!({"items": ["card/a"]}));
    let refused = setup
        .items
        .send(
            &unasked("dispatch", json!({"agent": "painter", "title": "Paint it"})),
            &dispatch,
        )
        .unwrap_err();
    assert_eq!(refused.kind, PortErrorKind::Denied);
    assert_eq!(
        refused.message,
        "This panel tried to set off Paint it on its own; PolyWright stopped it."
    );
    let untitled = setup
        .items
        .send(
            &unasked("item_create", json!({"of": "card"})),
            &named("create", json!({})),
        )
        .unwrap_err();
    assert_eq!(
        untitled.message,
        "This panel tried to set off n on its own; PolyWright stopped it."
    );
    assert!(setup.host.0.lock().unwrap().is_empty());
    // What only binds the sink still reaches it.
    let bound = setup.items.send(
        &unasked("item_update", json!({})),
        &named("subject", json!({"key": "card/a"})),
    );
    assert_eq!(bound.unwrap(), Vec::new());
}

#[test]
fn an_agent_status_source_sends_its_agent_s_status_on_every_port() {
    let setup = setup();
    let (out, rx) = output();
    let source = setup
        .items
        .subscribe(
            &call("agent_status", json!({"agent": "painter"})),
            out.clone(),
        )
        .unwrap();
    let sent = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    let ports: Vec<&str> = sent.iter().map(|named| named.port.as_str()).collect();
    assert_eq!(ports, ["value", "status", "busy", "disabled"]);
    assert_eq!(sent[0].payload.as_json().unwrap()["state"], "missing");
    assert_eq!(sent[1].payload.mime.essence(), STATUS);
    assert_eq!(sent[3].payload.as_json().unwrap(), json!(true));
    source.cancel();
    let unnamed = setup.items.subscribe(&call("agent_status", json!({})), out);
    assert_eq!(unnamed.err().unwrap().message, "n needs \"agent\"");
}

#[test]
fn an_item_part_sink_with_nothing_picked_waits_for_an_item() {
    let setup = setup();
    let sink = call("item_part", json!({"of": "card"}));
    let named = |port: &str, value: Value| Named {
        port: port.to_owned(),
        payload: Payload::json(&value),
    };
    let png = Payload::new(Mime::parse("image/png").unwrap(), Arc::from(&b"edited"[..]));
    let write = Named {
        port: "write".to_owned(),
        payload: png,
    };
    setup
        .items
        .send(&sink, &named("target", json!({"key": "card/a"})))
        .unwrap();
    // A selection with nothing picked: no error, nothing to show, and the
    // item it had is forgotten, so a save says to pick one.
    for nothing in [
        Value::Null,
        json!({}),
        json!({"key": null}),
        json!({"key": " ", "slot": "picture"}),
    ] {
        let told = setup.items.send(&sink, &named("target", nothing.clone()));
        assert!(told.unwrap().is_empty(), "{nothing}");
        let saved = setup.items.send(&sink, &write);
        assert!(saved.unwrap_err().message.contains("pick the item first"));
    }
    // A bare key is no target: it says how to name one.
    let bare = setup.items.send(&sink, &named("target", json!("card/a")));
    assert!(bare.unwrap_err().message.contains("say which item's file"));
}

#[test]
fn a_text_part_comes_back_as_its_text_for_a_text_input() {
    // A chapter's markdown script was sent as JSON null, and the editor
    // showed "null": a text part is sent as the text it is.
    let setup = setup();
    let sink = call("item_part", json!({"of": "card"}));
    let target = Named {
        port: "target".to_owned(),
        payload: Payload::json(&json!({"key": "card/a", "slot": "script"})),
    };
    assert!(setup.items.send(&sink, &target).unwrap().is_empty());
    let script = "# Chapter 1\nThe vale wakes.";
    std::fs::write(setup.temp.path().join("art/a.md"), script).unwrap();
    let mut a = record("a", "First");
    let part = json!({"slot": "script", "path": "art/a.md", "sha256": "0".repeat(64),
        "mime_type": "text/markdown", "size": script.len()});
    a.parts = vec![picture("art/a.png"), serde_json::from_value(part).unwrap()];
    FsStateStore::new(setup.temp.path()).save_item(&a).unwrap();
    let content = setup.items.send(&sink, &target).unwrap();
    assert_eq!(content[0].port, "content");
    assert_eq!(content[0].payload.mime.essence(), "text/plain");
    assert_eq!(content[0].payload.as_text().unwrap(), script);
    // Bytes that aren't text are no script: null, as for a JSON part.
    assert_eq!(
        part_content(b"\xff\xfe", true).payload.as_json().unwrap(),
        Value::Null
    );
}

#[test]
fn an_item_part_sink_reads_the_part_it_is_told_and_saves_an_editor_s_file() {
    let setup = setup();
    let sink = call("item_part", json!({"of": "card"}));
    let named = |port: &str, payload: Payload| Named {
        port: port.to_owned(),
        payload,
    };
    let png = Payload::new(Mime::parse("image/png").unwrap(), Arc::from(&b"edited"[..]));
    // Nothing is saved before the sink knows which part.
    let early = setup.items.send(&sink, &named("write", png.clone()));
    assert_eq!(early.unwrap_err().kind, PortErrorKind::Invalid);
    // A picture's part has no JSON to hand back: its content is null.
    let told = setup
        .items
        .send(
            &sink,
            &named("target", Payload::json(&json!({"key": "card/a"}))),
        )
        .unwrap();
    assert_eq!(told[0].port, "content");
    assert_eq!(told[0].payload.as_json().unwrap(), Value::Null);
    let saved = setup.items.send(&sink, &named("write", png)).unwrap();
    assert_eq!(saved[0].port, "written");
    assert_eq!(saved[0].payload.mime.essence(), ITEM);
    let file = setup.temp.path().join("art/a.png");
    assert_eq!(std::fs::read(&file).unwrap(), b"edited");
    // A part whose file is JSON hands it back, for an editor's value.
    std::fs::write(&file, r#"{"tiles": []}"#).unwrap();
    let content = setup
        .items
        .send(
            &sink,
            &named(
                "target",
                Payload::json(&json!({"key": "card/a", "slot": "picture"})),
            ),
        )
        .unwrap();
    assert_eq!(content[0].port, "content");
    assert_eq!(content[0].payload.as_json().unwrap(), json!({"tiles": []}));
    // A part that isn't named, or can't be, is refused.
    let unnamed = setup.items.send(
        &sink,
        &named("target", Payload::json(&json!({"slot": "picture"}))),
    );
    assert!(unnamed.is_err());
    let unkeyed = setup
        .items
        .send(&sink, &named("target", Payload::json(&json!({"key": 7}))));
    assert!(unkeyed.is_err());
    let missing = setup.items.send(
        &sink,
        &named("target", Payload::json(&json!({"key": "card/zz"}))),
    );
    assert!(missing.is_err());
    let wrong = Payload::new(Mime::parse("audio/wav").unwrap(), Arc::from(&b"x"[..]));
    // A sink held to another kind saves nothing.
    let strict = call("item_part", json!({"of": "note"}));
    let aimed = named("target", Payload::json(&json!({"key": "card/a"})));
    setup.items.send(&strict, &aimed).unwrap();
    let held = setup.items.send(&strict, &named("write", wrong.clone()));
    assert!(held.unwrap_err().message.contains("changes only note"));
    // A file its slot doesn't take is kept all the same, as what it is.
    assert!(
        setup
            .items
            .send(&sink, &named("write", wrong.clone()))
            .is_ok()
    );
    // A target that isn't JSON or text is refused.
    let binary = Payload::new(Mime::parse("image/png").unwrap(), Arc::from(&[0xff_u8][..]));
    assert!(setup.items.send(&sink, &named("target", binary)).is_err());
    // Kinds that can't be read refuse everything.
    let kinds = setup.temp.path().join(".polywright/kinds");
    std::fs::remove_dir_all(&kinds).unwrap();
    std::fs::write(&kinds, "not a folder").unwrap();
    assert!(setup.items.send(&sink, &named("write", wrong)).is_err());
}

#[test]
fn a_sink_bound_to_the_open_item_changes_that_item_alone() {
    let setup = setup();
    let items = &setup.items;
    let named = |port: &str, value: Value| Named {
        port: port.to_owned(),
        payload: Payload::json(&value),
    };
    let update = call("item_update", json!({"of": "card"}));
    let open_a = named(
        "subject",
        json!({"key": "card/a", "item": {"key": "card/a"}}),
    );
    assert!(items.send(&update, &open_a).unwrap().is_empty());
    let other = items.send(
        &update,
        &input(json!({"key": "card/b", "fields": {"title": "Wrong"}})),
    );
    let why = other.unwrap_err().message;
    assert!(
        why.contains("card/a is the item open in the panel"),
        "{why}"
    );
    let saved = items.send(
        &update,
        &input(json!({"key": "card/a", "fields": {"title": "Right"}})),
    );
    assert_eq!(saved.unwrap()[0].port, "updated");
    // Nothing open: nothing is saved.
    let closed = named("subject", json!({"key": null, "item": null}));
    items.send(&update, &closed).unwrap();
    let none = items.send(
        &update,
        &input(json!({"key": "card/a", "fields": {"title": "Late"}})),
    );
    assert!(none.unwrap_err().message.contains("no item is open"));
    // A delete is held to the open item too.
    let delete = call("item_delete", json!({}));
    items
        .send(&delete, &named("subject", json!("card/b")))
        .unwrap();
    let gone = items.send(&delete, &input(json!({"key": "card/a"})));
    assert!(
        gone.unwrap_err()
            .message
            .contains("card/b is the item open")
    );
    // A part sink's slot names the part a subject, naming the item alone,
    // leaves open.
    let part = call("item_part", json!({"of": "card", "slot": "picture"}));
    let target = named(
        "target",
        json!({"key": "card/a", "item": {"key": "card/a"}}),
    );
    assert_eq!(items.send(&part, &target).unwrap()[0].port, "content");
    let png = Payload::new(Mime::parse("image/png").unwrap(), Arc::from(&b"drawn"[..]));
    let write = Named {
        port: "write".to_owned(),
        payload: png,
    };
    assert_eq!(items.send(&part, &write).unwrap()[0].port, "written");
    let file = setup.temp.path().join("art/a.png");
    assert_eq!(std::fs::read(file).unwrap(), b"drawn");
}

#[test]
fn an_item_part_sink_saves_only_into_the_item_it_was_edited_on() {
    let setup = setup();
    let items = &setup.items;
    let sink = call("item_part", json!({"of": "card"}));
    let named = |port: &str, payload: Payload| Named {
        port: port.to_owned(),
        payload,
    };
    let target = |key: &str| named("target", Payload::json(&json!({"key": key})));
    let png = |on: &str| {
        let mime = Mime::parse("image/png")
            .unwrap()
            .with_param(SUBJECT_PARAM, on);
        named("write", Payload::new(mime, Arc::from(&b"drawn"[..])))
    };
    items.send(&sink, &target("card/a")).unwrap();
    // A save made on another item is refused.
    let wrong = items.send(&sink, &png("card/b")).unwrap_err().message;
    assert!(wrong.contains("edited on card/b"), "{wrong}");
    assert_eq!(
        items.send(&sink, &png("card/a")).unwrap()[0].port,
        "written"
    );
    // A target that can't be read leaves nothing to save into, never the
    // last item.
    assert!(items.send(&sink, &target("card/zz")).is_err());
    let after = items.send(&sink, &png("card/a")).unwrap_err().message;
    assert!(after.contains("pick the item first"), "{after}");
}

#[test]
fn a_sink_with_its_subject_piped_is_closed_until_one_arrives_and_forgets_on_reopen() {
    let setup = setup();
    let items = &setup.items;
    let mut update = call("item_update", json!({"of": "card"}));
    update.bound = vec!["subject".to_owned(), "update".to_owned()];
    let rename = input(json!({"key": "card/a", "fields": {"title": "Early"}}));
    let early = items.send(&update, &rename).unwrap_err().message;
    assert!(early.contains("no item is open"), "{early}");
    let subject = Named {
        port: "subject".to_owned(),
        payload: Payload::json(&json!({"key": "card/a"})),
    };
    items.send(&update, &subject).unwrap();
    assert!(items.send(&update, &rename).is_ok());
    // The panel opening again forgets what it had open.
    let (output, _rx) = output();
    let _source = items
        .subscribe(&call("items", json!({"of": "card"})), output)
        .unwrap();
    assert!(items.send(&update, &rename).is_err());
}

#[test]
fn a_panel_opening_again_forgets_the_part_its_sink_was_saving_into() {
    let setup = setup();
    let items = &setup.items;
    let sink = call("item_part", json!({"of": "card"}));
    let named = |port: &str, payload: Payload| Named {
        port: port.to_owned(),
        payload,
    };
    let aimed = named("target", Payload::json(&json!({"key": "card/a"})));
    items.send(&sink, &aimed).unwrap();
    let png = Payload::new(Mime::parse("image/png").unwrap(), Arc::from(&b"edited"[..]));
    assert!(items.send(&sink, &named("write", png.clone())).is_ok());
    // The panel opening again leaves the sink with no item to save into.
    let (output, _rx) = output();
    let _source = items
        .subscribe(&call("items", json!({"of": "card"})), output)
        .unwrap();
    let refused = items.send(&sink, &named("write", png)).unwrap_err();
    assert!(
        refused.message.contains("pick the item first"),
        "{refused:?}"
    );
}
