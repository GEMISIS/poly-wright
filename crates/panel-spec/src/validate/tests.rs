//! Tests for spec validation: the plan's examples pass clean, and every
//! error code comes from some bad spec.

use super::*;
use crate::fixture_tests::{BRAND_ASSETS, SPRITE_EDITOR, model};
use crate::model::MemoryModel;
use crate::presets::Layer;
use crate::yaml::parse_panel;

/// Every problem with the spec in `yaml`, against the fixture model.
fn errors(yaml: &str) -> Vec<PanelError> {
    let spec = parse_panel(yaml).unwrap();
    validate(&spec, &Catalog::builtin(), &model())
}

/// The codes and messages of `errors(yaml)`.
fn problems(yaml: &str) -> Vec<(ErrorCode, String)> {
    errors(yaml)
        .into_iter()
        .map(|e| (e.code, e.message))
        .collect()
}

/// A one-component spec around `component` (YAML of one list entry,
/// indented by four spaces), in slot `main` of a single layout.
fn single(component: &str) -> String {
    format!("panel_id: p\ntitle: P\nlayout: main\ncomponents:\n  - slot: main\n{component}")
}

/// [`single`] with `selections` first.
fn with_selections(selections: &str, component: &str) -> String {
    format!(
        "panel_id: p\ntitle: P\nlayout: main\nselections:\n{selections}\ncomponents:\n  - slot: main\n{component}"
    )
}

/// The one error of `yaml`.
fn only(yaml: &str) -> PanelError {
    let mut all = errors(yaml);
    assert_eq!(all.len(), 1, "{all:#?}");
    all.remove(0)
}

#[test]
fn the_plans_examples_validate_clean() {
    assert_eq!(errors(SPRITE_EDITOR), vec![]);
    assert_eq!(errors(BRAND_ASSETS), vec![]);
}

#[test]
fn options_hold_the_write_fence_and_custom_presets() {
    let spec = parse_panel(SPRITE_EDITOR).unwrap();
    let allowed = ["other".to_owned()];
    let presets = PresetLayers::builtin();
    let options = ValidateOptions {
        presets: Some(&presets),
        allowed_panels: Some(&allowed),
        writing: false,
    };
    let out = validate_with(&spec, &Catalog::builtin(), &model(), &options);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].code, ErrorCode::OutOfScope);
    assert_eq!(out[0].suggestions, vec!["other"]);
    let fine = ["sprite-editor".to_owned()];
    let options = ValidateOptions {
        presets: None,
        allowed_panels: Some(&fine),
        writing: false,
    };
    assert_eq!(
        validate_with(&spec, &Catalog::builtin(), &model(), &options),
        vec![]
    );
    let mut none = PresetLayers::empty();
    none.add_layer(Layer::Project, "templates: {}").unwrap();
    let options = ValidateOptions {
        presets: Some(&none),
        allowed_panels: None,
        writing: false,
    };
    let out = validate_with(&spec, &Catalog::builtin(), &model(), &options);
    assert_eq!(out[0].code, ErrorCode::LayoutSlotMismatch);
}

#[test]
fn the_spec_itself() {
    let yaml = single("    component: view.field_grid\n    bind: { item: \"task/x\" }\n")
        .replace("panel_id: p", "panel_id: Bad_Id")
        .replace("title: P", "title: \"  \"");
    let found = problems(&yaml);
    assert_eq!(found[0].0, ErrorCode::SchemaViolation);
    assert_eq!(found[0].1, "panel_id is not a valid panel id");
    assert_eq!(
        found[1],
        (
            ErrorCode::SchemaViolation,
            "the panel needs a title".to_owned()
        )
    );
    let spec = parse_panel(SPRITE_EDITOR).unwrap();
    let dupes = model()
        .with_panel("old-sprite", "hero  SPRITE")
        .with_panel("sprite-editor", "Hero sprite");
    let out = validate(&spec, &Catalog::builtin(), &dupes);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].code, ErrorCode::PossibleDuplicate);
    assert_eq!(out[0].suggestions, vec!["old-sprite"]);
}

#[test]
fn layouts_and_slots() {
    let base = "panel_id: p\ntitle: P\n";
    let grid = "  - slot: a\n    component: view.web\n    props: { entry: a.html }\n";
    let bad_tree = format!(
        "{base}layout:\n  split:\n    direction: vertical\n    ratio: 1.5\n    a: {{ tabs: [] }}\n    b: {{ grid: {{ rows: 1, cols: 1, cells: [a, b] }} }}\ncomponents:\n{grid}"
    );
    let found = problems(&bad_tree);
    assert_eq!(
        found,
        vec![
            (
                ErrorCode::SchemaViolation,
                "a split's ratio is between 0 and 1, not 1.5".to_owned()
            ),
            (
                ErrorCode::SchemaViolation,
                "tabs needs at least one tab".to_owned()
            ),
            (
                ErrorCode::SchemaViolation,
                "a 1x1 grid holds 1 to 1 cells, not 2".to_owned()
            ),
            (
                ErrorCode::LayoutSlotMismatch,
                "no component fills the layout's slot \"b\"".to_owned()
            ),
        ]
    );
    let tabs = format!(
        "{base}layout: {{ tabs: [{{ title: A, content: a }}, {{ title: B, content: a }}] }}\ncomponents:\n{grid}  - component: view.web\n    props: {{ entry: b.html }}\n  - slot: a\n    component: view.web\n    props: {{ entry: c.html }}\n  - slot: z\n    component: view.web\n    props: {{ entry: d.html }}\n"
    );
    let found = problems(&tabs);
    assert_eq!(
        found.iter().map(|(_, m)| m.as_str()).collect::<Vec<_>>(),
        vec![
            "the layout names slot \"a\" twice",
            "this component has no slot",
            "two components fill slot \"a\"",
            "the layout has no slot \"z\"",
        ]
    );
    let template = format!("{base}layout: {{ template: editr, main: a }}\ncomponents:\n{grid}");
    let error = only(&template);
    assert_eq!(error.code, ErrorCode::LayoutSlotMismatch);
    assert_eq!(error.suggestions, vec!["editor"]);
}

#[test]
fn a_well_formed_grid_is_clean() {
    let yaml = "panel_id: p\ntitle: P\nlayout: { grid: { rows: 1, cols: 2, cells: [a, b] } }\ncomponents:\n  - slot: a\n    component: view.web\n    props: { entry: x }\n  - slot: b\n    component: view.web\n    props: { entry: y }\n";
    assert_eq!(errors(yaml), vec![]);
}

#[test]
fn a_slotless_component_is_told_the_open_slots() {
    let yaml = "panel_id: p\ntitle: P\nlayout: { split: { direction: horizontal, a: a, b: b } }\ncomponents:\n  - slot: a\n    component: view.web\n    props: { entry: x }\n  - component: view.web\n    props: { entry: y }\n";
    let all = errors(yaml);
    assert_eq!(all[0].message, "this component has no slot");
    assert_eq!(all[0].suggestions, vec!["b"]);
}

#[test]
fn selections_are_declared_well() {
    let found = problems(&with_selections(
        "  both: { kind: task, of: main }\n  ghost: { kind: tsk }\n  r1: { of: nowhere }\n  r2: { of: main, shape: cell_range }\n",
        "    component: view.image_canvas\n    bind: { item: \"brand_asset/honolulu-shoreline-reference\", asset: content }\n",
    ));
    assert_eq!(
        found,
        vec![
            (
                ErrorCode::SchemaViolation,
                "a selection has a kind (items) or of (a region), not both".to_owned()
            ),
            (
                ErrorCode::BindingUnresolvable,
                "there is no kind \"tsk\"".to_owned()
            ),
            (
                ErrorCode::LayoutSlotMismatch,
                "no component is in slot \"nowhere\"".to_owned()
            ),
            (
                ErrorCode::ShapeMismatch,
                "view.image_canvas selects rect or mask, not cell_range".to_owned()
            ),
        ]
    );
    let no_selector = only(&with_selections(
        "  r: { of: main }\n",
        "    component: view.field_grid\n    bind: { item: \"game.sprite/hero\" }\n",
    ));
    assert_eq!(
        no_selector.message,
        "view.field_grid has no region selector"
    );
    let unknown_component = problems(&with_selections(
        "  r: { of: main }\n",
        "    component: view.nope\n",
    ));
    assert_eq!(unknown_component[0].0, ErrorCode::UnknownComponent);
    assert_eq!(unknown_component.len(), 1);
    let header_slot = "panel_id: p\ntitle: P\nlayout: main\nselections:\n  r: { of: top }\nheader:\n  - slot: top\n    component: view.image_canvas\n    bind: { item: \"game.sprite/hero\", asset: frames }\ncomponents:\n  - slot: main\n    component: view.web\n    props: { entry: x }\n";
    assert_eq!(errors(header_slot), vec![]);
}

