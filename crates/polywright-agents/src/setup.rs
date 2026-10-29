//! The two graphs that set a project up slice first: the slice planner,
//! which plans the smallest working version of a new project, and the job
//! deriver, which lists the jobs that recur in a project, from its slice or
//! from the project as it is. Neither is dispatchable: setting a project up
//! starts them.
//!
//! Their answers' schemas are written to match the types PolyWright parses
//! them into ([`polywright_backend::tools::SlicePlanned`] and
//! [`polywright_core::jobs::JobsDerived`]), field for field, and a test
//! keeps each in step. A slice's items are written exactly as `save_item`
//! takes one, since PolyWright saves them the same way.

use polywright_backend::SpecialistDefinition;
use serde_json::{Value, json};

use crate::{JOB_DERIVER_ID, SLICE_PLANNER_ID};

/// The slice planner's graph, as written.
const SLICE_PLANNER: &str = include_str!("graphs/slice_planner.toml");

/// The job deriver's graph, as written.
const JOB_DERIVER: &str = include_str!("graphs/job_deriver.toml");

/// The JSON Schema dialect of both answers.
const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// The slice planner. Its output stage's schema is the `SlicePlanned`
/// PolyWright parses its answer into.
pub(crate) fn slice_planner() -> SpecialistDefinition {
    let mut definition = crate::specialists::specialist(
        SLICE_PLANNER_ID,
        "Slice planner",
        "Plans the smallest working version of a new project, end to end, before its panels \
         are planned: one or two items of each kind, cheap media made by the project's own \
         media agents, the code or files that make it run, and the commands that show it does.",
        true,
        SLICE_PLANNER,
    );
    crate::specialists::set_schema(&mut definition.graph, slice_planned());
    definition
}

/// The job deriver. Its output stage's schema is the `JobsDerived`
/// PolyWright parses its answer into.
pub(crate) fn job_deriver() -> SpecialistDefinition {
    let mut definition = crate::specialists::specialist(
        JOB_DERIVER_ID,
        "Job deriver",
        "Lists the jobs that recur in a project, from the slice PolyWright built or the project \
         as it is: what the user does again and again, how often, and whether each needs a \
         panel or only a request to an agent.",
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

/// The slice planner's answer: a `SlicePlanned`.
pub(crate) fn slice_planned() -> Value {
    let item = crate::tools::save_item().parameters;
    json!({
        "$schema": DIALECT,
        "type": "object",
        "properties": {
            "summary": text("What the slice is, in a sentence or two the user reads before approving it."),
            "items": {
                "type": "array",
                "items": item,
                "description": "Each item it makes, in order: an item links only to items before it."
            },
            "media": {
                "type": "array",
                "description": "Each piece of media it makes, cheaply, by the agent that makes that kind.",
                "items": {
                    "type": "object",
                    "properties": {
                        "item": text("The item it fills, as kind/id: one of items."),
                        "slot": text("The item's part it fills."),
                        "agent": text("The id of the agent that makes it."),
                        "what": text("What to make, in a sentence."),
                        "units": {"type": "integer", "minimum": 1, "description": "How many units it takes: pictures, frames, seconds."},
                        "states": texts("For an animated part: the states this item has, by the names its kind declares (a frog's idle and hop of a kind whose beetles also walk). Leave it out for a part that isn't animated.")
                    },
                    "required": ["item", "agent", "what"],
                    "additionalProperties": false
                }
            },
            "code": {
                "type": "array",
                "maxItems": 3,
                "description": "The code or files that make it run, each a task a coder takes on alone.",
                "items": {
                    "type": "object",
                    "properties": {
                        "what": text("What it makes, as a task."),
                        "files": texts("The files it makes or changes, by path.")
                    },
                    "required": ["what"],
                    "additionalProperties": false
                }
            },
            "wire": text("How the pieces join up once made; empty when nothing needs joining."),
            "checks": texts("Commands that show it runs, beyond the project map's, exactly as the project gives them."),
            "notes": text("What the user should know, in a sentence or two; empty otherwise."),
            "deferred": {
                "type": "array",
                "description": "Each asset the user's request names that the slice doesn't make, and why it waits.",
                "items": {
                    "type": "object",
                    "properties": {
                        "what": text("The asset, as the request names it."),
                        "why": text("Why the slice leaves it for later.")
                    },
                    "required": ["what", "why"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["summary"],
        "additionalProperties": false
    })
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
                        "commands": texts("The commands it runs, as the project gives them.")
                    },
                    "required": ["id", "title", "frequency", "need"],
                    "additionalProperties": false
                }
            },
            "notes": text("What the user should know, in a sentence or two; empty otherwise.")
        },
        "required": ["jobs"],
        "additionalProperties": false
    })
}
