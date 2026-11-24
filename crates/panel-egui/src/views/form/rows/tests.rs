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
            "x-unique": "name",
            "description": "The tiles, in sheet order",
            "items": {
                "type": "object",
                "required": ["name", "shape"],
                "properties": {
                    "name": {"type": "string", "pattern": "^[a-z][a-z0-9_-]{0,63}$",
                             "description": "What map cells call it"},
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
    assert_eq!(rows_of(&Value::Null), Some(&[][..]));
    assert_eq!(rows_of(&json!([{"a": 1}])).map(<[Value]>::len), Some(1));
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
    let tiles = three_tiles();
    let rows = rows_of(&tiles).unwrap();
    assert_eq!(
        summary(&field, &columns, rows),
        "3 tiles: grass, sand, water"
    );
    // Nameless rows, or no text column, are only counted.
    let blank = json!([{"name": ""}]);
    let blank = rows_of(&blank).unwrap();
    assert_eq!(summary(&field, &columns, blank), "1 tile");
    let shapes = columns_of(json!({"type": "array", "items": {"type": "object",
        "properties": {"shape": {"enum": ["fill"]}}}}));
    assert_eq!(summary(&field, &shapes, rows), "3 tiles");
}

#[test]
fn a_new_row_starts_with_what_is_required_or_given() {
    let items = json!({"type": "object",
    "required": ["a", "b", "d", "e", "f", "g", "h", "i"],
    "properties": {
        "a": {"type": "string"},
        "b": {"enum": ["fill", "subject"]},
        "d": {"type": "number", "minimum": 2},
        "e": {"type": "integer"},
        "f": {"type": "boolean"},
        "g": {"type": "array", "items": {"type": "string"}},
        "h": {"type": "array", "items": {"enum": ["x"]}},
        "i": {"type": "integer", "default": 16},
        "j": {"type": "string", "default": "plain"},
        "k": {"type": "string"}
    }});
    assert_eq!(
        new_row(&items, "tile", &[]).unwrap(),
        json!({"a": "", "b": "fill", "d": 2, "e": 0, "f": false,
               "g": [], "h": [], "i": 16, "j": "plain"})
    );
}

#[test]
fn a_new_row_fits_the_list_s_own_rules_or_says_why_none_can() {
    // 2026-11-14, magic-demo: Add tile added a blank name the tile
    // sheet's pattern refuses.
    let items = tileset_schema()["properties"]["tiles"]["items"].clone();
    let first = new_row(&items, "tile", &[]).unwrap();
    assert_eq!(first, json!({"name": "tile_1", "shape": "fill"}));
    assert_eq!(
        new_row(&items, "tile", &[first]).unwrap(),
        json!({"name": "tile_2", "shape": "fill"})
    );
    let stuck = json!({"type": "object", "required": ["code"],
        "properties": {"code": {"type": "string", "minLength": 3}}});
    let why = new_row(&stuck, "tile", &[]).unwrap_err();
    assert!(
        why.starts_with("A tile can't be added: its \"code\" has no starting value"),
        "{why}"
    );
}

#[test]
fn a_list_no_row_can_start_for_has_no_add_to_press_and_says_why() {
    let item = crate::tests::item("level", "one", json!({}));
    let mut bench = ViewBench::new(ModelSlice::Item { item });
    bench.needs.edits = true;
    bench.host.schemas.insert(
        "level".into(),
        json!({"type": "object", "properties": {"doors": {"type": "array", "items": {
            "type": "object", "required": ["code"],
            "properties": {"code": {"type": "string", "minLength": 3}}
        }}}}),
    );
    let mut harness = view_harness(FieldGrid, bench, size());
    assert!(
        harness
            .get_by_label("Add door")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        harness
            .query_by_label_contains("A door can't be added yet: this list's setup needs a fix")
            .is_some()
    );
    harness.get_by_label("Add door").click();
    harness.run_ok();
    assert!(edits(&harness).is_empty());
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
    let (widths, scroll) = column_widths(&columns, &least, 300.0);
    assert!(scroll);
    assert_eq!(widths, least);
    let used: f32 = least.iter().sum::<f32>() + GUTTER * 6.0 + ACTIONS;
    // 140 over, nothing wanted beyond the least: by weight 2, 0, 0, 0, 2,
    // 3 of 7.
    let (widths, scroll) = column_widths(&columns, &least, used + 140.0);
    assert!(!scroll);
    assert_eq!(widths, [160.0, 110.0, 80.0, 44.0, 200.0, 180.0]);
    // The last text wants 100 more: it gets it, the 40 left by weight.
    let mut want = least.clone();
    want[5] += 100.0;
    let (widths, _) = column_widths(&columns, &want, used + 140.0);
    assert_eq!(widths[5], 120.0 + 100.0 + 40.0 * 3.0 / 7.0);
    // Both wanting more than half of what is over, the first and last
    // share it evenly.
    want[0] += 300.0;
    let (widths, _) = column_widths(&columns, &want, used + 140.0);
    assert_eq!([widths[0], widths[1], widths[5]], [190.0, 110.0, 190.0]);
    // One wanting little gets all of it, and the other what is left: a
    // tile's name reads whole beside a look that is cut either way.
    want[5] = least[5] + 30.0;
    let (widths, _) = column_widths(&columns, &want, used + 140.0);
    assert_eq!([widths[0], widths[1], widths[5]], [230.0, 110.0, 150.0]);
    // Numbers alone keep their least.
    let (widths, _) = column_widths(&columns[2..3], &least[2..3], 1000.0);
    assert_eq!(widths, [80.0]);
}

#[test]
fn rows_move_and_are_removed() {
    let mut rows = rows_of(&three_tiles()).unwrap().to_vec();
    let names = |rows: &[Value]| -> Vec<String> {
        rows.iter()
            .map(|row| crate::fields::json_text(&row["name"]))
            .collect()
    };
    // Past either end, nothing moves (and nothing panics).
    for action in [
        Action::Up(0),
        Action::Up(3),
        Action::Down(2),
        Action::Down(9),
        Action::Remove(3),
    ] {
        apply(&mut rows, action);
        assert_eq!(names(&rows), ["grass", "sand", "water"], "{action:?}");
    }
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
fn a_row_added_is_committed_at_once_at_its_defaults() {
    // A row added and left as it is still counts: the tile set's tiles
    // are not left empty for want of a cell edited.
    let mut harness = view_harness(FieldGrid, tileset(Value::Null, true), size());
    harness.get_by_label("Add tile").click();
    harness.run_ok();
    assert_eq!(
        last(&harness, "/tiles"),
        json!([{"name": "tile_1", "shape": "fill"}])
    );
    assert_eq!(edits(&harness).len(), 1);
    // A cell given afterwards commits the list again.
    harness
        .get_by_role_and_label(Role::TextInput, "Name 1")
        .focus();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::TextInput, "Name 1")
        .type_text("reed");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    // The new row's name is selected, so what is typed replaces it.
    assert_eq!(last(&harness, "/tiles")[0]["name"], json!("reed"));
}

#[test]
fn a_list_with_no_plain_name_for_a_row_says_row() {
    let item = crate::tests::item("level", "one", json!({}));
    let mut bench = ViewBench::new(ModelSlice::Item { item });
    bench.needs.edits = true;
    bench.host.schemas.insert(
        "level".into(),
        json!({"type": "object", "properties": {"status": {"type": "array", "items": {
            "type": "object", "properties": {"note": {"type": "string"}}
        }}}}),
    );
    let mut harness = view_harness(FieldGrid, bench, size());
    assert!(harness.query_by_label("No rows yet").is_some());
    harness.get_by_label("Add row").click();
    harness.run_ok();
    assert!(harness.query_by_label("Remove row 1").is_some());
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
    let keys: Vec<Vec<&str>> = lines(&fields, 3, false)
        .iter()
        .map(|line| line.iter().map(|field| field.key.as_str()).collect())
        .collect();
    assert_eq!(keys, [vec!["tile_size"], vec!["tiles"], vec!["pixel_art"]]);
    let keys: Vec<usize> = lines(&fields, 1, false).iter().map(Vec::len).collect();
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
    // A list of strings edits each entry on its own: a comma stays in it.
    harness.get_text_input("x").focus();
    harness.run_ok();
    harness.get_text_input("x").type_text(", y");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    assert_eq!(last(&harness, "/list")[0]["notes"], json!(["x, y"]));
    assert!(harness.query_by_label("Notes 1, entry 1").is_some());
}

#[test]
fn a_list_of_strings_in_a_cell_removes_an_entry() {
    let list = json!([{"notes": ["x, y", "z"]}]);
    let mut harness = view_harness(FieldGrid, every_kind(list), egui::vec2(1200.0, 700.0));
    harness.get_by_label("Remove Notes 1, entry 1").click();
    harness.run_ok();
    assert_eq!(last(&harness, "/list")[0]["notes"], json!(["z"]));
}

#[test]
fn cells_line_up_and_keep_to_their_columns() {
    // Every cell's control starts at its row's top (no blank label line
    // over chips or a number), and a dropdown and a slider-marked number
    // keep to their columns, so the row's buttons stay in line.
    let item = crate::tests::item(
        "box",
        "b",
        json!({"list": [{"name": "a", "count": 3, "kind": "long option name", "tags": ["red"]}]}),
    );
    let mut bench = ViewBench::new(ModelSlice::Item { item });
    bench.needs.edits = true;
    bench.host.schemas.insert(
        "box".into(),
        json!({"type": "object", "properties": {"list": {"type": "array", "items": {
            "type": "object",
            "x-order": ["name", "count", "kind", "tags"],
            "properties": {
                "name": {"type": "string"},
                "count": {"type": "integer", "minimum": 0, "maximum": 100, "x-widget": "slider"},
                "kind": {"enum": ["long option name", "b"]},
                "tags": {"type": "array", "items": {"enum": ["red", "blue"]}}
            }
        }}}}),
    );
    let harness = view_harness(FieldGrid, bench, egui::vec2(1200.0, 700.0));
    let name = harness
        .get_by_role_and_label(Role::TextInput, "Name 1")
        .rect();
    let count = harness
        .get_by_role_and_label(Role::SpinButton, "Count 1")
        .rect();
    let kind = harness
        .get_by_role_and_label(Role::ComboBox, "Kind 1")
        .rect();
    let red = harness.get_by_label("red").rect();
    for (what, rect) in [("count", count), ("kind", kind), ("tags", red)] {
        assert!(
            (rect.top() - name.top()).abs() < 3.0,
            "{what} at {rect:?}, name at {name:?}"
        );
    }
    assert!(harness.query_by_role(Role::Slider).is_none());
    // The dropdown is its column's width, its option cut short in it.
    assert!(
        kind.width()
            <= least_width(
                &columns_of(json!({"type": "array", "items": {
        "type": "object", "properties": {"k": {"enum": ["x"]}}}}))[0]
            ) + 1.0
    );
    let up = harness.get_by_label("Move row 1 up").rect();
    assert!(up.left() > red.right());
}

#[test]
fn a_cell_too_narrow_for_its_text_shows_it_on_hover() {
    let long = "A round lily pad with one pink flower, seen from just above the pond";
    let tiles = json!([{"name": "lily", "shape": "subject", "look": long}]);
    let mut harness = view_harness(FieldGrid, tileset(tiles, true), size());
    harness.get_text_input(long).hover();
    harness.run_ok();
    // The tooltip says it as text, besides the field holding it.
    assert!(harness.query_all_by_label(long).count() >= 1);
    harness.get_text_input("lily").hover();
    harness.run_ok();
    assert!(
        harness.query_by_label("lily").is_none(),
        "a short name has no tooltip"
    );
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

/// A list of states, as a sprite's: a name, a whole `fps` of at least 1 with
/// no default, a `rate` defaulting to 8 and a `loop` that defaults to on.
fn states(list: Value) -> ViewBench {
    let item = crate::tests::item("sprite", "hero", json!({"states": list}));
    let mut bench = ViewBench::new(ModelSlice::Item { item });
    bench.needs.edits = true;
    bench.host.schemas.insert(
        "sprite".into(),
        json!({"type": "object", "properties": {"states": {"type": "array", "items": {
            "type": "object",
            "x-order": ["name", "fps", "rate", "loop"],
            "properties": {
                "name": {"type": "string"},
                "fps": {"type": "integer", "minimum": 1},
                "rate": {"type": "number", "default": 8},
                "loop": {"type": "boolean", "default": true}
            }
        }}}}),
    );
    bench
}

fn spin(harness: &egui_kittest::Harness<'static, ViewBench>, name: &str) -> Option<String> {
    harness
        .get_by_role_and_label(Role::SpinButton, name)
        .accesskit_node()
        .value()
}

fn two_states() -> Value {
    json!([{"name": "idle"}, {"name": "walk", "fps": 12, "rate": 2, "loop": false}])
}

#[test]
fn a_cell_with_no_value_shows_its_columns_default() {
    let harness = view_harness(FieldGrid, states(two_states()), size());
    assert_eq!(spin(&harness, "Rate 1").as_deref(), Some("8"));
    assert_eq!(spin(&harness, "Rate 2").as_deref(), Some("2"));
    let on = |name: &str| harness.get_by_label(name).accesskit_node().toggled();
    assert_eq!(on("Loop 1"), Some(egui::accesskit::Toggled::True));
    assert_eq!(on("Loop 2"), Some(egui::accesskit::Toggled::False));
}

#[test]
fn a_number_cell_with_no_value_and_no_default_is_empty_not_its_minimum() {
    let harness = view_harness(FieldGrid, states(two_states()), size());
    assert_eq!(spin(&harness, "Fps 1").as_deref(), Some(""));
    assert_eq!(spin(&harness, "Fps 2").as_deref(), Some("12"));
}

#[test]
fn showing_defaults_and_an_empty_number_commits_nothing() {
    let mut harness = view_harness(FieldGrid, states(two_states()), size());
    for name in ["Fps 1", "Rate 1"] {
        harness
            .get_by_role_and_label(Role::SpinButton, name)
            .focus();
        harness.run_ok();
        harness.key_press(egui::Key::Enter);
        harness.run_ok();
    }
    assert!(edits(&harness).is_empty(), "{:?}", edits(&harness));
}

#[test]
fn typing_into_an_empty_number_cell_commits_the_number() {
    let mut harness = view_harness(FieldGrid, states(two_states()), size());
    harness
        .get_by_role_and_label(Role::SpinButton, "Fps 1")
        .focus();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::SpinButton, "Fps 1")
        .type_text("6");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    let states = last(&harness, "/states");
    assert_eq!(states[0], json!({"name": "idle", "fps": 6}));
    assert_eq!(states[1], two_states()[1]);
}

#[test]
fn emptying_a_number_cell_that_was_set_brings_its_value_back() {
    // A number can't be unset by emptying it: the old value stays.
    let mut harness = view_harness(FieldGrid, states(two_states()), size());
    harness
        .get_by_role_and_label(Role::SpinButton, "Fps 2")
        .focus();
    harness.run_ok();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.key_press(egui::Key::Backspace);
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    assert_eq!(spin(&harness, "Fps 2").as_deref(), Some("12"));
    assert!(edits(&harness).is_empty(), "{:?}", edits(&harness));
}

#[test]
fn a_cell_the_list_s_rules_refuse_says_so_and_holds_the_list_unsaved() {
    // A name off its pattern, and one another tile has: said by the
    // cell, with nothing sent to be refused.
    let list = tileset_schema()["properties"]["tiles"].clone();
    let rows = json!([{"name": "grass", "shape": "fill"}, {"name": "Grass", "shape": "fill"},
        {"name": "grass", "shape": "fill"}]);
    let found = cell_problems(&list, "tile", rows.as_array().unwrap());
    let at: Vec<(usize, &str)> = found
        .iter()
        .map(|(at, key, _)| (*at, key.as_str()))
        .collect();
    assert_eq!(at, [(1, "name"), (2, "name")]);
    // In words for the person typing: what to type, never the pattern.
    assert_eq!(
        found[0].2,
        format!("{} {HELD}", panel_spec::schema::plain::NAME_SAYS)
    );
    assert_eq!(
        found[1].2,
        format!("Another tile is already called grass. {HELD}")
    );
    assert!(found.iter().all(|(_, _, said)| !said.contains('^')));
    // What is wrong with the list itself is not a cell's, a cell is said
    // once, and a rule with no words for it is still a sentence.
    assert!(cell_problems(&json!({"type": "array", "minItems": 1}), "tile", &[]).is_empty());
    let twice = json!({"type": "array", "items": {"type": "object", "properties": {
        "name": {"type": "string", "minLength": 3, "pattern": "^[a-z]+$"}}}});
    assert_eq!(
        cell_problems(&twice, "tile", &[json!({"name": "A"})]).len(),
        1
    );
    let nested = json!({"type": "array", "x-unique": "size",
        "items": {"type": "object", "properties": {"size": {"type": "string"}}}});
    let same = [json!({"size": "big"}), json!({"size": "big"})];
    assert_eq!(
        cell_problems(&nested, "tile", &same)[0].2,
        format!("Another tile is already called big. {HELD}")
    );
    let odd = json!({"type": "array",
        "items": {"type": "object", "properties": {"size": {"not": {"const": 3}}}}});
    assert_eq!(
        cell_problems(&odd, "tile", &[json!({"size": 3})])[0].2,
        format!("This value doesn't fit here. {HELD}")
    );

    let mut harness = view_harness(FieldGrid, tileset(three_tiles(), true), size());
    harness
        .get_by_role_and_label(Role::TextInput, "Name 2")
        .focus();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::TextInput, "Name 2")
        .type_text(" pit");
    harness.run_ok();
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    assert!(
        harness
            .query_by_label_contains("Use lowercase letters, digits, _ or -")
            .is_some()
    );
    assert!(harness.query_by_label_contains("does not match").is_none());
    assert!(edits(&harness).is_empty());
}

