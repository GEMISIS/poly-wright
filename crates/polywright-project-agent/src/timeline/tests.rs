//! History's timeline on the service: a panel's edit shows, and undoing it
//! from the timeline puts the field back and marks it undone; landings are
//! logged and undone through the Lander; the inbox's entries are accepted,
//! retargeted and rejected.

use panel_spec::slice::{Mutation, Origin};
use polywright_context::Envelope;
use polywright_core::clock::Timestamp;
use polywright_core::inbox::{self, InboxEntry};
use polywright_core::landing::Landing;
use polywright_core::timeline::TimelineEntry;
use serde_json::json;

use super::*;
use crate::panel_host::tests::{brand_unit, wait_for};
use crate::tests::support::{Rig, Unit};

/// The timeline next sent.
fn timeline_of(unit: &Unit) -> Vec<TimelineEntry> {
    wait_for(unit, "the timeline", |event| match event {
        Event::Timeline(entries) => Some(entries.clone()),
        _ => None,
    })
}

/// A field edit from the Brand Assets panel.
fn edit(title: &str) -> Envelope {
    let origin = Origin::Panel {
        id: "brand-assets".to_owned(),
    };
    let change = Mutation::SetField {
        item: "brand_asset/shore".to_owned(),
        path: "/title".to_owned(),
        value: json!(title),
    };
    Envelope::new(change, Actor::User, origin)
}

/// The shoreline's title now.
fn title(unit: &Unit) -> serde_json::Value {
    let key = polywright_context::item::ItemKey::parse("brand_asset/shore").unwrap();
    let record = unit
        .service
        .model()
        .backend()
        .load_item(&key)
        .unwrap()
        .unwrap();
    record.fields["title"].clone()
}

#[test]
fn a_panel_edit_shows_in_the_timeline_and_undoes_from_it() {
    let unit = brand_unit();
    let service = &unit.service;
    let applied = service.model().apply(edit("Waikiki")).unwrap();
    let seq = applied.seq.unwrap();
    service.emit_timeline();
    let line = timeline_of(&unit);
    assert_eq!(line[0].seq, seq);
    assert_eq!(line[0].origin, "panel brand-assets");
    assert!(line[0].undoable());
    service.undo_entry(seq, false);
    let line = timeline_of(&unit);
    assert_eq!(title(&unit), "Honolulu shoreline");
    assert!(line.iter().any(|entry| entry.seq == seq && entry.undone));
    // Undoing it again is refused, and said.
    service.undo_entry(seq, false);
    wait_for(&unit, "the refusal", |event| match event {
        Event::Notice { text, .. } if text.starts_with("That change couldn't be undone") => {
            Some(())
        }
        _ => None,
    });
}

/// `mutation` from a panel, by the user.
fn by_user(mutation: Mutation) -> Envelope {
    let origin = Origin::Panel {
        id: "meetings".to_owned(),
    };
    Envelope::new(mutation, Actor::User, origin)
}

