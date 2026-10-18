//! The Project Agent's and Project Creator's tools: names and argument types.
//!
//! polywright-agents describes these to the model as JSON Schemas;
//! polywright-project-agent executes them. Both sides use the types here, so
//! a schema and its handler cannot drift apart unnoticed.

use polywright_core::decision::{AutonomyLevel, DecisionCategory, Door, Impact};
use serde::{Deserialize, Serialize};

/// Read a file inside the project.
pub const READ_FILE: &str = "read_file";
/// List a directory inside the project.
pub const LIST_DIR: &str = "list_dir";
/// Search the project's files for text.
pub const SEARCH_FILES: &str = "search_files";
/// Ask the user a question, with options and a recommendation.
pub const ASK_USER: &str = "ask_user";
/// Record an assumption made on a two-way door.
pub const RECORD_ASSUMPTION: &str = "record_assumption";
/// Hand a bounded task to a specialist.
pub const DISPATCH_SPECIALIST: &str = "dispatch_specialist";
/// Propose a generated workspace view.
pub const PROPOSE_VIEW: &str = "propose_view";
/// Project Creator: propose the new project's definition.
pub const PROPOSE_PROJECT: &str = "propose_project";

/// Arguments of [`READ_FILE`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadFileArgs {
    /// The path, relative to the project root.
    pub path: String,
    /// The first line to return, starting at 1.
    #[serde(default)]
    pub start_line: Option<usize>,
    /// How many lines to return.
    #[serde(default)]
    pub max_lines: Option<usize>,
}

/// Arguments of [`LIST_DIR`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListDirArgs {
    /// The directory, relative to the project root; empty or `.` for the root.
    #[serde(default)]
    pub path: String,
}

/// Arguments of [`SEARCH_FILES`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchFilesArgs {
    /// The text to find (a plain substring, case-insensitive).
    pub query: String,
    /// Limit the search to this directory, relative to the project root.
    #[serde(default)]
    pub path: Option<String>,
    /// The most matches to return.
    #[serde(default)]
    pub max_results: Option<usize>,
}

/// One option of [`AskUserArgs`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskOption {
    /// The option, in a few words.
    pub label: String,
    /// What choosing it means.
    #[serde(default)]
    pub description: String,
}

/// Arguments of [`ASK_USER`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskUserArgs {
    /// The question.
    pub question: String,
    /// The options, if any.
    #[serde(default)]
    pub options: Vec<AskOption>,
    /// The index of the recommended option.
    #[serde(default)]
    pub recommended: Option<usize>,
    /// Whether the user may answer in their own words.
    #[serde(default = "yes")]
    pub allow_free_text: bool,
    /// How reversible the decision is, in the agent's judgment.
    pub door: Door,
    /// What it is about.
    pub category: DecisionCategory,
    /// How much it matters.
    pub impact: Impact,
}

fn yes() -> bool {
    true
}

/// Arguments of [`RECORD_ASSUMPTION`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordAssumptionArgs {
    /// What was decided, in one line.
    pub summary: String,
    /// The assumption made.
    pub assumption: String,
    /// Why it is a reasonable default.
    pub rationale: String,
    /// What it is about.
    pub category: DecisionCategory,
    /// How much it matters.
    pub impact: Impact,
    /// How to undo it.
    #[serde(default)]
    pub revert: Option<String>,
}

/// Arguments of [`DISPATCH_SPECIALIST`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DispatchArgs {
    /// The specialist's id, from the catalog.
    pub specialist: String,
    /// A short title.
    pub title: String,
    /// The bounded request.
    pub task: String,
    /// What it must not do.
    #[serde(default)]
    pub constraints: Vec<String>,
    /// How to tell it is done.
    #[serde(default)]
    pub acceptance: Vec<String>,
}

/// Arguments of [`PROPOSE_VIEW`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposeViewArgs {
    /// A stable id, such as `open-todos`.
    pub id: String,
    /// The view's title.
    pub title: String,
    /// What it is for.
    #[serde(default)]
    pub description: String,
    /// The view as an A2UI v0.9 subset document.
    pub a2ui: serde_json::Value,
}

/// Arguments of [`PROPOSE_PROJECT`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposeProjectArgs {
    /// The product's name.
    pub name: String,
    /// What it is.
    pub description: String,
    /// What kind of product, such as "static web app".
    pub kind: String,
    /// The technology to build it with.
    #[serde(default)]
    pub stack: Vec<String>,
    /// Why this stack suits the product and agents building it.
    pub rationale: String,
    /// How much the user wants to be consulted.
    #[serde(default)]
    pub autonomy: Option<AutonomyLevel>,
    /// What the scaffolding specialist should create.
    pub scaffold: String,
}
