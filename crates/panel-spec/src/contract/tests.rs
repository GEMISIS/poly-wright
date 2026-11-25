use serde_json::{Map, Value, json};

use super::image::{ImageSpec, check_size};
use super::sprite::{Facing, SpriteSpec, check_index, dimensions};
use super::tile_map::{MapSpec, TileMap, read};
use super::tile_sheet::{Shape, SheetSpec, check_picture};
use super::*;

fn map(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn a_contract_is_named_by_its_id_and_version() {
    let parsed = ContractRef::parse("tile_sheet@1").unwrap();
    assert_eq!(parsed.contract, Contract::TileSheet);
    assert_eq!(parsed.to_string(), "tile_sheet@1");
    assert_eq!(String::from(parsed), "tile_sheet@1");
    let back: ContractRef = serde_json::from_value(json!("tile_map@1")).unwrap();
    assert_eq!(back.contract, Contract::TileMap);
    for contract in ALL {
        assert_eq!(Contract::from_id(contract.id()), Some(contract));
        assert!(!contract.summary().is_empty());
        assert!(!contract.accepts().is_empty());
        assert!(
            crate::schema::check(&contract.spec_schema()).is_ok(),
            "{contract:?}"
        );
        if let Some(file) = contract.file_schema() {
            assert!(crate::schema::check(&file).is_ok(), "{contract:?}");
        }
    }
}

#[test]
fn a_bad_contract_name_says_what_to_write() {
    assert!(ContractRef::parse("tile_sheet").unwrap_err().contains("@1"));
    assert!(
        ContractRef::parse("sheet@1")
            .unwrap_err()
            .contains("tile_sheet")
    );
    assert!(
        ContractRef::parse("image@2")
            .unwrap_err()
            .contains("image@1")
    );
    assert!(serde_json::from_value::<ContractRef>(json!("nope@1")).is_err());
}

#[test]
fn only_the_json_contracts_are_written_whole() {
    assert!(Contract::TileMap.is_json());
    assert!(Contract::Values.is_json());
    assert!(!Contract::TileSheet.is_json());
    assert!(Contract::Image.file_schema().is_none());
}

#[test]
fn every_schema_is_listed_for_generating_readers() {
    let all = schemas();
    assert_eq!(all.as_object().unwrap().len(), ALL.len());
    assert_eq!(
        all["tile_sheet@1"]["required_by_kind"],
        json!(["tile_size"])
    );
    assert_eq!(
        all["tile_sheet@1"]["required_to_make"],
        json!(["tile_size", "tiles"])
    );
    assert!(all["tile_map@1"]["file"]["properties"]["grid"].is_object());
}

#[test]
fn a_spec_takes_each_parameter_from_the_last_layer_that_gives_it() {
    let kind = map(json!({"tile_size": 16, "columns": 4}));
    let item = map(json!({"tiles": [{"name": "grass", "shape": "fill"}], "columns": null}));
    let spec = resolve(Contract::TileSheet, &[&kind, &item], Need::Make).unwrap();
    assert_eq!(spec["tile_size"], 16);
    assert_eq!(spec["columns"], 4, "a null leaves the kind's value");
    assert_eq!(spec["alpha"], true, "the schema's default");
    let sheet = SheetSpec::of(&spec).unwrap();
    assert_eq!(sheet.size(), (16, 16));
}

#[test]
fn a_missing_parameter_is_an_error_with_its_fix() {
    let errors = resolve(Contract::TileSheet, &[&Map::new()], Need::Kind).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].pointer, "/tile_size");
    assert_eq!(errors[0].actual, "nothing");
    assert!(errors[0].fix.contains("tile_size"));
    let kind = map(json!({"tile_size": 16}));
    assert!(resolve(Contract::TileSheet, &[&kind], Need::Kind).is_ok());
    let errors = resolve(Contract::TileSheet, &[&kind], Need::Make).unwrap_err();
    assert_eq!(errors[0].pointer, "/tiles");
}

#[test]
fn a_wrong_parameter_says_where_what_and_what_was_there() {
    let kind = map(json!({"tile_size": "big", "colour": 3}));
    let errors = resolve(Contract::TileSheet, &[&kind], Need::Kind).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.pointer == "/tile_size" && e.actual.contains("big"))
    );
    assert!(
        errors
            .iter()
            .any(|e| e.pointer == "/colour" || e.expected.contains("colour"))
    );
    let text = lines(&errors);
    assert!(text.contains("expected"));
}

#[test]
fn tiles_and_states_are_named_once() {
    let kind = map(json!({"tile_size": 8, "tiles": [
        {"name": "a", "shape": "fill"}, {"name": "a", "shape": "subject"}]}));
    let errors = resolve(Contract::TileSheet, &[&kind], Need::Make).unwrap_err();
    assert_eq!(errors[0].pointer, "/tiles/1/name");
    let sprite = map(json!({"frame_size": "8x8", "states": [
        {"name": "idle", "frames": 2}, {"name": "idle", "frames": 3}]}));
    let errors = resolve(Contract::SpriteAnimation, &[&sprite], Need::Make).unwrap_err();
    assert_eq!(errors[0].pointer, "/states/1/name");
}

#[test]
fn an_error_reads_as_a_sentence() {
    let error = ContractError::new("/a", "a number", "\"x\"").fix("write one");
    assert_eq!(
        error.to_string(),
        "at /a: expected a number, found \"x\". write one"
    );
    let whole = ContractError::new("", "an object", "a list");
    assert_eq!(
        whole.to_string(),
        "at the whole: expected an object, found a list"
    );
    assert_eq!(whole.under("/doc").pointer, "/doc");
}

#[test]
fn an_error_names_the_spec_values_it_is_held_to_and_reads_without_them() {
    let short = ContractError::new("", "a sound of about 60 s", "one of 30.8 s")
        .fix("make it again at the spec's length")
        .held_by(&["seconds"]);
    assert_eq!(short.params, vec!["seconds".to_owned()]);
    // The words are the same: who sets the value is said by whoever knows
    // the kind and the item.
    assert_eq!(
        short.to_string(),
        "at the whole: expected a sound of about 60 s, found one of 30.8 s. make it again at \
         the spec's length"
    );
    let json = serde_json::to_value(&short).unwrap();
    assert_eq!(json["params"], json!(["seconds"]));
    assert_eq!(
        serde_json::from_value::<ContractError>(json).unwrap(),
        short
    );
    // One held to nothing in particular carries no list, and one written
    // before it had one reads.
    let plain = ContractError::new("/a", "a number", "a list");
    assert!(
        serde_json::to_value(&plain)
            .unwrap()
            .get("params")
            .is_none()
    );
    let old = json!({"pointer": "/a", "expected": "a number", "actual": "a list", "fix": ""});
    assert_eq!(serde_json::from_value::<ContractError>(old).unwrap(), plain);
}

