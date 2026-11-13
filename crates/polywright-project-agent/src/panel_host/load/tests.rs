use polywright_context::MemoryItems;

use super::*;

#[test]
fn the_snapshot_has_every_kind_and_each_kinds_items() {
    let store = Store::new(std::sync::Arc::new(MemoryItems::default()));
    let snapshot = snapshot(&store);
    assert!(snapshot.kinds.contains_key("command"));
    assert!(snapshot.pickable.is_empty());
    assert!(std::ptr::eq(catalog(), catalog()), "made once");
}

#[test]
fn a_links_picker_is_told_which_items_its_where_takes() {
    use polywright_context::item::ItemRecord;
    use polywright_context::testing::Seed;
    use polywright_core::kind::{KindDef, KindId};
    use serde_json::json;

    let items = MemoryItems::default();
    let person: KindDef = serde_json::from_value(json!({
        "id": "person", "name": "Person",
        "fields": {"type": "object", "properties": {
            "name": {"type": "string"},
            "role": {"type": "string", "enum": ["author", "reviewer", "lead"]}
        }}
    }))
    .unwrap();
    let meeting: KindDef = serde_json::from_value(json!({
        "id": "meeting", "name": "Meeting",
        "refs": [{"name": "reviewers", "kind": "person", "many": true,
                  "where": {"role": ["reviewer", "lead"]}}]
    }))
    .unwrap();
    items.save_kind(&person).unwrap();
    items.save_kind(&meeting).unwrap();
    for (id, name, role) in [("ada", "Ada", "author"), ("bo", "Bo", "lead")] {
        let mut record = ItemRecord::new(
            KindId::new("person").unwrap(),
            polywright_context::ids::ItemId(id.into()),
        );
        record.fields = json!({"name": name, "role": role})
            .as_object()
            .unwrap()
            .clone();
        items.save_item(&record).unwrap();
    }
    let store = Store::new(std::sync::Arc::new(items));
    let snapshot = snapshot(&store);
    // The form is handed the link's `where` beside its mark...
    let schema = snapshot.kinds["meeting"].schema.clone().unwrap();
    let filter = schema["properties"]["reviewers"]["x-where"]
        .as_object()
        .unwrap()
        .clone();
    // ...and the snapshot says which people it takes.
    let picks = snapshot.pickable.picks("person", &filter);
    let flagged: Vec<(&str, bool)> = picks
        .iter()
        .map(|pick| (pick.label.as_str(), pick.takes))
        .collect();
    assert_eq!(flagged, [("Ada", false), ("Bo", true)]);
    assert_eq!(
        snapshot
            .pickable
            .misfit("person", &filter, "person/ada")
            .as_deref(),
        Some("Ada's role is author, not reviewer or lead")
    );
}
