//! Tests for what a link's picker is offered.

use polywright_context::ids::ItemId;
use polywright_context::kind::{KindDef, KindId};
use serde_json::json;

use super::*;

/// People, whose role is one of a few, and meetings whose reviewers are
/// people who review.
fn catalog() -> KindCatalog {
    let person: KindDef = serde_json::from_value(json!({
        "id": "person",
        "name": "Person",
        "fields": {"type": "object", "properties": {
            "name": {"type": "string"},
            "role": {"type": "string", "enum": ["author", "reviewer", "lead"], "default": "author"}
        }}
    }))
    .unwrap();
    let meeting: KindDef = serde_json::from_value(json!({
        "id": "meeting",
        "name": "Meeting",
        "refs": [{"name": "reviewers", "kind": "person", "many": true,
                  "where": {"role": ["reviewer", "lead"]}}]
    }))
    .unwrap();
    let (catalog, problems) = KindCatalog::with_project(vec![person, meeting]);
    assert!(problems.is_empty(), "{problems:?}");
    catalog
}

fn person(id: &str, fields: Value) -> ItemRecord {
    let mut record = ItemRecord::new(KindId::new("person").unwrap(), ItemId(id.to_owned()));
    record.fields = fields.as_object().unwrap().clone();
    record
}

fn reviewers() -> Map<String, Value> {
    json!({"role": ["reviewer", "lead"]})
        .as_object()
        .unwrap()
        .clone()
}

/// What `picks` says of each: its label and whether the link takes it.
fn said(picks: &[Pick]) -> Vec<(&str, bool)> {
    picks
        .iter()
        .map(|pick| (pick.label.as_str(), pick.takes))
        .collect()
}

#[test]
fn a_picker_is_told_which_items_its_link_takes_and_why_not() {
    let records = vec![
        person(
            "ada",
            json!({"name": "Ada", "role": "author", "bio": "long"}),
        ),
        person("bo", json!({"title": "Bo", "role": "lead"})),
        person("p-3", json!({})),
    ];
    let picks = Picks::new(catalog(), &records);
    assert!(!picks.is_empty());
    let all = picks.picks("person", &Map::new());
    assert_eq!(said(&all), [("Ada", true), ("Bo", true), ("p-3", true)]);
    // Its kind's default role counts.
    let picked = picks.picks("person", &reviewers());
    assert_eq!(
        said(&picked),
        [("Ada", false), ("Bo", true), ("p-3", false)]
    );
    assert_eq!(picked[1].key, "person/bo");
    // Why not is said only of the one asked about.
    assert_eq!(
        picks
            .misfit("person", &reviewers(), "person/ada")
            .as_deref(),
        Some("Ada's role is author, not reviewer or lead")
    );
    assert_eq!(picks.misfit("person", &reviewers(), "person/bo"), None);
    assert_eq!(picks.misfit("person", &reviewers(), "person/zed"), None);
    assert_eq!(picks.misfit("ghost", &reviewers(), "ghost/a"), None);
    assert!(picks.picks("meeting", &Map::new()).is_empty());
    // Only what a `where` picks by is kept.
    assert_eq!(picks.items["person"][0].fields.len(), 1);
}

#[test]
fn an_item_is_named_as_the_store_names_it_and_one_merged_away_is_left_out() {
    let mut gone = person("old-ada", json!({"name": "Ada"}));
    gone.tombstone = Some(polywright_context::item::ItemKey::parse("person/ada").unwrap());
    let records = vec![
        person("ada", json!({"title": "", "name": "Ada"})),
        person("bo", json!({"name": "  "})),
        gone,
    ];
    let picks = Picks::new(catalog(), &records);
    assert_eq!(
        said(&picks.picks("person", &Map::new())),
        [("Ada", true), ("bo", true)]
    );
}

#[test]
fn every_item_is_offered_however_many_the_kind_has() {
    // 2,000 people, the twelve who lead last: each is offered.
    let records: Vec<ItemRecord> = (0..2_000)
        .map(|at| {
            let role = if at >= 1_988 { "lead" } else { "author" };
            person(&format!("p-{at:04}"), json!({"role": role}))
        })
        .collect();
    let picks = Picks::new(catalog(), &records);
    let offered = picks.picks("person", &reviewers());
    assert_eq!(offered.len(), 2_000);
    assert_eq!(offered.iter().filter(|pick| pick.takes).count(), 12);
    assert_eq!(
        offered.last().map(|pick| pick.label.as_str()),
        Some("p-1999")
    );
}

#[test]
fn an_answer_is_worked_out_once_per_snapshot() {
    let picks = Picks::new(catalog(), &[person("ada", json!({"role": "lead"}))]);
    let first = picks.picks("person", &reviewers());
    let again = picks.picks("person", &reviewers());
    assert!(Arc::ptr_eq(&first, &again));
    assert!(!Arc::ptr_eq(&first, &picks.picks("person", &Map::new())));
    // A copy starts its own, and is the same snapshot.
    let copy = picks.clone();
    assert!(!Arc::ptr_eq(&first, &copy.picks("person", &reviewers())));
    assert_eq!(copy, picks);
    // A new item is answered for.
    let mut more = picks.clone();
    more.picks("person", &Map::new());
    more.push("person", "person/x", "X", Map::new());
    assert_eq!(more.picks("person", &Map::new()).len(), 2);
    let empty = Picks::default();
    assert!(empty.is_empty());
}
