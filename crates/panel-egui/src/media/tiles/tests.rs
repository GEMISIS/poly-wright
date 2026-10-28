use egui::{Role, vec2};
use egui_kittest::kittest::Queryable;
use serde_json::{Map, json};

use super::*;
use crate::tests::{FakeHost, ViewBench, item, view_harness};
use panel_spec::slice::Mutation;

const MAP: &str = "Tile map, 3 x 2 cells";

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

fn grid(bench: ViewBench) -> egui_kittest::Harness<'static, ViewBench> {
    view_harness(TileGrid, bench, vec2(400.0, 400.0))
}

fn cell_center(harness: &egui_kittest::Harness<'static, ViewBench>, row: f32, col: f32) -> Pos2 {
    let rect = harness.get_by_role_and_label(Role::Image, MAP).rect();
    rect.min + vec2((col + 0.5) * CELL, (row + 0.5) * CELL)
}

fn cells(grid: &Grid<'_>) -> usize {
    match &grid.rows {
        Rows::Cells(rows) => rows.len(),
        Rows::Text(rows, _) => rows.len(),
    }
}

fn field_target(item: &str, path: &str) -> Target {
    Target::Field {
        item: item.into(),
        path: path.into(),
    }
}

#[test]
fn grids_come_from_an_items_field_a_field_or_a_value() {
    let empty = Map::new();
    let props = Props::new(&empty);
    let slice = level();
    let found = grid_of(&slice, &props).unwrap();
    assert_eq!(found.target, field_target("level/one", "/cells"));
    assert_eq!(cells(&found), 2);
    assert_eq!(found.tiles.len(), 2);
    let field = ModelSlice::Field {
        item: "level/one".into(),
        path: "/rows".into(),
        value: json!([[1, 2], 3]),
    };
    let found = grid_of(&field, &props).unwrap();
    assert_eq!(found.target, field_target("level/one", "/rows"));
    assert_eq!(found.size(), [2, 2]);
    assert_eq!(found.width(1), 0);
    let value = ModelSlice::Value {
        value: json!([[3]]),
    };
    let found = grid_of(&value, &props).unwrap();
    assert_eq!(found.target, Target::Nowhere);
    assert_eq!(found.paint([0, 0], Some(1)), None);
    assert!(grid_of(&ModelSlice::Pending, &props).is_none());
    let mut named = Map::new();
    named.insert("cells_from".into(), json!("ground"));
    named.insert("tiles_via_link".into(), json!("set"));
    let found = grid_of(&slice, &Props::new(&named)).unwrap();
    assert!(cells(&found) == 0 && found.tiles.is_empty());
}

/// A level whose layout is a JSON part: rows of characters, a legend
/// naming tiles, and a tile order.
fn laid_out(layout: serde_json::Value) -> ModelSlice {
    let mut one = item("level", "one", json!({"title": "One"}));
    let mut part =
        panel_spec::slice::SlicePart::made("layout", "levels/one.json", "application/json");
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
    let found = grid_of(&slice, &Props::new(&map)).unwrap();
    assert_eq!(
        found.target,
        Target::Part {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/tiles".into(),
        }
    );
    assert_eq!(found.size(), [2, 3]);
    let Rows::Text(_, legend) = &found.rows else {
        panic!("{:?}", found.rows)
    };
    // Named tiles by the tile order; an unknown character after them.
    assert_eq!(legend.tile('#'), Some(0));
    assert_eq!(legend.tile('='), Some(2));
    assert_eq!(legend.tile('X'), Some(3));
    assert_eq!(legend.tile('.'), None);
    assert_eq!(legend.tiles(), [(0, '#'), (2, '='), (3, 'X')]);
    let tiles = Tiles::new(found.tiles);
    assert_eq!(
        found.shown(&tiles, 1, 0),
        Some(Shown {
            tile: 0,
            key: Some("tile/grass"),
            mark: Some('#'),
        })
    );
    assert_eq!(found.shown(&tiles, 0, 0), None);
    assert_eq!(
        found.palette(8),
        [(0, Some('#')), (2, Some('=')), (3, Some('X'))]
    );
    // Painting rewrites the row with the tile's character.
    assert_eq!(
        found.paint([0, 0], Some(0)),
        Some(Mutation::SetPartValue {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/tiles/0".into(),
            value: json!("#.="),
        })
    );
    assert_eq!(
        found.paint([1, 1], None).map(|m| m.subject().to_owned()),
        Some("level/one".to_owned())
    );
    // Already so, past the row, or a tile with no character: nothing.
    assert_eq!(found.paint([0, 2], Some(2)), None);
    assert_eq!(found.paint([0, 9], Some(2)), None);
    assert_eq!(found.paint([9, 0], Some(2)), None);
    assert_eq!(found.paint([0, 0], Some(7)), None);
}

