use egui_kittest::kittest::Queryable;
use panel_spec::slice::ModelSlice;
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, ui_harness, view_harness};
use crate::view::ViewNeeds;
use crate::views::form::FieldGrid;

fn size() -> egui::Vec2 {
    egui::vec2(420.0, 700.0)
}

/// A tree of `value` called `name`, drawn by itself.
fn tree(name: &'static str, value: Value) -> egui_kittest::Harness<'static, Value> {
    ui_harness(value, size(), move |ui, value| {
        let theme = Theme::dark();
        show(ui, &theme, Id::unique("tree"), name, value, 0);
    })
}

#[test]
fn a_plain_value_reads_as_itself_and_what_holds_nothing_says_so() {
    assert_eq!(leaf_text(&json!(null)), NOTHING);
    assert_eq!(leaf_text(&json!(true)), "Yes");
    assert_eq!(leaf_text(&json!(false)), "No");
    assert_eq!(leaf_text(&json!(3.5)), "3.5");
    assert_eq!(leaf_text(&json!("warm")), "warm");
    assert_eq!(leaf_text(&json!({})), EMPTY);
    assert_eq!(leaf_text(&json!([])), EMPTY);
    assert!(is_tree(&json!({})) && is_tree(&json!([1])));
    assert!(!is_tree(&json!("text")) && !is_tree(&json!(null)));
    assert_eq!(heading("Look", &json!({"a": 1}), 1), "Look (1 value)");
    assert_eq!(heading("Stops", &json!([1, 2]), 2), "Stops (2 items)");
}

#[test]
fn an_object_opens_to_its_values_and_what_is_nested_opens_when_pressed() {
    let look = json!({
        "mood": "warm",
        "grain": 0.2,
        "locked": false,
        "note": null,
        "extras": {},
        "stops": [{"at": 0, "tint": "amber"}, {"at": 1, "tint": "rose"}]
    });
    let mut harness = tree("Look", look);
    // The first level is open: its plain values read at once.
    assert!(harness.query_by_label("Look (6 values)").is_some());
    for (name, held) in [
        ("mood", "warm"),
        ("grain", "0.2"),
        ("locked", "No"),
        ("note", NOTHING),
        ("extras", EMPTY),
    ] {
        assert!(harness.query_by_label(name).is_some(), "{name}");
        assert!(harness.query_by_label(held).is_some(), "{held}");
    }
    // What is nested says how much is in it, and opens when pressed.
    assert!(harness.query_by_label("amber").is_none());
    harness.get_by_label("stops (2 items)").click();
    harness.run_ok();
    assert!(harness.query_by_label("1 (2 values)").is_some());
    harness.get_by_label("1 (2 values)").click();
    harness.run_ok();
    assert!(harness.query_by_label("amber").is_some());
    assert!(harness.query_by_label("rose").is_none());
}

#[test]
fn a_list_reads_by_place_and_a_long_one_counts_what_it_leaves_out() {
    let mut harness = tree("Steps", json!(["mix", "pour"]));
    assert!(harness.query_by_label("Steps (2 items)").is_some());
    assert!(harness.query_by_label("pour").is_some());
    // Pressed, a branch folds away.
    harness.get_by_label("Steps (2 items)").click();
    harness.run_ok();
    assert!(harness.query_by_label("pour").is_none());

    let many: Vec<usize> = (0..MOST + 3).collect();
    let harness = tree("Samples", json!(many));
    assert!(harness.query_by_label("Samples (203 items)").is_some());
    assert!(harness.query_by_label("and 3 more").is_some());
    // A plain value by itself is one line.
    let harness = tree("Seed", json!(42));
    assert!(harness.query_by_label("Seed").is_some());
    assert!(harness.query_by_label("42").is_some());
}

#[test]
fn a_form_reads_a_structured_value_as_a_tree_whether_or_not_it_edits() {
    let schema = json!({"type": "object", "properties": {
        "name": {"type": "string"},
        "look": {"type": "object"},
        "curve": {"type": "array", "items": {"type": "array"}},
        "unset": {"type": "object"}
    }});
    for edits in [true, false] {
        let item = crate::tests::item(
            "grade",
            "dusk",
            json!({"name": "Dusk", "look": {"mood": "warm"}, "curve": [[0, 0], [1, 1]]}),
        );
        let mut bench = ViewBench::new(ModelSlice::Item { item });
        bench.needs = ViewNeeds {
            edits,
            ..ViewNeeds::default()
        };
        bench.host.schemas.insert("grade".into(), schema.clone());
        let harness = view_harness(FieldGrid, bench, size());
        assert!(
            harness.query_by_label("Look (1 value)").is_some(),
            "{edits}"
        );
        assert!(harness.query_by_label("warm").is_some());
        assert!(harness.query_by_label("Curve (2 items)").is_some());
        assert!(harness.query_by_label("1 (2 items)").is_some());
        // Nothing of it is a line of brackets, and what holds nothing is
        // still named.
        assert!(harness.query_by_label_contains("{\"").is_none());
        assert!(harness.query_by_label_contains("[[").is_none());
        assert!(harness.query_by_label("Unset").is_some());
    }
}
