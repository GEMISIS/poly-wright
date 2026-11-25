//! The `dispatch_specialist` tool: one bounded task handed to a
//! specialist.

use polywright_backend::ToolSpec;
use polywright_backend::tools::{DISPATCH_SPECIALIST, MAX_STEPS};
use serde_json::json;

use super::{LIVE_VIEW_HELP, NEW_PANELS_HELP, installed, spec};

/// `dispatch_specialist`, naming one of `specialists`.
pub(super) fn dispatch_specialist(specialists: &[&str]) -> ToolSpec {
    let mut properties = properties(specialists);
    // A later step is a dispatch as the call's own is, with no steps of
    // its own: the plan stays flat.
    let step = json!({
        "type": "object",
        "properties": properties.clone(),
        "required": ["specialist", "title", "task"],
        "additionalProperties": false
    });
    properties["then"] = json!({
        "type": "array",
        "items": step,
        "maxItems": MAX_STEPS - 1,
        "description": THEN_HELP
    });
    spec(
        DISPATCH_SPECIALIST,
        "Hand one bounded, testable task to a specialist. It works in its own copy of the \
         project, and runs on its own: this returns at once, saying it started and giving the \
         task's id, and the conversation goes on. When it finishes, its card appears in the \
         conversation and its result is in the `tasks` context; task_status gives the whole \
         report.",
        json!({
            "type": "object",
            "properties": properties,
            "required": ["specialist", "title", "task"],
            "additionalProperties": false
        }),
    )
}

/// What `then` is for.
const THEN_HELP: &str = "Work that needs this dispatch's result, in the order it runs: each \
    entry is a dispatch as this call is (its own specialist, title, task, items, target or \
    targets), with no `then` of its own. Use it whenever the user asks for one thing and then \
    another (\"make the tile set, then lay out the level\"), and whenever a dispatch is refused \
    for a piece that must exist first (a character's reference picture before its frames): \
    dispatch what makes that piece, with the refused dispatch in its `then`. Everything is \
    checked before anything starts, the user is asked once for the whole plan, and each step \
    starts by itself when the one before has landed. When a step fails or is stopped, the \
    steps after it never start, and you are told which did not run and why.";

/// The properties of one dispatch, naming one of `specialists`: the call's
/// own, and each step of its `then`.
fn properties(specialists: &[&str]) -> serde_json::Value {
    json!({
                "specialist": {
                    "type": "string",
                    "enum": specialists,
                    "description": "The specialist's id, from the list in your instructions."
                },
                "title": {
                    "type": "string",
                    "description": "A short title for the task list, such as \"Add a due date to todos\"."
                },
                "task": {
                    "type": "string",
                    "description": "What to do and why: the files, the behaviour, and the decisions already made. The specialist knows nothing else about the conversation."
                },
                "constraints": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "What it must not do, one item each, such as \"No new dependencies\"."
                },
                "acceptance": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "How to tell it is done, one concrete, checkable criterion each, including the tests that must pass."
                },
                "live_view": {
                    "type": "boolean",
                    "description": LIVE_VIEW_HELP
                },
                "items": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "The project's items it works from, each as kind/id, such as \"shot/opening\": their files are attached for it to see, and their fields and links, with the items they link to, are put in its context."
                },
                "copy": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Items copied for the task, each as kind/id: source material it places where the task says (into a new item, onto another, of another kind) and never changes. Their fields, links and files go in its copied context, and it carries them with its propose_copy tool. For a plain copy that needs no agent, use copy_item yourself instead. Only for an agent made for this project that works on items."
                },
                "target": {
                    "type": "string",
                    "description": "For a specialist that produces items: the item its output fills, as kind/id. What it hands back replaces that item's files of the same slot. Save a new item first with save_item, then name it here. Left out, each new item is named after the file the run hands back, else after its kind."
                },
                "targets": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "In place of target, when the same task fills several items (a picture for each of four frames): each item as kind/id. One task starts for each, with that item as its target, and the user is asked once for them all. They run side by side, so none sees what another makes: when each must follow the one before, give each its own step in `then` instead."
                },
                "slot": {
                    "type": "string",
                    "description": "With target: the one part of it the task fills, by its slot name, such as \"icon\". Its output lands there alone, and only that part is drawn or animated. Leave it out to fill whichever of the target's parts its output's type fits."
                },
                "count": {
                    "type": "integer",
                    "minimum": 2,
                    "description": "With slot, for a part that keeps many files: how many files to make, one per piece (six tiles are six files). Say the pieces in task too. A run that makes fewer is reported short."
                },
                "missing": {
                    "type": "boolean",
                    "description": "With slot, for a part that keeps many files: make only the files it lacks (of count, or of the pieces its item names), keeping those it has. For a task reported short."
                },
                "file": {
                    "type": "string",
                    "description": "Only for the media-editor, and required for it: the one picture, sound or video it changes in place, by its path from the project root, such as \"art/cover.png\". Use it when the user asks to change what is there and keep the rest, an item's part included, whether or not an agent makes that part; making a part again, from its item's fields or new ones, is the work of the agent that makes it, with target and slot. Never the sheet of an animated part: the agent that makes the part changes it, with `animation` {\"change\": true}. Its changed file lands over it; when it is an item's part, that part is updated."
                },
                "inputs": installed::inputs(false),
                "new_panels": {
                    "type": "array",
                    "items": { "type": "string", "pattern": "^[a-z0-9-]{1,64}$" },
                    "maxItems": 6,
                    "description": NEW_PANELS_HELP
                },
                "focus": {
                    "type": "string",
                    "description": "Optional: what this task centres on, in plain words about the work, such as \"the save dialog's layout\". Never folders or paths, and never a limit: the specialist still changes what the task needs elsewhere, and says why."
                },
                "ambiguous": {
                    "type": "boolean",
                    "description": "true when the task itself is ambiguous: what is wanted, or how, still has to be investigated or clarified, such as a bug with no known cause, a feature whose requirements aren't settled, or an open design question. The specialist's planning and investigating then get more careful thought. Leave it out for a well-defined task, however long."
                },
                "animation": {
                    "type": "object",
                    "description": "Only for a specialist that makes an animated part (a kind's slot with animation states): which state, or which frame of a state (from 1), to draw again, keeping the key pose; `states`, only the states this item has when its kind declares more (a frog's idle and hop of a kind whose beetles walk); and `missing`, only the frames each state lacks, keeping those it has. Each state is drawn with the frames its part's spec declares. Leave it out to draw the whole animation in full: the states the part has, or every state its kind declares when it has none yet; name `states` to add one it lacks. `change`: change what the part has, as `task` asks (an outline, a color), rather than make it again: its key pose is redrawn from the one it has, then each frame it has from that frame, with the change and nothing else, no frame added or left out; with `state` (and `frame`), only those. Each picture is paid for, so a change of a whole sheet costs one picture per frame and one for the key pose.",
                    "properties": {
                        "state": { "type": "string" },
                        "states": { "type": "array", "items": { "type": "string" } },
                        "missing": { "type": "boolean" },
                        "frame": { "type": "integer", "minimum": 1 },
                        "change": { "type": "boolean" }
                    },
                    "additionalProperties": false
                }
    })
}
