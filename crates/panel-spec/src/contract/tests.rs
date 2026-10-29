use serde_json::{Map, Value, json};

use super::image::{ImageSpec, check_size};
use super::sprite::{Facing, SpriteSpec, check_index, dimensions};
use super::tile_map::{MapSpec, read};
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
