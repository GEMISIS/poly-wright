//! Tile maps and tile sets end to end against the fake host, shaped like
//! live run 6's project: a level whose `tilemap` part is a JSON grid of
//! numbers with a legend (`0` is empty), linked to a tile set whose
//! `tiles` slot holds its tiles, as separate files or one atlas sheet.

use egui::{Pos2, Role};
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::{Mutation, SlicePart};
use serde_json::{Value, json};

use super::*;

/// The level's map, painted, as run 6's Levels panel lays it out.
pub(crate) const LEVELS: &str = r#"
panel_id: levels
title: "Levels"
layout: { single: map }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/level-1" }
    props: { part: tilemap, tiles_via_link: tileset }
    controllers: [ctl.tile_paint, ctl.navigate]
"#;

/// The level's map, looked at only, as run 6's Tileset panel's Level
/// check tab lays it out.
const LEVEL_CHECK: &str = r#"
panel_id: tileset
title: "Tileset"
layout: { single: levelmap }
components:
  - slot: levelmap
    component: view.tile_grid
    bind: { item: "level/level-1" }
    props: { part: tilemap, tile_asset: tiles, tiles_via_link: tileset }
    controllers: [ctl.navigate]
"#;

/// Run 6's legend.
pub(crate) fn legend() -> Value {
    json!({"0": "empty", "1": "grass-top", "2": "dirt", "3": "wood-platform",
           "4": "lily-pad", "5": "water-hazard", "6": "flower-deco"})
}

/// The level: a 4 x 3 grid of numbers, `0` empty.
pub(crate) fn level() -> SliceItem {
    let mut level = item("level", "level-1", json!({"title": "Level 1"}));
    let mut part = SlicePart::made("tilemap", "levels/level-1-tilemap.json", "application/json");
    part.value = Some(json!({
        "grid": [[0, 0, 3, 0], [1, 1, 5, 1], [2, 2, 5, 2]],
        "legend": legend(),
        "tile_size": 16,
        "width": 4,
        "height": 3
    }));
    level.parts.push(part);
    level
        .refs
        .insert("tileset".into(), vec!["tileset/pond-tiles".into()]);
    level
}

/// The tile set, its six tiles separate 16 x 16 files.
pub(crate) fn separate_set() -> SliceItem {
    let mut set = item(
        "tileset",
        "pond-tiles",
        json!({"title": "Pond Tiles", "tile_size": 16}),
    );
    for n in 1..=6 {
        let name = match n {
            1 => "art/tiles/pond-tiles-tiles.png".to_owned(),
            n => format!("art/tiles/pond-tiles-tiles-{n}.png"),
        };
        set.parts.push(SlicePart::made("tiles", &name, "image/png"));
    }
    set
}

/// The tile set, its six tiles one 96 x 16 atlas sheet.
pub(crate) fn atlas_set() -> SliceItem {
    let mut set = item(
        "tileset",
        "pond-tiles",
        json!({"title": "Pond Tiles", "tile_size": 16}),
    );
    set.parts.push(SlicePart::made(
        "tiles",
        "art/tiles/pond-tiles.png",
        "image/png",
    ));
    set
}

/// A host with the level and `set`, each tile's picture there.
pub(crate) fn host_with(set: SliceItem) -> FakeHost {
    let mut host = FakeHost::default();
    let level = level();
    host.items.insert(level.key.clone(), level);
    for at in 0..set.parts.len() {
        let address = set.address(at).unwrap_or_default();
        host.images.insert(
            format!("{}@{address}", set.key),
            egui::TextureId::Managed(at as u64 + 1),
        );
    }
    if set.parts.len() == 1 {
        host.sizes.insert(format!("{}@tiles", set.key), [96, 16]);
    }
    host.items.insert(set.key.clone(), set);
    host
}

fn harness_of(yaml: &str, host: FakeHost) -> Harness<'static, Bench> {
    panel_harness(view_of(yaml, None), host, egui::vec2(700.0, 600.0))
}