#[test]
fn a_legend_comes_from_the_props_numbers_or_names_and_blanks_are_empty() {
    // The props' legend wins; numbers are places; a blank needs no legend.
    let slice = laid_out(json!({"rows": ["ab .", "c"]}));
    let map = part_props(json!({"legend": {"a": 4, "b": "water", "c": true}}));
    let found = grid_of(&slice, &Props::new(&map)).unwrap();
    let Rows::Text(_, legend) = &found.rows else {
        panic!()
    };
    assert_eq!(legend.tile('a'), Some(4));
    assert_eq!(legend.tile('b'), Some(0));
    assert_eq!(legend.tile('c'), None);
    assert_eq!(legend.tile(' '), None);
    // Erase writes the first empty character the legend has, else a dot.
    assert_eq!(legend.mark(None), Some('c'));
    assert_eq!(Legend::default().mark(None), Some('.'));
    assert_eq!(Legend::default().mark(Some(1)), None);
    // A part that is a list of rows, of lists.
    let slice = laid_out(json!([[0, null], [1, 0]]));
    let found = grid_of(&slice, &Props::new(&part_props(json!({})))).unwrap();
    assert_eq!(
        found.paint([0, 1], Some(0)),
        Some(Mutation::SetPartValue {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/0/1".into(),
            value: json!(0),
        })
    );
    assert_eq!(found.paint([0, 0], Some(0)), None);
    assert_eq!(found.paint([0, 9], Some(0)), None);
    assert_eq!(found.paint([9, 0], Some(0)), None);
    assert_eq!(found.palette(8).len(), 1);
    // An item's field of rows of characters, with no legend: each its own
    // tile, blanks empty.
    let text = item("level", "two", json!({"cells": ["ab", ".a"]}));
    let slice = ModelSlice::Item { item: text };
    let empty = Map::new();
    let found = grid_of(&slice, &Props::new(&empty)).unwrap();
    assert_eq!(found.palette(8), [(0, Some('a')), (1, Some('b'))]);
    assert_eq!(
        found.paint([1, 0], Some(1)),
        Some(Mutation::SetField {
            item: "level/two".into(),
            path: "/cells/1".into(),
            value: json!("ba"),
        })
    );
    // A named member; a part with no grid, or none at all.
    let slice = laid_out(json!({"ground": [[1]], "cells": [[2]]}));
    let map = part_props(json!({"cells_from": "ground"}));
    let found = grid_of(&slice, &Props::new(&map)).unwrap();
    assert_eq!(found.paint([0, 0], None).unwrap().subject(), "level/one");
    let slice = laid_out(json!({"name": "no grid"}));
    let found = grid_of(&slice, &Props::new(&part_props(json!({})))).unwrap();
    assert_eq!(found.size(), [0, 0]);
    let map = part_props(json!({"part": "missing"}));
    let slice = laid_out(pond());
    let found = grid_of(&slice, &Props::new(&map)).unwrap();
    assert_eq!(found.size(), [0, 0]);
}

#[test]
fn a_part_s_tile_map_draws_its_characters() {
    let mut bench = bench(laid_out(pond()));
    bench = bench.props(serde_json::Value::Object(part_props(json!({}))));
    let harness = grid(bench);
    assert!(harness.query_by_label("3 x 2 cells").is_some());
}

#[test]
fn cells_name_tiles_by_place_or_key() {
    let tiles = vec!["tile/grass".to_owned()];
    assert_eq!(
        Tiles::new(&tiles).of(&json!(0)),
        Some((0, Some("tile/grass")))
    );
    assert_eq!(Tiles::new(&tiles).of(&json!(3)), Some((3, None)));
    assert_eq!(Tiles::new(&tiles).of(&json!(-1)), None);
    assert_eq!(Tiles::new(&tiles).of(&json!(1.5)), None);
    assert_eq!(
        Tiles::new(&tiles).of(&json!("tile/grass")),
        Some((0, Some("tile/grass")))
    );
    assert_eq!(
        Tiles::new(&tiles).of(&json!("tile/sand")),
        Some((1, Some("tile/sand")))
    );
    assert_eq!(Tiles::new(&tiles).of(&json!(null)), None);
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
    // Tiny cells draw no numbers.
    let small = bench_with(level(), json!({"cell_size": 8}));
    grid(small);
}

fn bench_with(slice: ModelSlice, props: serde_json::Value) -> ViewBench {
    bench(slice).props(props)
}

#[test]
fn painting_reports_the_cell_under_the_pointer() {
    let mut bench = bench(level());
    bench.needs.cells = true;
    let mut harness = grid(bench);
    let at = cell_center(&harness, 1.0, 2.0);
    harness.get_by_role_and_label(Role::Image, MAP);
    harness.hover_at(at);
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    let painted = harness.state().responses.iter().find_map(|r| r.cell);
    assert_eq!(painted, Some([1, 2]));
    // Past the last cell, nothing.
    harness.state_mut().responses.clear();
    let past = cell_center(&harness, 1.0, 6.0);
    harness.hover_at(past);
    harness.drag_at(past);
    harness.run_ok();
    harness.drop_at(past);
    harness.run_ok();
    assert!(harness.state().responses.iter().all(|r| r.cell.is_none()));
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
    made.parts.push(panel_spec::slice::SlicePart::made(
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
