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
        properties["panel"] = text(
            "The id of a planned panel whose writer reported nothing left out, when the thing \
             belonged to it; none when no planned panel covers the thing.",
        );
        // PolyWright prints each writer's own list; the designer's copy of
        // it, reworded, said every thing twice (issue #212).
        description = "Each thing the request asked for that no writer's left_out says, once: \
            what no planned panel covers (no panel), or what belonged to a planned panel whose \
            writer reported nothing left out (its id). Nothing of a panel whose report carries \
            a left_out, which PolyWright prints itself.";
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
/// brief asked for something the panel does not include. When no write of
/// the panel went through it is `{id, title, written: false, why}`: `why`
/// is then required, and the designer's summary names the panel with it.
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
            "written": {
                "type": "boolean",
                "description": "Leave out when a write of the panel went through; false when none did."
            },
            "why": text("When written is false: the errors left, in a sentence."),
            "left_out": left_out(false)
        },
        "required": ["id", "title"],
        "if": {
            "properties": { "written": { "const": false } },
            "required": ["written"]
        },
        "then": { "required": ["why"] },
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
