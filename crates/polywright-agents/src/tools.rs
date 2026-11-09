//! The conversational agents' tools, described to the model.
//!
//! Each schema mirrors its argument type in [`polywright_backend::tools`]:
//! a field with a serde default is optional here, every other field is
//! required, and enums use the types' snake_case names. The tests hold both
//! sides together.

use polywright_backend::ToolSpec;
use polywright_backend::tools::{
    ASK_USER, CHECK_CAPABILITY, CHECK_ENVIRONMENT, CREATE_SPECIALIST, DISPATCH_SPECIALIST,
    FOLLOW_UP_TASK, KEEP_ATTACHMENT, LIST_DIR, MESSAGE_TASK, PANEL_VERSIONS, PROPOSE_PROJECT,
    PROPOSE_VERSION_CONTROL, READ_FILE, READ_PANEL, RECORD_ASSUMPTION, REPORT_BUG, RESTORE_PANEL,
    SAVE_ITEM, SEARCH_FILES, STOP_TASK, TASK_STATUS,
};
use polywright_core::specialist::EDGE_CONDITIONS;
use serde_json::{Value, json};

mod first_step;
mod kinds;
pub(crate) use kinds::proposed_kind;
mod model;
mod stages;

use first_step::propose_structure;
use model::{edit_panel, find_items, merge_items, place_output};
use stages::stage_decls;

/// `Door`, as serde writes it.
pub(crate) const DOORS: [&str; 2] = ["one_way", "two_way"];
/// `Impact`, as serde writes it.
pub(crate) const IMPACTS: [&str; 2] = ["low", "high"];
/// `DecisionCategory`, as serde writes it.
pub(crate) const CATEGORIES: [&str; 14] = [
    "product",
    "design",
    "code",
    "testing",
    "dependencies",
    "architecture",
    "data",
    "destructive",
    "external",
    "spending",
    "security",
    "licensing",
    "environment",
    "other",
];
/// `AutonomyLevel`, as serde writes it.
pub(crate) const AUTONOMY_LEVELS: [&str; 3] = ["guide_me", "balanced", "autonomous"];
/// `Direction`, as serde writes it.
pub(crate) const DIRECTIONS: [&str; 2] = ["read", "write"];
/// `ConnectHow`'s kinds, as serde tags them.
pub(crate) const CONNECT_KINDS: [&str; 4] = ["api_key", "sign_in", "endpoint", "script"];
/// `Resolution`, as serde writes it.
pub(crate) const RESOLUTIONS: [&str; 7] = [
    "merged",
    "ours",
    "theirs",
    "rebase",
    "fork",
    "discard",
    "unresolved",
];
/// `FieldType`, as serde writes it.
pub(crate) const FIELD_TYPES: [&str; 5] = ["string", "number", "integer", "boolean", "list"];
/// `StepBy`, as serde writes it.
pub(crate) const STEP_BY: [&str; 4] = ["agent", "project_agent", "command", "user"];

/// What `live_view` on a dispatch means.
const LIVE_VIEW_HELP: &str = "True when the task adds or fixes the client the user's app uses to \
    render live into a panel's live_view: the specialist is then given the live view protocol to \
    write the client from, and checks it with `polywright surface-test`. False otherwise.";

/// What a specialist's `focus` is, wherever one is written.
const FOCUS_HELP: &str = "What its work centres on, in plain words about the work from the \
    user's request and the project's domain, such as \"the UI, not other parts of the \
    system\" or \"the docs and examples\". Never folders, paths or globs, and never a limit: \
    it changes whatever its tasks need elsewhere, properly, and says why. Leave it out for an \
    agent whose work goes wherever each task leads.";

/// What `new_panels` on a dispatch means.
const NEW_PANELS_HELP: &str = "For the panel_designer: the id of each new panel the task asks for, \
    one per distinct tool or editor (a level editor and a sprite editor are two panels, never one \
    tabbed panel), at most 6. It may create that many new panels, and one when this is left out; \
    an existing panel it may change is named by its id in the task.";

const CATEGORY_HELP: &str = "What the decision is about. product: behaviour and scope. design: \
    user-facing design and copy. code: structure inside the existing architecture. testing: tests \
    and verification. dependencies: adding, removing or upgrading them. architecture: core \
    technology and frameworks. data: the data model and stored data, including migrations. \
    destructive: deleting or overwriting work outside a task's copy of the project. external: pushing, \
    publishing, deploying, or sending anything off the machine. spending: money, or opting into \
    data sharing. security: credentials, secrets and access. licensing: licenses. environment: \
    the user's tools and setup, such as their Leviath installation. other: anything else. \
    architecture, data, destructive, external, spending, security, licensing and environment are \
    always one-way doors.";

