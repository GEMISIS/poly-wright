//! Panels as editors of the project's items: an `items` source's value
//! reaching an element, an `item_update` saving a record, and a `dispatch`
//! asking under the autonomy level, then starting a task on the items.

use polywright_core::ItemId;
use polywright_core::item::ItemRecord;
use polywright_core::kind::{KindDef, KindId};
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::worker::PipeVerdict;
use polywright_testkit::wait_until;

use super::*;
use crate::pipeui::{ItemHost, PanelDispatch, ServiceHost};
use crate::tests::support::Rig as TestRig;

/// A board of cards: their table, a save of the first one's title, and a
/// button that starts the coder on it.
fn board() -> Value {
    json!({
        "pipeui": 1, "id": "board", "title": "Board", "edits": ["card"],
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "button", "id": "rename", "label": "Rename"},
            {"kind": "button", "id": "make", "label": "Make"},
            {"kind": "text", "id": "status"}
        ]},
        "sources": {"cards": {"kind": "items", "of": "card"}},
        "transforms": {
            "rows": {"kind": "builtin", "name": "pick",
                     "in": {"in": "application/json"}, "out": {"out": "application/json"},
                     "config": {"pointer": "/items"}},
            "renamed": {"kind": "builtin", "name": "template",
                        "in": {"in": "application/json"}, "out": {"out": "text/plain"},
                        "config": {"template": "{{key}}"}}
        },
        "sinks": {
            "save": {"kind": "item_update", "of": "card"},
            "start": {"kind": "dispatch", "agent": "coder", "title": "Make cards"}
        },
        "pipes": [
            {"from": "cards.value", "to": "list.value", "via": ["rows"]},
            {"from": "rename.click", "to": "save.update"},
            {"from": "save.updated", "to": "status.value", "via": ["renamed"]},
            {"from": "make.click", "to": "start.dispatch"}
        ]
    })
}

/// A card kind and the card `a`, in `store`.
fn cards(store: &dyn ItemStore) {
    let card: KindDef = toml::from_str(
        "id = \"card\"\nname = \"Card\"\n[[parts]]\nname = \"picture\"\naccepts = [\"image/*\"]\n",
    )
    .unwrap();
    store.save_kind(&card).unwrap();
    let mut a = ItemRecord::new(KindId::new("card").unwrap(), ItemId("a".to_owned()));
    a.fields = json!({"title": "First"}).as_object().cloned().unwrap();
    a.parts = vec![
        serde_json::from_value(json!({
            "slot": "picture", "path": "art/a.png", "sha256": "0".repeat(64),
            "mime_type": "image/png", "size": 3
        }))
        .unwrap(),
    ];
    store.save_item(&a).unwrap();
}

#[test]
fn a_panel_reads_changes_and_dispatches_the_project_s_items() {
    let rig = rig(
        Vec::new(),
        AutonomyLevel::Balanced,
        vec![view(board(), true)],
    );
    cards(&rig.store.inner);
    let mut harness = rig.start();
    harness.open();
    panels(&mut harness);
    harness.until("the cards reach the table", &|seen| {
        updated(seen, "board", "list", "value")
    });
    // A click's value is no patch: it is refused on the sink. A real one
    // saves the record.
    let patch = Payload::json(&json!({"key": "card/a", "fields": {"title": "Renamed"}}));
    element(
        &harness,
        "board",
        ElementEvent {
            node: "rename".to_owned(),
            port: "click".to_owned(),
            signal: patch,
        },
    );
    wait_until("the card is renamed", &mut || {
        let key = polywright_core::pipe_items::parse_key("card/a").unwrap();
        let store = &harness.rig.store.inner;
        store.load_item(&key).unwrap().unwrap().fields["title"] == json!("Renamed")
    });
    harness.until("the save is noted", &|seen| {
        updated(seen, "board", "status", "value")
    });
    // A dispatch asks under Balanced, then starts the agent.
    element(&harness, "board", click("make"));
    let event = harness.next("the dispatch's approval", &|event| {
        matches!(event, Event::Pipe(DriverEvent::Approval { .. }))
    });
    let Event::Pipe(DriverEvent::Approval { request, .. }) = event else {
        unreachable!("waited for it")
    };
    assert_eq!(request.command.title, "Make cards");
    harness.send(Command::Pipe(PipeCommand::Approve {
        panel: "board".to_owned(),
        run: request.run,
        verdict: PipeVerdict::Once,
    }));
    let started = harness.rig.backend.wait_started(1);
    assert_eq!(started[0].specialist, "coder");
    assert_eq!(started[0].title, "Make cards");
    assert!(started[0].instructions.contains("make new ones"));
    harness.stop();
}

