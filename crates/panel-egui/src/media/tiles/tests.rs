use egui::{Role, vec2};
use egui_kittest::kittest::Queryable;
use serde_json::{Map, json};

use super::*;
use crate::tests::{FakeHost, ViewBench, item, view_harness};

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

#[test]
fn grids_come_from_an_items_field_a_field_or_a_value() {
    let empty = Map::new();
    let props = Props::new(&empty);
    let slice = level();
    let found = grid_of(&slice, &props).unwrap();
    assert_eq!(found.path, "/cells");
    assert_eq!(found.cells.len(), 2);
    assert_eq!(found.tiles.len(), 2);
    let field = ModelSlice::Field {
        item: "level/one".into(),
        path: "/rows".into(),
        value: json!([[1, 2], "not a row"]),
    };
    let found = grid_of(&field, &props).unwrap();
    assert_eq!(found.path, "/rows");
    assert!(found.cells[1].is_empty());
    let value = ModelSlice::Value {
        value: json!([[3]]),
    };
    assert_eq!(grid_of(&value, &props).unwrap().path, "");
    assert!(grid_of(&ModelSlice::Pending, &props).is_none());
    let mut named = Map::new();
    named.insert("cells_from".into(), json!("ground"));
    named.insert("tiles_via_link".into(), json!("set"));
    let found = grid_of(&slice, &Props::new(&named)).unwrap();
    assert!(found.cells.is_empty() && found.tiles.is_empty());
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
}

#[test]
fn cells_panned_out_of_the_well_are_not_drawn() {
    let mut bench = bench(level());
    bench.state = json!({"pan": [-2000.0, 0.0], "zoom": 1.0});
    let harness = grid(bench);
    assert!(harness.query_by_label(MAP).is_some());
}