#[test]
fn undoing_the_removal_of_a_link_its_where_no_longer_takes_says_why_and_changes_nothing() {
    let unit = brand_unit();
    let service = &unit.service;
    let store = service.model();
    let person = json!({"name": "Person", "fields": {"type": "object", "properties": {
        "name": {"type": "string"},
        "role": {"type": "string", "enum": ["author", "reviewer"]}
    }}});
    let meeting = json!({"name": "Meeting", "refs": [
        {"name": "reviewers", "kind": "person", "many": true, "where": {"role": "reviewer"}}
    ]});
    let apply = |mutation: Mutation| store.apply(by_user(mutation)).unwrap();
    apply(Mutation::RegisterType {
        kind: "person".into(),
        definition: person,
    });
    apply(Mutation::RegisterType {
        kind: "meeting".into(),
        definition: meeting,
    });
    for (kind, id, fields) in [
        ("person", "bo", json!({"name": "Bo", "role": "reviewer"})),
        ("meeting", "standup", json!({})),
    ] {
        apply(Mutation::CreateItem {
            kind: kind.into(),
            id: Some(id.into()),
            fields: fields.as_object().unwrap().clone(),
        });
    }
    let link = |add: bool| {
        let (from, link, to) = (
            "meeting/standup".into(),
            "reviewers".into(),
            "person/bo".into(),
        );
        match add {
            true => Mutation::AddLink { from, link, to },
            false => Mutation::RemoveLink { from, link, to },
        }
    };
    apply(link(true));
    // Bo stops reviewing: the link is kept, flagged; then it is removed.
    apply(Mutation::SetField {
        item: "person/bo".into(),
        path: "/role".into(),
        value: json!("author"),
    });
    let removed = apply(link(false)).seq.unwrap();
    service.undo_entry(removed, false);
    let said = wait_for(&unit, "the refusal", |event| match event {
        Event::Notice { text, .. } if text.starts_with("That change couldn't be undone") => {
            Some(text.clone())
        }
        _ => None,
    });
    assert_eq!(
        said,
        "That change couldn't be undone: it would link meeting/standup to person/bo again, \
         which its reviewers no longer takes: Reviewers takes a person whose role is reviewer; \
         Bo's role is author"
    );
    let standup = polywright_context::item::ItemKey::parse("meeting/standup").unwrap();
    let standup = store.backend().load_item(&standup).unwrap().unwrap();
    assert!(standup.refs.is_empty(), "{:?}", standup.refs);
}

#[test]
fn a_landing_is_logged_and_its_undo_reaches_the_lander() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    service.wire_landing_undo();
    let task = TaskId("task_1".to_owned());
    let landing = Landing {
        landed: vec!["src/a.rs".to_owned()],
        ..Landing::default()
    };
    service.record_landed(&task, "coder", &landing);
    assert_eq!(service.landed_seq(&task), Some(1));
    // Undoing the task goes through its entry; the Lander has no record
    // of it, which the user is told. The refusal comes from the undo the
    // store's handler spawned ([`crate::land`]), on its own thread, so it
    // can arrive before the store appends the entry's undo: the log is
    // waited on, not read after the refusal.
    service.undo_task(task.clone());
    wait_for(&unit, "the undo's refusal", |event| match event {
        Event::Refused { message, .. } => Some(message.clone()),
        _ => None,
    });
    polywright_testkit::wait_until("the landing undone in the log", &mut || {
        service.landed_seq(&task).is_none()
    });
    // Once undone, undoing the task goes straight to the Lander.
    service.undo_task(task);
    wait_for(&unit, "the direct undo's refusal", |event| match event {
        Event::Refused { .. } => Some(()),
        _ => None,
    });
    // A landing undo with the service gone says so.
    let gone = LanderUndo(std::sync::Weak::new());
    assert!(gone.undo_landing("task_1", &json!({})).is_err());
}

#[test]
fn a_log_or_landing_that_cant_be_written_is_said_or_logged() {
    let unit = Rig::new(Vec::new()).unit();
    // The memory log takes everything; the timeline of nothing is empty.
    unit.service.emit_timeline();
    assert!(timeline_of(&unit).is_empty());
}

/// An inbox entry proposing a new title.
fn entry(id: &str, title: &str) -> InboxEntry {
    InboxEntry {
        id: id.to_owned(),
        run: "run_1".to_owned(),
        proposal: edit(title),
        target: None,
        diff: format!("title: {title}"),
        created: Timestamp::now(),
    }
}

/// `key`'s version and title now.
fn now(unit: &Unit, key: &str) -> (u64, serde_json::Value) {
    let key = polywright_context::item::ItemKey::parse(key).unwrap();
    let record = unit.service.model().backend().load_item(&key);
    let record = record.unwrap().unwrap();
    (record.version, record.fields["title"].clone())
}

