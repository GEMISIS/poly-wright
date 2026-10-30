//! The agent creator's stage declarations, as its draft's schema has them.

use polywright_core::specialist::Purpose;
use serde_json::{Value, json};

/// The draft's `stages`: one declaration per stage of its graph.
pub(super) fn stage_decls() -> Value {
    let purposes: Vec<&str> = Purpose::ALL
        .iter()
        .map(|purpose| purpose.as_str())
        .collect();
    json!({
        "type": "array",
        "description": "One entry per stage of the graph, saying what it is for. PolyWright routes the task, wires the stages and picks each stage's models from these.",
        "items": {
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "The stage's name in the graph."},
                "role": {
                    "type": "string",
                    "enum": ["plan", "work", "make", "check", "report"],
                    "description": "plan: writes the brief or plan; work: does the work in text (code, files, data); make: its model makes media; check: checks what was made, with an edge back to what makes it; report: ends the run with the report."
                },
                "purpose": {
                    "type": "string",
                    "enum": purposes,
                    "description": "What its output is for, one per stage: the media it makes, else code or prose for text."
                },
                "outputs": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "The media types it makes, such as image/*: exactly what its output routing and artifacts make; empty for text."
                },
                "kind": {
                    "type": "object",
                    "description": "For a make stage of a specialist that produces several kinds: the produced kind it makes, from `produces`.",
                    "properties": {"kind": {"type": "string"}, "slot": {"type": "string"}},
                    "required": ["kind"],
                    "additionalProperties": false
                }
            },
            "required": ["name", "role", "purpose", "outputs"],
            "additionalProperties": false
        }
    })
}
