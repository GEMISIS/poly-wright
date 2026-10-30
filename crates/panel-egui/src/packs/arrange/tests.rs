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

#[test]
fn a_clip_dragged_in_time_gets_its_new_start_unless_refused() {
    let placed = FieldEdit {
        item: "clip/a".into(),
        path: "/start_ms".into(),
        value: json!(500),
    };
    let start = Mutation::SetField {
        item: "clip/a".into(),
        path: "/start_ms".into(),
        value: json!(500),
    };
    let clips = ModelSlice::Collection {
        items: vec![item("clip", "a", json!({}))],
    };
    assert_eq!(
        place(&clips, &placed).mutations,
        std::slice::from_ref(&start)
    );
    let track = ModelSlice::Item {
        item: item("clip", "a", json!({})),
    };
    assert_eq!(place(&track, &placed).mutations, [start]);
    let mut fixed = item("clip", "a", json!({}));
    fixed.policy = EditPolicy::Derived;
    let fixed = ModelSlice::Collection { items: vec![fixed] };
    assert!(place(&fixed, &placed).is_empty());
    let other = ModelSlice::Collection {
        items: vec![item("clip", "b", json!({}))],
    };
    assert!(place(&other, &placed).is_empty());
    assert!(place(&ModelSlice::Pending, &placed).is_empty());
    // Through the pack.
    let theme = crate::theme::Theme::default();
    let host = crate::tests::FakeHost::default();
    let decls = std::collections::BTreeMap::new();
    let attached = PackRef::new("ctl.arrange");
    let cx = crate::tests::pack_cx(&theme, &host, &attached, &decls, None);
    let response = ViewResponse {
        placed: Some(placed),
        ..ViewResponse::default()
    };
    let out = Arrange.handle_input(&cx, &mut ViewState::default(), &clips, &response);
    assert_eq!(out.mutations.len(), 1);
}
