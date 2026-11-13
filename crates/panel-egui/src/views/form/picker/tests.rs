//! Tests for a link's picker: held items apart from what can be added,
//! only the items the link takes offered, and a held one it no longer
//! takes flagged, never dropped.

use egui::Role;
use egui_kittest::kittest::Queryable;
use panel_spec::slice::ModelSlice;
use serde_json::{Value, json};

use super::*;
use crate::tests::{ViewBench, item, view_harness};
use crate::view::{FieldEdit, ViewNeeds};
use crate::views::form::FieldGrid;

/// A meeting whose reviewers are people with a reviewing role, its chair
/// a lead, holding `reviewers` and `chair`, among `people` (id, role).
fn meeting(reviewers: &[&str], chair: Option<&str>, people: &[(&str, &str)]) -> ViewBench {
    let mut standup = item("meeting", "standup", json!({"title": "Standup"}));
    let key = |id: &&str| format!("person/{id}");
    standup
        .refs
        .insert("reviewers".into(), reviewers.iter().map(key).collect());
    if let Some(chair) = chair {
        standup.refs.insert("chair".into(), vec![key(&chair)]);
    }
    let mut bench = ViewBench::new(ModelSlice::Item { item: standup });
    bench.needs = ViewNeeds {
        edits: true,
        ..ViewNeeds::default()
    };
    bench.host.schemas.insert(
        "meeting".into(),
        json!({"type": "object", "x-order": ["title", "reviewers", "chair"], "properties": {
            "title": {"type": "string"},
            "reviewers": {"type": "array", "x-link": true,
                          "x-where": {"role": ["reviewer", "lead"]},
                          "items": {"type": "string", "format": "ref:person"}},
            "chair": {"type": "string", "format": "ref:person", "x-link": true,
                      "x-where": {"role": "lead"}}
        }}),
    );
    for (id, role) in people {
        let name = crate::fields::humanize(id);
        let person = item("person", id, json!({"name": name, "role": role}));
        bench.host.items.insert(person.key.clone(), person);
    }
    bench
}

/// A team of four: Ada writes, Bo and Dee review, Cy leads.
fn team() -> Vec<(&'static str, &'static str)> {
    vec![
        ("ada", "author"),
        ("bo", "reviewer"),
        ("cy", "lead"),
        ("dee", "reviewer"),
    ]
}

