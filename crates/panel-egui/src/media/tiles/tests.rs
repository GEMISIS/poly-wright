use egui::{Role, vec2};
use egui_kittest::kittest::Queryable;
use panel_spec::slice::SlicePart;
use serde_json::{Map, json};

use super::*;
use crate::tests::{FakeHost, ViewBench, item, view_harness};

const MAP: &str = "Tile map, 3 x 2 cells";

/// A level whose cells field names tiles by place and key, two linked
/// tile items.
fn level() -> ModelSlice {
    let mut one = item(
        "level",
        "one",
        json!({"cells": [[0, "tile/water", null], [-1, 1, 7]]}),
    );
    one.refs.insert(
        "tiles".into(),
        vec!["tile/grass".into(), "tile/water".into()],
    );
    ModelSlice::Item { item: one }
}

fn bench(slice: ModelSlice) -> ViewBench {
    let mut bench = ViewBench::new(slice);
    let mut host = FakeHost::default();
    host.images
        .insert("tile/grass".into(), egui::TextureId::Managed(0));
    bench.host = host;
    bench
}

fn bench_with(slice: ModelSlice, props: serde_json::Value) -> ViewBench {
    bench(slice).props(props)
}

fn grid(bench: ViewBench) -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(TileGrid, bench, vec2(400.0, 400.0))
}

fn cell_center(harness: &egui_kittest::Harness<'static, ViewBench>, row: f32, col: f32) -> Pos2 {
    let rect = harness.get_by_role_and_label(Role::Image, MAP).rect();
    rect.min + vec2((col + 0.5) * CELL, (row + 0.5) * CELL)
}

fn field_target(item: &str, path: &str) -> Target {
    Target::Field {
        item: item.into(),
        path: path.into(),
    }
}

fn of<'a>(slice: &'a ModelSlice, props: &Map<String, Value>) -> Grid<'a> {
    grid_of(slice, &Props::new(props), None, &FakeHost::default()).unwrap()
}

fn looks(grid: &Grid<'_>) -> Vec<Look> {
    let [rows, _] = grid.size();
    (0..rows)
        .flat_map(|row| (0..grid.width(row)).map(move |col| (row, col)))
        .map(|(row, col)| grid.look(row, col))
        .collect()
}

#[test]
fn grids_come_from_an_items_field_a_field_or_a_value() {
    let empty = Map::new();
    let slice = level();
    let found = of(&slice, &empty);
    assert_eq!(found.target, field_target("level/one", "/cells"));
    assert_eq!(found.size(), [2, 3]);
    assert_eq!(found.set.tiles.len(), 2);
    let field = ModelSlice::Field {
        item: "level/one".into(),
        path: "/rows".into(),
        value: json!([[1, 2], 3]),
    };
    let found = of(&field, &empty);
    assert_eq!(found.target, field_target("level/one", "/rows"));
    assert_eq!(found.size(), [2, 2]);
    assert_eq!(found.width(1), 0);
    let value = ModelSlice::Value {
        value: json!([[3]]),
    };
    let found = of(&value, &empty);
    assert_eq!(found.target, Target::Nowhere);
    assert_eq!(found.paint(&[[0, 0]], &json!(1)), None);
    let none = grid_of(
        &ModelSlice::Pending,
        &Props::new(&empty),
        None,
        &FakeHost::default(),
    );
    assert!(none.is_none());
    let mut named = Map::new();
    named.insert("cells_from".into(), json!("ground"));
    named.insert("tiles_via_link".into(), json!("set"));
    let found = of(&slice, &named);
    assert!(found.size() == [0, 0] && found.set.tiles.is_empty());
}

