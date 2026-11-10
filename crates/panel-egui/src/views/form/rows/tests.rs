use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::ModelSlice;
use serde_json::json;

use super::*;
use crate::fields::from_schema;
use crate::tests::{Inputs, ViewBench, view_harness};
use crate::view::{FieldEdit, ViewNeeds};
use crate::views::form::{FieldGrid, lines};

/// A tile set kind: a tile size, its tiles (a name, a shape, a look) and
/// whether it is pixel art, as `tile_sheet@1`'s spec has them.
fn tileset_schema() -> Value {
    json!({"type": "object", "properties": {
        "tile_size": {"type": "integer", "minimum": 1},
        "tiles": {
            "type": "array",
            "description": "The tiles, in sheet order",
            "items": {
                "type": "object",
                "required": ["name", "shape"],
                "properties": {
                    "name": {"type": "string", "description": "What map cells call it"},
                    "shape": {"enum": ["fill", "subject"]},
                    "look": {"type": "string"}
                }
            }
        },
        "pixel_art": {"type": "boolean"}
    }})
}

fn three_tiles() -> Value {
    json!([
        {"name": "grass", "shape": "fill", "look": "short green grass"},
        {"name": "sand", "shape": "fill"},
        {"name": "water", "shape": "fill", "look": "still blue water"}
    ])
}

fn tileset(tiles: Value, edits: bool) -> ViewBench {
    let item = crate::tests::item(
        "tileset",
        "pond",
        json!({"tile_size": 16, "tiles": tiles, "pixel_art": true}),
    );
    let mut bench = ViewBench::new(ModelSlice::Item { item });
    bench.needs = ViewNeeds {
        edits,
        ..ViewNeeds::default()
    };
    bench
        .host
        .schemas
        .insert("tileset".into(), tileset_schema());
    bench
}

fn size() -> egui::Vec2 {
    egui::vec2(640.0, 700.0)
}

