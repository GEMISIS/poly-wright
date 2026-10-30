use egui::{Role, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::EditPolicy;
use panel_spec::contract::Contract;
use panel_spec::slice::{Mutation, SliceItem};
use serde_json::{Map, json};

use super::*;
use crate::media::tileset::Picture;
use crate::tests::contracts::{
    LAYOUT, POND_TILES, SET, SHEET, incomplete, level, old_pond_map, pond_map, spec, tile_set,
};
use crate::tests::{FakeHost, ViewBench, item, view_harness};

/// What the field grid's map is called.
const MAP: &str = "Tile map, 4 x 3 cells";

/// The set, as the level's tile link resolves it.
fn linked() -> ModelSlice {
    ModelSlice::Collection {
        items: vec![tile_set()],
    }
}

/// A host whose set's sheet is `size` big, its picture there.
fn host(size: [u32; 2]) -> FakeHost {
    let mut host = FakeHost::default();
    host.sizes.insert(format!("{SET}@{SHEET}"), size);
    host.images
        .insert(format!("{SET}@{SHEET}"), egui::TextureId::Managed(9));
    host
}

/// The part's props.
fn part_props() -> Map<String, Value> {
    let Value::Object(props) = json!({"part": LAYOUT}) else {
        unreachable!()
    };
    props
}

/// The level's map, read with the set linked and its sheet `size` big.
fn read_with<'a>(slice: &'a ModelSlice, props: &Map<String, Value>, size: [u32; 2]) -> Read<'a> {
    grid_of(slice, &Props::new(props), Some(&linked()), &host(size)).unwrap()
}

/// The level with `map`, read as a part with a cut sheet.
fn map_of(slice: &ModelSlice) -> Grid<'_> {
    read_with(slice, &part_props(), [128, 16]).unwrap()
}

/// The level with `map`, unreadable.
fn unreadable(slice: &ModelSlice) -> Unreadable {
    read_with(slice, &part_props(), [128, 16]).unwrap_err()
}

fn pond() -> ModelSlice {
    ModelSlice::Item {
        item: level(Some(pond_map())),
    }
}

/// The link a field grid's level links its set through, which only the
/// `tiles_via_link` prop names ([`via`]).
const VIA: &str = "tiles";

/// A level whose `cells` field is run 14's grid, linked to the set
/// through [`VIA`].
fn field_level() -> ModelSlice {
    let grid = pond_map()["grid"].clone();
    let mut one = item("level", "two", json!({"cells": grid}));
    one.refs.insert(VIA.into(), vec![SET.into()]);
    ModelSlice::Item { item: one }
}

/// The props that name a field grid's link.
fn via() -> Value {
    json!({"tiles_via_link": VIA})
}

/// [`via`], as a view's props.
fn via_props() -> Map<String, Value> {
    let Value::Object(props) = via() else {
        unreachable!()
    };
    props
}

fn looks(grid: &Grid<'_>) -> Vec<Look> {
    let [rows, cols] = grid.size();
    (0..rows)
        .flat_map(|row| (0..cols).map(move |col| (row, col)))
        .map(|(row, col)| grid.look(row, col))
        .collect()
}

fn bench(slice: ModelSlice, props: Value, size: [u32; 2]) -> ViewBench {
    let mut bench = ViewBench::new(slice).props(props);
    bench.host = host(size);
    bench.linked = Some(linked());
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
fn a_tile_map_part_reads_as_its_one_shape() {
    let slice = pond();
    let found = map_of(&slice);
    assert_eq!(found.size(), [3, 4]);
    assert_eq!(
        found.target,
        Target::Part {
            item: "level/one".into(),
            slot: LAYOUT.into()
        }
    );
    let sheet = found.sheet.as_ref().unwrap();
    assert_eq!(sheet.picture, Picture::Cut);
    assert_eq!(sheet.id(), "pond");
    assert_eq!(found.note, None);
    assert_eq!(
        looks(&found)[..6],
        [
            Look::Empty,
            Look::Empty,
            Look::Tile(7),
            Look::Empty,
            Look::Tile(0),
            Look::Tile(0),
        ]
    );
    // The palette is the sheet's tiles in order, each writing its name.
    let palette = found.palette();
    let names: Vec<&str> = palette.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, POND_TILES);
    assert_eq!(palette[3].value, json!("wood-platform"));
    assert_eq!(palette[3].label(), "Tile wood-platform");
    // What stands on it is its own entities, by kind.
    let on: Vec<(&str, [usize; 2])> = found
        .entities
        .iter()
        .map(|one| (one.label.as_str(), one.cell))
        .collect();
    assert_eq!(on, [("start", [0, 0]), ("fly", [0, 2]), ("goal", [0, 3])]);
    assert_eq!(found.tip([0, 2]).as_deref(), Some("flower · fly"));
    assert_eq!(found.tip([1, 0]).as_deref(), Some("grass-top"));
    assert_eq!(found.tip([0, 1]), None);
    assert_eq!(found.name(9, 9), None);
    assert_eq!(found.name(0, 9), None);
}

