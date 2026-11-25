//! Tile maps and tile sets end to end against the fake host, held to
//! their contracts: live run 14's level, its `layout` part a `tile_map@1`
//! of 4 x 3 cells naming its tiles, its start, a fly and its goal on them;
//! linked through its spec's `tileset` ref to a set whose `sheet` part is
//! one `tile_sheet@1` picture of eight 16 px tiles in a row.

use egui::{Pos2, Role};
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::Mutation;
use serde_json::{Value, json};

use super::contracts::{
    LAYOUT, LEVEL, POND_TILES, SET, SHEET, level, map_spec, pond_map, tile_set,
};
use super::*;

/// The level's map, painted; its tiles through the ref its spec names.
pub(crate) const LEVELS: &str = r#"
panel_id: levels
title: "Levels"
layout: { single: map }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/one" }
    props: { part: layout }
    controllers: [ctl.tile_paint, ctl.navigate]
"#;

/// The level's map, looked at only.
const LEVEL_CHECK: &str = r#"
panel_id: check
title: "Check"
layout: { single: levelmap }
components:
  - slot: levelmap
    component: view.tile_grid
    bind: { item: "level/one" }
    props: { part: layout }
    controllers: [ctl.navigate]
"#;

/// What the map is called, with what stands on it.
const MAP: &str = "Tile map, 4 x 3 cells; on it: Start 1, Fly 1, Goal 1";

/// A host with the level, its map `map`, and the set, its sheet `size`
/// big and its picture there.
pub(crate) fn host_with(map: Value, size: [u32; 2]) -> FakeHost {
    let mut host = FakeHost::default();
    let level = level(Some(map));
    host.items.insert(level.key.clone(), level);
    let set = tile_set();
    host.sizes.insert(format!("{SET}@{SHEET}"), size);
    host.images
        .insert(format!("{SET}@{SHEET}"), egui::TextureId::Managed(1));
    host.items.insert(set.key.clone(), set);
    host
}

fn host() -> FakeHost {
    host_with(pond_map(), [128, 16])
}

fn harness_of(yaml: &str, host: FakeHost) -> Harness<'static, Bench> {
    panel_harness(view_of(yaml, None), host, egui::vec2(700.0, 600.0))
}

/// The screen point at the middle of cell `[row, col]` of the map
/// labelled `label`, `cols` wide.
fn cell_of(
    harness: &Harness<'static, Bench>,
    label: &str,
    [row, col]: [f32; 2],
    cols: f32,
) -> Pos2 {
    let map = harness.get_by_role_and_label(Role::Image, label).rect();
    let side = map.width().min(crate::media::TILE_CELL * cols) / cols;
    map.min + egui::vec2(side * (col + 0.5), side * (row + 0.5))
}

fn cell(harness: &Harness<'static, Bench>, at: [f32; 2]) -> Pos2 {
    cell_of(harness, MAP, at, 4.0)
}

/// Press and let go at `at`, a frame apart, the way a person clicks.
fn tap(harness: &mut Harness<'static, Bench>, at: Pos2) {
    harness.hover_at(at);
    harness.run_ok();
    harness.drag_at(at);
    harness.run_ok();
    harness.drop_at(at);
    harness.run_ok();
}

/// Every change the frames so far asked for.
fn changes(harness: &mut Harness<'static, Bench>) -> Vec<Mutation> {
    let taken = harness.state_mut().taken();
    assert!(taken.errors.is_empty(), "{:?}", taken.errors);
    taken.mutations().into_iter().cloned().collect()
}

/// The pictures drawn, as `item@slot`.
fn drawn(harness: &Harness<'static, Bench>) -> Vec<String> {
    harness.state().host.asked.borrow().clone()
}

fn on_grid(path: &str, value: Value) -> Vec<Mutation> {
    vec![Mutation::SetPartValue {
        item: LEVEL.into(),
        slot: LAYOUT.into(),
        path: path.into(),
        value,
    }]
}

#[test]
fn the_palette_is_the_sets_tiles_in_its_specs_order() {
    let harness = harness_of(LEVELS, host());
    let buttons: Vec<String> = harness
        .query_all_by_role(Role::Button)
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| label.starts_with("Tile "))
        .collect();
    let want: Vec<String> = POND_TILES
        .iter()
        .map(|name| format!("Tile {name}"))
        .collect();
    assert_eq!(buttons, want);
    // Each swatch, and each cell, is drawn from the one sheet.
    assert!(
        drawn(&harness)
            .iter()
            .all(|one| one == &format!("{SET}@{SHEET}"))
    );
    assert!(!drawn(&harness).is_empty());
}

