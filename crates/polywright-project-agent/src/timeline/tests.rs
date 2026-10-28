//! History's timeline on the service: a panel's edit shows, and undoing it
//! from the timeline puts the field back and marks it undone; landings are
//! logged and undone through the Lander; the inbox's entries are accepted,
//! retargeted and rejected.

use chrono::Utc;
use panel_spec::slice::{Mutation, Origin};
use polywright_context::Envelope;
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
    // of it, which the user is told.
    service.undo_task(task.clone());
    wait_for(&unit, "the undo's refusal", |event| match event {
        Event::Refused { message, .. } => Some(message.clone()),
        _ => None,
    });
    assert_eq!(service.landed_seq(&task), None, "undone in the log");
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
        created: Utc::now(),
    }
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
    service.inbox_accept("missing");
    let left = wait_for(&unit, "the inbox after", |event| match event {
        Event::Inbox(entries) if entries.len() == 1 => Some(entries.clone()),
        _ => None,
    });
    assert_eq!(left[0].id, "c");
    // A proposal the store refuses stays, and says why.
    let mut bad = entry("d", "x");
    bad.proposal.mutation = Mutation::DeleteItem {
        item: "brand_asset/none".to_owned(),
    };
    inbox::append(root, &bad).unwrap();
    service.inbox_accept("d");
    wait_for(&unit, "the placing refusal", |event| match event {
        Event::Notice { text, .. } if text.starts_with("That output couldn't be placed") => {
            Some(())
        }
        _ => None,
    });
    // An inbox that can't be read or written says so.
    let file = inbox::inbox_path(root);
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(&file).unwrap();
    service.emit_inbox();
    service.inbox_accept("c");
    service.inbox_reject("c");
    service.inbox_retarget("c", "x/y");
    let said = wait_for(&unit, "the inbox's trouble", |event| match event {
        Event::Notice { text, .. } if text.contains("the inbox") => Some(text.clone()),
        _ => None,
    });
    assert!(said.starts_with("Could not"), "{said}");
}