fn edits(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<FieldEdit> {
    harness
        .state()
        .responses
        .iter()
        .flat_map(|response| response.edits.clone())
        .collect()
}

/// The value the last edit of `path` committed.
fn last(harness: &egui_kittest::Harness<'static, ViewBench>, path: &str) -> Value {
    edits(harness)
        .into_iter()
        .rev()
        .find(|edit| edit.path == path)
        .map(|edit| edit.value)
        .unwrap_or_else(|| panic!("no edit of {path}"))
}

fn size() -> egui::Vec2 {
    egui::vec2(360.0, 700.0)
}

#[test]
fn an_empty_link_to_many_reads_as_empty_with_add() {
    let mut harness = view_harness(FieldGrid, meeting(&[], None, &team()), size());
    harness.run_ok();
    assert!(harness.query_by_label(NONE_YET).is_some());
    // What can be picked is not drawn as if it were held.
    assert!(harness.query_by_label("Bo").is_none());
    harness.get_by_label("Add to Reviewers").click();
    harness.run_ok();
    // Only the people who review or lead are offered.
    assert!(harness.query_by_label("Ada").is_none());
    harness.get_by_label("Cy").click();
    harness.run_ok();
    assert_eq!(last(&harness, "/reviewers"), json!(["person/cy"]));
}

#[test]
fn held_items_are_chips_that_remove_and_add_offers_the_rest() {
    let mut harness = view_harness(FieldGrid, meeting(&["bo", "cy"], None, &team()), size());
    harness.run_ok();
    assert!(harness.query_by_label(NONE_YET).is_none());
    harness.get_by_label("Add to Reviewers").click();
    harness.run_ok();
    // Held ones are chips, not offered again.
    assert!(harness.query_by_label("Remove Bo").is_some());
    assert_eq!(harness.query_all_by_label("Bo").count(), 1);
    harness.get_by_label("Dee").click();
    harness.run_ok();
    assert_eq!(
        last(&harness, "/reviewers"),
        json!(["person/bo", "person/cy", "person/dee"])
    );
    harness.get_by_label("Remove Bo").click();
    harness.run_ok();
    assert_eq!(
        last(&harness, "/reviewers"),
        json!(["person/cy", "person/dee"])
    );
}

#[test]
fn a_held_item_the_link_no_longer_takes_is_flagged_not_dropped() {
    let people = team();
    let mut harness = view_harness(FieldGrid, meeting(&["ada", "gone"], None, &people), size());
    harness.run_ok();
    assert!(harness.query_by_label("Remove Ada").is_some());
    assert!(harness.query_by_label("Ada isn't one it takes").is_some());
    // A key no item has is flagged missing.
    assert!(
        harness
            .query_by_label(&format!("person/gone {MISSING}"))
            .is_some()
    );
    // Its chip says why when hovered, too.
    let flagged = format!("{FLAG} Ada");
    harness.get_by_label(&flagged).hover();
    harness.run_ok();
    harness.get_by_label("Remove Ada").click();
    harness.run_ok();
    assert_eq!(last(&harness, "/reviewers"), json!(["person/gone"]));
}

#[test]
fn a_link_holding_all_it_takes_says_there_is_nothing_to_add() {
    let people = [("bo", "reviewer")];
    let mut harness = view_harness(FieldGrid, meeting(&["bo"], None, &people), size());
    harness.get_by_label("Add to Reviewers").click();
    harness.run_ok();
    assert!(harness.query_by_label(NOTHING_TO_ADD).is_some());
}

#[test]
fn a_long_list_to_add_from_is_searched() {
    let names = [
        "ann", "ben", "cat", "dan", "eve", "fay", "gus", "hal", "ivy", "jo",
    ];
    let people: Vec<(&str, &str)> = names.iter().map(|name| (*name, "reviewer")).collect();
    let mut harness = view_harness(FieldGrid, meeting(&[], None, &people), size());
    harness.get_by_label("Add to Reviewers").click();
    harness.run_ok();
    harness.get_by_label(SEARCH_HINT).focus();
    harness.run_ok();
    harness.get_by_label(SEARCH_HINT).type_text("iv");
    harness.run_ok();
    assert!(harness.query_by_label("Ann").is_none());
    harness.get_by_label("Ivy").click();
    harness.run_ok();
    assert_eq!(last(&harness, "/reviewers"), json!(["person/ivy"]));
}

#[test]
fn a_link_to_one_offers_what_it_takes_and_flags_what_it_holds_otherwise() {
    let mut harness = view_harness(FieldGrid, meeting(&[], Some("bo"), &team()), size());
    harness.run_ok();
    assert!(harness.query_by_label("Bo isn't one it takes").is_some());
    harness
        .get_by_role_and_label(Role::ComboBox, "Chair")
        .click();
    harness.run_ok();
    // Only Cy leads; Bo is there, flagged, as the one it holds.
    assert!(harness.query_by_label("Dee").is_none());
    assert!(harness.query_by_label(&format!("{FLAG} Bo")).is_some());
    harness.get_by_label("Cy").click();
    harness.run_ok();
    assert_eq!(last(&harness, "/chair"), json!("person/cy"));
    harness
        .get_by_role_and_label(Role::ComboBox, "Chair")
        .click();
    harness.run_ok();
    harness.get_by_label(NONE).click();
    harness.run_ok();
    assert_eq!(last(&harness, "/chair"), Value::Null);
}

#[test]
fn a_link_to_one_holding_nothing_starts_at_none() {
    let mut harness = view_harness(FieldGrid, meeting(&[], None, &team()), size());
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::ComboBox, "Chair")
        .click();
    harness.run_ok();
    harness.get_by_label("Cy").click();
    harness.run_ok();
    assert_eq!(last(&harness, "/chair"), json!("person/cy"));
}

#[test]
fn pressing_a_chips_name_removes_nothing_and_its_cross_removes_it() {
    let bench = meeting(&["bo", "cy"], None, &team());
    let mut harness = view_harness(FieldGrid, bench, size());
    harness.run_ok();
    harness.get_by_role_and_label(Role::Label, "Bo").click();
    harness.run_ok();
    assert!(edits(&harness).is_empty());
    harness
        .get_by_role_and_label(Role::Button, "Remove Bo")
        .click();
    harness.run_ok();
    assert_eq!(last(&harness, "/reviewers"), json!(["person/cy"]));
}