#[test]
fn named_bindings() {
    let yaml = "panel_id: p\ntitle: P\nlayout: main\nbindings:\n  a: { item: \"task/missing\" }\n  b: c\n  good: { item: \"game.sprite/hero\" }\ncomponents:\n  - slot: main\n    component: view.field_grid\n    bind: a\n    controllers: [ctl.field_edit]\n  - slot: x\n    component: view.field_grid\n    bind: goood\n  - slot: y\n    component: view.field_grid\n    bind: good\n";
    let found = errors(yaml);
    let messages: Vec<&str> = found.iter().map(|e| e.message.as_str()).collect();
    assert_eq!(
        messages,
        vec![
            "the layout has no slot \"x\"",
            "the layout has no slot \"y\"",
            "there is no item \"task/missing\"",
            "a named binding can't name another (\"c\"); use a YAML anchor",
            "there is no named binding \"goood\"",
        ]
    );
    assert_eq!(found[4].suggestions, vec!["good"]);
}

#[test]
fn components_and_their_props() {
    let unknown = only(&single("    component: view.tabel\n"));
    assert_eq!(unknown.code, ErrorCode::UnknownComponent);
    assert_eq!(unknown.suggestions[0], "view.table");
    assert_eq!(unknown.at.component.as_deref(), Some("main"));
    let header = "panel_id: p\ntitle: P\nlayout: main\nheader:\n  - props: { a: 1 }\ncomponents:\n  - slot: main\n    component: view.web\n    props: { entry: x, bogus: 1 }\n";
    let found = problems(header);
    assert_eq!(
        found,
        vec![
            (
                ErrorCode::SchemaViolation,
                "an entry needs a component, controllers, or both".to_owned()
            ),
            (
                ErrorCode::SchemaViolation,
                "props belong to a component; this entry has none".to_owned()
            ),
            (
                ErrorCode::SchemaViolation,
                "props/bogus: the property \"bogus\" is not allowed; it takes entry".to_owned()
            ),
        ]
    );
    let unbound = only(&single("    component: view.table\n"));
    assert_eq!(unbound.code, ErrorCode::BindingUnresolvable);
    assert_eq!(unbound.message, "view.table needs a bind");
}

#[test]
fn shapes_must_fit() {
    let error = only(&single(
        "    component: view.image_canvas\n    bind: { item: \"brand_asset/honolulu-shoreline-reference\" }\n",
    ));
    assert_eq!(error.code, ErrorCode::ShapeMismatch);
    assert_eq!(error.suggestions, vec!["asset: content"]);
    assert_eq!(error.expected.as_deref(), Some("asset(image/*)"));
    // A gallery takes one item's pictures too: its picture slot is offered.
    let error = only(&single(
        "    component: view.gallery\n    bind: { item: \"game.sprite/hero\" }\n",
    ));
    assert_eq!(error.suggestions, vec!["asset: frames"]);
    assert_eq!(
        errors(&single(
            "    component: view.gallery\n    bind: { item: \"game.sprite/hero\", asset: frames }\n",
        )),
        vec![]
    );
    let error = only(&single(
        "    component: view.table\n    bind: { item: \"game.sprite/hero\" }\n",
    ));
    assert_eq!(error.suggestions, Vec::<String>::new());
    let error = only(
        &single("    component: view.image_canvas\n    bind: { selection: s }\n")
            .replace("components:", "selections:\n  s: {}\ncomponents:"),
    );
    assert_eq!(error.suggestions, Vec::<String>::new());
}

#[test]
fn bindings_resolve_through_the_model() {
    let cases: Vec<(&str, ErrorCode, &str)> = vec![
        (
            "{ item: \"game.sprite/heroo\" }",
            ErrorCode::BindingUnresolvable,
            "there is no item \"game.sprite/heroo\"",
        ),
        (
            "{ item: level_1 }",
            ErrorCode::BindingUnresolvable,
            "there is no item \"level_1\"; an item key is kind/id",
        ),
        (
            "{ item: \"ghost/x\" }",
            ErrorCode::BindingUnresolvable,
            "there is no kind \"ghost\"",
        ),
        (
            "{ items: [tsk] }",
            ErrorCode::BindingUnresolvable,
            "there is no kind \"tsk\"",
        ),
        (
            "{ items: [task, { stats: open }] }",
            ErrorCode::BindingUnresolvable,
            "task has no field \"stats\" to filter on",
        ),
        (
            "{ linked: [\"game.sprite/hero\", frame] }",
            ErrorCode::BindingUnresolvable,
            "game.sprite has no link \"frame\"",
        ),
        (
            "{ linked: [\"game.sprite/nope\", frames] }",
            ErrorCode::BindingUnresolvable,
            "there is no item \"game.sprite/nope\"",
        ),
        (
            "{ field: [\"game.sprite/hero\", nope] }",
            ErrorCode::SchemaViolation,
            "field path \"nope\": it doesn't start with \"/\"",
        ),
        (
            "{ field: [\"game.sprite/hero\", /nmae] }",
            ErrorCode::BindingUnresolvable,
            "there is no field \"/nmae\"",
        ),
        (
            "{ field: [\"game.sprite/hero\", \"/a~2\"] }",
            ErrorCode::SchemaViolation,
            "field path \"/a~2\": every \"~\" must be followed by 0 or 1 (\"~0\" means \"~\" and \"~1\" means \"/\")",
        ),
        (
            "{ field: [\"game.sprite/nope\", /name] }",
            ErrorCode::BindingUnresolvable,
            "there is no item \"game.sprite/nope\"",
        ),
        (
            "{ log: { item: \"task/nope\" } }",
            ErrorCode::BindingUnresolvable,
            "there is no item \"task/nope\"",
        ),
        (
            "{ log: { kind: tsk } }",
            ErrorCode::BindingUnresolvable,
            "there is no kind \"tsk\"",
        ),
        (
            "{ item: \"game.sprite/hero\", asset: frmes }",
            ErrorCode::AssetUnavailable,
            "game.sprite has no asset slot \"frmes\"",
        ),
        (
            "{ field: [\"game.sprite/hero\", /name], asset: frames }",
            ErrorCode::ShapeMismatch,
            "asset: narrows an item to one of its parts; this binding is text",
        ),
        (
            "{ field: [\"doc/readme\", /tags], asset: text }",
            ErrorCode::ShapeMismatch,
            "asset: narrows an item to one of its parts; this binding is collection(text)",
        ),
        (
            "{ item: \"game.sprite/hero\", transform: [tf.nope] }",
            ErrorCode::UnknownTransform,
            "there is no transform \"tf.nope\"",
        ),
        (
            "{ item: \"game.sprite/hero\", transform: [tf.ocr] }",
            ErrorCode::ShapeMismatch,
            "tf.ocr can't take this: expected asset(image/*), got record{fps: number, name: text, size: record{h: number, w: number}}",
        ),
    ];
    for (bind, code, message) in cases {
        let yaml = single(&format!(
            "    component: view.web\n    props: {{ entry: x }}\n    bind: {bind}\n"
        ));
        let found = errors(&yaml);
        assert_eq!(found.len(), 1, "{bind}: {found:#?}");
        assert_eq!(
            (found[0].code, found[0].message.as_str()),
            (code, message),
            "{bind}"
        );
    }
    let near = only(&single(
        "    component: view.field_grid\n    bind: { field: [\"game.sprite/hero\", /nmae] }\n",
    ));
    assert_eq!(near.suggestions, vec!["/name"]);
}

#[test]
fn bindings_that_resolve() {
    let good = [
        ("view.table", "{ items: [task, { status: open }] }"),
        ("view.table", "{ items: [tile, { anything: 1 }] }"),
        ("view.text_doc", "{ field: [\"report/weekly\", /summary] }"),
        (
            "view.log",
            "{ log: { item: \"command/test\", kind: command, limit: 5 } }",
        ),
        ("view.log", "{ log: }"),
        (
            "view.gallery",
            "{ linked: [\"level/level-1\", tiles], asset: image }",
        ),
        (
            "view.gallery",
            "{ linked: [\"brand_asset/honolulu-shoreline-reference\", related] }",
        ),
        (
            "view.table",
            "{ items: [task], transform: [{ tf: tf.tabulate, columns: [title] }] }",
        ),
        (
            "view.chart",
            "{ items: [task], transform: [{ tf: tf.series_extract, x: title, y: points }] }",
        ),
        (
            "view.gallery",
            "{ item: \"game.sprite/hero\", asset: frames, transform: [tf.sprite_frames_split] }",
        ),
    ];
    for (component, bind) in good {
        let yaml = single(&format!("    component: {component}\n    bind: {bind}\n"));
        assert_eq!(errors(&yaml), vec![], "{component} {bind}");
    }
    let bad_params = only(&single(
        "    component: view.chart\n    bind: { items: [task], transform: [{ tf: tf.series_extract, x: title }] }\n",
    ));
    assert_eq!(bad_params.message, "params: it needs the property \"y\"");
}

