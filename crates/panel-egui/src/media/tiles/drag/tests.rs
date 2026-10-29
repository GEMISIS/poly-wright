use egui::{Pos2, Role, vec2};
use egui_kittest::kittest::Queryable;
use panel_spec::slice::{ModelSlice, SlicePart};
use serde_json::{Value, json};

use crate::media::tiles::{CELL, TileGrid};
use crate::tests::{ViewBench, item, view_harness};
use crate::view::MarkerMove;

const MAP: &str = "Tile map, 4 x 3 cells; on it: Flies 1, Goal 1";

/// A level whose layout part places a fly and a goal as bare cells.
fn level() -> ModelSlice {
    let mut one = item("level", "one", json!({"title": "One"}));
    let mut part = SlicePart::made("layout", "levels/one.json", "application/json");
    part.value = Some(json!({
        "rows": [[0, 0, 0, 0], [0, 0, 0, 0], [1, 1, 1, 1]],
        "flies": [[1, 0]],
        "goal": [3, 1],
    }));
    one.parts.push(part);
    ModelSlice::Item { item: one }
}

fn harness(state: Value) -> egui_kittest::Harness<'static, ViewBench> {
    let mut bench = ViewBench::new(level());
    bench.props.insert("part".into(), json!("layout"));
    bench.needs.cells = true;
    bench.state = state;
    view_harness(TileGrid, bench, vec2(400.0, 400.0))
}

fn center(harness: &egui_kittest::Harness<'static, ViewBench>, row: f32, col: f32) -> Pos2 {
    let rect = harness.get_by_role_and_label(Role::Image, MAP).rect();
    rect.min + vec2((col + 0.5) * CELL, (row + 0.5) * CELL)
}

fn moves(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<MarkerMove> {
    let responses = &harness.state().responses;
    responses.iter().filter_map(|r| r.marker.clone()).collect()
}

fn painted(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<Vec<[u32; 2]>> {
    let responses = &harness.state().responses;
    let cells = responses.iter().filter(|r| !r.cells.is_empty());
    cells.map(|r| r.cells.clone()).collect()
}

#[test]
fn dragging_a_marker_moves_it_once_and_paints_nothing() {
    let mut harness = harness(json!({"ink": 1}));
    let from = center(&harness, 0.0, 1.0);
    let to = center(&harness, 1.0, 3.0);
    crate::tests::media_panels::drag(&mut harness, from, to);
    assert_eq!(
        moves(&harness),
        [MarkerMove {
            pointer: "/flies/0".into(),
            to: [1, 3]
        }]
    );
    assert!(painted(&harness).is_empty());
    // Drawn where it was dropped until the map shows the move; the item
    // moving on lets it go.
    let key = egui::Id::unique("view").with("marker");
    let held = |harness: &egui_kittest::Harness<'static, ViewBench>| {
        harness.ctx.data(|data| data.get_temp::<super::Held>(key))
    };
    assert_eq!(held(&harness).unwrap().over, [1, 3]);
    // A fly gone from the map before it shows the move is drawn nowhere.
    let mut gone = level();
    if let ModelSlice::Item { item } = &mut gone {
        item.parts[0].value.as_mut().unwrap()["flies"] = json!([]);
    }
    harness.state_mut().slice = gone;
    harness.run_ok();
    assert!(held(&harness).is_some());
    let mut moved = level();
    if let ModelSlice::Item { item } = &mut moved {
        item.version += 1;
    }
    harness.state_mut().slice = moved;
    harness.run_ok();
    assert!(held(&harness).is_none());
}

#[test]
fn a_press_let_go_where_it_started_paints_with_a_tile_in_hand() {
    let mut harness = harness(json!({"ink": 1}));
    let at = center(&harness, 1.0, 3.0);
    harness.hover_at(at);
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    assert!(moves(&harness).is_empty());
    assert_eq!(painted(&harness), [vec![[1, 3]]]);
    // With nothing in hand, it does nothing.
    let mut harness = self::harness(json!({"tool": "select"}));
    harness.hover_at(at);
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
    assert!(moves(&harness).is_empty() && painted(&harness).is_empty());
}

#[test]
fn a_drag_from_a_bare_cell_paints_over_markers() {
    let mut harness = harness(json!({"ink": 1}));
    let from = center(&harness, 0.0, 0.0);
    let to = center(&harness, 0.0, 2.0);
    crate::tests::media_panels::drag(&mut harness, from, to);
    assert!(moves(&harness).is_empty());
    assert_eq!(painted(&harness), [vec![[0, 0], [0, 1], [0, 2]]]);
}
