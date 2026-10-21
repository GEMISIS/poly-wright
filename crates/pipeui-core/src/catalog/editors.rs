//! The native editors: `pixel_canvas`, `tile_map` and `timeline`. Each
//! edits one document in place (a picture, a map, an edit list), keeps its
//! own undo history, and emits `change` after each edit, `save` when the
//! user saves and `dirty` while edits are unsaved, so a file source and a
//! file sink around it make it edit a real file.

use super::baseline::{IMAGE_MIMES, port, prop};
use super::{Children, ElementSpec, PortSpec, PropSpec, PropType, Surface};
use crate::payload::PortMode::{Event, Value};

const JSON: &[&str] = &["application/json"];
const PNG: &[&str] = &["image/png"];

const DIRTY: PortSpec = port(
    "dirty",
    JSON,
    Value,
    "Whether there are unsaved edits (true/false).",
);
const LABEL: PropSpec = prop("label", PropType::String, "What screen readers call it.");
const HEIGHT: PropSpec = prop(
    "height",
    PropType::Integer {
        min: 160,
        max: 2000,
    },
    "The editing area's height in points (default 360).",
);

/// The native editors, after the baseline's elements.
pub(crate) const SPECS: &[ElementSpec] = &[
    ElementSpec {
        kind: "pixel_canvas",
        summary: "A pixel editor for small pictures (sprites, icons, textures, tiles): pencil, eraser, fill, picker, line, rectangle, selection, palette, zoom, undo; optional animation frames with onion skin and a play preview. Use it, not a webview, to draw or touch up a picture.",
        accepts: &[
            port(
                "src",
                IMAGE_MIMES,
                Value,
                "The picture to edit, or a reference to its file; it replaces the canvas unless there are unsaved edits, which offer Reload instead.",
            ),
            port(
                "palette",
                JSON,
                Value,
                "The colors to offer: [\"#rrggbb\" or \"#rrggbbaa\", ...]; the picture's own colors otherwise.",
            ),
        ],
        emits: &[
            port(
                "change",
                PNG,
                Event,
                "The edited picture as PNG after each finished edit (a stroke, a fill, an undo).",
            ),
            port(
                "save",
                PNG,
                Event,
                "The edited picture as PNG when the user saves (Save, or Cmd/Ctrl+S); pipe it to a file sink to write the file.",
            ),
            port(
                "selection",
                JSON,
                Value,
                "The selected area in pixels, {\"x\", \"y\", \"width\", \"height\", \"frame\"}, or null: for asking to regenerate just that area.",
            ),
            DIRTY,
        ],
        props: &[
            prop(
                "src",
                PropType::Path,
                "A project path or a panel-folder asset, edited until src delivers one; a missing file starts blank, to be created on save.",
            ),
            prop(
                "size",
                PropType::String,
                "A blank canvas's size in pixels, \"WxH\" (default 32x32, at most 1024x1024).",
            ),
            prop(
                "frames",
                PropType::Integer { min: 1, max: 64 },
                "Read the picture as a strip of this many equal frames side by side, an animation (default 1).",
            ),
            prop(
                "fps",
                PropType::Integer { min: 1, max: 60 },
                "Frames per second of the play preview (default 8).",
            ),
            prop(
                "palette",
                PropType::Json,
                "The colors to offer until palette delivers some.",
            ),
            prop(
                "grid",
                PropType::Bool,
                "Show the pixel grid when zoomed in (default true).",
            ),
            LABEL,
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "pixel_canvas", "id": "sprite", "src": "art/hero.png", "frames": 4}"#,
    },
    ElementSpec {
        kind: "tile_map",
        summary: "A tile map editor over a tileset picture: layers, paint, erase, fill, rectangle, a tile picker, objects (points with a type and properties), zoom, undo. Use it, not a webview, for any grid of tiles: a level, a board, a floor plan.",
        accepts: &[
            port(
                "value",
                JSON,
                Value,
                "The map, as Editor documents describes; it replaces the map unless there are unsaved edits, which offer Reload instead.",
            ),
            port(
                "tileset",
                IMAGE_MIMES,
                Value,
                "The tileset picture, or a reference to its file, overriding the map's tileset.",
            ),
            port(
                "object",
                JSON,
                Event,
                "Update the object with this id, such as from a form editing the selected object.",
            ),
        ],
        emits: &[
            port(
                "change",
                JSON,
                Event,
                "The edited map after each finished edit.",
            ),
            port(
                "save",
                JSON,
                Event,
                "The edited map when the user saves (Save, or Cmd/Ctrl+S); pipe it to a file sink to write the file.",
            ),
            port(
                "select",
                JSON,
                Event,
                "An object was picked: the object, or null when none is.",
            ),
            DIRTY,
        ],
        props: &[
            prop(
                "tileset",
                PropType::Path,
                "The tileset picture, until the map or the tileset port names one.",
            ),
            prop(
                "tile_size",
                PropType::String,
                "A new map's tile size in pixels, \"WxH\" (default 16x16).",
            ),
            prop(
                "size",
                PropType::String,
                "A new map's size in tiles, \"WxH\" (default 16x12).",
            ),
            prop(
                "layers",
                PropType::Strings,
                "A new map's layer names (default [\"ground\"]).",
            ),
            prop(
                "object_types",
                PropType::Strings,
                "The types an object can be placed as (default [\"marker\"]).",
            ),
            LABEL,
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "tile_map", "id": "level", "tileset": "art/tiles.png", "object_types": ["spawn", "exit"]}"#,
    },
    ElementSpec {
        kind: "timeline",
        summary: "A timeline editor: tracks of clips (video, audio, pictures, any item) to move, trim, split and reorder across tracks, with snapping, a playhead and a play preview. Use it, not a webview, to assemble a sequence.",
        accepts: &[
            port(
                "value",
                JSON,
                Value,
                "The edit list, as Editor documents describes; it replaces the timeline unless there are unsaved edits, which offer Reload instead.",
            ),
            port(
                "add",
                JSON,
                Event,
                "Add a clip, {\"src\", \"kind\", \"duration\", \"name\"}, at the end of the first track of its kind.",
            ),
            port(
                "seek",
                JSON,
                Event,
                "Move the playhead to this many seconds.",
            ),
        ],
        emits: &[
            port(
                "change",
                JSON,
                Event,
                "The edited edit list after each finished edit.",
            ),
            port(
                "save",
                JSON,
                Event,
                "The edit list when the user saves (Save, or Cmd/Ctrl+S); pipe it to a file sink to write the file.",
            ),
            port(
                "select",
                JSON,
                Event,
                "A clip was picked: {\"track\": id, \"clip\": the clip}, or null when none is.",
            ),
            port(
                "time",
                JSON,
                Value,
                "The playhead in seconds, when the user moves it or playback stops.",
            ),
            DIRTY,
        ],
        props: &[
            prop(
                "snap",
                PropType::Bool,
                "Snap clips to each other's edges and the playhead (default true).",
            ),
            prop(
                "preview",
                PropType::Bool,
                "Show the preview above the tracks (default true).",
            ),
            LABEL,
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "timeline", "id": "cut", "height": 420}"#,
    },
];

