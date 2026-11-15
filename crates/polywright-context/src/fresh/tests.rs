//! New items made their own: live run 8's New level beside `Level 1:
//! Pondside Hop`.

use serde_json::json;

use super::*;

/// Live run 8's level kind's fields.
fn level_schema() -> Value {
    json!({"type": "object", "properties": {
        "title": {"type": "string"},
        "level_number": {"type": "integer", "default": 1, "minimum": 1, "maximum": 3},
        "fly_count": {"type": "integer", "default": 12, "minimum": 1, "maximum": 100},
        "speed": {"type": "number", "default": 1},
        "order": {"type": "integer"},
    }})
}

fn map(value: Value) -> Map<String, Value> {
    serde_json::from_value(value).unwrap()
}

#[test]
fn a_new_level_beside_level_1_is_level_2_numbered_2() {
    let schema = level_schema();
    let pond = map(json!({"title": "Level 1: Pondside Hop", "level_number": 1, "fly_count": 12}));
    let mut fields = map(json!({"title": "Level 1", "level_number": 1, "fly_count": 12}));
    // One with no level number counts for none.
    let unnumbered = map(json!({"title": "Bonus"}));
    let changed = fresh_fields(&schema, &mut fields, &[&pond, &unnumbered]);
    assert_eq!(changed, ["title", "level_number"]);
    assert_eq!(fields["title"], "Level 2");
    assert_eq!(fields["level_number"], 2);
    // A count shared by two levels is fine.
    assert_eq!(fields["fly_count"], 12);
    // Alone, nothing changes.
    let mut alone = map(json!({"title": "Level 1", "level_number": 1}));
    assert!(fresh_fields(&schema, &mut alone, &[]).is_empty());
}

#[test]
fn an_ordinal_with_no_numbered_name_beside_it_moves_on_alone() {
    let schema = level_schema();
    let pond = map(json!({"title": "Pondside Hop", "level_number": 1}));
    // A name of its own keeps it; the ordinal takes the first free, and
    // stays when it is free.
    let mut swamp = map(json!({"title": "Swamp", "level_number": 1}));
    assert!(fresh_fields(&schema, &mut swamp.clone(), &[]).is_empty());
    assert_eq!(
        fresh_fields(&schema, &mut swamp, &[&pond]),
        ["level_number"]
    );
    assert_eq!(
        (&swamp["title"], &swamp["level_number"]),
        (&json!("Swamp"), &json!(2))
    );
    // No number free for both, and the name free: the name stays, as
    // does the ordinal with every number taken.
    let taken: Vec<Map<String, Value>> = (1..=3)
        .map(|n| map(json!({"title": format!("Stage {n}"), "level_number": n})))
        .collect();
    let others: Vec<&Map<String, Value>> = taken.iter().collect();
    let mut five = map(json!({"title": "Level 5", "level_number": 1}));
    assert!(fresh_fields(&schema, &mut five, &others).is_empty());
    // A name's number too far from the ordinal's default to pair is
    // renumbered on its own.
    let low = json!({"type": "object", "properties": {
        "index": {"type": "integer", "default": -1},
    }});
    let far = format!("Scene {}", i64::MAX);
    let mut fields = map(json!({"title": far, "index": -1}));
    let first = map(json!({"title": far, "index": -1}));
    assert_eq!(
        fresh_fields(&low, &mut fields, &[&first]),
        ["title", "index"]
    );
    assert_eq!(
        (&fields["title"], &fields["index"]),
        (&json!("Scene 1"), &json!(0))
    );
}

#[test]
fn a_new_level_beside_one_named_otherwise_is_named_by_its_number() {
    let schema = level_schema();
    // Live run 9: the first level was called `Pondside Hop`, so `Level 1`
    // was free, but its number was not: the new one was `Level 1`, level
    // number 2.
    let pond = map(json!({"title": "Pondside Hop", "level_number": 1}));
    let mut fields = map(json!({"title": "Level 1", "level_number": 1}));
    let changed = fresh_fields(&schema, &mut fields, &[&pond]);
    assert_eq!(changed, ["title", "level_number"]);
    assert_eq!(fields["title"], "Level 2");
    assert_eq!(fields["level_number"], 2);
    // A number free for one but not the other goes on to one free for
    // both.
    let unbounded = json!({"type": "object", "properties": {
        "title": {"type": "string"},
        "level_number": {"type": "integer", "default": 1, "minimum": 1},
    }});
    let two = map(json!({"title": "Level 2", "level_number": 3}));
    let mut fields = map(json!({"title": "Level 1", "level_number": 1}));
    fresh_fields(&unbounded, &mut fields, &[&pond, &two]);
    assert_eq!(fields["title"], "Level 4");
    assert_eq!(fields["level_number"], 4);
    // An ordinal counted from 0 keeps the name's offset from it.
    let indexed = json!({"type": "object", "properties": {
        "title": {"type": "string"},
        "index": {"type": "integer", "default": 0},
    }});
    let first = map(json!({"title": "Opening", "index": 0}));
    let mut fields = map(json!({"title": "Scene 1", "index": 0}));
    fresh_fields(&indexed, &mut fields, &[&first]);
    assert_eq!(fields["title"], "Scene 2");
    assert_eq!(fields["index"], 1);
}