/// The screen point at the middle of cell `[row, col]` of a `cols`-wide
/// map.
fn cell(harness: &Harness<'static, Bench>, [row, col]: [f32; 2], cols: f32) -> Pos2 {
    let map = harness
        .get_by_role_and_label(Role::Image, "Tile map, 4 x 3 cells")
        .rect();
    let side = map.width().min(crate::media::TILE_CELL * cols) / cols;
    map.min + egui::vec2(side * (col + 0.5), side * (row + 0.5))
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

#[test]
fn the_palette_is_the_sets_tiles_each_named_by_the_legend() {
    let harness = harness_of(LEVELS, host_with(separate_set()));
    for name in [
        "grass-top",
        "dirt",
        "wood-platform",
        "lily-pad",
        "water-hazard",
        "flower-deco",
    ] {
        assert!(
            harness
                .query_by_role_and_label(Role::Button, &format!("Tile {name}"))
                .is_some(),
            "no {name} in the palette"
        );
    }
    // Empty is Erase, not a tile.
    assert!(harness.query_by_label("Tile empty").is_none());
    // Each swatch is the tile's picture.
    let drawn = drawn(&harness);
    for address in ["tiles", "tiles#2", "tiles#6"] {
        assert!(
            drawn.contains(&format!("tileset/pond-tiles@{address}")),
            "{address} not drawn: {drawn:?}"
        );
    }
}

#[test]
fn painting_a_tile_writes_the_value_its_legend_gives_it_once() {
    let mut harness = harness_of(LEVELS, host_with(separate_set()));
    harness.get_by_label("Tile wood-platform").click();
    harness.run_ok();
    changes(&mut harness);
    // The ground cell at row 1, column 0 holds grass-top (1).
    let at = cell(&harness, [1.0, 0.0], 4.0);
    tap(&mut harness, at);
    assert_eq!(
        changes(&mut harness),
        [Mutation::SetPartValue {
            item: "level/level-1".into(),
            slot: "tilemap".into(),
            path: "/grid/1/0".into(),
            value: json!(3),
        }]
    );
}

#[test]
fn one_click_with_the_first_tile_is_one_change() {
    let mut harness = harness_of(LEVELS, host_with(separate_set()));
    let at = cell(&harness, [0.0, 0.0], 4.0);
    tap(&mut harness, at);
    // The first tile is grass-top, written as 1.
    assert_eq!(
        changes(&mut harness),
        [Mutation::SetPartValue {
            item: "level/level-1".into(),
            slot: "tilemap".into(),
            path: "/grid/0/0".into(),
            value: json!(1),
        }]
    );
}

#[test]
fn a_stroke_over_several_cells_is_one_change() {
    let mut harness = harness_of(LEVELS, host_with(separate_set()));
    let from = cell(&harness, [0.0, 0.0], 4.0);
    let to = cell(&harness, [0.0, 3.0], 4.0);
    super::media_panels::drag(&mut harness, from, to);
    let changes = changes(&mut harness);
    assert_eq!(changes.len(), 1, "{changes:?}");
    let Mutation::SetPartValue { path, value, .. } = &changes[0] else {
        panic!("{changes:?}")
    };
    assert_eq!(path, "/grid/0");
    assert_eq!(value, &json!([1, 1, 1, 1]));
}

#[test]
fn erase_writes_the_legends_empty_value() {
    let mut harness = harness_of(LEVELS, host_with(separate_set()));
    harness.get_by_label("Erase").click();
    harness.run_ok();
    let at = cell(&harness, [1.0, 1.0], 4.0);
    tap(&mut harness, at);
    assert_eq!(
        changes(&mut harness),
        [Mutation::SetPartValue {
            item: "level/level-1".into(),
            slot: "tilemap".into(),
            path: "/grid/1/1".into(),
            value: json!(0),
        }]
    );
}

#[test]
fn what_stands_on_a_map_is_marked_over_its_cells() {
    // Live run 10's map showed its tiles only: its flies and beetle, in
    // the same layout file, could not be seen.
    let mut host = host_with(separate_set());
    let level = host.items.get_mut("level/level-1").unwrap();
    let doc = level.parts[0].value.as_mut().unwrap();
    doc["flies"] = json!([{"x": 8, "y": 8}, {"x": 40, "y": 24}]);
    doc["goal"] = json!({"tile_x": 3, "tile_y": 0});
    let harness = harness_of(LEVEL_CHECK, host);
    let map = harness
        .get_by_role_and_label(Role::Image, "Tile map, 4 x 3 cells; on it: Flies 2, Goal 1")
        .rect();
    // A marker is drawn over each one's cell: a circle in the map.
    let circles = harness
        .output()
        .shapes
        .iter()
        .filter(|clipped| {
            matches!(&clipped.shape, egui::Shape::Circle(circle) if map.contains(circle.center))
        })
        .count();
    assert_eq!(circles, 3);
}

#[test]
fn a_marker_held_in_cells_is_drawn_on_its_cell_and_moved_in_cells() {
    // Live run 12's layout said its tile size yet held its start and
    // flies as `{x, y}` cells: they were read as pixels (every marker in
    // row 0), and a drag wrote pixels over the cells.
    let mut host = host_with(separate_set());
    let level = host.items.get_mut("level/level-1").unwrap();
    let doc = level.parts[0].value.as_mut().unwrap();
    doc["start"] = json!({"x": 1, "y": 2});
    doc["flies"] = json!([{"x": 3, "y": 1, "detour": false}]);
    let mut harness = harness_of(LEVELS, host);
    let map = harness
        .get_by_role_and_label(
            Role::Image,
            "Tile map, 4 x 3 cells; on it: Flies 1, Start 1",
        )
        .rect();
    let side = map.width().min(crate::media::TILE_CELL * 4.0) / 4.0;
    let at = |[row, col]: [f32; 2]| map.min + egui::vec2(side * (col + 0.5), side * (row + 0.5));
    // Each marker is drawn over its own cell.
    let centres: Vec<Pos2> = harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Circle(circle) if map.contains(circle.center) => Some(circle.center),
            _ => None,
        })
        .collect();
    for cell in [[2.0, 1.0], [1.0, 3.0]] {
        assert!(
            centres.iter().any(|c| c.distance(at(cell)) < side / 2.0),
            "no marker on {cell:?}: {centres:?}"
        );
    }
    changes(&mut harness);
    super::media_panels::drag(&mut harness, at([2.0, 1.0]), at([0.0, 2.0]));
    assert_eq!(
        changes(&mut harness),
        [Mutation::SetPartValue {
            item: "level/level-1".into(),
            slot: "tilemap".into(),
            path: "/start".into(),
            value: json!({"x": 2, "y": 0}),
        }]
    );
}