#[test]
fn an_items_filter_matches_a_link_against_a_selection_s_item() {
    let decls = "  tile: { kind: tile }\n  sprite: { kind: game.sprite }\n  many: { kind: tile, \
                 cardinality: many }\n";
    let found = |bind: &str| -> Vec<(ErrorCode, String)> {
        let table = format!("    component: view.table\n    bind: {bind}\n");
        problems(&with_selections(decls, &table))
    };
    // The levels whose tiles include the picked one, with a field's value
    // beside; a link to any kind takes whatever is picked.
    for bind in [
        "{ items: [level, { tiles: $tile }] }",
        "{ items: [level, { tiles: $tile, name: Pond }] }",
        "{ items: [brand_asset, { related: $sprite }] }",
        "{ items: [game.sprite, { frames: $sprite.frames }] }",
    ] {
        assert_eq!(found(bind), vec![], "{bind}");
    }
    // Only a link is matched against a selection.
    assert_eq!(
        found("{ items: [level, { name: $tile }] }"),
        [(
            ErrorCode::BindingUnresolvable,
            "level has no link \"name\", and only a link is matched against $tile (a field is \
             matched against a value)"
                .to_owned()
        )]
    );
    let unknown = with_selections(
        decls,
        "    component: view.table\n    bind: { items: [level, { tile: $tile }] }\n",
    );
    let unknown = only(&unknown);
    assert_eq!(unknown.expected.as_deref(), Some("one of its links: tiles"));
    assert_eq!(unknown.suggestions, ["tiles"]);
    // What it points at is of the link's kind, one item of a selection
    // there is.
    assert_eq!(
        found("{ items: [level, { tiles: $sprite }] }"),
        [(
            ErrorCode::ShapeMismatch,
            "level's link \"tiles\" points at a tile, and $sprite is a game.sprite".to_owned()
        )]
    );
    assert_eq!(
        found("{ items: [level, { tiles: $many }] }"),
        [(
            ErrorCode::ShapeMismatch,
            "$many holds many items; item: needs one".to_owned()
        )]
    );
    assert_eq!(
        found("{ items: [level, { tiles: $nowhere }] }"),
        [(
            ErrorCode::UnknownSelection,
            "$nowhere is not a declared selection".to_owned()
        )]
    );
}

#[test]
fn selection_bindings() {
    let decls = "  one: { kind: game.sprite }\n  many: { kind: task, cardinality: many }\n  any: {}\n  region: { of: main }\n";
    let good = [
        ("view.field_grid", "{ item: $one }"),
        ("view.table", "{ selection: many }"),
        ("view.field_grid", "{ selection: one }"),
        ("view.image_canvas", "{ item: $one, asset: frames }"),
        ("view.gallery", "{ selection: many, asset: nope }"),
        ("view.gallery", "{ linked: [$one, frames] }"),
        // What the picked item links to.
        ("view.field_grid", "{ item: $one.frames }"),
    ];
    for (component, bind) in good {
        let props = if component == "view.web" {
            "    props: { entry: x }\n"
        } else {
            ""
        };
        let yaml = with_selections(
            decls,
            &format!("    component: {component}\n{props}    bind: {bind}\n"),
        );
        let found: Vec<PanelError> = errors(&yaml)
            .into_iter()
            .filter(|e| {
                e.code != ErrorCode::ShapeMismatch || !e.message.contains("region selector")
            })
            .collect();
        let relevant: Vec<&PanelError> = found
            .iter()
            .filter(|e| e.code != ErrorCode::AssetUnavailable)
            .collect();
        if bind.contains("asset: nope") {
            assert_eq!(found.len(), 1, "{found:#?}");
            assert_eq!(found[0].code, ErrorCode::AssetUnavailable);
        } else {
            assert_eq!(relevant, Vec::<&PanelError>::new(), "{component} {bind}");
        }
    }
    let bad = [
        (
            "{ item: $nope }",
            ErrorCode::UnknownSelection,
            "$nope is not a declared selection",
        ),
        (
            "{ item: $region }",
            ErrorCode::UnknownSelection,
            "$region is a region selection; bind its item, and pass $region to a pack as its slice",
        ),
        (
            "{ item: $many }",
            ErrorCode::ShapeMismatch,
            "$many holds many items; item: needs one",
        ),
        (
            "{ selection: nope }",
            ErrorCode::UnknownSelection,
            "$nope is not a declared selection",
        ),
        (
            "{ item: $one.frame }",
            ErrorCode::BindingUnresolvable,
            "game.sprite has no link \"frame\", so $one.frame names no item",
        ),
        (
            "{ item: $nope.frames }",
            ErrorCode::UnknownSelection,
            "$nope is not a declared selection",
        ),
        (
            "{ item: $any.whatever }",
            ErrorCode::BindingUnresolvable,
            "$any declares no kind, so what it holds can't be checked against what uses it",
        ),
        (
            "{ item: $many.frames }",
            ErrorCode::ShapeMismatch,
            "$many holds many items; item: needs one",
        ),
    ];
    // A selection of no kind passes nothing: what it holds is unknown.
    let kindless = "$any declares no kind, so what it holds can't be checked against what uses it";
    let bad = bad.into_iter().chain([
        (
            "{ item: $any, asset: whatever }",
            ErrorCode::BindingUnresolvable,
            kindless,
        ),
        (
            "{ linked: [$any, frames] }",
            ErrorCode::BindingUnresolvable,
            kindless,
        ),
        (
            "{ field: [$any, /deep/path] }",
            ErrorCode::BindingUnresolvable,
            kindless,
        ),
        (
            "{ selection: any }",
            ErrorCode::BindingUnresolvable,
            kindless,
        ),
    ]);
    for (bind, code, message) in bad {
        let yaml = with_selections(
            decls,
            &format!("    component: view.image_canvas\n    bind: {bind}\n"),
        );
        let error = only(&yaml);
        assert_eq!(
            (error.code, error.message.as_str()),
            (code, message),
            "{bind}"
        );
    }
}

#[test]
fn what_is_of_no_kind_fails_with_the_kind_to_declare() {
    // A selection a table of tasks writes: the fix declares it of tasks.
    let yaml = "panel_id: p\ntitle: P\nlayout: { split: { direction: horizontal, a: list, b: main } }\nselections:\n  pick: {}\ncomponents:\n  - slot: list\n    component: view.table\n    bind: { items: [task] }\n    controllers: [{ pack: ctl.select, into: pick }]\n  - slot: main\n    component: view.field_grid\n    bind: { item: $pick }\n";
    let error = only(yaml);
    assert_eq!(error.code, ErrorCode::BindingUnresolvable);
    assert_eq!(error.suggestions, ["selections: { pick: { kind: task } }"]);
    assert_eq!(
        error.expected.as_deref(),
        Some("selections.pick.kind: the kind of the items it holds")
    );
    // A part of items linked to any kind.
    let linked = only(&single(
        "    component: view.gallery\n    bind: { linked: [\"brand_asset/honolulu-shoreline-reference\", related], asset: image }\n",
    ));
    assert_eq!(linked.code, ErrorCode::AssetUnavailable);
    assert!(
        linked.message.contains("no declared kind"),
        "{}",
        linked.message
    );
    // A button's item of no kind, and its slot on items of no kind.
    let decls = "  any: {}\n";
    let button = only(&with_selections(
        decls,
        "    controllers: [{ pack: ctl.invoke, agent: artist, item: $any, slot: image, prompt: Go }]\n",
    ));
    assert!(
        button.message.starts_with("$any declares no kind"),
        "{}",
        button.message
    );
    let slot = only(&single(
        "    component: view.gallery\n    bind: { linked: [\"brand_asset/honolulu-shoreline-reference\", related] }\n    controllers: [{ pack: ctl.invoke, agent: artist, slot: image, prompt: Go }]\n",
    ));
    assert!(
        slot.message
            .contains("the bound items are of no declared kind"),
        "{}",
        slot.message
    );
}