fn edits(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<FieldEdit> {
    harness
        .state()
        .responses
        .iter()
        .flat_map(|response| response.edits.clone())
        .collect()
}

/// The last edit made to `path`.
fn last(harness: &egui_kittest::Harness<'static, ViewBench>, path: &str) -> Value {
    edits(harness)
        .into_iter()
        .rev()
        .find(|edit| edit.path == path)
        .map(|edit| edit.value)
        .unwrap_or_else(|| panic!("no edit of {path}: {:?}", edits(harness)))
}

fn columns_of(schema: Value) -> Vec<Field> {
    let fields = from_schema(&json!({"properties": {"list": schema}}));
    match &fields[0].kind {
        FieldKind::Rows(columns) => columns.clone(),
        other => panic!("not rows: {other:?}"),
    }
}

fn tile_columns() -> Vec<Field> {
    columns_of(tileset_schema()["properties"]["tiles"].clone())
}

#[test]
fn a_value_is_rows_when_it_is_a_list_of_objects_or_nothing() {
    assert_eq!(rows_of(&Value::Null), Some(Vec::new()));
    assert_eq!(rows_of(&json!([{"a": 1}])).map(|rows| rows.len()), Some(1));
    assert_eq!(rows_of(&json!([{"a": 1}, 2])), None);
    assert_eq!(rows_of(&json!("tiles")), None);
}

#[test]
fn a_summary_counts_the_rows_and_names_them() {
    let field = from_schema(&tileset_schema())
        .into_iter()
        .find(|field| field.key == "tiles")
        .unwrap();
    let columns = tile_columns();
    let rows = rows_of(&three_tiles()).unwrap();
    assert_eq!(
        summary(&field, &columns, &rows),
        "3 tiles: grass, sand, water"
    );
    // Nameless rows, or no text column, are only counted.
    let blank = rows_of(&json!([{"name": ""}])).unwrap();
    assert_eq!(summary(&field, &columns, &blank), "1 tile");
    let shapes = columns_of(json!({"type": "array", "items": {"type": "object",
        "properties": {"shape": {"enum": ["fill"]}}}}));
    assert_eq!(summary(&field, &shapes, &rows), "3 tiles");
}

#[test]
fn a_new_row_starts_with_what_is_required_or_given() {
    let columns = columns_of(json!({"type": "array", "items": {"type": "object",
    "required": ["a", "b", "c", "d", "e", "f", "g", "h", "i"],
    "properties": {
        "a": {"type": "string"},
        "b": {"enum": ["fill", "subject"]},
        "c": {"enum": []},
        "d": {"type": "number", "minimum": 2},
        "e": {"type": "integer"},
        "f": {"type": "boolean"},
        "g": {"type": "array", "items": {"type": "string"}},
        "h": {"type": "array", "items": {"enum": ["x"]}},
        "i": {"type": "integer", "default": 16},
        "j": {"type": "string", "default": "plain"},
        "k": {"type": "string"}
    }}}));
    assert_eq!(
        Value::Object(new_row(&columns)),
        json!({"a": "", "b": "fill", "c": null, "d": 2, "e": 0, "f": false,
               "g": [], "h": [], "i": 16, "j": "plain"})
    );
}

#[test]
fn columns_share_the_room_and_scroll_when_there_is_too_little() {
    let columns = columns_of(json!({"type": "array", "items": {"type": "object",
    "required": ["a", "b", "c", "d", "e", "f"],
    "properties": {
        "a": {"type": "string"},
        "b": {"enum": ["x"]},
        "c": {"type": "number"},
        "d": {"type": "boolean"},
        "e": {"type": "array", "items": {"enum": ["x"]}},
        "f": {"type": "string", "x-multiline": true}
    }}}));
    let least: Vec<f32> = columns.iter().map(least_width).collect();
    assert_eq!(least, [120.0, 110.0, 80.0, 44.0, 160.0, 120.0]);
    let (widths, scroll) = column_widths(&columns, 300.0);
    assert!(scroll);
    assert_eq!(widths, least);
    let used: f32 = least.iter().sum::<f32>() + GUTTER * 6.0 + ACTIONS;
    // 140 over: by weight 2, 0, 0, 0, 2, 3 of 7.
    let (widths, scroll) = column_widths(&columns, used + 140.0);
    assert!(!scroll);
    assert_eq!(widths, [160.0, 110.0, 80.0, 44.0, 200.0, 180.0]);
    // Numbers alone keep their least.
    let (widths, _) = column_widths(&columns[2..3], 1000.0);
    assert_eq!(widths, [80.0]);
}

#[test]
fn rows_move_and_are_removed() {
    let mut rows = rows_of(&three_tiles()).unwrap();
    let names =
        |rows: &[Row]| -> Vec<String> { rows.iter().map(|row| json_text(&row["name"])).collect() };
    apply(&mut rows, Action::Up(1));
    assert_eq!(names(&rows), ["sand", "grass", "water"]);
    apply(&mut rows, Action::Down(1));
    assert_eq!(names(&rows), ["sand", "water", "grass"]);
    apply(&mut rows, Action::Remove(0));
    assert_eq!(names(&rows), ["water", "grass"]);
}

#[test]
fn a_tile_sets_tiles_are_a_table_to_edit() {
    // Live run 2026-11-10: the tiles were an empty, read-only line.
    let mut harness = view_harness(FieldGrid, tileset(three_tiles(), true), size());
    for header in ["Name", "Shape", "Look"] {
        assert!(harness.query_by_label(header).is_some(), "{header}");
    }
    assert!(
        harness
            .query_by_label("The tiles, in sheet order")
            .is_some()
    );
    harness.get_text_input("sand").focus();
    harness.run_ok();
    harness.get_text_input("sand").type_text("y");
    harness.run_ok();
    assert!(edits(&harness).is_empty(), "typing alone commits nothing");
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    let tiles = last(&harness, "/tiles");
    assert_eq!(tiles[1], json!({"name": "sandy", "shape": "fill"}));
    assert_eq!(tiles.as_array().unwrap().len(), 3);
}

#[test]
fn a_cells_screen_reader_name_says_its_column_and_row() {
    let harness = view_harness(FieldGrid, tileset(three_tiles(), true), size());
    assert!(
        harness
            .query_by_role_and_label(Role::ComboBox, "Shape 2")
            .is_some()
    );
    assert!(harness.query_by_label("Move tile 1 up").is_some());
    assert!(harness.query_by_label("Remove tile 3").is_some());
}

#[test]
fn a_shape_picked_commits_at_once() {
    let mut harness = view_harness(FieldGrid, tileset(three_tiles(), true), size());
    harness
        .get_by_role_and_label(Role::ComboBox, "Shape 3")
        .click();
    harness.run_ok();
    harness.get_by_label("subject").click();
    harness.run_ok();
    assert_eq!(last(&harness, "/tiles")[2]["shape"], json!("subject"));
}

#[test]
fn a_row_added_starts_with_its_required_values_and_commits_once_given() {
    let mut harness = view_harness(FieldGrid, tileset(three_tiles(), true), size());
    harness.get_by_label("Add tile").click();
    harness.run_ok();
    assert!(edits(&harness).is_empty(), "an empty row is not sent");
    harness
        .get_by_role_and_label(Role::TextInput, "Name 4")
        .focus();
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    let tiles = last(&harness, "/tiles");
    assert_eq!(tiles[3], json!({"name": "", "shape": "fill"}));
}

#[test]
fn rows_move_up_and_down_and_are_removed_at_once() {
    let mut harness = view_harness(FieldGrid, tileset(three_tiles(), true), size());
    // The first can't go up, nor the last down.
    for stuck in ["Move tile 1 up", "Move tile 3 down"] {
        assert!(harness.get_by_label(stuck).accesskit_node().is_disabled());
    }
    assert!(
        !harness
            .get_by_label("Move tile 2 up")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Move tile 2 up").click();
    harness.run_ok();
    assert_eq!(last(&harness, "/tiles")[0]["name"], json!("sand"));
    // Moving it back is no edit (the list is as it was): move it on.
    harness.get_by_label("Move tile 2 down").click();
    harness.run_ok();
    assert_eq!(last(&harness, "/tiles")[2]["name"], json!("grass"));
    harness.get_by_label("Remove tile 1").click();
    harness.run_ok();
    let tiles = last(&harness, "/tiles");
    assert_eq!(tiles.as_array().unwrap().len(), 2);
    assert_eq!(tiles[0]["name"], json!("water"));
}

#[test]
fn no_tiles_says_so_and_offers_to_add_one() {
    let harness = view_harness(FieldGrid, tileset(Value::Null, true), size());
    assert!(harness.query_by_label("No tiles yet").is_some());
    assert!(harness.query_by_label("Add tile").is_some());
    assert!(harness.query_by_label("Name").is_none(), "no header");
}

#[test]
fn read_only_tiles_are_summed_up() {
    let harness = view_harness(FieldGrid, tileset(three_tiles(), false), size());
    assert!(
        harness
            .query_by_label("3 tiles: grass, sand, water")
            .is_some()
    );
    assert!(harness.query_by_role(Role::TextInput).is_none());
}

#[test]
fn tiles_that_are_not_objects_are_shown_not_edited() {
    let harness = view_harness(FieldGrid, tileset(json!(["grass", 2]), true), size());
    assert!(harness.query_by_label("[\"grass\",2]").is_some());
    assert!(harness.query_by_label("Add tile").is_none());
}

#[test]
fn a_narrow_form_scrolls_its_table_sideways() {
    let harness = view_harness(
        FieldGrid,
        tileset(three_tiles(), true),
        egui::vec2(300.0, 700.0),
    );
    assert!(harness.query_by_label("Remove tile 1").is_some());
}

#[test]
fn a_wide_form_gives_the_table_a_line_of_its_own() {
    let harness = view_harness(
        FieldGrid,
        tileset(three_tiles(), true),
        egui::vec2(1000.0, 700.0),
    );
    // Tile size and pixel art sit side by side; the table spans the form.
    let size = harness.get_by_label("Tile size").rect();
    let name = harness.get_by_label("Name").rect();
    assert!(name.top() > size.bottom());
    assert!(harness.get_by_label("Remove tile 1").rect().right() > 700.0);
    let mut schema = tileset_schema();
    schema["x-order"] = json!(["tile_size", "tiles", "pixel_art"]);
    let fields = from_schema(&schema);
    let keys: Vec<Vec<&str>> = lines(&fields, 3)
        .iter()
        .map(|line| line.iter().map(|field| field.key.as_str()).collect())
        .collect();
    assert_eq!(keys, [vec!["tile_size"], vec!["tiles"], vec!["pixel_art"]]);
    let keys: Vec<usize> = lines(&fields, 1).iter().map(Vec::len).collect();
    assert_eq!(keys, [1, 1, 1]);
}

/// A list with a column of every kind a cell edits.
fn every_kind(list: Value) -> ViewBench {
    let item = crate::tests::item("box", "b", json!({"list": list}));
    let mut bench = ViewBench::new(ModelSlice::Item { item });
    bench.needs = ViewNeeds {
        edits: true,
        ..ViewNeeds::default()
    };
    bench.host.schemas.insert(
        "box".into(),
        json!({"type": "object", "properties": {"list": {"type": "array", "items": {
            "type": "object",
            "x-order": ["count", "on", "tags", "notes", "ratio"],
            "properties": {
                "count": {"type": "integer"},
                "on": {"type": "boolean"},
                "tags": {"type": "array", "items": {"enum": ["red", "blue"]}},
                "notes": {"type": "array", "items": {"type": "string"}},
                "ratio": {"type": "number"}
            }
        }}}}),
    );
    bench
}

#[test]
fn each_kind_of_cell_commits_its_value() {
    let list = json!([{"count": 1, "on": false, "tags": ["blue"], "notes": ["x"]}]);
    let mut harness = view_harness(FieldGrid, every_kind(list), egui::vec2(1200.0, 700.0));
    harness.get_by_label("On 1").click();
    harness.run_ok();
    assert_eq!(last(&harness, "/list")[0]["on"], json!(true));
    harness.get_by_label("red").click();
    harness.run_ok();
    assert_eq!(last(&harness, "/list")[0]["tags"], json!(["red", "blue"]));
    harness
        .get_by_role_and_label(Role::SpinButton, "Count 1")
        .focus();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::SpinButton, "Count 1")
        .type_text("7");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    assert_eq!(last(&harness, "/list")[0]["count"], json!(7));
    harness.get_text_input("x").focus();
    harness.run_ok();
    harness.get_text_input("x").type_text(", y");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    assert_eq!(last(&harness, "/list")[0]["notes"], json!(["x", "y"]));
}

#[test]
fn a_list_of_strings_emptied_is_no_entries() {
    let list = json!([{"notes": ["x"]}]);
    let mut harness = view_harness(FieldGrid, every_kind(list), egui::vec2(1200.0, 700.0));
    harness.get_text_input("x").focus();
    harness.run_ok();
    harness.key_press(egui::Key::Backspace);
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    assert_eq!(last(&harness, "/list")[0]["notes"], json!([]));
}

#[test]
fn a_table_counts_a_list_of_objects() {
    let item = crate::tests::item(
        "tileset",
        "pond",
        json!({"tiles": three_tiles(), "empty": [], "words": ["a"]}),
    );
    assert_eq!(crate::views::table::cell(&item, "tiles"), "3 tiles");
    assert_eq!(crate::views::table::cell(&item, "empty"), "[]");
    assert_eq!(crate::views::table::cell(&item, "words"), "a");
}
