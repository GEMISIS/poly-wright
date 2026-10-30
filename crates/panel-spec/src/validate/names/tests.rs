//! Tests for names of the bound kind: every prop and param that names a
//! field, a column, a part or a link is resolved, with the nearest names of
//! the right sort when it does not.

use crate::catalog::Catalog;
use crate::error::{ErrorCode, PanelError};
use crate::fixture_tests::model;
use crate::model::{KindInfo, MemoryModel};
use crate::shape::Shape;
use crate::validate::validate;
use crate::yaml::parse_panel;

/// Every error of the panel `yaml` against `model`.
fn against(model: &MemoryModel, yaml: &str) -> Vec<PanelError> {
    validate(&parse_panel(yaml).unwrap(), &Catalog::builtin(), model)
}

#[test]
fn a_text_field_a_near_one_of_the_sort_and_a_kind_of_no_record() {
    let model = MemoryModel::new()
        .with_kind(
            "run",
            KindInfo::new(Shape::record([
                ("speed", Shape::Text),
                ("speeds", Shape::Number),
                ("note", Shape::Document),
            ])),
        )
        .with_kind(
            "odd",
            KindInfo::new(Shape::any_record()).part("pic", "image/*"),
        )
        .with_item("run/one")
        .with_item("odd/one");
    let panel = |component: &str| {
        format!("panel_id: p\ntitle: P\nlayout: main\ncomponents:\n  - slot: main\n{component}")
    };
    // A number shown as text: refused, with the text fields there are.
    let text = against(
        &model,
        &panel(
            "    component: view.text_doc\n    bind: { item: \"run/one\" }\n    props: { field: speeds }\n",
        ),
    );
    assert_eq!(text.len(), 1, "{text:#?}");
    assert_eq!(text[0].suggestions, ["speed"]);
    assert_eq!(
        text[0].expected.as_deref(),
        Some("one of run's: note, speed")
    );
    // Text plotted, with a number field of a name near it.
    let near = against(
        &model,
        &panel(
            "    component: view.chart\n    bind: { items: [run] }\n    props: { y: [speed] }\n",
        ),
    );
    assert_eq!(near[0].suggestions, ["speeds"]);
    // Pictures bound are no items: a caption names nothing of them here.
    let pictures = against(
        &model,
        &panel(
            "    component: view.gallery\n    bind: { items: [odd], asset: pic }\n    props: { caption: x }\n",
        ),
    );
    assert_eq!(pictures, vec![]);
}

#[test]
fn a_selection_of_a_kind_there_is_not_is_said_once() {
    // Its kind is refused where it is declared; nothing it is bound to is
    // checked against a kind there is not.
    let yaml = "panel_id: p\ntitle: P\nlayout: { split: { direction: horizontal, a: a, b: b } }\n\
                selections:\n  pick: { kind: ghost }\ncomponents:\n  - slot: a\n    \
                component: view.field_grid\n    bind: { item: $pick }\n    props: { fields: [x] }\n  \
                - slot: b\n    component: view.gallery\n    bind: { linked: [$pick, frames] }\n";
    let found = against(&model(), yaml);
    let messages: Vec<&str> = found.iter().map(|e| e.message.as_str()).collect();
    assert_eq!(messages, ["there is no kind \"ghost\""], "{found:#?}");
    // A picture asked of a transform's grid: no part of a kind to suggest.
    let grid = against(
        &model(),
        "panel_id: p\ntitle: P\nlayout: main\ncomponents:\n  - slot: main\n    \
         component: view.image_canvas\n    bind: { items: [task], transform: [tf.tabulate] }\n",
    );
    assert_eq!(grid.len(), 1, "{grid:#?}");
    assert_eq!(grid[0].code, ErrorCode::ShapeMismatch);
    assert_eq!(grid[0].suggestions, Vec::<String>::new());
}

