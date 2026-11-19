//! Tests for the spec types: layouts, pack references, selections.

use serde_json::json;

use super::*;
use crate::fixture_tests::BRAND_ASSETS;
use crate::yaml::parse_panel;

fn layout(value: Value) -> Result<Layout, String> {
    Layout::from_value(value)
}

#[test]
fn only_an_agent_button_starts_an_agent() {
    let mut button = PackRef::new("ctl.invoke");
    assert_eq!(button.started_agent(), None, "names none");
    button.params.insert("agent".into(), json!("composer"));
    assert_eq!(button.started_agent(), Some("composer"));
    let mut run = PackRef::new("ctl.run");
    run.params.insert("agent".into(), json!("composer"));
    assert_eq!(run.started_agent(), None);
}

#[test]
fn layout_forms_round_trip() {
    for value in [
        json!("main"),
        json!({"template": "browser", "detail": ["a", "b"], "list": "l"}),
        json!({"split": {"direction": "horizontal", "ratio": 0.3, "a": "a", "b": {"tabs": [{"title": "T", "content": "t"}]}}}),
        json!({"grid": {"rows": 1, "cols": 2, "cells": ["x", "y"]}}),
    ] {
        let parsed = layout(value.clone()).unwrap();
        assert_eq!(parsed.to_value(), value);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), value);
    }
    assert_eq!(
        layout(json!({"single": "m"})).unwrap(),
        Layout::Single("m".into())
    );
    let split = layout(json!({"split": {"direction": "vertical", "a": "a", "b": "b"}})).unwrap();
    assert_eq!(split.slots(), vec!["a", "b"]);
    let Layout::Split(split) = split else { return };
    assert_eq!(split.ratio, 0.5);
}

#[test]
fn layout_slots_in_order() {
    let tree = layout(json!({"split": {"direction": "horizontal", "a": {"grid": {"rows": 1, "cols": 2, "cells": ["g1", "g2"]}}, "b": {"tabs": [{"title": "T", "content": "t"}]}}})).unwrap();
    assert_eq!(tree.slots(), vec!["g1", "g2", "t"]);
    let template =
        layout(json!({"template": "browser", "list": "l", "detail": ["a", "b"]})).unwrap();
    assert_eq!(template.slots(), vec!["a", "b", "l"]);
    assert_eq!(SlotFill::Many(vec!["a".into()]).slots(), vec!["a"]);
}

#[test]
fn bad_layouts_say_why() {
    let cases = [
        (json!(1), "a layout is a slot name or a map, not a number 1"),
        (
            json!({"template": 1}),
            "template is a template name (invalid type: integer `1`, expected a string)",
        ),
        (
            json!({"template": "t", "main": 1}),
            "template slot main is a slot or a list of slots (data did not match any variant of untagged enum SlotFill)",
        ),
        (
            json!({"split": {}, "grid": {}}),
            "a layout map has one key: template, single, split, tabs or grid",
        ),
        (
            json!({"nope": 1}),
            "a layout map has one key: template, single, split, tabs or grid",
        ),
        (
            json!({"single": 1}),
            "single is a slot name (invalid type: integer `1`, expected a string)",
        ),
        (
            json!({"split": 1}),
            "split is {direction, ratio, a, b} (invalid type: integer `1`, expected struct Split)",
        ),
        (
            json!({"tabs": 1}),
            "tabs is a list of {title, content} (invalid type: integer `1`, expected a sequence)",
        ),
        (
            json!({"grid": 1}),
            "grid is {rows, cols, cells} (invalid type: integer `1`, expected struct Grid)",
        ),
    ];
    for (value, message) in cases {
        assert_eq!(layout(value.clone()).unwrap_err(), message, "{value}");
    }
}

#[test]
fn pack_refs() {
    let bare = PackRef::from_value(json!("ctl.navigate")).unwrap();
    assert_eq!(bare, PackRef::new("ctl.navigate"));
    assert_eq!(bare.to_value(), json!("ctl.navigate"));
    let full = PackRef::from_value(json!({"pack": "ctl.select", "into": "asset"})).unwrap();
    assert_eq!(full.param_str("into"), Some("asset"));
    assert_eq!(full.param_str("nope"), None);
    assert_eq!(
        full.to_value(),
        json!({"pack": "ctl.select", "into": "asset"})
    );
    assert_eq!(
        PackRef::from_value(json!({"into": "a"})).unwrap_err(),
        "a controller needs `pack: <id>`"
    );
    // A map param's texts by name, and every text the params hold.
    let create = PackRef::from_value(json!({
        "pack": "ctl.create",
        "kind": "frame",
        "links": {"beat": "$beat", "order": 3},
        "halo": 2
    }))
    .unwrap();
    assert_eq!(create.param_map("links"), [("beat", "$beat")]);
    assert!(create.param_map("kind").is_empty());
    assert!(create.param_map("nope").is_empty());
    assert_eq!(create.param_texts(), ["frame", "$beat"]);
}

#[test]
fn selections_and_instances() {
    let spec = parse_panel(BRAND_ASSETS).unwrap();
    assert!(spec.selections["region"].is_region());
    assert!(!spec.selections["asset"].is_region());
    assert_eq!(spec.selections["asset"].default, SelectionDefault::First);
    let labels: Vec<String> = spec
        .instances()
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    assert_eq!(
        labels,
        ["header[0]", "header[1]", "assets", "preview", "details"]
    );
    assert!(spec.component_in("preview").is_some());
    assert!(spec.component_in("nope").is_none());
    let mut slotless = spec.clone();
    slotless.components[0].slot = None;
    assert_eq!(slotless.instances()[2].0, "components[0]");
    let names: Vec<&str> = [
        RegionShape::Rect,
        RegionShape::Mask,
        RegionShape::CellRange,
        RegionShape::TextRange,
        RegionShape::TimeRange,
        RegionShape::Subset,
        RegionShape::NodeSet,
    ]
    .map(RegionShape::name)
    .to_vec();
    assert_eq!(
        names,
        [
            "rect",
            "mask",
            "cell_range",
            "text_range",
            "time_range",
            "subset",
            "node_set"
        ]
    );
    let decl = SelectionDecl {
        cardinality: Cardinality::Many,
        default: SelectionDefault::LastUsed,
        ..SelectionDecl::default()
    };
    assert_eq!(
        json!(decl),
        json!({"cardinality": "many", "default": "last_used"})
    );
    assert_eq!(json!(SelectionDecl::default()), json!({}));
}
