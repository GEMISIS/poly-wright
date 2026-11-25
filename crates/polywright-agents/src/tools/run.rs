//! The `run` tool: one of the project's own agents run on its items.
//!
//! Which agents it may name is the project's, so its `agent` names none
//! here: the Project Agent's turn adds them
//! (`polywright_project_agent::context::dispatchable`), and leaves the tool
//! out while the project has none.

use polywright_backend::ToolSpec;
use polywright_backend::tools::{MAX_STEPS, RUN};
use serde_json::{Value, json};

use super::spec;

/// What `run` does, for the model.
const ABOUT: &str = "Run one of this project's own agents (those made for it, listed in your \
    instructions) on one or more of its items: one task an item, side by side, each filling the \
    piece of the item the agent makes. It works for every agent made for the project that is a \
    hookup of a block; one saved in the old format, with a graph of its own, no longer runs, and \
    run says so and what the user can do. Like dispatch_specialist, it returns at \
    once, saying what started; each task's card appears in the conversation when it finishes, \
    and its result is in the `tasks` context. Built-in agents are not run with it: hand them \
    work with dispatch_specialist.";

/// What `then` is for.
const THEN_HELP: &str = "Runs that need this one's result, in the order they run: each entry is \
    a run as this call is (its own agent, items, piece and note), with no `then` of its own. Use \
    it whenever the user asks for one thing and then another (\"draw the frames, then film the \
    beat\"), and whenever a run is refused for a piece that must exist first: run what makes \
    that piece, with the refused run in its `then`. Everything is checked before anything \
    starts, the user is asked once for the whole plan, and each step starts by itself when the \
    one before has landed. When a step fails or is stopped, the steps after it never start, and \
    you are told which did not run and why.";

/// The properties of one run: the call's own, and each step of its
/// `then`.
fn properties() -> Value {
    json!({
        "agent": {
            "type": "string",
            "description": "The agent's id, from this project's own agents in your instructions."
        },
        "items": {
            "type": "array",
            "items": { "type": "string" },
            "minItems": 1,
            "description": "The items it fills, each as kind/id, such as \"frame/opening\": one task each. Save a new item first with save_item, then name it here."
        },
        "piece": {
            "type": "string",
            "description": "The one piece of each item it fills, by name, such as \"picture\"; leave it out to fill whichever piece its output fits."
        },
        "note": {
            "type": "string",
            "description": "What to make or change this time, in the user's words, such as \"darker, at night\". Leave it out when the item's own pieces say all of it."
        }
    })
}

/// `run`.
pub(super) fn run_agent() -> ToolSpec {
    let step = json!({
        "type": "object",
        "properties": properties(),
        "required": ["agent", "items"],
        "additionalProperties": false
    });
    let mut properties = properties();
    properties["then"] = json!({
        "type": "array",
        "items": step,
        "maxItems": MAX_STEPS - 1,
        "description": THEN_HELP
    });
    spec(
        RUN,
        ABOUT,
        json!({
            "type": "object",
            "properties": properties,
            "required": ["agent", "items"],
            "additionalProperties": false
        }),
    )
}