/// What the update to `node.port` of the panel `panel` in `seen` held
/// last, as JSON, or text as a string.
fn last_value(seen: &[Event], panel: &str, node: &str, port: &str) -> Option<Value> {
    seen.iter()
        .rev()
        .filter_map(|event| match event {
            Event::Pipe(DriverEvent::Updates { panel: at, updates }) if at == panel => {
                updates.iter().rev().find_map(|update| match update {
                    Update::Port {
                        node: n,
                        port: p,
                        signal,
                    } if n == node && p == port => signal.payload().map(|payload| {
                        payload
                            .as_json()
                            .unwrap_or_else(|_| json!(payload.as_text().unwrap()))
                    }),
                    _ => None,
                })
            }
            _ => None,
        })
        .next()
}

#[test]
fn a_panel_shows_its_agent_live_and_never_starts_it_twice_on_the_same_items() {
    let doc = json!({
        "pipeui": 1, "id": "maker", "title": "Maker",
        "ui": {"kind": "column", "children": [
            {"kind": "row", "children": [
                {"kind": "button", "id": "make", "label": "Make"},
                {"kind": "badge", "id": "agent"}
            ]},
            {"kind": "text", "id": "said", "style": "caption"}
        ]},
        "sources": {"coder": {"kind": "agent_status", "agent": "coder"}},
        "sinks": {"start": {"kind": "dispatch", "agent": "coder", "title": "Make cards"}},
        "pipes": [
            {"from": "coder.status", "to": "agent.value"},
            {"from": "coder.busy", "to": "make.busy"},
            {"from": "make.click", "to": "start.dispatch"},
            {"from": "start.error", "to": "said.value"}
        ]
    });
    let rig = rig(Vec::new(), AutonomyLevel::Autonomous, vec![view(doc, true)]);
    let mut harness = rig.start();
    harness.open();
    panels(&mut harness);
    harness.until("the agent's status reaches the badge", &|events| {
        last_value(events, "maker", "agent", "value")
            .is_some_and(|status| status["text"] == "coder: ready")
    });
    // Under Autonomous a click starts the agent at once; the badge then
    // says it is working, and the button is busy.
    element(&harness, "maker", click("make"));
    harness.rig.backend.wait_started(1);
    harness.until("the button is busy", &|events| {
        last_value(events, "maker", "make", "busy") == Some(json!(true))
    });
    // A second click while it goes is refused, saying why.
    element(&harness, "maker", click("make"));
    harness.until("the refusal is said", &|events| {
        last_value(events, "maker", "said", "value")
            .is_some_and(|said| said.as_str().unwrap().contains("is still going"))
    });
    assert_eq!(harness.rig.backend.started().len(), 1);
    harness.stop();
}

#[test]
fn a_dispatch_starts_its_agent_on_its_items_in_the_open_conversation() {
    let unit = TestRig::new(Vec::new()).unit();
    let service = &unit.service;
    cards(&unit.rig.store.inner);
    let art = unit.rig.project.root.join("art");
    std::fs::create_dir_all(&art).unwrap();
    std::fs::write(art.join("a.png"), "png").unwrap();
    let dispatch = |agent: &str, keys: &[&str]| PanelDispatch {
        agent: agent.to_owned(),
        title: None,
        prompt: Some("Make them shine.".to_owned()),
        request: polywright_core::pipe_items::Dispatch {
            items: keys
                .iter()
                .map(|key| polywright_core::pipe_items::parse_key(key).unwrap())
                .collect(),
            prompt: None,
            target: None,
            animation: None,
        },
    };
    let none_open = service.dispatch_items("board", dispatch("coder", &[]));
    assert_eq!(
        none_open.unwrap_err(),
        super::super::dispatch::NO_CONVERSATION
    );
    service.open_conversation();
    let unknown = service.dispatch_items("board", dispatch("nobody", &[]));
    assert!(
        unknown
            .unwrap_err()
            .contains("no specialist called \"nobody\"")
    );
    let missing = service.dispatch_items("board", dispatch("coder", &["card/zzz"]));
    assert!(missing.unwrap_err().contains("There is no item card/zzz"));
    let (task, title) = service
        .dispatch_items("board", dispatch("coder", &["card/a"]))
        .unwrap();
    assert_eq!(title, "coder on 1 item");
    let started = unit.rig.backend.wait_started(1);
    assert_eq!(started[0].task, task);
    assert!(started[0].instructions.starts_with("Make them shine."));
    assert!(started[0].instructions.contains("card/a"));
    assert!(!started[0].instructions.contains("board"));
    let panel = started[0].context.iter().find(|(name, _)| name == "panel");
    assert_eq!(panel.map(|(_, text)| text.as_str()), Some("board"));
    let items = started[0]
        .context
        .iter()
        .find(|(name, _)| name == "items")
        .map(|(_, text)| text.clone())
        .unwrap();
    assert!(items.contains("card/a"), "{items}");
    assert!(
        started[0]
            .attachments
            .iter()
            .any(|file| format!("{file:?}").contains("art/a.png"))
    );
    let (_, title) = service
        .dispatch_items("board", dispatch("coder", &[]))
        .unwrap();
    assert_eq!(title, "coder on 0 items");
}