#[test]
fn no_fix_a_file_is_told_offers_to_change_the_spec() {
    // A file's fix is what its maker does again: whether the spec's value
    // changes is the item's or the kind's, said by whoever knows them.
    // Every contract's file problems, each from a file that breaks it.
    let offers = [
        "change the spec",
        "to the spec",
        "set the spec",
        "spec's pieces",
        "or change",
    ];
    let index = json!({"frame_size": "8x8", "fps": 4,
        "states": [{"name": "run", "frames": [{"x": 0, "y": 0}]},
                   {"name": "idle", "frames": [{"x": 0, "y": 0}, {"x": 64, "y": 64}]}]});
    let tile_map = json!({"width": 3, "height": 2, "tileset": "t", "grid": [[null, "lava"]],
        "entities": [{"kind": "boss", "x": 9, "y": 0}]});
    let sprite = json!({"frame_size": "4x4", "states": [{"name": "idle", "frames": 1}]});
    let cases = [
        (
            Contract::Image,
            json!({"width": 4, "height": 4, "alpha": true}),
            picture_of(2, 2, false),
        ),
        (
            Contract::Image,
            json!({"width": 4, "height": 4, "pieces": [{"name": "a", "look": "x"}]}),
            FileFacts::Pieces(vec!["b".into()]),
        ),
        (
            Contract::Image,
            json!({"width": 4, "height": 4}),
            FileFacts::Pieces(vec!["b".into()]),
        ),
        (
            Contract::TileSheet,
            json!({"tile_size": 4, "tiles": [{"name": "a", "shape": "fill"}, {"name": "b", "shape": "fill"}]}),
            picture_of(1, 1, true),
        ),
        (
            Contract::SpriteAnimation,
            sprite.clone(),
            picture_of(1, 1, true),
        ),
        (Contract::SpriteAnimation, sprite, FileFacts::Json(index)),
        (
            Contract::TileMap,
            json!({"width": 2, "height": 1, "tileset": "t", "entities": [{"name": "start"}]}),
            FileFacts::Json(tile_map.clone()),
        ),
        (
            Contract::TileMap,
            json!({"width": 2, "height": 1, "tileset": "t"}),
            FileFacts::Json(tile_map),
        ),
        (Contract::Values, json!({}), FileFacts::Json(json!([1]))),
        (
            Contract::Data,
            json!({"schema": {"type": "object"}}),
            FileFacts::Json(json!(1)),
        ),
        (
            Contract::Audio,
            json!({"seconds": 10, "loop": true}),
            sound_of(20.0),
        ),
        (Contract::Audio, json!({}), picture_of(1, 1, true)),
        (
            Contract::Video,
            json!({"width": 4, "height": 4, "seconds": 10}),
            clip_of(2, 2, 20.0),
        ),
        (Contract::Model3d, json!({}), picture_of(1, 1, true)),
        (Contract::Text, json!({}), picture_of(1, 1, true)),
        (Contract::Code, json!({}), picture_of(1, 1, true)),
    ];
    let linked = Linked {
        tiles: Some(vec!["grass".into()]),
        fields: Some(json!({"type": "object", "properties": {}})),
        sheet: Some((8, 8)),
    };
    let mut all = vec![media::not_a_loop()];
    for (contract, spec, facts) in cases {
        let spec = resolve(contract, &[&map(spec)], Need::Make).unwrap();
        let errors = check(ContractRef::current(contract), &spec, &facts, &linked);
        assert!(!errors.is_empty(), "{contract:?} {facts:?}");
        all.extend(errors);
    }
    for error in &all {
        for offer in offers {
            assert!(!error.fix.contains(offer), "{error}");
        }
    }
    assert_eq!(all[0].fix, "make it again as a seamless loop");
    assert_eq!(all[0].params, ["loop"]);
    let found = |expected: &str| {
        all.iter()
            .find(|error| error.expected == expected)
            .unwrap_or_else(|| panic!("{expected}: {all:?}"))
    };
    // The picture set's extra file is removed; its pieces are the spec's.
    let extra = found("only the pieces the spec names (a)");
    assert_eq!(extra.fix, "remove the file of \"b\"");
    for error in [extra, found("a picture of the piece \"a\"")] {
        assert_eq!(error.params, ["pieces"], "{error}");
    }
    // An entity of a kind the spec doesn't name is changed to one it
    // names; with none named, it is removed.
    let named = found("one of start");
    assert_eq!(named.fix, "use an entity kind the map's spec names");
    assert_eq!(named.params, ["entities"]);
    let none = found("no entities: the spec names none");
    assert_eq!(
        none.fix,
        "remove the entity: the map's spec names none to place"
    );
    assert_eq!(none.params, ["entities"]);
}

#[test]
fn a_sheet_s_size_and_a_state_s_frames_name_the_values_they_are_held_to() {
    let tiles = map(
        json!({"tile_size": 4, "tiles": [{"name": "a", "shape": "fill"}, {"name": "b", "shape": "fill"}]}),
    );
    let tiles = resolve(Contract::TileSheet, &[&tiles], Need::Make).unwrap();
    let sheet = check(
        ContractRef::current(Contract::TileSheet),
        &tiles,
        &picture_of(1, 1, true),
        &Linked::default(),
    );
    assert_eq!(sheet[0].params, ["tile_size", "tiles"]);
    let sprite = SpriteSpec::of(&json!({"frame_size": "4x4", "fps": 4,
        "states": [{"name": "idle", "frames": 2}]}))
    .unwrap();
    let sized = super::sprite::check_sheet((1, 1), &sprite);
    assert_eq!(sized[0].params, ["frame_size", "states"]);
    let index = json!({"frame_size": "4x4", "fps": 4,
        "states": [{"name": "idle", "frames": [{"x": 0, "y": 0}]}]});
    let short = check_index(&index, &sprite, None);
    assert_eq!(short[0].pointer, "/states/0/frames");
    assert_eq!(short[0].params, ["states"]);
}

#[test]
fn a_length_has_other_names_a_field_might_give_it() {
    for contract in [Contract::Audio, Contract::Video] {
        assert_eq!(contract.other_names("seconds"), ["length", "duration"]);
    }
    assert_eq!(Contract::Audio.other_names("loop"), ["looping", "loops"]);
    assert!(Contract::Video.other_names("loop").is_empty());
    assert!(Contract::Image.other_names("width").is_empty());
}

#[test]
fn a_spec_and_its_context_are_described_from_its_values() {
    let spec = json!({"width": 64, "alpha": true, "name": "x"});
    assert_eq!(describe(&spec), "alpha true, name x, width 64");
    let context = context(ContractRef::current(Contract::Image), "icon", &spec);
    assert_eq!(context["contract"], "image@1");
    assert_eq!(context["slot"], "icon");
    assert!(context["file_schema"].is_null());
}

#[test]
fn an_image_is_exactly_its_spec_size() {
    let spec = resolve(
        Contract::Image,
        &[&map(json!({"width": 64, "height": 32}))],
        Need::Make,
    )
    .unwrap();
    let image = ImageSpec::of(&spec).unwrap();
    assert_eq!(image.size(), (64, 32));
    assert!(!image.alpha);
    assert!(check_size((64, 32), image.size()).is_empty());
    let errors = check_size((4646, 468), image.size());
    assert_eq!(errors[0].actual, "4646x468 pixels");
    assert!(ImageSpec::of(&json!({"width": "x"})).is_none());
}