#[test]
fn a_chosen_name_or_ordinal_is_kept_and_a_full_range_keeps_the_default() {
    let schema = level_schema();
    let taken: Vec<Map<String, Value>> = (1..=3)
        .map(|n| map(json!({"name": format!("Level {n}"), "level_number": n})))
        .collect();
    let others: Vec<&Map<String, Value>> = taken.iter().collect();
    // A name of the user's own, and an ordinal not at its default.
    let mut chosen = map(json!({"title": "Swamp", "level_number": 2}));
    assert!(fresh_fields(&schema, &mut chosen, &others).is_empty());
    // Every number up to the maximum taken: the default stays, the name
    // moves on.
    let mut full = map(json!({"title": "Level 2", "level_number": 1}));
    assert_eq!(fresh_fields(&schema, &mut full, &others), ["title"]);
    assert_eq!(full["title"], "Level 4");
    assert_eq!(full["level_number"], 1);
    // A name that is no string, or no numbered name, is left.
    let mut odd = map(json!({"title": 7}));
    assert!(fresh_fields(&schema, &mut odd, &others).is_empty());
    let mut bare = map(json!({"title": "Level"}));
    assert!(fresh_fields(&schema, &mut bare, &others).is_empty());
    // A schema with no fields leaves the ordinals alone.
    let mut nothing = map(json!({"level_number": 1}));
    assert!(fresh_fields(&json!({}), &mut nothing, &others).is_empty());
}

#[test]
fn a_numbered_name_is_taken_by_itself_or_by_it_and_more_after_a_mark() {
    let labels = |all: &[&str]| {
        all.iter()
            .map(|label| (*label).to_owned())
            .collect::<Vec<_>>()
    };
    assert!(name_taken("Level 1", &labels(&["level 1"])));
    assert!(name_taken("Level 1", &labels(&["Level 1: Pondside Hop"])));
    assert!(name_taken("Level 1", &labels(&["Level 1 - Intro"])));
    assert!(!name_taken("Level 1", &labels(&["Level 10", "Level"])));
    assert!(!name_taken("Level 1", &[]));
    assert_eq!(numbered("Level 12"), Some(("Level", 12)));
    assert_eq!(numbered("Level x"), None);
    assert_eq!(numbered(" 3"), None);
    assert_eq!(numbered("Level "), None);
}

#[test]
fn a_copy_takes_a_name_and_ordinals_no_other_item_has() {
    let pond = map(json!({"title": "Pond", "level_number": 1, "fly_count": 12}));
    let untitled = map(json!({"title": 7, "order": 4}));
    let mut fields = pond.clone();
    let changed = copy_fields(&level_schema(), &mut fields, &[&pond, &untitled]);
    assert_eq!(changed, ["title", "level_number"]);
    assert_eq!(fields["title"], "Pond copy");
    assert_eq!(fields["level_number"], 2, "never the copied item's");
    assert_eq!(fields["fly_count"], 12, "a count is no ordinal");
    // The next copy is numbered; an ordinal with no number left stays.
    let first = fields.clone();
    let third = map(json!({"title": "Marsh", "level_number": 3}));
    let mut fields = pond.clone();
    copy_fields(&level_schema(), &mut fields, &[&pond, &first, &third]);
    assert_eq!(fields["title"], "Pond copy 2");
    assert_eq!(fields["level_number"], 1);
    // A name no other item has is kept, and one that is no text is left.
    let mut free = map(json!({"title": "Dune", "level_number": 2}));
    assert_eq!(
        copy_fields(&level_schema(), &mut free, &[&pond]),
        [] as [&str; 0]
    );
    let mut odd = map(json!({"title": 7}));
    assert!(copy_fields(&level_schema(), &mut odd, &[&pond]).is_empty());
    // With no title, an item is named by its name.
    let named = map(json!({"name": "Reed"}));
    let mut fields = named.clone();
    copy_fields(&json!({}), &mut fields, &[&named]);
    assert_eq!(fields["name"], "Reed copy");
}

#[test]
fn an_ordinal_numbers_or_orders_and_never_counts() {
    for field in [
        "level_number",
        "index",
        "order",
        "levelNumber",
        "Track No",
        "sort-position",
    ] {
        assert!(ordinal(field), "{field}");
    }
    for field in [
        "fly_count",
        "number_of_lives",
        "max_index",
        "speed",
        "notes",
        "",
    ] {
        assert!(!ordinal(field), "{field}");
    }
}
