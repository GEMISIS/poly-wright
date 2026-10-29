use std::collections::BTreeMap;

use egui_kittest::kittest::Queryable;
use panel_spec::{Binding, EditPolicy, ItemRef, Source};

use super::*;
use crate::tests::{FakeHost, item, pack_cx, panel_harness, view_of};
use crate::theme::Theme;
use panel_spec::slice::Mutation;

fn level(policy: EditPolicy) -> ModelSlice {
    let mut one = item("level", "one", json!({"cells": [[0, 1], [null, 0]]}));
    one.policy = policy;
    ModelSlice::Item { item: one }
}

fn paint(
    slice: &ModelSlice,
    state: &mut ViewState,
    cells: &[[u32; 2]],
    params: serde_json::Value,
) -> PackOutput {
    let theme = Theme::default();
    let host = FakeHost::default();
    let decls = BTreeMap::new();
    let mut ask = json!({"pack": "ctl.tile_paint"});
    for (key, value) in params.as_object().unwrap() {
        ask[key] = value.clone();
    }
    let attached = PackRef::from_value(ask).unwrap();
    let mut binding = Binding::new(Source::Item(ItemRef::Key("level/one".into())));
    binding.props.insert("tiles_via_link".into(), json!("set"));
    let cx = pack_cx(&theme, &host, &attached, &decls, Some(&binding));
    let response = ViewResponse {
        cells: cells.to_vec(),
        ..ViewResponse::default()
    };
    TilePaint.handle_input(&cx, state, slice, &response)
}

fn hand(tile: serde_json::Value) -> ViewState {
    let mut state = ViewState::default();
    state
        .components
        .insert("main/ctl.tile_paint".into(), json!({ "tile": tile }));
    state
}

#[test]
fn a_cell_takes_the_tile_in_hand_unless_it_has_it() {
    let slice = level(EditPolicy::Authored);
    // The first tile until one is picked.
    let out = paint(&slice, &mut ViewState::default(), &[[1, 0]], json!({}));
    assert_eq!(
        out.mutations,
        [Mutation::SetField {
            item: "level/one".into(),
            path: "/cells/1/0".into(),
            value: json!(0),
        }]
    );
    assert!(paint(&slice, &mut ViewState::default(), &[[0, 0]], json!({})).is_empty());
    let out = paint(&slice, &mut hand(json!("erase")), &[[0, 1]], json!({}));
    assert_eq!(out.mutations.len(), 1);
    assert!(paint(&slice, &mut hand(json!("select")), &[[0, 1]], json!({})).is_empty());
    // A tile the palette no longer has paints nothing.
    assert!(paint(&slice, &mut hand(json!(99)), &[[0, 1]], json!({})).is_empty());
    // No gesture, or past the grid: nothing.
    assert!(paint(&slice, &mut hand(json!(1)), &[], json!({})).is_empty());
    assert!(paint(&slice, &mut hand(json!(1)), &[[5, 5]], json!({})).is_empty());
    // The field the params name.
    let out = paint(
        &slice,
        &mut hand(json!(1)),
        &[[1, 1]],
        json!({"field": "cells"}),
    );
    assert_eq!(out.mutations.len(), 1);
    let elsewhere = paint(
        &slice,
        &mut hand(json!(1)),
        &[[1, 1]],
        json!({"field": "other"}),
    );
    assert!(elsewhere.is_empty());
    // A stroke over a row is one change of the row.
    let out = paint(&slice, &mut hand(json!(2)), &[[0, 0], [0, 1]], json!({}));
    assert_eq!(
        out.mutations,
        [Mutation::SetField {
            item: "level/one".into(),
            path: "/cells/0".into(),
            value: json!([2, 2]),
        }]
    );
}

#[test]
fn a_field_is_painted_where_it_is_and_others_are_refused() {
    let field = ModelSlice::Field {
        item: "level/one".into(),
        path: "/layers/0".into(),
        value: json!([[0]]),
    };
    let out = paint(&field, &mut hand(json!(2)), &[[0, 0]], json!({}));
    assert_eq!(
        out.mutations,
        [Mutation::SetField {
            item: "level/one".into(),
            path: "/layers/0/0/0".into(),
            value: json!(2),
        }]
    );
    let locked = level(EditPolicy::Locked);
    assert!(paint(&locked, &mut hand(json!(1)), &[[1, 0]], json!({})).is_empty());
    assert!(
        paint(
            &ModelSlice::Pending,
            &mut hand(json!(1)),
            &[[0, 0]],
            json!({})
        )
        .is_empty()
    );
}