const IMPACT_HELP: &str = "How much it matters. high: the user would want a say. low: a detail they are unlikely to care about.";

/// The Project Agent's tools. `specialists` are the ids it may dispatch.
pub(crate) fn project_agent(specialists: &[&str]) -> Vec<ToolSpec> {
    vec![
        read_file(),
        list_dir(),
        search_files(),
        check_environment(),
        ask_user(),
        record_assumption(),
        dispatch_specialist(specialists),
        follow_up_task(specialists),
        task_status(),
        message_task(),
        stop_task(),
        create_specialist(),
        check_capability(),
        keep_attachment(),
        save_item(),
        find_items(),
        merge_items(),
        place_output(),
        read_panel(),
        edit_panel(),
        panel_versions(),
        restore_panel(),
        report_bug(),
        propose_structure(),
    ]
}

/// The Project Creator's tools.
pub(crate) fn project_creator() -> Vec<ToolSpec> {
    vec![
        ask_user(),
        propose_project(),
        read_file(),
        list_dir(),
        check_environment(),
        check_capability(),
        propose_version_control(),
    ]
}

/// The Project Creator's tools for a codebase that already exists: it reads
/// the code first, so it can search it too.
pub(crate) fn existing_project_creator() -> Vec<ToolSpec> {
    vec![
        read_file(),
        list_dir(),
        search_files(),
        ask_user(),
        propose_project(),
        check_environment(),
        check_capability(),
        propose_version_control(),
    ]
}

fn spec(name: &str, description: &str, parameters: Value) -> ToolSpec {
    ToolSpec {
        name: name.to_string(),
        description: description.to_string(),
        parameters,
    }
}

fn read_file() -> ToolSpec {
    spec(
        READ_FILE,
        "Read a UTF-8 text file in the project. Each line comes back prefixed with its line \
         number: 400 lines by default, at most 2000 per call. Binary files are refused.",
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "The file, relative to the project root, such as src/main.js."
                },
                "start_line": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "The first line to return, starting at 1. Defaults to 1."
                },
                "max_lines": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 2000,
                    "description": "How many lines to return. Defaults to 400."
                }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
    )
}

fn list_dir() -> ToolSpec {
    spec(
        LIST_DIR,
        "List a directory in the project, directories first and marked with a trailing /. \
         Version control, dependency and build output folders (.git, node_modules, target, dist \
         and the like) are skipped.",
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "The directory, relative to the project root. Empty or . for the root."
                }
            },
            "required": [],
            "additionalProperties": false
        }),
    )
}

fn search_files() -> ToolSpec {
    spec(
        SEARCH_FILES,
        "Search the project's text files for a plain, case-insensitive substring. Each match \
         comes back as path:line: text. Large and binary files are skipped.",
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "The text to find. Not a regular expression."
                },
                "path": {
                    "type": "string",
                    "description": "Search only this directory, relative to the project root."
                },
                "max_results": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 200,
                    "description": "The most matches to return. Defaults to 50."
                }
            },
            "required": ["query"],
            "additionalProperties": false
        }),
    )
}

fn ask_user() -> ToolSpec {
    spec(
        ASK_USER,
        "Ask the user one question and wait for the answer, which comes back as this tool's \
         result. Every one-way door goes through here. Offer 2-4 options unless the answer is \
         open, such as a name. Recommend one only when the user's own evidence (what they said, \
         their files, check_environment) points to it, never out of habit. Call it on its own, \
         as the last call of your turn, and don't repeat the question in your reply.",
        json!({
            "type": "object",
            "properties": {
                "question": {
                    "type": "string",
                    "description": "The question, in one or two sentences. When you recommend an option, say which evidence points to it."
                },
                "options": {
                    "type": "array",
                    "maxItems": 4,
                    "description": "The choices, best first or in a natural order.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "label": {
                                "type": "string",
                                "description": "The option, in a few words."
                            },
                            "description": {
                                "type": "string",
                                "description": "What choosing it means, in one line."
                            }
                        },
                        "required": ["label"],
                        "additionalProperties": false
                    }
                },
                "recommended": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "The index in options, starting at 0, of the one the user's evidence points to. Leave it out when nothing they said or have points to one."
                },
                "allow_free_text": {
                    "type": "boolean",
                    "description": "Whether the user may answer in their own words. Defaults to true."
                },
                "long_answer": {
                    "type": "boolean",
                    "description": "Set true for an open-ended question whose answer is prose, such as the premise, the story or a description. The user gets a tall field and a Submit button, and Enter adds a line. Defaults to false: a short answer sent with Enter."
                },
                "door": {
                    "type": "string",
                    "enum": DOORS,
                    "description": "How reversible the decision is. one_way: hard or expensive to undo. two_way: cheap to undo."
                },
                "category": {
                    "type": "string",
                    "enum": CATEGORIES,
                    "description": CATEGORY_HELP
                },
                "impact": {
                    "type": "string",
                    "enum": IMPACTS,
                    "description": IMPACT_HELP
                }
            },
            "required": ["question", "door", "category", "impact"],
            "additionalProperties": false
        }),
    )
}