#[test]
fn listed_cells_with_no_legend_are_places_keys_or_names() {
    let empty = Map::new();
    let slice = level();
    let found = of(&slice, &empty);
    assert_eq!(
        looks(&found),
        [
            Look::Tile(0),
            Look::Tile(1),
            Look::Empty,
            Look::Empty,
            Look::Tile(1),
            Look::Tile(7),
        ]
    );
    // A text that is no linked key nor name is an item's key; a fraction
    // and a boolean are unknown; a name the set gives is its tile.
    let mut odd = item(
        "level",
        "odd",
        json!({"cells": [["tile/sand", 1.5, true, "grass"]]}),
    );
    odd.refs.insert("tiles".into(), vec!["tileset/pond".into()]);
    let mut set = item("tileset", "pond", json!({"tile_names": ["grass"]}));
    set.parts
        .push(SlicePart::made("tiles", "a.png", "image/png"));
    let linked = ModelSlice::Collection { items: vec![set] };
    let slice = ModelSlice::Item { item: odd };
    let host = FakeHost::default();
    let found = grid_of(&slice, &Props::new(&empty), Some(&linked), &host).unwrap();
    assert_eq!(
        looks(&found),
        [
            Look::Item("tile/sand".into()),
            Look::Unknown,
            Look::Unknown,
            Look::Tile(0),
        ]
    );
    // The palette: each linked tile, named when the set names it; with no
    // tiles linked, plain numbered ones.
    let palette = found.palette(8);
    assert_eq!(palette.len(), 1);
    assert_eq!(palette[0].label(), "Tile grass");
    let plain = ModelSlice::Value {
        value: json!([[0]]),
    };
    let palette = of(&plain, &empty).palette(3);
    assert_eq!(palette.len(), 3);
    assert_eq!(palette[2].label(), "Tile 3");
    assert_eq!(palette[2].value, json!(2));
    // With no legend, erasing writes null.
    assert_eq!(of(&plain, &empty).eraser(), Value::Null);
}

#[test]
fn with_no_legend_the_cells_say_what_painting_and_erasing_write() {
    let empty = Map::new();
    let eraser = |grid: Value| {
        let slice = ModelSlice::Value { value: grid };
        of(&slice, &empty).eraser()
    };
    // Erase writes the empty value the cells already hold, the first row
    // by row.
    assert_eq!(eraser(json!([["a", ""], ["empty", null]])), json!(""));
    assert_eq!(eraser(json!([["a", "none"], ["", null]])), json!("none"));
    assert_eq!(eraser(json!([[0, -1, 2]])), json!(-1));
    assert_eq!(eraser(json!([["a", null]])), Value::Null);
    // None held: the empty name the tiles' names list, in a map of texts.
    let slice = laid_out(json!({"grid": [["dirt"]], "tile_names": ["dirt", "air"]}));
    assert_eq!(of(&slice, &part_props(json!({}))).eraser(), json!("air"));
    let slice = laid_out(json!({"grid": [[1]], "tile_order": ["dirt", "air"]}));
    assert_eq!(of(&slice, &part_props(json!({}))).eraser(), Value::Null);
    // An empty name is an empty cell, a name in the list its tile.
    let slice = laid_out(json!({"grid": [["dirt", "air", "rock"]], "tile_names": ["air", "dirt"]}));
    let found = of(&slice, &part_props(json!({})));
    assert_eq!(
        looks(&found),
        [Look::Tile(1), Look::Empty, Look::Item("rock".into())]
    );
    // A map of keys writes a tile's key; a set's item of several pictures
    // has no key per tile, so it writes the place.
    let mut keys = item("level", "keys", json!({"cells": [["tile/grass"]]}));
    keys.refs.insert(
        "tiles".into(),
        vec!["tile/grass".into(), "tile/water".into()],
    );
    let slice = ModelSlice::Item { item: keys };
    let palette = of(&slice, &empty).palette(8);
    assert_eq!(palette[1].value, json!("tile/water"));
    let mut sheet = item("level", "sheet", json!({"cells": [["x"]]}));
    sheet
        .refs
        .insert("tiles".into(), vec!["tileset/pond".into()]);
    let mut set = item("tileset", "pond", json!({}));
    for name in ["a.png", "b.png"] {
        set.parts.push(SlicePart::made("tiles", name, "image/png"));
    }
    let linked = ModelSlice::Collection { items: vec![set] };
    let slice = ModelSlice::Item { item: sheet };
    let found = grid_of(
        &slice,
        &Props::new(&empty),
        Some(&linked),
        &FakeHost::default(),
    );
    assert_eq!(found.unwrap().palette(8)[1].value, json!(1));
}

/// A level whose layout is a JSON part.
fn laid_out(layout: serde_json::Value) -> ModelSlice {
    let mut one = item("level", "one", json!({"title": "One"}));
    let mut part = SlicePart::made("layout", "levels/one.json", "application/json");
    part.value = Some(layout);
    one.parts.push(part);
    one.refs.insert("tileset".into(), vec!["tile/grass".into()]);
    ModelSlice::Item { item: one }
}