#[test]
fn a_marker_on_a_cell_too_small_to_read_is_a_dot() {
    let mut host = host_with(separate_set());
    let level = host.items.get_mut("level/level-1").unwrap();
    let doc = level.parts[0].value.as_mut().unwrap();
    doc["grid"] = json!([vec![0; 100]]);
    doc["flies"] = json!([{"col": 1, "row": 0}]);
    let harness = harness_of(LEVEL_CHECK, host);
    let texts = |harness: &Harness<'static, Bench>| {
        harness
            .output()
            .shapes
            .iter()
            .filter(|clipped| matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text() == "F"))
            .count()
    };
    assert!(
        harness
            .query_by_label("Tile map, 100 x 1 cells; on it: Flies 1")
            .is_some()
    );
    assert_eq!(texts(&harness), 0);
}

#[test]
fn each_cell_draws_its_tiles_picture_and_empty_cells_draw_none() {
    let harness = harness_of(LEVEL_CHECK, host_with(separate_set()));
    let drawn = drawn(&harness);
    // grass-top (1) is the first tile, dirt (2) the second, wood-platform
    // (3) the third, water-hazard (5) the fifth.
    for address in ["tiles", "tiles#2", "tiles#3", "tiles#5"] {
        assert!(
            drawn.contains(&format!("tileset/pond-tiles@{address}")),
            "{address} not drawn: {drawn:?}"
        );
    }
    // Nothing is a lily pad or a flower, and the empty cells draw nothing.
    for address in ["tiles#4", "tiles#6"] {
        assert!(
            !drawn.contains(&format!("tileset/pond-tiles@{address}")),
            "{address} drawn: {drawn:?}"
        );
    }
}