fn record_assumption() -> ToolSpec {
    spec(
        RECORD_ASSUMPTION,
        "Record a decision you made on a two-way door, so the user sees it and can change it. \
         The service applies the user's preferences: if it answers that you may not assume this, \
         ask the user with ask_user instead. Never for a one-way door.",
        json!({
            "type": "object",
            "properties": {
                "summary": {
                    "type": "string",
                    "description": "What was decided, in one line, such as \"Todo storage\"."
                },
                "assumption": {
                    "type": "string",
                    "description": "The choice you made, such as \"Keep todos in localStorage\"."
                },
                "rationale": {
                    "type": "string",
                    "description": "Why it fits this project, from what the user said or already has."
                },
                "category": {
                    "type": "string",
                    "enum": CATEGORIES,
                    "description": CATEGORY_HELP
                },
                "impact": {
                    "type": "string",
                    "enum": IMPACTS,
                    "description": IMPACT_HELP
                },
                "revert": {
                    "type": "string",
                    "description": "How to undo it, such as \"Undo the task from History\"."
                }
            },
            "required": ["summary", "assumption", "rationale", "category", "impact"],
            "additionalProperties": false
        }),
    )
}

fn dispatch_specialist(specialists: &[&str]) -> ToolSpec {
    spec(
        DISPATCH_SPECIALIST,
        "Hand one bounded, testable task to a specialist. It works in its own copy of the \
         project, and runs on its own: this returns at once, saying it started and giving the \
         task's id, and the conversation goes on. When it finishes, its card appears in the \
         conversation and its result is in the `tasks` context; task_status gives the whole \
         report.",
        json!({
            "type": "object",
            "properties": {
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
                "target": {
                    "type": "string",
                    "description": "For a specialist that produces items: the item its output fills, as kind/id. What it hands back replaces that item's files of the same slot. An id not taken yet makes that item: name a new item here. Left out, each new item is named after the file the run hands back, else after its kind."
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
                "inputs": {
                    "type": "object",
                    "additionalProperties": { "type": "string" },
                    "description": "Only for an agent the specialists context marks as installed in Leviath: values for the inputs it declares, by name, as that line lists them. Its work still goes in task. Leave it out for every other agent."
                },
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
                    "description": "Only for a specialist that makes an animated part (a kind's slot with animation states): which state, or which frame of a state (from 1), to draw again, keeping the key pose; `states`, only the states this item has when its kind declares more (a frog's idle and hop of a kind whose beetles walk); and `missing`, only the frames each state lacks, keeping those it has. Each state is drawn with the frames its part's spec declares. Leave it out to draw the whole animation in full: the states the part has, or every state its kind declares when it has none yet; name `states` to add one it lacks.",
                    "properties": {
                        "state": { "type": "string" },
                        "states": { "type": "array", "items": { "type": "string" } },
                        "missing": { "type": "boolean" },
                        "frame": { "type": "integer", "minimum": 1 }
                    },
                    "additionalProperties": false
                }
            },
            "required": ["specialist", "title", "task"],
            "additionalProperties": false
        }),
    )
}

fn follow_up_task(specialists: &[&str]) -> ToolSpec {
    spec(
        FOLLOW_UP_TASK,
        "Start a new task that builds on a finished one: changes to what it did, a fix, or the \
         next step. Its specialist is told what the earlier task did (its summary and changed \
         files), then your request. It runs on its own, like dispatch_specialist, and returns \
         at once with the new task's id. A task still running has no result yet: wait for its \
         card.",
        json!({
            "type": "object",
            "properties": {
                "from": {
                    "type": "string",
                    "description": "The id of the finished task it follows up on, as the `tasks` context shows it in brackets."
                },
                "specialist": {
                    "type": "string",
                    "enum": specialists,
                    "description": "The specialist's id; the earlier task's specialist when left out."
                },
                "title": {
                    "type": "string",
                    "description": "A short title for the task list, such as \"Fix the preview path\"."
                },
                "task": {
                    "type": "string",
                    "description": "What to do now and why: what to change about the earlier task's work, or the next step."
                },
                "constraints": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "What it must not do, one item each."
                },
                "acceptance": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "How to tell it is done, one concrete, checkable criterion each."
                },
                "live_view": {
                    "type": "boolean",
                    "description": LIVE_VIEW_HELP
                },
                "new_panels": {
                    "type": "array",
                    "items": { "type": "string", "pattern": "^[a-z0-9-]{1,64}$" },
                    "maxItems": 6,
                    "description": NEW_PANELS_HELP
                }
            },
            "required": ["from", "title", "task"],
            "additionalProperties": false
        }),
    )
}

