//! Editors bound to a subject: each record's edits are its own, shown and
//! saved for that record alone, and a pick in a keyed table names the
//! record, never its row.

use std::sync::Arc;

use egui_kittest::kittest::Queryable;
use pipeui_core::compile::Edge;
use pipeui_core::doc::PortRef;
use pipeui_core::host::{AssetReader, PortError};
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{SUBJECT, SUBJECT_PARAM};
use serde_json::json;

use super::live::Live;
use super::*;
use crate::form::{FormState, SAVE};
use crate::subject::{NOTHING_OPEN, PARKED, Parked};
use crate::view::{ElemState, SavedElement};

/// A panel with no assets.
struct NoAssets;

impl AssetReader for NoAssets {
    fn read(&self, _: &str, _: &str) -> Result<Option<Arc<[u8]>>, PortError> {
        Ok(None)
    }
}

/// A hero form, its subject piped from a selection.
fn hero_form() -> Compiled {
    let mut compiled = compiled_doc(json!({
        "pipeui": 1, "id": "t", "title": "T",
        "schemas": {"hero": {"type": "object", "properties": {
            "name": {"type": "string", "title": "Name"},
            "role": {"type": "string", "title": "Role"}
        }}},
        "ui": {"kind": "form", "id": "f", "schema": "hero"}
    }));
    compiled.edges.push(Edge {
        from: PortRef::new("sel", "subject"),
        to: PortRef::new("f", "subject"),
        collect: false,
        debounce_ms: None,
        min_interval_ms: None,
        pointer: "/pipes/0".to_owned(),
        fast: false,
    });
    compiled
}

/// The hero `key` named `name` in `role`, as a subject.
fn hero(key: &str, name: &str, role: &str) -> Update {
    let item = json!({"key": key, "fields": {"name": name, "role": role}});
    let subject = json!({"key": key, "item": item});
    value("f", "subject", typed(SUBJECT, &subject.to_string()))
}

/// What the field called `label` holds.
fn field(harness: &Harness<'static, Bench>, label: &str) -> String {
    harness.get_by_label(label).value().unwrap_or_default()
}

/// Type `text` at the end of the field called `label`.
fn type_in(harness: &mut Harness<'static, Bench>, label: &str, text: &str) {
    harness.get_by_label(label).focus();
    harness.get_by_label(label).type_text(text);
    harness.run_ok();
}

#[test]
fn each_record_keeps_its_own_edits_and_saves_name_their_record() {
    let mut harness = bench(PanelView::new(&hero_form()), StandaloneHost::default());
    // Nothing open: nothing to edit.
    harness.get_by_label(NOTHING_OPEN);
    assert!(harness.query_by_label("Name").is_none());
    apply(&mut harness, vec![hero("hero/a", "Ann", "knight")]);
    assert_eq!(field(&harness, "Role"), "knight");
    type_in(&mut harness, "Role", "ly");
    let a = json!({"name": "Ann", "role": "knightly"});
    assert_eq!(
        take(&mut harness),
        [
            ev("f", "draft", json!({"key": "hero/a", "fields": a})),
            ev("f", "dirty", json!(true)),
        ]
    );
    // Another record shows its own values, never the last one's edits.
    apply(&mut harness, vec![hero("hero/b", "Bob", "mage")]);
    assert_eq!(field(&harness, "Name"), "Bob");
    assert_eq!(field(&harness, "Role"), "mage");
    assert_eq!(take(&mut harness), [ev("f", "dirty", json!(false))]);
    harness.get_by_label(SAVE).click();
    harness.run_ok();
    let b = json!({"name": "Bob", "role": "mage"});
    assert_eq!(
        take(&mut harness),
        [ev("f", "submit", json!({"key": "hero/b", "fields": b}))]
    );
    // Back to the first: its edits are as they were left.
    apply(&mut harness, vec![hero("hero/a", "Ann", "knight")]);
    assert_eq!(field(&harness, "Role"), "knightly");
    assert_eq!(take(&mut harness), [ev("f", "dirty", json!(true))]);
    // Drafts are saved by record, and come back to their own.
    let saved = harness.state().view.ui_state();
    assert_eq!(
        saved.elements["f"].forms,
        BTreeMap::from([("hero/a".to_owned(), a)])
    );
    let mut view = PanelView::new(&hero_form());
    view.restore(saved);
    let mut restored = bench(view, StandaloneHost::default());
    apply(&mut restored, vec![hero("hero/b", "Bob", "mage")]);
    assert_eq!(field(&restored, "Role"), "mage");
    apply(&mut restored, vec![hero("hero/a", "Ann", "knight")]);
    assert_eq!(field(&restored, "Role"), "knightly");
    // A record closed: nothing to edit again.
    let none = json!({"key": null, "item": null}).to_string();
    apply(
        &mut restored,
        vec![value("f", "subject", typed(SUBJECT, &none))],
    );
    restored.get_by_label(NOTHING_OPEN);
}

