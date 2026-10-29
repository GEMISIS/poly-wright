//! The built-in controller packs: today's editors split from their views,
//! plus selection, creation, running and the web bridge.

use serde_json::{Value, json};

use super::builtin::{named, named_list, object, one_of, record};
use super::{AppliesTo, PackSpec, SELECTION_FORMAT, empty_object_schema};
use crate::shape::Shape;
use crate::slice::MutationKind::{self, *};

/// A pack with these parts, attached to a component and writing no
/// selection (see [`standalone`] and [`selecting`]).
fn pack(
    id: &str,
    summary: &str,
    applies_to: &[&str],
    emits: &[MutationKind],
    requires: Option<Shape>,
    params: Value,
) -> PackSpec {
    PackSpec {
        id: id.to_owned(),
        summary: summary.to_owned(),
        applies_to: if applies_to.is_empty() {
            AppliesTo::Any
        } else {
            AppliesTo::Only(applies_to.iter().map(|id| (*id).to_owned()).collect())
        },
        standalone: false,
        emits: emits.to_vec(),
        emits_from_params: false,
        requires,
        params,
        writes_selection: false,
        selects_region: false,
        may_invoke: false,
        may_run: false,
    }
}

/// `pack`, also usable on its own as a header button.
fn standalone(mut pack: PackSpec) -> PackSpec {
    pack.standalone = true;
    pack
}

/// `pack`, asking agents to work.
fn invoking(mut pack: PackSpec) -> PackSpec {
    pack.may_invoke = true;
    pack
}

/// `pack`, asking to run commands.
fn running(mut pack: PackSpec) -> PackSpec {
    pack.may_run = true;
    pack
}

/// `pack`, writing a selection.
fn selecting(mut pack: PackSpec) -> PackSpec {
    pack.writes_selection = true;
    pack
}

/// `pack`, writing a region selection rather than items.
fn selecting_region(mut pack: PackSpec) -> PackSpec {
    pack.selects_region = true;
    selecting(pack)
}

/// The components whose items can be clicked to select them.
const BROWSE: [&str; 8] = [
    "view.table",
    "view.gallery",
    "view.tree",
    "view.graph",
    "view.diagram",
    "view.sprite_sheet",
    "view.lanes",
    "view.tile_grid",
];

/// The components with a region selector.
const REGIONS: [&str; 13] = [
    "view.image_canvas",
    "view.tile_grid",
    "view.text_doc",
    "view.audio",
    "view.video",
    "view.animation",
    "view.lanes",
    "view.table",
    "view.gallery",
    "view.graph",
    "view.diagram",
    "view.sprite_sheet",
    "view.tree",
];

/// The components that pan, zoom or pick.
const NAVIGABLE: [&str; 9] = [
    "view.image_canvas",
    "view.tile_grid",
    "view.graph",
    "view.diagram",
    "view.preview_frame",
    "view.table",
    "view.gallery",
    "view.tree",
    "view.sprite_sheet",
];

/// The `into` param schema, required or not.
fn into(required: bool) -> Value {
    let need: &[&str] = if required { &["into"] } else { &[] };
    object(json!({"into": {"type": "string"}}), need)
}

/// The `field` param schema: a field of the bound kind, of `format`.
fn field(format: &str, description: &str) -> Value {
    object(json!({"field": named(format, description)}), &[])
}

