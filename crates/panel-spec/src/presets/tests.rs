//! Tests for presets: loading templates and expanding them.

use serde_json::{Value, json};

use super::*;
use crate::catalog::Catalog;
use crate::error::ErrorCode;
use crate::fixture_tests::model;
use crate::validate::validate;

fn template(value: Value) -> Layout {
    Layout::from_value(value).unwrap()
}

#[test]
fn the_builtin_presets_load() {
    let presets = PresetLayers::builtin();
    assert_eq!(&presets, PresetLayers::builtin_ref());
    for id in ["editor", "browser", "dashboard"] {
        assert!(presets.template(id).is_some(), "{id}");
    }
    assert!(presets.template("nope").is_none());
}

#[test]
fn templates_expand_and_prune() {
    let presets = PresetLayers::builtin();
    let full = presets
        .expand_layout(&template(
            json!({"template": "editor", "main": "c", "side": "s", "bottom": ["b1", "b2"]}),
        ))
        .unwrap();
    assert_eq!(full.slots(), vec!["c", "b1", "b2", "s"]);
    let main_only = presets
        .expand_layout(&template(json!({"template": "editor", "main": "c"})))
        .unwrap();
    assert_eq!(main_only, Layout::Single("c".into()));
    let no_side = presets
        .expand_layout(&template(
            json!({"template": "editor", "main": "c", "bottom": "b"}),
        ))
        .unwrap();
    assert_eq!(no_side.slots(), vec!["c", "b"]);
    let grid = presets
        .expand_layout(&template(
            json!({"template": "dashboard", "cards": ["a", "b", "c", "d", "e"]}),
        ))
        .unwrap();
    let Layout::Grid(grid) = grid else { return };
    assert_eq!((grid.rows, grid.cols, grid.cells.len()), (2, 3, 5));
    let raw = template(json!("x"));
    assert_eq!(presets.expand_layout(&raw).unwrap(), raw);
    let three = presets
        .expand_layout(&template(
            json!({"template": "browser", "list": "l", "detail": ["a", "b", "c"]}),
        ))
        .unwrap();
    let Layout::Split(outer) = three else { return };
    let Layout::Split(detail) = *outer.b else {
        return;
    };
    assert!((detail.ratio - 1.0 / 3.0).abs() < 1e-9);
}

#[test]
fn template_errors() {
    let presets = PresetLayers::builtin();
    let unknown = presets
        .expand_layout(&template(json!({"template": "editr", "main": "c"})))
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::LayoutSlotMismatch);
    assert_eq!(unknown.suggestions, vec!["editor"]);
    let extra = presets
        .expand_layout(&template(
            json!({"template": "editor", "main": "c", "sid": "s"}),
        ))
        .unwrap_err();
    assert_eq!(extra.message, "the editor template has no slot \"sid\"");
    assert_eq!(extra.suggestions, vec!["side"]);
    let missing = presets
        .expand_layout(&template(json!({"template": "editor", "side": "s"})))
        .unwrap_err();
    assert_eq!(
        missing.message,
        "the editor template needs its main slot filled"
    );
}

#[test]
fn every_stack_and_empty_templates() {
    let mut presets = PresetLayers::empty();
    presets
        .load("templates:\n  t:\n    summary: s\n    slots:\n      a: { stack: horizontal }\n      b: { stack: tabs }\n      c: {}\n      d: {}\n    tree: { tabs: [{ title: A, content: a }, { title: B, content: { grid: { rows: 1, cols: 2, cells: [b, c] } } }, { title: D, content: d }] }\n",
        )
        .unwrap();
    let all = presets
        .expand_layout(&template(
            json!({"template": "t", "a": ["a1", "a2"], "b": ["b1", "b2"], "c": "c1"}),
        ))
        .unwrap();
    assert_eq!(all.slots(), vec!["a1", "a2", "b1", "b2", "c1"]);
    let Layout::Tabs(tabs) = &all else { return };
    assert_eq!(tabs.len(), 2);
    let Layout::Split(row) = &tabs[0].content else {
        return;
    };
    assert_eq!(row.direction, Direction::Horizontal);
    let empty = presets
        .expand_layout(&template(json!({"template": "t"})))
        .unwrap_err();
    assert_eq!(empty.message, "the t template is empty with these slots");
    let none = presets
        .expand_layout(&template(json!({"template": "t", "a": []})))
        .unwrap_err();
    assert_eq!(none.code, ErrorCode::LayoutSlotMismatch);
    let slots = BTreeMap::new();
    assert_eq!(
        fill(
            &template(json!({"template": "x"})),
            &slots,
            &BTreeMap::new()
        ),
        None
    );
}