#[test]
fn a_saved_record_shows_what_it_now_holds() {
    let mut harness = bench(PanelView::new(&hero_form()), StandaloneHost::default());
    apply(&mut harness, vec![hero("hero/a", "Ann", "knight")]);
    type_in(&mut harness, "Role", "ly");
    harness.get_by_label(SAVE).click();
    harness.run_ok();
    // The record comes back as saved, then changed elsewhere: a clean
    // form shows it.
    apply(&mut harness, vec![hero("hero/a", "Ann", "knightly")]);
    apply(&mut harness, vec![hero("hero/a", "Ann", "squire")]);
    assert_eq!(field(&harness, "Role"), "squire");
}

#[test]
fn a_draft_saved_by_no_record_is_dropped() {
    // An older PolyWright saved a form's draft as `form`, by no record.
    let old: SavedElement =
        serde_json::from_value(json!({"form": {"name": "Blue mage", "role": "enemy"}})).unwrap();
    assert_eq!(old, SavedElement::default());
    let mut view = PanelView::new(&hero_form());
    view.restore(UiState {
        elements: BTreeMap::from([("f".to_owned(), old)]),
    });
    let mut harness = bench(view, StandaloneHost::default());
    apply(&mut harness, vec![hero("hero/b", "Bob", "mage")]);
    assert_eq!(field(&harness, "Role"), "mage");
    assert!(harness.state().view.ui_state().elements.is_empty());
}

#[test]
fn drafts_restored_with_a_record_open_go_to_their_own_records() {
    let mut view = PanelView::new(&hero_form());
    view.apply(vec![hero("hero/a", "Ann", "knight")]);
    let drafts = BTreeMap::from([
        ("hero/a".to_owned(), json!({"name": "Ann", "role": "queen"})),
        ("hero/b".to_owned(), json!({"name": "Bob", "role": "sage"})),
        (String::new(), json!({"name": "Nobody", "role": "none"})),
    ]);
    let saved = SavedElement {
        forms: drafts,
        ..SavedElement::default()
    };
    view.restore(UiState {
        elements: BTreeMap::from([("f".to_owned(), saved)]),
    });
    let mut harness = bench(view, StandaloneHost::default());
    assert_eq!(field(&harness, "Role"), "queen");
    apply(&mut harness, vec![hero("hero/b", "Bob", "mage")]);
    assert_eq!(field(&harness, "Role"), "sage");
    // The draft for no record was for none, and is gone.
    let kept = harness.state().view.ui_state().elements["f"].forms.clone();
    assert_eq!(kept.keys().collect::<Vec<_>>(), ["hero/a", "hero/b"]);
}