#[test]
fn an_atlas_sheet_is_cut_into_its_tiles() {
    let harness = harness_of(LEVELS, host_with(atlas_set()));
    // Six cells of 16 in a 96 x 16 sheet: six tiles, all named.
    for name in ["grass-top", "flower-deco"] {
        assert!(
            harness
                .query_by_role_and_label(Role::Button, &format!("Tile {name}"))
                .is_some(),
            "no {name} in the palette"
        );
    }
    let drawn = drawn(&harness);
    assert!(drawn.contains(&"tileset/pond-tiles@tiles".to_owned()));
    assert!(drawn.iter().all(|one| !one.contains('#')), "{drawn:?}");
}

/// Run 6's Tileset panel: the sets as a gallery, the picked set's tiles
/// on a canvas to paint.
const TILESET: &str = r#"
panel_id: tileset
title: "Tileset"
layout: { split: { a: gallery, b: canvas, direction: horizontal, ratio: 0.35 } }
selections:
  tileset: { kind: tileset, default: first }
components:
  - slot: gallery
    component: view.gallery
    bind: { items: [tileset] }
    props: { asset: tiles, caption: title }
    controllers: [{ pack: ctl.select, into: tileset }]
  - slot: canvas
    component: view.image_canvas
    bind: { item: $tileset, asset: tiles }
    controllers: [ctl.pixel_edit, ctl.navigate]
"#;

fn tileset_host(set: SliceItem) -> FakeHost {
    let mut host = host_with(set);
    for n in 1..=6 {
        host.sizes
            .insert(format!("tileset/pond-tiles@tiles#{n}"), [16, 16]);
    }
    host.sizes
        .entry("tileset/pond-tiles@tiles".into())
        .or_insert([16, 16]);
    host
}

#[test]
fn the_gallery_shows_each_tile_of_a_set() {
    let harness = harness_of(TILESET, tileset_host(separate_set()));
    for n in 1..=6 {
        assert!(
            harness
                .query_by_role_and_label(Role::Button, &format!("Pond Tiles {n}"))
                .is_some(),
            "no card for tile {n}"
        );
    }
    let drawn = drawn(&harness);
    assert!(drawn.contains(&"tileset/pond-tiles@tiles#6".to_owned()));
}

#[test]
fn the_canvas_picks_which_tile_of_a_set_to_paint() {
    let mut harness = harness_of(TILESET, tileset_host(separate_set()));
    // Each tile is offered; the first is on the canvas.
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Pond Tiles (pond-tiles-tiles.png)")
            .is_some()
    );
    harness.get_by_label("pond-tiles-tiles-3.png").click();
    harness.run_ok();
    let canvas = harness
        .get_by_role_and_label(Role::Image, "Pond Tiles (pond-tiles-tiles-3.png)")
        .rect();
    changes(&mut harness);
    let at = canvas.center();
    tap(&mut harness, at);
    let changes = changes(&mut harness);
    assert!(
        changes.iter().any(|change| matches!(
            change,
            Mutation::AddEditLayer { slot, .. } if slot == "tiles#3"
        )),
        "{changes:?}"
    );
}

/// Run 6's level fields, its links among them.
const LEVEL_FIELDS: &str = r#"
panel_id: levels
title: "Levels"
layout: { single: fields }
components:
  - slot: fields
    component: view.field_grid
    bind: { item: "level/level-1" }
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
            "tileset": {"type": "string", "format": "ref:tileset", "x-link": true},
            "soundtrack": {"type": "string", "format": "ref:soundtrack", "x-link": true},
        }
    })
}

