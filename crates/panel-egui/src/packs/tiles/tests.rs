use std::collections::BTreeMap;

use egui_kittest::kittest::Queryable;
use panel_spec::slice::{Mutation, SliceItem};
use panel_spec::{Binding, EditPolicy, ItemRef, Source};

use super::*;
use crate::tests::contracts::{LAYOUT, LEVEL, SET, level, old_pond_map, pond_map, tile_set};
use crate::tests::{FakeHost, item, pack_cx, panel_harness, view_of};
use crate::theme::Theme;

/// The link a field grid's level links its set through; only a prop or
/// the pack's `link` param names it ([`via`]).
const VIA: &str = "tiles";

/// The binding props that name the link.
fn via() -> Value {
    json!({"tiles_via_link": VIA})
}

/// A level whose `cells` field names the set's tiles, linked by [`VIA`].
fn field_level(policy: EditPolicy) -> SliceItem {
    let mut one = item(
        "level",
        "one",
        json!({"cells": [[null, "dirt"], ["grass-top", null]]}),
    );
    one.policy = policy;
    one.refs.insert(VIA.into(), vec![SET.into()]);
    one
}

fn linked() -> ModelSlice {
    ModelSlice::Collection {
        items: vec![tile_set()],
    }
}

/// What the pack writes for `response` on `slice`, the pack attached
/// with `params`, the binding's props `props`.
fn handle(
    slice: &ModelSlice,
    state: &mut ViewState,
    response: &ViewResponse,
    (params, props): (Value, Value),
) -> PackOutput {
    let theme = Theme::default();
    let host = FakeHost::default();
    let decls = BTreeMap::new();
    let mut ask = json!({"pack": "ctl.tile_paint"});
    for (key, value) in params.as_object().unwrap() {
        ask[key] = value.clone();
    }
    let attached = PackRef::from_value(ask).unwrap();
    let mut binding = Binding::new(Source::Item(ItemRef::Key(LEVEL.into())));
    for (key, value) in props.as_object().unwrap() {
        binding.props.insert(key.clone(), value.clone());
    }
    let linked = linked();
    let cx = PackCx {
        linked: Some(&linked),
        ..pack_cx(&theme, &host, &attached, &decls, Some(&binding))
    };
    TilePaint.handle_input(&cx, state, slice, response)
}

fn cells(cells: &[[u32; 2]]) -> ViewResponse {
    ViewResponse {
        cells: cells.to_vec(),
        ..ViewResponse::default()
    }
}

fn paint(slice: &ModelSlice, state: &mut ViewState, at: &[[u32; 2]], params: Value) -> PackOutput {
    handle(slice, state, &cells(at), (params, via()))
}

fn hand(tile: Value) -> ViewState {
    let mut state = ViewState::default();
    state
        .components
        .insert("main/ctl.tile_paint".into(), json!({ "tile": tile }));
    state
}

fn set_field(path: &str, value: Value) -> Mutation {
    Mutation::SetField {
        item: LEVEL.into(),
        path: path.into(),
        value,
    }
}

#[test]
fn a_cell_takes_the_tile_in_hand_by_name_unless_it_has_it() {
    let slice = ModelSlice::Item {
        item: field_level(EditPolicy::Authored),
    };
    // The first tile until one is picked.
    let out = paint(&slice, &mut ViewState::default(), &[[0, 0]], json!({}));
    assert_eq!(out.mutations, [set_field("/cells/0/0", json!("grass-top"))]);
    assert!(paint(&slice, &mut ViewState::default(), &[[1, 0]], json!({})).is_empty());
    // Erase writes null.
    let out = paint(&slice, &mut hand(json!("erase")), &[[0, 1]], json!({}));
    assert_eq!(out.mutations, [set_field("/cells/0/1", Value::Null)]);
    assert!(paint(&slice, &mut hand(json!("select")), &[[0, 1]], json!({})).is_empty());
    // A tile the palette no longer has paints nothing.
    assert!(paint(&slice, &mut hand(json!(99)), &[[0, 1]], json!({})).is_empty());
    // No gesture, or past the grid: nothing.
    assert!(paint(&slice, &mut hand(json!(1)), &[], json!({})).is_empty());
    assert!(paint(&slice, &mut hand(json!(1)), &[[5, 5]], json!({})).is_empty());
    // The field the params name.
    let out = paint(
        &slice,
        &mut hand(json!(2)),
        &[[1, 1]],
        json!({"field": "cells"}),
    );
    assert_eq!(out.mutations, [set_field("/cells/1/1", json!("stone"))]);
    let elsewhere = paint(
        &slice,
        &mut hand(json!(1)),
        &[[1, 1]],
        json!({"field": "other"}),
    );
    assert!(elsewhere.is_empty());
    // A stroke over a row is one change of the row.
    let out = paint(&slice, &mut hand(json!(6)), &[[0, 0], [0, 1]], json!({}));
    assert_eq!(
        out.mutations,
        [set_field("/cells/0", json!(["leaf", "leaf"]))]
    );
}