#[test]
fn an_old_shaped_map_is_invalid_never_reinterpreted() {
    let slice = ModelSlice::Item {
        item: level(Some(old_pond_map())),
    };
    let found = unreadable(&slice);
    assert!(!found.is_unmade());
    let at: Vec<&str> = found.errors.iter().map(|e| e.pointer.as_str()).collect();
    assert!(!at.is_empty());
    // Started over, it is an empty map of its spec's size on the set.
    let empty = json!({"width": 4, "height": 3, "tileset": "pond",
        "grid": [[null, null, null, null], [null, null, null, null], [null, null, null, null]],
        "entities": []});
    assert_eq!(
        found.start.as_deref(),
        Some(&Mutation::SetPartValue {
            item: "level/one".into(),
            slot: LAYOUT.into(),
            path: String::new(),
            value: empty,
        })
    );
    // A name the set doesn't have is a problem too.
    let mut lava = pond_map();
    lava["grid"][0][0] = json!("lava");
    let slice = ModelSlice::Item {
        item: level(Some(lava)),
    };
    let found = unreadable(&slice);
    assert!(found.errors.iter().any(|e| e.pointer == "/grid/0/0"));
    // As is a file that isn't JSON.
    let mut item = level(Some(json!(null)));
    item.parts[0].value = None;
    let slice = ModelSlice::Item { item };
    assert_eq!(
        unreadable(&slice).errors[0].actual,
        "a file that isn't JSON"
    );
}

#[test]
fn an_invalid_map_shows_its_problems_and_offers_to_start_over() {
    let slice = ModelSlice::Item {
        item: level(Some(old_pond_map())),
    };
    let mut bench = bench(slice.clone(), json!({"part": LAYOUT}), [128, 16]);
    bench.needs.cells = true;
    let mut harness = grid(bench);
    assert!(harness.query_by_label(INVALID_MAP).is_some());
    // Its first three problems, and how many more.
    let lines = harness.query_all_by_label_contains("at ").count();
    assert_eq!(lines, states::MAX_REASONS);
    assert!(harness.query_by_label_contains(" more").is_some());
    assert!(
        harness
            .query_by_label(&format!("or {}", states::ASK_AGENT))
            .is_some()
    );
    harness.get_by_label(START_EMPTY).click();
    harness.run_ok();
    assert!(harness.state().responses.iter().any(|r| r.fix));
    // Where it can't be painted it offers nothing to press.
    let harness = grid(bench_of(slice.clone(), false));
    assert!(harness.query_by_label(START_EMPTY).is_none());
    assert!(
        harness
            .query_by_label(&format!("You can {}", states::ASK_AGENT))
            .is_some()
    );
    // Locked, the start is there but off.
    let mut locked = level(Some(old_pond_map()));
    locked.policy = EditPolicy::Locked;
    let harness = grid(bench_of(ModelSlice::Item { item: locked }, true));
    assert!(
        harness
            .get_by_label(START_EMPTY)
            .accesskit_node()
            .is_disabled()
    );
}

fn bench_of(slice: ModelSlice, cells: bool) -> ViewBench {
    let mut bench = bench(slice, json!({"part": LAYOUT}), [128, 16]);
    bench.needs.cells = cells;
    bench
}