#[test]
fn the_palette_is_numbered_without_tiles_and_says_why_when_refused() {
    let yaml = r#"
panel_id: map
title: "Map"
layout: { single: map }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/one" }
    controllers: [ctl.tile_paint]
"#;
    let mut host = FakeHost::default();
    let ModelSlice::Item { item } = level(EditPolicy::Authored) else {
        unreachable!()
    };
    host.items.insert(item.key.clone(), item);
    let mut harness = panel_harness(view_of(yaml, None), host, egui::vec2(600.0, 500.0));
    assert!(harness.query_by_label(&format!("Tile {PLAIN}")).is_some());
    // The first tile is in hand, and the view is told what it paints.
    let state = harness.state().view.view_state();
    assert_eq!(state.components["map"]["ink"], json!(0));
    harness.get_by_label("Tile 3").click();
    harness.run_ok();
    let state = harness.state().view.view_state();
    assert_eq!(state.components["map/ctl.tile_paint"]["tile"], json!(2));
    assert_eq!(state.components["map"]["tool"], json!("paint"));
    assert_eq!(state.components["map"]["ink"], json!(2));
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
    let mut locked = FakeHost::default();
    let ModelSlice::Item { item } = level(EditPolicy::Locked) else {
        unreachable!()
    };
    locked.items.insert(item.key.clone(), item);
    let harness = panel_harness(view_of(yaml, None), locked, egui::vec2(600.0, 500.0));
    assert!(harness.query_by_label("Level is locked").is_some());
    let none = FakeHost {
        pending: true,
        ..FakeHost::default()
    };
    let harness = panel_harness(view_of(yaml, None), none, egui::vec2(600.0, 500.0));
    assert!(
        harness
            .query_by_label("There is no map to paint here")
            .is_some()
    );
}

#[test]
fn without_a_binding_the_defaults_name_the_field_and_link() {
    let theme = Theme::default();
    let host = FakeHost::default();
    let decls = BTreeMap::new();
    let attached = PackRef::new("ctl.tile_paint");
    let cx = pack_cx(&theme, &host, &attached, &decls, None);
    let response = ViewResponse {
        cells: vec![[1, 0]],
        ..ViewResponse::default()
    };
    let slice = level(EditPolicy::Authored);
    let out = TilePaint.handle_input(&cx, &mut ViewState::default(), &slice, &response);
    assert_eq!(out.mutations.len(), 1);
}

/// A level whose layout is a JSON part of rows of characters.
fn laid_out(policy: EditPolicy) -> panel_spec::slice::SliceItem {
    let mut one = item("level", "one", json!({"title": "One"}));
    one.policy = policy;
    let mut part =
        panel_spec::slice::SlicePart::made("layout", "levels/one.json", "application/json");
    part.value = Some(json!({
        "tile_legend": {".": null, "#": "ground", "=": "platform"},
        "tile_order": ["ground", "dirt", "platform"],
        "tiles": ["..=", "##."]
    }));
    one.parts.push(part);
    one.refs.insert("tileset".into(), vec!["tile/grass".into()]);
    one
}

const LAYOUT: &str = r#"
panel_id: map
title: "Map"
layout: { single: map }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: "level/one", part: layout }
    props: { tiles_via_link: tileset }
    controllers: [ctl.tile_paint]
"#;