#[test]
fn painting_a_tile_writes_its_name_once() {
    let mut harness = harness_of(LEVELS, host());
    harness.get_by_label("Tile wood-platform").click();
    harness.run_ok();
    changes(&mut harness);
    let at = cell(&harness, [1.0, 0.0]);
    tap(&mut harness, at);
    assert_eq!(
        changes(&mut harness),
        on_grid("/grid/1/0", json!("wood-platform"))
    );
}

#[test]
fn one_click_with_the_first_tile_is_one_change() {
    let mut harness = harness_of(LEVELS, host());
    let at = cell(&harness, [0.0, 1.0]);
    tap(&mut harness, at);
    assert_eq!(
        changes(&mut harness),
        on_grid("/grid/0/1", json!("grass-top"))
    );
}

#[test]
fn a_stroke_over_several_cells_is_one_change() {
    let mut harness = harness_of(LEVELS, host());
    harness.get_by_label("Tile stone").click();
    harness.run_ok();
    changes(&mut harness);
    let from = cell(&harness, [2.0, 0.0]);
    let to = cell(&harness, [2.0, 3.0]);
    super::media_panels::drag(&mut harness, from, to);
    assert_eq!(
        changes(&mut harness),
        on_grid("/grid/2", json!(["stone", "stone", "stone", "stone"]))
    );
}

#[test]
fn erase_writes_null() {
    let mut harness = harness_of(LEVELS, host());
    harness.get_by_label("Erase").click();
    harness.run_ok();
    let at = cell(&harness, [1.0, 1.0]);
    tap(&mut harness, at);
    assert_eq!(changes(&mut harness), on_grid("/grid/1/1", Value::Null));
}

/// The centres of the markers drawn inside `map`.
fn markers(harness: &Harness<'static, Bench>, map: egui::Rect) -> Vec<Pos2> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Circle(circle) if map.contains(circle.center) => Some(circle.center),
            _ => None,
        })
        .collect()
}

#[test]
fn what_stands_on_a_map_is_marked_over_its_cell_and_moved_by_a_drag() {
    let mut harness = harness_of(LEVELS, host());
    let map = harness.get_by_role_and_label(Role::Image, MAP).rect();
    let side = map.width().min(crate::media::TILE_CELL * 4.0) / 4.0;
    let centres = markers(&harness, map);
    assert_eq!(centres.len(), 3);
    for at in [[0.0, 0.0], [0.0, 2.0], [0.0, 3.0]] {
        let want = cell(&harness, at);
        assert!(
            centres.iter().any(|c| c.distance(want) < side / 2.0),
            "no marker on {at:?}: {centres:?}"
        );
    }
    changes(&mut harness);
    let from = cell(&harness, [0.0, 2.0]);
    let to = cell(&harness, [1.0, 1.0]);
    super::media_panels::drag(&mut harness, from, to);
    assert_eq!(
        changes(&mut harness),
        on_grid(
            "/entities/1",
            json!({"kind": "fly", "x": 1, "y": 1, "props": {"buzz": true}})
        )
    );
}

#[test]
fn a_marker_on_a_cell_too_small_to_read_is_a_dot() {
    let wide = json!({"width": 100, "height": 1, "tileset": "pond",
        "grid": [vec![Value::Null; 100]], "entities": [{"kind": "fly", "x": 1, "y": 0}]});
    let mut host = host_with(wide, [128, 16]);
    host.items
        .get_mut(LEVEL)
        .unwrap()
        .specs
        .insert(LAYOUT.into(), map_spec(100, 1));
    let harness = harness_of(LEVEL_CHECK, host);
    let initials = harness
        .output()
        .shapes
        .iter()
        .filter(|clipped| matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text() == "F"))
        .count();
    assert!(
        harness
            .query_by_label("Tile map, 100 x 1 cells; on it: Fly 1")
            .is_some()
    );
    assert_eq!(initials, 0);
}

