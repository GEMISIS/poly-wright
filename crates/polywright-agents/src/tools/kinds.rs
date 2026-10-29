//! The `kinds` of `propose_project`: how a model writes a kind, its fields
//! (with choices, defaults, bounds and order), parts (with animation) and
//! refs.

use serde_json::{Value, json};

use super::FIELD_TYPES;

/// A `ProposedKind`, as the model writes it.
pub(super) fn proposed_kind() -> Value {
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
                        "image_size": text("Only for pictures that must be a set size, such as a game's sprites, icons or tiles: <width>x<height> in pixels, such as \"64x64\". Leave the image_ fields out for photos, art and anything else kept as it is. A tile set's one sheet of tiles takes no image_size: PolyWright sizes it from the item's tile_size and tile_names."),
                        "image_alpha": {"type": "boolean", "description": "true for a transparent background: the picture is cut out of the plain background it was drawn on."},
                        "image_pixel_art": {"type": "boolean", "description": "true for pixel art, scaled with hard edges."},
                        "animation_size": text("Only for a picture that moves, such as a character's sprite: the size of every frame, <width>x<height> in pixels, such as \"64x64\". The slot must accept image/*. The frames are made and edited later; this says what they are."),
                        "animation_fps": {"type": "integer", "description": "Its frames per second, 1 to 60. 8 when left out."},
                        "animation_storage": {"type": "string", "enum": ["sheet", "frames"], "description": "sheet: one picture with a JSON index (the default). frames: a folder with one picture per frame."},
                        "animation_states": text("Its states, comma-separated, each as name:frames, such as \"idle:4, walk:6\"; add :once for one that plays once instead of repeating, such as \"attack:3:once\"."),
                        "glob": text("Only for a kind with discover: the item's files it takes, relative to the item's folder, such as \"src/**/*.rs\", \"Cargo.toml\" or \"{id}.*\".")
                    },
                    "required": ["name", "accepts"],
                    "additionalProperties": false
                },
                "description": "The named slots its files go in."
            },
            "refs": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": text("Lowercase, such as \"ingredients\"."),
                        "kind": text("The kind it links to, by id, from kinds or the core kinds."),
                        "many": many,
                        "description": text("What it links to.")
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