/// A sprite whose states take its `fps` while they give none
/// (`x-inherits`), the sprite's own being `own` and its kind's 8.
fn inheriting(own: Value) -> ViewBench {
    let item = crate::tests::item(
        "sprite",
        "hero",
        json!({"fps": own, "states": [{"name": "idle"}, {"name": "run", "fps": 12}]}),
    );
    let mut bench = ViewBench::new(ModelSlice::Item { item });
    bench.needs.edits = true;
    bench.host.schemas.insert(
        "sprite".into(),
        json!({"type": "object", "properties": {
            "fps": {"type": "integer", "minimum": 1, "default": 8},
            "states": {"type": "array", "items": {
                "type": "object",
                "x-order": ["name", "fps", "speed"],
                "properties": {
                    "name": {"type": "string"},
                    "fps": {"type": "integer", "minimum": 1, "x-inherits": "fps"},
                    "speed": {"type": "integer", "x-inherits": "nothing"}
                }
            }}
        }}),
    );
    bench
}

/// The text painted alone, dimmed, in the middle of the spin button `name`.
fn placeholder_of(
    harness: &egui_kittest::Harness<'static, ViewBench>,
    name: &str,
) -> Option<String> {
    let cell = harness.get_by_role_and_label(Role::SpinButton, name).rect();
    let weak = harness.ctx.global_style().visuals.weak_text_color();
    harness
        .output()
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text)
                if text.fallback_color == weak
                    && cell.contains(text.visual_bounding_rect().center()) =>
            {
                Some(text.galley.text().to_owned())
            }
            _ => None,
        })
}

