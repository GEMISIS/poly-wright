//! The panel designer's answers, as Leviath checks them.
//!
//! The planner hands back a brief per panel
//! ([`polywright_backend::tools::PanelsPlanned`]). A builder submits one
//! panel as `{id, title, description, pipeui}`, with the pipeui catalog's
//! document schema for `pipeui`, so Leviath refuses a malformed panel and
//! the builder fixes it before PolyWright ever reads it. The panel builder
//! ends with a [`polywright_backend::tools::PanelsDesigned`].

use serde_json::{Value, json};

/// The JSON Schema dialect of both answers.
const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// `document`, a schema resource of its own, ready to sit under a property
/// of another schema: without its `$schema` (only a resource's root may name
/// its dialect) and its `$defs`, which come back to move up to the new root,
/// where its `#/$defs/...` references still find them.
pub(crate) fn hoisted(mut document: Value) -> (Value, Option<Value>) {
    let defs = document.as_object_mut().and_then(|fields| {
        fields.remove("$schema");
        fields.remove("$defs")
    });
    (document, defs)
}

/// `schema` with `defs`, when there are any, as its `$defs`.
pub(crate) fn with_defs(mut schema: Value, defs: Option<Value>) -> Value {
    if let (Some(fields), Some(defs)) = (schema.as_object_mut(), defs) {
        fields.insert("$defs".to_string(), defs);
    }
    schema
}

/// A builder's answer: `{id, title, description, pipeui}`, where `pipeui`
/// is a panel document as `document`, the catalog's document schema,
/// describes it.
pub(crate) fn panel_built(document: Value) -> Value {
    let (document, defs) = hoisted(document);
    let text = |description: &str| json!({"type": "string", "description": description});
    let schema = json!({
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
            "pipeui": document
        },
        "required": ["id", "title", "pipeui"],
        "additionalProperties": false
    });
    with_defs(schema, defs)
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
                        "brief": text("Everything its builder needs, standing alone: the purpose; the elements it shows; every file it reads and writes, with its exact path and the JSON Schema (or shape) of each JSON file; every command, with its exact argv and its category; every transform, with its input and output media types; any webview and why nothing native fits (a visual editor is always a webview); and where it is kept."),
                        "facts": text("The project facts its builder needs: what the project is, its workflow, its files and how they are kept, and its commands if it has any."),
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
