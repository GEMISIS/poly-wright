//! The Project Agent's `suggest_panel`: a panel offered as a card the user
//! can add.

use polywright_backend::ToolSpec;
use polywright_backend::tools::SUGGEST_PANEL;
use serde_json::json;

use super::spec;

/// suggest_panel: the Project Agent's way to offer a panel, as a card the
/// user can add; it opens nothing and never waits.
pub(super) fn suggest_panel() -> ToolSpec {
    spec(
        SUGGEST_PANEL,
        "Offer the user a panel worth adding to this project. It shows as a card with an Add \
         button beside what PolyWright found in the project, opens nothing, builds nothing and \
         answers at once. One panel per call, three at most at a time. For a panel the user \
         asked for directly, call set_panel instead.",
        json!({
            "type": "object",
            "properties": {
                "title": {
                    "type": "string",
                    "description": "What the panel is called, two to four words, such as Task board."
                },
                "why": {
                    "type": "string",
                    "description": "What it shows and why it would help this project, in one short sentence."
                }
            },
            "required": ["title", "why"],
            "additionalProperties": false
        }),
    )
}
