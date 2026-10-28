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
    cell: [u32; 2],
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
        cell: Some(cell),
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
    let out = paint(&slice, &mut ViewState::default(), [1, 0], json!({}));
    assert_eq!(
        out.mutations,
        [Mutation::SetField {
            item: "level/one".into(),
            path: "/cells/1/0".into(),
            value: json!(0),
        }]
    );
    assert!(paint(&slice, &mut ViewState::default(), [0, 0], json!({})).is_empty());
    let out = paint(&slice, &mut hand(json!("erase")), [0, 1], json!({}));
    assert_eq!(out.mutations.len(), 1);
    assert!(paint(&slice, &mut hand(json!("select")), [0, 1], json!({})).is_empty());
    // Past the grid: nothing.
    assert!(paint(&slice, &mut hand(json!(1)), [5, 5], json!({})).is_empty());
    // The field the params name.
    let out = paint(
        &slice,
        &mut hand(json!(1)),
        [1, 1],
        json!({"field": "cells"}),
    );
    assert_eq!(out.mutations.len(), 1);
    let elsewhere = paint(
        &slice,
        &mut hand(json!(1)),
        [1, 1],
        json!({"field": "other"}),
    );
    assert!(elsewhere.is_empty());
}

#[test]
fn a_field_is_painted_where_it_is_and_others_are_refused() {
    let field = ModelSlice::Field {
        item: "level/one".into(),
        path: "/layers/0".into(),
        value: json!([[0]]),
    };
    let out = paint(&field, &mut hand(json!(2)), [0, 0], json!({}));
    assert_eq!(
        out.mutations,
        [Mutation::SetField {
            item: "level/one".into(),
            path: "/layers/0/0/0".into(),
            value: json!(2),
        }]
    );
    let locked = level(EditPolicy::Locked);
    assert!(paint(&locked, &mut hand(json!(1)), [1, 0], json!({})).is_empty());
    assert!(paint(&ModelSlice::Pending, &mut hand(json!(1)), [0, 0], json!({})).is_empty());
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
    harness.get_by_label("Tile 3").click();
    harness.run_ok();
    let state = harness.state().view.view_state();
    assert_eq!(state.components["map/ctl.tile_paint"]["tile"], json!(2));
    assert_eq!(state.components["map"]["tool"], json!("paint"));
    // A map state that is not an object is replaced.
    let mut saved = harness.state().view.view_state().clone();
    saved.components.insert("map".into(), json!(1));
    harness.state_mut().view.restore(saved);
    harness.run_ok();
    harness.get_by_label("Select").click();
    harness.run_ok();
    assert_eq!(
        harness.state().view.view_state().components["map"]["tool"],
        json!("select")
    );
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
        cell: Some([1, 0]),
        ..ViewResponse::default()
    };
    let slice = level(EditPolicy::Authored);
    let out = TilePaint.handle_input(&cx, &mut ViewState::default(), &slice, &response);
    assert_eq!(out.mutations.len(), 1);
}
