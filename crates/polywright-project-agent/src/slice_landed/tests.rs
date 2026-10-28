use serde_json::json;

use super::*;

#[test]
fn what_landed_is_told_a_section_each_and_nothing_when_nothing_did() {
    assert_eq!(Landed::default().words(), "");
    let landed = Landed {
        parts: vec!["- a/b's sprite: art/b.png (image/png)".to_string()],
        missing: vec!["- c/d: failed: no".to_string()],
        values: Vec::new(),
    };
    assert_eq!(
        landed.words(),
        format!("{LANDED}\n- a/b's sprite: art/b.png (image/png)\n\n{MISSING}\n- c/d: failed: no")
    );
}

#[test]
fn only_numbers_and_switches_are_values_a_panel_tunes() {
    let fields = json!({"title": "Frog", "move_speed": 90, "loop": true, "tags": [1]});
    let fields = fields.as_object().unwrap();
    assert_eq!(tuned(fields), ["loop = true", "move_speed = 90"]);
}

#[test]
fn an_item_s_record_is_under_the_project_s_items() {
    assert_eq!(
        record_path("character/frog-hero"),
        ".polywright/items/character/frog-hero.yaml"
    );
}

#[test]
fn an_index_is_shown_compact_and_only_when_short_json() {
    assert_eq!(
        compact_index("{\n  \"fps\": 8\n}").as_deref(),
        Some("{\"fps\":8}")
    );
    assert_eq!(compact_index("not json"), None);
    let long = format!("\"{}\"", "x".repeat(MAX_INDEX));
    assert_eq!(compact_index(&long), None);
}

#[test]
fn a_piece_that_made_nothing_says_how_it_went() {
    let mut record = CreationRecord::default();
    assert_eq!(how_it_went(&record, 0), "its agent landed no file");
    let done = crate::slice_build::DONE.to_string();
    let outcomes = [
        ("slice_media_0_1", done.as_str()),
        ("slice_media_0_2", "failed: no model"),
        ("slice_media_10", "failed: other"),
    ];
    for (part, how) in outcomes {
        record.slice_done.insert(part.to_string(), how.to_string());
    }
    assert_eq!(how_it_went(&record, 0), "failed: no model");
}
