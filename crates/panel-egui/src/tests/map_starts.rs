//! Live run 13's Level Editor: the level's map was not made, the view
//! said "Not made yet" over a palette with nothing to paint, and the only
//! way to a map was the paid "Lay out tile map". Now a map not made, or
//! one that doesn't hold to `tile_map@1` (run 14's own shape), is started
//! empty by hand at its spec's size on its linked set, as one change the
//! user can undo; its agent is only ever named, never started from here.

use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::Mutation;
use serde_json::{Value, json};

use super::contracts::{LAYOUT, LEVEL, level, old_pond_map, pond_map, tile_set};
use super::*;
use crate::media::START_EMPTY;

/// A level whose map is its `layout` part, painted; its tiles come
/// through the ref its spec names.
const PANEL: &str = r#"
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

/// The empty map the level starts from: 4 x 3 on the pond set.
fn empty() -> Value {
    let row = json!([null, null, null, null]);
    json!({"width": 4, "height": 3, "tileset": "pond", "grid": [row, row, row], "entities": []})
}

/// A host with the level, its map `map`, and its tile set.
fn host(map: Option<Value>) -> FakeHost {
    let mut host = FakeHost::default();
    let level = level(map);
    host.items.insert(level.key.clone(), level);
    let set = tile_set();
    host.sizes.insert(format!("{}@sheet", set.key), [128, 16]);
    host.items.insert(set.key.clone(), set);
    host
}

fn harness(host: FakeHost) -> Harness<'static, Bench> {
    panel_harness(view_of(PANEL, None), host, egui::vec2(700.0, 500.0))
}

#[test]
fn a_map_not_made_is_started_empty_at_its_specs_size() {
    let mut harness = harness(host(None));
    assert!(harness.query_by_label(crate::media::NOT_MADE).is_some());
    // Nothing to paint yet: no palette, a way to start one.
    assert!(harness.query_by_label(crate::packs::tiles::ERASE).is_none());
    harness
        .get_by_role_and_label(Role::Button, START_EMPTY)
        .click();
    harness.run_ok();
    let taken = harness.state_mut().taken();
    assert_eq!(
        taken.mutations(),
        [&Mutation::StartPart {
            item: LEVEL.into(),
            slot: LAYOUT.into(),
            value: empty(),
        }]
    );
}

#[test]
fn an_old_shaped_map_is_shown_invalid_and_started_over() {
    let mut harness = harness(host(Some(old_pond_map())));
    assert!(harness.query_by_label(crate::media::INVALID_MAP).is_some());
    assert!(harness.query_by_label(crate::packs::tiles::ERASE).is_none());
    harness
        .get_by_role_and_label(Role::Button, START_EMPTY)
        .click();
    harness.run_ok();
    let taken = harness.state_mut().taken();
    assert_eq!(
        taken.mutations(),
        [&Mutation::SetPartValue {
            item: LEVEL.into(),
            slot: LAYOUT.into(),
            path: String::new(),
            value: empty(),
        }]
    );
}

#[test]
fn a_map_once_made_is_painted_with_its_sets_tiles() {
    let harness = harness(host(Some(pond_map())));
    assert!(harness.query_by_label(START_EMPTY).is_none());
    assert!(harness.query_by_label(crate::packs::tiles::ERASE).is_some());
    // Its palette came through the ref its spec names.
    assert!(harness.query_by_label("Tile grass-top").is_some());
}

#[test]
fn a_locked_level_cant_be_started() {
    let mut host = host(None);
    host.items.get_mut(LEVEL).unwrap().policy = panel_spec::EditPolicy::Locked;
    let mut harness = harness(host);
    let start = harness.get_by_role_and_label(Role::Button, START_EMPTY);
    assert!(start.accesskit_node().is_disabled());
    start.click();
    harness.run_ok();
    assert!(harness.state_mut().taken().mutations().is_empty());
}