#[test]
fn packs_exist_and_apply() {
    let unknown = only(&single("    component: view.field_grid\n    bind: { item: \"task/x\" }\n    controllers: [ctl.feild_edit]\n").replace("task/x", "game.sprite/hero"));
    assert_eq!(unknown.code, ErrorCode::UnknownPack);
    assert_eq!(unknown.suggestions[0], "ctl.field_edit");
    assert_eq!(unknown.at.pack.as_deref(), Some("ctl.feild_edit"));
    let wrong = only(&single(
        "    component: view.field_grid\n    bind: { item: \"game.sprite/hero\" }\n    controllers: [ctl.tile_paint]\n",
    ));
    assert_eq!(wrong.code, ErrorCode::PackNotApplicable);
    assert_eq!(
        wrong.suggestions,
        vec!["ctl.annotate", "ctl.copy", "ctl.create"]
    );
    let near = only(&single(
        "    component: view.field_grid\n    bind: { item: \"game.sprite/hero\" }\n    controllers: [ctl.text_edit]\n",
    ));
    assert_eq!(near.suggestions, vec!["ctl.field_edit"]);
    let header = "panel_id: p\ntitle: P\nlayout: main\nheader:\n  - controllers: [ctl.navigate]\ncomponents:\n  - slot: main\n    component: view.web\n    props: { entry: x }\n";
    let error = only(header);
    assert_eq!(error.code, ErrorCode::PackNotApplicable);
    assert_eq!(
        error.suggestions,
        vec!["ctl.copy", "ctl.create", "ctl.invoke", "ctl.run"]
    );
    let on_unknown = problems(&single(
        "    component: view.nope\n    controllers: [ctl.navigate]\n",
    ));
    assert_eq!(on_unknown.len(), 1);
}

#[test]
fn pack_params_requires_and_emits() {
    let params = only(&single(
        "    component: view.field_grid\n    bind: { item: \"game.sprite/hero\" }\n    controllers: [{ pack: ctl.field_edit, fields: 3 }]\n",
    ));
    assert_eq!(
        params.message,
        "params/fields: a number 3 is not of type array"
    );
    let requires = only(&single(
        "    component: view.text_doc\n    bind: { item: \"doc/readme\", asset: text }\n    controllers: [ctl.text_edit]\n",
    ));
    assert_eq!(requires.code, ErrorCode::ShapeMismatch);
    assert!(
        requires
            .message
            .starts_with("ctl.text_edit needs a different binding")
    );
    // A derived item's links may be relinked, so editing its form is
    // allowed; a locked one's nothing.
    let derived = single(
        "    component: view.field_grid\n    bind: { item: \"report/weekly\" }\n    controllers: [ctl.field_edit, ctl.annotate]\n",
    );
    assert_eq!(errors(&derived), vec![]);
    let locked = only(&single(
        "    component: view.field_grid\n    bind: { item: \"archive/old\" }\n    controllers: [ctl.field_edit, ctl.annotate]\n",
    ));
    assert_eq!(locked.code, ErrorCode::MutationNotPermitted);
    assert_eq!(
        locked.message,
        "ctl.field_edit emits SetField, AddLink, RemoveLink, which locked archive items refuse"
    );
    let web = problems(&single(
        "    component: view.web\n    bind: { item: \"archive/old\" }\n    props: { entry: x }\n    controllers: [{ pack: ctl.web_bridge, emits: [SetField, Nonsense] }]\n",
    ));
    assert_eq!(web.len(), 2, "{web:#?}");
    assert_eq!(web[1].0, ErrorCode::MutationNotPermitted);
    let web_ok = single(
        "    component: view.web\n    bind: { item: \"archive/old\" }\n    props: { entry: x }\n    controllers: [{ pack: ctl.web_bridge, emits: [Annotate] }, ctl.navigate]\n",
    );
    assert_eq!(problems(&web_ok).len(), 1);
    let unknown_kind = only(&single(
        "    component: view.web\n    props: { entry: x }\n    controllers: [{ pack: ctl.create, kind: tsk }]\n",
    ));
    assert_eq!(unknown_kind.code, ErrorCode::BindingUnresolvable);
    assert_eq!(unknown_kind.suggestions, vec!["task"]);
    let locked = only(&single(
        "    component: view.web\n    props: { entry: x }\n    controllers: [{ pack: ctl.create, kind: archive }]\n",
    ));
    assert_eq!(locked.code, ErrorCode::MutationNotPermitted);
    let no_kind_bound = single(
        "    component: view.web\n    props: { entry: x }\n    controllers: [ctl.annotate, { pack: ctl.invoke, agent: a, label: Go, prompt: Go }]\n",
    );
    assert_eq!(errors(&no_kind_bound), vec![]);
}

#[test]
fn packs_name_declared_selections() {
    let decls = "  asset: { kind: brand_asset }\n  task: { kind: task }\n  region: { of: main }\n  elsewhere: { of: other }\n";
    let canvas = "    component: view.image_canvas\n    bind: { item: \"brand_asset/honolulu-shoreline-reference\", asset: content }\n";
    let table = "    component: view.table\n    bind: { items: [brand_asset] }\n";
    let cases: Vec<(&str, &str, ErrorCode, &str)> = vec![
        (
            table,
            "{ pack: ctl.select, into: nope }",
            ErrorCode::UnknownSelection,
            "into: names no declared selection \"nope\"",
        ),
        (
            table,
            "{ pack: ctl.select, into: region }",
            ErrorCode::UnknownSelection,
            "ctl.select writes items, but region holds a region",
        ),
        (
            table,
            "{ pack: ctl.select, into: task }",
            ErrorCode::ShapeMismatch,
            "task holds task items, but this writes brand_asset items",
        ),
        (
            canvas,
            "{ pack: ctl.select_region, into: asset }",
            ErrorCode::UnknownSelection,
            "ctl.select_region writes a region, but asset holds items",
        ),
        (
            canvas,
            "{ pack: ctl.select_region, into: elsewhere }",
            ErrorCode::UnknownSelection,
            "elsewhere selects in other, not here",
        ),
        (
            canvas,
            "{ pack: ctl.invoke, agent: a, slice: $nope, prompt: Go }",
            ErrorCode::UnknownSelection,
            "slice: names no declared selection \"nope\"",
        ),
        (
            canvas,
            "{ pack: ctl.create, kind: brand_asset, select: task }",
            ErrorCode::ShapeMismatch,
            "task holds brand_asset items, but this writes brand_asset items",
        ),
    ];
    for (component, pack, code, message) in cases {
        let yaml = format!(
            "panel_id: p\ntitle: P\nlayout: {{ split: {{ direction: horizontal, a: main, b: other }} }}\nselections:\n{decls}components:\n  - slot: main\n{component}    controllers: [{pack}]\n  - slot: other\n    component: view.image_canvas\n    bind: {{ item: \"game.sprite/hero\", asset: frames }}\n"
        );
        let found: Vec<(ErrorCode, String)> = problems(&yaml);
        let message = message.replace("task holds brand_asset items", "task holds task items");
        assert_eq!(found, vec![(code, message.clone())], "{pack}");
    }
    // A slice named without its `$` would never be read as a selection.
    let bare = format!(
        "panel_id: p\ntitle: P\nlayout: main\nselections:\n{decls}components:\n  - slot: main\n{canvas}    controllers: [{{ pack: ctl.invoke, agent: a, slice: region, prompt: Go }}]\n"
    )
    .replace("  elsewhere: { of: other }\n", "");
    assert_eq!(
        problems(&bare),
        vec![(
            ErrorCode::UnknownSelection,
            "slice: names a selection as $region, with its $".to_owned()
        )]
    );
    // Only params that name selections are read as them: a prompt's or a
    // label's `$5` and `$HOME` are text.
    let fine = format!(
        "panel_id: p\ntitle: P\nlayout: main\nselections:\n{decls}components:\n  - slot: main\n{canvas}    controllers: [{{ pack: ctl.select_region, into: region }}, {{ pack: ctl.navigate, into: asset }}, {{ pack: ctl.invoke, agent: a, slice: $region, prompt: \"$ is fine\" }}, {{ pack: ctl.invoke, agent: a, prompt: $5, label: $HOME }}, {{ pack: ctl.create, kind: brand_asset, select: asset }}]\n"
    )
    .replace("  elsewhere: { of: other }\n", "");
    assert_eq!(errors(&fine), vec![]);
    let unknown_kind_written = single("    component: view.table\n    bind: { items: [task] }\n    controllers: [{ pack: ctl.select, into: any }]\n")
        .replace("components:", "selections:\n  any: {}\ncomponents:");
    assert_eq!(errors(&unknown_kind_written), vec![]);
}

#[test]
fn a_slot_is_a_printable_name() {
    // A view keeps its own state under keys no slot can spell.
    for slot in ["a\\0layout", "a\\tb"] {
        let spec = format!(
            "panel_id: p\ntitle: P\nlayout: \"{slot}\"\ncomponents:\n  - slot: \"{slot}\"\n    component: view.json\n"
        );
        let found = problems(&spec);
        assert!(
            found
                .iter()
                .any(|(code, m)| *code == ErrorCode::SchemaViolation && m.contains("is not a name")),
            "{found:?}"
        );
    }
}