#[test]
fn a_sheet_not_its_specs_grid_is_drawn_as_named_swatches() {
    // Live run 14's sheet was a 4646 x 468 strip for its 128 x 16 grid:
    // every reader cut it differently. Now nothing cuts it.
    let harness = harness_of(LEVELS, host_with(pond_map(), [4646, 468]));
    assert!(drawn(&harness).is_empty(), "{:?}", drawn(&harness));
    assert!(
        harness
            .query_by_label_contains("its sheet is not its spec's grid")
            .is_some()
    );
    // Its tiles are still offered, by name.
    assert!(harness.query_by_label("Tile flower").is_some());
}

/// The set's sheet as a gallery of sets beside the picked set's canvas.
const TILESET: &str = r#"
panel_id: tileset
title: "Tileset"
layout: { split: { a: gallery, b: canvas, direction: horizontal, ratio: 0.35 } }
selections:
  tileset: { kind: tile-set, default: first }
components:
  - slot: gallery
    component: view.gallery
    bind: { items: [tile-set] }
    props: { asset: sheet, caption: title }
    controllers: [{ pack: ctl.select, into: tileset }]
  - slot: canvas
    component: view.image_canvas
    bind: { item: $tileset, asset: sheet }
    controllers: [ctl.pixel_edit, ctl.navigate]
"#;

/// The gallery cards marked selected, by label.
fn ringed(harness: &Harness<'static, Bench>) -> Vec<String> {
    harness
        .query_all_by_role(Role::Button)
        .filter(|node| node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| POND_TILES.contains(&label.as_str()))
        .collect()
}

#[test]
fn the_gallery_shows_each_tile_of_a_cut_sheet_by_name() {
    let mut harness = harness_of(TILESET, host());
    for name in POND_TILES {
        assert!(
            harness
                .query_by_role_and_label(Role::Button, name)
                .is_some(),
            "no card for {name}"
        );
    }
    // The canvas says how its sheet is cut.
    assert!(
        harness
            .query_by_label_contains("128 x 16 px, 8 tiles of 16 x 16")
            .is_some()
    );
    // The first tile is the one picked; picked in the gallery, it alone
    // is ringed.
    assert_eq!(ringed(&harness), ["grass-top"]);
    harness.get_by_label("water").click();
    harness.run_ok();
    assert_eq!(ringed(&harness), ["water"]);
}

#[test]
fn a_sheet_not_its_grid_is_one_picture_and_the_canvas_says_so() {
    let harness = harness_of(TILESET, host_with(pond_map(), [4646, 468]));
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Pond")
            .is_some()
    );
    assert!(harness.query_by_label("grass-top").is_none());
    assert!(
        harness
            .query_by_label_contains("4646 x 468 px, not its spec's 128 x 16 grid")
            .is_some()
    );
}

/// The level's fields, its links among them.
const LEVEL_FIELDS: &str = r#"
panel_id: levels
title: "Levels"
layout: { single: fields }
components:
  - slot: fields
    component: view.field_grid
    bind: { item: "level/one" }
    props: { fields: [title, tileset, soundtrack] }
    controllers: [ctl.field_edit]
"#;

/// The level kind's schema as the worker hands it to views: its title
/// field, and its links marked as such.
fn level_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": {"type": "string"},
            "tileset": {"type": "string", "format": "ref:tile-set", "x-link": true},
            "soundtrack": {"type": "string", "format": "ref:soundtrack", "x-link": true},
        }
    })
}