fn part_props(extra: serde_json::Value) -> Map<String, serde_json::Value> {
    let mut props = Map::new();
    props.insert("part".into(), json!("layout"));
    props.insert("tiles_via_link".into(), json!("tileset"));
    for (key, value) in extra.as_object().unwrap() {
        props.insert(key.clone(), value.clone());
    }
    props
}

fn pond() -> serde_json::Value {
    json!({
        "name": "one",
        "tile_legend": {".": null, "#": "ground", "=": "platform", "note": "not a mark"},
        "tile_order": ["ground", "dirt", "platform"],
        "tiles": ["..=", "#X#"]
    })
}

#[test]
fn a_part_s_rows_of_characters_name_tiles_through_its_legend() {
    let slice = laid_out(pond());
    let map = part_props(json!({}));
    let found = of(&slice, &map);
    assert_eq!(
        found.target,
        Target::Part {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/tiles".into(),
        }
    );
    assert_eq!(found.size(), [2, 3]);
    // Named tiles by the tile order; an unknown character after them.
    assert_eq!(
        looks(&found),
        [
            Look::Empty,
            Look::Empty,
            Look::Tile(2),
            Look::Tile(0),
            Look::Tile(3),
            Look::Tile(0),
        ]
    );
    let palette: Vec<(usize, Value)> = found
        .palette(8)
        .into_iter()
        .map(|swatch| (swatch.tile, swatch.value))
        .collect();
    assert_eq!(palette, [(0, json!("#")), (2, json!("=")), (3, json!("X"))]);
    // Painting rewrites the row with the tile's character.
    assert_eq!(
        found.paint(&[[0, 0]], &json!("#")),
        Some(Mutation::SetPartValue {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/tiles/0".into(),
            value: json!("#.="),
        })
    );
    // Cells in two rows: every row.
    assert_eq!(
        found.paint(&[[0, 0], [1, 1], [0, 0]], &json!("=")),
        Some(Mutation::SetPartValue {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/tiles".into(),
            value: json!(["=.=", "#=#"]),
        })
    );
    assert_eq!(found.eraser(), json!("."));
    // Already so, past the row, or not a character: nothing.
    assert_eq!(found.paint(&[[0, 2]], &json!("=")), None);
    assert_eq!(found.paint(&[[0, 9]], &json!("=")), None);
    assert_eq!(found.paint(&[[9, 0]], &json!("=")), None);
    assert_eq!(found.paint(&[[0, 0]], &json!(1)), None);
    assert_eq!(found.paint(&[[0, 0]], &json!("")), None);
    assert_eq!(found.paint(&[], &json!("=")), None);
}

#[test]
fn a_legend_comes_from_the_data_and_erase_writes_its_empty_value() {
    // The part's legend; numbers are places; a blank needs no legend.
    let legend = json!({"a": 4, "b": "water", "c": true});
    let slice = laid_out(json!({"rows": ["ab .", "c"], "legend": legend}));
    let found = of(&slice, &part_props(json!({})));
    assert_eq!(found.legend.tile("a"), Some(4));
    assert_eq!(found.legend.tile("b"), Some(0));
    assert_eq!(found.legend.tile("c"), None);
    assert_eq!(found.legend.tile(" "), None);
    assert_eq!(found.eraser(), json!("c"));
    // A panel's legend is never read: run 7's repair set `legend: {labels:
    // hidden}`, and the palette's one tile then wrote "labels".
    let names = laid_out(json!({"grid": [["grass", "empty"]], "tile_names": ["grass"]}));
    let found = of(&names, &part_props(json!({"legend": {"labels": "hidden"}})));
    assert!(!found.legend.given);
    assert_eq!(found.palette(8)[0].value, json!("grass"));
    // An item's grid field reads the item's own legend field.
    let field = item(
        "level",
        "two",
        json!({"cells": [[1, 0]], "tile_legend": {"0": "empty", "1": "grass"}}),
    );
    let field = ModelSlice::Item { item: field };
    let found = of(&field, &Map::new());
    assert!(found.legend.given);
    assert_eq!(found.eraser(), json!(0));
    // Run 6's shape: numbers, a legend naming 0 empty. Erase writes 0;
    // a value the legend doesn't name is unknown.
    let slice = laid_out(json!({"grid": [[0, 1, 9]], "legend": {"0": "empty", "1": "grass"}}));
    let found = of(&slice, &part_props(json!({})));
    assert_eq!(found.eraser(), json!(0));
    assert_eq!(looks(&found), [Look::Empty, Look::Tile(0), Look::Unknown]);
    assert_eq!(
        found.paint(&[[0, 2]], &json!(1)),
        Some(Mutation::SetPartValue {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/grid/0/2".into(),
            value: json!(1),
        })
    );
    // Cells of text: the legend's values are written as text; a legend
    // with no empty value erases to null.
    let slice = laid_out(json!({"grid": [["g", null]], "legend": {"g": "grass"}}));
    let found = of(&slice, &part_props(json!({})));
    assert_eq!(found.palette(8)[0].value, json!("g"));
    assert_eq!(found.eraser(), Value::Null);
    assert_eq!(looks(&found), [Look::Tile(0), Look::Empty]);
}