fn task_status() -> ToolSpec {
    spec(
        TASK_STATUS,
        "Where a task stands, in full: its specialist, when it started, its status and stage, \
         and, once it has finished, its summary, changed files and notes. Leave task out for \
         every task in a line each. The `tasks` context already has the latest tasks; call this \
         for more.",
        json!({
            "type": "object",
            "properties": {
                "task": {
                    "type": "string",
                    "description": "The task's id, as the `tasks` context shows it in brackets. Leave it out for every task."
                }
            },
            "additionalProperties": false
        }),
    )
}

fn message_task() -> ToolSpec {
    spec(
        MESSAGE_TASK,
        "Tell a running task something, to adjust it without stopping it, such as \"use port \
         3000 instead\". Its agents read the message on their next turn and keep their work so \
         far. Returns whether it was delivered; a task whose current step does not take \
         messages, or one that has finished, is not told, and the result says which.",
        json!({
            "type": "object",
            "properties": {
                "task": {
                    "type": "string",
                    "description": "The running task's id, as the `tasks` context shows it in brackets."
                },
                "message": {
                    "type": "string",
                    "description": "What to tell it, in the user's words where they fit, and plainly enough that it can act on it alone."
                }
            },
            "required": ["task", "message"],
            "additionalProperties": false
        }),
    )
}

fn stop_task() -> ToolSpec {
    spec(
        STOP_TASK,
        "Stop a running task, when the user asks you to: its run is cancelled and what it did \
         so far is discarded. Its card shows when it has stopped. A task that has finished \
         cannot be stopped.",
        json!({
            "type": "object",
            "properties": {
                "task": {
                    "type": "string",
                    "description": "The task's id, as the `tasks` context shows it in brackets."
                }
            },
            "required": ["task"],
            "additionalProperties": false
        }),
    )
}

/// The parameters of a tool that names one panel.
fn panel_id() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {
                "type": "string",
                "pattern": "^[a-z0-9-]{1,64}$",
                "description": "The panel's id, such as open-todos."
            }
        },
        "required": ["id"],
        "additionalProperties": false
    })
}

fn read_panel() -> ToolSpec {
    spec(
        READ_PANEL,
        "Read a panel as it is now: its version, its file and its assets (web/, transforms/, \
         schemas/). To change it, dispatch the panel_designer and name the panel's id in the \
         task.",
        panel_id(),
    )
}

fn panel_versions() -> ToolSpec {
    spec(
        PANEL_VERSIONS,
        "List the versions PolyWright kept of a panel, newest first: each with its number, \
         when, who changed it and what changed. The newest is the panel as it is now.",
        panel_id(),
    )
}

fn restore_panel() -> ToolSpec {
    spec(
        RESTORE_PANEL,
        "Put one of a panel's versions back, by its number from panel_versions. The panel as it \
         is now is kept as a version too, so this can be undone.",
        json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "pattern": "^[a-z0-9-]{1,64}$",
                    "description": "The panel's id."
                },
                "version": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "The version's number, as panel_versions lists it."
                }
            },
            "required": ["id", "version"],
            "additionalProperties": false
        }),
    )
}