#[test]
fn a_levels_links_are_picked_in_its_form() {
    let mut host = host();
    host.schemas.insert("level".into(), level_schema());
    let other = item("tile-set", "cave", json!({"title": "Cave Tiles"}));
    host.items.insert(other.key.clone(), other);
    let track = item("soundtrack", "loop", json!({"title": "Lily Pad Loop"}));
    host.items.insert(track.key.clone(), track);
    let mut harness = harness_of(LEVEL_FIELDS, host);
    // The tile set it links to is shown and can be changed.
    let tileset = harness.get_by_role_and_label(Role::ComboBox, "Tileset");
    assert_eq!(tileset.accesskit_node().value().as_deref(), Some("Pond"));
    tileset.click();
    harness.run_ok();
    harness
        .get_all_by_label("Cave Tiles")
        .last()
        .unwrap()
        .click();
    harness.run_ok();
    assert_eq!(
        changes(&mut harness),
        [Mutation::AddLink {
            from: LEVEL.into(),
            link: "tileset".into(),
            to: "tile-set/cave".into(),
        }]
    );
    // None unlinks it.
    harness
        .get_by_role_and_label(Role::ComboBox, "Tileset")
        .click();
    harness.run_ok();
    harness.get_by_label("None").click();
    harness.run_ok();
    assert_eq!(
        changes(&mut harness),
        [Mutation::RemoveLink {
            from: LEVEL.into(),
            link: "tileset".into(),
            to: SET.into(),
        }]
    );
    // A link with nothing linked yet is linked.
    harness
        .get_by_role_and_label(Role::ComboBox, "Soundtrack")
        .click();
    harness.run_ok();
    harness
        .get_all_by_label("Lily Pad Loop")
        .last()
        .unwrap()
        .click();
    harness.run_ok();
    assert_eq!(
        changes(&mut harness),
        [Mutation::AddLink {
            from: LEVEL.into(),
            link: "soundtrack".into(),
            to: "soundtrack/loop".into(),
        }]
    );
}

#[test]
fn a_link_to_many_shows_what_it_points_at() {
    let yaml = r#"
panel_id: levels
title: "Levels"
layout: { single: fields }
components:
  - slot: fields
    component: view.field_grid
    bind: { item: "level/one" }
    props: { fields: [tracks] }
"#;
    let mut host = host();
    host.schemas.insert(
        "level".into(),
        json!({"properties": {"tracks": {"type": "array",
            "items": {"type": "string", "format": "ref:soundtrack"}, "x-link": true}}}),
    );
    let track = item("soundtrack", "loop", json!({"title": "Lily Pad Loop"}));
    host.items.insert(track.key.clone(), track);
    host.items
        .get_mut(LEVEL)
        .unwrap()
        .refs
        .insert("tracks".into(), vec!["soundtrack/loop".into()]);
    let harness = harness_of(yaml, host);
    assert!(harness.query_by_label_contains("Lily Pad Loop").is_some());
}

/// Live run 9's Level Editor shape: the map in a pane beside its tiles.
const MAP_IN_A_PANE: &str = r#"
panel_id: levels
title: "Levels"
layout: { split: { direction: horizontal, ratio: 0.7, a: map, b: tiles } }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/one" }
    props: { part: layout, tiles_via_link: tileset }
    controllers: [ctl.tile_paint, ctl.navigate]
  - slot: tiles
    component: view.gallery
    bind: { linked: ["level/one", tileset] }
"#;

#[test]
fn a_map_alone_in_its_pane_fits_the_pane_with_square_cells() {
    let size = egui::vec2(1200.0, 800.0);
    let harness = panel_harness(view_of(MAP_IN_A_PANE, None), host(), size);
    let map = harness.get_by_role_and_label(Role::Image, MAP).rect();
    // A 4 x 3 map in a pane about 800 wide and 780 high: its cells are
    // square and as big as the pane allows, with room under it for the
    // zoom row and the tiles to paint with.
    assert!(
        map.height() > size.y * 0.6,
        "the map is only {} high in a pane {} high",
        map.height(),
        size.y
    );
    assert!(
        map.bottom() < size.y - 100.0,
        "{map:?} leaves no room under it"
    );
    for label in ["Zoom in", "Fit"] {
        let button = harness.get_by_role_and_label(Role::Button, label).rect();
        assert!(button.bottom() <= size.y, "{label} at {button:?}");
    }
}

#[test]
fn a_map_narrower_than_its_well_sits_in_the_middle() {
    // A short window: the map is bound by its height, narrower than its
    // well.
    let mut harness = panel_harness(
        view_of(MAP_IN_A_PANE, None),
        host(),
        egui::vec2(1200.0, 600.0),
    );
    let well = harness.get_by_role_and_label(Role::Image, MAP).rect();
    changes(&mut harness);
    // At the well's left edge there is no cell.
    tap(&mut harness, well.left_top() + egui::vec2(3.0, 5.0));
    assert!(changes(&mut harness).is_empty());
    // Just left of its middle is the second of the four columns.
    tap(
        &mut harness,
        egui::pos2(well.center().x - 2.0, well.top() + 5.0),
    );
    let painted: Vec<String> = changes(&mut harness)
        .into_iter()
        .filter_map(|change| match change {
            Mutation::SetPartValue { path, .. } => Some(path),
            _ => None,
        })
        .collect();
    assert_eq!(painted, ["/grid/0/1"]);
}