#[test]
fn a_project_agent_dispatches_through_its_model_route() {
    use crate::tests::routing::{mesh_model, mine, obj};
    let rig = TestRig::new(Vec::new());
    let specialists = [
        mine("tidy", Vec::new(), false),
        mine("mesh-checker", vec![obj()], true),
    ];
    for specialist in &specialists {
        rig.store.inner.save_specialist(specialist).unwrap();
    }
    rig.backend
        .inner
        // The first and third launches read the models too, to put Meta first.
        .on_models(Ok(Vec::new()))
        .on_models(Ok(Vec::new()))
        .on_models(Ok(vec![mesh_model(true)]))
        .on_models(Ok(vec![mesh_model(true)]))
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".to_owned(),
        )));
    let unit = rig.unit();
    let service = &unit.service;
    service.open_conversation();
    let dispatch = |agent: &str| PanelDispatch {
        agent: agent.to_owned(),
        title: Some("Check".to_owned()),
        prompt: None,
        request: polywright_core::pipe_items::Dispatch {
            items: Vec::new(),
            prompt: None,
            target: None,
            animation: None,
        },
    };
    assert!(service.dispatch_items("board", dispatch("tidy")).is_ok());
    let unrouted = service.dispatch_items("board", dispatch("mesh-checker"));
    assert!(
        unrouted
            .unwrap_err()
            .contains("No model you set up handles")
    );
    assert!(
        service
            .dispatch_items("board", dispatch("mesh-checker"))
            .is_ok()
    );
    let unread = service.dispatch_items("board", dispatch("mesh-checker"));
    assert!(unread.unwrap_err().contains("Could not read which models"));
}

#[test]
fn an_agent_over_kinds_its_models_can_t_serve_is_refused() {
    use crate::tests::routing::mine;
    let rig = TestRig::new(Vec::new());
    let mut painter = mine("painter", Vec::new(), false);
    painter.produces = vec![polywright_core::kind::KindRef {
        kind: KindId::new("card").unwrap(),
        slot: None,
    }];
    rig.store.inner.save_specialist(&painter).unwrap();
    rig.store.fail.set("load_kinds");
    let unit = rig.unit();
    unit.service.open_conversation();
    let dispatch = PanelDispatch {
        agent: "painter".to_owned(),
        title: None,
        prompt: None,
        request: polywright_core::pipe_items::Dispatch {
            items: Vec::new(),
            prompt: None,
            target: None,
            animation: None,
        },
    };
    let refused = unit.service.dispatch_items("board", dispatch).unwrap_err();
    assert!(
        refused.starts_with("PolyWright couldn't read this project's kinds"),
        "{refused}"
    );
}

#[test]
fn a_project_with_no_state_dispatches_nothing() {
    let unit = TestRig::new(Vec::new()).without_state().unit();
    let dispatch = PanelDispatch {
        agent: "coder".to_owned(),
        title: None,
        prompt: None,
        request: polywright_core::pipe_items::Dispatch {
            items: Vec::new(),
            prompt: None,
            target: None,
            animation: None,
        },
    };
    assert!(unit.service.dispatch_items("board", dispatch).is_err());
}

#[test]
fn a_closed_service_starts_nothing() {
    let host = ServiceHost(std::sync::Weak::new());
    let started = host.dispatch(
        "board",
        PanelDispatch {
            agent: "coder".to_owned(),
            title: None,
            prompt: None,
            request: polywright_core::pipe_items::Dispatch {
                items: Vec::new(),
                prompt: None,
                target: None,
                animation: None,
            },
        },
    );
    assert!(started.is_err());
}