#[test]
fn an_empty_cell_says_what_it_takes_from_the_item() {
    // Live: a sprite's per-state Fps boxes were blank, with nothing to say
    // each state plays at the sprite's 8.
    let harness = view_harness(FieldGrid, inheriting(Value::Null), size());
    assert_eq!(spin(&harness, "Fps 1").as_deref(), Some(""));
    assert_eq!(placeholder_of(&harness, "Fps 1").as_deref(), Some("8"));
    // A state with its own shows its own, and a column that inherits
    // from a field the item lacks shows nothing.
    assert_eq!(spin(&harness, "Fps 2").as_deref(), Some("12"));
    assert_eq!(placeholder_of(&harness, "Fps 2"), None);
    assert_eq!(placeholder_of(&harness, "Speed 1"), None);
    // The item's own value is what its states take.
    let mut harness = view_harness(FieldGrid, inheriting(json!(24)), size());
    assert_eq!(placeholder_of(&harness, "Fps 1").as_deref(), Some("24"));
    // While it is typed in, the cell shows what is typed alone, and left
    // empty it commits nothing.
    harness
        .get_by_role_and_label(Role::SpinButton, "Fps 1")
        .click();
    harness.run_ok();
    assert_eq!(placeholder_of_focused(&harness), None);
    assert!(edits(&harness).is_empty(), "{:?}", edits(&harness));
}

/// The dimmed text painted while a cell is being typed in: none.
fn placeholder_of_focused(harness: &egui_kittest::Harness<'static, ViewBench>) -> Option<String> {
    let weak = harness.ctx.global_style().visuals.weak_text_color();
    harness
        .output()
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text)
                if text.fallback_color == weak && text.galley.text() == "24" =>
            {
                Some(text.galley.text().to_owned())
            }
            _ => None,
        })
}
