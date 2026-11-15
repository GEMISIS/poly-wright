//! The Project Agent's tools on the model: finding and merging items,
//! placing an output waiting in the inbox, and editing a panel's spec in
//! place.

use polywright_backend::ToolSpec;
use polywright_backend::tools::{EDIT_PANEL, FIND_ITEMS, MERGE_ITEMS, PLACE_OUTPUT};
use serde_json::json;

use super::spec;

pub(super) fn find_items() -> ToolSpec {
    spec(
        FIND_ITEMS,
        "Search the project's items: by kind, a name like this, field values, or a file's          SHA-256, best first, each with its key, name and version. Look before saving an item          that may exist already.",
        json!({
            "type": "object",
            "properties": {
                "kind": {"type": "string", "description": "Only items of this kind."},
                "name_like": {"type": "string", "description": "Only items whose name is like this."},
                "identity": {"type": "object", "description": "Only items with these field values."},
                "sha256": {"type": "string", "description": "Only items with a file of this SHA-256."},
                "limit": {"type": "integer", "minimum": 1, "description": "At most this many (20 when left out)."}
            },
            "additionalProperties": false
        }),
    )
}

pub(super) fn merge_items() -> ToolSpec {
    spec(
        MERGE_ITEMS,
        "Merge an item into another it duplicates: links to it move to the survivor, fields only          it has join the survivor's (the survivor's win where both differ, and the result says          which), and it is left a tombstone naming the survivor. It can be undone from History.          The user decides which item survives when it matters to them: ask first.",
        json!({
            "type": "object",
            "properties": {
                "survivor": {"type": "string", "description": "The item that stays, as kind/id."},
                "duplicate": {"type": "string", "description": "The item merged into it, as kind/id."}
            },
            "required": ["survivor", "duplicate"],
            "additionalProperties": false
        }),
    )
}

pub(super) fn place_output() -> ToolSpec {
    spec(
        PLACE_OUTPUT,
        "Say where an agent's output waiting in the outputs inbox belongs: the item it goes to.          The entry shows your target and why; the user accepts it, changes it, or rejects it.",
        json!({
            "type": "object",
            "properties": {
                "entry": {"type": "string", "description": "The inbox entry's id."},
                "target": {"type": "string", "description": "The item it goes to, as kind/id."},
                "why": {"type": "string", "description": "Why there, in a sentence."}
            },
            "required": ["entry", "target"],
            "additionalProperties": false
        }),
    )
}

pub(super) fn edit_panel() -> ToolSpec {
    spec(
        EDIT_PANEL,
        "Change a panel's spec in place with a small diff, such as attaching a controller pack          to make a preview editable, changing a table's columns or retitling it: a JSON Merge Patch          of its spec, as read_panel shows it (each key replaces the spec's, null removes one, an          object merges). It is checked against the catalog and the model first: what doesn't          check comes back as structured problems, and nothing is saved. Saved, the version          before is kept, so restore_panel undoes it. A change that reworks the panel (a part removed, showing something else or bound to another kind, several parts added) is refused: that, and a new panel, go through propose_panel.",
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "pattern": "^[a-z0-9-]{1,64}$", "description": "The panel's id."},
                "patch": {"type": "object", "description": "The JSON Merge Patch of its spec."},
                "summary": {"type": "string", "description": "What the change is, in a few words, such as \"gained editing controls\"."}
            },
            "required": ["id", "patch"],
            "additionalProperties": false
        }),
    )
}
