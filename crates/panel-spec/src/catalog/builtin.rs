//! The native catalog: today's widgets as view components, their editors
//! split into controller packs, and the six v1 transforms. The packs are in [`super::packs`].

use serde_json::{Value, json};

use super::{
    ComponentSpec, LEAD_COLUMN, LayoutHints, PROJECT_FILE_KEY, SECTION, SECTION_LABEL,
    SECTION_TITLE, SECTIONED, SECTIONS, TransformSpec, empty_object_schema,
};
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

/// A string naming something of the bound kind, its `format` one
/// [`super::Names`] reads (`field`, `field:number`, `part`, `link`).
pub(super) fn named(format: &str, description: &str) -> Value {
    json!({"type": "string", "format": format, "description": description})
}

/// A list of [`named`] strings.
pub(super) fn named_list(format: &str, description: &str) -> Value {
    json!({
        "type": "array",
        "items": {"type": "string", "format": format},
        "description": description
    })
}

/// `props`, an object schema, with the props that make a component a part
/// of an item's area ([`SECTION`], [`SECTION_TITLE`], [`SECTION_LABEL`]):
/// what an arrangement's `item` area compiles to, read by the panel's frame
/// and never by the view.
fn sectioned(mut props: Value) -> Value {
    let section = json!({
        "enum": SECTIONS,
        "description": "Set by an arrangement's item area: this is a part of one item's area, \
                        the parts drawn as one column that scrolls together. headed starts it \
                        under the item's name, first starts it with no name over it (its own \
                        fields say it), next carries it on"
    });
    let title = named(
        "field",
        "With section: headed, the field whose value names the item (default: its title)",
    );
    let label = json!({
        "type": "string",
        "minLength": 1,
        "description": "With section: what this part is called, said over it"
    });
    props["properties"][SECTION] = section;
    props["properties"][SECTION_TITLE] = title;
    props["properties"][SECTION_LABEL] = label;
    props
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
        props: match SECTIONED.contains(&id) {
            true => sectioned(props),
            false => props,
        },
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
/// A tile map's tiles (which name is which tile, and how a sheet is cut)
/// are its contracts', never a panel's: the map's cells name its tile
/// set's tiles, and the set's `tile_sheet@1` spec says their names and
/// their grid. A panel's legend or tile size could only disagree with them,
/// and painting would then write values the project's code doesn't read:
/// live run 7's repair set `legend: {labels: hidden}`, and every painted
/// cell became `"labels"`.
///
/// No component takes a title or heading of its own: the panel's `title`
/// names what it shows, and a tab's names each part of a panel with
/// several. Live run 10's writer spent two writes finding a table's
/// `title` refused, first in its props, then beside them.
pub fn prop_note(component: &str, prop: &str) -> Option<&'static str> {
    match (component, prop) {
        ("view.tile_grid", "legend" | "tile_size" | "tile_asset") => Some(
            "a tile map's tiles are its contracts' (its cells name the linked tile set's \
             tiles, cut by that set's tile_sheet@1 spec), never the panel's: remove it",
        ),
        (_, "title" | "heading") => Some(
            "a component has no title of its own: the panel's `title` names what it shows, \
             and where it shares the panel, put it in a tab, whose `title` heads it \
             (`{tabs: [{title: Files, content: files}, ...]}`)",
        ),
        _ => None,
    }
}

/// The languages a piece of code may say it is written in, each one the
/// renderer colors but the first, which is no language: plain text in the
/// fixed-width face. (A project file is read by its extension, whatever
/// that is.)
pub const CODE_LANGUAGES: [&str; 24] = [
    "text",
    "bash",
    "c",
    "cpp",
    "csharp",
    "css",
    "diff",
    "gdscript",
    "go",
    "haskell",
    "html",
    "java",
    "javascript",
    "json",
    "lua",
    "makefile",
    "markdown",
    "php",
    "python",
    "ruby",
    "rust",
    "sql",
    "xml",
    "yaml",
];

/// The prop of a form (`view.field_grid`, `view.item_card`) that says which
/// component each of its fields' pieces chose.
pub const FIELDS_SHOWN: &str = "shown";

/// The ways `view.text_doc` reads its text (its `format` prop), the
/// default first.
pub const TEXT_FORMATS: [&str; 3] = ["markdown", "plain", "screenplay"];