#[test]
fn a_levels_links_are_picked_in_its_form() {
    let mut host = host_with(separate_set());
    host.schemas.insert("level".into(), level_schema());
    let other = item("tileset", "cave-tiles", json!({"title": "Cave Tiles"}));
    host.items.insert(other.key.clone(), other);
    let track = item("soundtrack", "loop", json!({"title": "Lily Pad Loop"}));
    host.items.insert(track.key.clone(), track);
    let mut harness = harness_of(LEVEL_FIELDS, host);
    // The tile set it links to is shown and can be changed.
    let tileset = harness.get_by_role_and_label(Role::ComboBox, "Tileset");
    assert_eq!(
        tileset.accesskit_node().value().as_deref(),
        Some("Pond Tiles")
    );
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
            from: "level/level-1".into(),
            link: "tileset".into(),
            to: "tileset/cave-tiles".into(),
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
            from: "level/level-1".into(),
            link: "tileset".into(),
            to: "tileset/pond-tiles".into(),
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
            from: "level/level-1".into(),
            link: "soundtrack".into(),
            to: "soundtrack/loop".into(),
        }]
    );
}

#[test]
fn an_atlas_sheet_on_the_canvas_shows_its_tiles() {
    let harness = harness_of(TILESET, tileset_host(atlas_set()));
    assert!(
        harness
            .query_by_label_contains("6 tiles of 16 x 16")
            .is_some()
    );
    // A sheet of two rows, its pictures not here yet: the gallery's cards
    // wait in a well, the canvas still cuts it.
    let mut host = tileset_host(atlas_set());
    host.sizes
        .insert("tileset/pond-tiles@tiles".into(), [32, 32]);
    let harness = harness_of(TILESET, host);
    assert!(
        harness
            .query_by_label_contains("4 tiles of 16 x 16")
            .is_some()
    );
    let mut host = tileset_host(atlas_set());
    host.sizes
        .insert("tileset/pond-tiles@tiles".into(), [32, 32]);
    host.images.clear();
    let harness = harness_of(TILESET, host);
    assert!(
        harness
            .query_by_role_and_label(egui::Role::Button, "Pond Tiles 4")
            .is_some()
    );
}

#[test]
fn a_sets_files_wait_for_their_pictures_and_a_canvas_with_no_state_picks_one() {
    let mut host = tileset_host(separate_set());
    host.images.remove("tileset/pond-tiles@tiles#2");
    let mut harness = harness_of(TILESET, host);
    let mut saved = harness.state().view.view_state().clone();
    saved.components.remove("canvas");
    harness.state_mut().view.restore(saved);
    harness.run_ok();
    harness.get_by_label("pond-tiles-tiles-2.png").click();
    harness.run_ok();
    let state = harness.state().view.view_state();
    assert_eq!(state.components["$picked"]["tileset/pond-tiles"], json!(1));
}

#[test]
fn unknown_values_draw_as_warnings_and_a_map_of_characters_erases_to_a_dot() {
    // A value the legend doesn't name is drawn, marked, as a warning.
    let mut host = host_with(separate_set());
    let mut level = level();
    level.parts[0].value = Some(json!({"grid": [[0, 9, 1, 1]], "legend": legend()}));
    host.items.insert(level.key.clone(), level);
    let harness = harness_of(LEVEL_CHECK, host);
    assert!(harness.query_by_label("Tile map, 4 x 1 cells").is_some());
    // Characters with no empty one named: a dot.
    let rows = item("level", "rows", json!({"cells": ["ab"]}));
    let slice = ModelSlice::Item { item: rows };
    let empty = serde_json::Map::new();
    let host = FakeHost::default();
    let grid = crate::media::grid_of(&slice, &crate::view::Props::new(&empty), None, &host);
    assert_eq!(grid.unwrap().eraser(), json!("."));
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
    bind: { item: "level/level-1" }
    props: { fields: [tracks] }
"#;
    let mut host = host_with(separate_set());
    host.schemas.insert(
        "level".into(),
        json!({"properties": {"tracks": {"type": "array",
            "items": {"type": "string", "format": "ref:soundtrack"}, "x-link": true}}}),
    );
    let track = item("soundtrack", "loop", json!({"title": "Lily Pad Loop"}));
    host.items.insert(track.key.clone(), track);
    let mut level = level();
    level
        .refs
        .insert("tracks".into(), vec!["soundtrack/loop".into()]);
    host.items.insert(level.key.clone(), level);
    let harness = harness_of(yaml, host);
    assert!(harness.query_by_label_contains("Lily Pad Loop").is_some());
}