#[test]
fn parked_states_are_capped_keeping_unsaved_edits() {
    let mut state = ElemState::default();
    let dirty = || Parked {
        form: Some(FormState::restored(json!({"name": "x"}))),
        ..Parked::default()
    };
    let clean = || Parked {
        form: Some(FormState::default()),
        ..Parked::default()
    };
    state.park("hero/dirty".to_owned(), dirty());
    for at in 0..PARKED {
        state.park(format!("hero/{at}"), clean());
    }
    assert_eq!(state.parked.len(), PARKED);
    assert_eq!(state.parked[0].0, "hero/dirty");
    assert_eq!(state.parked[1].0, "hero/1");
    // Parking a record again moves it to the latest.
    state.park("hero/dirty".to_owned(), dirty());
    assert_eq!(state.parked.last().unwrap().0, "hero/dirty");
    // All unsaved: the oldest goes.
    let mut full = ElemState::default();
    for at in 0..=PARKED {
        full.park(format!("hero/{at}"), dirty());
    }
    assert_eq!(full.parked[0].0, "hero/1");
    // A document element's picture and undo are parked by record too, and
    // say their state again when they come back.
    let mut raster = ElemState::default();
    raster.rebind(Some("hero/a".to_owned()));
    raster.raster = Some(Box::default());
    raster.rebind(Some("hero/b".to_owned()));
    assert!(raster.raster.is_none());
    assert_eq!(raster.parked.len(), 1);
    assert!(!raster.parked[0].1.dirty());
    raster.rebind(Some("hero/a".to_owned()));
    assert!(raster.raster.as_ref().is_some_and(|state| !state.dirty()));
    for (grid, lanes) in [(true, false), (false, true)] {
        let mut state = ElemState::default();
        state.rebind(Some("hero/a".to_owned()));
        state.grid = grid.then(Box::default);
        state.lanes = lanes.then(Box::default);
        state.rebind(Some("hero/b".to_owned()));
        assert!(!state.parked[0].1.dirty());
        state.rebind(Some("hero/a".to_owned()));
        assert_eq!((state.grid.is_some(), state.lanes.is_some()), (grid, lanes));
    }
    // A state made with no record open belongs to none: it is dropped.
    let mut none = ElemState {
        form: Some(FormState::restored(json!({}))),
        ..ElemState::default()
    };
    none.rebind(Some("hero/a".to_owned()));
    assert!(none.parked.is_empty());
    assert_eq!(none.form.as_ref().map(|form| form.dirty), Some(false));
}

/// A cast of heroes in a keyed table, the open one in a form, its saves
/// written to `saved.json`.
fn cast() -> Value {
    json!({
        "pipeui": 1, "id": "cast", "title": "Cast",
        "schemas": {"hero": {"type": "object", "properties": {
            "name": {"type": "string", "title": "Name"},
            "role": {"type": "string", "title": "Role"}
        }}},
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "form", "id": "f", "schema": "hero"}
        ]},
        "sources": {"heroes": {"kind": "file", "path": "heroes.json", "mime": "application/json"}},
        "transforms": {"sel": {"kind": "builtin", "name": "selection",
            "config": {"columns": [{"key": "name", "label": "Hero"}, {"key": "role", "label": "Job"}]}}},
        "sinks": {"save": {"kind": "file", "path": "saved.json", "mime": "application/json", "create": true}},
        "pipes": [
            {"from": "heroes.value", "to": "sel.items"},
            {"from": "list.select", "to": "sel.select"},
            {"from": "sel.rows", "to": "list.value"},
            {"from": "sel.subject", "to": "f.subject"},
            {"from": "f.submit", "to": "save.write"}
        ]
    })
}

#[test]
fn a_keyed_table_picks_records_whose_forms_save_to_them() {
    let heroes = json!({"items": [
        {"key": "hero/a", "fields": {"name": "Ann", "role": "knight"}},
        {"key": "hero/b", "fields": {"name": "Bob", "role": "mage"}}
    ]})
    .to_string();
    let files: [(&str, &[u8]); 1] = [("heroes.json", heroes.as_bytes())];
    let mut live = Live::document(&cast(), &NoAssets, &files, &[], egui::vec2(800.0, 600.0));
    // The first hero opens; the rows are keyed, never a column.
    assert_eq!(field(&live.harness, "Role"), "knight");
    assert!(live.harness.query_by_label("$key").is_none());
    type_in(&mut live.harness, "Role", "ly");
    live.settle();
    // Bob, picked in the table, shows his own role.
    live.harness.get_by_label("Bob").click();
    live.settle();
    assert_eq!(field(&live.harness, "Role"), "mage");
    live.press(SAVE);
    let saved: Value = serde_json::from_slice(&live.files["saved.json"]).unwrap();
    assert_eq!(
        saved,
        json!({"key": "hero/b", "fields": {"name": "Bob", "role": "mage"}})
    );
    // Ann, picked again, has her edits back.
    live.harness.get_by_label("Ann").click();
    live.settle();
    assert_eq!(field(&live.harness, "Role"), "knightly");
}