/// Where the cells of the map in `well` are drawn: every cell's outline
/// inside it, together.
fn cells_drawn(harness: &Harness<'static, Bench>, well: egui::Rect) -> egui::Rect {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) if rect.rect != well && well.contains_rect(rect.rect) => {
                Some(rect.rect)
            }
            _ => None,
        })
        .fold(egui::Rect::NOTHING, |all, one| all.union(one))
}

#[test]
fn a_map_alone_in_its_pane_still_zooms() {
    let mut harness = panel_harness(
        view_of(MAP_IN_A_PANE, None),
        host(),
        egui::vec2(1200.0, 800.0),
    );
    let well = harness.get_by_role_and_label(Role::Image, MAP).rect();
    let before = cells_drawn(&harness, well);
    harness
        .get_by_role_and_label(Role::Button, "Zoom out")
        .click();
    harness.run_ok();
    let well = harness.get_by_role_and_label(Role::Image, MAP).rect();
    let after = cells_drawn(&harness, well);
    assert!(
        after.height() < before.height(),
        "{after:?} after {before:?}"
    );
}

#[test]
fn a_wide_map_alone_in_its_pane_sits_in_the_middle_of_a_well_that_fills_it() {
    // Live run 12's 48 x 14 map filled its pane's width and left the
    // pane's lower half empty under the palette.
    let wide = json!({"width": 30, "height": 2, "tileset": "pond",
        "grid": [vec!["dirt"; 30], vec!["stone"; 30]], "entities": []});
    let mut host = host_with(wide, [128, 16]);
    host.items
        .get_mut(LEVEL)
        .unwrap()
        .specs
        .insert(LAYOUT.into(), map_spec(30, 2));
    let size = egui::vec2(1200.0, 800.0);
    let harness = panel_harness(view_of(MAP_IN_A_PANE, None), host, size);
    let label = "Tile map, 30 x 2 cells";
    let well = harness.get_by_role_and_label(Role::Image, label).rect();
    assert!(well.height() > size.y * 0.6, "the well is only {well:?}");
    let map = cells_drawn(&harness, well);
    assert!(
        (map.center().y - well.center().y).abs() < 2.0,
        "{map:?} is not in the middle of {well:?}"
    );
    let button = harness.get_by_role_and_label(Role::Button, "Fit").rect();
    assert!(button.bottom() <= size.y, "Fit at {button:?}");
}

#[test]
fn a_thing_is_placed_from_the_palette_and_taken_off_with_erase() {
    let mut harness = harness_of(LEVELS, host());
    // The palette offers each kind the map's spec names, after the tiles.
    for kind in ["Place start", "Place fly", "Place goal"] {
        assert!(harness.query_by_label(kind).is_some(), "{kind}");
    }
    harness.get_by_label("Place fly").click();
    harness.run_ok();
    let state = harness.state().view.view_state();
    assert_eq!(
        state.components["map/ctl.tile_paint"]["tile"],
        json!("place:fly")
    );
    assert_eq!(state.components["map"]["tool"], json!("paint"));
    assert_eq!(state.components["map"]["ink"], Value::Null);
    changes(&mut harness);
    let at = cell(&harness, [1.0, 1.0]);
    tap(&mut harness, at);
    let mut placed = pond_map()["entities"].as_array().unwrap().clone();
    placed.push(json!({"kind": "fly", "x": 1, "y": 1}));
    assert_eq!(
        changes(&mut harness),
        on_grid("/entities", Value::Array(placed))
    );
    // Erase on a cell with a thing on it takes the thing off.
    harness.get_by_label("Erase").click();
    harness.run_ok();
    let at = cell(&harness, [0.0, 3.0]);
    tap(&mut harness, at);
    assert_eq!(
        changes(&mut harness),
        on_grid(
            "/entities",
            json!([
                {"kind": "start", "x": 0, "y": 0},
                {"kind": "fly", "x": 2, "y": 0, "props": {"buzz": true}}
            ])
        )
    );
    // A map looked at only offers none.
    let harness = harness_of(LEVEL_CHECK, host());
    assert!(harness.query_by_label("Place fly").is_none());
}
