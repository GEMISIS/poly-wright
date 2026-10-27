use panel_spec::EditPolicy;
use serde_json::json;

use super::*;
use crate::tests::item;

fn keys(places: &[(&str, Option<i64>)]) -> Vec<(String, Option<i64>)> {
    places
        .iter()
        .map(|(key, place)| ((*key).to_owned(), *place))
        .collect()
}

fn set(item: &str, place: i64) -> Mutation {
    Mutation::SetField {
        item: item.into(),
        path: "/rank".into(),
        value: json!(place),
    }
}

#[test]
fn moving_an_item_renumbers_only_the_items_whose_place_changed() {
    let shown = keys(&[("a", Some(0)), ("b", Some(1)), ("c", Some(2))]);
    let moved = |key: &str, to: usize| Reorder {
        key: key.into(),
        to,
    };
    assert_eq!(
        moves(&shown, &moved("a", 2), "rank"),
        [set("b", 0), set("c", 1), set("a", 2)]
    );
    // Moving to where it is changes nothing.
    assert!(moves(&shown, &moved("b", 1), "rank").is_empty());
    // A place past the end is the end.
    assert_eq!(
        moves(&shown, &moved("a", 99), "rank"),
        [set("b", 0), set("c", 1), set("a", 2)]
    );
    // Items with no place yet get one.
    let fresh = keys(&[("a", None), ("b", None)]);
    assert_eq!(
        moves(&fresh, &moved("b", 0), "rank"),
        [set("b", 0), set("a", 1)]
    );
    // An item that is not shown cannot be moved.
    assert!(moves(&shown, &moved("zzz", 0), "rank").is_empty());
}

#[test]
fn only_a_collection_with_a_fixed_item_is_refused_and_it_names_the_policy() {
    assert_eq!(refused(&ModelSlice::Pending), None);
    let free = ModelSlice::Collection {
        items: vec![item("note", "a", json!({}))],
    };
    assert_eq!(refused(&free), None);
    let mut fixed = item("brand_asset", "b", json!({}));
    fixed.policy = EditPolicy::Locked;
    let blocked = ModelSlice::Collection { items: vec![fixed] };
    assert_eq!(
        refused(&blocked).as_deref(),
        Some("Cannot reorder: some brand asset items are locked.")
    );
}