fn propose_project() -> ToolSpec {
    spec(
        PROPOSE_PROJECT,
        "Propose the project, whatever kind it is: software, a video channel, a shop's social \
         media, research. The user confirms first: accepting creates .polywright/ with its \
         `kinds`, has each of its `agents` designed, plans its panels from its kinds and \
         `workflow`, and starts the project setup specialist with `starting_setup` unless it is \
         empty. It sets up no version \
         control: settle that first with propose_version_control, and only when the evidence \
         says this project needs it. If they want changes, ask what, then propose again.",
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "The project's name."
                },
                "description": {
                    "type": "string",
                    "description": "What it is, in one or two sentences."
                },
                "kind": {
                    "type": "string",
                    "description": "What the project is, in the user's own words, such as \"a weekly YouTube channel\", \"social media for a bakery\" or \"static web app\"."
                },
                "tools": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "The tools the workflow uses: apps, services and languages, such as [\"DaVinci Resolve\", \"YouTube Studio\"] or [\"html\", \"javascript\"]. Only tools the user uses or agreed to, or the evidence shows."
                },
                "rationale": {
                    "type": "string",
                    "description": "Why these tools and this setup suit the project and the agents working on it, and the evidence behind them."
                },
                "autonomy": {
                    "type": "string",
                    "enum": AUTONOMY_LEVELS,
                    "description": "How much the user wants to be consulted on decisions that are easy to undo: guide_me, balanced or autonomous."
                },
                "starting_setup": {
                    "type": "string",
                    "description": "Precise instructions for the project setup specialist: the framework or toolchain the user chose, set up, and at most a hello-world skeleton that proves the build/run loop works (for software: the framework's manifest or config, one entry point that runs and shows hello world, the test runner with one trivial test when it has tests, and a README saying only how to build, run and test; for other work: only the tool configuration its workflow needs, or nothing). Never any content: no sprites, tilesets, levels, story, copy, checklists, templates, notes or code beyond hello world, and never a file inside a kind's folder; the project's agents make those later from the user's requests. Never a test command for a project that isn't software with tests. A .gitignore only if the project uses git. Leave it empty for a project that already exists, or when nothing needs setting up: empty means nothing is set up."
                },
                "kinds": {
                    "type": "array",
                    "items": proposed_kind(),
                    "description": "The kinds of things the project keeps and makes, one each, such as a character with its picture, a level with its tile map, a recipe with its photo, or a chapter with its text. Each becomes .polywright/kinds/<id>.yaml: what the panels edit and the agents take in and hand back. Leave it out for work that is only files the user keeps as they are."
                },
                "workflow": {
                    "type": "array",
                    "items": workflow_step(),
                    "description": "How the work flows, one step each, in order: the kinds a step works from and the kinds it makes, and who does it. The panels are planned from it, one per stage that edits a kind."
                },
                "agents": {
                    "type": "array",
                    "items": proposed_agent(),
                    "description": "The agents the project starts with: one for each workflow step `by` agent. Each is designed for this project once the user accepts, and makes its kinds under the user's autonomy setting."
                },
                "live_view": {
                    "type": "string",
                    "description": "Only when the project is an app that draws its own picture (a game, a simulation, a visualiser) and the user wants to watch or drive it in a panel: what to show, the app's exact run command and its language. Accepting the proposal is their approval: a coder adds the app's small client once the starting setup has landed. Leave it out otherwise."
                }
            },
            "required": ["name", "description", "kind", "rationale"],
            "additionalProperties": false
        }),
    )
}

/// A `WorkflowStep`, as the model writes it.
fn workflow_step() -> Value {
    let kinds = |description: &str| json!({"type": "array", "items": {"type": "string"}, "description": description});
    json!({
        "type": "object",
        "properties": {
            "step": {"type": "string", "description": "What it does, in a few words."},
            "from": kinds("The kinds it works from, by id."),
            "to": kinds("The kinds it makes or changes, by id."),
            "by": {
                "type": "string",
                "enum": STEP_BY,
                "description": "agent: one of `agents`, for what your connected models can't make (pictures, video, audio, 3D) or long work. project_agent: text the Project Agent writes in the conversation. command: a program on the user's machine that does it the same way every time, such as joining clips; only one the evidence shows is installed. user: the user, by hand."
            },
            "who": {"type": "string", "description": "For agent, its id in `agents`; for command, the program, such as \"ffmpeg\"; empty otherwise."}
        },
        "required": ["step", "by"],
        "additionalProperties": false
    })
}

/// A `ProposedAgent`, as the model writes it.
fn proposed_agent() -> Value {
    let text = |description: &str| json!({"type": "string", "description": description});
    json!({
        "type": "object",
        "properties": {
            "id": text("kebab-case, at most 40 characters, such as \"sprite-artist\"."),
            "name": text("Two or three words."),
            "purpose": text("What it does, what it works from and what it hands back, for the agent creator that designs it."),
            "consumes": kind_refs("The kinds it works from, by id, such as the items that keep its pictures consistent."),
            "produces": kind_refs("The kinds it makes: what its run hands back becomes items of these."),
            "read_only": {"type": "boolean", "description": "true when it only reads and reports."},
            "focus": text(FOCUS_HELP),
            "why": text("Why it needs an agent of its own, such as a type your connected models can't make (check_capability says which).")
        },
        "required": ["id", "name", "purpose", "why"],
        "additionalProperties": false
    })
}

fn check_environment() -> ToolSpec {
    spec(
        CHECK_ENVIRONMENT,
        "See what the user's own setup says about how they work, before you recommend version \
         control or any tool: whether this folder or one around it is already under version \
         control (git, Jujutsu, Mercurial, Subversion), what their other projects in their \
         projects folder use, whether git has a global identity, and which toolchains and \
         tools are installed. It reads, asks nothing and changes nothing.",
        json!({
            "type": "object",
            "properties": {},
            "required": [],
            "additionalProperties": false
        }),
    )
}

