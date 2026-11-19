//! The Panel Proposer's tools: what it reads the project with, and the two
//! it proposes with, `set_proposal` (what the panel is for and holds) and
//! `draft_panel` (its spec, checked before it is kept). It has no tool
//! that writes a file, changes an item or starts anything: a proposal
//! changes nothing in the project until the user builds it.

use polywright_backend::ToolSpec;
use polywright_backend::tools::{
    DESCRIBE_CATALOG, DRAFT_PANEL, DROP_PANEL, PROPOSE_PANEL, READ_PANEL, SET_PROPOSAL,
    SUGGEST_PANEL,
};
use serde_json::json;

use super::{check_environment, find_items, list_dir, panel_id, read_file, search_files, spec};

/// propose_panel: the Project Agent's way to a new panel or a rework of
/// one, which opens a proposal and writes nothing.
pub(super) fn propose_panel() -> ToolSpec {
    spec(
        PROPOSE_PANEL,
        "Open a proposal for a new panel, or for a rework of one that exists. The Panel \
         Proposer works the panel out with the user in the proposal's own window, shows them a \
         draft drawn with the project's real items, and builds nothing until they press Build \
         it. Answers at once: say in a sentence that the proposal is open, and leave the panel \
         to it. One panel per call.",
        json!({
            "type": "object",
            "properties": {
                "goal": {
                    "type": "string",
                    "description": "What the user wants the panel for, as far as they said: the work they want to do in it, never how the panel should be laid out or what it must not have."
                },
                "panel": {
                    "type": "string",
                    "description": "The existing panel to rework, by id. Leave it out for a new panel."
                },
                "findings": {
                    "type": "string",
                    "description": "What you found that the proposer should know: which files run the thing, which commands and items there are for it, what the app lacks (a live view client). Facts only."
                }
            },
            "required": ["goal"],
            "additionalProperties": false
        }),
    )
}

/// suggest_panel: the Project Agent's way to offer a panel, as a card the
/// user can add; it opens nothing and never waits.
pub(super) fn suggest_panel() -> ToolSpec {
    spec(
        SUGGEST_PANEL,
        "Offer the user a panel worth adding to this project. It shows as a card with an Add \
         button beside what PolyWright found in the project, opens nothing, builds nothing and \
         answers at once. One panel per call, three at most at a time. For a panel the user \
         asked for directly, call propose_panel instead.",
        json!({
            "type": "object",
            "properties": {
                "title": {
                    "type": "string",
                    "description": "What the panel is called, two to four words, such as Task board."
                },
                "why": {
                    "type": "string",
                    "description": "What it shows and why it would help this project, in one short sentence."
                }
            },
            "required": ["title", "why"],
            "additionalProperties": false
        }),
    )
}

/// The Panel Proposer's tools.
pub(crate) fn panel_proposer() -> Vec<ToolSpec> {
    vec![
        read_file(),
        list_dir(),
        search_files(),
        find_items(),
        read_panel(),
        check_environment(),
        describe_catalog(),
        set_proposal(),
        draft_panel(),
        drop_panel(),
    ]
}

/// read_panel, as the proposer uses it: to see a panel it is asked to
/// rework.
fn read_panel() -> ToolSpec {
    spec(
        READ_PANEL,
        "Read a panel as it is now: its version, its file and its assets. Read the panel a \
         proposal reworks before you propose its change, and keep what the request does not \
         change.",
        panel_id(),
    )
}

/// describe_catalog: every component, pack and transform, with its props.
fn describe_catalog() -> ToolSpec {
    spec(
        DESCRIBE_CATALOG,
        "The panel components, controller packs and transforms there are, each with what it \
         accepts and its exact props. Read it when a draft needs a prop the panel format \
         above does not spell out.",
        json!({
            "type": "object",
            "properties": {},
            "required": [],
            "additionalProperties": false
        }),
    )
}