/// Every error of a one-component panel around `component` (YAML of one
/// list entry, indented by four spaces).
fn errors(component: &str) -> Vec<PanelError> {
    let yaml =
        format!("panel_id: p\ntitle: P\nlayout: main\ncomponents:\n  - slot: main\n{component}");
    validate(&parse_panel(&yaml).unwrap(), &Catalog::builtin(), &model())
}

/// The one error of [`errors`].
fn only(component: &str) -> PanelError {
    let mut all = errors(component);
    assert_eq!(all.len(), 1, "{all:#?}");
    all.remove(0)
}

#[test]
fn a_guessed_column_is_refused_with_the_field_meant() {
    let typo = only(
        "    component: view.table\n    bind: { items: [task] }\n    props: { columns: [titel, status] }\n",
    );
    assert_eq!(typo.code, ErrorCode::BindingUnresolvable);
    assert_eq!(
        typo.message,
        "props.columns[0]: task has no field \"titel\""
    );
    assert_eq!(typo.suggestions, ["title"]);
    assert_eq!(typo.actual.as_deref(), Some("titel"));
    assert_eq!(
        typo.expected.as_deref(),
        Some("one of task's: points, status, title")
    );
    assert_eq!(typo.at.component.as_deref(), Some("main"));
}

#[test]
fn columns_take_the_built_ins_and_part_statuses() {
    let clean = "    component: view.table\n    bind: { items: [game.sprite] }\n    props: { columns: [key, kind, title, name, \"part_status:frames\"] }\n";
    assert_eq!(errors(clean), vec![]);
    let status = only(
        "    component: view.table\n    bind: { items: [game.sprite] }\n    props: { columns: [\"part_status:frame\"] }\n",
    );
    assert_eq!(status.code, ErrorCode::AssetUnavailable);
    assert_eq!(status.suggestions, ["part_status:frames"]);
    assert_eq!(
        status.message,
        "props.columns[0]: game.sprite has no part \"frame\""
    );
}

#[test]
fn an_axis_is_a_field_of_its_sort() {
    // A text field plotted: refused, with the number fields there are.
    let text = only(
        "    component: view.chart\n    bind: { items: [task] }\n    props: { x: title, y: [status] }\n",
    );
    assert_eq!(text.code, ErrorCode::ShapeMismatch);
    assert_eq!(
        text.message,
        "props.y[0]: task's field \"status\" is text, not number"
    );
    assert_eq!(text.suggestions, ["points"]);
    assert_eq!(text.actual.as_deref(), Some("text"));
    // A misspelt one: the nearest number field, else the nearest of any.
    assert_eq!(
        only(
            "    component: view.chart\n    bind: { items: [task] }\n    props: { y: [pionts] }\n"
        )
        .suggestions,
        ["points"]
    );
    assert_eq!(
        only("    component: view.chart\n    bind: { items: [task] }\n    props: { y: [titl] }\n")
            .suggestions,
        ["title"]
    );
    // An unknown x of any sort.
    let x =
        only("    component: view.chart\n    bind: { items: [task] }\n    props: { x: tilte }\n");
    assert_eq!(x.message, "props.x: task has no field \"tilte\"");
}

#[test]
fn a_link_among_a_field_grid_s_fields_is_a_picker_and_is_no_field_of_a_sort() {
    // Run 15's Level Maps panel: the level's tile set, a link, among the
    // fields its grid shows.
    let picker = "    component: view.field_grid\n    bind: { item: \"game.sprite/hero\" }\n    props: { fields: [name, frames] }\n";
    assert_eq!(errors(picker), vec![]);
    // Plotted, a link is no number.
    let plotted = only(
        "    component: view.chart\n    bind: { items: [game.sprite] }\n    props: { y: [frames] }\n",
    );
    assert_eq!(
        plotted.message,
        "props.y[0]: game.sprite has no field \"frames\""
    );
}