fn propose_version_control() -> ToolSpec {
    spec(
        PROPOSE_VERSION_CONTROL,
        "Ask the user whether to make this folder a git repository, with what is in it now as \
         the first commit. Call it only after check_environment, and only when the evidence says \
         this project needs version control: a planning-only or writing project may not. \
         PolyWright shows the user what check_environment found beside your reason; it is a \
         one-way door, so it is theirs to decide. The answer comes back as this tool's result. \
         Never for a folder that is already in a repository.",
        json!({
            "type": "object",
            "properties": {
                "reason": {
                    "type": "string",
                    "description": "Why this project needs version control, from the evidence, in one sentence the user reads, such as \"Your other projects use git, and this one is code.\""
                }
            },
            "required": ["reason"],
            "additionalProperties": false
        }),
    )
}

/// One `ContentNeed`, as the model writes it.
pub(crate) fn content_need() -> Value {
    json!({
        "type": "object",
        "properties": {
            "mime": {
                "type": "string",
                "description": "The mime type, lowercase type/subtype, such as model/stl, image/png or audio/wav."
            },
            "direction": {
                "type": "string",
                "enum": DIRECTIONS,
                "description": "read: the model takes this content in. write: the model hands it back."
            },
            "why": {
                "type": "string",
                "description": "Why the work needs it, in a few words the user can read, such as \"it reads the meshes\"."
            },
            "purpose": {
                "type": "string",
                "description": "For a write: what the media is for, in one or two lowercase words joined by _, such as music, speech, sound_effect, sprite, illustration, video or 3d_model. A type alone does not say which model can make it: a speech model cannot compose a song. Left out for a read."
            }
        },
        "required": ["mime", "direction"],
        "additionalProperties": false
    })
}

fn content_needs(description: &str) -> Value {
    json!({
        "type": "array",
        "items": content_need(),
        "description": description
    })
}

/// A list of `KindRef`s, as the model writes them.
pub(crate) fn kind_refs(description: &str) -> Value {
    json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "kind": {
                    "type": "string",
                    "description": "The kind's id, from the project's kinds."
                },
                "slot": {
                    "type": "string",
                    "description": "One of the kind's slots, such as \"frame\", when only that one is meant; left out for all of them."
                }
            },
            "required": ["kind"],
            "additionalProperties": false
        },
        "description": description
    })
}

fn create_specialist() -> ToolSpec {
    spec(
        CREATE_SPECIALIST,
        "Have the agent creator design a specialist for this project, when no specialist in your \
         list fits the work, or the work needs content they cannot handle. It reads the project \
         and designs one; PolyWright checks its declared model choices and capabilities, then \
         shows it to the user, who accepts or declines it. Leviath executes the ordered choices \
         in the graph. The result says which, with the \
         new specialist's id to dispatch it by. Call it on its own, as the last call of your \
         turn.",
        json!({
            "type": "object",
            "properties": {
                "purpose": {
                    "type": "string",
                    "description": "What the specialist is for: the kind of task it takes, what it works on in this project, what it reports, and why no specialist in your list can do it."
                },
                "needs": content_needs("The content its model must read or write that a text model may not handle, one item each. Leave it out when text and code are enough, or when consumes and produces say it."),
                "read_only": {
                    "type": "boolean",
                    "description": "true when it only reads and reports. false when it must change files; then each shell command it runs asks the user."
                },
                "consumes": kind_refs("The project's kinds it works from, such as the pictures that keep a look consistent. Leave it out when the work is not about the project's items."),
                "produces": kind_refs("The project's kinds it makes: what its run hands back becomes items of these kinds. Leave it out when it only changes files."),
                "focus": {
                    "type": "string",
                    "description": FOCUS_HELP
                }
            },
            "required": ["purpose", "read_only"],
            "additionalProperties": false
        }),
    )
}

fn check_capability() -> ToolSpec {
    spec(
        CHECK_CAPABILITY,
        "Check whether a model the user can reach handles some content, such as reading 3D \
         models (model/stl) or writing images (image/png). The result says, in words, whether \
         the model you run on handles it, and if not, which project specialists \
         can; whether a model the user has set up can; whether connecting a provider would, \
         which the user is offered; or whether nothing known can, in which case the user is \
         asked whether a web search may look for one.",
        json!({
            "type": "object",
            "properties": {
                "needs": content_needs("The content a model must read or write, one item each.")
            },
            "required": ["needs"],
            "additionalProperties": false
        }),
    )
}

