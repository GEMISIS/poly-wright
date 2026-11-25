//! Tests for the catalog: the built-in set is complete and consistent, and
//! hosts can extend it.

use serde_json::json;

use super::*;
use crate::schema;

/// The ids the plan's catalog table and additions name.
const COMPONENTS: [&str; 27] = [
    "view.field_grid",
    "view.item_card",
    "view.table",
    "view.gallery",
    "view.text_doc",
    "view.image_canvas",
    "view.sprite_sheet",
    "view.animation",
    "view.tile_set",
    "view.tile_grid",
    "view.lanes",
    "view.graph",
    "view.diagram",
    "view.chart",
    "view.audio",
    "view.video",
    "view.model3d",
    "view.tree",
    "view.log",
    "view.preview_frame",
    "view.web",
    "view.command",
    "view.agent_status",
    "view.file",
    "view.board",
    "view.table_file",
    "view.document",
];

const PACKS: [&str; 15] = [
    "ctl.navigate",
    "ctl.field_edit",
    "ctl.annotate",
    "ctl.invoke",
    "ctl.arrange",
    "ctl.text_edit",
    "ctl.pixel_edit",
    "ctl.transport",
    "ctl.tile_paint",
    "ctl.run",
    "ctl.web_bridge",
    "ctl.select",
    "ctl.select_region",
    "ctl.create",
    "ctl.copy",
];

const TRANSFORMS: [&str; 7] = [
    "tf.tabulate",
    "tf.image_regions",
    "tf.ocr",
    "tf.transcribe",
    "tf.thumbnail",
    "tf.sprite_frames_split",
    "tf.series_extract",
];

#[test]
fn the_builtin_catalog_is_complete_and_consistent() {
    let catalog = Catalog::builtin();
    let mut want: Vec<&str> = COMPONENTS.to_vec();
    want.sort_unstable();
    assert_eq!(
        catalog
            .components
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        want
    );
    let mut want: Vec<&str> = PACKS.to_vec();
    want.sort_unstable();
    assert_eq!(
        catalog.packs.keys().map(String::as_str).collect::<Vec<_>>(),
        want
    );
    let mut want: Vec<&str> = TRANSFORMS.to_vec();
    want.sort_unstable();
    assert_eq!(
        catalog
            .transforms
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        want
    );
    for component in catalog.components.values() {
        assert_eq!(schema::check(&component.props), Ok(()), "{}", component.id);
    }
    for pack in catalog.packs.values() {
        assert_eq!(schema::check(&pack.params), Ok(()), "{}", pack.id);
        if let AppliesTo::Only(ids) = &pack.applies_to {
            for id in ids {
                assert!(catalog.component(id).is_some(), "{} names {id}", pack.id);
            }
        }
        if pack.selects_region {
            assert!(pack.writes_selection, "{}", pack.id);
        }
    }
    for transform in catalog.transforms.values() {
        assert_eq!(schema::check(&transform.params), Ok(()), "{}", transform.id);
    }
    let region_pack = catalog.pack("ctl.select_region").unwrap();
    for component in catalog.components.values() {
        assert_eq!(
            region_pack.applies_to.includes(&component.id),
            !component.selectors.is_empty(),
            "{}",
            component.id
        );
    }
}

#[test]
fn lookups_and_near_names() {
    let catalog = Catalog::builtin();
    assert!(catalog.transform("tf.ocr").unwrap().heavy);
    assert!(catalog.transform("nope").is_none());
    assert_eq!(catalog.near_components("view.tabel")[0], "view.table");
    assert_eq!(catalog.near_packs("ctl.selct")[0], "ctl.select");
    assert_eq!(catalog.near_transforms("tf.orc"), vec!["tf.ocr"]);
    let for_canvas: Vec<&str> = catalog
        .packs_for("view.image_canvas")
        .iter()
        .map(|p| p.id.as_str())
        .collect();
    assert!(for_canvas.contains(&"ctl.pixel_edit"));
    assert!(!for_canvas.contains(&"ctl.field_edit"));
}

#[test]
fn effective_emits() {
    let catalog = Catalog::builtin();
    let field_edit = catalog.pack("ctl.field_edit").unwrap();
    assert_eq!(
        field_edit.effective_emits(&PackRef::new("ctl.field_edit")),
        vec![
            MutationKind::SetField,
            MutationKind::AddLink,
            MutationKind::RemoveLink
        ]
    );
    let bridge = catalog.pack("ctl.web_bridge").unwrap();
    let mut attached = PackRef::new("ctl.web_bridge");
    attached
        .params
        .insert("emits".into(), json!(["SetField", "Bogus", "Annotate"]));
    assert_eq!(
        bridge.effective_emits(&attached),
        vec![MutationKind::SetField, MutationKind::Annotate]
    );
    assert_eq!(
        bridge.effective_emits(&PackRef::new("ctl.web_bridge")),
        vec![]
    );
}