/// The cast of cards: a keyed table of them from the selection builtin,
/// the open one's fields in a form, saved straight to its item.
fn cast() -> Value {
    json!({
        "pipeui": 1, "id": "cast", "title": "Cast", "edits": ["card"],
        "schemas": {"card": {"type": "object", "properties": {"title": {"type": "string"}}}},
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "form", "id": "fields", "schema": "card"}
        ]},
        "sources": {"cards": {"kind": "items", "of": "card"}},
        "transforms": {"open": {"kind": "builtin", "name": "selection"}},
        "sinks": {"save": {"kind": "item_update", "of": "card"}},
        "pipes": [
            {"from": "cards.value", "to": "open.items"},
            {"from": "list.select", "to": "open.select"},
            {"from": "open.rows", "to": "list.value"},
            {"from": "open.subject", "to": "fields.subject"},
            {"from": "open.subject", "to": "save.subject"},
            {"from": "fields.submit", "to": "save.update"}
        ]
    })
}

/// The issue on `node` of the panel `panel` in `seen` last, if any.
fn last_issue(seen: &[Event], panel: &str, node: &str) -> Option<String> {
    seen.iter()
        .rev()
        .filter_map(|event| match event {
            Event::Pipe(DriverEvent::Updates { panel: at, updates }) if at == panel => {
                updates.iter().rev().find_map(|update| match update {
                    Update::Issue { node: n, issue } if n == node => {
                        Some(issue.as_ref().map(|issue| issue.message.clone()))
                    }
                    _ => None,
                })
            }
            _ => None,
        })
        .next()
        .flatten()
}

#[test]
fn an_editor_saves_the_item_it_was_opened_with_and_never_another() {
    let rig = rig(
        Vec::new(),
        AutonomyLevel::Balanced,
        vec![view(cast(), true)],
    );
    cards(&rig.store.inner);
    let mut b = ItemRecord::new(KindId::new("card").unwrap(), ItemId("b".to_owned()));
    b.fields = json!({"title": "Second"}).as_object().cloned().unwrap();
    rig.store.inner.save_item(&b).unwrap();
    let mut harness = rig.start();
    harness.open();
    panels(&mut harness);
    let open = |key: &'static str| {
        move |seen: &[Event]| {
            last_value(seen, "cast", "fields", "subject").is_some_and(|s| s["key"] == key)
        }
    };
    // The first card opens; its rows are keyed, never numbered.
    harness.until("the first card opens", &open("card/a"));
    let rows = last_value(&harness.seen, "cast", "list", "value").unwrap();
    assert_eq!(rows["rows"][1]["$key"], "card/b");
    assert_eq!(
        last_value(&harness.seen, "cast", "fields", "subject").unwrap()["item"]["fields"]["title"],
        "First"
    );
    // The second, picked in the table, opens with its own fields.
    let pick = json!({"type": "select", "hit": {"key": "card/b", "seq": 1}});
    let select = ElementEvent {
        node: "list".to_owned(),
        port: "select".to_owned(),
        signal: Payload::json_as(Mime::parse(EVENT).unwrap(), &pick),
    };
    element(&harness, "cast", select);
    harness.until("the second card opens", &open("card/b"));
    assert_eq!(
        last_value(&harness.seen, "cast", "fields", "subject").unwrap()["item"]["fields"]["title"],
        "Second"
    );
    let submit = |key: &str, title: &str| ElementEvent {
        node: "fields".to_owned(),
        port: "submit".to_owned(),
        signal: Payload::json(&json!({"key": key, "fields": {"title": title}})),
    };
    let store = std::sync::Arc::clone(&harness.rig.store);
    let title = |id: &str| {
        let key = polywright_core::pipe_items::parse_key(&format!("card/{id}")).unwrap();
        store.inner.load_item(&key).unwrap().unwrap().fields["title"].clone()
    };
    // Its save lands on it, and the first card is as it was.
    element(&harness, "cast", submit("card/b", "Bee"));
    wait_until("the second card is saved", &mut || {
        title("b") == json!("Bee")
    });
    assert_eq!(title("a"), json!("First"));
    // A save for another card than the one open is refused, never saved.
    element(&harness, "cast", submit("card/a", "Wrong"));
    harness.until("the save is refused", &|seen| {
        last_issue(seen, "cast", "save").is_some_and(|why| {
            why.contains("this is for card/a, but card/b is the item open in the panel")
        })
    });
    assert_eq!(title("a"), json!("First"));
    harness.stop();
}