#[test]
fn bad_files_add_nothing() {
    let mut presets = PresetLayers::empty();
    let bad_yaml = presets.load("templates: [").unwrap_err();
    assert_eq!(bad_yaml.code, ErrorCode::ParseError);
    let bad_type = presets.load("bogus: 1").unwrap_err();
    assert_eq!(bad_type.code, ErrorCode::ParseError);
    let bad_merged = presets.load("a: &a { x: 1 }\n<<: *a\n").unwrap_err();
    assert_eq!(bad_merged.code, ErrorCode::ParseError);
    let stray_leaf = "templates:\n  t:\n    summary: s\n    slots: { a: {} }\n    tree: { split: { direction: vertical, a: a, b: b } }\n";
    let error = presets.load(stray_leaf).unwrap_err();
    assert_eq!(
        error.message,
        "template t's tree names \"b\", which is not one of its slots"
    );
    let unused = "templates:\n  t:\n    summary: s\n    slots: { a: {}, b: {} }\n    tree: a\n";
    let error = presets.load(unused).unwrap_err();
    assert_eq!(error.message, "template t's slot \"b\" is not in its tree");
    assert_eq!(presets, PresetLayers::empty());
}

#[test]
fn templates_nested_in_tabs_splits_and_grids_expand() {
    let presets = PresetLayers::builtin();
    let editor = |n: &str| json!({"template": "editor", "main": format!("{n}_main"), "side": [format!("{n}_a"), format!("{n}_b")], "bottom": format!("{n}_bottom")});
    let nested = template(json!({"tabs": [
        {"title": "Hero", "content": editor("hero")},
        {"title": "More", "content": {"split": {"direction": "horizontal", "ratio": 0.3,
            "a": {"grid": {"rows": 1, "cols": 2, "cells": [editor("g"), "plain"]}},
            "b": editor("b")}}},
    ]}));
    let expanded = presets.expand_layout(&nested).unwrap();
    assert!(!has_template(&expanded), "{expanded:?}");
    assert_eq!(
        expanded.slots(),
        vec![
            "hero_main",
            "hero_bottom",
            "hero_a",
            "hero_b",
            "g_main",
            "g_bottom",
            "g_a",
            "g_b",
            "plain",
            "b_main",
            "b_bottom",
            "b_a",
            "b_b"
        ]
    );
    let Layout::Tabs(tabs) = &expanded else {
        panic!("tabs stay tabs")
    };
    assert_eq!(tabs[1].title, "More");
    let Layout::Split(split) = &tabs[1].content else {
        panic!("the split stays a split")
    };
    assert!((split.ratio - 0.3).abs() < 1e-9);
    // A bad template deep down is still reported.
    let bad =
        template(json!({"tabs": [{"title": "T", "content": {"template": "editr", "main": "m"}}]}));
    let error = presets.expand_layout(&bad).unwrap_err();
    assert_eq!(error.suggestions, vec!["editor"]);
    let bad_split = template(json!({"split": {"direction": "vertical", "a": "x",
        "b": {"template": "editor", "side": "s"}}}));
    assert!(presets.expand_layout(&bad_split).is_err());
    let bad_first = template(json!({"split": {"direction": "vertical", "b": "x",
        "a": {"template": "editor", "side": "s"}}}));
    assert!(presets.expand_layout(&bad_first).is_err());
    let bad_cell =
        template(json!({"grid": {"rows": 1, "cols": 1, "cells": [{"template": "editor"}]}}));
    assert!(presets.expand_layout(&bad_cell).is_err());
}

/// Whether a template is left anywhere in `layout`.
fn has_template(layout: &Layout) -> bool {
    match layout {
        Layout::Template { .. } => true,
        Layout::Single(_) => false,
        Layout::Split(split) => has_template(&split.a) || has_template(&split.b),
        Layout::Tabs(tabs) => tabs.iter().any(|tab| has_template(&tab.content)),
        Layout::Grid(grid) => grid.cells.iter().any(has_template),
    }
}

#[test]
fn a_spec_with_templates_in_its_tabs_validates_by_their_slots() {
    let yaml = "panel_id: p
title: P
layout:
  tabs:
    - title: One
      content: { template: editor, main: m1, side: [s1] }
    - title: Two
      content: { template: editor, main: m2 }
components:
  - { slot: m1, component: view.item_card, bind: { item: brand_asset/honolulu-shoreline-reference } }
  - { slot: s1, component: view.item_card, bind: { item: brand_asset/honolulu-shoreline-reference } }
  - { slot: m2, component: view.item_card, bind: { item: brand_asset/honolulu-shoreline-reference } }
";
    let spec = crate::yaml::parse_panel(yaml).unwrap();
    assert_eq!(validate(&spec, &Catalog::builtin(), &model()), vec![]);
}