#[test]
fn an_empty_model_suggests_nothing() {
    let spec = parse_panel(SPRITE_EDITOR).unwrap();
    let out = validate(&spec, &Catalog::builtin(), &MemoryModel::new());
    assert!(
        out.iter().all(|e| e.code == ErrorCode::BindingUnresolvable),
        "{out:#?}"
    );
    assert_eq!(out.len(), 4);
}

#[test]
fn normalized_titles() {
    assert_eq!(normalize("  Hero   Sprite "), "hero sprite");
}

#[test]
fn a_binding_sets_only_the_props_its_component_declares() {
    // A part bound to a tile map is a prop it takes.
    let clean = single(
        "    component: view.tile_grid\n    bind: { item: \"game.sprite/hero\", part: layout }\n",
    );
    assert_eq!(errors(&clean), Vec::new());
    // A misspelt one is refused, with the prop it was likely meant to be.
    let typo = only(&single(
        "    component: view.tile_grid\n    bind: { item: \"game.sprite/hero\", prat: layout }\n",
    ));
    assert_eq!(typo.code, ErrorCode::SchemaViolation);
    assert_eq!(typo.actual.as_deref(), Some("prat"));
    assert_eq!(typo.suggestions, ["part"]);
    assert_eq!(typo.at.binding.as_deref(), Some("bind"));
    assert!(
        typo.message.contains("view.tile_grid has no prop \"prat\""),
        "{}",
        typo.message
    );
    // One of the wrong type is refused too.
    let wrong = only(&single(
        "    component: view.tile_grid\n    bind: { item: \"game.sprite/hero\", part: 3 }\n",
    ));
    assert!(wrong.message.starts_with("part: "), "{}", wrong.message);
    // A component that takes no props takes none from a binding.
    let none = only(&single(
        "    component: view.lanes\n    bind: { item: \"game.sprite/hero\", frame: selected }\n",
    ));
    assert!(
        none.message.ends_with("it takes no props"),
        "{}",
        none.message
    );
    // A named binding's extras are checked where it is used.
    let named = "panel_id: p\ntitle: P\nlayout: main\nbindings:\n  map: { item: \"game.sprite/hero\", layer: 2 }\ncomponents:\n  - slot: main\n    component: view.tile_grid\n    bind: map\n";
    assert_eq!(only(named).actual.as_deref(), Some("layer"));
}

#[test]
fn a_tile_map_takes_no_legend_from_its_panel() {
    // Run 7's repair: the map's legend set to hide its labels. The check
    // refuses it, says where the legend is read from, and how to fix it.
    let repair = only(&single(
        "    component: view.tile_grid\n    bind: { item: \"game.sprite/hero\" }\n    \
         props: { part: layout, legend: { labels: hidden } }\n",
    ));
    assert_eq!(repair.code, ErrorCode::SchemaViolation);
    assert!(
        repair
            .message
            .starts_with("props/legend: the property \"legend\" is not allowed")
            && repair
                .message
                .contains("its cells name the linked tile set's tiles"),
        "{}",
        repair.message
    );
    assert_eq!(repair.suggestions, ["delete props.legend"]);
    // Set by a binding, the same.
    let bound = only(&single(
        "    component: view.tile_grid\n    bind: { item: \"game.sprite/hero\", legend: {} }\n",
    ));
    assert!(
        bound
            .message
            .contains("its cells name the linked tile set's tiles"),
        "{}",
        bound.message
    );
    // Another unknown prop says only that it isn't allowed.
    let other = only(&single(
        "    component: view.tile_grid\n    bind: { item: \"game.sprite/hero\" }\n    \
         props: { labels: hidden }\n",
    ));
    assert!(other.suggestions.is_empty(), "{other:?}");
    assert!(!other.message.contains("legend"), "{}", other.message);
}

#[test]
fn a_prop_a_component_does_not_take_is_refused_with_what_it_takes_and_a_title_with_where_it_goes() {
    // Live run 10: a table's `title`, refused twice before its writer
    // found where a heading goes.
    let table = |props: &str| {
        only(&single(&format!(
            "    component: view.table\n    bind: {{ items: [task] }}\n    props: {props}\n"
        )))
    };
    let titled = table("{ title: Files }");
    assert_eq!(titled.code, ErrorCode::SchemaViolation);
    assert_eq!(
        titled.message,
        "props/title: the property \"title\" is not allowed; it takes caption, columns, \
         extensions, lead; a component has no title of its own: the panel's `title` names what \
         it shows, and where it shares the panel, put it in a tab, whose `title` heads it \
         (`{tabs: [{title: Files, content: files}, ...]}`)"
    );
    assert_eq!(titled.suggestions, ["delete props.title"]);
    // Any other prop it doesn't take says what it does.
    let other = table("{ rows: 3 }");
    assert_eq!(
        other.message,
        "props/rows: the property \"rows\" is not allowed; it takes caption, columns, \
         extensions, lead"
    );
    assert!(other.suggestions.is_empty(), "{other:?}");
    // Set by a binding: what it takes, then the note.
    let bound = only(&single(
        "    component: view.table\n    bind: { items: [task], title: Files }\n",
    ));
    assert_eq!(
        bound.message,
        "view.table has no prop \"title\" for a binding to set; it takes caption, columns, \
         extensions, lead; a component has no title of its own: the panel's `title` names what \
         it shows, and where it shares the panel, put it in a tab, whose `title` heads it \
         (`{tabs: [{title: Files, content: files}, ...]}`)"
    );
    let catalog = Catalog::builtin();
    let takes: Vec<&str> = catalog.component("view.tile_grid").unwrap().props["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let legend = only(&single(
        "    component: view.tile_grid\n    bind: { item: \"game.sprite/hero\", legend: {} }\n",
    ));
    assert_eq!(
        legend.message,
        format!(
            "view.tile_grid has no prop \"legend\" for a binding to set; it takes {}; a tile \
             map's tiles are its contracts' (its cells name the linked tile set's tiles, cut by \
             that set's tile_sheet@1 spec), never the panel's: remove it",
            takes.join(", ")
        )
    );
    // A component that declares the prop is told only what is wrong with
    // its value: never that it takes none.
    let mut declares = Catalog::builtin();
    let table = declares.components.get_mut("view.table").unwrap();
    table.props["properties"]["title"] = serde_json::json!({"type": "string"});
    let spec = parse_panel(&single(
        "    component: view.table\n    bind: { items: [task] }\n    props: { title: 3 }\n",
    ))
    .unwrap();
    let wrong = validate(&spec, &declares, &model());
    assert_eq!(wrong.len(), 1, "{wrong:#?}");
    assert!(
        !wrong[0].message.contains("no title of its own"),
        "{}",
        wrong[0].message
    );
    assert!(
        wrong[0].suggestions.is_empty(),
        "{:?}",
        wrong[0].suggestions
    );
}

/// Every problem with `yaml` against the fixture model knowing `agents`.
fn errors_with_agents(yaml: &str, agents: &[&str]) -> Vec<(ErrorCode, String)> {
    let spec = parse_panel(yaml).unwrap();
    let model = agents
        .iter()
        .fold(model(), |model, agent| model.with_agent(agent));
    validate(&spec, &Catalog::builtin(), &model)
        .into_iter()
        .map(|e| (e.code, e.message))
        .collect()
}

/// A panel with an agent button in its header with `params`, a sprite
/// selection `hero` and a region selection `area` on its canvas.
fn agent_button(params: &str) -> String {
    format!(
        "panel_id: p\ntitle: P\nlayout: main\nselections:\n  hero: {{ kind: game.sprite }}\n  \
         area: {{ of: main, shape: rect }}\nheader:\n  - controllers: [{{ pack: ctl.invoke, \
         prompt: Redo, {params} }}]\ncomponents:\n  - slot: main\n    component: view.image_canvas\n    \
         bind: {{ item: game.sprite/hero, asset: frames }}\n    controllers: \
         [{{ pack: ctl.select_region, into: area }}]\n"
    )
}

