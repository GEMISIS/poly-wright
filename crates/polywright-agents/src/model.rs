//! The model designer: the graph that designs a new project's model (its
//! kinds, each part's contract and spec, and their links) and reviews it
//! against the request, before any agent, media or panel is made from it.
//! Not dispatchable: setting a project up starts it.
//!
//! Its answer's schema matches the type PolyWright parses it into
//! ([`polywright_backend::tools::ModelDesigned`]), and its kinds are written
//! exactly as a proposal writes them ([`crate::tools::proposed_kind`]).

use polywright_backend::SpecialistDefinition;
use serde_json::{Value, json};

use crate::MODEL_DESIGNER_ID;

/// The model designer's graph, as written.
const MODEL_DESIGNER: &str = include_str!("graphs/model_designer.toml");

/// The model designer. Its output stage's schema is the `ModelDesigned`
/// PolyWright parses its answer into.
pub(crate) fn model_designer() -> SpecialistDefinition {
    let mut definition = crate::specialists::specialist(
        MODEL_DESIGNER_ID,
        "Model designer",
        "Designs a new project's kinds, each part's contract and the spec it is made by, and \
         reviews them against the request until they fit, before anything is made from them.",
        true,
        MODEL_DESIGNER,
    );
    crate::specialists::set_schema(&mut definition.graph, model_designed());
    definition
}

/// The model designer's answer: a `ModelDesigned`.
pub(crate) fn model_designed() -> Value {
    let text = |description: &str| json!({"type": "string", "description": description});
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": {
            "verdict": {"type": "string", "enum": ["approve", "revise"],
                        "description": "approve when the last review found nothing, else revise."},
            "kinds": {"type": "array", "items": crate::tools::proposed_kind(),
                      "description": "The model's kinds, each part with its contract and spec."},
            "findings": {
                "type": "array",
                "description": "What the last review found; empty when it approved the model.",
                "items": {
                    "type": "object",
                    "properties": {
                        "kind": text("The kind it is about, by id."),
                        "part": text("Its part, when it is about one."),
                        "problem": text("What is wrong."),
                        "fix": text("What to change.")
                    },
                    "required": ["kind", "problem", "fix"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["verdict", "kinds", "findings"],
        "additionalProperties": false
    })
}