#[test]
fn a_field_of_rows_and_a_kind_with_none() {
    // A list field is rows; a text one is not, and the kind has no rows.
    assert_eq!(
        errors(
            "    component: view.tile_grid\n    bind: { item: \"doc/readme\" }\n    props: { cells_from: tags }\n"
        ),
        vec![]
    );
    let none = only(
        "    component: view.tile_grid\n    bind: { item: \"game.sprite/hero\" }\n    props: { cells_from: name }\n",
    );
    assert_eq!(none.code, ErrorCode::ShapeMismatch);
    assert_eq!(
        none.expected.as_deref(),
        Some("game.sprite has no rows to name here")
    );
    assert_eq!(none.suggestions, Vec::<String>::new());
}

#[test]
fn pack_params_name_fields_parts_and_links() {
    let edit = only(
        "    component: view.field_grid\n    bind: { item: \"game.sprite/hero\" }\n    controllers: [{ pack: ctl.field_edit, fields: [nmae] }]\n",
    );
    assert_eq!(
        edit.message,
        "params.fields[0]: game.sprite has no field \"nmae\""
    );
    assert_eq!(edit.suggestions, ["name"]);
    assert_eq!(edit.at.pack.as_deref(), Some("ctl.field_edit"));
    // Run 14's guess: a position the kind doesn't have.
    let arrange = only(
        "    component: view.table\n    bind: { items: [task] }\n    controllers: [{ pack: ctl.arrange, field: position }]\n",
    );
    assert_eq!(
        arrange.message,
        "params.field: task has no field \"position\""
    );
    let link = only(
        "    component: view.tile_grid\n    bind: { item: \"game.sprite/hero\" }\n    controllers: [{ pack: ctl.tile_paint, link: frame }]\n",
    );
    assert_eq!(
        link.message,
        "params.link: game.sprite has no link \"frame\""
    );
    assert_eq!(link.suggestions, ["frames"]);
    assert_eq!(
        link.expected.as_deref(),
        Some("one of game.sprite's: frames")
    );
    let frames = only(
        "    component: view.gallery\n    bind: { items: [game.frame] }\n    props: { asset: images }\n",
    );
    assert_eq!(frames.code, ErrorCode::AssetUnavailable);
    assert_eq!(frames.suggestions, ["image"]);
}

#[test]
fn props_a_binding_sets_and_transform_params_are_names_too() {
    let bound =
        only("    component: view.gallery\n    bind: { items: [brand_asset], caption: titl }\n");
    assert_eq!(
        bound.message,
        "props.caption: brand_asset has no field \"titl\""
    );
    let gallery = only(
        "    component: view.gallery\n    bind: { items: [brand_asset] }\n    props: { asset: contents }\n",
    );
    assert_eq!(gallery.suggestions, ["content"]);
    let step = only(
        "    component: view.chart\n    bind: { items: [task], transform: [{ tf: tf.series_extract, x: titel, y: points }] }\n",
    );
    assert_eq!(step.message, "params.x: task has no field \"titel\"");
    assert_eq!(step.at.pack.as_deref(), Some("tf.series_extract"));
}

#[test]
fn what_names_its_own_columns_goes_unchecked() {
    // A transform's grid, a kind declaring no fields, and a value that is
    // no name (the schema refuses that one).
    assert_eq!(
        errors(
            "    component: view.table\n    bind: { items: [task], transform: [{ tf: tf.tabulate, columns: [title] }] }\n    props: { columns: [anything] }\n"
        ),
        vec![]
    );
    assert_eq!(
        errors(
            "    component: view.table\n    bind: { items: [tile] }\n    props: { columns: [anything] }\n"
        ),
        vec![]
    );
    let number =
        only("    component: view.table\n    bind: { items: [task] }\n    props: { columns: 3 }\n");
    assert_eq!(number.code, ErrorCode::SchemaViolation);
    let mixed = only(
        "    component: view.table\n    bind: { items: [task] }\n    props: { columns: [3] }\n",
    );
    assert_eq!(mixed.code, ErrorCode::SchemaViolation);
}
