//! The panel designer's answers, as Leviath checks them.
//!
//! The planner hands back a brief per panel
//! ([`polywright_backend::tools::PanelsPlanned`]). A builder writes its
//! panel's document to the panel's file in the task's workspace, checks it
//! there with PolyWright's own check, and submits only `{id, title,
//! description}`: PolyWright reads the file. A large panel sent as JSON
//! inside a JSON answer slips a brace too easily. The panel builder ends
//! with a [`polywright_backend::tools::PanelsDesigned`].

use serde_json::{Value, json};

/// The JSON Schema dialect of both answers.
const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// A builder's answer: `{id, title, description}`, its panel's document
/// being in the panel's file, never in the answer.
pub(crate) fn panel_built() -> Value {
    let text = |description: &str| json!({"type": "string", "description": description});
    json!({
        "$schema": DIALECT,
        "type": "object",
        "properties": {
            "id": {
                "type": "string",
                "pattern": "^[a-z0-9-]{1,64}$",
                "description": "The id the brief gives: 1-64 lowercase letters, digits and dashes. It names the panel's file, which holds its document."
            },
            "title": text("The title the brief gives, shown in the panel list."),
            "description": text("What the panel is for, in one line.")
        },
        "required": ["id", "title"],
        "additionalProperties": false
    })
}

/// The planner's answer: a `PanelsPlanned`, a brief for each panel.
pub(crate) fn panels_planned() -> Value {
    let text = |description: &str| json!({"type": "string", "description": description});
    json!({
        "$schema": DIALECT,
        "type": "object",
        "properties": {
            "panels": {
                "type": "array",
                "description": "Every planned panel, in the order it should appear.",
                "items": {
                    "type": "object",
                    "properties": {
                        "id": {
                            "type": "string",
                            "pattern": "^[a-z0-9-]{1,64}$",
                            "description": "1-64 lowercase letters, digits and dashes; it names the panel's file."
                        },
                        "title": text("The panel's title, in a word or two."),
                        "brief": text("Everything its builder needs, standing alone: the purpose; its user flow (primary job; empty state and first action; main loop of select, edit, save and generate; the element at its core; busy, error and empty states bound to live sources); the elements it shows; every file it reads and writes, with its exact path and the JSON Schema (or shape) of each JSON file; every command, with its exact argv and its category; every transform, with its input and output media types; the kinds of the project's items it edits (its edits), with the items sources and item sinks it reads and changes them through and the agents its dispatch sinks start (the agent that makes each kind); the native primitive at its core (raster, tile_grid, lanes) when it edits pictures, maps or clips; any webview and why nothing native fits; and where it is kept."),
                        "facts": text("The project facts its builder needs: what the project is, its workflow, its files and how they are kept, and its commands if it has any."),
                        "recipe": text("The id of the recipe it starts from, or a few ids separated by commas (at most 3) when it combines them; empty when none fits."),
                        "jobs": {
                            "type": "array",
                            "items": {"type": "string"},
                            "description": "The ids of the project's jobs it covers, from the jobs input; empty when there are none."
                        }
                    },
                    "required": ["id", "title", "brief"],
                    "additionalProperties": false
                }
            },
            "notes": text("What the user should know about the plan, in a sentence or two.")
        },
        "required": ["panels"],
        "additionalProperties": false
    })
}

/// The builder's answer: a `PanelsDesigned`.
pub(crate) fn panels_designed() -> Value {
    let text = json!({"type": "string"});
    let entry = |second: &str| {
        json!({
            "type": "object",
            "properties": { "id": text, second: text },
            "required": ["id", second],
            "additionalProperties": false
        })
    };
    json!({
        "$schema": DIALECT,
        "type": "object",
        "properties": {
            "panels": {
                "type": "array",
                "items": entry("title"),
                "description": "Every panel a builder submitted."
            },
            "failed": {
                "type": "array",
                "items": entry("why"),
                "description": "Every panel planned but not built, and why."
            },
            "notes": {
                "type": "string",
                "description": "What the user should know, in a sentence or two."
            }
        },
        "required": ["panels", "failed"],
        "additionalProperties": false
    })
}
