//! A tile set whose sheet is not made yet, end to end against the fake
//! host, shaped like live run 12's project: its spec names its tiles, it
//! has no picture at all. The palette offers each tile by its name,
//! written on it whole; the map's cells say their tiles' names where they
//! fit, and whole when hovered.

use egui::{Pos2, Role};
use egui_kittest::kittest::Queryable;
use panel_spec::slice::{Mutation, PartStatus};
use serde_json::{Value, json};

use super::contracts::{LAYOUT, LEVEL, POND_TILES, level, map_spec, pond_map, tile_set};
use super::*;

/// The level's map, painted.
const LEVELS: &str = r#"
panel_id: level-editor
title: "Level Editor"
layout: { single: map }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/one" }
    props: { part: layout }
    controllers: [ctl.tile_paint, ctl.navigate]
"#;

/// The same map, looked at only.
const CHECK: &str = r#"
panel_id: level-check
title: "Level check"
layout: { single: map }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/one" }
    props: { part: layout }
    controllers: [ctl.navigate]
"#;

/// A host with the level, its map `map` held to a `width` x `height`
/// spec, and the set, its sheet not made yet.
fn pictureless(map: Value, [width, height]: [u32; 2]) -> FakeHost {
    let mut host = FakeHost::default();
    let mut level = level(Some(map));
    level.specs.insert(LAYOUT.into(), map_spec(width, height));
    host.items.insert(level.key.clone(), level);
    let mut set = tile_set();
    set.parts[0].status = PartStatus::Missing;
    host.items.insert(set.key.clone(), set);
    host
}

/// Every text drawn, with where.
fn texts(harness: &Harness<'static, Bench>) -> Vec<(String, egui::Rect)> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                text.galley.rect.translate(text.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect()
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

#[test]
fn with_no_picture_the_palette_offers_every_tile_by_name() {
    let host = pictureless(pond_map(), [4, 3]);
    let mut harness = panel_harness(view_of(LEVELS, None), host, egui::vec2(900.0, 600.0));
    assert!(
        harness
            .query_by_label_contains("its sheet is not made yet")
            .is_some()
    );
    let drawn = texts(&harness);
    for name in POND_TILES {
        let button = harness
            .query_by_role_and_label(Role::Button, &format!("Tile {name}"))
            .unwrap_or_else(|| panic!("no {name} in the palette"))
            .rect();
        // Its name is written on it, whole and inside it.
        assert!(
            drawn
                .iter()
                .any(|(text, at)| text == name && button.contains_rect(*at)),
            "{name} not written inside {button:?}: {drawn:?}"
        );
    }
    harness.get_by_label("Tile wood-platform").click();
    harness.run_ok();
    harness.state_mut().taken();
    let map = harness
        .get_by_role_and_label(
            Role::Image,
            "Tile map, 4 x 3 cells; on it: Start 1, Fly 1, Goal 1",
        )
        .rect();
    let side = map.width().min(crate::media::TILE_CELL * 4.0) / 4.0;
    tap(&mut harness, map.min + egui::vec2(side * 1.5, side * 0.5));
    let taken = harness.state_mut().taken();
    assert_eq!(
        taken.mutations(),
        [&Mutation::SetPartValue {
            item: LEVEL.into(),
            slot: LAYOUT.into(),
            path: "/grid/0/1".into(),
            value: json!("wood-platform"),
        }]
    );
}

#[test]
fn a_cells_name_is_written_only_where_it_fits() {
    // Live run 12's map wrote each cell's name across its neighbours.
    let wide = json!({"width": 30, "height": 2, "tileset": "pond",
        "grid": [vec!["wood-platform"; 30], vec!["dirt"; 30]], "entities": []});
    let host = pictureless(wide, [30, 2]);
    let mut harness = panel_harness(view_of(CHECK, None), host, egui::vec2(700.0, 600.0));
    let map = harness
        .get_by_role_and_label(Role::Image, "Tile map, 30 x 2 cells")
        .rect();
    let side = map.width().min(crate::media::TILE_CELL * 30.0) / 30.0;
    let written: Vec<(String, egui::Rect)> = texts(&harness)
        .into_iter()
        .filter(|(_, at)| map.contains(at.center()))
        .collect();
    assert!(!written.is_empty(), "no cell says what it is");
    for (text, at) in &written {
        assert!(
            at.width() <= side,
            "{text} is {} wide in a {side} cell",
            at.width()
        );
    }
    // Hovered, a cell says its whole name.
    harness.hover_at(map.min + egui::vec2(side * 2.5, side * 0.5));
    for _ in 0..40 {
        harness.step();
    }
    assert!(
        texts(&harness)
            .iter()
            .any(|(text, at)| text == "wood-platform" && at.width() > side),
        "no whole name on hover"
    );
}