#[test]
fn a_gesture_is_one_change_of_the_cell_its_row_or_every_row() {
    let slice = laid_out(json!([[0, null], [1, 0]]));
    let found = of(&slice, &part_props(json!({})));
    assert_eq!(
        found.paint(&[[0, 1]], &json!(0)),
        Some(Mutation::SetPartValue {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/0/1".into(),
            value: json!(0),
        })
    );
    assert_eq!(
        found.paint(&[[0, 0], [0, 1]], &json!(2)),
        Some(Mutation::SetPartValue {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/0".into(),
            value: json!([2, 2]),
        })
    );
    assert_eq!(
        found.paint(&[[0, 0], [1, 1]], &json!(2)),
        Some(Mutation::SetPartValue {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "".into(),
            value: json!([[2, null], [1, 2]]),
        })
    );
    // Cells that already hold it are left alone.
    assert_eq!(found.paint(&[[0, 0]], &json!(0)), None);
    // An item's field of rows of characters, with no legend: each its own
    // tile, blanks empty.
    let text = item("level", "two", json!({"cells": ["ab", ".a"]}));
    let slice = ModelSlice::Item { item: text };
    let found = of(&slice, &Map::new());
    assert_eq!(found.palette(8).len(), 2);
    assert_eq!(
        found.paint(&[[1, 0]], &json!("b")),
        Some(Mutation::SetField {
            item: "level/two".into(),
            path: "/cells/1".into(),
            value: json!("ba"),
        })
    );
    // A named member; a part with no grid, or none at all.
    let slice = laid_out(json!({"ground": [[1]], "cells": [[2]]}));
    let map = part_props(json!({"cells_from": "ground"}));
    let found = of(&slice, &map);
    let change = found.paint(&[[0, 0]], &json!(5)).unwrap();
    assert_eq!(change.subject(), "level/one");
    let slice = laid_out(json!({"name": "no grid"}));
    assert_eq!(of(&slice, &part_props(json!({}))).size(), [0, 0]);
    let map = part_props(json!({"part": "missing"}));
    let slice = laid_out(pond());
    assert_eq!(of(&slice, &map).size(), [0, 0]);
}

#[test]
fn a_map_draws_its_cells_and_reports_nothing_when_view_only() {
    let mut bench = bench(level());
    bench.region = Some(Region::CellRange {
        row0: 0,
        col0: 0,
        row1: 1,
        col1: 1,
    });
    let mut harness = grid(bench);
    assert!(harness.query_by_label("3 x 2 cells").is_some());
    let at = cell_center(&harness, 0.0, 0.0);
    crate::tests::media_panels::drag(&mut harness, at, at + vec2(20.0, 0.0));
    assert!(harness.state().responses.iter().all(ViewResponse::is_idle));
    // The linked tiles are drawn from their own pictures.
    let drawn = harness.state().host.asked.borrow().clone();
    assert!(drawn.contains(&"tile/grass@content".to_owned()));
    assert!(drawn.contains(&"tile/water@content".to_owned()));
    // Tiny cells draw no marks.
    let small = bench_with(level(), json!({"cell_size": 8}));
    grid(small);
    // A map of keys draws a key's picture from the tile asset.
    let keys = item("level", "keys", json!({"cells": [["tile/sand"]]}));
    let mut bench = bench_with(
        ModelSlice::Item { item: keys },
        json!({"tile_asset": "art"}),
    );
    bench
        .host
        .images
        .insert("tile/sand@art".into(), egui::TextureId::Managed(4));
    let harness = view_harness(TileGrid, bench, vec2(400.0, 400.0));
    let drawn = harness.state().host.asked.borrow().clone();
    assert!(drawn.contains(&"tile/sand@art".to_owned()));
}