fn keep_attachment() -> ToolSpec {
    let text = |description: &str| json!({"type": "string", "description": description});
    spec(
        KEEP_ATTACHMENT,
        "Keep something the user attached as part of the project: its file is written where \
         the kind keeps its items' files, and the item gets it as one of its parts, with its \
         record saying it came from the attachment. An existing item is updated; a new id \
         makes one. A two-way door: follow the user's autonomy setting. The result says where \
         the file went, or why it can't be kept.",
        json!({
            "type": "object",
            "properties": {
                "attachment": text("The attachment, as attachment/<id> from the `attachments` context."),
                "kind": text("The project kind to keep it as, such as \"character\"."),
                "item": text("The item's id, such as \"mira\": an existing item of the kind is updated, and a new id makes one."),
                "slot": text("The kind's part it fills, such as \"sheet\". Leave it out to use the first part that takes its type.")
            },
            "required": ["attachment", "kind", "item"],
            "additionalProperties": false
        }),
    )
}

pub(crate) fn save_item() -> ToolSpec {
    let text = |description: &str| json!({"type": "string", "description": description});
    spec(
        SAVE_ITEM,
        "Make or change an item of one of the project's kinds yourself, or a command item a Run button runs: set its fields, its \
         links to other items, and a text part you write, such as an episode's script, whose \
         file goes where the kind keeps its items' files. An existing item is changed and a new \
         id makes one; nothing is saved when the item wouldn't fit its kind. Pictures, clips \
         and other files come from agents and attachments, never from here. A two-way door: \
         follow the user's autonomy setting. The result says what was saved, or why not.",
        json!({
            "type": "object",
            "properties": {
                "kind": text("The project kind, such as \"episode\", or \"command\" for something a panel's Run button runs (fields: title, argv, category, cwd, timeout_s)."),
                "item": text("The item's id, such as \"biscuit-and-the-box\": an existing item of the kind is changed, and a new id makes one."),
                "fields": {
                    "type": "object",
                    "description": "Fields to set, by name, as the kind's fields say; null removes one. Fields left out keep their values."
                },
                "links": {
                    "type": "array",
                    "description": "Links to set, by the kind's ref: each replaces that ref's links.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": text("The kind's ref, such as \"cast\"."),
                            "items": {
                                "type": "array",
                                "items": {"type": "string"},
                                "description": "The items it links to, as kind/id, such as \"character/biscuit\"; they must exist. Empty clears it."
                            }
                        },
                        "required": ["name", "items"],
                        "additionalProperties": false
                    }
                },
                "text": {
                    "type": "object",
                    "description": "A text part to write whole, replacing the one it had.",
                    "properties": {
                        "slot": text("The kind's part it fills, such as \"script\"."),
                        "content": text("The whole text, such as the script in Markdown.")
                    },
                    "required": ["slot", "content"],
                    "additionalProperties": false
                }
            },
            "required": ["kind", "item"],
            "additionalProperties": false
        }),
    )
}

fn report_bug() -> ToolSpec {
    let text = |description: &str| json!({"type": "string", "description": description});
    spec(
        REPORT_BUG,
        "Draft a bug report about PolyWright itself, never about the user's project, and open \
         the Report dialog with it. The user checks the draft and chooses exactly what the report \
         includes there; nothing is sent until they confirm. The result says the dialog is open.",
        json!({
            "type": "object",
            "properties": {
                "title": text("The issue's title: what is broken, in a few words, such as \"The drawer closes when a task finishes\"."),
                "description": text("What went wrong, plainly, in a few sentences: what the user was doing and what PolyWright did."),
                "steps": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "How to make it happen, one step each, in order. Leave it out when nobody knows."
                },
                "expected": text("What the user expected to happen."),
                "actual": text("What happened instead, with any error message word for word."),
                "include_conversation": {
                    "type": "boolean",
                    "description": "Propose including this conversation in the report: true only when it shows the bug and would help someone fix it. Defaults to false. When true, tell the user in your reply that their conversation would be included, and that they can exclude it in the dialog."
                },
                "runs": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "The ids of tasks whose runs show the problem, as the tasks context lists them in brackets, such as task_0192. Their runs hold the specialists' work and messages."
                }
            },
            "required": ["title", "description"],
            "additionalProperties": false
        }),
    )
}

/// The bug filer's answer: a `BugFiled`.
pub(crate) fn bug_filed() -> Value {
    json!({
        "type": "object",
        "properties": {
            "issue_url": {
                "type": "string",
                "description": "The issue's address as the tool returned it; empty when no issue was made."
            },
            "gist_url": {
                "type": "string",
                "description": "The secret gist's address; left out when no gist was made."
            }
        },
        "required": ["issue_url"],
        "additionalProperties": false
    })
}

