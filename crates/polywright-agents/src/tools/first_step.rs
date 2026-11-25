//! The Project Agent's tool for a project the user describes: proposing
//! the structure the user approves before anything is created.

use polywright_backend::ToolSpec;
use polywright_backend::tools::PROPOSE_STRUCTURE;
use serde_json::json;

use super::spec;

/// propose_structure: the items, panels and first tasks for what the user
/// described, put to them before anything exists.
pub(super) fn propose_structure() -> ToolSpec {
    spec(
        PROPOSE_STRUCTURE,
        "When the user describes what they are making rather than asking for one thing: propose \
         its structure from their description, as the kinds it keeps, the agents that make \
         what a model makes, the items to make first, the panels to build and the first \
         tasks. The user approves first: accepting makes the kinds, each with a working \
         panel of its own, has each agent designed and saved with no second question (its \
         button shows in its kind's panel once it is), saves the items empty, has the \
         panel builder arrange each panel proposed from its request (each on a task of its own; \
         its card shows in the chat when it is made), and lists the tasks for the user to start \
         one by one; nothing else is created or run. Call it once per proposal, as the last call of your turn; if the user \
         wants changes, call it again with them.",
        json!({
            "type": "object",
            "properties": {
                "summary": {
                    "type": "string",
                    "description": "What is being made, in a sentence or two the user reads before approving."
                },
                "kinds": {
                    "type": "array",
                    "description": "What the project keeps, when it has no place for it yet: each kind to make, or pieces to add to one it has, written exactly as set_kind takes it (a beat with its name, summary and screenplay; a frame with its beat, its picture and its shot notes). List a kind before the kinds that link to it. Each new kind gets a working panel of its own when the user accepts, so propose no panel for it.",
                    "items": super::set_kind::parameters()
                },
                "agents": {
                    "type": "array",
                    "description": "One agent for each file piece a model should make: a frame's picture, a shot's clip, a track's audio, a creature's sprite, a level's map. Each produces the kind that holds the piece, with `slot` the piece's name, and consumes the kinds it works from (the linked items its picture must agree with). Without one, nothing can fill that piece but the user's own files. Call check_capability first for the types they make. Text the user or you write needs none.",
                    "items": super::proposed_agent()
                },
                "items": {
                    "type": "array",
                    "description": "The items to make first, in order: the few the user named or the work needs to start, each of one of the project's kinds or of the kinds proposed here, with no parts (the agents and editors fill those later).",
                    "items": {
                        "type": "object",
                        "properties": {
                            "kind": {"type": "string", "description": "The item's kind, by id: one of the project's kinds."},
                            "item": {"type": "string", "description": "Its id: lowercase letters, digits, - and _."},
                            "name": {"type": "string", "description": "What it is called, in a few words."},
                            "fields": {"type": "object", "description": "Fields to set from the user's words, by name; leave out what they did not say.", "additionalProperties": true}
                        },
                        "required": ["kind", "item"],
                        "additionalProperties": false
                    }
                },
                "panels": {
                    "type": "array",
                    "maxItems": 6,
                    "description": "Panels beyond the one each kind has of its own, at most six: one that shows kinds together (a list of one kind beside the pieces of another it links to), or one kind arranged another way. A kind's own panel already lists its items and shows the picked one's pieces, each where it is worked on (a tile map is painted and its things placed there, a picture is looked at or painted on, a sound or clip plays), so list none that only repeats it. Each is arranged by the panel builder once the kinds are made.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": {"type": "string", "description": "The panel's id: lowercase letters, digits and dashes."},
                            "title": {"type": "string", "description": "Its title."},
                            "request": {"type": "string", "description": "What it is for, in plain words: which kinds it shows, how they go together, and what the user does there. The panel builder arranges the panel from this, over the kinds and pieces as they are named here."}
                        },
                        "required": ["id", "title", "request"],
                        "additionalProperties": false
                    }
                },
                "tasks": {
                    "type": "array",
                    "description": "The first tasks, in the order they should run, each one bounded job for one specialist. They are listed for the user to start, never started here.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "title": {"type": "string", "description": "A few words for the task list."},
                            "what": {"type": "string", "description": "What the task does."},
                            "specialist": {"type": "string", "description": "The specialist or project agent that does it, by id; leave it out when unsure."}
                        },
                        "required": ["title", "what"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["summary"],
            "additionalProperties": false
        }),
    )
}