#[test]
fn an_accepted_output_goes_where_it_was_pointed_and_never_over_a_later_edit() {
    let unit = brand_unit();
    let service = &unit.service;
    let root = &unit.rig.project.root;
    let (shore, _) = now(&unit, "brand_asset/shore");
    // Parked at the shoreline's version, then pointed at the logo.
    let mut aimed = entry("a", "Moved");
    aimed.proposal.base_version = Some(shore);
    inbox::append(root, &aimed).unwrap();
    service.inbox_retarget("a", "brand_asset/logo");
    let shore_before = now(&unit, "brand_asset/shore");
    service.inbox_accept("a");
    assert_eq!(now(&unit, "brand_asset/logo").1, "Moved");
    assert_eq!(now(&unit, "brand_asset/shore"), shore_before);
    // Accepted twice, it is placed once.
    let (logo, _) = now(&unit, "brand_asset/logo");
    service.inbox_accept("a");
    assert_eq!(now(&unit, "brand_asset/logo").0, logo);
    // The user edits the shoreline after it was parked: accepting it
    // holds it on the item's card, over nothing.
    let (shore, _) = now(&unit, "brand_asset/shore");
    let mut late = entry("b", "Agent's");
    late.proposal.base_version = Some(shore);
    inbox::append(root, &late).unwrap();
    service.model().apply(edit("Mine")).unwrap();
    service.inbox_accept("b");
    assert_eq!(title(&unit), "Mine");
    assert!(inbox::read(root).unwrap().is_empty());
    let cards = service.conflict_cards();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].item, "brand_asset/shore");
}

#[test]
fn inbox_entries_are_accepted_retargeted_and_rejected() {
    let unit = brand_unit();
    let service = &unit.service;
    let root = &unit.rig.project.root;
    service.emit_inbox();
    let empty = wait_for(&unit, "the empty inbox", |event| match event {
        Event::Inbox(entries) => Some(entries.clone()),
        _ => None,
    });
    assert!(empty.is_empty());
    for (id, title) in [("a", "Accepted"), ("b", "Rejected"), ("c", "Gone")] {
        inbox::append(root, &entry(id, title)).unwrap();
    }
    service.inbox_retarget("b", "brand_asset/logo");
    let moved = wait_for(&unit, "the retargeted inbox", |event| match event {
        Event::Inbox(entries) => Some(entries.clone()),
        _ => None,
    });
    assert_eq!(moved[1].target.as_deref(), Some("brand_asset/logo"));
    service.inbox_accept("a");
    assert_eq!(title(&unit), "Accepted");
    service.inbox_reject("b");
    let left = wait_for(&unit, "the inbox after", |event| match event {
        Event::Inbox(entries) if entries.len() == 1 => Some(entries.clone()),
        _ => None,
    });
    assert_eq!(left[0].id, "c");
    // An answer to an entry that isn't there is refused by its name.
    service.inbox_accept("missing");
    assert_eq!(refusals(&unit, "missing"), [GONE]);
    service.inbox_reject("missing");
    assert_eq!(refusals(&unit, "missing"), [GONE]);
    service.inbox_retarget("missing", "x/y");
    assert_eq!(refusals(&unit, "missing"), [GONE]);
    // A proposal the store refuses stays, and says why.
    let mut bad = entry("d", "x");
    bad.proposal.mutation = Mutation::DeleteItem {
        item: "brand_asset/none".to_owned(),
    };
    inbox::append(root, &bad).unwrap();
    service.inbox_accept("d");
    let placing = refusals(&unit, "d");
    assert_eq!(placing.len(), 1, "{placing:?}");
    assert!(
        placing[0].starts_with("That output couldn't be placed"),
        "{placing:?}"
    );
    let kept: Vec<String> = inbox::read(root)
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(kept, ["c", "d"], "it went back");
    // An inbox that can't be read or written says so.
    let file = inbox::inbox_path(root);
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(&file).unwrap();
    service.emit_inbox();
    let said = wait_for(&unit, "the inbox's trouble", |event| match event {
        Event::Notice { text, .. } if text.contains("the inbox") => Some(text.clone()),
        _ => None,
    });
    assert!(said.starts_with("Could not"), "{said}");
    // Each answer is refused by name, and so is the inbox it can't send
    // after: nothing waits on an inbox that never comes.
    let starts = |said: Vec<String>| -> Vec<String> {
        said.iter()
            .map(|said| said.split(':').next().unwrap_or_default().to_string())
            .collect()
    };
    service.inbox_accept("c");
    let read = "Could not read the inbox";
    let update = "Could not update the inbox";
    assert_eq!(starts(refusals(&unit, "c")), [read, read]);
    service.inbox_reject("c");
    assert_eq!(starts(refusals(&unit, "c")), [update, read]);
    service.inbox_retarget("c", "x/y");
    assert_eq!(starts(refusals(&unit, "c")), [update, read]);
}