#[test]
fn keyed_rows_are_picked_by_key_and_marked_by_their_data() {
    let mut harness = harness(json!({"kind": "table", "id": "t"}));
    let rows = json!({"rows": [
        {"$key": "hero/a", "name": "Ann"},
        {"$key": "hero/b", "$selected": true, "name": "Bob"}
    ]});
    apply(
        &mut harness,
        vec![value("t", "value", Payload::json(&rows))],
    );
    harness.get_by_label("Ann").click();
    harness.run_ok();
    harness.get_by_label("Ann").click();
    harness.run_ok();
    let hits: Vec<Value> = take(&mut harness)
        .into_iter()
        .filter(|(_, port, _)| port == "select")
        .map(|(_, _, event)| event["hit"].clone())
        .collect();
    assert_eq!(
        hits,
        [
            json!({"key": "hero/a", "seq": 1}),
            json!({"key": "hero/a", "seq": 2})
        ]
    );
    let grid = decode::grid(serde_json::from_value(rows).unwrap(), None);
    assert_eq!(grid.columns.len(), 1);
    assert_eq!(
        grid.keys,
        [Some("hero/a".to_owned()), Some("hero/b".to_owned())]
    );
    assert_eq!(grid.marked, Some(1));
}

/// The hero `key`'s subject, listing `keys`, its role `role`.
fn listed(key: &str, role: &str, keys: &[&str]) -> Update {
    let item = json!({"key": key, "fields": {"name": "Ann", "role": role}});
    let subject = json!({"key": key, "item": item, "keys": keys});
    value("f", "subject", typed(SUBJECT, &subject.to_string()))
}

#[test]
fn a_save_is_saved_only_once_its_record_holds_it() {
    let mut harness = bench(PanelView::new(&hero_form()), StandaloneHost::default());
    apply(&mut harness, vec![listed("hero/a", "knight", &["hero/a"])]);
    type_in(&mut harness, "Role", "ly");
    take(&mut harness);
    harness.get_by_label(SAVE).click();
    harness.run_ok();
    // Submitted, not yet saved: still dirty.
    let a = json!({"name": "Ann", "role": "knightly"});
    assert_eq!(
        take(&mut harness),
        [ev("f", "submit", json!({"key": "hero/a", "fields": a}))]
    );
    // The sink refused it: the record comes back as it was, and the edits
    // stay.
    let both = ["hero/a", "hero/b"];
    apply(&mut harness, vec![listed("hero/a", "knight", &both)]);
    assert_eq!(field(&harness, "Role"), "knightly");
    assert!(take(&mut harness).is_empty());
    // Saved: the record holds it, and the form is clean.
    apply(&mut harness, vec![listed("hero/a", "knightly", &both)]);
    assert_eq!(take(&mut harness), [ev("f", "dirty", json!(false))]);
    let saved = harness.state().view.ui_state();
    assert!(saved.elements.get("f").is_none_or(|f| f.forms.is_empty()));
}

#[test]
fn a_record_closing_says_nothing_is_unsaved_and_gone_records_are_forgotten() {
    let mut harness = bench(PanelView::new(&hero_form()), StandaloneHost::default());
    let both = ["hero/a", "hero/b"];
    apply(&mut harness, vec![listed("hero/a", "knight", &both)]);
    type_in(&mut harness, "Role", "ly");
    take(&mut harness);
    // Nothing open: dirty goes back to false downstream, once.
    let none = json!({"key": null, "item": null, "keys": both}).to_string();
    apply(
        &mut harness,
        vec![value("f", "subject", typed(SUBJECT, &none))],
    );
    harness.run_ok();
    assert_eq!(take(&mut harness), [ev("f", "dirty", json!(false))]);
    // A's edits are kept while A is listed...
    let kept = harness.state().view.ui_state().elements["f"].forms.clone();
    assert_eq!(kept.keys().collect::<Vec<_>>(), ["hero/a"]);
    // ... and forgotten once it is not.
    apply(&mut harness, vec![listed("hero/b", "mage", &["hero/b"])]);
    let saved = harness.state().view.ui_state();
    assert!(saved.elements.get("f").is_none_or(|f| f.forms.is_empty()));
}

