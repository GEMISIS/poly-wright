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
        acts_on_view: false,
        may_invoke: false,
        may_run: false,
    }
}

/// `pack`, also usable on its own as a header button.
fn standalone(mut pack: PackSpec) -> PackSpec {
    pack.standalone = true;
    pack
}

/// `pack`, whose controls act on what its component shows.
fn on_view(mut pack: PackSpec) -> PackSpec {
    pack.acts_on_view = true;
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
const BROWSE: [&str; 10] = [
    "view.board",
    "view.chart",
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
const NAVIGABLE: [&str; 10] = [
    "view.image_canvas",
    "view.animation",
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

/// A copy's list of what to carry of one sort: with any of the three
/// given, only what they name is carried (`"*"` names all of its sort).
fn carried(what: &str) -> Value {
    json!({
        "type": "array",
        "items": {"type": "string"},
        "description": format!(
            "{what}; with none of fields, parts and links given, everything is carried"
        )
    })
}

/// A copy's renames of one sort: the copied item's name to the target's.
fn renames() -> Value {
    json!({"type": "object", "additionalProperties": {"type": "string"}})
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
        on_view(selecting(pack(
            "ctl.navigate",
            "Pan, zoom and pick; with into: it writes the picked item to a selection",
            &NAVIGABLE,
            &[],
            None,
            into(false),
        ))),
        pack(
            "ctl.field_edit",
            "Edit fields in place; on a board, by dragging a card to another column",
            &["view.field_grid", "view.item_card", "view.board"],
            &[SetField, AddLink, RemoveLink],
            // One item's fields, or a board's items.
            Some(one_of(vec![record(), Shape::collection(record())])),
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
            "Ask an agent in one click: on a fixed item (a key, or a $selection) and slot, all \
             it is fed and may change, or on the bound item (a selection as its slice); its \
             prompt is a Mustache template ({{item.title}}, {{#x}}...{{/x}}, {{^x}}...{{/x}}) \
             rendered from the item, the selections and the other components when pressed; \
             pieces: add draws one more of a slot's pictures; input: a request box above \
             the button, what the user types going where the prompt says {{input}}",
            &[],
            &[],
            None,
            object(
                json!({
                    "agent": {"type": "string"},
                    "item": {"type": "string"},
                    "slot": {"type": "string"},
                    "slice": {"type": "string", "format": SELECTION_FORMAT},
                    "copy": {
                        "type": "string",
                        "description": "An item copied for the agent, a key or a $selection: \
                                        what its prompt says to place elsewhere (into a new \
                                        item, onto another, of another kind), never what the \
                                        run changes"
                    },
                    "prompt": {
                        "type": "string",
                        "description": "A Mustache template: {{item.<field>}}, {{items}}, \
                                        {{selection.<name>.<field>}}, {{slot.<name>.<field>}}; \
                                        {{#x}}...{{/x}} when x is set, {{^x}}...{{/x}} when it isn't; \
                                        {{input}} is what the user typed, with input:"
                    },
                    "input": {
                        "type": "object",
                        "description": "A request box above the button: the user types what \
                                        they want and the prompt holds it at {{input}}. For a \
                                        request the user words each time (ask the coder for a \
                                        change), where fixed buttons could only offer what \
                                        was foreseen. Put it on a component in a slot, never \
                                        in the header",
                        "properties": {
                            "placeholder": {
                                "type": "string",
                                "description": "What the empty box says (default: Describe \
                                                what you want)"
                            },
                            "multiline": {
                                "type": "boolean",
                                "description": "Several lines (default true); false is one \
                                                line, sent with Enter"
                            },
                            "optional": {
                                "type": "boolean",
                                "description": "The button also works with nothing typed \
                                                (default false); write the prompt with \
                                                {{#input}}...{{/input}}"
                            }
                        },
                        "additionalProperties": false
                    },
                    "label": label,
                    "tip": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": 200,
                        "description": "A line shown on hover, such as who does the work \
                                        when the label says what is done"
                    },
                    "halo": {"type": "number", "minimum": 0},
                    "status": {
                        "type": "boolean",
                        "description": "Also say beside the button where its agent stands \
                                        while the button's own work is not going: working on \
                                        another task, waiting on you, how its last task ended"
                    },
                    "pieces": {
                        "enum": ["remake", "missing", "add"],
                        "description": "With a slot of several pictures (a tile set's tiles): \
                                        remake each in place (default), only the missing, or \
                                        add one more"
                    }
                }),
                &["agent", "prompt"],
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
                "view.board",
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
            "Edit a document, a text field, a diagram's source, or a project file's text",
            &["view.text_doc", "view.diagram"],
            &[SetField, SetFileText],
            Some(one_of(vec![Shape::Document, record()])),
            field(
                "field:text",
                "The text field it edits and its document shows (default: the document's field)",
            ),
        ),
        on_view(pack(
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
        )),
        on_view(pack(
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
        )),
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
            "A New button: creates an item (duplicate-checked) and selects it; with link: \
             $selection.link, on the part bound to that, it also links the picked item to it, \
             and shows while that link takes one more; with links: {link: $selection}, on a \
             list of the items whose link is the picked one, the new item points at it too",
            &[],
            &[CreateItem, AddLink],
            None,
            object(
                json!({
                    "kind": {"type": "string"},
                    "select": {"type": "string"},
                    "label": label,
                    "link": {
                        "type": "string",
                        "description": "$selection.link: the new item is what the picked item \
                                        links to by that link, for a part bound to the same"
                    },
                    "links": {
                        "type": "object",
                        "additionalProperties": {"type": "string"},
                        "description": "The new item's own links, each to a $selection's item \
                                        ({beat: $beat}), for a list bound to items: [kind, {beat: \
                                        $beat}]; the button shows while each has an item picked"
                    }
                }),
                &["kind"],
            ),
        ))),
        standalone(selecting(pack(
            "ctl.copy",
            "A Duplicate button, with no agent run: copies an item (item: a key or a $selection) \
             with its fields, links and its parts' files into a new item of its own name, selected \
             into select; onto: copies onto an item there is; kind: the new item's kind, when \
             another; fields, parts, links: carry only those; map: their names on the target; \
             rows: true, on a table or a gallery, puts it in each row's menu instead",
            &[],
            &[CopyItem],
            None,
            copy_params(json!({
                "item": {
                    "type": "string",
                    "description": "The item copied: a key (kind/id) or a $selection"
                },
                super::COPY_ROWS: {
                    "enum": [true],
                    "description": "In place of item: each row's own menu (a right click) \
                                    offers Duplicate for that row"
                },
                "onto": {
                    "type": "string",
                    "description": "The item copied onto, a key or a $selection; a new \
                                    item is made without it"
                },
                "kind": {
                    "type": "string",
                    "description": "The new item's kind, when it is not the copied item's"
                },
                "fields": carried("The fields carried"),
                "parts": carried("The parts carried, by slot"),
                "links": carried("The links carried"),
                "map": object(
                    json!({"fields": renames(), "parts": renames(), "links": renames()}),
                    &[],
                ),
                "select": {"type": "string"},
                "label": label
            })),
        ))),
    ]
}

/// The copy pack's params schema over `properties`: what it copies is
/// named one way, by `item` or by `rows`.
fn copy_params(properties: Value) -> Value {
    let mut schema = object(properties, &[]);
    schema["anyOf"] = json!([{"required": ["item"]}, {"required": [super::COPY_ROWS]}]);
    schema
}
