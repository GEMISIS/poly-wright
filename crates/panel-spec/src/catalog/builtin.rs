//! The native catalog: today's widgets as view components, their editors
//! split into controller packs, and the six v1 transforms. The packs are in [`super::packs`].

use serde_json::{Value, json};

use super::{ComponentSpec, LayoutHints, TransformSpec, empty_object_schema};
use crate::shape::Shape;
use crate::spec::RegionShape::{self, *};

/// The shape of one mutation log entry, as a log binding resolves it.
pub fn log_entry() -> Shape {
    Shape::record([
        ("seq", Shape::Number),
        ("at", Shape::Text),
        ("actor", Shape::Any),
        ("origin", Shape::Any),
        ("mutation", Shape::Any),
    ])
}

/// An object schema with these string-or-other properties, closed.
pub(super) fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

/// A list of strings, for schemas.
pub(super) fn strings() -> Value {
    json!({"type": "array", "items": {"type": "string"}})
}

/// A component with these parts.
fn component(
    id: &str,
    summary: &str,
    accepts: Shape,
    props: Value,
    selectors: &[RegionShape],
    prefers_main: bool,
) -> ComponentSpec {
    ComponentSpec {
        id: id.to_owned(),
        summary: summary.to_owned(),
        accepts,
        props,
        selectors: selectors.to_vec(),
        hints: LayoutHints {
            min_width: if prefers_main { 320 } else { 200 },
            min_height: if prefers_main { 240 } else { 120 },
            prefers_main,
        },
    }
}

/// Any item.
pub(super) fn record() -> Shape {
    Shape::any_record()
}

/// Many items.
fn records() -> Shape {
    Shape::collection(record())
}

/// One of these shapes.
pub(super) fn one_of(shapes: Vec<Shape>) -> Shape {
    Shape::OneOf(shapes)
}

/// Why `component` takes no prop `prop` that a panel might well set, and
/// what to do instead; `None` for any other prop.
///
/// A tile map's legend (which value is which tile, which is empty) is the
/// data's own: its layout's `legend` member, or its item's `legend` field.
/// A panel's legend could only disagree with it, and painting would then
/// write values the project's code doesn't read: live run 7's repair set
/// `legend: {labels: hidden}`, and every painted cell became `"labels"`.
pub fn prop_note(component: &str, prop: &str) -> Option<&'static str> {
    match (component, prop) {
        ("view.tile_grid", "legend") => Some(
            "a tile map reads its legend from its data (the layout's `legend` member, or \
             the item's `legend` field), never from the panel: remove `legend`; which value \
             each cell holds follows the layout's own cells",
        ),
        _ => None,
    }
}

