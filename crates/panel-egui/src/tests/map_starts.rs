//! Live run 13's Level Editor: the level's map was not made, the view
//! said "Not made yet" over a palette with nothing to paint, and the only
//! way to a map was the paid "Lay out tile map". The host says what the
//! map starts from; the user starts it by hand, at the size they choose.

use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::{Mutation, SlicePart};
use serde_json::{Value, json};

use super::*;
use crate::packs::tiles::{START_EMPTY, resized, size_of};

/// A level whose map is its `layout` part, painted.
const LEVEL: &str = r#"
panel_id: levels
title: "Levels"
layout: { single: map }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/one" }
    props: { part: layout, tiles_via_link: tiles }
    controllers: [ctl.tile_paint, ctl.navigate]
"#;

/// What the host says `level/one`'s map starts from: 3 wide, 2 high.
fn start() -> Value {
    json!({"width": 3, "height": 2, "cells": [["empty", "empty", "empty"], ["empty", "empty", "empty"]]})
}

/// A host with `level/one`, its map not made, starting from [`start`].
fn host() -> FakeHost {
    let mut host = FakeHost::default();
    let mut level = item("level", "one", json!({"title": "One"}));
    level.starts.insert("layout".into(), start());
    host.items.insert(level.key.clone(), level);
    host
}

#[test]
fn a_map_not_made_is_started_empty_by_hand_at_its_planned_size() {
    let mut harness = panel_harness(view_of(LEVEL, None), host(), egui::vec2(700.0, 500.0));
    assert!(harness.query_by_label(crate::media::NOT_MADE).is_some());
    // Nothing to paint yet: no palette, a way to start one.
    assert!(harness.query_by_label(crate::packs::tiles::ERASE).is_none());
    let width = harness.get_by_role_and_label(Role::SpinButton, "Width");
    assert_eq!(width.accesskit_node().numeric_value(), Some(3.0));
    harness
        .get_by_role_and_label(Role::Button, START_EMPTY)
        .click();
    harness.run_ok();
    let taken = harness.state_mut().taken();
    assert_eq!(
        taken.mutations(),
        [&Mutation::StartPart {
            item: "level/one".into(),
            slot: "layout".into(),
            value: start(),
        }]
    );
}

#[test]
fn a_map_once_made_is_painted_not_started() {
    let mut host = host();
    let level = host.items.get_mut("level/one").unwrap();
    let mut part = SlicePart::made("layout", "levels/one.json", "application/json");
    part.value = Some(start());
    level.parts.push(part);
    let harness = panel_harness(view_of(LEVEL, None), host, egui::vec2(700.0, 500.0));
    assert!(harness.query_by_label(START_EMPTY).is_none());
    assert!(harness.query_by_label(crate::packs::tiles::ERASE).is_some());
}

#[test]
fn a_locked_level_says_why_it_cant_be_started() {
    let mut host = host();
    host.items.get_mut("level/one").unwrap().policy = panel_spec::EditPolicy::Locked;
    let harness = panel_harness(view_of(LEVEL, None), host, egui::vec2(700.0, 500.0));
    let start = harness.get_by_role_and_label(Role::Button, START_EMPTY);
    assert!(start.accesskit_node().is_disabled());
}

#[test]
fn a_start_is_resized_with_its_empty_cell_whatever_its_rows() {
    // Lists of cells, its size said too.
    let wide = resized(&start(), [4, 1]);
    assert_eq!(
        wide,
        json!({"width": 4, "height": 1, "cells": [["empty", "empty", "empty", "empty"]]})
    );
    // Rows of characters, under `tiles`.
    let text = json!({"tiles": ["..", ".."], "legend": {".": "empty"}});
    assert_eq!(
        resized(&text, [3, 3]),
        json!({"tiles": ["...", "...", "..."], "legend": {".": "empty"}})
    );
    // The whole value a list of rows of numbers.
    assert_eq!(resized(&json!([[-1, -1]]), [1, 2]), json!([[-1], [-1]]));
    // Rows that are neither are kept as they are, as many as asked.
    assert_eq!(resized(&json!([1, 2]), [5, 1]), json!([1]));
    assert_eq!(size_of(&json!({"tiles": ["..", "..."]})), [3, 2]);
    assert_eq!(size_of(&json!([[1, 2]])), [2, 1]);
    // Nothing that reads as rows is left as it is.
    assert_eq!(resized(&json!({"a": 1}), [2, 2]), json!({"a": 1}));
    assert_eq!(resized(&json!({"cells": []}), [2, 2]), json!({"cells": []}));
}