#[test]
fn a_part_with_no_contract_another_or_an_incomplete_spec_is_invalid() {
    let mut none = level(Some(pond_map()));
    none.specs.clear();
    let slice = ModelSlice::Item { item: none };
    let found = unreadable(&slice);
    assert!(found.errors[0].actual.contains("names no contract"));
    assert_eq!(found.start, None);
    let mut other = level(Some(pond_map()));
    other
        .specs
        .insert(LAYOUT.into(), spec(Contract::TileSheet, json!({})));
    let slice = ModelSlice::Item { item: other };
    assert!(unreadable(&slice).errors[0].actual.contains("tile_sheet@1"));
    let mut partial = level(Some(pond_map()));
    partial
        .specs
        .insert(LAYOUT.into(), incomplete(Contract::TileMap, "width"));
    let slice = ModelSlice::Item { item: partial };
    let found = unreadable(&slice);
    assert_eq!(found.errors[0].pointer, "/width");
    assert_eq!(found.start, None);
    // A spec with no parameters, or of the wrong form.
    let mut bare = level(Some(pond_map()));
    bare.specs
        .insert(LAYOUT.into(), spec(Contract::TileMap, Value::Null));
    let slice = ModelSlice::Item { item: bare };
    assert_eq!(
        unreadable(&slice).errors[0].expected,
        "a complete tile_map@1 spec"
    );
    let mut odd = level(Some(pond_map()));
    odd.specs.insert(
        LAYOUT.into(),
        spec(Contract::TileMap, json!({"width": "wide"})),
    );
    let slice = ModelSlice::Item { item: odd };
    assert_eq!(unreadable(&slice).errors[0].expected, "a tile_map@1 spec");
    let harness = grid(bench_of(slice, true));
    assert!(harness.query_by_label(INVALID_MAP).is_some());
}

#[test]
fn a_map_not_made_offers_to_start_it_empty() {
    let slice = ModelSlice::Item { item: level(None) };
    let found = unreadable(&slice);
    assert!(found.is_unmade());
    let Some(Mutation::StartPart { value, .. }) = found.start.as_deref() else {
        panic!("{found:?}")
    };
    assert_eq!(value["grid"][2], json!([null, null, null, null]));
    assert_eq!(value["tileset"], "pond");
    // What its host says it starts from wins.
    let mut planned = level(None);
    planned
        .starts
        .insert(LAYOUT.into(), json!({"planned": true}));
    let slice = ModelSlice::Item { item: planned };
    let Some(Mutation::StartPart { value, .. }) = unreadable(&slice).start.map(|m| *m) else {
        panic!()
    };
    assert_eq!(value, json!({"planned": true}));
    // With no set linked there is nothing to start it on.
    let mut alone = level(None);
    alone.refs.clear();
    let slice = ModelSlice::Item { item: alone };
    assert_eq!(unreadable(&slice).start, None);
    let mut harness = grid(bench_of(ModelSlice::Item { item: level(None) }, true));
    assert!(harness.query_by_label(crate::media::NOT_MADE).is_some());
    harness.get_by_label(START_EMPTY).click();
    harness.run_ok();
    assert!(harness.state().responses.iter().any(|r| r.fix));
    let harness = grid(bench_of(ModelSlice::Item { item: level(None) }, false));
    assert!(harness.query_by_label(START_EMPTY).is_none());
}

#[test]
fn a_sheet_that_is_not_its_spec_s_grid_is_not_cut() {
    // Live run 14's sheet: a 4646 x 468 strip for a 128 x 16 spec.
    let slice = pond();
    let found = read_with(&slice, &part_props(), [4646, 468]).unwrap();
    let sheet = found.sheet.as_ref().unwrap();
    assert!(matches!(sheet.picture, Picture::NotItsGrid(_)));
    assert_eq!(sheet.uv(0), None);
    assert!(sheet.problem().unwrap().actual.contains("4646x468"));
    let note = found.note.clone().unwrap();
    assert!(note.contains("not its spec's grid"), "{note}");
    assert!(note.contains("128x16"), "{note}");
    // Its tiles are swatches: its picture is never asked for.
    let harness = grid(bench(slice, json!({"part": LAYOUT}), [4646, 468]));
    assert!(harness.query_by_label(&note).is_some());
    let asked = harness.state().host.asked.borrow().clone();
    assert!(!asked.iter().any(|one| one.starts_with(SET)), "{asked:?}");
}

