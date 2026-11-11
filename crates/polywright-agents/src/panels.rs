//! The panel designer's answers, as Leviath checks them.
//!
//! A writer writes its panel's spec through the context tools, and submits
//! only `{id, title}`: PolyWright reads the spec from the run's copy of the
//! project. The designer ends with a
//! [`polywright_backend::tools::PanelsDesigned`].

use serde_json::{Value, json};

/// The JSON Schema dialect of both answers.
const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// What a request asked for that the panels do not include: one entry per
/// thing, named by `what` (the column, field or part), with why, so the
/// asker never finds it missing unsaid. The designer's entries also name
/// the `panel`.
fn left_out(panel: bool) -> Value {
    let text = |description: &str| json!({"type": "string", "description": description});
    let mut properties = json!({
        "what": text("The short name of the thing left out: a column, field or part (`owner`, `part_status:music`), never a sentence."),
        "why": text("Why it is not included, in a sentence.")
    });
    let required = ["what", "why"];
    let mut description = "Each thing the request asked for that is not included, once.";
    if panel {
        properties["panel"] = text("The id of the panel that leaves it out, when one does.");
        // PolyWright says each writer's own entries; the designer's copy of
        // them, reworded, said every thing twice (issue #212).
        description = "Each thing the request asked for that no writer could report, once: what \
            no planned panel covers, or what a panel planned and not written would have held. \
            Never what a writer reported, which PolyWright says itself.";
    }
    json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false
        },
        "description": description
    })
}

/// A writer's answer: `{id, title}`, its panel's spec being in the run's
/// copy of the project, never in the answer; with `left_out` when its
/// brief asked for something the panel does not include.
pub(crate) fn panel_written() -> Value {
    let text = |description: &str| json!({"type": "string", "description": description});
    json!({
        "$schema": DIALECT,
        "type": "object",
        "properties": {
            "id": {
                "type": "string",
                "pattern": "^[a-z0-9-]{1,64}$",
                "description": "The id the brief gives: 1-64 lowercase letters, digits and dashes."
            },
            "title": text("The title the brief gives, shown in the panel list."),
            "left_out": left_out(false)
        },
        "required": ["id", "title"],
        "additionalProperties": false
    })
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
    let mut written = entry("title");
    written["properties"]["jobs"] = json!({
        "type": "array",
        "items": {"type": "string"},
        "description": "The ids of the jobs its plan entry covers."
    });
    json!({
        "$schema": DIALECT,
        "type": "object",
        "properties": {
            "panels": {
                "type": "array",
                "items": written,
                "description": "Every panel a writer submitted."
            },
            "failed": {
                "type": "array",
                "items": entry("why"),
                "description": "Every panel planned but not built, and why."
            },
            "left_out": left_out(true),
            "notes": {
                "type": "string",
                "description": "What the user should know, in a sentence or two."
            }
        },
        "required": ["panels", "failed"],
        "additionalProperties": false
    })
}
