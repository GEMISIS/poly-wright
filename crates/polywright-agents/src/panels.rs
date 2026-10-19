//! The panel designer's answers, as Leviath checks them.
//!
//! The planner hands back a brief per panel
//! ([`polywright_backend::tools::PanelsPlanned`]). A builder submits one
//! panel, shaped as its file ([`polywright_core::panel::PanelFile`]), with
//! polywright-a2ui's schema for the view inside it, so Leviath refuses a
//! malformed panel and the builder fixes it before PolyWright ever reads it.
//! The panel builder ends with a
//! [`polywright_backend::tools::PanelsDesigned`].

use serde_json::{Value, json};

/// The JSON Schema dialect of both answers.
const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// A builder's answer: a panel file whose `a2ui` is a view as `view`, the
/// schema of a whole view document, describes it.
///
/// `view` is a schema resource of its own. Its `$defs` move up beside this
/// one's properties, where its `#/$defs/...` references still find them, and
/// its `$schema` goes, since only a resource's root may name its dialect.
pub(crate) fn panel_built(mut view: Value) -> Value {
    let defs = view.as_object_mut().and_then(|view| {
        view.remove("$schema");
        view.remove("$defs")
    });
    let text = |description: &str| json!({"type": "string", "description": description});
    let mut schema = json!({
        "$schema": DIALECT,
        "type": "object",
        "properties": {
            "id": {
                "type": "string",
                "pattern": "^[a-z0-9-]{1,64}$",
                "description": "The id the brief gives: 1-64 lowercase letters, digits and dashes."
            },
            "title": text("The title the brief gives, shown in the panel list."),
            "description": text("What the panel is for, in one line."),
            "a2ui": view
        },
        "required": ["id", "title", "a2ui"],
        "additionalProperties": false
    });
    if let Some(defs) = defs {
        schema["$defs"] = defs;
    }
    schema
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
                        "brief": text("Everything its builder needs: purpose, visualization, the files it writes (with paths) and may read, actions, note, and where it is kept."),
                        "facts": text("The project facts its builder needs: the product, the parts and their files, the commands."),
                        "recipe": text("The id of the recipe it starts from, or empty when none fits.")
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