/// Every built-in component.
pub fn components() -> Vec<ComponentSpec> {
    let none = empty_object_schema;
    let fields = || {
        object(
            json!({
                "fields": named_list("field", "The fields shown, of the bound kind"),
                FIELDS_SHOWN: {
                    "type": "object",
                    "additionalProperties": {
                        "type": "object",
                        "properties": {
                            "component": {"type": "string", "minLength": 1},
                            "options": {"type": "object"}
                        },
                        "required": ["component"],
                        "additionalProperties": false
                    },
                    "description": "Set by an arrangement's item area: the component each \
                                    field's piece chose, by the field's name, with its options. \
                                    A field it leaves out is drawn by what its schema says"
                }
            }),
            &[],
        )
    };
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
            "Items (or a grid) as rows; columns may show part_status:<slot>, \
             part_length:<slot> (a sound's or clip's length) and a link's items by name; \
             extensions keeps only files of those types (the code's own); caption is a \
             constant note shown under the table",
            one_of(vec![records(), Shape::Grid]),
            object(
                json!({
                    "columns": named_list(
                        "column",
                        "The bound kind's fields and links, key, kind, title, \
                         part_status:<slot> or part_length:<slot>"
                    ),
                    LEAD_COLUMN: named(
                        "column",
                        "The column that says which item each row is, when none is its key or \
                         title: no title is put in front of it"
                    ),
                    "extensions": strings(),
                    "caption": {
                        "type": "string",
                        "minLength": 1,
                        "pattern": "\\S",
                        "maxLength": 300,
                        "description": "A constant note shown under the table, such as what it \
                                        could not include: not a field, never computed"
                    }
                }),
                &[],
            ),
            &[Subset],
            false,
        ),
        component(
            "view.gallery",
            "Items or pictures as thumbnails; bound to one item's picture slot, its tile \
             sheet's tiles or its pictures",
            one_of(vec![
                records(),
                Shape::collection(Shape::asset("image/*")),
                Shape::asset("image/*"),
            ]),
            object(
                json!({
                    "caption": named("field", "The field each card is captioned with"),
                    "asset": named(
                        "part",
                        "The slot whose pictures are shown, of items; one item's is its binding's"
                    ),
                    super::GALLERY_CARDS: {
                        "enum": super::GALLERY_CARD_WAYS,
                        "description": "Bound to items: items is one card an item, its \
                                        picture over its name (a list); pictures (the default) \
                                        one for each picture or tile of each item's slot (a \
                                        palette)"
                    }
                }),
                &[],
            ),
            &[Subset],
            false,
        ),
        component(
            "view.text_doc",
            "Prose, a screenplay or code: a document, a text field, or a text file; headed by \
             its field's name, and empty it says what to write",
            one_of(vec![Shape::Document, record(), Shape::asset("text/*")]),
            object(
                json!({
                    "field": named("field:text", "The text field shown"),
                    "language": {
                        "type": "string",
                        "description": "Code in this language: shown in mono, as written"
                    },
                    "format": {
                        "enum": TEXT_FORMATS,
                        "description": "How its text reads: markdown (default), plain (as \
                                        written), or screenplay (plain screenplay text laid \
                                        out as a script page: INT./EXT. scene headings, a \
                                        character's name in capitals over what they say, \
                                        transitions ending TO:)"
                    },
                    "hint": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": 200,
                        "description": "What its empty text says to write (default: the \
                                        field's own hint in its kind)"
                    },
                    "rows": {
                        "type": "object",
                        "properties": {
                            "min": {"type": "integer", "minimum": 1},
                            "max": {"type": "integer", "minimum": 1}
                        },
                        "additionalProperties": false,
                        "description": "How many lines tall the box it is written in is, \
                                        where it has no pane of its own to fill: it starts at \
                                        min and grows to max, then scrolls (default 4 to 14)"
                    }
                }),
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
                json!({"state": {"type": "string", "description": "The state shown first, by name"}}),
                &[],
            ),
            &[Subset],
            false,
        ),
        component(
            "view.animation",
            "Frames played as an animation; with show, the sheet they are cut from too",
            one_of(vec![
                Shape::asset("image/*"),
                records(),
                Shape::collection(Shape::asset("image/*")),
            ]),
            object(
                json!({
                    "state": {"type": "string", "description": "The state played first, by name"},
                    super::FRAMES_SHOW: {
                        "enum": super::FRAMES_SHOWN,
                        "description": "play (default): the frames played; sheet: the sheet as \
                                        it is, each frame's cell outlined; both: the sheet over \
                                        the frames played"
                    }
                }),
                &[],
            ),
            &[TimeRange],
            false,
        ),
        component(
            "view.tile_set",
            "One item's tile sheet as its named tiles, cut by its tile_sheet@1 spec",
            Shape::asset("image/*"),
            none(),
            &[],
            false,
        ),
        component(
            "view.tile_grid",
            "A tile map: a tile_map@1 part (or a field of rows), cells drawn as its tile set's tiles (see Tile maps)",
            one_of(vec![Shape::Grid, record()]),
            object(
                json!({
                    "cell_size": {"type": "integer", "minimum": 1},
                    "cells_from": named("field:rows", "With no part: the item field holding the rows (default cells)"),
                    "part": named("part", "The tile_map@1 part holding the map (a level's layout)"),
                    "tiles_via_link": named("link", "The link to the tile set (default: the map spec's tileset)")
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
            "A Mermaid diagram, drawn; with ctl.text_edit, its source to write beside it",
            one_of(vec![Shape::Document, record(), Shape::asset("text/*")]),
            object(
                json!({"field": named("field:text", "The text field drawn")}),
                &[],
            ),
            &[NodeSet],
            true,
        ),
        component(
            "view.chart",
            "A line, bar, scatter or area chart of items' number fields, in x's order when \
             that is a number; or of a CSV file's number columns",
            one_of(vec![
                Shape::Series,
                records(),
                Shape::asset("text/csv"),
                Shape::asset("text/tab-separated-values"),
            ]),
            object(
                json!({
                    "kind": {"enum": ["line", "bar", "scatter", "area"]},
                    "x": named(
                        "field",
                        "The field along the x axis (default: what each item is called)"
                    ),
                    "y": named_list(
                        "field:number",
                        "The number fields plotted, a series each (default: the first there is)"
                    )
                }),
                &[],
            ),
            &[],
            false,
        ),
        component(
            "view.board",
            "Items as cards in columns, one for each value of a choice field (by); with \
             ctl.field_edit a card drags to another column, which sets the field, and with \
             ctl.arrange to another place in its own",
            records(),
            object(
                json!({
                    "by": named("field", "The choice field whose values are the columns"),
                    "caption": named("field", "The field each card is called by (default: its title)"),
                    "fields": named_list("field", "The fields shown on each card, under its name"),
                    "order": named(
                        "field:number",
                        "The number field the cards of a column are ordered by"
                    )
                }),
                &["by"],
            ),
            &[],
            true,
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
                json!({
                    "path": named("field:text", "The field holding each item's path"),
                    "extensions": strings()
                }),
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
            "The escape hatch: a web page the project already has, with the bridge; a panel run never makes the page",
            Shape::Any,
            object(
                json!({"entry": {"type": "string", PROJECT_FILE_KEY: true}}),
                &["entry"],
            ),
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
        component(
            "view.table_file",
            "A CSV or TSV file as a table of its rows, with a chart of its number columns",
            one_of(vec![
                Shape::asset("text/csv"),
                Shape::asset("text/tab-separated-values"),
            ]),
            object(
                json!({
                    "label": {
                        "type": "string",
                        "description": "What the file is called (default: its slot, as words)"
                    },
                    "header": {
                        "enum": ["yes", "no"],
                        "description": "Whether the first row names the columns (default yes)"
                    },
                    "start": {
                        "enum": ["table", "chart"],
                        "description": "What it opens on (default table)"
                    }
                }),
                &[],
            ),
            &[],
            true,
        ),
        component(
            "view.document",
            "A PDF to read, a page at a time; where its pages can't be drawn, the plain file",
            Shape::asset("application/pdf"),
            object(
                json!({"label": {
                    "type": "string",
                    "description": "What the file is called (default: its slot, as words)"
                }}),
                &[],
            ),
            &[],
            true,
        ),
        component(
            "view.file",
            "Any file no other view shows: its name, type and size, a text file's first \
             lines, and an Open button for the app that reads it",
            Shape::asset("*/*"),
            object(
                json!({"label": {
                    "type": "string",
                    "description": "What the file is called (default: its slot, as words)"
                }}),
                &[],
            ),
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
            object(
                json!({"columns": named_list("field", "The fields tabulated")}),
                &[],
            ),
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
                json!({
                    "x": named("field", "The field along the axis"),
                    "y": named("field:number", "The number field")
                }),
                &["x", "y"],
            ),
        ),
    ]
}