/// Every built-in pack.
pub fn packs() -> Vec<PackSpec> {
    let label = json!({"type": "string"});
    let none = empty_object_schema;
    let mut web_bridge = pack(
        "ctl.web_bridge",
        "Lets a web view propose mutations; the spec lists which in emits",
        &["view.web"],
        &[],
        None,
        object(
            json!({"emits": {"type": "array", "items": {"enum": MutationKind::ALL}}}),
            &["emits"],
        ),
    );
    web_bridge.emits_from_params = true;
    vec![
        selecting(pack(
            "ctl.navigate",
            "Pan, zoom and pick; with into: it writes the picked item to a selection",
            &NAVIGABLE,
            &[],
            None,
            into(false),
        )),
        pack(
            "ctl.field_edit",
            "Edit fields in place",
            &["view.field_grid", "view.item_card"],
            &[SetField, AddLink, RemoveLink],
            Some(record()),
            object(
                json!({"fields": named_list("field", "The fields it edits")}),
                &[],
            ),
        ),
        pack(
            "ctl.annotate",
            "Leave notes on an item or a region of it",
            &[],
            &[Annotate],
            None,
            none(),
        ),
        standalone(invoking(pack(
            "ctl.invoke",
            "Ask an agent: on a fixed item (a key, or a $selection) and slot, all it is fed \
             and may change, or on the bound item (a selection as its slice); a preset \
             prompt starts in one click, else it is asked first; pieces: add draws one more \
             of a slot's pictures",
            &[],
            &[],
            None,
            object(
                json!({
                    "agent": {"type": "string"},
                    "item": {"type": "string"},
                    "slot": {"type": "string"},
                    "slice": {"type": "string", "format": SELECTION_FORMAT},
                    "prompt": {"type": "string"},
                    "hint": {"type": "string"},
                    "label": label,
                    "halo": {"type": "number", "minimum": 0},
                    "pieces": {
                        "enum": ["remake", "missing", "add"],
                        "description": "With a slot of several pictures (a tile set's tiles): \
                                        remake each in place (default), only the missing, or \
                                        add one more"
                    }
                }),
                &["agent"],
            ),
        ))),
        pack(
            "ctl.arrange",
            "Drag to reorder or move (writes the order or position field)",
            &[
                "view.tile_grid",
                "view.graph",
                "view.gallery",
                "view.table",
                "view.lanes",
                "view.diagram",
            ],
            &[SetField],
            None,
            field(
                "field",
                "The order or position field it writes (default order)",
            ),
        ),
        pack(
            "ctl.text_edit",
            "Edit a document, a text field, or a project file's text",
            &["view.text_doc"],
            &[SetField, SetFileText],
            Some(one_of(vec![Shape::Document, record()])),
            field("field:text", "The text field it edits"),
        ),
        pack(
            "ctl.pixel_edit",
            "Paint on a working copy in layers; Save to file commits",
            &["view.image_canvas"],
            &[
                AddEditLayer,
                UpdateLayer,
                RemoveLayer,
                SetLayerVisibility,
                CommitAsset,
                DiscardWorkingCopy,
                RebaseWorkingCopy,
                ForkWorkingCopy,
            ],
            Some(Shape::asset("image/*")),
            none(),
        ),
        pack(
            "ctl.sprite_frames",
            "Add, remove, reorder and retime frames (a duplicate shares its frame's picture)",
            &["view.sprite_sheet", "view.animation"],
            &[SetField, AddLink, RemoveLink, CreateItem, SetAsset],
            None,
            object(
                json!({
                    "asset": named("part", "The frames' picture slot"),
                    "duration_field": named("field:number", "The frames' duration field (default duration_ms)"),
                    "order_field": named("field:number", "The frames' order field (default order)")
                }),
                &[],
            ),
        ),
        pack(
            "ctl.transport",
            "Play, pause and scrub",
            &[
                "view.animation",
                "view.audio",
                "view.video",
                "view.preview_frame",
                "view.lanes",
                "view.sprite_sheet",
            ],
            &[],
            None,
            none(),
        ),
        pack(
            "ctl.tile_paint",
            "Paint a tile map's cells with its tiles",
            &["view.tile_grid"],
            &[SetField, SetPartValue, StartPart],
            Some(one_of(vec![Shape::Grid, record()])),
            object(
                json!({
                    "field": named("field:rows", "With no part: the field holding the rows"),
                    "link": named("link", "The link to the tile set")
                }),
                &[],
            ),
        ),
        standalone(running(pack(
            "ctl.run",
            "Run the bound command (or the command param) after its approval",
            &["view.command", "view.preview_frame"],
            &[],
            None,
            object(json!({"command": {"type": "string"}, "label": label}), &[]),
        ))),
        web_bridge,
        selecting(pack(
            "ctl.select",
            "Clicking an item selects it into a declared selection",
            &BROWSE,
            &[],
            None,
            into(true),
        )),
        selecting_region(pack(
            "ctl.select_region",
            "Dragging selects a region into a declared region selection",
            &REGIONS,
            &[],
            None,
            into(true),
        )),
        standalone(selecting(pack(
            "ctl.create",
            "A New button: creates an item (duplicate-checked) and selects it",
            &[],
            &[CreateItem],
            None,
            object(
                json!({"kind": {"type": "string"}, "select": {"type": "string"}, "label": label}),
                &["kind"],
            ),
        ))),
    ]
}