/// The gallery cards marked selected, by label.
fn ringed(harness: &Harness<'static, Bench>) -> Vec<String> {
    harness
        .query_all_by_role(Role::Button)
        .filter(|node| node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
        .filter_map(|node| node.accesskit_node().label())
        .filter(|label| label.starts_with("Pond Tiles "))
        .collect()
}

#[test]
fn only_the_picked_tile_of_the_selected_set_is_ringed_and_both_views_agree() {
    let mut harness = harness_of(TILESET, tileset_host(separate_set()));
    // The set is selected; its first tile is the one shown.
    assert_eq!(ringed(&harness), ["Pond Tiles 1"]);
    // Picked on the canvas: the gallery rings that tile alone.
    harness.get_by_label("pond-tiles-tiles-3.png").click();
    harness.run_ok();
    assert_eq!(ringed(&harness), ["Pond Tiles 3"]);
    // Picked in the gallery: the canvas shows it.
    harness.get_by_label("Pond Tiles 5").click();
    harness.run_ok();
    assert_eq!(ringed(&harness), ["Pond Tiles 5"]);
    assert!(
        harness
            .query_by_role_and_label(Role::Image, "Pond Tiles (pond-tiles-tiles-5.png)")
            .is_some()
    );
}

#[test]
fn a_tile_the_set_names_is_called_by_its_name() {
    let mut set = separate_set();
    set.fields.insert(
        "tile_names".into(),
        json!([
            "grass-top",
            "dirt",
            "",
            "lily-pad",
            "water-hazard",
            "flower-deco"
        ]),
    );
    let harness = harness_of(TILESET, tileset_host(set));
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "grass-top")
            .is_some()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Pond Tiles 3")
            .is_some()
    );
}

/// Live run 9's Level Editor shape: the map in a pane beside its tiles.
const MAP_IN_A_PANE: &str = r#"
panel_id: levels
title: "Levels"
layout: { split: { direction: horizontal, ratio: 0.7, a: map, b: tiles } }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/level-1" }
    props: { part: tilemap, tiles_via_link: tileset }
    controllers: [ctl.tile_paint, ctl.navigate]
  - slot: tiles
    component: view.gallery
    bind: { linked: ["level/level-1", tileset] }
"#;

#[test]
fn a_map_alone_in_its_pane_fits_the_pane_with_square_cells() {
    let size = egui::vec2(1200.0, 800.0);
    let harness = panel_harness(
        view_of(MAP_IN_A_PANE, None),
        host_with(separate_set()),
        size,
    );
    let map = harness
        .get_by_role_and_label(Role::Image, "Tile map, 4 x 3 cells")
        .rect();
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
        host_with(separate_set()),
        egui::vec2(1200.0, 600.0),
    );
    let well = harness
        .get_by_role_and_label(Role::Image, "Tile map, 4 x 3 cells")
        .rect();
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
        host_with(separate_set()),
        egui::vec2(1200.0, 800.0),
    );
    let label = "Tile map, 4 x 3 cells";
    let well = harness.get_by_role_and_label(Role::Image, label).rect();
    let before = cells_drawn(&harness, well);
    harness
        .get_by_role_and_label(Role::Button, "Zoom out")
        .click();
    harness.run_ok();
    let well = harness.get_by_role_and_label(Role::Image, label).rect();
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
    let mut host = host_with(separate_set());
    let level = host.items.get_mut("level/level-1").unwrap();
    level.parts[0].value.as_mut().unwrap()["grid"] = json!([vec![1; 30], vec![2; 30]]);
    let size = egui::vec2(1200.0, 800.0);
    let harness = panel_harness(view_of(MAP_IN_A_PANE, None), host, size);
    let well = harness
        .get_by_role_and_label(Role::Image, "Tile map, 30 x 2 cells")
        .rect();
    assert!(well.height() > size.y * 0.6, "the well is only {well:?}");
    let map = cells_drawn(&harness, well);
    assert!(
        (map.center().y - well.center().y).abs() < 2.0,
        "{map:?} is not in the middle of {well:?}"
    );
    let button = harness.get_by_role_and_label(Role::Button, "Fit").rect();
    assert!(button.bottom() <= size.y, "Fit at {button:?}");
}