/// Run 14's tile set, as its spec says it.
fn pond() -> SheetSpec {
    let names = [
        "grass-top",
        "dirt",
        "stone",
        "wood-platform",
        "water-top",
        "water",
        "leaf",
        "flower",
    ];
    let tiles: Vec<Value> = names
        .iter()
        .map(
            |name| json!({"name": name, "shape": if *name == "leaf" { "subject" } else { "fill" }}),
        )
        .collect();
    let spec = resolve(
        Contract::TileSheet,
        &[&map(json!({"tile_size": 16, "tiles": tiles}))],
        Need::Make,
    )
    .unwrap();
    SheetSpec::of(&spec).unwrap()
}

#[test]
fn a_tile_sheet_is_exactly_its_grid_row_by_row() {
    let sheet = pond();
    assert_eq!(sheet.across(), 8);
    assert_eq!(sheet.down(), 1);
    assert_eq!(sheet.size(), (128, 16));
    assert_eq!(sheet.cell(3), (48, 0));
    assert_eq!(sheet.place("water"), Some(5));
    assert_eq!(sheet.tiles[6].shape, Shape::Subject);
    assert_eq!(Shape::Fill.word(), "fill");
    assert_eq!(sheet.names()[0], "grass-top");
    assert!(check_picture((128, 16), &sheet).is_empty());
    let errors = check_picture((4646, 468), &sheet);
    assert!(errors[0].expected.contains("128x16"));
    let narrow = SheetSpec {
        columns: 3,
        ..sheet
    };
    assert_eq!(narrow.size(), (48, 48));
    assert_eq!(narrow.cell(4), (16, 16));
    assert!(SheetSpec::of(&json!({"tile_size": 0})).is_none());
}

fn hero() -> SpriteSpec {
    let spec = resolve(
        Contract::SpriteAnimation,
        &[&map(json!({"frame_size": "32x32", "states": [{"name": "idle", "frames": 4}, {"name": "hop", "frames": 2}]}))],
        Need::Make,
    )
    .unwrap();
    SpriteSpec::of(&spec).unwrap()
}

#[test]
fn a_sprite_sheet_is_a_row_per_state() {
    let sprite = hero();
    assert_eq!(sprite.facing, Facing::Right);
    assert_eq!(sprite.fps, 8);
    assert_eq!(sprite.frame(), Some((32, 32)));
    assert_eq!(sprite.sheet_size(), Some((128, 64)));
    assert_eq!(dimensions("4x"), None);
    assert!(SpriteSpec::of(&json!({"frame_size": "big", "states": []})).is_none());
}

fn index(states: Value) -> Value {
    json!({"frame_size": "32x32", "fps": 8, "storage": "sheet", "sheet": "s.png", "states": states})
}

fn cells(row: u32, count: u32) -> Value {
    (0..count)
        .map(|n| json!({"x": n * 32, "y": row * 32}))
        .collect()
}

#[test]
fn a_sprite_index_holds_its_spec_states_inside_the_sheet() {
    let sprite = hero();
    let good = index(
        json!([{"name": "idle", "frames": cells(0, 4)}, {"name": "hop", "frames": cells(1, 2)}]),
    );
    assert!(check_index(&good, &sprite, Some((128, 64))).is_empty());
    let wrong = index(
        json!([{"name": "idle", "frames": cells(0, 3)}, {"name": "walk", "frames": cells(2, 2)}]),
    );
    let errors = check_index(&wrong, &sprite, Some((128, 64)));
    assert!(errors.iter().any(|e| e.pointer == "/states"));
    assert!(errors.iter().any(|e| e.pointer == "/states/0/frames"));
    assert!(errors.iter().any(|e| e.pointer == "/states/1/frames/0"));
    let small = json!({"frame_size": "16x16", "fps": 8, "states": [{"name": "idle", "frames": cells(0, 4)}, {"name": "hop", "frames": [{"file": "a.png"}, {"file": "b.png"}]}]});
    let errors = check_index(&small, &sprite, None);
    assert!(errors.iter().any(|e| e.pointer == "/frame_size"));
    let broken = check_index(&json!({"states": 3}), &sprite, None);
    assert!(!broken.is_empty());
}

fn level_spec() -> MapSpec {
    let spec = resolve(
        Contract::TileMap,
        &[&map(
            json!({"width": 3, "height": 2, "tileset": "tileset", "entities": [{"name": "start"}]}),
        )],
        Need::Make,
    )
    .unwrap();
    MapSpec::of(&spec).unwrap()
}

fn tiles() -> Vec<String> {
    vec!["grass".to_owned(), "flower".to_owned()]
}

#[test]
fn a_tile_map_reads_as_one_shape() {
    let spec = level_spec();
    let doc = json!({"width": 3, "height": 2, "tileset": "meadow",
        "grid": [[null, null, "flower"], ["grass", "grass", "grass"]],
        "entities": [{"kind": "start", "x": 0, "y": 0, "props": {"lives": 3}}]});
    let map = read(&doc, &spec, Some(&tiles())).unwrap();
    assert_eq!(map.cell(0, 2), Some("flower"));
    assert_eq!(map.cell(0, 0), None);
    assert_eq!(map.cell(9, 9), None);
    assert_eq!(map.entities[0].props["lives"], 3);
    assert!(
        read(&doc, &spec, None).is_ok(),
        "with no linked set the names go unchecked"
    );
}

#[test]
fn an_empty_map_is_its_spec_size() {
    let spec = level_spec();
    let empty = spec.empty("meadow");
    let map = read(&empty, &spec, Some(&tiles())).unwrap();
    assert_eq!(map.grid.len(), 2);
    assert!(map.grid.iter().flatten().all(Option::is_none));
    assert!(map.entities.is_empty());
}

#[test]
fn a_map_that_breaks_the_contract_says_each_problem() {
    let spec = level_spec();
    let doc = json!({"width": 4, "height": 2, "tileset": "meadow",
        "grid": [[null, "lava", null], ["grass"]],
        "entities": [{"kind": "goal", "x": 9, "y": 0}]});
    let errors = read(&doc, &spec, Some(&tiles())).unwrap_err();
    let at: Vec<&str> = errors.iter().map(|e| e.pointer.as_str()).collect();
    assert!(at.contains(&""), "{at:?}");
    assert!(at.contains(&"/grid/0"));
    assert!(at.contains(&"/grid/0/1"));
    assert!(at.contains(&"/grid/1"));
    assert!(at.contains(&"/entities/0/kind"));
    assert!(at.contains(&"/entities/0"));
    let short = json!({"width": 3, "height": 2, "tileset": "m", "grid": [[null, null, null]], "entities": []});
    let errors = read(&short, &spec, None).unwrap_err();
    assert_eq!(errors[0].pointer, "/grid");
    let bare = MapSpec {
        entities: Vec::new(),
        ..spec.clone()
    };
    let placed = json!({"width": 3, "height": 2, "tileset": "m", "grid": [[null, null, null], [null, null, null]],
        "entities": [{"kind": "start", "x": 0, "y": 0}]});
    let errors = read(&placed, &bare, None).unwrap_err();
    assert!(errors[0].expected.contains("names none"));
}