/// set_proposal: the proposal's words, whole, each time.
fn set_proposal() -> ToolSpec {
    spec(
        SET_PROPOSAL,
        "Write the proposal the user reads beside the draft: what the panel is for, what it \
         holds, what the project needs first, and what it can't do yet. Send the whole \
         proposal every time, as it now stands; it replaces the one before.",
        json!({
            "type": "object",
            "properties": {
                "title": {"type": "string", "description": "The panel's title, a word or two."},
                "panel_id": {
                    "type": "string",
                    "pattern": "^[a-z0-9-]{1,64}$",
                    "description": "The panel's id: lowercase letters, digits and dashes. The reworked panel's own id for a rework."
                },
                "purpose": {"type": "string", "description": "What the user does in the panel, in a sentence or two, in their words for it."},
                "main": {
                    "type": "object",
                    "description": "The one thing the panel is for, when the request is for one above all (the game running, a map, a diagram): the built panel is held to showing it.",
                    "properties": {
                        "component": {"type": "string", "description": "The catalog component that shows it, such as view.preview_frame."},
                        "what": {"type": "string", "description": "What it is, in a few words, as the request says it."}
                    },
                    "required": ["component", "what"],
                    "additionalProperties": false
                },
                "sections": {
                    "type": "array",
                    "description": "Each part of the panel, in the order the user meets them.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string", "description": "What the part is called."},
                            "shows": {"type": "string", "description": "What it shows, and from which of the project's kinds or items."},
                            "controls": {"type": "array", "items": {"type": "string"}, "description": "What the user does in it, a control each, in plain words."}
                        },
                        "required": ["name", "shows"],
                        "additionalProperties": false
                    }
                },
                "needs_first": {
                    "type": "array",
                    "description": "What the project lacks that the panel needs. Each is made first, in this order, when the user presses Build it, which approves them all: write exactly what will be made. Each entry is one of five needs, named by `need`, with that need's fields: kind (id, fields, why): a kind of item the project does not keep; items (kind, items, why): items to make, of a kind the project keeps or a kind need above; command (id, title, argv, why): a command the project has no command item for; live_view (command, why): the app drawing live into the panel, through a small client added to it that does nothing unless PolyWright launches it; task (specialist, title, what, reads): work for one of the project's agents, such as making the code read the values the panel edits.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "need": {"enum": ["kind", "items", "command", "live_view", "task"], "description": "Which need this is."},
                            "id": {"type": "string", "description": "kind: the kind's id, a short lowercase word such as tuning. command: its id; the draft names it command/<id>."},
                            "fields": {
                                "type": "array",
                                "description": "kind: every field an item of it holds. The user approves these with the panel.",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "name": {"type": "string", "description": "The field's name, in snake_case."},
                                        "holds": {"type": "string", "description": "What it holds: text, number, integer, boolean, an enum's choices as a|b|c, or a link to an item of another kind as link:<kind> (links:<kind> for any number of them)."},
                                        "about": {"type": "string", "description": "What it is for, with its unit when it has one. Never its value today: that goes on the item."}
                                    },
                                    "required": ["name", "holds", "about"],
                                    "additionalProperties": false
                                }
                            },
                            "kind": {"type": "string", "description": "items: their kind, by id."},
                            "items": {
                                "type": "array",
                                "description": "items: each item to make.",
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "id": {"type": "string", "description": "The item's id: lowercase letters, digits, - and _. The draft names it <kind>/<id>."},
                                        "name": {"type": "string", "description": "What it is called."},
                                        "fields": {"type": "object", "description": "The values it is made with, by its kind's field names, read from the project's code and files: {\"gravity\": 0.5, \"status\": \"working\"}. The draft shows them and the build saves them. An item you leave without values shows blank."},
                                        "links": {"type": "object", "description": "The items it links to, by its kind's links: each link's name to the item it points at as kind/id, or to a list of them: {\"tuning\": \"tuning/physics\"}. Each is an item the project has, or one listed before this one."}
                                    },
                                    "required": ["id", "name"],
                                    "additionalProperties": false
                                }
                            },
                            "title": {"type": "string", "description": "command: what its Run button says, such as Build. task: the task's title."},
                            "argv": {"type": "array", "items": {"type": "string"}, "description": "command: what it runs, the program then each argument, as the project's own files say."},
                            "command": {"type": "string", "description": "live_view: the command that runs the app, by key (command/<id>): one the project has, or a command need above."},
                            "specialist": {"type": "string", "description": "task: the agent, by id: one `kinds` lists, or a built-in."},
                            "what": {"type": "string", "description": "task: what it is to do, bounded, in a few sentences."},
                            "reads": {"type": "array", "items": {"type": "string"}, "description": "task: the items whose values the code is to read once the task is done, by key (kind/id), each one the project has or one listed before the task. The agent is handed them and where their values go, and the build stops if the code does not end up reading them."},
                            "why": {"type": "string", "description": "kind, items, command, live_view: why the panel needs it, in a sentence the user reads."}
                        },
                        "required": ["need"],
                        "additionalProperties": false
                    }
                },
                "cant_do_yet": {
                    "type": "array",
                    "description": "What the request asked for that no panel can do yet. Said here, never as text on the panel.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "what": {"type": "string", "description": "What it is."},
                            "why": {"type": "string", "description": "Why not."}
                        },
                        "required": ["what", "why"],
                        "additionalProperties": false
                    }
                },
                "assumptions": {"type": "array", "items": {"type": "string"}, "description": "What you decided without asking, a sentence each, for the user to correct."}
            },
            "required": ["title", "panel_id", "purpose", "sections"],
            "additionalProperties": false
        }),
    )
}

/// draft_panel: the proposal's spec, whole, checked before it is kept.
fn draft_panel() -> ToolSpec {
    spec(
        DRAFT_PANEL,
        "Write the proposed panel's draft: its whole spec, as the panel format above describes \
         it. It is checked as a built panel's is, and drawn for the user with the project's \
         real items once it passes; a refusal lists every problem with the exact edit that \
         fixes it, so make those edits and send the whole spec again. It may bind a kind, an \
         item or a command that set_proposal lists under needs_first, as if it were there. \
         Nothing is written to the project.",
        json!({
            "type": "object",
            "properties": {
                "spec": {"type": "string", "description": "The panel's spec, whole, as YAML."}
            },
            "required": ["spec"],
            "additionalProperties": false
        }),
    )
}

/// drop_panel: take one panel out of a set of proposed panels.
fn drop_panel() -> ToolSpec {
    spec(
        DROP_PANEL,
        "Only when the `proposal` context says this proposal is a set of panels: take one \
         panel out of the set, with its draft, when the user doesn't want it. The set keeps at \
         least one panel. Nothing is written to the project.",
        json!({
            "type": "object",
            "properties": {
                "panel_id": {"type": "string", "description": "The id of the panel to drop, as its set_proposal named it."}
            },
            "required": ["panel_id"],
            "additionalProperties": false
        }),
    )
}