#[test]
fn an_atlas_tile_is_drawn_from_its_cell_of_the_sheet() {
    let mut level = item("level", "one", json!({"cells": [[0, 1]]}));
    level
        .refs
        .insert("tiles".into(), vec!["tileset/pond".into()]);
    let mut set = item("tileset", "pond", json!({"tile_size": "16x16"}));
    set.parts
        .push(SlicePart::made("tiles", "pond.png", "image/png"));
    let mut bench = bench(ModelSlice::Item { item: level });
    bench.linked = Some(ModelSlice::Collection { items: vec![set] });
    bench
        .host
        .sizes
        .insert("tileset/pond@tiles".into(), [32, 16]);
    bench
        .host
        .images
        .insert("tileset/pond@tiles".into(), egui::TextureId::Managed(9));
    let harness = view_harness(TileGrid, bench, vec2(400.0, 400.0));
    assert!(harness.query_by_label("2 x 1 cells").is_some());
    let drawn = harness.state().host.asked.borrow().clone();
    let sheet = drawn
        .iter()
        .filter(|one| *one == "tileset/pond@tiles")
        .count();
    assert!(sheet >= 2, "{drawn:?}");
}

fn painting(slice: ModelSlice, state: Value) -> egui_kittest::Harness<'static, ViewBench> {
    let mut bench = bench(slice);
    bench.needs.cells = true;
    bench.state = state;
    grid(bench)
}