#[test]
fn a_cut_sheet_draws_each_tile_from_its_cell() {
    let slice = pond();
    let found = map_of(&slice);
    let sheet = found.sheet.as_ref().unwrap();
    let uv = sheet.uv(3).unwrap();
    let inset = crate::media::tileset::CELL_INSET;
    assert_eq!(uv.min, egui::pos2((48.0 + inset) / 128.0, inset / 16.0));
    assert_eq!(
        uv.max,
        egui::pos2((64.0 - inset) / 128.0, (16.0 - inset) / 16.0)
    );
    assert_eq!(sheet.uv(8), None);
    let harness = grid(bench(slice, json!({"part": LAYOUT}), [128, 16]));
    let asked = harness.state().host.asked.borrow().clone();
    assert!(asked.contains(&format!("{SET}@{SHEET}")), "{asked:?}");
    let name = format!("{MAP}; on it: Start 1, Fly 1, Goal 1");
    assert!(harness.query_by_label(&name).is_some());
    // Things of one kind are marked alike.
    let mut flies = pond_map();
    flies["entities"][2] = json!({"kind": "fly", "x": 3, "y": 0});
    let slice = ModelSlice::Item {
        item: level(Some(flies)),
    };
    let harness = grid(bench(slice, json!({"part": LAYOUT}), [128, 16]));
    let name = format!("{MAP}; on it: Start 1, Fly 2");
    assert!(harness.query_by_label(&name).is_some());
    // Tiny cells draw no marks.
    grid(bench(
        pond(),
        json!({"part": LAYOUT, "cell_size": 8}),
        [4646, 468],
    ));
}

#[test]
fn what_a_map_says_of_its_tile_set() {
    let note = |item: SliceItem, linked: Option<ModelSlice>| {
        let slice = ModelSlice::Item { item };
        let props = part_props();
        let found = grid_of(
            &slice,
            &Props::new(&props),
            linked.as_ref(),
            &host([128, 16]),
        );
        found.unwrap().unwrap().note
    };
    let mut alone = level(Some(pond_map()));
    alone.refs.clear();
    assert!(
        note(alone, None)
            .unwrap()
            .starts_with("No tile set is linked")
    );
    // Linked but not resolved yet: nothing to say.
    assert_eq!(note(level(Some(pond_map())), None), None);
    let mut plain = tile_set();
    plain.specs.clear();
    let held = |set: SliceItem| Some(ModelSlice::Collection { items: vec![set] });
    let said = note(level(Some(pond_map())), held(plain)).unwrap();
    assert!(said.contains("holds no tile sheet"), "{said}");
    let mut partial = tile_set();
    partial
        .specs
        .insert(SHEET.into(), incomplete(Contract::TileSheet, "tiles"));
    let said = note(level(Some(pond_map())), held(partial)).unwrap();
    assert!(said.contains("isn't complete"), "{said}");
    let mut odd = tile_set();
    odd.specs.insert(
        SHEET.into(),
        spec(Contract::TileSheet, json!({"tile_size": 0})),
    );
    let said = note(level(Some(pond_map())), held(odd)).unwrap();
    assert!(said.contains("can't read"), "{said}");
    let mut unmade = tile_set();
    unmade.parts.clear();
    let said = note(level(Some(pond_map())), held(unmade)).unwrap();
    assert!(said.contains("not made yet"), "{said}");
    // With no set the names go unchecked, and draw as names.
    let mut alone = level(Some(pond_map()));
    alone.refs.clear();
    let slice = ModelSlice::Item { item: alone };
    let found = map_of(&slice);
    assert_eq!(found.look(0, 2), Look::Named("flower".into()));
    assert!(found.palette().is_empty());
    let harness = grid(bench(slice, json!({"part": LAYOUT}), [128, 16]));
    assert!(harness.query_by_label_contains("No tile set").is_some());
}

