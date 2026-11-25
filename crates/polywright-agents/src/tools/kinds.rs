//! The `kinds` of `propose_project`: how a model writes a kind, its fields
//! (with choices, defaults, bounds and order), parts (each with its
//! contract and spec) and refs.

use serde_json::{Value, json};

use super::FIELD_TYPES;

/// Every contract a part may hold to, as a part names it.
pub(super) const CONTRACTS: [&str; 10] = [
    "image@1",
    "tile_sheet@1",
    "sprite_animation@1",
    "tile_map@1",
    "data@1",
    "audio@1",
    "video@1",
    "model3d@1",
    "text@1",
    "code@1",
];

/// A `ProposedKind`, as the model writes it.
pub(crate) fn proposed_kind() -> Value {
    let text = |description: &str| json!({"type": "string", "description": description});
    let many =
        json!({"type": "boolean", "description": "true when it holds any number rather than one."});
    json!({
        "type": "object",
        "properties": {
            "id": text("Lowercase letters, digits, - and _, starting with a letter, such as \"recipe\" or \"level\"."),
            "name": text("The name people see, such as \"Recipe\"."),
            "description": text("What it is, in a sentence."),
            "extends": text("A core kind it narrows, such as \"file\"; leave it out otherwise."),
            "fields": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": text("Lowercase, such as \"title\" or \"duration\"."),
                        "type": {"type": "string", "enum": FIELD_TYPES, "description": "list: a list of texts."},
                        "description": text("What it holds."),
                        "multiline": {"type": "boolean", "description": "For a string of prose, such as a story, description, notes or synopsis: its form field is a tall, growing text box. Leave it out for a short value."},
                        "title": text("The label its form shows, in words, such as \"Hit points\" or \"Mana cost\". Leave it out to use the name."),
                        "options": text("For a string or list whose values are a closed set, such as a role or an element: every choice, comma-separated (so no option contains a comma), one lowercase word each, such as \"player, enemy, boss, npc\". A string becomes a dropdown, a list a multi-select. Never describe the choices in the description instead."),
                        "default": text("Where it starts, as text: \"10\", \"true\", \"idle\". Every number has one that makes sense for it, never 0 by omission."),
                        "minimum": {"type": "number", "description": "For a number: the least it can be."},
                        "maximum": {"type": "number", "description": "For a number: the most it can be. A range of 100 or less (such as 0 to 100) shows a slider."},
                        "unit": text("For a number: what it is counted in, such as \"px\", \"seconds\" or \"tiles per second\".")
                    },
                    "required": ["name", "type"],
                    "additionalProperties": false
                },
                "description": "Its typed values."
            },
            "parts": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": text("Lowercase, such as \"photo\", \"tiles\" or \"audio\"."),
                        "accepts": text("The mime patterns its files may have, comma-separated: type/subtype, type/* or */*, such as \"image/*\", \"video/mp4\", \"audio/*\", \"model/gltf-binary\" or \"text/markdown\"."),
                        "many": many,
                        "description": text("What goes in it."),
                        "contract": {"type": "string", "enum": CONTRACTS, "description": "The contract its file holds to: image@1 (a still picture of an exact size), tile_sheet@1 (a grid of named tiles), sprite_animation@1 (a picture that moves), tile_map@1 (a level, board or map laid out from a linked tile set's tiles, with things placed on it: its panel draws the grid), data@1 (any other JSON, of the JSON Schema its spec gives, shown as text: never a map of tiles), audio@1, video@1, model3d@1, text@1 or code@1."},
                        "spec": {"type": "object", "description": "The contract's parameters every item of the kind shares, as the `contracts` context lists them, with the values this project's design calls for: an image@1's width, height and alpha; a tile_sheet@1's tile_size (each item names its own tiles); a sprite_animation@1's frame_size and states, each with its frames; a tile_map@1's width and height in cells, tileset (its one-item ref to the tile set) and entities, the things placed on it ({\"width\": 60, \"height\": 20, \"tileset\": \"tileset\", \"entities\": [\"start\", \"goal\", \"enemy\"]}), with \"fill\" (sparse, medium or dense: how much of a map an agent lays out holds a tile) and, on an entity that stands on the tiles, \"placed\" ({\"name\": \"start\", \"placed\": \"above_tile\"} in a side view, \"on_tile\" seen from above); {} when it has none."},
                        "glob": text("Only for a kind with discover: the item's files it takes, relative to the item's folder, such as \"src/**/*.rs\", \"Cargo.toml\" or \"{id}.*\".")
                    },
                    "required": ["name", "accepts"],
                    "additionalProperties": false
                },
                "description": "The named slots its files go in, each with its contract and spec."
            },
            "refs": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": text("Lowercase, such as \"ingredients\"."),
                        "kind": text("The kind it links to, by id, from kinds or the core kinds."),
                        "many": many,
                        "description": text("What it links to."),
                        "where": {"type": "object", "description": "When its name is narrower than its kind, which of that kind's items it takes: field name to a value, or to a list meaning any one of them (a list field holding any one), by a field of that kind with options, such as {\"role\": [\"reviewer\", \"lead\"]} for a meeting's reviewers among people. Its picker offers only those, and a link to another is refused. Leave it out when it takes any item of the kind."}
                    },
                    "required": ["name", "kind"],
                    "additionalProperties": false
                },
                "description": "Its links to items of other kinds, which keep work consistent: a picture made from an item is made with the items it links to."
            },
            "folder": text("The project folder its items' files go in, such as \"art/levels\"."),
            "discover": text("Only for a kind whose items are already on disk: the glob from the project root whose every match is one item, such as \"crates/*/Cargo.toml\" (each crate's folder) or \"footage/*\" (each file). Its parts then say which files they take with glob.")
        },
        "required": ["id", "name"],
        "additionalProperties": false
    })
}
