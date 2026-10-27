//! Tests for presets: template expansion, bundles, and layering.

use serde_json::json;

use super::*;
use crate::catalog::Catalog;
use crate::error::ErrorCode;
use crate::fixture_tests::model;
use crate::validate::validate;

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn template(value: Value) -> Layout {
    Layout::from_value(value).unwrap()
}

#[test]
fn the_builtin_presets_load() {
    let presets = PresetLayers::builtin();
    assert_eq!(&presets, PresetLayers::builtin_ref());
    assert_eq!(presets.template_layer("editor"), Some(Layer::Builtin));
    assert_eq!(presets.bundle_layer("task-board"), Some(Layer::Builtin));
    assert_eq!(presets.template_layer("nope"), None);
    assert_eq!(presets.bundle_layer("nope"), None);
    let described = presets.describe();
    assert_eq!(described["templates"].as_array().unwrap().len(), 3);
    assert_eq!(described["bundles"].as_array().unwrap().len(), 7);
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
        .add_layer(
            Layer::User,
            "templates:\n  t:\n    summary: s\n    slots:\n      a: { stack: horizontal }\n      b: { stack: tabs }\n      c: {}\n      d: {}\n    tree: { tabs: [{ title: A, content: a }, { title: B, content: { grid: { rows: 1, cols: 2, cells: [b, c] } } }, { title: D, content: d }] }\n",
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
fn layers_override_by_precedence() {
    let mut presets = PresetLayers::builtin();
    let project = "templates:\n  editor:\n    summary: mine\n    slots: { main: { required: true } }\n    tree: main\nbundles:\n  task-board: &tb\n    summary: mine\n    spec: { layout: x }\n  extra:\n    <<: *tb\n    summary: extra\n";
    presets.add_layer(Layer::Project, project).unwrap();
    assert_eq!(presets.template("editor").unwrap().summary, "mine");
    assert_eq!(presets.bundle("task-board").unwrap().summary, "mine");
    assert_eq!(presets.bundle("extra").unwrap().summary, "extra");
    let team = "templates:\n  editor:\n    summary: team\n    slots: { main: {} }\n    tree: main\nbundles:\n  task-board:\n    summary: team\n    spec: {}\n";
    presets.add_layer(Layer::Team, team).unwrap();
    assert_eq!(presets.template("editor").unwrap().summary, "mine");
    assert_eq!(presets.bundle("task-board").unwrap().summary, "mine");
    assert_eq!(presets.template_layer("editor"), Some(Layer::Project));
    assert_eq!(presets.bundle_layer("item-editor"), Some(Layer::Builtin));
}

#[test]
fn bad_layers_add_nothing() {
    let mut presets = PresetLayers::empty();
    let bad_yaml = presets.add_layer(Layer::User, "templates: [").unwrap_err();
    assert_eq!(bad_yaml.code, ErrorCode::ParseError);
    let bad_type = presets.add_layer(Layer::User, "bogus: 1").unwrap_err();
    assert_eq!(bad_type.code, ErrorCode::ParseError);
    let bad_merged = presets
        .add_layer(Layer::User, "a: &a { x: 1 }\n<<: *a\n")
        .unwrap_err();
    assert_eq!(bad_merged.code, ErrorCode::ParseError);
    let stray_leaf = "templates:\n  t:\n    summary: s\n    slots: { a: {} }\n    tree: { split: { direction: vertical, a: a, b: b } }\n";
    let error = presets.add_layer(Layer::User, stray_leaf).unwrap_err();
    assert_eq!(
        error.message,
        "template t's tree names \"b\", which is not one of its slots"
    );
    let unused = "templates:\n  t:\n    summary: s\n    slots: { a: {}, b: {} }\n    tree: a\n";
    let error = presets.add_layer(Layer::User, unused).unwrap_err();
    assert_eq!(error.message, "template t's slot \"b\" is not in its tree");
    assert_eq!(presets, PresetLayers::empty());
}

#[test]
fn every_builtin_bundle_expands_to_a_clean_spec() {
    let presets = PresetLayers::builtin();
    let cases = [
        ("item-editor", json!({"item": "game.sprite/hero"})),
        (
            "item-board",
            json!({"kind": "brand_asset", "columns": ["title"]}),
        ),
        ("item-sprite-editor", json!({"item": "game.sprite/hero"})),
        ("item-map-editor", json!({"item": "level/level-1"})),
        ("item-clip-timeline", json!({"item": "clip_track/main"})),
        ("task-board", json!({})),
        ("check-runner", json!({"command": "command/test"})),
    ];
    for (id, values) in cases {
        let expansion = presets.expand_bundle(id, &params(values)).unwrap();
        let spec = expansion.into_spec("from-bundle", id);
        let errors = validate(&spec, &Catalog::builtin(), &model());
        assert_eq!(errors, vec![], "{id}");
        let text = crate::yaml::to_canonical_yaml(&spec);
        assert_eq!(crate::yaml::parse_panel(&text).unwrap(), spec, "{id}");
    }
}

#[test]
fn bundle_errors() {
    let presets = PresetLayers::builtin();
    let unknown = presets
        .expand_bundle("item-edtor", &Map::new())
        .unwrap_err();
    assert_eq!(unknown.suggestions, vec!["item-editor"]);
    let missing = presets
        .expand_bundle("item-editor", &Map::new())
        .unwrap_err();
    assert_eq!(
        missing.message,
        "bundle item-editor params: it needs the property \"item\""
    );
    let mut custom = PresetLayers::empty();
    custom
        .add_layer(
            Layer::Project,
            "bundles:\n  stray:\n    summary: s\n    spec: { layout: \"${nope}\" }\n  inline:\n    summary: s\n    params: { type: object }\n    spec: { layout: \"pre-${n}-${s}-${open\" }\n  inline-missing:\n    summary: s\n    spec: { layout: \"a-${nope}\" }\n  broken:\n    summary: s\n    spec: { layout: 5 }\n  listy:\n    summary: s\n    params: { type: object }\n    spec: { layout: main, components: [{ slot: main, component: \"${c}\", props: { n: 1, b: true } }] }\n",
        )
        .unwrap();
    let stray = custom.expand_bundle("stray", &Map::new()).unwrap_err();
    assert_eq!(
        stray.message,
        "bundle stray uses ${nope}, which is not one of its params"
    );
    let inline = custom
        .expand_bundle("inline", &params(json!({"n": 3, "s": "x"})))
        .unwrap();
    assert_eq!(inline.layout, Layout::Single("pre-3-x-${open".into()));
    assert_eq!(
        custom
            .expand_bundle("inline-missing", &Map::new())
            .unwrap_err()
            .code,
        ErrorCode::SchemaViolation
    );
    let broken = custom.expand_bundle("broken", &Map::new()).unwrap_err();
    assert!(
        broken
            .message
            .starts_with("bundle broken does not expand to a spec fragment"),
        "{broken}"
    );
    let listy = custom
        .expand_bundle("listy", &params(json!({"c": "view.web"})))
        .unwrap();
    assert_eq!(listy.components[0].component.as_deref(), Some("view.web"));
}
