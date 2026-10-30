use serde_json::json;

use super::*;

#[test]
fn a_new_item_starts_at_its_kind_s_defaults_with_a_name_of_its_own() {
    // Live run 6's new sound effect had no title, showed its raw id, and
    // sat at its slider's least length, not its default.
    let schema = json!({"properties": {
        "title": {"type": "string"},
        "duration": {"type": "number", "default": 0.5, "minimum": 0.1},
        "trigger": {"type": "string", "enum": ["hop", "hit"]}
    }});
    let taken = vec!["Sound effect 1".to_owned(), "Hop".to_owned()];
    let fields = starting_fields("sound_effect", Some(&schema), &taken);
    assert_eq!(
        Value::Object(fields),
        json!({"duration": 0.5, "title": "Sound effect 2"})
    );
    // Named by `name` when it has no title; a default name is kept.
    let named = json!({"properties": {"name": {"type": "string", "default": "Untitled"}}});
    assert_eq!(
        Value::Object(starting_fields("track", Some(&named), &[])),
        json!({"name": "Untitled"})
    );
    let by_name = json!({"properties": {"name": {"type": "string"}}});
    assert_eq!(
        Value::Object(starting_fields("track", Some(&by_name), &[])),
        json!({"name": "Track 1"})
    );
    // Live run 8: `Level 1: Pondside Hop` takes `Level 1`; `Level 10`
    // takes nothing it isn't.
    let titled = json!({"properties": {"title": {"type": "string"}}});
    let taken = vec!["Level 1: Pondside Hop".to_owned(), "Level 10".to_owned()];
    assert_eq!(
        Value::Object(starting_fields("level", Some(&titled), &taken)),
        json!({"title": "Level 2"})
    );
    // Nothing that names it, or no schema: nothing made up.
    let unnamed = json!({"properties": {"size": {"type": "integer"}}});
    assert!(starting_fields("tile", Some(&unnamed), &[]).is_empty());
    assert!(starting_fields("tile", None, &[]).is_empty());
}
