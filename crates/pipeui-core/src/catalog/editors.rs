//! The editing primitives a panel composes into editors: the document
//! elements `raster`, `animation`, `tile_grid` and `lanes`, and the pickers
//! `swatches`, `segmented` and `layer_list`. A document element edits its document
//! natively, with the tool it is given and the ops it is sent, keeps its
//! own undo, and emits `change`, `save`, `dirty`, `can_undo` and
//! `can_redo`; buttons and pickers around it drive it through pipes.

use super::baseline::{IMAGE_MIMES, SUBJECT_PORT, port, prop, required};
use super::{Children, ElementSpec, PortSpec, PropSpec, PropType, Surface};
use crate::payload::PortMode::{Event, Value};
use crate::wellknown::{EVENT, FILE_REF, FILES};

const ANY: &[&str] = &["*/*"];
const JSON: &[&str] = &["application/json"];
const PNG: &[&str] = &["image/png"];
const EVENTS: &[&str] = &[EVENT];
/// An atlas: one picture cut into cells, or a list of pictures, one per
/// cell.
const ATLAS: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    FILE_REF,
    FILES,
];

const OPS: PortSpec = port(
    "ops",
    JSON,
    Event,
    "Ops (Editor documents); one batch, one undo step.",
);
const UNDO: PortSpec = port("undo", ANY, Event, "Undo.");
const REDO: PortSpec = port("redo", ANY, Event, "Redo.");
const SAVE_IN: PortSpec = port("save", ANY, Event, "Emit save.");
const SAVE_JSON: PortSpec = port("save", JSON, Event, "The document, on save or Cmd/Ctrl+S.");
const CHANGE_JSON: PortSpec = port("change", JSON, Event, "The document, after each edit.");
const DIRTY: PortSpec = port("dirty", JSON, Value, "Unsaved edits?");
const CAN_UNDO: PortSpec = port("can_undo", JSON, Value, "For an Undo button's enabled.");
const CAN_REDO: PortSpec = port("can_redo", JSON, Value, "For a Redo button's enabled.");
const POINTER: PortSpec = port(
    "pointer",
    EVENTS,
    Event,
    "down, drag (per cell), up, click (secondary); hit {x, y, button}: for custom tools.",
);
const VALUE_DOC: PortSpec = port(
    "value",
    JSON,
    Value,
    "The document; with unsaved edits, Reload is offered.",
);
const LABEL: PropSpec = prop("label", PropType::String, "Its name, for screen readers.");
const NAMED: PropSpec = required("label", PropType::String, "Its name.");
const HEIGHT: PropSpec = prop(
    "height",
    PropType::Integer {
        min: 120,
        max: 2000,
    },
    "Points (default 360).",
);
const TOOL: PropSpec = prop("tool", PropType::String, "The first tool.");