/// The documents `tile_map` and `timeline` edit, for the guide.
pub(super) const DOCUMENTS: &str = "\
# Editor documents

tile_map edits (and emits) this JSON; fields it doesn't know are kept:
{\"width\": 16, \"height\": 12, \"tile_width\": 16, \"tile_height\": 16, \"tileset\": \
\"art/tiles.png\", \"layers\": [{\"name\": \"ground\", \"tiles\": [0, 0, 3, -1, ...], \
\"visible\": true}], \"objects\": [{\"id\": \"o1\", \"type\": \"spawn\", \"x\": 2, \"y\": 5, \
\"properties\": {}}]}
- width and height count tiles; each layer's tiles has width * height tile numbers, row by \
row from the top left; -1 is empty. A tile number counts the tileset's tiles row by row from \
its top left, starting at 0.
- An object's x and y are in tiles (fractions allowed); its properties are any JSON object.

timeline edits (and emits) this JSON; fields it doesn't know are kept:
{\"tracks\": [{\"id\": \"v1\", \"name\": \"Video\", \"kind\": \"video\", \"clips\": [{\"id\": \
\"c1\", \"src\": \"media/intro.mp4\", \"name\": \"Intro\", \"start\": 0, \"in\": 0, \"out\": \
4.5}]}]}
- A track's kind is video, audio, image or any; a clip goes only on a track of its kind or \
any.
- start is where the clip begins on the timeline; in and out are the part of its source it \
plays, all in seconds. A picture has no length of its own: its out is how long it shows.
- The preview plays the clip under the playhead on the top video or image track, and the \
audio tracks' clips beside it, one after another; it doesn't mix or composite them.
";