#[test]
fn a_bound_field_is_painted_where_it_is_and_others_are_refused() {
    let field = ModelSlice::Field {
        item: LEVEL.into(),
        path: "/layers/0".into(),
        value: json!([[null]]),
    };
    let out = paint(&field, &mut hand(json!("erase")), &[[0, 0]], json!({}));
    assert!(out.is_empty(), "it holds null already");
    let field = ModelSlice::Field {
        item: LEVEL.into(),
        path: "/layers/0".into(),
        value: json!([["dirt"]]),
    };
    let out = paint(&field, &mut hand(json!("erase")), &[[0, 0]], json!({}));
    assert_eq!(out.mutations, [set_field("/layers/0/0/0", Value::Null)]);
    let locked = ModelSlice::Item {
        item: field_level(EditPolicy::Locked),
    };
    assert!(paint(&locked, &mut hand(json!(1)), &[[0, 0]], json!({})).is_empty());
    let pending = paint(
        &ModelSlice::Pending,
        &mut hand(json!(1)),
        &[[0, 0]],
        json!({}),
    );
    assert!(pending.is_empty());
    // A field that isn't rows of names is not painted.
    let odd = ModelSlice::Item {
        item: item("level", "one", json!({"cells": [[0, 1]]})),
    };
    assert!(paint(&odd, &mut hand(json!("erase")), &[[0, 0]], json!({})).is_empty());
}

/// A panel of the level's `cells`, painted.
const FIELD: &str = r#"
panel_id: map
title: "Map"
layout: { single: map }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/one", tiles_via_link: tiles }
    controllers: [ctl.tile_paint]
"#;

fn field_host(level: SliceItem) -> FakeHost {
    let mut host = FakeHost::default();
    host.items.insert(level.key.clone(), level);
    let set = tile_set();
    host.items.insert(set.key.clone(), set);
    host
}

#[test]
fn the_palette_is_the_sets_tiles_and_says_why_when_refused() {
    let host = field_host(field_level(EditPolicy::Authored));
    let mut harness = panel_harness(view_of(FIELD, None), host, egui::vec2(600.0, 500.0));
    assert!(harness.query_by_label("Tile flower").is_some());
    // The first tile is in hand, and the view is told what it paints.
    let state = harness.state().view.view_state();
    assert_eq!(state.components["map"]["ink"], json!(0));
    harness.get_by_label("Tile stone").click();
    harness.run_ok();
    let state = harness.state().view.view_state();
    assert_eq!(state.components["map/ctl.tile_paint"]["tile"], json!(2));
    assert_eq!(state.components["map"]["tool"], json!("paint"));
    assert_eq!(state.components["map"]["ink"], json!(2));
    // Hovering a tile says its name.
    harness.get_by_label("Tile stone").hover();
    harness.run_ok();
    assert!(harness.query_by_label("stone").is_some());
    harness.get_by_label(ERASE).click();
    harness.run_ok();
    let state = harness.state().view.view_state();
    assert_eq!(state.components["map"]["ink"], json!("erase"));
    // A map state that is not an object is replaced.
    let mut saved = harness.state().view.view_state().clone();
    saved.components.insert("map".into(), json!(1));
    harness.state_mut().view.restore(saved);
    harness.run_ok();
    harness.get_by_label(SELECT).click();
    harness.run_ok();
    let state = harness.state().view.view_state();
    assert_eq!(state.components["map"]["tool"], json!("select"));
    assert_eq!(state.components["map"]["ink"], Value::Null);
    let locked = field_host(field_level(EditPolicy::Locked));
    let harness = panel_harness(view_of(FIELD, None), locked, egui::vec2(600.0, 500.0));
    assert!(harness.query_by_label("Level is locked").is_some());
    let none = FakeHost {
        pending: true,
        ..FakeHost::default()
    };
    let harness = panel_harness(view_of(FIELD, None), none, egui::vec2(600.0, 500.0));
    assert!(
        harness
            .query_by_label("There is no map to paint here")
            .is_some()
    );
    // With no set there is nothing to paint with but the eraser.
    let mut alone = field_level(EditPolicy::Authored);
    alone.refs.clear();
    let harness = panel_harness(
        view_of(FIELD, None),
        field_host(alone),
        egui::vec2(600.0, 500.0),
    );
    assert!(harness.query_by_label(NO_TILES).is_some());
    assert!(harness.query_by_label(ERASE).is_some());
    let swatch = Swatch {
        tile: 0,
        value: json!("dirt"),
        name: "dirt".into(),
    };
    assert_eq!(swatch.label(), "Tile dirt");
}