/// Every built-in component.
pub fn components() -> Vec<ComponentSpec> {
    let none = empty_object_schema;
    let fields = || object(json!({"fields": strings()}), &[]);
    vec![
        component(
            "view.field_grid",
            "Every field of one item as a form: enum dropdowns, ref pickers, sliders",
            record(),
            fields(),
            &[],
            false,
        ),
        component(
            "view.item_card",
            "One item as a compact card: title, key fields and its picture",
            record(),
            fields(),
            &[],
            false,
        ),
        component(
            "view.table",
            "Items (or a grid) as rows; columns may show part_status:<slot>; extensions keeps \
             only files of those types (a list of the code: [gd, tscn])",
            one_of(vec![records(), Shape::Grid]),
            object(json!({"columns": strings(), "extensions": strings()}), &[]),
            &[Subset],
            false,
        ),
        component(
            "view.gallery",
            "Items or pictures as thumbnails",
            one_of(vec![records(), Shape::collection(Shape::asset("image/*"))]),
            object(
                json!({
                    "caption": {"type": "string", "description": "The field each card is captioned with"},
                    "asset": {"type": "string", "description": "The slot whose pictures are shown"}
                }),
                &[],
            ),
            &[Subset],
            false,
        ),
        component(
            "view.text_doc",
            "Prose or code: a document, a text field, or a text file",
            one_of(vec![Shape::Document, record(), Shape::asset("text/*")]),
            object(
                json!({"field": {"type": "string"}, "language": {"type": "string"}}),
                &[],
            ),
            &[TextRange],
            true,
        ),
        component(
            "view.image_canvas",
            "A picture, zoomable, with its working-copy layers; a sprite sheet's cells outlined",
            Shape::asset("image/*"),
            object(
                json!({"grid": {"type": "boolean", "description": "Outline an animated sheet's frames from its index (default true)"}}),
                &[],
            ),
            &[Rect, Mask],
            true,
        ),
        component(
            "view.sprite_sheet",
            "A sprite sheet or a sprite's frames, as a strip",
            one_of(vec![
                Shape::asset("image/*"),
                records(),
                Shape::collection(Shape::asset("image/*")),
            ]),
            object(
                json!({"frame_width": {"type": "integer"}, "frame_height": {"type": "integer"}}),
                &[],
            ),
            &[Subset],
            false,
        ),
        component(
            "view.animation",
            "Frames played as an animation",
            one_of(vec![
                Shape::asset("image/*"),
                records(),
                Shape::collection(Shape::asset("image/*")),
            ]),
            object(
                json!({"fps": {"type": "number", "exclusiveMinimum": 0}}),
                &[],
            ),
            &[TimeRange],
            false,
        ),
        component(
            "view.tile_grid",
            "A tile map: each cell drawn as its tile set's tile, by its legend (see Tile maps)",
            one_of(vec![Shape::Grid, record()]),
            object(
                json!({
                    "cell_size": {"type": "integer", "minimum": 1},
                    "cells_from": {"type": "string", "description": "The field, or the part's member, holding the rows"},
                    "part": {"type": "string", "description": "The JSON part holding the grid (a level's layout file)"},
                    "tiles_via_link": {"type": "string", "description": "The link to the tile set (default tiles)"},
                    "tile_asset": {"type": "string", "description": "The tile set's slot of tile pictures (default: its first picture slot)"},
                    "tile_size": {"type": "integer", "minimum": 1, "description": "A tile's side in pixels when the set says none, for cutting an atlas"}
                }),
                &[],
            ),
            &[CellRange],
            true,
        ),
        component(
            "view.lanes",
            "Clips on lanes over time (a timeline)",
            one_of(vec![records(), record()]),
            none(),
            &[TimeRange],
            true,
        ),
        component(
            "view.graph",
            "Items and their links as a node graph",
            one_of(vec![records(), record()]),
            none(),
            &[NodeSet],
            true,
        ),
        component(
            "view.diagram",
            "A Mermaid diagram",
            one_of(vec![Shape::Document, Shape::asset("text/*")]),
            none(),
            &[NodeSet],
            true,
        ),
        component(
            "view.chart",
            "A line, bar or scatter chart",
            one_of(vec![Shape::Series, records(), Shape::Grid]),
            object(
                json!({"kind": {"enum": ["line", "bar", "scatter"]}, "x": {"type": "string"}, "y": strings()}),
                &[],
            ),
            &[],
            false,
        ),
        component(
            "view.audio",
            "A sound, with its waveform",
            Shape::asset("audio/*"),
            none(),
            &[TimeRange],
            false,
        ),
        component(
            "view.video",
            "A video",
            Shape::asset("video/*"),
            none(),
            &[TimeRange],
            true,
        ),
        component(
            "view.model3d",
            "A 3D model, orbitable",
            Shape::asset("model/*"),
            none(),
            &[],
            true,
        ),
        component(
            "view.tree",
            "Items (or files) as a collapsible tree; extensions keeps only files of those types",
            one_of(vec![records(), record()]),
            object(
                json!({"path": {"type": "string"}, "extensions": strings()}),
                &[],
            ),
            &[Subset],
            false,
        ),
        component(
            "view.log",
            "Mutation log entries, newest first",
            Shape::collection(log_entry()),
            none(),
            &[],
            false,
        ),
        component(
            "view.preview_frame",
            "A live view of the running product",
            Shape::Any,
            object(json!({"command": {"type": "string"}}), &[]),
            &[],
            true,
        ),
        component(
            "view.web",
            "The escape hatch: a web page from the project, with the bridge",
            Shape::Any,
            object(json!({"entry": {"type": "string"}}), &["entry"]),
            &[],
            true,
        ),
        component(
            "view.command",
            "A command item: its last runs and a Run button",
            record(),
            none(),
            &[],
            false,
        ),
        component(
            "view.agent_status",
            "An agent's state: ready, working, waiting on you",
            record(),
            none(),
            &[],
            false,
        ),
    ]
}

/// A transform with these parts.
fn transform(
    id: &str,
    summary: &str,
    input: Shape,
    output: Shape,
    heavy: bool,
    params: Value,
) -> TransformSpec {
    TransformSpec {
        id: id.to_owned(),
        summary: summary.to_owned(),
        input,
        output,
        heavy,
        params,
    }
}

/// Every built-in transform.
pub fn transforms() -> Vec<TransformSpec> {
    let image = || Shape::asset("image/*");
    let png = || Shape::asset("image/png");
    let size = json!({"type": "integer", "minimum": 1});
    vec![
        transform(
            "tf.tabulate",
            "Items as a table",
            records(),
            Shape::Grid,
            false,
            object(json!({"columns": strings()}), &[]),
        ),
        transform(
            "tf.image_regions",
            "The labelled regions of a picture, as rows",
            image(),
            Shape::collection(Shape::record([
                ("label", Shape::Text),
                ("x", Shape::Number),
                ("y", Shape::Number),
                ("w", Shape::Number),
                ("h", Shape::Number),
            ])),
            true,
            object(json!({"prompt": {"type": "string"}}), &[]),
        ),
        transform(
            "tf.ocr",
            "The text in a picture",
            image(),
            Shape::Document,
            true,
            empty_object_schema(),
        ),
        transform(
            "tf.transcribe",
            "The words in a recording",
            Shape::asset("audio/*"),
            Shape::Document,
            true,
            object(json!({"language": {"type": "string"}}), &[]),
        ),
        transform(
            "tf.thumbnail",
            "A small copy of a picture",
            image(),
            png(),
            false,
            object(json!({"size": size}), &[]),
        ),
        transform(
            "tf.sprite_frames_split",
            "A sprite sheet cut into its frames",
            image(),
            Shape::collection(png()),
            false,
            object(
                json!({"cols": size, "rows": size, "frame_width": size, "frame_height": size}),
                &[],
            ),
        ),
        transform(
            "tf.series_extract",
            "Two fields of many items as a series",
            records(),
            Shape::Series,
            false,
            object(
                json!({"x": {"type": "string"}, "y": {"type": "string"}}),
                &["x", "y"],
            ),
        ),
    ]
}