/// Nine people who review, for an Add menu that offers a search.
fn nine() -> Vec<(&'static str, &'static str)> {
    [
        "ann", "ben", "cat", "dan", "eve", "fay", "gus", "hal", "ivy",
    ]
    .into_iter()
    .map(|name| (name, "reviewer"))
    .collect()
}

#[test]
fn a_search_left_behind_never_hides_the_choices() {
    let mut harness = view_harness(FieldGrid, meeting(&[], None, &nine()), size());
    harness.get_by_label("Add to Reviewers").click();
    harness.run_ok();
    harness.get_by_label(SEARCH_HINT).focus();
    harness.run_ok();
    harness.get_by_label(SEARCH_HINT).type_text("zz");
    harness.run_ok();
    assert!(harness.query_by_label("Ann").is_none());
    // One stops reviewing: eight left, no search to clear, all offered.
    let ann = harness
        .state_mut()
        .host
        .items
        .get_mut("person/ann")
        .unwrap();
    ann.fields.insert("role".into(), json!("author"));
    harness.run_ok();
    assert!(harness.query_by_label(SEARCH_HINT).is_none());
    for name in ["Ben", "Cat", "Dan", "Eve", "Fay", "Gus", "Hal", "Ivy"] {
        assert!(harness.query_by_label(name).is_some(), "{name}");
    }
}

#[test]
fn a_search_is_forgotten_when_its_menu_closes() {
    let mut harness = view_harness(FieldGrid, meeting(&[], None, &nine()), size());
    harness.get_by_label("Add to Reviewers").click();
    harness.run_ok();
    harness.get_by_label(SEARCH_HINT).focus();
    harness.run_ok();
    harness.get_by_label(SEARCH_HINT).type_text("zz");
    harness.run_ok();
    harness.get_by_label("Add to Reviewers").click();
    harness.run_ok();
    harness.get_by_label("Add to Reviewers").click();
    harness.run_ok();
    assert!(harness.query_by_label("Ann").is_some());
}

#[test]
fn a_menu_draws_so_many_rows_and_the_search_finds_the_rest() {
    let names: Vec<String> = (0..=MENU_ROWS).map(|at| format!("p{at:03}")).collect();
    let people: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "lead")).collect();
    let mut harness = view_harness(FieldGrid, meeting(&[], None, &people), size());
    harness.get_by_label("Add to Reviewers").click();
    harness.run_ok();
    assert!(harness.query_by_label(SEARCH_FOR_MORE).is_some());
    let last_one = format!("P{MENU_ROWS:03}");
    assert!(harness.query_by_label(&last_one).is_none());
    harness.get_by_label(SEARCH_HINT).focus();
    harness.run_ok();
    harness
        .get_by_label(SEARCH_HINT)
        .type_text(&format!("{MENU_ROWS:03}"));
    harness.run_ok();
    assert!(harness.query_by_label(&last_one).is_some());
}

#[test]
fn a_link_whose_where_no_longer_fits_says_so() {
    let mut bench = meeting(&["bo"], None, &team());
    let schema = bench.host.schemas.get_mut("meeting").unwrap();
    let line = "This link picks by role boss, which a person's role can't be";
    schema["properties"]["reviewers"]["x-where-problem"] = json!(line);
    schema["properties"]["chair"]["x-where-problem"] = json!(line);
    let mut harness = view_harness(FieldGrid, bench, size());
    harness.run_ok();
    assert_eq!(harness.query_all_by_label(line).count(), 2);
}

#[test]
fn a_flagged_item_a_host_cant_say_why_of_is_still_flagged() {
    let picks = [Pick {
        key: "person/ada".into(),
        label: "Ada".into(),
        takes: false,
    }];
    let silent = |_: &str| None;
    let choices = Choices {
        picks: &picks,
        note: &silent,
        problem: None,
    };
    let held = [json!("person/ada")];
    let items = held_items(&held, &choices);
    assert_eq!(items[0].flag.as_deref(), Some("Ada isn't one it takes"));
}