#[test]
fn a_request_box_and_its_prompt_must_agree() {
    // An agent button whose params are `params`, its prompt among them.
    let boxed = |params: &str| {
        let yaml = agent_button(&format!("agent: artist, {params}")).replace("prompt: Redo, ", "");
        errors_with_agents(&yaml, &["artist"])
    };
    // What the user types goes where the prompt says, whole or in a section.
    for params in [
        "input: {}, prompt: \"{{input}}\"",
        "input: { placeholder: What to change, multiline: false }, prompt: \"Change: {{input}}\"",
        "input: { optional: true }, prompt: \"Redo{{#input}}: {{input}}{{/input}}\"",
    ] {
        assert_eq!(boxed(params), vec![], "{params}");
    }
    // A prompt that asks for it with no box to type it in.
    let unboxed = boxed("prompt: \"{{input}}\"");
    assert_eq!(unboxed.len(), 1, "{unboxed:?}");
    assert_eq!(unboxed[0].0, ErrorCode::TemplateError);
    assert!(unboxed[0].1.contains("this button has none"), "{unboxed:?}");
    // A box whose text the prompt never uses.
    let unused = boxed("input: {}, prompt: Redo");
    assert_eq!(unused.len(), 1, "{unused:?}");
    assert_eq!(unused[0].0, ErrorCode::TemplateError);
    assert!(unused[0].1.contains("never says {{input}}"), "{unused:?}");
    // It is text: nothing is under it.
    let deeper = boxed("input: {}, prompt: \"{{input}} {{input.title}}\"");
    assert_eq!(deeper.len(), 1, "{deeper:?}");
    assert!(deeper[0].1.contains("with no fields"), "{deeper:?}");
    // The box takes only what it knows.
    let extra = boxed("input: { rows: 3 }, prompt: \"{{input}}\"");
    assert_eq!(extra.len(), 1, "{extra:?}");
    assert_eq!(extra[0].0, ErrorCode::SchemaViolation);
}

#[test]
fn an_agent_buttons_agent_item_and_slot_are_checked() {
    let clean = agent_button("agent: artist, item: game.sprite/hero, slot: frames");
    assert_eq!(errors_with_agents(&clean, &["artist"]), vec![]);
    // A model that doesn't know its agents checks none.
    assert_eq!(errors_with_agents(&clean, &[]), vec![]);
    let selected = agent_button("agent: artist, item: $hero, slot: frames");
    assert_eq!(errors_with_agents(&selected, &["artist"]), vec![]);

    let unknown = errors_with_agents(&agent_button("agent: artst"), &["artist"]);
    assert_eq!(unknown.len(), 1, "{unknown:?}");
    assert_eq!(unknown[0].0, ErrorCode::BindingUnresolvable);
    assert!(unknown[0].1.contains("no agent \"artst\""), "{unknown:?}");
    let spec = parse_panel(&agent_button("agent: artst")).unwrap();
    let out = validate(&spec, &Catalog::builtin(), &model().with_agent("artist"));
    assert_eq!(out[0].suggestions, vec!["artist"]);

    let missing = errors_with_agents(
        &agent_button("agent: artist, item: game.sprite/hro"),
        &["artist"],
    );
    assert_eq!(missing[0].0, ErrorCode::BindingUnresolvable);
    assert!(missing[0].1.contains("no item"), "{missing:?}");
    let undeclared =
        errors_with_agents(&agent_button("agent: artist, item: $villain"), &["artist"]);
    assert_eq!(undeclared[0].0, ErrorCode::UnknownSelection);
    let region = errors_with_agents(&agent_button("agent: artist, item: $area"), &["artist"]);
    assert_eq!(region[0].0, ErrorCode::UnknownSelection);
    assert!(region[0].1.contains("holds a region"), "{region:?}");

    let slot = errors_with_agents(
        &agent_button("agent: artist, item: game.sprite/hero, slot: frame"),
        &["artist"],
    );
    assert_eq!(slot.len(), 1, "{slot:?}");
    assert!(slot[0].1.contains("no part \"frame\""), "{slot:?}");
    let spec = parse_panel(&agent_button(
        "agent: artist, item: level/level-1, slot: art",
    ))
    .unwrap();
    let out = validate(&spec, &Catalog::builtin(), &model());
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].expected.as_deref(), Some("a level has no parts"));
    // An item that isn't there names no kind: its slot goes unchecked.
    let unknowable = errors_with_agents(&agent_button("agent: artist, item: nope/x, slot: s"), &[]);
    assert_eq!(unknowable.len(), 1, "{unknowable:?}");
    // A header button with no item has nothing a slot could be a part of.
    let nothing = errors_with_agents(&agent_button("agent: artist, slot: frames"), &["artist"]);
    assert!(nothing[0].1.contains("no item to fill"), "{nothing:?}");
    // On a component, the slot is a part of the bound item.
    let bound = single(
        "    component: view.image_canvas\n    bind: { item: game.sprite/hero, asset: frames }\n    \
         controllers: [{ pack: ctl.invoke, agent: artist, slot: frames, prompt: Go }]\n",
    );
    assert_eq!(errors_with_agents(&bound, &["artist"]), vec![]);
    let wrong = bound.replace("slot: frames", "slot: sheet");
    assert!(
        errors_with_agents(&wrong, &["artist"])[0]
            .1
            .contains("no part \"sheet\"")
    );
}

#[test]
fn a_run_buttons_command_is_a_command_item() {
    let header = |command: &str| {
        format!(
            "panel_id: p\ntitle: P\nlayout: main\nheader:\n  - controllers: [{{ pack: ctl.run, \
             command: {command} }}]\ncomponents:\n  - slot: main\n    component: view.log\n    \
             bind: {{ log: {{ item: command/test }} }}\n"
        )
    };
    assert_eq!(problems(&header("command/test")), vec![]);
    let missing = only(&header("command/tset"));
    assert_eq!(missing.code, ErrorCode::BindingUnresolvable);
    assert_eq!(missing.suggestions, vec!["command/test"]);
    // It says why: issue #308's designer planned a Run button on a command
    // item no line had made.
    assert_eq!(
        missing.message,
        "command: there is no command item \"command/tset\""
    );
    // A command card bound to an item that isn't there is refused too.
    let card = "panel_id: p\ntitle: P\nlayout: main\ncomponents:\n  - slot: main\n    \
                component: view.command\n    bind: { item: command/play }\n    controllers: \
                [ctl.run]\n";
    let unbound = only(card);
    assert_eq!(unbound.code, ErrorCode::BindingUnresolvable);
    assert!(
        unbound
            .message
            .contains("there is no item \"command/play\""),
        "{}",
        unbound.message
    );
    let other = only(&header("doc/readme"));
    assert_eq!(other.code, ErrorCode::ShapeMismatch);
    assert!(other.message.contains("is a doc"), "{}", other.message);
}

#[test]
fn an_item_selection_nothing_picks_gets_a_note_not_an_error() {
    // As the level editor had it: a create selects into `asset`, a canvas
    // shows it, but no list lets a person pick another.
    let unpicked = "panel_id: p\ntitle: P\nlayout: main\nselections:\n  asset: { kind: brand_asset, default: first }\n  region: { of: main }\nheader:\n  - controllers: [{ pack: ctl.create, kind: brand_asset, select: asset }]\ncomponents:\n  - slot: main\n    component: view.image_canvas\n    bind: { item: $asset, asset: content }\n";
    let spec = parse_panel(unpicked).unwrap();
    let options = ValidateOptions::default();
    // Not an error: the panel is saved and shown.
    assert_eq!(validate(&spec, &Catalog::builtin(), &model()), vec![]);
    let all = validate_all(&spec, &Catalog::builtin(), &model(), &options);
    assert_eq!(all.len(), 1, "{all:#?}");
    let note = &all[0];
    assert!(!note.is_error());
    assert_eq!(note.code, ErrorCode::UnknownSelection);
    assert_eq!(note.at.binding.as_deref(), Some("selections.asset"));
    assert!(
        note.message.contains("pick which brand_asset"),
        "{}",
        note.message
    );
    assert!(
        note.suggestions[0].contains("{ pack: ctl.select, into: asset }"),
        "{:?}",
        note.suggestions
    );
    // A list whose select writes it: no note.
    let picked = unpicked
        .replace(
            "components:\n",
            "components:\n  - slot: list\n    component: view.table\n    bind: { items: [brand_asset] }\n    controllers: [{ pack: ctl.select, into: asset }]\n",
        )
        .replace(
            "layout: main",
            "layout: { split: { direction: horizontal, a: list, b: main } }",
        );
    let spec = parse_panel(&picked).unwrap();
    assert_eq!(
        validate_all(&spec, &Catalog::builtin(), &model(), &options),
        vec![]
    );
}

