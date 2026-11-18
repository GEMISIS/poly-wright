//! The job deriver: a read-only graph that lists the jobs that recur in a
//! project, from the project as it is. It is not dispatchable: setting a
//! project up starts it.
//!
//! Its answer's schema is written to match the type PolyWright parses it
//! into ([`polywright_core::jobs::JobsDerived`]), field for field, and a
//! test keeps them in step.

use polywright_backend::SpecialistDefinition;
use serde_json::{Value, json};

use crate::JOB_DERIVER_ID;

/// The job deriver's graph, as written.
const JOB_DERIVER: &str = include_str!("graphs/job_deriver.toml");

/// The JSON Schema dialect of the answer.
const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// The job deriver. Its output stage's schema is the `JobsDerived`
/// PolyWright parses its answer into.
pub(crate) fn job_deriver() -> SpecialistDefinition {
    let mut definition = crate::specialists::specialist(
        JOB_DERIVER_ID,
        "Job deriver",
        "Lists the jobs that recur in a project, from the project as it is: what the user does \
         again and again, how often, and whether each needs a panel or only a request to an \
         agent.",
        true,
        JOB_DERIVER,
    );
    crate::specialists::set_schema(&mut definition.graph, jobs_derived());
    definition
}

/// A string with `description`.
fn text(description: &str) -> Value {
    json!({"type": "string", "description": description})
}

/// A list of strings with `description`.
fn texts(description: &str) -> Value {
    json!({"type": "array", "items": {"type": "string"}, "description": description})
}

/// The job deriver's answer: a `JobsDerived`.
pub(crate) fn jobs_derived() -> Value {
    json!({
        "$schema": DIALECT,
        "type": "object",
        "properties": {
            "jobs": {
                "type": "array",
                "description": "Each job that recurs, the most frequent first.",
                "items": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "string", "pattern": "^[a-z0-9-]{1,64}$", "description": "Lowercase letters, digits and dashes."},
                        "title": text("What it is called, in a few words."),
                        "what": text("What the user does, in a sentence."),
                        "frequency": {"type": "string", "enum": ["constant", "daily", "weekly", "per_item", "occasional"]},
                        "need": {"type": "string", "enum": ["panel", "agent"], "description": "panel when the user looks at or edits something; agent when a request is all it takes."},
                        "kinds": texts("The kinds of items it works on, by id."),
                        "files": texts("The project files it works on, by path."),
                        "agents": texts("The agents it starts, by id."),
                        "commands": texts("The commands it runs, as the project gives them."),
                        "no_command": text("Why it has no command yet, when it runs one (a build, a run, the tests) and nothing names its line; empty otherwise.")
                    },
                    "required": ["id", "title", "frequency", "need", "no_command"],
                    "additionalProperties": false
                }
            },
            "notes": text("What the user should know, in a sentence or two; empty otherwise.")
        },
        "required": ["jobs"],
        "additionalProperties": false
    })
}
