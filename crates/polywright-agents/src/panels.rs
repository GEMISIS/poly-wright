//! The panel designer's answers, as Leviath checks them.
//!
//! A builder submits one panel, shaped as its file
//! ([`polywright_core::panel::PanelFile`]), with polywright-a2ui's schema for
//! the view inside it, so Leviath refuses a malformed panel and the builder
//! fixes it before PolyWright ever reads it. The designer ends with a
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

/// The designer's answer: a `PanelsDesigned`.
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