#[test]
fn one_project_files_content_is_checked_as_the_type_it_is() {
    use crate::shape::Shape;
    let model = MemoryModel::new()
        .with_kind(
            "file",
            crate::model::KindInfo::new(Shape::record([("path", Shape::Text)]))
                .part("content", "*/*"),
        )
        .with_item("file/scripts/player.gd")
        .with_item("file/art/hero.png")
        .with_item_part("file/scripts/player.gd", "content", "text/plain")
        .with_item_part("file/art/hero.png", "content", "image/png");
    let check = |bind: &str| {
        let yaml = format!(
            "panel_id: p\ntitle: P\nlayout: main\nselections:\n  file: {{kind: file}}\ncomponents:\n  - slot: main\n    component: view.text_doc\n    bind: {bind}\n"
        );
        let spec = parse_panel(&yaml).unwrap();
        validate(&spec, &Catalog::builtin(), &model)
    };
    // A script shows as text; a picture can't.
    assert_eq!(
        check("{item: file/scripts/player.gd, asset: content}"),
        vec![]
    );
    let refused = check("{item: file/art/hero.png, asset: content}");
    assert_eq!(refused.len(), 1, "{refused:#?}");
    assert_eq!(refused[0].code, ErrorCode::ShapeMismatch);
    // A file picked at run time might be either: shown, or said it can't.
    assert_eq!(check("{item: $file, asset: content}"), vec![]);
}

#[test]
fn an_agent_buttons_prompt_is_a_template_naming_what_the_panel_has() {
    let button = |params: &str| agent_button(params).replace("prompt: Redo, ", "");
    let clean = button(
        "agent: artist, item: game.sprite/hero, slot: frames, prompt: \"Redo {{item.name}} at \
         {{item.fps}} fps{{#item.size}} ({{w}}x{{h}}){{/item.size}}{{^item.size}} any \
         size{{/item.size}}, with {{selection.hero.name}}{{#selection.area}} in the \
         region{{/selection.area}} and {{slot.main.name}} ({{item.key}}, {{items}})\"",
    );
    assert_eq!(errors_with_agents(&clean, &["artist"]), vec![]);
    // No prompt: the schema says so.
    let bare = errors_with_agents(
        &button("agent: artist, item: game.sprite/hero"),
        &["artist"],
    );
    assert_eq!(bare.len(), 1, "{bare:?}");
    assert_eq!(bare[0].0, ErrorCode::SchemaViolation);
    assert!(bare[0].1.contains("\"prompt\""), "{bare:?}");
    // A hint is no longer a param: buttons never ask.
    let hinted = errors_with_agents(
        &button("agent: artist, item: game.sprite/hero, prompt: Go, hint: What"),
        &["artist"],
    );
    assert_eq!(hinted.len(), 1, "{hinted:?}");
    assert_eq!(hinted[0].0, ErrorCode::SchemaViolation);
    // Bad syntax.
    let broken = errors_with_agents(
        &button("agent: artist, item: game.sprite/hero, prompt: \"{{#item.name}}open\""),
        &["artist"],
    );
    assert_eq!(broken.len(), 1, "{broken:?}");
    assert_eq!(broken[0].0, ErrorCode::TemplateError);
    assert!(broken[0].1.contains("never closed"), "{broken:?}");
    // A field the kind hasn't, with the nearest suggested.
    let spec = parse_panel(&button(
        "agent: artist, item: game.sprite/hero, prompt: \"{{item.nam}}\"",
    ))
    .unwrap();
    let out = validate(&spec, &Catalog::builtin(), &model().with_agent("artist"));
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].code, ErrorCode::TemplateError);
    assert!(
        out[0].message.contains("no field \"nam\""),
        "{}",
        out[0].message
    );
    assert_eq!(out[0].suggestions, vec!["name"]);
    // Through a selection and a slot too; a region selection has no fields
    // to check; the item's reserved names are always there.
    let cases = [
        ("{{selection.hero.nam}}", "no field \"nam\""),
        ("{{slot.main.nam}}", "no field \"nam\""),
        ("{{#items}}{{nam}}{{/items}}", "no field \"nam\""),
        (
            "{{#selection.hero}}{{nam}}{{/selection.hero}}",
            "no field \"nam\"",
        ),
        ("{{#slot.main}}{{nam}}{{/slot.main}}", "no field \"nam\""),
        (
            "{{selection.villain.name}}",
            "no declared selection \"villain\"",
        ),
        ("{{slot.side.name}}", "no component slot \"side\""),
        ("{{nope.name}}", "names nothing the button has"),
    ];
    for (template, expected) in cases {
        let found = errors_with_agents(
            &button(&format!(
                "agent: artist, item: game.sprite/hero, prompt: \"{template}\""
            )),
            &["artist"],
        );
        assert_eq!(found.len(), 1, "{template}: {found:?}");
        assert_eq!(found[0].0, ErrorCode::TemplateError, "{template}");
        assert!(found[0].1.contains(expected), "{template}: {}", found[0].1);
    }
    let fine = [
        "{{selection.area.shape}}",
        "{{#selection.area}}{{anything}}{{/selection.area}}",
        "{{item.id}} {{item.kind}} {{selection.hero.key}} {{slot.main.id}}",
        "{{#item.size}}{{w}}{{/item.size}}",
        "{{item.size.w.deeper}}",
    ];
    for template in fine {
        let found = errors_with_agents(
            &button(&format!(
                "agent: artist, item: game.sprite/hero, prompt: \"{template}\""
            )),
            &["artist"],
        );
        assert_eq!(found, vec![], "{template}");
    }
    // A selection with no kind, or a kind with no fields, checks nothing
    // under it; an unknown root selection or slot is an error even so.
    let suggested = parse_panel(&button(
        "agent: artist, item: game.sprite/hero, prompt: \"{{selection.hro.name}} {{slot.mian.x}}\"",
    ))
    .unwrap();
    let out = validate(
        &suggested,
        &Catalog::builtin(),
        &model().with_agent("artist"),
    );
    assert_eq!(out.len(), 2, "{out:?}");
    assert_eq!(out[0].suggestions, vec!["selection.hero"]);
    assert_eq!(out[1].suggestions, vec!["slot.main"]);
    let any = single(
        "    component: view.gallery\n    bind: { items: [tile] }\n    controllers: [{ pack: ctl.invoke, agent: a, prompt: \"{{item.whatever}} {{#items}}{{x}}{{/items}}\" }]\n",
    );
    assert_eq!(errors(&any), vec![]);
    let kindless = with_selections(
        "  any: {}\n",
        "    component: view.table\n    bind: { items: [brand_asset] }\n    controllers: [{ pack: ctl.invoke, agent: a, prompt: \"{{selection.any.what}} {{#selection.any}}{{x}}{{/selection.any}} {{slot.main.title}} {{slot.main.nope}}\" }]\n",
    );
    let found = problems(&kindless);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].1.contains("no field \"nope\""), "{found:?}");
    // No selections declared at all: the error says where to declare one.
    let none = single(
        "    component: view.table\n    bind: { items: [brand_asset] }\n    controllers: [{ pack: ctl.invoke, agent: a, prompt: \"{{selection.x}}\" }]\n",
    );
    let spec = parse_panel(&none).unwrap();
    let out = validate(&spec, &Catalog::builtin(), &model());
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(
        out[0]
            .expected
            .as_deref()
            .unwrap()
            .contains("declared under selections")
    );
}

#[test]
fn a_templates_roots_and_frames_check_only_what_the_spec_can_know() {
    let button = |params: &str| agent_button(params).replace("prompt: Redo, ", "");
    let with = |template: &str| {
        errors_with_agents(
            &button(&format!(
                "agent: artist, item: game.sprite/hero, prompt: \"{template}\""
            )),
            &["artist"],
        )
    };
    // The bare roots as sections, and a frame over an undeclared slot.
    assert_eq!(
        with("{{#selection}}x{{/selection}}{{#slot}}y{{/slot}}"),
        vec![]
    );
    let ghost = with("{{#slot.ghost}}{{x}}{{/slot.ghost}}");
    assert_eq!(ghost.len(), 1, "{ghost:?}");
    assert!(
        ghost[0].1.contains("no component slot \"ghost\""),
        "{ghost:?}"
    );
    // A kind the model doesn't know, or whose record isn't a record, says
    // nothing of its fields.
    let unknown = "panel_id: p\ntitle: P\nlayout: main\nselections:\n  thing: { kind: nowhere }\nheader:\n  - controllers: [{ pack: ctl.invoke, agent: a, item: $thing, prompt: \"{{item.x}} {{selection.thing.y}}\" }]\ncomponents:\n  - slot: main\n    component: view.table\n    bind: { items: [brand_asset] }\n".to_owned();
    let found = problems(&unknown);
    assert!(
        found
            .iter()
            .all(|(code, _)| *code != ErrorCode::TemplateError),
        "{found:?}"
    );
    let spec = parse_panel(&unknown.replace("kind: nowhere", "kind: blob")).unwrap();
    let blobbed = model().with_kind(
        "blob",
        crate::model::KindInfo::new(crate::shape::Shape::Text),
    );
    let out = validate(&spec, &Catalog::builtin(), &blobbed);
    assert!(
        out.iter()
            .all(|error| error.code != ErrorCode::TemplateError),
        "{out:?}"
    );
    // A slot's kind comes from its binding: a selection, a key, a list; a
    // component with no binding, or bound through a link, names no kind.
    let two = |side: &str, template: &str| {
        format!(
            "panel_id: p\ntitle: P\nlayout: {{ split: {{ direction: horizontal, a: main, b: side }} }}\nselections:\n  hero: {{ kind: game.sprite }}\nheader:\n  - controllers: [{{ pack: ctl.invoke, agent: a, prompt: \"{template}\" }}]\ncomponents:\n  - slot: main\n    component: view.table\n    bind: {{ items: [game.sprite] }}\n    controllers: [{{ pack: ctl.select, into: hero }}]\n  - slot: side\n{side}"
        )
    };
    let selected = two(
        "    component: view.item_card\n    bind: { item: $hero }\n",
        "{{slot.side.nam}}",
    );
    let found = problems(&selected);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].1.contains("no field \"nam\""), "{found:?}");
    let unbound = two(
        "    component: view.web\n    props: { entry: x }\n",
        "{{slot.side.anything}}",
    );
    assert_eq!(errors(&unbound), vec![]);
    let linked = two(
        "    component: view.gallery\n    bind: { linked: [$hero, frames] }\n",
        "{{slot.side.anything}}",
    );
    assert_eq!(errors(&linked), vec![]);
    // Bound to a selection nobody declared: that is the error, not the
    // template's.
    let undeclared = two(
        "    component: view.item_card\n    bind: { item: $ghost }\n",
        "{{slot.side.anything}}",
    );
    let found = problems(&undeclared);
    assert!(!found.is_empty());
    assert!(
        found
            .iter()
            .all(|(code, _)| *code != ErrorCode::TemplateError),
        "{found:?}"
    );
}