#[test]
fn an_editor_s_save_names_the_record_it_was_made_on() {
    let mut compiled = compiled(json!({"kind": "lanes", "id": "cut", "label": "Cut"}));
    compiled.edges.push(Edge {
        from: PortRef::new("sel", "subject"),
        to: PortRef::new("cut", "subject"),
        collect: false,
        debounce_ms: None,
        min_interval_ms: None,
        pointer: "/pipes/0".to_owned(),
        fast: false,
    });
    let mut harness = bench(PanelView::new(&compiled), StandaloneHost::default());
    let open = json!({"key": "cut/a", "item": {"key": "cut/a"}}).to_string();
    apply(
        &mut harness,
        vec![value("cut", "subject", typed(SUBJECT, &open))],
    );
    super::editing::raw(&mut harness);
    super::editing::send(&mut harness, "cut", "save", json!(null));
    harness.run_ok();
    let events = super::editing::raw(&mut harness);
    let save = events.iter().find(|event| event.port == "save").unwrap();
    assert_eq!(save.signal.mime.param(SUBJECT_PARAM), Some("cut/a"));
    // Closing it says there is nothing to save, undo or redo.
    let none = json!({"key": null, "item": null}).to_string();
    apply(
        &mut harness,
        vec![value("cut", "subject", typed(SUBJECT, &none))],
    );
    harness.run_ok();
    let said: Vec<(String, Value)> = super::editing::raw(&mut harness)
        .into_iter()
        .map(|event| (event.port, event.signal.as_json().unwrap()))
        .collect();
    let off = json!(false);
    let told = |port: &str| (port.to_owned(), off.clone());
    assert_eq!(said, [told("dirty"), told("can_undo"), told("can_redo")]);
}

#[test]
fn keyed_rows_with_no_mark_open_the_row_last_picked_by_its_key() {
    let mut harness = harness(json!({"kind": "table", "id": "t"}));
    let rows = |keys: &[&str]| {
        let rows: Vec<Value> = keys
            .iter()
            .map(|key| json!({"$key": key, "name": key.to_uppercase()}))
            .collect();
        value("t", "value", Payload::json(&json!({"rows": rows})))
    };
    // Nothing picked yet: no row is open.
    apply(&mut harness, vec![rows(&["a", "b"])]);
    harness.get_by_label("B").click();
    harness.run_ok();
    // It stays open where its key moved to, and is gone with its record.
    apply(&mut harness, vec![rows(&["c", "b"])]);
    apply(&mut harness, vec![rows(&["c", "d"])]);
    let picks: Vec<Value> = take(&mut harness)
        .into_iter()
        .filter(|(_, port, _)| port == "select")
        .map(|(_, _, event)| event["hit"].clone())
        .collect();
    assert_eq!(picks, [json!({"key": "b", "seq": 1})]);
}

#[test]
fn a_cleared_field_has_landed_once_its_record_holds_none() {
    let sent = json!({"name": "Ann", "role": null});
    let mut form = FormState {
        draft: Some(sent.clone()),
        dirty: true,
        submitted: Some(sent),
        ..FormState::default()
    };
    // The record still holds a role: the save has not landed.
    form.landed(&json!({"name": "Ann", "role": "knight"}));
    assert!(form.dirty && form.submitted.is_some());
    // No role, or a null one, is a cleared field.
    form.landed(&json!({"name": "Ann"}));
    assert!(!form.dirty && form.submitted.is_none() && form.resend);
}

#[test]
fn a_subject_that_does_not_read_names_no_record() {
    // A form nothing pipes a subject to takes none that does not read.
    let mut unbound = hero_form();
    unbound.edges.clear();
    let mut harness = bench(PanelView::new(&unbound), StandaloneHost::default());
    apply(
        &mut harness,
        vec![value("f", "subject", typed(SUBJECT, "{not json"))],
    );
    harness.get_by_label("Name");
    assert!(harness.query_by_label(NOTHING_OPEN).is_none());
    assert_eq!(field(&harness, "Role"), "");
}
