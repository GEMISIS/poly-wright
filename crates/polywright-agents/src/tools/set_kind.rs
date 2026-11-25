//! `set_kind`: how a model makes a kind or changes the pieces of one.

use polywright_backend::ToolSpec;
use polywright_backend::tools::SET_KIND;
use serde_json::{Value, json};

use super::kinds::CONTRACTS;
use super::spec;

/// What a piece may hold, as the model names it.
const PIECE_TYPES: [&str; 16] = [
    "short_text",
    "long_text",
    "number",
    "whole_number",
    "toggle",
    "choice",
    "tags",
    "list",
    "rows",
    "data",
    "date",
    "date_time",
    "color",
    "url",
    "link",
    "file",
];

/// What `component` is for and which there are, from the one catalog of
/// described components.
fn component_help() -> String {
    format!(
        "How the piece is shown and edited in panels. Leave it out when only one component \
         shows its data (a number, a choice, a link) or to keep the one it has. Choose by what \
         the piece holds, never by what the project is about:\n{}",
        panel_spec::arrange::choices_text()
    )
}

/// The `set_kind` tool.
pub(crate) fn set_kind() -> ToolSpec {
    spec(
        SET_KIND,
        "Make a kind, or change one the project has. A kind is a type of thing the project \
         keeps (a beat, a frame, a track, a source), and it is a list of pieces: each piece is \
         one thing every item of the kind holds, such as a name, a status, some notes, a link \
         to another kind's item, or a file (a picture, a sound, a clip, a document). Use it \
         when the project needs to keep something it has no place for: a new kind, or a piece \
         an existing kind lacks, such as a picture on a storyboard frame. Each piece in \
         `pieces` is added, or put in place of the piece of that name; `remove` takes pieces \
         out; `order` says how they are shown. Every item of the kind gets the change at \
         once, and its panel shows the new piece straight away. Adding a piece is a two-way \
         door: follow the user's autonomy setting. Taking out a piece that items hold \
         something in loses that, so it is refused until the user has agreed and you pass \
         `drop_values`. The result lists the kind's pieces as they now are, or says why \
         nothing changed.",
        parameters(),
    )
}

/// What a kind is made or changed from: `set_kind`'s parameters, which a
/// proposed structure's kinds are written as too.
pub(crate) fn parameters() -> Value {
    let text = |description: &str| json!({"type": "string", "description": description});
    let names = |description: &str| json!({"type": "array", "items": {"type": "string"}, "description": description});
    json!({
            "type": "object",
            "properties": {
                "kind": text("The kind's id: lowercase letters, digits, - and _, starting with a letter, such as \"frame\". One the project has is changed; a new id makes a kind."),
                "name": text("The name people see, such as \"Frame\". Needed for a new kind."),
                "description": text("What one item of it is, in a sentence."),
                "folder": text("The project folder its items' files go in, such as \"art/frames\". Left out, a kind with files keeps them in a folder named after it."),
                "pieces": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": text("Lowercase letters, digits and _, starting with a letter, such as \"shot_notes\"."),
                            "type": {
                                "type": "string",
                                "enum": PIECE_TYPES,
                                "description": "What it holds. short_text: a line, such as a name. long_text: prose of any length, such as notes, a scene or a description. number, whole_number, toggle (yes or no). choice: one of `options`. tags: any number of `options`. list: a list of short lines. rows: a small table. data: any other structured value. date: a day (2026-11-24). date_time: a day and a time (2026-11-24T14:30). color: a colour (#3366cc). url: a web address that opens. link: an item of another kind (`kind`), or several with `many`. file: a file of the types in `accepts`, or several with `many`."
                            },
                            "label": text("The label people see. Leave it out to use the name in words."),
                            "description": text("What it is, in a sentence. Agents that fill it read this."),
                            "hint": text("What to put in it, shown in its place while it is empty, such as \"Write the scene: where, who, what is said.\""),
                            "options": names("For a choice or tags: every value, one or two lowercase words each."),
                            "kind": text("For a link: the id of the kind it links to. Leave it out to link to an item of any kind."),
                            "many": {"type": "boolean", "description": "For a link or a file: true when it holds any number rather than one."},
                            "accepts": names("For a file: the mime patterns it takes, such as \"image/*\", \"audio/*\", \"video/*\", \"application/pdf\" or \"*/*\". A picture, sound or clip a model makes takes its whole family (\"audio/*\", never \"audio/wav\"), since each model picks its own format."),
                            "contract": {"type": "string", "enum": CONTRACTS, "description": "For a file an agent will make: what the file holds to. image@1 (a still picture; its spec needs width and height in pixels), audio@1, video@1 (its spec needs width and height), model3d@1, text@1, code@1, tile_sheet@1 (a set of tiles in one picture), sprite_animation@1 (a picture that moves), tile_map@1 (a level, board or map laid out from a linked tile set's tiles, with the things placed on it: its panel draws the grid), data@1 (any other JSON, shown as text: never a map of tiles, which is tile_map@1). Leave it out for a file people only attach."},
                            "spec": {"type": "object", "description": "For a file with a contract: the values every item shares. image@1: {\"width\": 1280, \"height\": 720}, with \"alpha\": true for a cut-out on a transparent background (a sprite, an icon; never a scene) and \"pixel_art\": true for pixel art. video@1: width and height. audio@1: \"loop\": true for music that repeats, \"seconds\" when every item is one length. sprite_animation@1: \"frame_size\" (\"32x32\"), \"fps\", \"facing\", and \"states\" ([{\"name\": \"run\", \"frames\": 6, \"loop\": true}]). tile_sheet@1: \"tile_size\", a tile's side in pixels (16). tile_map@1: {\"width\": 60, \"height\": 20, \"tileset\": \"tileset\", \"entities\": [\"start\", \"goal\", \"enemy\"]}: width and height in cells, tileset the name of this kind's one-item link to the tile set's kind, and entities the things placed on the map (leave entities out and nothing can be placed on it). For a map an agent lays out, also say \"fill\": \"sparse\", \"medium\" or \"dense\" (how much of it holds a tile: the user sees and changes it on each item, and a map too empty for it is sent back), and write an entity that stands on the tiles as {\"name\": \"start\", \"placed\": \"above_tile\"} (side view) or \"on_tile\" (seen from above), so one left floating or buried is sent back. data@1: \"schema\", the JSON Schema its file holds to."},
                            "component": text(&component_help()),
                            "component_options": {"type": "object", "description": "The chosen component's options, by name, such as {\"format\": \"screenplay\"} for a text.doc that holds a script."}
                        },
                        "required": ["name", "type"],
                        "additionalProperties": false
                    },
                    "description": "Pieces to add, or to put in place of the piece of that name."
                },
                "remove": names("Pieces to take out, by name."),
                "order": names("The order the pieces are shown in, by name. Pieces it leaves out follow."),
                "drop_values": {"type": "boolean", "description": "true only after the user agreed to lose what items hold in a piece being taken out."}
            },
            "required": ["kind"],
            "additionalProperties": false
    })
}