#[test]
fn without_a_binding_the_params_name_the_field_and_link() {
    let theme = Theme::default();
    let host = FakeHost::default();
    let decls = BTreeMap::new();
    let mut attached = PackRef::new("ctl.tile_paint");
    attached.params.insert("link".into(), json!(VIA));
    let linked = linked();
    let cx = PackCx {
        linked: Some(&linked),
        ..pack_cx(&theme, &host, &attached, &decls, None)
    };
    let slice = ModelSlice::Item {
        item: field_level(EditPolicy::Authored),
    };
    let out = TilePaint.handle_input(&cx, &mut ViewState::default(), &slice, &cells(&[[0, 0]]));
    assert_eq!(out.mutations.len(), 1);
    // With nothing naming the link, no set is linked: no palette, so
    // nothing to paint with.
    let bare = PackRef::new("ctl.tile_paint");
    let cx = PackCx {
        linked: Some(&linked),
        ..pack_cx(&theme, &host, &bare, &decls, None)
    };
    let out = TilePaint.handle_input(&cx, &mut ViewState::default(), &slice, &cells(&[[0, 0]]));
    assert!(out.mutations.is_empty());
}

/// The pond level, its map `map`.
fn pond(map: Option<Value>, policy: EditPolicy) -> ModelSlice {
    let mut one = level(map);
    one.policy = policy;
    ModelSlice::Item { item: one }
}

fn part(path: &str, value: Value) -> Mutation {
    Mutation::SetPartValue {
        item: LEVEL.into(),
        slot: LAYOUT.into(),
        path: path.into(),
        value,
    }
}

#[test]
fn a_maps_cells_are_painted_back_under_its_grid() {
    let slice = pond(Some(pond_map()), EditPolicy::Authored);
    let on_part = (json!({}), json!({"part": LAYOUT}));
    let out = handle(
        &slice,
        &mut hand(json!(6)),
        &cells(&[[0, 0]]),
        on_part.clone(),
    );
    assert_eq!(out.mutations, [part("/grid/0/0", json!("leaf"))]);
    let out = handle(
        &slice,
        &mut hand(json!("erase")),
        &cells(&[[1, 0]]),
        on_part.clone(),
    );
    assert_eq!(out.mutations, [part("/grid/1/0", Value::Null)]);
    // A locked level's map is not painted.
    let locked = pond(Some(pond_map()), EditPolicy::Locked);
    let out = handle(
        &locked,
        &mut hand(json!(6)),
        &cells(&[[0, 0]]),
        on_part.clone(),
    );
    assert!(out.is_empty());
    // A value bound on its own has nowhere to paint.
    let value = ModelSlice::Value {
        value: json!([["dirt"]]),
    };
    assert!(handle(&value, &mut hand(json!(0)), &cells(&[[0, 0]]), on_part).is_empty());
}

#[test]
fn a_dragged_thing_is_one_change_of_its_entity() {
    let dropped = |pointer: &str, to: [u32; 2]| ViewResponse {
        marker: Some(crate::view::MarkerMove {
            pointer: pointer.into(),
            to,
        }),
        ..ViewResponse::default()
    };
    let on_part = (json!({}), json!({"part": LAYOUT}));
    // Whatever the hand holds, the goal moves to the cell it was let go on.
    let slice = pond(Some(pond_map()), EditPolicy::Authored);
    let response = dropped("/entities/2", [2, 1]);
    let out = handle(
        &slice,
        &mut hand(json!("select")),
        &response,
        on_part.clone(),
    );
    assert_eq!(
        out.mutations,
        [part("/entities/2", json!({"kind": "goal", "x": 1, "y": 2}))]
    );
    // Nothing placed there, where it is, a locked level or a field map.
    let none = |slice: &ModelSlice, response: &ViewResponse, props: Value| {
        handle(
            slice,
            &mut ViewState::default(),
            response,
            (json!({}), props),
        )
        .is_empty()
    };
    let at = json!({"part": LAYOUT});
    assert!(none(&slice, &dropped("/entities/9", [0, 0]), at.clone()));
    assert!(none(&slice, &dropped("/entities/2", [0, 3]), at.clone()));
    let locked = pond(Some(pond_map()), EditPolicy::Locked);
    assert!(none(&locked, &response, at));
    let field = ModelSlice::Item {
        item: field_level(EditPolicy::Authored),
    };
    assert!(none(&field, &response, json!({})));
}