#[test]
fn a_runs_waiting_proposal_the_user_accepts_wins_over_the_value_a_part_is_held_to() {
    // Issue #331: a run may not change what an item's part is held to,
    // but the user, its asker, accepting that very proposal may.
    let unit = brand_unit();
    let service = &unit.service;
    let model = service.model();
    let user = |mutation| Envelope::new(mutation, Actor::User, Origin::System);
    let theme = Mutation::RegisterType {
        kind: "theme".to_owned(),
        definition: json!({
            "name": "Theme",
            "fields": {"type": "object", "properties": {"title": {"type": "string"}}},
            "parts": [{"name": "music", "accepts": ["audio/*"], "contract": "audio@1",
                       "spec": {"seconds": 60}}],
        }),
    };
    model.apply(user(theme)).unwrap();
    let create = Mutation::CreateItem {
        kind: "theme".to_owned(),
        id: Some("t".to_owned()),
        fields: json!({"title": "Opening", "seconds": 90})
            .as_object()
            .cloned()
            .unwrap(),
    };
    model.apply(user(create)).unwrap();
    let shorter = Mutation::SetField {
        item: "theme/t".to_owned(),
        path: "/seconds".to_owned(),
        value: json!(30),
    };
    let agent = Actor::Agent {
        id: "composer".to_owned(),
        run: Some("run_1".to_owned()),
    };
    let proposal = Envelope::new(shorter, agent, Origin::Run { id: "run_1".into() }).scope(
        polywright_context::RunScope {
            mutate_items: ["theme/t".to_owned()].into(),
            ..polywright_context::RunScope::default()
        },
    );
    // As the run's own, it is refused.
    let refused = model.apply(proposal.clone()).unwrap_err();
    assert_eq!(refused.code(), panel_spec::ErrorCode::OutOfScope);
    let waiting = InboxEntry {
        id: "a".to_owned(),
        run: "run_1".to_owned(),
        proposal,
        target: None,
        diff: "seconds: 30".to_owned(),
        created: Timestamp::now(),
    };
    inbox::append(&unit.rig.project.root, &waiting).unwrap();
    service.inbox_accept("a");
    let key = polywright_context::item::ItemKey::parse("theme/t").unwrap();
    let record = model.backend().load_item(&key).unwrap().unwrap();
    assert_eq!(record.fields["seconds"], 30);
    assert!(refusals(&unit, "a").is_empty());
}

/// Every refusal about the inbox entry `id` sent so far, in order: their
/// words. The inbox's answers are sent before they return.
fn refusals(unit: &Unit, id: &str) -> Vec<String> {
    unit.link
        .drain()
        .into_iter()
        .filter_map(|event| match event {
            Event::Refused {
                subject: Subject::InboxEntry(entry),
                message,
            } if entry == id => Some(message),
            _ => None,
        })
        .collect()
}
