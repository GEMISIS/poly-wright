use panel_spec::arrange::{self, Group};
use serde_json::{Value, json};

use super::*;
use crate::fields::{self, FieldKind};
use crate::packs::Select;
use crate::views::Table;

/// The views this crate still draws that no described component is drawn
/// by: an old panel file may name them, and an arrangement can't ask for
/// them. A view leaves this list when a component is described for it.
const KEPT_FOR_OLD_FILES: [&str; 4] = [
    "view.agent_status",
    "view.chart",
    "view.command",
    "view.sprite_sheet",
];

/// The packs a described component carries as part of how it behaves
/// (picking, dragging into order, panning, playing, editing in place): compiling attaches them,
/// and nobody chooses them.
const BEHAVIOURS: [&str; 6] = [
    "ctl.arrange",
    "ctl.field_edit",
    "ctl.navigate",
    "ctl.select",
    "ctl.text_edit",
    "ctl.transport",
];

/// The packs this crate still has that no arrangement compiles to: an old
/// panel file may name them. A pack leaves this list when a component is
/// described for it, or carries it.
const PACKS_FOR_OLD_FILES: [&str; 4] = [
    "ctl.annotate",
    "ctl.pixel_edit",
    "ctl.select_region",
    "ctl.tile_paint",
];

#[test]
fn an_empty_registry_draws_nothing_and_a_builtin_one_draws_this_crates_views_and_packs() {
    let empty = Registry::new();
    assert!(empty.view("view.table").is_none());
    assert!(empty.pack("ctl.select").is_none());
    assert!(empty.view_ids().is_empty() && empty.pack_ids().is_empty());
    let builtin = Registry::builtin();
    assert_eq!(builtin.view("view.table").unwrap().id(), "view.table");
    assert_eq!(builtin.pack("ctl.select").unwrap().id(), "ctl.select");
    assert_eq!(builtin.view_ids().len(), 25);
    assert_eq!(builtin.pack_ids().len(), 14);
}

#[test]
fn another_crate_adds_its_own_by_catalog_id() {
    let mut registry = Registry::new();
    registry.add_view(Box::new(Table));
    registry.add_pack(Box::new(Select));
    assert_eq!(registry.view_ids(), ["view.table"]);
    assert_eq!(registry.pack_ids(), ["ctl.select"]);
    // Adding again replaces, never doubles.
    registry.add_view(Box::new(Table));
    assert_eq!(registry.view_ids().len(), 1);
}

#[test]
fn a_missing_id_falls_back_to_something_that_does_nothing() {
    let registry = Registry::new();
    assert_eq!(registry.view_or_none("view.nothing").id(), "");
    assert_eq!(registry.pack_or_none("ctl.nothing").id(), "");
    let builtin = Registry::builtin();
    assert_eq!(builtin.view_or_none("view.table").id(), "view.table");
    assert_eq!(builtin.pack_or_none("ctl.select").id(), "ctl.select");
}

#[test]
fn every_renderer_has_a_described_component_and_every_component_a_renderer() {
    let builtin = Registry::builtin();
    let (views, packs) = (builtin.view_ids(), builtin.pack_ids());
    let drawn = arrange::drawn();
    // What a described component is drawn by is drawn here.
    for id in &drawn {
        assert!(
            views.contains(id) || packs.contains(id),
            "{id} draws a described component and has no renderer"
        );
    }
    // A view drawn here is what some described component is drawn by, or
    // one kept for old panel files, never both.
    for view in &views {
        let described = drawn.contains(view);
        let kept = KEPT_FOR_OLD_FILES.contains(view);
        assert!(
            described != kept,
            "{view}: described {described}, kept for old files {kept}; describe a component \
             for it in panel-spec's arrange/described, or list it once"
        );
    }
    for kept in KEPT_FOR_OLD_FILES {
        assert!(views.contains(&kept), "{kept} is no view any more");
    }
    // A pack is a described button, a behaviour compiling attaches, or
    // one kept for old panel files: exactly one of the three.
    for pack in &packs {
        let places = [
            drawn.contains(pack),
            BEHAVIOURS.contains(pack),
            PACKS_FOR_OLD_FILES.contains(pack),
        ];
        let listed = places.iter().filter(|listed| **listed).count();
        assert_eq!(listed, 1, "{pack}: {places:?}");
    }
    for listed in BEHAVIOURS.iter().chain(&PACKS_FOR_OLD_FILES) {
        assert!(packs.contains(listed), "{listed} is no pack any more");
    }
}

/// A schema property a piece shown by the component `id` is kept as,
/// where the component is a field of the item's form.
fn property(id: &str) -> Value {
    match id {
        "text.line" => json!({"type": "string"}),
        "text.area" => json!({"type": "string", "format": "textarea"}),
        "text.list" => json!({"type": "array", "items": {"type": "string"}}),
        "choice" => json!({"enum": ["draft", "final"]}),
        "tags" => json!({"type": "array", "items": {"enum": ["new", "old"]}}),
        "number" => json!({"type": "number"}),
        "toggle" => json!({"type": "boolean"}),
        "date" => json!({"type": "string", "format": "date"}),
        "color" => json!({"type": "string", "format": "color"}),
        "url" => json!({"type": "string", "format": "uri"}),
        "link" => json!({"type": "string", "format": "ref:note"}),
        "rows" => json!({
            "type": "array",
            "items": {"type": "object", "properties": {"name": {"type": "string"}}}
        }),
        "data" => json!({}),
        other => panic!("{other} is drawn in the form: give it a sample property here"),
    }
}

#[test]
fn every_component_drawn_in_the_form_has_a_widget_there() {
    let form = "view.field_grid";
    let pieces = arrange::grouped(Group::Piece);
    let in_form: Vec<_> = pieces.iter().filter(|info| info.draws == form).collect();
    assert_eq!(in_form.len(), 13);
    // The form knows each by the id a piece chooses, and no other.
    let mut ids: Vec<&str> = in_form.iter().map(|info| info.id).collect();
    let mut known = fields::FORM_COMPONENTS.to_vec();
    ids.sort_unstable();
    known.sort_unstable();
    assert_eq!(ids, known);
    for info in in_form {
        let property = property(info.id);
        // The property is data the component is the first to show.
        let data = panel_spec::piece::data_type(&property);
        assert_eq!(arrange::candidates(&data)[0].id, info.id);
        let schema = json!({"type": "object", "properties": {"piece": property}});
        let fields = fields::from_schema(&schema);
        assert_eq!(fields.len(), 1, "{}", info.id);
        // Only `data` is shown as it is; every other has a widget of its
        // own, and the two long and short texts differ.
        let plain = fields[0].kind == FieldKind::Unsupported;
        assert_eq!(plain, info.id == "data", "{}", info.id);
        assert_eq!(fields[0].multiline, info.id == "text.area", "{}", info.id);
        // Chosen by its id, it is the same widget, told which it is.
        let mut chosen = fields.clone();
        fields::choose(&mut chosen, Some(&json!({"piece": {"component": info.id}})));
        let told = chosen[0].shown.take().map(|shown| shown.component);
        assert_eq!(told.as_deref(), Some(info.id));
        assert_eq!(chosen, fields, "{}", info.id);
    }
}
