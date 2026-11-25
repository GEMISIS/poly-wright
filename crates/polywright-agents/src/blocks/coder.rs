//! The block that changes code: PolyWright's coder under a block's name.
//!
//! It is the built-in coder's graph, as the built-in runs it (its roles'
//! models, its run rules, its answer held to a
//! [`CodeReport`](polywright_core::report::CodeReport)), with the four
//! inputs every block takes beside `task` added, each in a region of its
//! own that every stage is told about. Nothing else differs, so a fix to
//! the coder is a fix to the block.
//!
//! It hands back no file: its changes are the difference it leaves in the
//! run's working directory, the task's copy of the project, which PolyWright
//! lands as it lands the coder's.

use polywright_backend::SpecialistDefinition;
use serde_json::{Value, json};

use crate::CODER_ID;

/// The inputs every block takes beside `task`, as the coder is given them:
/// each one's name, its region's share of the window, and what it holds.
const COMMON: [(&str, &str, &str); 4] = [
    (
        "instructions",
        "2%",
        "The standing instructions of the agent this run works as: how it always works, and \
         what it always or never does.",
    ),
    (
        "context",
        "2%",
        "What else is known that the change should fit: the item it is for, its other pieces \
         and the items it links to, in words.",
    ),
    (
        "spec",
        "1%",
        "What the code's piece is kept as: where its file lives and what it must hold to.",
    ),
    (
        "note",
        "1%",
        "What to change this time: the user's note, or what a check of an earlier change found.",
    ),
];

/// The coder as a block: the built-in's definition, its graph given the
/// inputs of [`COMMON`] and a region for each.
pub(super) fn definition() -> SpecialistDefinition {
    let mut coder = crate::specialists::all()
        .into_iter()
        .find(|built_in| built_in.id == CODER_ID)
        .expect("the coder is a built-in");
    let graph = &mut coder.graph;
    let inputs = graph["inputs"]
        .as_array_mut()
        .expect("the coder has inputs");
    // After `task`, in the order every block lists them.
    for (at, (name, _, description)) in COMMON.iter().enumerate() {
        let input = json!({
            "name": name,
            "type": {"kind": "text", "multiline": true},
            "description": description,
            "binds": [{"region": name}],
        });
        inputs.insert(at + 1, input);
    }
    let regions: &mut Vec<Value> = graph["layout"]["regions"]
        .as_array_mut()
        .expect("the coder has regions");
    // With the other inputs, which are stable and sent first.
    for (at, (name, budget, description)) in COMMON.iter().enumerate() {
        let region = json!({
            "name": name,
            "kind": "pinned",
            "budget": budget,
            "volatility": "stable",
            "description": description,
            "describe_in_prompt": true,
        });
        regions.insert(at + 1, region);
    }
    coder
}