/// The editing primitives, after the baseline's elements.
pub(crate) const SPECS: &[ElementSpec] = &[
    ElementSpec {
        kind: "raster",
        summary: "Edits a picture's pixels (sprites, icons, textures), optionally animation frames, with zoom, grid and onion skin. Gestures apply the tool natively.",
        accepts: &[
            port(
                "src",
                IMAGE_MIMES,
                Value,
                "The picture or its file reference; another file is edited afresh, and {\"path\": \"\"} is one not made yet (blank).",
            ),
            port(
                "tool",
                JSON,
                Value,
                "pencil | eraser | fill | line | rect | picker | select | none, or {\"tool\", \"color\", \"fill\": true (rect), \"tolerance\": 0-255 (fill)}.",
            ),
            port("color", JSON, Value, "\"#rrggbb[aa]\" in hand."),
            SUBJECT_PORT,
            OPS,
            UNDO,
            REDO,
            SAVE_IN,
            port("play", ANY, Event, "Play or stop the frames."),
            port("onion", JSON, Value, "Show the frame before faintly."),
        ],
        emits: &[
            port("change", PNG, Event, "The picture, after each edit."),
            port("save", PNG, Event, "The picture, on save or Cmd/Ctrl+S."),
            DIRTY,
            CAN_UNDO,
            CAN_REDO,
            port(
                "selection",
                JSON,
                Value,
                "{\"x\", \"y\", \"width\", \"height\", \"frame\"} or null.",
            ),
            port("color", JSON, Value, "What the picker took."),
            POINTER,
        ],
        props: &[
            prop(
                "src",
                PropType::Path,
                "Until src delivers; a missing file starts blank.",
            ),
            prop(
                "size",
                PropType::String,
                "Blank size \"WxH\" (default 32x32).",
            ),
            prop(
                "frames",
                PropType::Integer { min: 1, max: 64 },
                "Frames side by side in the picture.",
            ),
            prop(
                "fps",
                PropType::Integer { min: 1, max: 60 },
                "Play speed (default 8).",
            ),
            prop("strip", PropType::Bool, "Show the frames as thumbnails."),
            prop("onion", PropType::Bool, "Onion skin at first."),
            prop("grid", PropType::Bool, "Pixel grid (default true)."),
            TOOL,
            prop("color", PropType::String, "The first color."),
            LABEL,
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "raster", "id": "sprite", "src": "art/hero.png", "frames": 4, "strip": true}"#,
    },
    ElementSpec {
        kind: "animation",
        summary: "Edits a sprite animation: named states (idle, walk, ...), each a run of equal frames at its fps, with a looping preview, a frame strip and the frame shown painted as on a raster. One undo covers pixels and structure.",
        accepts: &[
            port(
                "value",
                JSON,
                Value,
                "The document (Editor documents); with unsaved edits, Reload is offered.",
            ),
            SUBJECT_PORT,
            port("tool", JSON, Value, "As raster's tool."),
            port("color", JSON, Value, "\"#rrggbb[aa]\" in hand."),
            port(
                "ops",
                JSON,
                Event,
                "Raster ops on the frame shown, or structure ops (Editor documents); one batch, one undo step.",
            ),
            UNDO,
            REDO,
            SAVE_IN,
            port("play", ANY, Event, "Play or pause the preview."),
            port("onion", JSON, Value, "Show the frame before faintly."),
        ],
        emits: &[
            port("change", JSON, Event, "The bundle, after each edit."),
            port("save", JSON, Event, "The bundle, on save or Cmd/Ctrl+S."),
            DIRTY,
            CAN_UNDO,
            CAN_REDO,
            port(
                "state",
                JSON,
                Value,
                "{\"state\": name, \"frame\": index} shown: to regenerate it.",
            ),
            port(
                "selection",
                JSON,
                Value,
                "{\"x\", \"y\", \"width\", \"height\", \"frame\"} or null.",
            ),
            port("color", JSON, Value, "What the picker took."),
            POINTER,
        ],
        props: &[
            prop(
                "frame_size",
                PropType::String,
                "New document's frame \"WxH\" (default 32x32).",
            ),
            prop(
                "fps",
                PropType::Integer { min: 1, max: 60 },
                "New document's speed (default 8).",
            ),
            prop(
                "states",
                PropType::Strings,
                "New document's states (default [\"idle\"]).",
            ),
            TOOL,
            prop("color", PropType::String, "The first color."),
            prop("onion", PropType::Bool, "Onion skin at first."),
            prop("grid", PropType::Bool, "Pixel grid (default true)."),
            LABEL,
            prop(
                "height",
                PropType::Integer {
                    min: 120,
                    max: 2000,
                },
                "Points for canvas and strip (default 520).",
            ),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "animation", "id": "slime", "frame_size": "32x32", "states": ["idle", "walk"]}"#,
    },
    ElementSpec {
        kind: "tile_grid",
        summary: "Edits layers of cells drawn from an atlas picture (levels, boards, floor plans), with typed objects on top. Gestures apply the tool natively.",
        accepts: &[
            VALUE_DOC,
            SUBJECT_PORT,
            port(
                "tileset",
                ATLAS,
                Value,
                "Overrides the document's tileset: a picture, or a list of pictures (files), one per tile in order.",
            ),
            port(
                "tool",
                JSON,
                Value,
                "paint | erase | fill | rect | pick | object | none, or {\"tool\", \"tile\", \"type\" (object's)}.",
            ),
            port("tile", JSON, Value, "The tile in hand."),
            port("layer", JSON, Value, "Edited layer: index or name."),
            OPS,
            port(
                "object",
                JSON,
                Event,
                "Fields merged into the object with its id.",
            ),
            UNDO,
            REDO,
            SAVE_IN,
        ],
        emits: &[
            CHANGE_JSON,
            SAVE_JSON,
            DIRTY,
            CAN_UNDO,
            CAN_REDO,
            port("select", JSON, Event, "The picked object, or null."),
            port(
                "layers",
                JSON,
                Value,
                "[{\"name\", \"visible\", \"locked\"}].",
            ),
            port("tile", JSON, Value, "What pick took."),
            POINTER,
        ],
        props: &[
            prop("tileset", PropType::Path, "Until the document names one."),
            prop(
                "tile_size",
                PropType::String,
                "New map's cell pixels \"WxH\" (16x16).",
            ),
            prop("size", PropType::String, "New map's cells \"WxH\" (16x12)."),
            prop("layers", PropType::Strings, "New map's layers."),
            TOOL,
            LABEL,
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "tile_grid", "id": "level", "tileset": "art/tiles.png", "layers": ["ground", "decor"]}"#,
    },
    ElementSpec {
        kind: "lanes",
        summary: "Edits spans in time on lanes (clips, shots, tasks): move, trim, split, snap, zoom, scrub and play a playhead. It previews nothing: pipe cue to video, audio or image elements.",
        accepts: &[
            VALUE_DOC,
            SUBJECT_PORT,
            OPS,
            UNDO,
            REDO,
            SAVE_IN,
            port("play", ANY, Event, "Play or pause."),
            port("seek", JSON, Event, "Playhead to seconds."),
            port("split", ANY, Event, "Split at the playhead."),
            port("delete", ANY, Event, "Delete the picked span."),
            port("snap", JSON, Value, "Snap edges (default true)."),
        ],
        emits: &[
            CHANGE_JSON,
            SAVE_JSON,
            DIRTY,
            CAN_UNDO,
            CAN_REDO,
            port("select", JSON, Event, "{\"lane\", \"span\"} or null."),
            port(
                "time",
                JSON,
                Value,
                "Playhead seconds, when moved or stopped.",
            ),
            port(
                "cue",
                JSON,
                Event,
                "{\"time\", \"playing\", \"spans\": [{\"lane\", \"kind\", \"span\", \"offset\"}]} on entering or leaving spans, a jump, play or stop (never per frame); offset is seconds into src.",
            ),
        ],
        props: &[
            prop("snap", PropType::Bool, "Snap at first (default true)."),
            LABEL,
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "lanes", "id": "cut", "height": 240}"#,
    },
    ElementSpec {
        kind: "swatches",
        summary: "A palette of colors, or of an atlas picture's cells. Emits its first pick when shown.",
        accepts: &[
            port("items", JSON, Value, "[\"#rrggbb[aa]\", ...]."),
            port("value", JSON, Value, "Show this pick."),
            port(
                "atlas",
                ATLAS,
                Value,
                "Offer this picture's cells, or these pictures (files), instead: a tile_grid's tileset.",
            ),
            port("cell", JSON, Value, "The atlas's cell pixels: \"WxH\"."),
        ],
        emits: &[
            port("value", JSON, Value, "\"#rrggbb\", or a cell number."),
            port("change", JSON, Value, "The colors, after an edit."),
        ],
        props: &[
            NAMED,
            prop("items", PropType::Json, "The colors at first."),
            prop("atlas", PropType::Path, "Offer its cells instead."),
            prop("cell", PropType::String, "Cell pixels \"WxH\" (16x16)."),
            prop(
                "count",
                PropType::Integer { min: 1, max: 4096 },
                "At most this many cells.",
            ),
            prop("editable", PropType::Bool, "Add and remove colors."),
            prop("value", PropType::Json, "The first pick."),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r##"{"kind": "swatches", "id": "colors", "label": "Colors", "items": ["#000000", "#ffffff", "#d94a4a"]}"##,
    },
    ElementSpec {
        kind: "segmented",
        summary: "One of a few choices (a tool, a mode) as buttons with optional icon and one-key shortcut (while no text field has focus). Emits its first choice when shown.",
        accepts: &[port("value", JSON, Value, "Choose this value.")],
        emits: &[port("value", JSON, Value, "The chosen option's value.")],
        props: &[
            NAMED,
            required(
                "options",
                PropType::Json,
                "[{\"value\" (any JSON), \"label\", \"icon\", \"key\": \"B\"}] or values.",
            ),
            prop("value", PropType::Json, "The first choice."),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "segmented", "id": "tool", "label": "Tool", "options": [{"value": "pencil", "label": "Pencil", "key": "B"}, {"value": "fill", "label": "Fill", "key": "G"}]}"#,
    },
    ElementSpec {
        kind: "layer_list",
        summary: "Layers in order: show, lock, rename (double-click, F2), reorder, add, remove. Emits each edit as a layer op for tile_grid's ops.",
        accepts: &[port(
            "value",
            JSON,
            Value,
            "[{\"name\", \"visible\", \"locked\"}] or names.",
        )],
        emits: &[
            port("select", JSON, Value, "{\"index\", \"name\"} picked."),
            port(
                "change",
                JSON,
                Event,
                "layer_set, layer_move, layer_add or layer_remove.",
            ),
        ],
        props: &[
            NAMED,
            prop("items", PropType::Json, "The layers at first."),
            prop("editable", PropType::Bool, "Allow edits (default true)."),
            prop("locks", PropType::Bool, "Lock toggles (default true)."),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "layer_list", "id": "layers", "label": "Layers", "items": ["ground", "decor"]}"#,
    },
];

/// The documents and ops of the editing primitives, for the guide.
pub(super) const DOCUMENTS: &str = "\
# Editor documents

Compose editors from the primitives: a toolbar row (segmented tools, swatches, buttons into \
undo, redo and save with enabled from can_undo and can_redo, a badge from dirty), the document \
element, a layer_list or form beside it. Pipe pickers straight in; no transform on a \
gesture's path. Recipes sprite-editor, tile-map and clip-timeline are examples to adapt.

ops: {\"op\": ...} or a list; unknown ones are ignored, cells off the document left alone.
- raster (color \"#rrggbb[aa]\" default in hand, frame default shown): set {points: [[x, \
y]...] or x, y}; erase {points}; line {from, to}; rect {x, y, width, height, fill}; fill {x, \
y, tolerance}; clear {x, y, width, height} (else the selection); stamp {x, y, width, pixels: \
[colors]} or {x, y, from: {x, y, width, height, frame}}; replace {from, to, tolerance}; \
frame_add; frame_delete; frame_select {frame}; select {x, y, width, height} (none clears).
- animation: raster's ops act on the frame shown; structure ops (state default shown, by name \
or index): state_add {name}; state_remove {state}; state_rename {state, name}; state_select \
{state}; frame_add (blank, after the shown); frame_duplicate; frame_remove; frame_move {to}; \
frame_select {frame}; fps {state, fps}. Names are lowercase letters, digits, - and _, unique.
- tile_grid (layer default edited, tile default in hand, -1 empty): set {cells, tile}; erase \
{cells}; fill {x, y}; rect {x, y, width, height}; object_add {type, x, y, properties}; \
object_move {id, x, y}; object_delete {id}; select {id}; layer_add {name, at}; layer_remove \
{index}; layer_move {from, to}; layer_set {index, name, visible, locked}.
- lanes: add {src, name, kind, start, duration, in, lane} (else after the last span of the \
first lane taking its kind); move {span, lane, start}; trim {span, start, end}; split {span, \
at}; delete {span}; select {span}; lane_add {name, kind}; lane_remove {index}.

Documents keep fields they don't know. tile_grid: {\"width\": 16, \"height\": 12, \
\"tile_width\": 16, \"tile_height\": 16, \"tileset\": \"art/tiles.png\", \"layers\": [{\"name\": \
\"ground\", \"tiles\": [0, 3, -1, ...], \"visible\": true, \"locked\": false}], \"objects\": \
[{\"id\": \"o1\", \"type\": \"spawn\", \"x\": 2, \"y\": 5.5, \"properties\": {}}]}: tiles is \
width * height numbers row by row, each counting the tileset's cells row by row from 0 (or \
its place in a list of pictures given to the tileset port); objects sit in cells.
lanes: {\"lanes\": [{\"id\": \"v1\", \"name\": \"Video\", \"kind\": \"video\", \"spans\": \
[{\"id\": \"s1\", \"src\": \"media/a.mp4\", \"name\": \"Intro\", \"start\": 0, \"duration\": \
4.5, \"in\": 0}]}]}: seconds; a lane of kind any takes every span, else spans of its kind (a \
span's kind, else its src's: video, audio, image); in is where a span starts in its src.
animation: {\"frame_size\": \"32x32\", \"fps\": 8, \"sheet\": \"art/slime.png\", \"key\": \
\"art/slime-key.png\", \"states\": [{\"name\": \"idle\", \"fps\": 8, \"loop\": true, \"frames\": \
[{\"x\": 0, \"y\": 0}, {\"file\": \"art/idle-2.png\"}, null]}]}: a frame is a cell of sheet (top \
left, in pixels), a picture of its own, or blank (null); frames may be a count of blank ones; \
key is a picture shown beside the preview. change and save emit the bundle {\"frame_size\", \
\"fps\", \"states\": [{\"name\", \"fps\", \"loop\", \"frames\": count}], \"sheet\": base64 PNG}: \
a row per state, a column per frame.
";