#[test]
fn an_old_shaped_map_is_invalid_never_reinterpreted() {
    // Live run 14's map: its own tile size and entities as members.
    let doc = json!({"width": 3, "height": 2, "tile_size": 16, "tileset": "pond-meadow",
        "grid": [[null, null, null], [null, null, null]], "spawn": {"x": 1, "y": 0}});
    let errors = read(&doc, &level_spec(), None).unwrap_err();
    assert!(errors.iter().any(|e| e.pointer.is_empty()
        || e.pointer == "/tile_size"
        || e.expected.contains("entities")));
    assert!(read(&json!([[1]]), &level_spec(), None).is_err());
}

#[test]
fn a_values_file_holds_only_its_fields_as_they_take_them() {
    let fields = json!({"type": "object", "properties": {"speed": {"type": "number"}}});
    assert!(values::check(&json!({"speed": 3}), Some(&fields)).is_empty());
    let errors = values::check(&json!({"speed": "fast", "colour": 1}), Some(&fields));
    assert!(errors.iter().any(|e| e.pointer == "/speed"));
    assert!(errors.iter().any(|e| e.pointer == "/colour"));
    assert!(!values::check(&json!([1]), Some(&fields)).is_empty());
    assert!(values::check(&json!({"any": 1}), None).is_empty());
}

#[test]
fn a_problem_reads_as_a_line_and_only_its_kind_links_a_map() {
    let plain = ContractError::new("/x", "a number", "a string");
    assert_eq!(
        plain.to_string(),
        "at /x: expected a number, found a string"
    );
    let fixed = plain.clone().fix("write a number");
    assert_eq!(
        fixed.to_string(),
        "at /x: expected a number, found a string. write a number"
    );
    let missing = schema::FieldError {
        pointer: "/gone".to_owned(),
        message: "it is needed".to_owned(),
    };
    let errors = from_schema(vec![missing], &json!({}));
    assert_eq!(errors[0].actual, "nothing");
    assert_eq!(Contract::TileMap.kind_only(), ["tileset"]);
    assert!(Contract::Image.kind_only().is_empty());
    assert_eq!(Contract::TileMap.links(), ["tileset"]);
    assert!(Contract::Data.links().is_empty());
}

#[test]
fn every_edge_of_a_spec_and_its_file_is_read_one_way() {
    assert_eq!(dimensions("0x4"), None);
    let mut sprite = hero();
    assert_eq!(sprite.sheet_size(), Some((128, 64)));
    sprite.frame_size = "big".to_owned();
    assert_eq!(sprite.sheet_size(), None);
    let none = SpriteSpec {
        states: Vec::new(),
        ..hero()
    };
    assert_eq!(none.sheet_size(), None);
    // With no sheet to hold its frames to, only the index is checked.
    let good = index(
        json!([{"name": "idle", "frames": cells(0, 4)}, {"name": "hop", "frames": cells(1, 2)}]),
    );
    assert!(check_index(&good, &hero(), None).is_empty());
    // A frame kept as a file has no place in the sheet to check.
    let files = index(json!([{"name": "idle", "frames": cells(0, 4)},
        {"name": "hop", "frames": [{"file": "a.png"}, {"file": "b.png"}]}]));
    assert!(check_index(&files, &hero(), Some((128, 64))).is_empty());
    // A map whose numbers no cell can hold, and a cell past its row.
    let spec = level_spec();
    let far = json!({"width": 3, "height": 2, "tileset": "m",
        "grid": [[null, null, null], [null, null, null]],
        "entities": [{"kind": "start", "x": 5_000_000_000_u64, "y": 0}]});
    assert_eq!(
        read(&far, &spec, None).unwrap_err()[0].expected,
        "a tile map"
    );
    let doc = json!({"width": 3, "height": 2, "tileset": "m",
        "grid": [[null, null, "flower"], [null, null, null]], "entities": []});
    let map = read(&doc, &spec, None).unwrap();
    assert_eq!(map.cell(0, 2), Some("flower"));
    assert_eq!(map.cell(0, 7), None);
    assert_eq!(Shape::Subject.word(), "subject");
}

#[test]
fn a_data_part_holds_to_the_schema_its_kind_gives() {
    assert_eq!(Contract::Data.kind_only(), ["schema"]);
    assert_eq!(Contract::TileMap.kind_only(), ["tileset"]);
    assert!(Contract::Image.kind_only().is_empty());
    let good = map(json!({"schema": {"type": "object", "required": ["beats"]}}));
    assert!(resolve(Contract::Data, &[&good], Need::Kind).is_ok());
    let bad = map(json!({"schema": {"type": "object", "colour": 3}}));
    let errors = resolve(Contract::Data, &[&bad], Need::Kind).unwrap_err();
    assert!(errors[0].pointer.starts_with("/schema"), "{errors:?}");
    assert_eq!(errors[0].expected, "a JSON Schema PolyWright checks");
    assert!(errors[0].fix.contains("keywords"));
    let none = resolve(Contract::Data, &[&Map::new()], Need::Kind).unwrap_err();
    assert_eq!(none[0].pointer, "/schema");
}

/// A resolved spec of `contract` from `layers`, for `check`.
fn spec_of(contract: Contract, layers: Value) -> Value {
    resolve(contract, &[&map(layers)], Need::Make).unwrap()
}

/// `check` of `contract`'s file `facts` held to `spec`, with nothing
/// linked.
fn checked(contract: Contract, spec: &Value, facts: &FileFacts) -> Vec<ContractError> {
    check(
        ContractRef::current(contract),
        spec,
        facts,
        &Linked::default(),
    )
}

fn picture_of(width: u32, height: u32, alpha: bool) -> FileFacts {
    FileFacts::Image {
        width,
        height,
        alpha,
    }
}