#[test]
fn a_part_s_rows_of_characters_are_painted_back_into_its_file() {
    let mut host = FakeHost::default();
    let one = laid_out(EditPolicy::Authored);
    host.items.insert(one.key.clone(), one);
    let mut harness = panel_harness(view_of(LAYOUT, None), host, egui::vec2(600.0, 500.0));
    // The legend's tiles, by name.
    assert!(harness.query_by_label("Tile ground").is_some());
    harness.get_by_label("Tile platform").click();
    harness.run_ok();
    let state = harness.state().view.view_state();
    assert_eq!(state.components["map/ctl.tile_paint"]["tile"], json!(2));
    // Painting the top left cell rewrites its row in the part's file.
    let theme = Theme::default();
    let host = FakeHost::default();
    let decls = BTreeMap::new();
    let attached = PackRef::new("ctl.tile_paint");
    let mut binding = Binding::new(Source::Item(ItemRef::Key("level/one".into())));
    binding.props.insert("part".into(), json!("layout"));
    let mut props = serde_json::Map::new();
    props.insert("tiles_via_link".into(), json!("tileset"));
    let cx = PackCx {
        props: &props,
        ..pack_cx(&theme, &host, &attached, &decls, Some(&binding))
    };
    let response = ViewResponse {
        cells: vec![[0, 0]],
        ..ViewResponse::default()
    };
    let slice = ModelSlice::Item {
        item: laid_out(EditPolicy::Authored),
    };
    let out = TilePaint.handle_input(&cx, &mut hand(json!(0)), &slice, &response);
    assert_eq!(
        out.mutations,
        [Mutation::SetPartValue {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/tiles/0".into(),
            value: json!("#.="),
        }]
    );
    // Erase writes the legend's empty character.
    let response = ViewResponse {
        cells: vec![[1, 0]],
        ..ViewResponse::default()
    };
    let out = TilePaint.handle_input(&cx, &mut hand(json!("erase")), &slice, &response);
    assert_eq!(
        out.mutations,
        [Mutation::SetPartValue {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/tiles/1".into(),
            value: json!(".#."),
        }]
    );
    // A locked level's part is not painted, and says why.
    let locked = ModelSlice::Item {
        item: laid_out(EditPolicy::Locked),
    };
    assert!(
        TilePaint
            .handle_input(&cx, &mut hand(json!(0)), &locked, &response)
            .is_empty()
    );
    let mut host = FakeHost::default();
    let one = laid_out(EditPolicy::Locked);
    host.items.insert(one.key.clone(), one);
    let harness = panel_harness(view_of(LAYOUT, None), host, egui::vec2(600.0, 500.0));
    assert!(harness.query_by_label("Level is locked").is_some());
    // A value bound on its own has nowhere to paint.
    let value = ModelSlice::Value {
        value: json!([[0]]),
    };
    assert!(
        TilePaint
            .handle_input(&cx, &mut hand(json!(0)), &value, &response)
            .is_empty()
    );
}

#[test]
fn a_swatch_says_what_it_writes() {
    // Hovering a named tile tells its name and value; an unnamed one its
    // number and value.
    let mut host = FakeHost::default();
    let one = laid_out(EditPolicy::Authored);
    host.items.insert(one.key.clone(), one);
    let mut harness = panel_harness(view_of(LAYOUT, None), host, egui::vec2(600.0, 500.0));
    harness.get_by_label("Tile ground").hover();
    harness.run_ok();
    assert!(
        harness
            .query_by_label_contains("ground (writes #)")
            .is_some()
    );
    let swatch = Swatch {
        tile: 0,
        value: json!(null),
        name: None,
    };
    assert_eq!(swatch.label(), "Tile 1");
}

#[test]
fn a_dragged_marker_is_one_change_of_where_its_part_holds_it() {
    let theme = Theme::default();
    let host = FakeHost::default();
    let decls = BTreeMap::new();
    let attached = PackRef::new("ctl.tile_paint");
    let mut binding = Binding::new(Source::Item(ItemRef::Key("level/one".into())));
    binding.props.insert("part".into(), json!("layout"));
    let cx = pack_cx(&theme, &host, &attached, &decls, Some(&binding));
    let with_goal = |policy| {
        let mut one = laid_out(policy);
        let part = one.parts[0].value.as_mut().unwrap();
        part["goal"] = json!([2, 1]);
        ModelSlice::Item { item: one }
    };
    let dropped = |pointer: &str, to: [u32; 2]| ViewResponse {
        marker: Some(crate::view::MarkerMove {
            pointer: pointer.into(),
            to,
        }),
        ..ViewResponse::default()
    };
    // Whatever the hand holds, the goal moves in the form it is kept.
    let slice = with_goal(EditPolicy::Authored);
    let response = dropped("/goal", [0, 0]);
    let out = TilePaint.handle_input(&cx, &mut hand(json!("select")), &slice, &response);
    assert_eq!(
        out.mutations,
        [Mutation::SetPartValue {
            item: "level/one".into(),
            slot: "layout".into(),
            path: "/goal".into(),
            value: json!([0, 0]),
        }]
    );
    // Nothing placed there, a locked level, or a map in a field: nothing.
    let none = |slice: &ModelSlice, response: &ViewResponse| {
        TilePaint
            .handle_input(&cx, &mut ViewState::default(), slice, response)
            .is_empty()
    };
    assert!(none(&slice, &dropped("/flies/0", [0, 0])));
    assert!(none(&slice, &dropped("/goal", [1, 2])));
    assert!(none(&with_goal(EditPolicy::Locked), &response));
    assert!(none(&level(EditPolicy::Authored), &response));
}
