//! The project explorer: the graph that reads a whole project before
//! PolyWright sets it up, and the schema of the map it hands back.
//!
//! The schema is written to match [`polywright_core::project_map::ProjectMap`]
//! exactly, field for field, and a test keeps the two in step. It leaves out
//! what PolyWright fills itself: each area's counts and types, the totals,
//! and whether the map was explored.

use polywright_backend::SpecialistDefinition;
use serde_json::{Value, json};

use crate::PROJECT_EXPLORER_ID;

/// The explorer's graph, as written.
pub(crate) const PROJECT_EXPLORER: &str = include_str!("graphs/project_explorer.toml");

/// The project explorer. Its output stage's schema is the `ProjectMap`
/// PolyWright parses its answer into.
pub(crate) fn project_explorer() -> SpecialistDefinition {
    let mut definition = crate::specialists::specialist(
        PROJECT_EXPLORER_ID,
        "Project explorer",
        "Reads every area of a project that already has files, before PolyWright sets it \
         up, and maps what it is: its kinds of work, structure, workflows, docs and \
         conventions, the tools it uses, the kinds of things it keeps with their patterns on \
         disk, and what the files can't answer.",
        true,
        PROJECT_EXPLORER,
    );
    crate::specialists::set_schema(&mut definition.graph, project_map());
    definition
}

/// The schema of the map the explorer hands back.
pub(crate) fn project_map() -> Value {
    let text = |description: &str| json!({"type": "string", "description": description});
    let texts = |description: &str| json!({"type": "array", "items": {"type": "string"}, "description": description});
    let object = |properties: Value, required: &[&str]| {
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false
        })
    };
    let list = |item: Value, description: &str| json!({"type": "array", "items": item, "description": description});
    json!({
        "type": "object",
        "properties": {
            "summary": text("What the project is and who it is for, in two or three sentences."),
            "domains": list(object(json!({
                "domain": {"type": "string", "enum": DOMAIN_IDS},
                "evidence": texts("The files and facts that say so.")
            }), &["domain", "evidence"]), "Each kind of work it is, the strongest first."),
            "structure": list(object(json!({
                "path": text("The area's path, as prescan gives it."),
                "holds": text("What it holds, in a sentence.")
            }), &["path", "holds"]), "One entry per area the task names."),
            "workflows": list(object(json!({
                "stage": text("build, run, test, lint, export, render, deploy or another word."),
                "command": text("The command, exactly as the project gives it."),
                "source": text("Where the project gives it, as path:line.")
            }), &["stage", "command", "source"]), "The commands its work runs."),
            "docs": list(object(json!({
                "path": text("The document's path."),
                "about": text("What it says, in a sentence.")
            }), &["path", "about"]), "The documents that say how it works."),
            "conventions": texts("How its files are named and kept, one per entry."),
            "tools": list(object(json!({
                "name": text("Its name, such as Final Cut Pro or git."),
                "kind": text("version control, ci, project file, package manager or another word."),
                "evidence": text("The file that shows it.")
            }), &["name", "kind", "evidence"]), "The tools it already uses."),
            "kinds": list(object(json!({
                "id": text("Lowercase letters, digits, - and _, starting with a letter, singular."),
                "name": text("The name people see."),
                "description": text("What one is, in a sentence."),
                "folder": text("The folder its items are in."),
                "discover": text("A glob from the project root whose every match is one item: crates/*/Cargo.toml for folders, footage/* for files."),
                "parts": list(object(json!({
                    "slot": text("The slot's name, lowercase."),
                    "glob": text("The item's files it takes, relative to the item's folder, such as src/**/*.rs, Cargo.toml or {id}.*."),
                    "accepts": texts("The mime patterns its files have, such as text/* or video/*.")
                }), &["slot", "glob", "accepts"]), "The item's files, by slot.")
            }), &["id", "name", "description", "folder", "parts"]), "The kinds worth keeping, each with its real pattern on disk."),
            "questions": texts("What the files can't answer that setting up needs.")
        },
        "required": ["summary", "domains", "structure", "workflows", "docs", "conventions", "tools", "kinds", "questions"],
        "additionalProperties": false
    })
}

/// The domains a map names, as [`polywright_core::project_map::domains`]
/// lists them.
pub(crate) const DOMAIN_IDS: [&str; 7] = [
    "game",
    "film",
    "music",
    "visual_art",
    "research",
    "software",
    "writing",
];