/// How the conflict resolver settled one file: a `FileResolved`, each
/// `resolve_file` worker's answer.
pub(crate) fn file_resolved() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": {
                "type": "string",
                "description": "The file, relative to the project root, exactly as the task names it; for a model conflict, its id as conflicts gives it."
            },
            "outcome": {
                "type": "string",
                "enum": RESOLUTIONS,
                "description": "merged: the file in the workspace holds the merge, with no conflict marker left (for a held change, value holds it). ours: the project's version wins. theirs: the task's (or agent's) version wins. rebase: a stale working copy moves onto the new version. fork: a stale working copy becomes a variant item. discard: a stale working copy or a held change is dropped. unresolved: it could not be settled safely, so the user decides."
            },
            "why": {
                "type": "string",
                "description": "Why, in one plain line a person can read."
            },
            "loses": {
                "type": "string",
                "description": "What the choice loses, in one plain line, when it loses something."
            },
            "value": {
                "description": "For a held field change settled as merged, the merged value."
            }
        },
        "required": ["path", "outcome", "why"],
        "additionalProperties": false
    })
}

/// The conflict resolver's answer: a `ConflictsResolved`.
pub(crate) fn conflicts_resolved() -> Value {
    json!({
        "type": "object",
        "properties": {
            "files": {
                "type": "array",
                "items": file_resolved(),
                "description": "Every conflicted file, exactly once."
            }
        },
        "required": ["files"],
        "additionalProperties": false
    })
}

/// The agent creator's answer: a `SpecialistDraft`.
pub(crate) fn specialist_draft() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {
                "type": "string",
                "description": "kebab-case: lowercase ASCII letters, digits and '-', at most 40 characters."
            },
            "name": {
                "type": "string",
                "description": "Two or three words in sentence case."
            },
            "description": {
                "type": "string",
                "description": "Two or three sentences for the Project Agent to choose it by."
            },
            "read_only": {
                "type": "boolean",
                "description": "true when no stage can change files or run commands."
            },
            "focus": {
                "type": "string",
                "description": FOCUS_HELP
            },
            "needs": content_needs("The content its model must read or write that its kinds do not already say. Usually empty when it consumes or produces kinds."),
            "model_reason": {
                "type": "string",
                "description": "Briefly explain why the ordered models and effort fit the workflow, including any output purpose or capability constraint."
            },
            "consumes": kind_refs("The project's kinds it takes in, from `kinds`."),
            "produces": kind_refs("The project's kinds it hands back, from `kinds`: each file its run hands back becomes an item of one of these, by its type."),
            "regions": {
                "type": "array",
                "description": "One entry per context region that is not a plain text input: why it is the kind and size it is, and what a continued run does with it. PolyWright reads the kind and budget from the graph.",
                "items": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "description": "The region's name in the graph's layout."},
                        "reason": {"type": "string", "description": "One line: what it holds and why that kind and size fit."},
                        "on_continue": {
                            "type": "string",
                            "enum": ["keep", "clear", "compact"],
                            "description": "What a follow-up task on a finished run does with it."
                        }
                    },
                    "required": ["name", "reason"],
                    "additionalProperties": false
                }
            },
            "stages": stage_decls(),
            "graph": {
                "type": "object",
                "description": "Its run graph: the JSON form of a Leviath [graph] table.",
                "properties": {
                    "inputs": {
                        "type": "array",
                        "items": {"type": "object", "required": ["name", "type"]}
                    },
                    "edges": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {"when": {"type": "string", "enum": EDGE_CONDITIONS}}
                        }
                    }
                }
            }
        },
        "required": ["id", "name", "description", "read_only", "stages", "graph"],
        "additionalProperties": false
    })
}

/// The provider scout's answer: a `ScoutReport`.
pub(crate) fn scout_report() -> Value {
    let text = json!({"type": "string"});
    json!({
        "type": "object",
        "properties": {
            "summary": {
                "type": "string",
                "description": "What was found, or why nothing fits, in one or two plain sentences."
            },
            "how": {
                "type": "object",
                "description": "How to connect it; left out when nothing fits.",
                "properties": {
                    "kind": { "type": "string", "enum": CONNECT_KINDS },
                    "provider": text,
                    "get_key_url": text,
                    "name": text,
                    "base_url": text,
                    "models": { "type": "array", "items": text },
                    "needs_key": { "type": "boolean" },
                    "source": text,
                    "steps": {
                        "type": "array",
                        "items": text,
                        "description": "How the user gets what it takes, one step each: signing up, picking a plan or subscription, where to make the key."
                    }
                },
                "required": ["kind"],
                "additionalProperties": false
            },
            "sources": {
                "type": "array",
                "items": text,
                "description": "The URLs that back it, primary sources first."
            },
            "models": {
                "type": "array",
                "items": text,
                "description": "The exact ids of the models found, as the provider names them."
            },
            "serves": {
                "type": "array",
                "items": text,
                "description": "What the models are made for, such as music, speech or sound_effect: only what the provider's own pages say."
            }
        },
        "required": ["summary"],
        "additionalProperties": false
    })
}
