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
    let fields = starting_fields("sound_effect", Some(&schema), &taken).unwrap();
    assert_eq!(
        Value::Object(fields),
        json!({"duration": 0.5, "title": "Sound effect 2"})
    );
    // Named by `name` when it has no title; a default name is kept.
    let named = json!({"properties": {"name": {"type": "string", "default": "Untitled"}}});
    assert_eq!(
        Value::Object(starting_fields("track", Some(&named), &[]).unwrap()),
        json!({"name": "Untitled"})
    );
    let by_name = json!({"properties": {"name": {"type": "string"}}});
    assert_eq!(
        Value::Object(starting_fields("track", Some(&by_name), &[]).unwrap()),
        json!({"name": "Track 1"})
    );
    // Live run 8: `Level 1: Pondside Hop` takes `Level 1`; `Level 10`
    // takes nothing it isn't.
    let titled = json!({"properties": {"title": {"type": "string"}}});
    let taken = vec!["Level 1: Pondside Hop".to_owned(), "Level 10".to_owned()];
    assert_eq!(
        Value::Object(starting_fields("level", Some(&titled), &taken).unwrap()),
        json!({"title": "Level 2"})
    );
    // Nothing that names it, or no schema: nothing made up.
    let unnamed = json!({"properties": {"size": {"type": "integer"}}});
    assert!(
        starting_fields("tile", Some(&unnamed), &[])
            .unwrap()
            .is_empty()
    );
    assert!(starting_fields("tile", None, &[]).unwrap().is_empty());
}

#[test]
fn a_new_item_fits_its_kind_s_own_rules_or_says_why_none_can() {
    // A name with a pattern takes the form that fits, and a field the
    // item must hold starts at a value that fits.
    let schema = json!({"required": ["name", "theme", "size"], "properties": {
        "name": {"type": "string", "pattern": "^[a-z][a-z0-9_-]{0,63}$"},
        "theme": {"enum": ["forest", "cave"]},
        "size": {"type": "integer", "minimum": 8}
    }});
    let taken = vec!["tile_set_1".to_owned()];
    assert_eq!(
        Value::Object(starting_fields("tile_set", Some(&schema), &taken).unwrap()),
        json!({"name": "tile_set_2", "theme": "forest", "size": 8})
    );
    // One nothing fits: why, for the button.
    let stuck = json!({"required": ["code"], "properties": {
        "code": {"type": "string", "minLength": 3}
    }});
    let why = starting_fields("tile_set", Some(&stuck), &[]).unwrap_err();
    assert!(
        why.starts_with("A tile set can't be made here: its \"code\" has no starting value"),
        "{why}"
    );
}

#[test]
fn an_item_linked_to_a_pick_gets_an_id_of_its_own_that_an_id_may_hold() {
    let taken =
        |keys: &[&str]| -> Vec<String> { keys.iter().map(|key| (*key).to_owned()).collect() };
    // Linked to nothing: the store names it.
    assert_eq!(linked_id("frame", &Links::default(), &[]), None);
    // What a picked item lacks is named after it and the link, the first
    // number free.
    let held = Links {
        from: Some(("system/physics".into(), "tuning".into())),
        to: vec![("system".into(), "system/other".into())],
        lacks: true,
    };
    assert_eq!(
        linked_id("tuning", &held, &[]).as_deref(),
        Some("physics-tuning")
    );
    let two = taken(&["tuning/physics-tuning", "tuning/physics-tuning-2"]);
    assert_eq!(
        linked_id("tuning", &held, &two).as_deref(),
        Some("physics-tuning-3")
    );
    // What points at a picked item is named after it and its own kind,
    // with only what an id may hold.
    let own = Links {
        to: vec![("beat".into(), "beat/act_1.end".into())],
        ..Links::default()
    };
    assert_eq!(
        linked_id("story.frame", &own, &[]).as_deref(),
        Some("act_1-end-story-frame")
    );
}