#[test]
fn a_press_of_the_views_fix_starts_the_map_over() {
    let fix = ViewResponse {
        fix: true,
        ..ViewResponse::default()
    };
    let on_part = (json!({}), json!({"part": LAYOUT}));
    let row = json!([null, null, null, null]);
    let empty = json!({"width": 4, "height": 3, "tileset": "pond", "grid": [row, row, row], "entities": []});
    let unmade = pond(None, EditPolicy::Authored);
    let out = handle(&unmade, &mut ViewState::default(), &fix, on_part.clone());
    assert_eq!(
        out.mutations,
        [Mutation::StartPart {
            item: LEVEL.into(),
            slot: LAYOUT.into(),
            value: empty.clone(),
        }]
    );
    let old = pond(Some(old_pond_map()), EditPolicy::Authored);
    let out = handle(&old, &mut ViewState::default(), &fix, on_part.clone());
    assert_eq!(out.mutations, [part("", empty)]);
    // Refused when locked; nothing to fix in a map that reads.
    let locked = pond(None, EditPolicy::Locked);
    assert!(handle(&locked, &mut ViewState::default(), &fix, on_part.clone()).is_empty());
    let fine = pond(Some(pond_map()), EditPolicy::Authored);
    assert!(handle(&fine, &mut ViewState::default(), &fix, on_part.clone()).is_empty());
    // A field that isn't rows has no start, and a value nothing to start.
    let odd = ModelSlice::Item {
        item: item("level", "one", json!({"cells": 3})),
    };
    assert!(
        handle(
            &odd,
            &mut ViewState::default(),
            &fix,
            (json!({}), json!({}))
        )
        .is_empty()
    );
    let field = ModelSlice::Field {
        item: LEVEL.into(),
        path: "/cells".into(),
        value: json!(3),
    };
    assert!(
        handle(
            &field,
            &mut ViewState::default(),
            &fix,
            (json!({}), json!({}))
        )
        .is_empty()
    );
    let value = ModelSlice::Value { value: json!(3) };
    assert!(
        handle(
            &value,
            &mut ViewState::default(),
            &fix,
            (json!({}), json!({}))
        )
        .is_empty()
    );
}

#[test]
fn a_kind_in_hand_is_placed_and_erase_takes_things_off_before_tiles() {
    let slice = pond(Some(pond_map()), EditPolicy::Authored);
    let on_part = || (json!({}), json!({"part": LAYOUT}));
    let placed = |more: Value| {
        let mut all = pond_map()["entities"].as_array().unwrap().clone();
        all.extend(more.as_array().unwrap().clone());
        part("/entities", Value::Array(all))
    };
    // A press puts one on its cell; a drag, on the cell it ends on.
    let out = handle(
        &slice,
        &mut hand(json!("place:fly")),
        &cells(&[[1, 1]]),
        on_part(),
    );
    assert_eq!(
        out.mutations,
        [placed(json!([{"kind": "fly", "x": 1, "y": 1}]))]
    );
    let out = handle(
        &slice,
        &mut hand(json!("place:goal")),
        &cells(&[[1, 1], [2, 1], [2, 2]]),
        on_part(),
    );
    assert_eq!(
        out.mutations,
        [placed(json!([{"kind": "goal", "x": 2, "y": 2}]))]
    );
    // One of its kind stands there already, and a kind the spec lacks.
    let again = handle(
        &slice,
        &mut hand(json!("place:start")),
        &cells(&[[0, 0]]),
        on_part(),
    );
    assert!(again.is_empty());
    let unknown = handle(
        &slice,
        &mut hand(json!("place:boss")),
        &cells(&[[1, 1]]),
        on_part(),
    );
    assert!(unknown.is_empty());
    // Erase over a thing takes it off and leaves the tile under it.
    let out = handle(
        &slice,
        &mut hand(json!("erase")),
        &cells(&[[0, 2]]),
        on_part(),
    );
    assert_eq!(
        out.mutations,
        [part(
            "/entities",
            json!([{"kind": "start", "x": 0, "y": 0}, {"kind": "goal", "x": 3, "y": 0}])
        )]
    );
    assert_eq!(place_label("spawn_point"), "Place spawn point");
}