#[test]
fn hosts_extend_and_describe() {
    let mut catalog = Catalog::builtin();
    let extra: Catalog = serde_json::from_value(json!({
        "components": {"view.custom": {"id": "view.custom", "summary": "s", "accepts": "text"}},
        "packs": {"ctl.custom": {"id": "ctl.custom", "summary": "s", "applies_to": {"only": ["view.custom"]}}},
        "transforms": {"tf.custom": {"id": "tf.custom", "summary": "s", "input": "text", "output": "document"}}
    }))
    .unwrap();
    catalog.extend(extra);
    assert_eq!(
        catalog.component("view.custom").unwrap().props,
        empty_object_schema()
    );
    assert!(
        catalog
            .pack("ctl.custom")
            .unwrap()
            .applies_to
            .includes("view.custom")
    );
    assert!(
        !catalog
            .pack("ctl.custom")
            .unwrap()
            .applies_to
            .includes("view.table")
    );
    let described = catalog.describe();
    assert_eq!(described["components"].as_array().unwrap().len(), 28);
    let table = described["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "view.table")
        .unwrap();
    assert_eq!(
        table["accepts"],
        json!({"one_of": [{"collection": {"record": {}}}, "grid"]})
    );
    assert_eq!(table["selectors"], json!(["subset"]));
    let describe = describe_catalog();
    assert_eq!(describe["packs"].as_array().unwrap().len(), 15);
    assert!(
        describe.get("transforms").is_none(),
        "no transform is offered"
    );
    assert_eq!(
        Catalog::builtin().transforms.len(),
        7,
        "a saved one still checks"
    );
    let pixel = describe["packs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "ctl.pixel_edit")
        .unwrap();
    assert_eq!(pixel["emits"][0], json!("AddEditLayer"));
    assert_eq!(log_entry_shape().field_names().len(), 5);
}

#[test]
fn names_are_read_from_a_propertys_format() {
    let of = |schema: serde_json::Value| Names::of(&schema);
    assert_eq!(of(json!({"format": "field"})), Some(Names::Field(None)));
    assert_eq!(
        of(json!({"items": {"format": "field:number"}})),
        Some(Names::Field(Some(FieldSort::Number)))
    );
    assert_eq!(
        of(json!({"format": "field:text"})),
        Some(Names::Field(Some(FieldSort::Text)))
    );
    assert_eq!(
        of(json!({"format": "field:rows"})),
        Some(Names::Field(Some(FieldSort::Rows)))
    );
    assert_eq!(of(json!({"format": "column"})), Some(Names::Column));
    assert_eq!(of(json!({"format": "part"})), Some(Names::Part));
    assert_eq!(of(json!({"format": "link"})), Some(Names::Link));
    // Anything else names nothing of the kind.
    for other in ["selection", "field:colour", "part:image", "date"] {
        assert_eq!(of(json!({"format": other})), None, "{other}");
    }
    assert_eq!(of(json!({"type": "string"})), None);
    assert_eq!(FieldSort::Rows.name(), "rows");
    // The built-in props and params that name a field say so.
    let catalog = Catalog::builtin();
    let marked = |schema: &Value, key: &str| Names::of(&schema["properties"][key]);
    assert!(marked(&catalog.component("view.table").unwrap().props, "columns").is_some());
    assert!(marked(&catalog.pack("ctl.arrange").unwrap().params, "field").is_some());
    assert!(marked(&catalog.transform("tf.tabulate").unwrap().params, "columns").is_some());
}

#[test]
fn only_the_packs_whose_controls_act_on_what_a_view_shows_say_so() {
    let catalog = Catalog::builtin();
    let acting: Vec<&str> = PACKS
        .iter()
        .copied()
        .filter(|id| catalog.pack(id).is_some_and(|pack| pack.acts_on_view))
        .collect();
    assert_eq!(acting, ["ctl.navigate", "ctl.pixel_edit", "ctl.transport"]);
}

#[test]
fn the_props_that_name_a_project_file_are_marked_in_the_catalog() {
    let catalog = Catalog::builtin();
    let marked: Vec<(&str, Vec<&str>)> = catalog
        .components
        .values()
        .map(|component| (component.id.as_str(), component.project_files()))
        .filter(|(_, files)| !files.is_empty())
        .collect();
    assert_eq!(marked, [("view.web", vec!["entry"])]);
}