/// One case of a contract's table: its facts, and the one error expected,
/// `None` for a file that holds.
type Case = (&'static str, FileFacts, Option<ContractError>);

/// Every case of `table`, each the one error (or none) it says, from
/// `check` of `contract` held to `spec`.
fn table(contract: Contract, spec: &Value, table: Vec<Case>) {
    for (name, facts, want) in table {
        let errors = checked(contract, spec, &facts);
        match want {
            None => assert!(errors.is_empty(), "{name}: {errors:?}"),
            Some(error) => assert_eq!(errors, vec![error], "{name}"),
        }
    }
}

const WRONG_KIND: &str = "hand the part a file of a type its contract takes";

#[test]
fn an_image_is_checked_by_its_size_and_transparency() {
    let spec = spec_of(
        Contract::Image,
        json!({"width": 64, "height": 32, "alpha": true}),
    );
    table(
        Contract::Image,
        &spec,
        vec![
            (
                "the spec's size, transparent",
                picture_of(64, 32, true),
                None,
            ),
            (
                "another size",
                picture_of(4646, 468, true),
                Some(
                    ContractError::new("", "a picture of exactly 64x32 pixels", "4646x468 pixels")
                        .fix("make it again at the spec's size")
                        .held_by(&["width", "height"]),
                ),
            ),
            (
                "no alpha channel",
                picture_of(64, 32, false),
                Some(
                    ContractError::new(
                        "",
                        "a picture with a transparent background (an alpha channel)",
                        "one without an alpha channel",
                    )
                    .fix("make it again on a transparent background, kept as a PNG")
                    .held_by(&["alpha"]),
                ),
            ),
            (
                "not a picture",
                FileFacts::Json(json!({})),
                Some(
                    ContractError::new("", "a file image@1 takes (image/*)", "JSON: an object {}")
                        .fix(WRONG_KIND),
                ),
            ),
        ],
    );
    let opaque = spec_of(Contract::Image, json!({"width": 8, "height": 8}));
    assert!(checked(Contract::Image, &opaque, &picture_of(8, 8, false)).is_empty());
}

#[test]
fn a_tile_sheet_picture_is_checked_against_its_grid() {
    let spec = spec_of(
        Contract::TileSheet,
        json!({"tile_size": 16, "tiles": [{"name": "grass", "shape": "fill"}, {"name": "leaf", "shape": "subject"}]}),
    );
    table(
        Contract::TileSheet,
        &spec,
        vec![
            ("the grid", picture_of(32, 16, true), None),
            (
                "a strip a model drew",
                picture_of(4646, 468, false),
                Some(
                    ContractError::new(
                        "",
                        "a sheet of exactly 32x16 pixels: 2 tiles of 16px, 2 to a row",
                        "4646x468 pixels",
                    )
                    .fix("remake the tile set: each tile is drawn alone and packed into the grid")
                    .held_by(&["tile_size", "tiles"]),
                ),
            ),
            (
                "a sound",
                FileFacts::Audio {
                    seconds: 2.0,
                    channels: 1,
                    sample_rate: 8000,
                },
                Some(
                    ContractError::new(
                        "",
                        "a file tile_sheet@1 takes (image/*)",
                        "a 2.0 s sound, 1 channels at 8000 Hz",
                    )
                    .fix(WRONG_KIND),
                ),
            ),
        ],
    );
}

#[test]
fn a_sprite_s_index_and_sheet_are_checked_against_its_states() {
    let spec = spec_of(
        Contract::SpriteAnimation,
        json!({"frame_size": "32x32", "states": [{"name": "idle", "frames": 4}, {"name": "hop", "frames": 2}]}),
    );
    let good = index(
        json!([{"name": "idle", "frames": cells(0, 4)}, {"name": "hop", "frames": cells(1, 2)}]),
    );
    let short = index(
        json!([{"name": "idle", "frames": cells(0, 4)}, {"name": "hop", "frames": cells(1, 1)}]),
    );
    table(
        Contract::SpriteAnimation,
        &spec,
        vec![
            ("the index", FileFacts::Json(good.clone()), None),
            ("the sheet", picture_of(128, 64, true), None),
            (
                "a state short of its frames",
                FileFacts::Json(short),
                Some(
                    ContractError::new("/states/1/frames", "2 frames", "1 frames")
                        .held_by(&["states"]),
                ),
            ),
            (
                "a sheet of another size",
                picture_of(128, 32, true),
                Some(
                    ContractError::new(
                        "",
                        "a sheet of exactly 128x64 pixels: 2 states of 4 frames, each 32x32",
                        "128x32 pixels",
                    )
                    .fix("make the sprite again: a row per state, its frames left to right")
                    .held_by(&["frame_size", "states"]),
                ),
            ),
            (
                "a clip",
                FileFacts::Video {
                    width: 1,
                    height: 1,
                    seconds: 1.0,
                },
                Some(
                    ContractError::new(
                        "",
                        "a file sprite_animation@1 takes (image/*, application/json)",
                        "a 1x1 clip of 1.0 s",
                    )
                    .fix(WRONG_KIND),
                ),
            ),
        ],
    );
    // The sheet's measured size, linked, holds every frame inside it.
    let linked = Linked {
        sheet: Some((64, 64)),
        ..Linked::default()
    };
    let contract = ContractRef::current(Contract::SpriteAnimation);
    let errors = check(contract, &spec, &FileFacts::Json(good), &linked);
    assert_eq!(errors[0].pointer, "/states/0/frames/2");
}

#[test]
fn a_tile_map_is_checked_with_its_linked_tiles() {
    let spec = spec_of(
        Contract::TileMap,
        json!({"width": 3, "height": 2, "tileset": "tileset", "entities": [{"name": "start"}]}),
    );
    let good = json!({"width": 3, "height": 2, "tileset": "meadow",
        "grid": [[null, null, "flower"], ["grass", "grass", "grass"]],
        "entities": [{"kind": "start", "x": 0, "y": 0}]});
    let wrong = json!({"width": 3, "height": 2, "tileset": "meadow",
        "grid": [[null, null, "lava"], ["grass", "grass", "grass"]], "entities": []});
    let linked = Linked {
        tiles: Some(tiles()),
        ..Linked::default()
    };
    let contract = ContractRef::current(Contract::TileMap);
    assert!(check(contract, &spec, &FileFacts::Json(good.clone()), &linked).is_empty());
    assert_eq!(
        check(contract, &spec, &FileFacts::Json(wrong.clone()), &linked),
        vec![
            ContractError::new(
                "/grid/0/2",
                "null or one of the tile set's tiles (grass, flower)",
                "\"lava\""
            )
            .fix("name a tile of the linked tile set, or null for an empty cell")
        ]
    );
    table(
        Contract::TileMap,
        &spec,
        vec![
            ("the map, no set linked", FileFacts::Json(wrong), None),
            (
                "a picture",
                picture_of(3, 2, false),
                Some(
                    ContractError::new(
                        "",
                        "a file tile_map@1 takes (application/json)",
                        "a 3x2 picture without an alpha channel",
                    )
                    .fix(WRONG_KIND),
                ),
            ),
            (
                "the wrong size",
                FileFacts::Json(json!({"width": 3, "height": 2, "tileset": "m",
                    "grid": [[null, null, null]], "entities": []})),
                Some(
                    ContractError::new("/grid", "2 rows", "1 rows")
                        .fix("start it again at the spec's size")
                        .held_by(&["height"]),
                ),
            ),
        ],
    );
    // The typed reader is the same check, then the map.
    let read = TileMap::read(&good, &spec, &linked).unwrap();
    assert_eq!(read.cell(0, 2), Some("flower"));
    let errors = TileMap::read(&json!([1]), &spec, &linked).unwrap_err();
    assert_eq!(errors[0].pointer, "");
}

#[test]
fn a_values_file_is_checked_with_its_kind_s_fields() {
    let spec = spec_of(Contract::Values, json!({}));
    let fields = json!({"type": "object", "properties": {"speed": {"type": "number"}}});
    let linked = Linked {
        fields: Some(fields),
        ..Linked::default()
    };
    let contract = ContractRef::current(Contract::Values);
    assert!(
        check(
            contract,
            &spec,
            &FileFacts::Json(json!({"speed": 3})),
            &linked
        )
        .is_empty()
    );
    assert_eq!(
        check(
            contract,
            &spec,
            &FileFacts::Json(json!({"colour": 1})),
            &linked
        ),
        vec![
            ContractError::new("/colour", "one of the fields speed", "\"colour\"")
                .fix("keep only the item's fields in its values file")
        ]
    );
    table(
        Contract::Values,
        &spec,
        vec![
            (
                "any members, no fields linked",
                FileFacts::Json(json!({"any": 1})),
                None,
            ),
            (
                "a list",
                FileFacts::Json(json!([1])),
                Some(
                    ContractError::new("", "a JSON object of the item's fields", "an array [1]")
                        .fix("write the values as one object, a member per field"),
                ),
            ),
            (
                "a picture",
                picture_of(1, 1, true),
                Some(
                    ContractError::new(
                        "",
                        "a file values@1 takes (application/json)",
                        "a 1x1 picture with an alpha channel",
                    )
                    .fix(WRONG_KIND),
                ),
            ),
        ],
    );
}

#[test]
fn a_data_part_is_checked_by_its_spec_s_schema() {
    let spec = spec_of(
        Contract::Data,
        json!({"schema": {"type": "object", "required": ["beats"]}}),
    );
    table(
        Contract::Data,
        &spec,
        vec![
            (
                "the schema's shape",
                FileFacts::Json(json!({"beats": 4})),
                None,
            ),
            (
                "a member missing",
                FileFacts::Json(json!({})),
                Some(ContractError::new(
                    "",
                    "it needs the property \"beats\"",
                    "an object {}",
                )),
            ),
            (
                "text",
                FileFacts::Other {
                    mime: "text/plain".to_owned(),
                },
                Some(
                    ContractError::new(
                        "",
                        "a file data@1 takes (application/json)",
                        "a file of text/plain",
                    )
                    .fix(WRONG_KIND),
                ),
            ),
        ],
    );
}

fn sound_of(seconds: f64) -> FileFacts {
    FileFacts::Audio {
        seconds,
        channels: 2,
        sample_rate: 44_100,
    }
}

#[test]
fn a_sound_is_checked_by_its_length_within_the_tolerance() {
    let spec = spec_of(Contract::Audio, json!({"seconds": 60, "loop": true}));
    table(
        Contract::Audio,
        &spec,
        vec![
            ("the length", sound_of(60.0), None),
            ("a little over", sound_of(60.4), None),
            ("a little under", sound_of(59.6), None),
            ("the edge of the band", sound_of(66.0), None),
            (
                "a seventh over",
                sound_of(67.0),
                Some(
                    ContractError::new(
                        "",
                        "a sound of about 60 s (within 10%, 54.0-66.0\u{a0}s)",
                        "one of 67.0 s",
                    )
                    .fix("make it again at the spec's length")
                    .held_by(&["seconds"])
                    .off(Off::Over),
                ),
            ),
            (
                "a third under",
                sound_of(40.0),
                Some(
                    ContractError::new(
                        "",
                        "a sound of about 60 s (within 10%, 54.0-66.0\u{a0}s)",
                        "one of 40.0 s",
                    )
                    .fix("make it again at the spec's length")
                    .held_by(&["seconds"])
                    .off(Off::Under),
                ),
            ),
            (
                "a picture",
                picture_of(1, 1, true),
                Some(
                    ContractError::new(
                        "",
                        "a file audio@1 takes (audio/*)",
                        "a 1x1 picture with an alpha channel",
                    )
                    .fix(WRONG_KIND),
                ),
            ),
        ],
    );
    let any = spec_of(Contract::Audio, json!({}));
    assert!(checked(Contract::Audio, &any, &sound_of(1234.5)).is_empty());
    let audio = media::AudioSpec::of(&spec).unwrap();
    assert!(audio.looping);
    assert_eq!(audio.seconds, Some(60.0));
    let not = media::not_a_loop();
    assert_eq!(not.pointer, "");
    assert!(not.expected.contains("loops seamlessly"));
    assert!(not.fix.contains("loop"));
}

fn clip_of(width: u32, height: u32, seconds: f64) -> FileFacts {
    FileFacts::Video {
        width,
        height,
        seconds,
    }
}

#[test]
fn a_clip_is_checked_by_its_size_and_length() {
    let spec = spec_of(
        Contract::Video,
        json!({"width": 640, "height": 480, "seconds": 10}),
    );
    table(
        Contract::Video,
        &spec,
        vec![
            ("the size and length", clip_of(640, 480, 10.2), None),
            (
                "another size",
                clip_of(1280, 720, 10.0),
                Some(
                    ContractError::new("", "a clip of exactly 640x480 pixels", "1280x720 pixels")
                        .fix("make it again at the spec's size")
                        .held_by(&["width", "height"]),
                ),
            ),
            (
                "too long",
                clip_of(640, 480, 12.0),
                Some(
                    ContractError::new(
                        "",
                        "a clip of about 10 s (within 10%, 9.0-11.0\u{a0}s)",
                        "one of 12.0 s",
                    )
                    .fix("make it again at the spec's length")
                    .held_by(&["seconds"])
                    .off(Off::Over),
                ),
            ),
            (
                "a sound",
                sound_of(10.0),
                Some(
                    ContractError::new(
                        "",
                        "a file video@1 takes (video/*)",
                        "a 10.0 s sound, 2 channels at 44100 Hz",
                    )
                    .fix(WRONG_KIND),
                ),
            ),
        ],
    );
    let any_length = spec_of(Contract::Video, json!({"width": 8, "height": 8}));
    assert!(checked(Contract::Video, &any_length, &clip_of(8, 8, 99.0)).is_empty());
    assert_eq!(media::VideoSpec::of(&any_length).unwrap().size(), (8, 8));
}

#[test]
fn a_model_text_or_code_file_is_checked_by_its_type_alone() {
    let other = |mime: &str| FileFacts::Other {
        mime: mime.to_owned(),
    };
    let spec = spec_of(Contract::Model3d, json!({}));
    table(
        Contract::Model3d,
        &spec,
        vec![
            ("a model", other("model/gltf-binary"), None),
            (
                "a picture",
                picture_of(1, 1, true),
                Some(
                    ContractError::new(
                        "",
                        "a file model3d@1 takes (model/*)",
                        "a 1x1 picture with an alpha channel",
                    )
                    .fix(WRONG_KIND),
                ),
            ),
        ],
    );
    let spec = spec_of(Contract::Text, json!({}));
    table(
        Contract::Text,
        &spec,
        vec![
            ("text", other("text/markdown"), None),
            (
                "JSON",
                FileFacts::Json(json!(1)),
                Some(
                    ContractError::new("", "a file text@1 takes (text/*)", "JSON: a number 1")
                        .fix(WRONG_KIND),
                ),
            ),
            (
                "no family",
                other("octet"),
                Some(
                    ContractError::new("", "a file text@1 takes (text/*)", "a file of octet")
                        .fix(WRONG_KIND),
                ),
            ),
        ],
    );
    let spec = spec_of(Contract::Code, json!({}));
    table(
        Contract::Code,
        &spec,
        vec![
            ("source", other("text/x-rust"), None),
            ("JSON source", FileFacts::Json(json!({})), None),
            (
                "a sound",
                sound_of(1.0),
                Some(
                    ContractError::new(
                        "",
                        "a file code@1 takes (text/*, application/*)",
                        "a 1.0 s sound, 2 channels at 44100 Hz",
                    )
                    .fix(WRONG_KIND),
                ),
            ),
        ],
    );
}

#[test]
fn a_spec_that_does_not_read_as_its_contract_s_is_the_one_problem() {
    let bare = json!({});
    let fix =
        "resolve the part's spec first: the contract's defaults, the kind's values, the item's";
    let cases = [
        (Contract::Image, picture_of(1, 1, true), "a image@1 spec"),
        (
            Contract::TileSheet,
            picture_of(1, 1, true),
            "a tile_sheet@1 spec",
        ),
        (
            Contract::SpriteAnimation,
            FileFacts::Json(json!({})),
            "a sprite_animation@1 spec",
        ),
        (
            Contract::TileMap,
            FileFacts::Json(json!({})),
            "a tile_map@1 spec",
        ),
        (Contract::Video, clip_of(1, 1, 1.0), "a video@1 spec"),
    ];
    for (contract, facts, expected) in cases {
        assert_eq!(
            checked(contract, &bare, &facts),
            vec![ContractError::new("", expected, "one it can't read").fix(fix)],
            "{contract:?}"
        );
    }
    // A sound's spec has nothing it must give.
    assert!(checked(Contract::Audio, &bare, &sound_of(1.0)).is_empty());
    // A spec that is no object at all reads as none.
    assert_eq!(
        checked(Contract::Audio, &json!("x"), &sound_of(1.0)),
        vec![ContractError::new("", "a audio@1 spec", "one it can't read").fix(fix)]
    );
}

#[test]
fn facts_are_described_as_what_was_found() {
    assert_eq!(
        picture_of(2, 3, false).describe(),
        "a 2x3 picture without an alpha channel"
    );
    assert_eq!(
        FileFacts::Other {
            mime: "model/gltf+json".to_owned()
        }
        .describe(),
        "a file of model/gltf+json"
    );
    assert_eq!(
        FileFacts::Json(json!("x")).mime(),
        ("application", Some("json"))
    );
    assert!(FileFacts::Json(json!(1)).is("application/*"));
    assert!(FileFacts::Json(json!(1)).is("application/json"));
    assert!(!FileFacts::Json(json!(1)).is("application/xml"));
    assert!(!FileFacts::Json(json!(1)).is("json"));
    let plain = FileFacts::Other {
        mime: "text/plain".to_owned(),
    };
    assert_eq!(plain.mime(), ("text", Some("plain")));
    assert!(plain.is("text/plain") && !plain.is("application/json"));
    let bare = FileFacts::Other {
        mime: "octet".to_owned(),
    };
    assert_eq!(bare.mime(), ("octet", None));
    // A family without a subtype matches its wildcard and no subtype.
    assert!(bare.is("octet/*") && !bare.is("octet/stream"));
    // A picture's or clip's own subtype isn't known, so only its family matches.
    assert!(!picture_of(1, 1, true).is("image/png"));
    assert!(clip_of(1, 1, 3.0).is("video/*") && !clip_of(1, 1, 3.0).is("video/mp4"));
    assert_eq!(picture_of(1, 1, true).seconds(), None);
    assert_eq!(sound_of(2.5).seconds(), Some(2.5));
    assert_eq!(clip_of(1, 1, 3.0).seconds(), Some(3.0));
    assert_eq!(Linked::default(), Linked::default());
    let image = ImageSpec {
        width: 64,
        height: 32,
        alpha: true,
        pixel_art: true,
    };
    assert_eq!(
        image.describe(),
        "64x32 pixels, pixel art, transparent background"
    );
    assert_eq!(
        ImageSpec {
            alpha: false,
            pixel_art: false,
            ..image
        }
        .describe(),
        "64x32 pixels"
    );
}

fn names(list: &[&str]) -> FileFacts {
    FileFacts::Pieces(list.iter().map(|name| (*name).to_owned()).collect())
}

fn cards() -> Value {
    spec_of(
        Contract::Image,
        json!({"width": 8, "height": 8, "pieces": [
            {"name": "cover", "look": "a red door"},
            {"name": "back"},
            {"name": "spine", "look": "a thin strip"},
        ]}),
    )
}

#[test]
fn an_image_spec_names_the_pieces_of_a_set() {
    let schema = Contract::Image.spec_schema();
    assert_eq!(schema["properties"]["pieces"]["minItems"], 1);
    assert!(schemas()["image@1"]["spec"]["properties"]["pieces"].is_object());
    let spec = cards();
    let pieces = image::pieces_of(&spec);
    assert_eq!(pieces.len(), 3);
    assert_eq!(
        (pieces[0].name.as_str(), pieces[0].look.as_str()),
        ("cover", "a red door")
    );
    assert_eq!(pieces[1].look, "");
    assert!(image::pieces_of(&json!({"width": 8})).is_empty());
    // The picture's own rules read as before.
    assert_eq!(ImageSpec::of(&spec).unwrap().size(), (8, 8));
    assert!(describe(&spec).contains("pieces"));
}

#[test]
fn a_spec_s_pieces_are_named_once_in_the_name_pattern_and_not_empty() {
    let bad = |pieces: Value| {
        resolve(
            Contract::Image,
            &[&map(json!({"width": 8, "height": 8, "pieces": pieces}))],
            Need::Make,
        )
        .unwrap_err()
    };
    let again = bad(json!([{"name": "a"}, {"name": "b"}, {"name": "a"}]));
    assert_eq!(
        again,
        vec![
            ContractError::new("/pieces/2/name", "a name no other piece has", "\"a\" again")
                .fix("give each piece its own name")
        ]
    );
    assert!(!bad(json!([{"name": "Not A Name"}])).is_empty());
    assert!(!bad(json!([])).is_empty());
    assert!(!bad(json!([{"look": "no name"}])).is_empty());
}

#[test]
fn a_set_of_pictures_is_exactly_the_spec_s_pieces() {
    let spec = cards();
    assert!(checked(Contract::Image, &spec, &names(&["back", "cover", "spine"])).is_empty());
    // A missing piece is at its place in the list.
    let short = checked(Contract::Image, &spec, &names(&["cover", "back"]));
    assert_eq!(
        short,
        vec![
            ContractError::new("/pieces/2", "a picture of the piece \"spine\"", "none")
                .fix("draw the piece \"spine\" (ask for the missing pieces)")
                .held_by(&["pieces"])
        ]
    );
    // A picture of no piece, or a second of one, is after the list.
    let extra = checked(
        Contract::Image,
        &spec,
        &names(&["cover", "back", "spine", "title", "cover"]),
    );
    assert_eq!(extra.len(), 2);
    assert_eq!(extra[0].pointer, "/pieces/3");
    assert_eq!(extra[0].actual, "another picture of \"title\"");
    assert_eq!(extra[1].pointer, "/pieces/4");
    assert!(extra[0].expected.contains("cover, back, spine"));
    assert!(extra[0].fix.contains("remove the file"));
    // A spec naming no pieces holds no set.
    let single = spec_of(Contract::Image, json!({"width": 8, "height": 8}));
    let none = checked(Contract::Image, &single, &names(&["cover"]));
    assert_eq!(none[0].pointer, "/pieces");
    assert!(none[0].fix.contains("[{name, look}]"));
    // A set is no file of another contract.
    let wrong = checked(Contract::Text, &json!({}), &names(&["cover"]));
    assert_eq!(wrong[0].expected, "a file text@1 takes (text/*)");
    assert_eq!(names(&["a", "b"]).describe(), "pictures of the pieces a, b");
}

#[test]
fn a_piece_is_read_back_from_its_file() {
    assert_eq!(image::piece_name("deck", "art/deck-cover.png"), "cover");
    assert_eq!(image::piece_name("deck", "deck-red-door.jpg"), "red-door");
    assert_eq!(image::piece_name("deck", "art/other.png"), "other");
    assert_eq!(image::piece_name("deck", "cover"), "cover");
}

#[test]
fn a_length_holds_within_a_tenth_with_a_floor_for_short_sounds() {
    let near =
        |(a, b): (f64, f64), (c, d): (f64, f64)| (a - c).abs() < 1e-9 && (b - d).abs() < 1e-9;
    assert!(near(media::band(30.0), (27.0, 33.0)));
    assert!(near(media::band(90.0), (81.0, 99.0)));
    // What a model that takes the length from its prompt made of a 90 s
    // spec, 83.6 s and then 93.6 s, holds; so do both edges. A different
    // length, 30 s or 60 s, doesn't.
    for held in [81.0, 83.6, 90.0, 93.6, 99.0] {
        assert!(media::within(90.0, held), "{held}");
    }
    for refused in [30.0, 60.0, 80.9, 99.1] {
        assert!(!media::within(90.0, refused), "{refused}");
    }
    // A 30.8 s take of a 30 s spec holds, 33.5 s doesn't.
    assert!(media::within(30.0, 30.8));
    assert!(!media::within(30.0, 33.5));
    // A 0.3 s sound effect: a tenth would be 30 ms, so the floor admits
    // a twentieth of a second.
    assert!(media::within(0.3, 0.26));
    assert!(media::within(0.3, 0.34));
    assert!(!media::within(0.3, 0.2));
    let spec = spec_of(Contract::Audio, json!({"seconds": 30}));
    assert!(checked(Contract::Audio, &spec, &sound_of(30.8)).is_empty());
    let refused = checked(Contract::Audio, &spec, &sound_of(33.5));
    assert_eq!(
        refused[0].expected,
        "a sound of about 30 s (within 10%, 27.0-33.0\u{a0}s)"
    );
    assert_eq!(refused[0].actual, "one of 33.5 s");
    assert_eq!(media::tolerance_percent(), "10");
}

#[test]
fn the_schemas_say_the_tolerance_a_length_is_held_to() {
    let schemas = schemas();
    for id in ["audio@1", "video@1"] {
        let said = schemas[id]["spec"]["properties"]["seconds"]["description"]
            .as_str()
            .unwrap();
        assert!(said.contains("within 10% of it (at least 0.05 s"), "{said}");
    }
}

#[test]
fn the_contracts_with_a_list_named_once_say_which() {
    let lists: Vec<Option<&str>> = ALL.iter().map(|contract| contract.named_once()).collect();
    assert_eq!(lists.iter().flatten().count(), 3);
    assert_eq!(Contract::TileSheet.named_once(), Some("tiles"));
    assert_eq!(Contract::SpriteAnimation.named_once(), Some("states"));
    assert_eq!(Contract::Image.named_once(), Some("pieces"));
}

#[test]
fn a_spec_written_the_short_way_is_read_as_its_schema_takes_it() {
    // Live: a map's entities as bare names and a tile size as "32x32" were
    // each refused, and the level's map came back as free-form data.
    let written = map(json!({
        "width": "80", "height": 18, "tileset": "tileset",
        "entities": ["start", {"name": "goal", "description": "The exit."}, 7],
    }));
    assert_eq!(
        Value::Object(tidied(Contract::TileMap, &written)),
        json!({
            "width": 80, "height": 18, "tileset": "tileset",
            "entities": [{"name": "start"}, {"name": "goal", "description": "The exit."}, 7],
        })
    );
    assert!(resolve(Contract::TileMap, &[&written], Need::Kind).is_err());
    let written = map(json!({
        "width": "80", "height": 18, "tileset": "tileset", "entities": ["start", "goal"],
    }));
    let spec = resolve(Contract::TileMap, &[&written], Need::Kind).unwrap();
    assert_eq!(spec["entities"][0], json!({"name": "start"}));
    assert_eq!(spec["width"], json!(80));
    let sheet = tidied(Contract::TileSheet, &map(json!({"tile_size": "16x16"})));
    assert_eq!(sheet["tile_size"], json!(16));
    // What means no one thing is left for the schema to refuse: a size
    // that isn't square, text that is no number, a list whose elements
    // need more than a name, a parameter the contract doesn't have.
    let kept = map(json!({
        "tile_size": "16x32", "columns": "wide", "tiles": ["grass"], "extra": "1",
    }));
    assert_eq!(tidied(Contract::TileSheet, &kept), kept);
    assert_eq!(
        tidied(Contract::TileSheet, &map(json!({"columns": "x"})))["columns"],
        json!("x")
    );
    let odd = map(json!({"tile_size": "16xwide"}));
    assert_eq!(tidied(Contract::TileSheet, &odd), odd);
    assert!(resolve(Contract::TileSheet, &[&kept], Need::Kind).is_err());
}

#[test]
fn every_parameter_of_a_spec_has_its_place_in_a_form() {
    for contract in ALL {
        let schema = contract.spec_schema();
        let mut declared: Vec<&str> = schema["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let mut ordered = contract.params().to_vec();
        declared.sort_unstable();
        ordered.sort_unstable();
        assert_eq!(ordered, declared, "{contract:?}");
    }
    assert_eq!(Contract::Image.params()[..2], ["width", "height"]);
    assert_eq!(Contract::SpriteAnimation.params().last(), Some(&"states"));
}