fn painted(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<Vec<[u32; 2]>> {
    harness
        .state()
        .responses
        .iter()
        .filter(|r| !r.cells.is_empty())
        .map(|r| r.cells.clone())
        .collect()
}

#[test]
fn a_press_is_reported_once_when_it_ends() {
    let mut harness = painting(level(), json!({"ink": 1}));
    let at = cell_center(&harness, 1.0, 2.0);
    harness.hover_at(at);
    harness.drag_at(at);
    harness.run_ok();
    // Held down: drawn painted, not reported yet.
    assert!(painted(&harness).is_empty());
    harness.drop_at(at);
    harness.run_ok();
    assert_eq!(painted(&harness), [vec![[1, 2]]]);
    // Past the last cell, nothing.
    harness.state_mut().responses.clear();
    let past = cell_center(&harness, 1.0, 6.0);
    harness.hover_at(past);
    harness.drag_at(past);
    harness.run_ok();
    harness.drop_at(past);
    harness.run_ok();
    assert!(painted(&harness).is_empty());
}

#[test]
fn a_drag_over_cells_is_reported_once_with_each_cell_in_order() {
    let mut harness = painting(level(), json!({"ink": "erase"}));
    let from = cell_center(&harness, 0.0, 0.0);
    let to = cell_center(&harness, 0.0, 2.0);
    crate::tests::media_panels::drag(&mut harness, from, to);
    assert_eq!(painted(&harness), [vec![[0, 0], [0, 1], [0, 2]]]);
    // The painted cells stay drawn painted until the map shows the
    // change; the item moving on lets them go.
    let mut moved = level();
    if let ModelSlice::Item { item } = &mut moved {
        item.version += 1;
    }
    harness.state_mut().slice = moved;
    harness.run_ok();
    let key = egui::Id::unique("view").with("painting");
    assert!(
        harness
            .ctx
            .data(|data| data.get_temp::<Painting>(key))
            .is_none()
    );
    // A press a moment later is a gesture of its own.
    harness.state_mut().responses.clear();
    let at = cell_center(&harness, 1.0, 0.0);
    harness.hover_at(at);
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    assert_eq!(painted(&harness), [vec![[1, 0]]]);
}

#[test]
fn a_change_the_map_never_shows_is_let_go_after_a_while() {
    let mut harness = painting(level(), json!({"ink": [1]}));
    let at = cell_center(&harness, 0.0, 1.0);
    harness.hover_at(at);
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    assert_eq!(painted(&harness), [vec![[0, 1]]]);
    let key = egui::Id::unique("view").with("painting");
    let kept = harness.ctx.data(|data| data.get_temp::<Painting>(key));
    assert!(kept.is_some_and(|painting| painting.ended.is_some()));
    // Long after: let go.
    harness.ctx.data_mut(|data| {
        data.insert_temp(
            key,
            Painting {
                cells: vec![[0, 1]],
                ended: Some(-PAINTED_FOR * 2.0),
                version: Some(1),
            },
        )
    });
    harness.run_ok();
    assert!(
        harness
            .ctx
            .data(|data| data.get_temp::<Painting>(key))
            .is_none()
    );
}

#[test]
fn a_click_pressed_and_let_go_in_one_frame_is_one_gesture() {
    let mut harness = painting(level(), json!({"ink": 0}));
    let at = cell_center(&harness, 1.0, 1.0);
    harness.hover_at(at);
    harness.run_ok();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run_ok();
    assert_eq!(painted(&harness), [vec![[1, 1]]]);
    // A click with no pointer (a screen reader's) paints nothing.
    harness.state_mut().responses.clear();
    harness.get_by_role_and_label(Role::Image, MAP).click();
    harness.run_ok();
    assert!(painted(&harness).is_empty());
}

#[test]
fn a_drag_selects_cells_or_pans() {
    let mut bench = bench(level());
    bench.needs.cells = true;
    bench.needs.region = true;
    bench.state = json!({"tool": "select"});
    let mut harness = grid(bench);
    let from = cell_center(&harness, 1.0, 2.0);
    let to = cell_center(&harness, 0.0, 1.0);
    crate::tests::media_panels::drag(&mut harness, from, to);
    let picked = harness
        .state()
        .responses
        .iter()
        .find_map(|r| r.region.clone());
    assert_eq!(
        picked,
        Some(Region::CellRange {
            row0: 0,
            col0: 1,
            row1: 1,
            col1: 2
        })
    );
    let mut bench = self::bench(level());
    bench.needs.navigate = true;
    let mut harness = grid(bench);
    let from = cell_center(&harness, 0.0, 0.0);
    crate::tests::media_panels::drag(&mut harness, from, from + vec2(20.0, 20.0));
    assert!(harness.state().responses.iter().any(|r| r.pan.is_some()));
}

#[test]
fn empty_pending_and_wrong_slices_say_so() {
    let harness = grid(bench(ModelSlice::Pending));
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = grid(bench(ModelSlice::Collection { items: vec![] }));
    assert!(
        harness
            .query_by_label("view.tile_grid cannot show a list of items")
            .is_some()
    );
    let harness = grid(bench(ModelSlice::Value { value: json!([[]]) }));
    assert!(harness.query_by_label("Nothing here").is_some());
    // A layout kept in a part not made yet says so; a made one that is
    // empty, the panel's hint.
    let bare = ModelSlice::Item {
        item: item("level", "two", json!({})),
    };
    let harness = grid(bench_with(bare, json!({"part": "layout"})));
    assert!(harness.query_by_label(crate::media::NOT_MADE).is_some());
    let mut made = item("level", "three", json!({}));
    made.parts.push(SlicePart::made(
        "layout",
        "levels/three.json",
        "application/json",
    ));
    let harness = grid(bench_with(
        ModelSlice::Item { item: made },
        json!({"part": "layout"}),
    ));
    assert!(harness.query_by_label("Nothing here").is_some());
}

#[test]
fn cells_panned_out_of_the_well_are_not_drawn() {
    let mut bench = bench(level());
    bench.state = json!({"pan": [-2000.0, 0.0], "zoom": 1.0});
    let harness = grid(bench);
    assert!(harness.query_by_label(MAP).is_some());
}

#[test]
fn a_legend_listing_its_tiles_by_id_erases_to_its_empty_id() {
    // Live run 9's level: a legend of tiles by id, its last entry the
    // empty one; the grid holds ids.
    let legend = json!([
        {"id": "sky", "file": "art/tiles/t-1.png", "kind": "background"},
        {"id": "dirt", "file": "art/tiles/t-2.png", "kind": "solid"},
        {"id": "empty", "file": null, "kind": "empty"}
    ]);
    let slice = laid_out(json!({"grid": [["sky", "dirt"], ["dirt", "dirt"]], "legend": legend}));
    let found = of(&slice, &part_props(json!({})));
    assert_eq!(found.eraser(), json!("empty"));
    assert_eq!(looks(&found)[..2], [Look::Tile(0), Look::Tile(1)]);
    // An entry kept empty by its kind, whatever its id.
    let legend = json!([{"id": "sky"}, {"id": "void", "kind": "empty"}, {"name": "dirt"}, 7]);
    let slice = laid_out(json!({"grid": [["dirt", "void"]], "legend": legend}));
    let found = of(&slice, &part_props(json!({})));
    assert_eq!(found.eraser(), json!("void"));
    assert_eq!(looks(&found), [Look::Tile(1), Look::Empty]);
    // A legend that is neither, or a list naming no id, is none.
    for legend in [json!("sky, dirt"), json!([1, {"kind": "empty"}])] {
        let slice = laid_out(json!({"grid": [["dirt", 0]], "legend": legend}));
        assert_eq!(of(&slice, &part_props(json!({}))).eraser(), Value::Null);
    }
}

#[test]
fn a_legend_of_plain_names_names_every_tile_of_a_set_with_no_pictures() {
    // Live run 12's level: its tile legend a list of names, its cells
    // those names or "empty", its tile set made with no pictures yet. The
    // set stood in as one tile, so the palette offered one swatch that
    // wrote the set's key.
    let mut slice = laid_out(json!({
        "tile_legend": ["grass-top", "dirt", "stone-platform"],
        "empty_cell": "empty",
        "grid": [["empty", "stone-platform"], ["grass-top", "dirt"]],
    }));
    if let ModelSlice::Item { item } = &mut slice {
        item.refs
            .insert("tileset".into(), vec!["tileset/pond-bank".into()]);
    }
    let set = item("tileset", "pond-bank", json!({"tile_size": 16}));
    let linked = ModelSlice::Collection { items: vec![set] };
    let props = part_props(json!({}));
    let found = grid_of(
        &slice,
        &Props::new(&props),
        Some(&linked),
        &FakeHost::default(),
    )
    .unwrap();
    let palette: Vec<(Value, Option<String>)> = found
        .palette(8)
        .into_iter()
        .map(|one| (one.value, one.name))
        .collect();
    assert_eq!(
        palette,
        [
            (json!("grass-top"), Some("grass-top".to_owned())),
            (json!("dirt"), Some("dirt".to_owned())),
            (json!("stone-platform"), Some("stone-platform".to_owned())),
        ]
    );
    assert_eq!(
        looks(&found),
        [Look::Empty, Look::Tile(2), Look::Tile(0), Look::Tile(1)]
    );
    assert_eq!(found.eraser(), json!("empty"));
    // Its empty name is no tile.
    let slice = laid_out(json!({"tile_legend": ["empty", "dirt"], "grid": [["dirt"]]}));
    let names: Vec<Option<String>> = of(&slice, &part_props(json!({})))
        .palette(8)
        .into_iter()
        .map(|one| one.name)
        .collect();
    assert_eq!(names, [Some("dirt".to_owned())]);
}

#[test]
fn a_hovered_cell_says_its_tiles_name_and_what_stands_on_it() {
    let slice = laid_out(json!({
        "tile_legend": ["grass-top", "dirt"],
        "grid": [["empty", "dirt", "lava"], ["grass-top"]],
        "start": {"x": 0, "y": 0},
        "goal": {"x": 1, "y": 0},
    }));
    let found = of(&slice, &part_props(json!({})));
    assert_eq!(found.tip([0, 0]).as_deref(), Some("Start"));
    assert_eq!(found.tip([0, 1]).as_deref(), Some("dirt · Goal"));
    assert_eq!(found.tip([0, 2]).as_deref(), Some("lava"));
    assert_eq!(found.tip([1, 0]).as_deref(), Some("grass-top"));
    // Past a short row's end, and an empty cell, say nothing.
    assert_eq!(found.tip([1, 2]), None);
    let slice = laid_out(json!({"grid": [["empty", 3]]}));
    let found = of(&slice, &part_props(json!({})));
    assert_eq!(found.tip([0, 0]), None);
    // A tile with no name says what its cell holds.
    assert_eq!(found.tip([0, 1]).as_deref(), Some("3"));
}