#[test]
fn the_link_is_the_props_else_the_maps_spec_else_none() {
    let one = level(None);
    let props = |value: Value| match value {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    let named = props(json!({"tiles_via_link": "set"}));
    assert_eq!(link_of(&one, &Props::new(&named)).as_deref(), Some("set"));
    let part = props(json!({"part": LAYOUT}));
    assert_eq!(
        link_of(&one, &Props::new(&part)).as_deref(),
        Some("tileset")
    );
    assert_eq!(
        link_of(&one, &Props::new(&Map::new())).as_deref(),
        Some("tileset")
    );
    // Nothing names one: no link, never `tiles` taken on faith.
    let mut bare = item("level", "bare", json!({}));
    assert_eq!(link_of(&bare, &Props::new(&Map::new())), None);
    bare.specs
        .insert(LAYOUT.into(), spec(Contract::TileMap, json!({})));
    assert_eq!(link_of(&bare, &Props::new(&part)), None);
}

#[test]
fn a_field_grid_with_a_tiles_link_nobody_names_draws_no_set() {
    // The level links its set through `tiles`, as field grids once did by
    // default: with no prop naming it, no set is linked, its names are
    // drawn as names, and the grid says so.
    let slice = field_level();
    let found = read_with(&slice, &Map::new(), [128, 16]).unwrap();
    assert_eq!(found.sheet, None);
    assert_eq!(found.look(1, 2), Look::Named("water-top".into()));
    assert!(found.palette().is_empty());
    let harness = grid(bench(field_level(), json!({}), [128, 16]));
    assert!(
        harness
            .query_by_label_contains("No tile set is linked")
            .is_some()
    );
    assert!(harness.query_by_label_contains("tiles_via_link").is_some());
    // Named, it draws from the set.
    let found = read_with(&slice, &via_props(), [128, 16]).unwrap();
    assert!(found.sheet.is_some());
    assert_eq!(found.look(1, 2), Look::Tile(4));
    let harness = grid(bench(field_level(), via(), [128, 16]));
    assert!(harness.query_by_label_contains("No tile set").is_none());
}

#[test]
fn a_grid_field_holds_rows_of_tile_names_or_null() {
    let slice = field_level();
    let props = via_props();
    let found = read_with(&slice, &props, [128, 16]).unwrap();
    assert_eq!(found.size(), [3, 4]);
    assert_eq!(
        found.target,
        Target::Field {
            item: "level/two".into(),
            path: "/cells".into()
        }
    );
    assert_eq!(found.look(1, 2), Look::Tile(4));
    assert!(found.entities.is_empty());
    // Numbers, text rows, legends and keys are no rows of names.
    for cells in [
        json!([[0, 1]]),
        json!(["ab", ".a"]),
        json!({"legend": {"0": "grass"}}),
        json!([["lava"]]),
    ] {
        let mut odd = item("level", "odd", json!({"cells": cells}));
        odd.refs.insert(VIA.into(), vec![SET.into()]);
        let slice = ModelSlice::Item { item: odd };
        let found = read_with(&slice, &props, [128, 16]).unwrap_err();
        assert!(found.errors[0].pointer.starts_with("/cells"), "{found:?}");
        assert_eq!(found.start, None);
    }
    // A bound field, and a value on its own, read the same way.
    let field = ModelSlice::Field {
        item: "level/two".into(),
        path: "/rows".into(),
        value: json!([["flower", null], []]),
    };
    let found = read_with(&field, &props, [128, 16]).unwrap();
    assert_eq!(found.width(1), 0);
    assert_eq!(found.look(0, 0), Look::Named("flower".into()));
    let value = ModelSlice::Value {
        value: json!([["flower"]]),
    };
    let found = read_with(&value, &props, [128, 16]).unwrap();
    assert_eq!(found.target, Target::Nowhere);
    assert_eq!(found.paint(&[[0, 0]], &Value::Null), None);
    assert!(
        grid_of(
            &ModelSlice::Pending,
            &Props::new(&props),
            None,
            &host([1, 1])
        )
        .is_none()
    );
    // A field not there yet is an empty grid; one that isn't rows is
    // invalid.
    let bare = ModelSlice::Item {
        item: item("level", "bare", json!({})),
    };
    assert_eq!(read_with(&bare, &props, [1, 1]).unwrap().size(), [0, 0]);
    let harness = grid(bench(bare, json!({}), [128, 16]));
    assert!(harness.query_by_label("Nothing here").is_some());
    let wrong = ModelSlice::Item {
        item: item("level", "odd", json!({"cells": [[1]]})),
    };
    let harness = grid(bench(wrong, json!({}), [128, 16]));
    assert!(harness.query_by_label(INVALID_ROWS).is_some());
}

#[test]
fn painting_writes_names_and_erasing_writes_null() {
    let slice = pond();
    let found = map_of(&slice);
    let set = |path: &str, value: Value| {
        Some(Mutation::SetPartValue {
            item: "level/one".into(),
            slot: LAYOUT.into(),
            path: path.into(),
            value,
        })
    };
    assert_eq!(
        found.paint(&[[0, 1]], &json!("leaf")),
        set("/grid/0/1", json!("leaf"))
    );
    assert_eq!(
        found.paint(&[[2, 0], [2, 1]], &Value::Null),
        set("/grid/2", json!([null, null, "water", "dirt"]))
    );
    let all = found.paint(&[[0, 0], [1, 0]], &json!("stone"));
    let Some(Mutation::SetPartValue { path, value, .. }) = all else {
        panic!()
    };
    assert_eq!(path, "/grid");
    assert_eq!(value[0][0], "stone");
    assert_eq!(value[1][0], "stone");
    // Cells that already hold it, and cells past the map, are left alone.
    assert_eq!(found.paint(&[[0, 0]], &Value::Null), None);
    assert_eq!(found.paint(&[[0, 9], [9, 0]], &json!("dirt")), None);
    // A field is painted where it is.
    let slice = field_level();
    let found = read_with(&slice, &via_props(), [128, 16]).unwrap();
    assert_eq!(
        found.paint(&[[1, 1]], &json!("dirt")),
        Some(Mutation::SetField {
            item: "level/two".into(),
            path: "/cells/1/1".into(),
            value: json!("dirt"),
        })
    );
}

#[test]
fn a_thing_on_the_map_moves_to_another_cell() {
    let slice = pond();
    let found = map_of(&slice);
    assert_eq!(found.entities[1].pointer(), "/entities/1");
    assert_eq!(
        found.move_entity("/entities/1", [1, 3]),
        Some(Mutation::SetPartValue {
            item: "level/one".into(),
            slot: LAYOUT.into(),
            path: "/entities/1".into(),
            value: json!({"kind": "fly", "x": 3, "y": 1, "props": {"buzz": true}}),
        })
    );
    assert_eq!(found.move_entity("/entities/1", [0, 2]), None);
    assert_eq!(found.move_entity("/entities/9", [0, 0]), None);
    assert_eq!(entities::summary(&found.entities), "Start 1, Fly 1, Goal 1");
    let slice = field_level();
    let field = read_with(&slice, &via_props(), [128, 16]).unwrap();
    assert_eq!(field.move_entity("/entities/0", [0, 0]), None);
}

fn painting(state: Value) -> egui_kittest::Harness<'static, ViewBench> {
    let mut bench = bench(field_level(), via(), [128, 16]);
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
fn a_map_reports_nothing_when_view_only() {
    let mut bench = bench(field_level(), via(), [128, 16]);
    bench.region = Some(Region::CellRange {
        row0: 0,
        col0: 0,
        row1: 1,
        col1: 1,
    });
    let mut harness = grid(bench);
    assert!(harness.query_by_label("4 x 3 cells").is_some());
    let at = cell_center(&harness, 0.0, 0.0);
    crate::tests::media_panels::drag(&mut harness, at, at + vec2(20.0, 0.0));
    assert!(harness.state().responses.iter().all(ViewResponse::is_idle));
}

#[test]
fn a_press_is_reported_once_when_it_ends() {
    let mut harness = painting(json!({"ink": 1}));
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
    let mut harness = painting(json!({"ink": "erase"}));
    let from = cell_center(&harness, 0.0, 0.0);
    let to = cell_center(&harness, 0.0, 2.0);
    crate::tests::media_panels::drag(&mut harness, from, to);
    assert_eq!(painted(&harness), [vec![[0, 0], [0, 1], [0, 2]]]);
    // The painted cells stay drawn painted until the map shows the
    // change; the item moving on lets them go.
    let mut moved = field_level();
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
    let mut harness = painting(json!({"ink": [1]}));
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
    let mut harness = painting(json!({"ink": 0}));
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
    let mut bench = bench(field_level(), via(), [128, 16]);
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
    let mut bench = self::bench(field_level(), via(), [128, 16]);
    bench.needs.navigate = true;
    let mut harness = grid(bench);
    let from = cell_center(&harness, 0.0, 0.0);
    crate::tests::media_panels::drag(&mut harness, from, from + vec2(20.0, 20.0));
    assert!(harness.state().responses.iter().any(|r| r.pan.is_some()));
}

#[test]
fn pending_and_wrong_slices_say_so() {
    let harness = grid(bench(ModelSlice::Pending, json!({}), [1, 1]));
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = grid(bench(
        ModelSlice::Collection { items: vec![] },
        json!({}),
        [1, 1],
    ));
    assert!(
        harness
            .query_by_label("view.tile_grid cannot show a list of items")
            .is_some()
    );
    let harness = grid(bench(
        ModelSlice::Value { value: json!([[]]) },
        json!({}),
        [1, 1],
    ));
    assert!(harness.query_by_label("Nothing here").is_some());
}

#[test]
fn cells_panned_out_of_the_well_are_not_drawn() {
    let mut bench = bench(field_level(), via(), [128, 16]);
    bench.state = json!({"pan": [-2000.0, 0.0], "zoom": 1.0});
    let harness = grid(bench);
    assert!(harness.query_by_label(MAP).is_some());
}