#[test]
fn a_table_caption_is_a_nonempty_note_of_bounded_length() {
    let table = |caption: &str| {
        single(&format!(
            "    component: view.table\n    bind: {{ items: [task] }}\n    props: {{ caption: {caption} }}\n"
        ))
    };
    assert_eq!(
        errors(&table("\"Owner unavailable: no owner field\"")),
        vec![]
    );
    assert!(!errors(&table("\"\"")).is_empty());
    assert!(!errors(&table("\"   \"")).is_empty());
    assert!(!errors(&table(&format!("\"{}\"", "x".repeat(301)))).is_empty());
    assert!(!errors(&table("3")).is_empty());
}

#[test]
fn a_copy_button_names_items_there_are_and_a_kind_that_takes_the_copy() {
    let panel = |pack: &str| {
        format!(
            "panel_id: p\ntitle: P\nlayout: main\nselections:\n  asset: {{ kind: brand_asset }}\n  task: {{ kind: task }}\n  region: {{ of: main }}\nheader:\n  - controllers: [{pack}]\ncomponents:\n  - slot: main\n    component: view.image_canvas\n    bind: {{ item: $asset, asset: content }}\n    controllers: [{{ pack: ctl.select_region, into: region }}]\n"
        )
    };
    let clean = [
        "{ pack: ctl.copy, item: $asset, select: asset }",
        "{ pack: ctl.copy, item: \"brand_asset/honolulu-shoreline-reference\", select: asset, label: Duplicate }",
        "{ pack: ctl.copy, item: \"brand_asset/honolulu-shoreline-reference\", onto: $asset, fields: [title], parts: [content], links: [], map: { fields: { title: title } } }",
        "{ pack: ctl.copy, item: $asset, kind: task, select: task }",
        "{ pack: ctl.copy, item: $task, onto: $asset, select: asset }",
    ];
    for pack in clean {
        assert_eq!(errors(&panel(pack)), vec![], "{pack}");
    }
    let refused: Vec<(&str, ErrorCode, &str)> = vec![
        (
            "{ pack: ctl.copy, item: $nope, select: asset }",
            ErrorCode::UnknownSelection,
            "item: names no declared selection \"nope\"",
        ),
        (
            "{ pack: ctl.copy, item: $region }",
            ErrorCode::UnknownSelection,
            "item: region holds a region, not an item",
        ),
        (
            "{ pack: ctl.copy, item: brand_asset/x }",
            ErrorCode::BindingUnresolvable,
            "item: there is no item \"brand_asset/x\"",
        ),
        (
            "{ pack: ctl.copy, item: $asset, onto: $nope }",
            ErrorCode::UnknownSelection,
            "onto: names no declared selection \"nope\"",
        ),
        (
            "{ pack: ctl.copy, item: $asset, onto: $task, kind: task }",
            ErrorCode::SchemaViolation,
            "kind: is a new item's, and onto names the item copied onto: give one",
        ),
        (
            "{ pack: ctl.copy, item: $asset, onto: archive/old }",
            ErrorCode::MutationNotPermitted,
            "archive is locked; its items can't be copied onto here",
        ),
        (
            "{ pack: ctl.copy, item: $asset, onto: report/weekly }",
            ErrorCode::MutationNotPermitted,
            "report is derived; its items can't be copied onto here",
        ),
        (
            "{ pack: ctl.copy, item: $asset, kind: archive }",
            ErrorCode::MutationNotPermitted,
            "archive is locked; its items can't be created here",
        ),
        (
            "{ pack: ctl.copy, item: $asset, kind: tsk }",
            ErrorCode::BindingUnresolvable,
            "there is no kind \"tsk\" to create",
        ),
        (
            "{ pack: ctl.copy, item: $asset, select: task }",
            ErrorCode::ShapeMismatch,
            "task holds task items, but this writes brand_asset items",
        ),
        (
            "{ pack: ctl.copy, item: $asset, onto: $task, select: asset }",
            ErrorCode::ShapeMismatch,
            "asset holds brand_asset items, but this writes task items",
        ),
    ];
    for (pack, code, message) in refused {
        assert_eq!(
            problems(&panel(pack)),
            vec![(code, message.to_owned())],
            "{pack}"
        );
    }
    // On a list's rows it names no item: each row's menu copies its own.
    // What it copies is still said one way or the other.
    let rows = "{ pack: ctl.copy, rows: true, select: asset }";
    assert_eq!(errors(&panel(rows)), vec![], "{rows}");
    for unsaid in [
        "{ pack: ctl.copy, select: asset }",
        "{ pack: ctl.copy, rows: false, select: asset }",
    ] {
        let found = problems(&panel(unsaid));
        assert!(!found.is_empty(), "{unsaid}");
        assert!(
            found
                .iter()
                .all(|(code, _)| *code == ErrorCode::SchemaViolation),
            "{unsaid}: {found:?}"
        );
    }
    // An agent button's `copy` names an item there is, or a selection.
    let handed = [
        "{ pack: ctl.invoke, agent: a, copy: $asset, prompt: Make a task of it }",
        "{ pack: ctl.invoke, agent: a, copy: \"brand_asset/honolulu-shoreline-reference\", prompt: Go }",
    ];
    for pack in handed {
        assert_eq!(errors(&panel(pack)), vec![], "{pack}");
    }
    assert_eq!(
        problems(&panel(
            "{ pack: ctl.invoke, agent: a, copy: $nope, prompt: Go }"
        )),
        vec![(
            ErrorCode::UnknownSelection,
            "copy: names no declared selection \"nope\"".to_owned()
        )]
    );
    assert_eq!(
        problems(&panel(
            "{ pack: ctl.invoke, agent: a, copy: brand_asset/x, prompt: Go }"
        )),
        vec![(
            ErrorCode::BindingUnresolvable,
            "copy: there is no item \"brand_asset/x\"".to_owned()
        )]
    );
    // A copy of nothing is refused by its params alone.
    let itemless = problems(&panel("{ pack: ctl.copy, select: asset }"));
    assert_eq!(itemless.len(), 1, "{itemless:?}");
    assert_eq!(itemless[0].0, ErrorCode::SchemaViolation);
}

#[test]
fn a_text_doc_takes_a_format_and_a_hint() {
    let doc = |props: &str| {
        single(&format!(
            "    component: view.text_doc\n    bind: {{ field: [\"report/weekly\", /summary] }}\n    props: {props}\n"
        ))
    };
    for format in crate::catalog::TEXT_FORMATS {
        let props = format!("{{ format: {format}, hint: Write the scene }}");
        assert_eq!(errors(&doc(&props)), vec![], "{format}");
    }
    let refused = only(&doc("{ format: fountain }"));
    assert!(refused.message.starts_with("props/format"), "{refused:#?}");
    // Still no title of its own: its field's name heads it.
    let titled = only(&doc("{ title: Screenplay }"));
    assert!(
        titled.message.contains("no title of its own"),
        "{titled:#?}"
    );
}
