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
    assert_eq!(tuned(fields, None), ["loop = true", "move_speed = 90"]);
}

#[test]
fn each_value_carries_its_unit_and_the_code_is_told_to_honour_it() {
    // Live run 8's coder used a hop height of 260 px as the jump's speed.
    let fields = json!({"hop_height": 260, "move_speed": 120, "lives": 3, "odd": 1});
    let schema = json!({"properties": {
        "hop_height": {"type": "number", "format": "unit:px"},
        "move_speed": {"type": "number", "format": "unit: px per second "},
        "lives": {"type": "integer", "format": "unit:"},
        "odd": {"type": "integer", "format": "slider"}
    }});
    assert_eq!(
        tuned(fields.as_object().unwrap(), Some(&schema)),
        [
            "hop_height = 260 px",
            "lives = 3",
            "move_speed = 120 px per second",
            "odd = 1"
        ]
    );
    assert!(VALUES.contains("a height in px is how high"), "{VALUES}");
}

#[test]
fn a_value_that_describes_a_file_is_never_made_to_control_it() {
    // Live run 11's coder played the track at `tempo / 128` speed and set
    // its loop end from the track's 16 s duration, which cut a 30.8 s file:
    // its review had asked for every value to drive something.
    for phrase in [
        "A value drives only what its name says",
        "never how it plays",
        "is left unread",
    ] {
        assert!(VALUES.contains(phrase), "says {phrase:?}: {VALUES}");
    }
}

#[test]
fn a_tile_sheet_is_told_with_its_index_of_each_named_tile() {
    // Live run 14's coder, told only the sheet's path and size, ordered
    // its tiles by where its map first used them.
    let fields = |value: Value| value.as_object().unwrap().clone();
    let pond = fields(json!({"tile_size": 16, "tile_names": ["grass-top", "dirt", "water"]}));
    assert_eq!(
        sheet_index(&pond, Some((48, 16))).unwrap(),
        "{\"columns\":3,\"rows\":1,\"tile_size\":\"16x16\",\"tiles\":[{\"name\":\"grass-top\",\
         \"x\":0,\"y\":0},{\"name\":\"dirt\",\"x\":16,\"y\":0},{\"name\":\"water\",\"x\":32,\
         \"y\":0}]}"
    );
    // A picture that isn't a whole grid holding every tile has none.
    for dims in [Some((4646, 468)), Some((32, 16)), None] {
        assert_eq!(sheet_index(&pond, dims), None, "{dims:?}");
    }
    assert_eq!(
        sheet_index(&fields(json!({"tile_size": 16})), Some((48, 16))),
        None
    );
    let unsized_ = fields(json!({"tile_names": ["a"]}));
    assert_eq!(sheet_index(&unsized_, Some((48, 16))), None);
    assert!(LANDED.contains("a tile sheet's tiles are where its index puts them"));
}

#[test]
fn a_tile_set_s_picture_is_told_by_its_name_and_place() {
    let names = ["grass-top".to_string(), String::new()];
    assert_eq!(tile_named(&names, 0), ", tile 0: grass-top");
    assert_eq!(tile_named(&names, 1), "");
    assert_eq!(tile_named(&names, 2), "");
}

#[test]
fn an_items_values_file_is_its_values_part_or_goes_under_data() {
    // Live run 7's coder was pointed at the item's record and read
    // `.polywright/items/character/frog-hero.yaml` at run time.
    assert_eq!(
        values_file(None, "character/frog-hero"),
        "data/character/frog-hero.json"
    );
    let mut item = ItemRecord::new(
        polywright_core::kind::KindId::new("character").unwrap(),
        polywright_core::ItemId("frog-hero".into()),
    );
    item.parts.push(polywright_core::item::PartRef::detect(
        polywright_context::bound::VALUES_SLOT,
        panel_spec::path::ProjectPath::new("game/frog.json").unwrap(),
        b"{}".to_vec(),
        &leviath_core::mime::MimeRegistry::builtin(),
    ));
    assert_eq!(
        values_file(Some(&item), "character/frog-hero"),
        "game/frog.json"
    );
}

#[test]
fn the_code_is_told_never_to_read_polywrights_folder_and_how_to_bind_values() {
    assert!(!VALUES.contains("item's record"), "{VALUES}");
    assert!(VALUES.contains("never reads PolyWright's own `.polywright/` folder"));
    assert!(VALUES.contains(polywright_context::bound::MARKER));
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
