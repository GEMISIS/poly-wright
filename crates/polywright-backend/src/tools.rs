//! The Project Agent's and Project Creator's tools: names and argument types.
//!
//! polywright-agents describes these to the model as JSON Schemas;
//! polywright-project-agent executes them. Both sides use the types here, so
//! a schema and its handler cannot drift apart unnoticed.

use std::collections::BTreeMap;

use polywright_core::capability::{ConnectHow, ContentNeed};
use polywright_core::decision::{AutonomyLevel, DecisionCategory, Door, Impact};
use polywright_core::kind::KindRef;
use polywright_core::specialist::RegionChoice;
use serde::{Deserialize, Serialize};

mod batch;
mod kind;
mod suggest_panel;
pub use batch::*;
pub use kind::*;
pub use suggest_panel::*;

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
/// Read a panel whole: its version, its file and its assets.
pub const READ_PANEL: &str = "read_panel";
/// List a panel's kept versions.
pub const PANEL_VERSIONS: &str = "panel_versions";
/// Put one of a panel's kept versions back.
pub const RESTORE_PANEL: &str = "restore_panel";
/// Project Creator: propose the new project's definition.
pub const PROPOSE_PROJECT: &str = "propose_project";
/// Have the agent creator design a specialist for this project.
pub const CREATE_SPECIALIST: &str = "create_specialist";
/// Check whether a model the user can reach handles some content.
pub const CHECK_CAPABILITY: &str = "check_capability";
/// Draft a bug report about PolyWright itself, for the user to check.
pub const REPORT_BUG: &str = "report_bug";
/// Project Creator: look at what the user's machine and their other
/// projects say about how they work, before recommending anything.
pub const CHECK_ENVIRONMENT: &str = "check_environment";
/// Project Creator: ask the user whether to make the folder a git
/// repository, once the evidence says the project needs version control.
pub const PROPOSE_VERSION_CONTROL: &str = "propose_version_control";

/// Arguments of [`CHECK_ENVIRONMENT`]: none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckEnvironmentArgs {}

/// Arguments of [`PROPOSE_VERSION_CONTROL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposeVersionControlArgs {
    /// Why this project needs version control, from the evidence, in one
    /// sentence the user reads, such as "Your other projects use git, and
    /// this one is code."
    pub reason: String,
}

/// Project Agent, when the user describes what they are making: propose
/// the items, panels and first tasks for it. The user approves
/// before anything is created.
pub const PROPOSE_STRUCTURE: &str = "propose_structure";

/// Arguments of [`PROPOSE_STRUCTURE`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProposeStructureArgs {
    /// What is being made, in a sentence or two the user reads first.
    pub summary: String,
    /// The kinds to make, or to add pieces to, each as [`SetKindArgs`]
    /// has it: what the project keeps, before any item of it.
    #[serde(default)]
    pub kinds: Vec<SetKindArgs>,
    /// The agents to design, one for each thing a model makes (a frame's
    /// picture, a clip, a track): accepting the structure accepts them.
    #[serde(default)]
    pub agents: Vec<ProposedAgent>,
    /// The items to make first, in order.
    #[serde(default)]
    pub items: Vec<ProposedItem>,
    /// The panels to arrange beyond each kind's own: one that shows kinds
    /// together, or one kind arranged another way.
    #[serde(default)]
    pub panels: Vec<ProposedPanel>,
    /// The first tasks, in the order they should run. They are listed for
    /// the user, never started by the proposal.
    #[serde(default)]
    pub tasks: Vec<ProposedTask>,
}

/// One item a structure makes first: empty but for the fields the user's
/// words gave.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProposedItem {
    /// Its kind, by id: one of the project's kinds.
    pub kind: String,
    /// Its id: lowercase letters, digits, `-` and `_`.
    pub item: String,
    /// What it is called, in a few words, when the kind has a name or
    /// title field to hold it.
    #[serde(default)]
    pub name: Option<String>,
    /// Fields to set from the user's words, by name.
    #[serde(default)]
    pub fields: serde_json::Map<String, serde_json::Value>,
}

/// One panel a structure builds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedPanel {
    /// Its id: lowercase letters, digits and dashes.
    pub id: String,
    /// Its title.
    pub title: String,
    /// What it is for, in plain words: what it shows and what the user
    /// does there. The panel builder arranges the panel from it. Read
    /// from `what` too, as a proposal kept before it was a request has it.
    #[serde(alias = "what")]
    pub request: String,
}

/// One task a structure lists for the user to start.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedTask {
    /// A few words for the task list.
    pub title: String,
    /// What it does, as one bounded job.
    pub what: String,
    /// The specialist or project agent that does it, by id, when known.
    #[serde(default)]
    pub specialist: Option<String>,
}
/// Read where one specialist task stands, or every task.
pub const TASK_STATUS: &str = "task_status";
/// Stop a running specialist task.
pub const STOP_TASK: &str = "stop_task";
/// Start a new specialist task from a finished one's result.
pub const FOLLOW_UP_TASK: &str = "follow_up_task";
/// Tell a running specialist task something, to adjust what it is doing.
pub const MESSAGE_TASK: &str = "message_task";
/// Start one of the project's jobs, a `command` item, as its panel's Run
/// button does, behind the same approvals, when the user asks for it.
pub const RUN_JOB: &str = "run_job";

/// Arguments of [`RUN_JOB`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunJobArgs {
    /// The `command` item's key, such as `command/test`.
    pub command: String,
}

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
    /// Whether the answer is open-ended prose.
    #[serde(default)]
    pub long_answer: bool,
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
    /// Whether the task concerns a live app view (adding or fixing the
    /// client an app uses to render into a `live_view`): the specialist is
    /// then given the live view protocol to write it from.
    #[serde(default)]
    pub live_view: bool,
    /// The project's items to hand it, each as `kind/id` (`shot/opening`):
    /// their files are attached for its agents to see, and their fields and
    /// links, with the items they link to, are put in its context.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
    /// The item its output fills, as `kind/id`, for an agent that produces
    /// items: what it hands back replaces that item's files of the same
    /// slot. An id with no record is made with that id when the part needs
    /// nothing from the item; a part whose spec needs values the item
    /// itself holds (what its contract requires to make it, beyond what
    /// the kind gives) is refused until the item is saved. The Project
    /// Agent is told to save a new item first and name it here, which
    /// works for every part. Left out, it makes a new item of each kind,
    /// named after the file the run hands back, else after its kind:
    /// never after the words of the task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// For the panel designer: the ids of the new panels the task asks
    /// for, which it may create; one new panel when there are none.
    #[serde(default)]
    pub new_panels: Vec<String>,
    /// What this task centres on, in words about the work ("the save
    /// dialog's layout"), beside the agent's own focus. Never folders, and
    /// never a fence: the agent still changes what the task needs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    /// Whether the task itself is ambiguous: what is wanted, or how, still
    /// needs investigating and clarifying. Its planning and investigating
    /// stages (those marked [`by_task`](polywright_core::capability::clarity::Clarity::ByTask))
    /// then run as open work, on the open role's models.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ambiguous: bool,
    /// For a specialist that makes an animated part: which state, or
    /// which frame of one, to draw again, each at the frames its spec
    /// declares; all of it, in full, when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<polywright_core::kind::animation::job::AnimationAsk>,
    /// With a `target`: the one part of it the task fills, by its slot
    /// (`icon`). Its output lands there alone, and only that part is drawn
    /// or animated; left out, the output fills whichever of the target's
    /// parts its type fits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    /// With a `slot` that keeps many files: how many files to make, one per
    /// piece (six tiles are six files). A run that lands fewer is reported
    /// short, never taken as done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// With a `slot` that keeps many files: make only the files it lacks,
    /// keeping those it has.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
    /// For the media editor: the one picture, sound or video it changes in
    /// place, by its path from the project root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// For an agent installed in Leviath: values for the inputs it
    /// declares, by name, beside the task, which goes in its `task` input
    /// when it declares one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, String>,
    /// Items copied for this task, each as `kind/id`: source material to
    /// place where the task says (into a new item, onto another, of the
    /// same kind or another), never what the task changes. Their fields,
    /// links and files go in its `copied` context, and its run places what
    /// it carries with `propose_copy`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copy: Vec<String>,
    /// Set by PolyWright alone, for the repair of a part that broke its
    /// contract: what the part was first asked for. The task's plan keeps
    /// it, which is how landing knows the task is a repair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repairing: Option<String>,
}

/// Arguments of [`TASK_STATUS`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskStatusArgs {
    /// The task's id, as the `tasks` context shows it in brackets; every
    /// task when left out.
    #[serde(default)]
    pub task: Option<String>,
}

/// Arguments of [`STOP_TASK`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopTaskArgs {
    /// The task's id.
    pub task: String,
}

/// Arguments of [`MESSAGE_TASK`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageTaskArgs {
    /// The task's id.
    pub task: String,
    /// What to tell it, in the user's words where they fit.
    pub message: String,
}

/// Arguments of [`FOLLOW_UP_TASK`]: a dispatch that builds on what a
/// finished task did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowUpTaskArgs {
    /// The id of the finished task it follows up on.
    pub from: String,
    /// The specialist's id; the earlier task's specialist when left out.
    #[serde(default)]
    pub specialist: Option<String>,
    /// A short title.
    pub title: String,
    /// What to do next, and why.
    pub task: String,
    /// What it must not do.
    #[serde(default)]
    pub constraints: Vec<String>,
    /// How to tell it is done.
    #[serde(default)]
    pub acceptance: Vec<String>,
    /// Whether the new task concerns a live app view, as for
    /// [`DispatchArgs::live_view`].
    #[serde(default)]
    pub live_view: bool,
    /// The new panels it asks for, as for [`DispatchArgs::new_panels`].
    #[serde(default)]
    pub new_panels: Vec<String>,
    /// For an agent installed in Leviath, inputs that replace the earlier
    /// task's of the same name; the rest carry on.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, String>,
}

/// Arguments of [`READ_PANEL`] and [`PANEL_VERSIONS`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelIdArgs {
    /// The panel's id.
    pub id: String,
}

/// Arguments of [`RESTORE_PANEL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestorePanelArgs {
    /// The panel's id.
    pub id: String,
    /// The version to put back, by its number in panel_versions.
    pub version: u64,
}

/// Arguments of [`PROPOSE_PROJECT`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProposeProjectArgs {
    /// The project's name.
    pub name: String,
    /// What it is.
    pub description: String,
    /// What the project is, in the user's own words, such as "a weekly
    /// YouTube channel" or "static web app".
    pub kind: String,
    /// The tools its workflow uses: apps, services and languages. Called
    /// `stack` before, which still reads.
    #[serde(default, alias = "stack")]
    pub tools: Vec<String>,
    /// Why these tools and this setup suit the project, and the evidence
    /// behind them.
    pub rationale: String,
    /// How much the user wants to be consulted.
    #[serde(default)]
    pub autonomy: Option<AutonomyLevel>,
    /// What the project setup specialist should create: the smallest useful
    /// starting setup for this kind of project. Empty means there is
    /// nothing to set up, as for a project that already exists: the
    /// specialist is skipped. Called `scaffold` before, which still reads.
    #[serde(default, alias = "scaffold")]
    pub starting_setup: String,
    /// The kinds of things the project keeps and makes, such as a
    /// character with a picture, a level with its tiles, or a chapter with
    /// its text: what its panels edit and its agents take in and hand back.
    #[serde(default)]
    pub kinds: Vec<ProposedKind>,
    /// How its work flows, step by step: the kinds each step works from and
    /// makes, and who does it.
    #[serde(default)]
    pub workflow: Vec<WorkflowStep>,
    /// The agents the project starts with: one per step that makes things
    /// the Project Agent can't make itself.
    #[serde(default)]
    pub agents: Vec<ProposedAgent>,
    /// For a new project whose app draws its own picture: what the user
    /// agreed to have shown live in a panel, with the app's run command
    /// and language. Empty when they did not agree. Accepting the proposal
    /// has the coder add the app's client once the starting setup lands.
    #[serde(default)]
    pub live_view: String,
}

/// One kind a proposal defines: a project kind
/// ([`polywright_core::kind::KindDef`]) as the model writes it, kept flat
/// enough for any model's tool schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProposedKind {
    /// Its id: lowercase letters, digits, `-` and `_`, such as `character`.
    pub id: String,
    /// The name people see, such as `Character`.
    pub name: String,
    /// What it is, in a sentence.
    #[serde(default)]
    pub description: String,
    /// The core kind it extends, if any, such as `file`.
    #[serde(default)]
    pub extends: Option<String>,
    /// Its typed values, such as a title or a duration.
    #[serde(default)]
    pub fields: Vec<ProposedField>,
    /// The named slots its files go in, such as a picture or a clip.
    #[serde(default)]
    pub parts: Vec<ProposedSlot>,
    /// Its links to other items, such as a scene's characters.
    #[serde(default)]
    pub refs: Vec<ProposedRef>,
    /// The project folder its items' files go in, such as `art/characters`.
    #[serde(default)]
    pub folder: Option<String>,
    /// For a kind whose items are already on disk, the glob that finds
    /// each one where it is, such as `crates/*/Cargo.toml` (each crate's
    /// folder is an item) or `levels/*.json` (each file is). Its slots then
    /// say which of an item's files they take with their `glob`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discover: Option<String>,
}

/// One typed value of a [`ProposedKind`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProposedField {
    /// Its name, such as `title`.
    pub name: String,
    /// What it holds.
    #[serde(rename = "type")]
    pub value: FieldType,
    /// What it is for.
    #[serde(default)]
    pub description: String,
    /// Whether it is prose (a story, notes), edited in a tall text box.
    #[serde(default)]
    pub multiline: bool,
    /// The label its form shows, such as `Hit points`; its name when left
    /// out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// For a string or list that is a closed set: the choices, comma
    /// separated, such as `player, enemy, boss`. A string becomes a
    /// dropdown, a list a multi-select.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<String>,
    /// Where it starts, as text such as `10`, `true` or `idle`, read by
    /// its type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// For a number: the least it can be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum: Option<f64>,
    /// For a number: the most it can be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum: Option<f64>,
    /// For a number: what it is counted in, such as `px` or `seconds`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// What a [`ProposedField`] holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    /// Text.
    String,
    /// Any number.
    Number,
    /// A whole number.
    Integer,
    /// Yes or no.
    Boolean,
    /// A list of texts.
    List,
}

/// One slot for files of a [`ProposedKind`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedSlot {
    /// Its name, such as `sheet`.
    pub name: String,
    /// The mime patterns its files may have, comma-separated, such as
    /// `image/*` or `audio/wav, audio/mpeg`.
    pub accepts: String,
    /// Whether it holds any number of files rather than one.
    #[serde(default)]
    pub many: bool,
    /// What goes in it.
    #[serde(default)]
    pub description: String,
    /// The contract its file holds to, such as `tile_sheet@1`
    /// ([`polywright_core::kind::Contract`]).
    #[serde(default)]
    pub contract: String,
    /// The contract's spec values every item of the kind shares.
    #[serde(default)]
    pub spec: serde_json::Map<String, serde_json::Value>,
    /// For a kind adopted where it is (its `discover`), the item's files
    /// this slot takes, as a glob relative to the item's folder, such as
    /// `src/**/*.rs` or `Cargo.toml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glob: Option<String>,
}

/// One link of a [`ProposedKind`] to items of another kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedRef {
    /// Its name, such as `characters`.
    pub name: String,
    /// The kind it links to, by id.
    pub kind: String,
    /// Whether it links to any number of items rather than one.
    #[serde(default)]
    pub many: bool,
    /// What it links to.
    #[serde(default)]
    pub description: String,
    /// Which of the kind's items it takes, written `where`, when its
    /// name is narrower than its kind: field name to a value, or to a list
    /// meaning any one of them (a list field holding any one), such as `{"role": ["reviewer", "lead"]}`. Left out,
    /// it takes every item of the kind.
    #[serde(default, rename = "where", skip_serializing_if = "BTreeMap::is_empty")]
    pub filter: BTreeMap<String, serde_json::Value>,
}

/// One step of a proposed workflow: the kinds it works from, the kinds it
/// makes, and who does it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowStep {
    /// What it does, in a few words, such as "draw each frame".
    pub step: String,
    /// The kinds it works from, by id.
    #[serde(default)]
    pub from: Vec<String>,
    /// The kinds it makes or changes, by id.
    #[serde(default)]
    pub to: Vec<String>,
    /// Who does it.
    pub by: StepBy,
    /// For an agent, its id in the proposal's agents; for a command, the
    /// program it runs, such as `ffmpeg`; empty otherwise.
    #[serde(default)]
    pub who: String,
}

/// Who does a [`WorkflowStep`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepBy {
    /// One of the project's agents, which a Leviath run graph drives.
    Agent,
    /// The Project Agent, in the conversation: text it reads and writes.
    ProjectAgent,
    /// A program on the user's machine, run by a panel's command: the same
    /// result every time, with no model.
    Command,
    /// The user, by hand.
    User,
}

/// An agent a proposal sets up: the brief its agent creator works from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedAgent {
    /// Its id, kebab-case, which panels and the workflow name it by.
    pub id: String,
    /// Its name, in two or three words.
    pub name: String,
    /// What it does, what it works from and what it hands back.
    pub purpose: String,
    /// The kinds it takes in.
    #[serde(default)]
    pub consumes: Vec<KindRef>,
    /// The kinds it makes: what its run hands back becomes items of these.
    #[serde(default)]
    pub produces: Vec<KindRef>,
    /// Whether it only reads, never changing files or running commands.
    #[serde(default)]
    pub read_only: bool,
    /// What its work centres on, in words about the work, never folders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    /// Why it needs an agent of its own rather than the Project Agent, such
    /// as a type of file the connected models can't make.
    pub why: String,
}

impl ProposedAgent {
    /// The agent creator's request for it.
    pub fn create_args(&self) -> CreateSpecialistArgs {
        CreateSpecialistArgs {
            purpose: format!(
                "{}\n\nWhy it needs an agent of its own: {}",
                self.purpose.trim(),
                self.why.trim()
            ),
            needs: Vec::new(),
            read_only: self.read_only,
            consumes: self.consumes.clone(),
            produces: self.produces.clone(),
            focus: self.focus.clone(),
        }
    }
}

/// Arguments of [`CREATE_SPECIALIST`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateSpecialistArgs {
    /// What the specialist is for: the work no built-in one fits.
    pub purpose: String,
    /// The content types its model has to read or write.
    #[serde(default)]
    pub needs: Vec<ContentNeed>,
    /// Whether it only reads, never changing files or running commands.
    pub read_only: bool,
    /// The project's kinds it takes in, such as a `character`'s `sheet`.
    #[serde(default)]
    pub consumes: Vec<KindRef>,
    /// The project's kinds it hands back, such as a `shot`'s `frame`.
    #[serde(default)]
    pub produces: Vec<KindRef>,
    /// What its work centres on, in words about the work ("the UI, not
    /// other parts of the system"), never folders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
}

/// Keep something the user attached as part of the project: as a file
/// where a kind keeps its items' files, in an item of that kind.
pub const KEEP_ATTACHMENT: &str = "keep_attachment";

/// Arguments of [`KEEP_ATTACHMENT`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepAttachmentArgs {
    /// The attachment, as `attachment/<id>` or its id alone.
    pub attachment: String,
    /// The project kind it is kept as, such as `character`.
    pub kind: String,
    /// The item it goes in, by id: an existing one is updated, and a new
    /// id makes one.
    pub item: String,
    /// The kind's part it fills; left out, the first that takes its type.
    #[serde(default)]
    pub slot: Option<String>,
}

/// Make or change an item of one of the project's kinds: its fields, its
/// links, and a text part the Project Agent writes itself, such as an
/// episode's script. Pictures, clips and other files come from agents and
/// attachments.
pub const SAVE_ITEM: &str = "save_item";

/// Arguments of [`SAVE_ITEM`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveItemArgs {
    /// The project kind, such as `episode`.
    pub kind: String,
    /// The item's id: an existing item of the kind is changed, and a new id
    /// makes one.
    pub item: String,
    /// Fields to set, by name; a null removes one. Fields it leaves out
    /// keep their values.
    #[serde(default)]
    pub fields: serde_json::Map<String, serde_json::Value>,
    /// The links to set, by the kind's ref: each replaces that ref's links.
    #[serde(default)]
    pub links: Vec<ItemLinks>,
    /// A text part to write: its file goes where the kind keeps its items'
    /// files.
    #[serde(default)]
    pub text: Option<ItemText>,
}

/// Copy an item into a new item, or onto one that is there, of its own
/// kind or another: its fields, its parts' files written again as the
/// copy's own, and its links, as far as the target's kind takes them.
pub const COPY_ITEM: &str = "copy_item";

/// Arguments of [`COPY_ITEM`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CopyItemArgs {
    /// The item copied, as `kind/id`.
    pub from: String,
    /// The existing item copied onto, as `kind/id`; a new item is made
    /// without one.
    #[serde(default)]
    pub onto: Option<String>,
    /// The new item's kind, when it is not the copied item's.
    #[serde(default)]
    pub kind: Option<String>,
    /// The new item's id; one is picked when absent.
    #[serde(default)]
    pub id: Option<String>,
    /// The fields carried. With none of `fields`, `parts` and `links`
    /// given, everything is carried.
    #[serde(default)]
    pub fields: Option<Vec<String>>,
    /// The parts carried, by slot.
    #[serde(default)]
    pub parts: Option<Vec<String>>,
    /// The links carried.
    #[serde(default)]
    pub links: Option<Vec<String>>,
    /// What each is called on the target, where that differs.
    #[serde(default)]
    pub map: CopyNames,
    /// Field values written on top of what is carried.
    #[serde(default)]
    pub set: serde_json::Map<String, serde_json::Value>,
}

/// What a copy's fields, parts and links are called on its target, each
/// by its name on the item copied, in [`CopyItemArgs`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyNames {
    /// Fields: the copied item's name to the target's.
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    /// Parts: the copied item's slot to the target's.
    #[serde(default)]
    pub parts: BTreeMap<String, String>,
    /// Links: the copied item's name to the target's.
    #[serde(default)]
    pub links: BTreeMap<String, String>,
}

/// Change a panel's spec in place, by a diff: attach a pack, rebind a
/// component, retitle it. Checked against the catalog and the model before
/// it is saved, and kept as a version, so it can be undone.
pub const EDIT_PANEL: &str = "edit_panel";

/// Arguments of [`EDIT_PANEL`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditPanelArgs {
    /// The panel's id.
    pub id: String,
    /// A JSON Merge Patch of its spec: each key replaces the spec's, a
    /// null removes one, an object merges into the one there.
    #[serde(default)]
    pub patch: Option<serde_json::Value>,
    /// What the change is, in a few words, for its version.
    #[serde(default)]
    pub summary: String,
}

/// Propose where an output waiting in the inbox goes: the item it belongs
/// to. The user still accepts it.
pub const PLACE_OUTPUT: &str = "place_output";

/// Arguments of [`PLACE_OUTPUT`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceOutputArgs {
    /// The inbox entry's id.
    pub entry: String,
    /// The item it goes to, as `kind/id`.
    pub target: String,
    /// Why there, in a sentence, for the user.
    #[serde(default)]
    pub why: String,
}

/// Merge one item into another that duplicates it: links to it move to
/// the survivor, fields it alone has join it, and it is left a tombstone.
pub const MERGE_ITEMS: &str = "merge_items";

/// Arguments of [`MERGE_ITEMS`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeItemsArgs {
    /// The item that stays, as `kind/id`.
    pub survivor: String,
    /// The item merged into it, as `kind/id`.
    pub duplicate: String,
}

/// Search the project's items: by kind, field values, a name, or a file's
/// SHA-256.
pub const FIND_ITEMS: &str = "find_items";

/// Arguments of [`FIND_ITEMS`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FindItemsArgs {
    /// Only items of this kind.
    #[serde(default)]
    pub kind: Option<String>,
    /// Only items whose name is like this.
    #[serde(default)]
    pub name_like: Option<String>,
    /// Only items with these field values.
    #[serde(default)]
    pub identity: Option<serde_json::Map<String, serde_json::Value>>,
    /// Only items with a file of this SHA-256.
    #[serde(default)]
    pub sha256: Option<String>,
    /// At most this many.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Arguments of [`CHECK_CAPABILITY`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckCapabilityArgs {
    /// The content types a model has to read or write.
    pub needs: Vec<ContentNeed>,
}

/// What the agent creator hands back: a project specialist's definition,
/// before PolyWright validates it, routes it, and the user accepts it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecialistDraft {
    /// A kebab-case id, such as `mesh-checker`.
    pub id: String,
    /// The display name.
    pub name: String,
    /// What it is for, for the Project Agent to choose it by.
    pub description: String,
    /// Whether it only reads.
    pub read_only: bool,
    /// What its work centres on, in words about the work, never folders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    /// The content types its model has to read or write.
    #[serde(default)]
    pub needs: Vec<ContentNeed>,
    /// Why a stage runs on models other than PolyWright's role lists: the
    /// user asked for it, or its content needs one. Empty when every stage
    /// runs on the role lists; PolyWright refuses a design whose text stage
    /// names another list without one.
    #[serde(default)]
    pub model_reason: String,
    /// The project's kinds it takes in.
    #[serde(default)]
    pub consumes: Vec<KindRef>,
    /// The project's kinds it hands back: what its run hands back becomes
    /// items of these kinds.
    #[serde(default)]
    pub produces: Vec<KindRef>,
    /// Why each context region is the kind and size it is, and what a
    /// continued run should do with it.
    #[serde(default)]
    pub regions: Vec<RegionChoice>,
    /// What each stage of its graph is for: its role, purpose and the media
    /// it makes, one per stage. PolyWright routes, wires and picks models
    /// from these, and refuses a design that leaves one out.
    pub stages: Vec<polywright_core::specialist::StageDecl>,
    /// Its Leviath inline run graph, in the built-in graphs' format.
    pub graph: serde_json::Value,
}

/// What the provider scout hands back: what it found, and how to connect it
/// when it found something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoutReport {
    /// What it found, or why it found nothing, in a sentence or two.
    pub summary: String,
    /// How to connect what it found; `None` when it found nothing.
    #[serde(default)]
    pub how: Option<ConnectHow>,
    /// The pages it read, as URLs.
    #[serde(default)]
    pub sources: Vec<String>,
    /// The exact ids of the models it found, as the provider names them.
    #[serde(default)]
    pub models: Vec<String>,
    /// What those models are made for, such as `sound_effect`: only what
    /// the provider's own pages say they are built to do.
    #[serde(default)]
    pub serves: Vec<String>,
}

/// What the limit scout hands back: the most the model it was asked about
/// makes per request, and the page that says so, or that nothing says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitReport {
    /// The model, by the bare name it was asked about.
    pub model: String,
    /// The most audio or video it makes per request, in seconds; `None`
    /// when no page says ("unknown").
    #[serde(default)]
    pub seconds: Option<f64>,
    /// The page that says so: the provider's model card or API reference
    /// first. Empty when unknown.
    #[serde(default)]
    pub source_url: String,
    /// How sure it is: `high` for the provider's own documentation,
    /// `medium` for another primary source, `low` otherwise.
    #[serde(default)]
    pub confidence: String,
    /// Anything worth knowing, in a sentence: a limit that differs by
    /// plan, mode or endpoint.
    #[serde(default)]
    pub notes: String,
}

/// The stage of the bug filer's graph that the service adds the GitHub
/// server's tools to, by name, when it starts it.
pub const BUG_FILER_STAGE: &str = "file";

/// Arguments of [`REPORT_BUG`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportBugArgs {
    /// The issue's title.
    pub title: String,
    /// What went wrong, in a few sentences.
    pub description: String,
    /// How to make it happen, one step each.
    #[serde(default)]
    pub steps: Vec<String>,
    /// What the user expected.
    #[serde(default)]
    pub expected: Option<String>,
    /// What happened instead.
    #[serde(default)]
    pub actual: Option<String>,
    /// Whether to propose including this conversation.
    #[serde(default)]
    pub include_conversation: bool,
    /// The tasks whose runs to propose including, by id.
    #[serde(default)]
    pub runs: Vec<String>,
}

/// What the bug filer hands back: the issue it filed, and the gist it made
/// for the report's files, if it made one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BugFiled {
    /// The issue's address.
    pub issue_url: String,
    /// The secret gist's address.
    #[serde(default)]
    pub gist_url: Option<String>,
}

/// The model designer's answer: the project's kinds, designed and
/// reviewed, and whether the review approved them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelDesigned {
    /// What the review decided.
    pub verdict: ModelVerdict,
    /// The kinds, as a proposal writes them, each part with its contract
    /// and spec.
    pub kinds: Vec<ProposedKind>,
    /// What the review found, when it sent the model back; empty when it
    /// approved it.
    #[serde(default)]
    pub findings: Vec<ModelFinding>,
}

/// What a model review decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelVerdict {
    /// The model fits the request and the contracts.
    Approve,
    /// The model has findings to fix.
    Revise,
}

/// One thing a model review found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelFinding {
    /// The kind it is about, by id.
    pub kind: String,
    /// Its part, when it is about one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// What is wrong.
    pub problem: String,
    /// What to change.
    pub fix: String,
}

/// What the panel designer hands back once its writers are done: what it
/// says was written and what was not. PolyWright reads the panels
/// themselves from the run's copy of the project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelsDesigned {
    /// The panels built, by id and title.
    pub panels: Vec<PanelNamed>,
    /// The panels that could not be built, and why.
    pub failed: Vec<PanelFailed>,
    /// Anything the user should know, such as a file a panel waits for.
    #[serde(default)]
    pub notes: String,
    /// What the request asked for that no panel includes, each with why,
    /// so the asker is never left to find it missing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<LeftOut>,
}

/// One thing the request asked for that a panel leaves out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LeftOut {
    /// The thing, named: what is the identity of the entry.
    Entry {
        /// The panel that leaves it out, when the answer names one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        panel: Option<String>,
        /// The short name of the thing: a column, field or part
        /// (`owner`, `part_status:music`).
        what: String,
        /// Why it is not included.
        #[serde(default)]
        why: String,
    },
    /// A plain line from an older or sloppy answer, shown as it is.
    Plain(String),
}

/// A panel the designer wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelNamed {
    /// Its id.
    pub id: String,
    /// Its title.
    pub title: String,
    /// The project's jobs it covers, by id, as its plan said: the gap
    /// review checks every job that needs a panel has one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jobs: Vec<String>,
}

/// A panel the designer could not build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelFailed {
    /// Its id.
    pub id: String,
    /// Why, in a sentence.
    pub why: String,
}

/// The conflict resolver's stage that settles one file, as a fan-out
/// worker, when there are more than two.
pub const RESOLVE_FILE_STAGE: &str = "resolve_file";

/// What the conflict resolver hands back: how it settled each conflicted
/// file. The files it merged are read from its workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictsResolved {
    /// Each conflicted file, once.
    pub files: Vec<FileResolved>,
}

/// How the conflict resolver settled one conflict: a file, or a model
/// conflict (a stale working copy, a held placement) by its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileResolved {
    /// The file, relative to the project root; for a model conflict, its
    /// id as the `conflicts` input gives it.
    pub path: String,
    /// What it did.
    pub outcome: Resolution,
    /// Why, in one line.
    pub why: String,
    /// What the choice loses, in one line, when it loses something; its
    /// [`Resolution::loss`] when it says nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub loses: String,
    /// For a held placement it merged, the merged value of the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
}

/// How a conflict was settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    /// Merged by hand: the file in its workspace holds the result, with no
    /// conflict markers left (for a held placement, `value` does).
    Merged,
    /// The project's version wins.
    Ours,
    /// The task's version wins (for a held placement, the agent's change).
    Theirs,
    /// A stale working copy moves onto the new version of its file.
    Rebase,
    /// A stale working copy's edits become a new item, a `variant_of` the
    /// one they were for. Only a stale working copy forks: a held change
    /// is taken (`Theirs`) or dropped (`Discard`).
    Fork,
    /// A stale working copy, or a held change, is dropped.
    Discard,
    /// It could not decide: the user does.
    Unresolved,
}

impl Resolution {
    /// What choosing it loses, in a sentence, when it can lose anything.
    pub fn loss(self) -> Option<&'static str> {
        match self {
            Resolution::Merged | Resolution::Unresolved => None,
            Resolution::Ours => Some("The other side's change is dropped."),
            Resolution::Theirs => Some("The project's own change is replaced."),
            Resolution::Rebase => Some(
                "The edits stay where they were drawn, so they may no longer line up with the \
                 new picture.",
            ),
            Resolution::Fork => Some(
                "The edits are kept apart, on a new variant item; this item keeps only the new \
                 version.",
            ),
            Resolution::Discard => Some("The edits are dropped; only the new version stays."),
        }
    }
}

impl FileResolved {
    /// What its choice loses: what the resolver said, else its outcome's
    /// [`Resolution::loss`].
    pub fn loss(&self) -> Option<&str> {
        match self.loses.trim() {
            "" => self.outcome.loss(),
            said => Some(said),
        }
    }
}

#[cfg(test)]
mod tests {
    use polywright_core::capability::Direction;
    use serde_json::json;

    use super::*;

    #[test]
    fn tool_names_are_snake_case() {
        assert_eq!(
            [
                READ_FILE,
                LIST_DIR,
                SEARCH_FILES,
                ASK_USER,
                RECORD_ASSUMPTION,
                DISPATCH_SPECIALIST,
                READ_PANEL,
                PANEL_VERSIONS,
                RESTORE_PANEL,
                PROPOSE_PROJECT,
                CREATE_SPECIALIST,
                CHECK_CAPABILITY,
                REPORT_BUG,
                CHECK_ENVIRONMENT,
                PROPOSE_VERSION_CONTROL,
                TASK_STATUS,
                STOP_TASK,
                FOLLOW_UP_TASK,
                MESSAGE_TASK,
                RUN_JOB,
            ],
            [
                "read_file",
                "list_dir",
                "search_files",
                "ask_user",
                "record_assumption",
                "dispatch_specialist",
                "read_panel",
                "panel_versions",
                "restore_panel",
                "propose_project",
                "create_specialist",
                "check_capability",
                "report_bug",
                "check_environment",
                "propose_version_control",
                "task_status",
                "stop_task",
                "follow_up_task",
                "message_task",
                "run_job",
            ]
        );
    }

    #[test]
    fn the_model_tools_take_their_arguments() {
        let edit: EditPanelArgs =
            serde_json::from_value(json!({"id": "p", "patch": {"title": "T"}})).unwrap();
        assert_eq!(edit.patch, Some(json!({"title": "T"})));
        assert_eq!(edit.summary, "");
        let place: PlaceOutputArgs =
            serde_json::from_value(json!({"entry": "e", "target": "a/b"})).unwrap();
        assert_eq!(place.why, "");
        let merge: MergeItemsArgs =
            serde_json::from_value(json!({"survivor": "a/b", "duplicate": "a/c"})).unwrap();
        assert_eq!(merge.duplicate, "a/c");
        let find: FindItemsArgs = serde_json::from_value(json!({"kind": "a"})).unwrap();
        assert_eq!(
            find,
            FindItemsArgs {
                kind: Some("a".to_owned()),
                ..FindItemsArgs::default()
            }
        );
        for args in [json!(edit), json!(place), json!(merge), json!(find)] {
            assert!(args.is_object());
        }
        for name in [EDIT_PANEL, PLACE_OUTPUT, MERGE_ITEMS, FIND_ITEMS] {
            assert!(name.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        }
    }

    #[test]
    fn the_environment_takes_nothing_and_version_control_a_reason() {
        let none: CheckEnvironmentArgs = serde_json::from_value(json!({})).unwrap();
        assert_eq!(none, CheckEnvironmentArgs::default());
        let args: ProposeVersionControlArgs =
            serde_json::from_value(json!({"reason": "Your other projects use git."})).unwrap();
        assert_eq!(args.reason, "Your other projects use git.");
        assert!(serde_json::from_value::<ProposeVersionControlArgs>(json!({})).is_err());
    }

    #[test]
    fn a_structure_reads_with_its_defaults() {
        let least: ProposeStructureArgs = serde_json::from_value(json!({"summary": "s"})).unwrap();
        assert_eq!(
            least,
            ProposeStructureArgs {
                summary: "s".to_string(),
                ..Default::default()
            }
        );
        let full: ProposeStructureArgs = serde_json::from_value(json!({
            "summary": "A platformer.",
            "agents": [{"id": "artist", "name": "Artist", "purpose": "Draws each enemy.",
                        "produces": [{"kind": "enemy", "slot": "sprite"}], "why": "it draws"}],
            "items": [{"kind": "enemy", "item": "slime", "name": "Slime", "fields": {"hp": 3}}],
            "panels": [{"id": "enemies", "title": "Enemies", "what": "edit each enemy"}],
            "tasks": [{"title": "Draw the slime", "what": "its sprite", "specialist": "artist"},
                      {"title": "Plan a level", "what": "its layout"}]
        }))
        .unwrap();
        // The agents that make what a model makes come with the structure.
        assert_eq!(full.agents[0].id, "artist");
        assert_eq!(full.agents[0].produces[0].slot.as_deref(), Some("sprite"));
        assert!(least.agents.is_empty());
        assert_eq!(full.items[0].name.as_deref(), Some("Slime"));
        assert_eq!(full.items[0].fields["hp"], 3);
        assert_eq!(full.panels[0].id, "enemies");
        assert_eq!(full.tasks[1].specialist, None);
        assert!(serde_json::from_value::<ProposeStructureArgs>(json!({})).is_err());
    }

    #[test]
    fn the_task_tools_take_a_task_and_their_defaults() {
        let all: TaskStatusArgs = serde_json::from_value(json!({})).unwrap();
        assert_eq!(all, TaskStatusArgs { task: None });
        let one: TaskStatusArgs = serde_json::from_value(json!({"task": "task_1"})).unwrap();
        assert_eq!(one.task.as_deref(), Some("task_1"));
        let stop: StopTaskArgs = serde_json::from_value(json!({"task": "task_1"})).unwrap();
        assert_eq!(
            stop,
            StopTaskArgs {
                task: "task_1".to_string()
            }
        );
        assert!(serde_json::from_value::<StopTaskArgs>(json!({})).is_err());
        let job: RunJobArgs = serde_json::from_value(json!({"command": "command/test"})).unwrap();
        assert_eq!(job.command, "command/test");
        assert!(serde_json::from_value::<RunJobArgs>(json!({})).is_err());
        let told: MessageTaskArgs =
            serde_json::from_value(json!({"task": "task_1", "message": "use port 3000"})).unwrap();
        assert_eq!(told.message, "use port 3000");
        assert!(serde_json::from_value::<MessageTaskArgs>(json!({"task": "task_1"})).is_err());
        let follow: FollowUpTaskArgs = serde_json::from_value(json!({
            "from": "task_1",
            "title": "Fix the preview path",
            "task": "Point the preview at dist/index.html",
        }))
        .unwrap();
        assert_eq!(
            follow,
            FollowUpTaskArgs {
                from: "task_1".to_string(),
                specialist: None,
                title: "Fix the preview path".to_string(),
                task: "Point the preview at dist/index.html".to_string(),
                constraints: vec![],
                acceptance: vec![],
                live_view: false,
                new_panels: Vec::new(),
                inputs: Default::default(),
            }
        );
    }

    #[test]
    fn create_specialist_has_no_needs_by_default() {
        let args: CreateSpecialistArgs = serde_json::from_value(json!({
            "purpose": "Check meshes for holes",
            "read_only": true,
        }))
        .unwrap();
        assert_eq!(
            args,
            CreateSpecialistArgs {
                purpose: "Check meshes for holes".to_string(),
                needs: vec![],
                read_only: true,
                consumes: vec![],
                produces: vec![],
                focus: None,
            }
        );
        let args: CheckCapabilityArgs = serde_json::from_value(json!({
            "needs": [{"mime": "model/obj", "direction": "read"}],
        }))
        .unwrap();
        assert_eq!(args.needs[0].direction, Direction::Read);
        assert_eq!(args.needs[0].why, "");
    }

    #[test]
    fn a_draft_and_a_scout_report_take_their_defaults() {
        let draft: SpecialistDraft = serde_json::from_value(json!({
            "id": "mesh-checker",
            "name": "Mesh checker",
            "description": "Checks meshes",
            "read_only": true,
            "stages": [{"name": "check", "role": "work", "purpose": "prose", "outputs": []}],
            "graph": {"entry": "check"},
        }))
        .unwrap();
        assert_eq!(draft.needs, vec![]);
        assert_eq!(draft.stages[0].name, "check");
        // A draft that declares no stages, or a field of its own, is none.
        for odd in [
            json!({"id": "a", "name": "A", "description": "", "read_only": true, "graph": {}}),
            json!({"id": "a", "name": "A", "description": "", "read_only": true, "stages": [],
                   "graph": {}, "notes": "x"}),
        ] {
            assert!(serde_json::from_value::<SpecialistDraft>(odd).is_err());
        }
        assert_eq!(draft.model_reason, "");
        assert_eq!(draft.graph, json!({"entry": "check"}));
        let report: ScoutReport =
            serde_json::from_value(json!({"summary": "Nothing fits"})).unwrap();
        assert_eq!(
            report,
            ScoutReport {
                summary: "Nothing fits".to_string(),
                how: None,
                sources: vec![],
                models: vec![],
                serves: vec![],
            }
        );
        let report: ScoutReport = serde_json::from_value(json!({
            "summary": "OpenRouter serves one",
            "how": {"kind": "endpoint", "name": "openrouter", "base_url": "https://openrouter.ai/api/v1"},
            "sources": ["https://openrouter.ai/models"],
        }))
        .unwrap();
        assert_eq!(
            report.how,
            Some(ConnectHow::Endpoint {
                name: "openrouter".to_string(),
                base_url: "https://openrouter.ai/api/v1".to_string(),
                models: vec![],
                needs_key: false,
            })
        );
    }

    #[test]
    fn a_limit_report_says_unknown_with_no_seconds() {
        let report: LimitReport =
            serde_json::from_value(json!({"model": "lyria-3-clip-preview"})).unwrap();
        assert_eq!(
            report,
            LimitReport {
                model: "lyria-3-clip-preview".to_string(),
                seconds: None,
                source_url: String::new(),
                confidence: String::new(),
                notes: String::new(),
            }
        );
        let found: LimitReport = serde_json::from_value(json!({
            "model": "lyria-3-clip-preview", "seconds": 30.0,
            "source_url": "https://ai.google.dev/lyria", "confidence": "high", "notes": ""
        }))
        .unwrap();
        assert_eq!(found.seconds, Some(30.0));
    }

    #[test]
    fn read_file_needs_only_a_path() {
        let args: ReadFileArgs = serde_json::from_value(json!({"path": "app.js"})).unwrap();
        assert_eq!(
            args,
            ReadFileArgs {
                path: "app.js".to_string(),
                start_line: None,
                max_lines: None,
            }
        );
        let args: ReadFileArgs =
            serde_json::from_value(json!({"path": "a", "start_line": 3, "max_lines": 10})).unwrap();
        assert_eq!((args.start_line, args.max_lines), (Some(3), Some(10)));
    }

    #[test]
    fn list_dir_defaults_to_the_root() {
        let args: ListDirArgs = serde_json::from_value(json!({})).unwrap();
        assert_eq!(args.path, "");
    }

    #[test]
    fn search_files_needs_only_a_query() {
        let args: SearchFilesArgs = serde_json::from_value(json!({"query": "todo"})).unwrap();
        assert_eq!(
            args,
            SearchFilesArgs {
                query: "todo".to_string(),
                path: None,
                max_results: None,
            }
        );
    }

    #[test]
    fn ask_user_allows_free_text_unless_told_otherwise() {
        let minimal = json!({
            "question": "Which storage?",
            "door": "one_way",
            "category": "data",
            "impact": "high",
        });
        let args: AskUserArgs = serde_json::from_value(minimal.clone()).unwrap();
        assert_eq!(
            args,
            AskUserArgs {
                question: "Which storage?".to_string(),
                options: vec![],
                recommended: None,
                allow_free_text: true,
                long_answer: false,
                door: Door::OneWay,
                category: DecisionCategory::Data,
                impact: Impact::High,
            }
        );

        let mut strict = minimal;
        strict["allow_free_text"] = json!(false);
        strict["options"] =
            json!([{"label": "Local"}, {"label": "Server", "description": "A backend"}]);
        strict["recommended"] = json!(0);
        let args: AskUserArgs = serde_json::from_value(strict).unwrap();
        assert!(!args.allow_free_text);
        assert_eq!(args.recommended, Some(0));
        assert_eq!(
            args.options,
            [
                AskOption {
                    label: "Local".to_string(),
                    description: String::new(),
                },
                AskOption {
                    label: "Server".to_string(),
                    description: "A backend".to_string(),
                },
            ]
        );
    }

    #[test]
    fn record_assumption_has_no_revert_by_default() {
        let args: RecordAssumptionArgs = serde_json::from_value(json!({
            "summary": "Styling",
            "assumption": "Plain CSS",
            "rationale": "Nothing to install",
            "category": "design",
            "impact": "low",
        }))
        .unwrap();
        assert_eq!(args.revert, None);
        assert_eq!(args.category, DecisionCategory::Design);
        assert_eq!(args.impact, Impact::Low);
    }

    #[test]
    fn dispatch_has_no_constraints_or_acceptance_by_default() {
        let args: DispatchArgs = serde_json::from_value(json!({
            "specialist": "coder",
            "title": "Add a button",
            "task": "Add a clear-done button",
        }))
        .unwrap();
        assert_eq!(
            args,
            DispatchArgs {
                copy: Vec::new(),
                repairing: None,
                specialist: "coder".to_string(),
                title: "Add a button".to_string(),
                task: "Add a clear-done button".to_string(),
                constraints: vec![],
                acceptance: vec![],
                live_view: false,
                items: vec![],
                target: None,
                new_panels: Vec::new(),
                focus: None,
                ambiguous: false,
                animation: None,
                slot: None,
                count: None,
                missing: false,
                file: None,
                inputs: Default::default(),
            }
        );
    }

    #[test]
    fn the_version_tools_name_a_panel_and_a_version() {
        let read: PanelIdArgs = serde_json::from_value(json!({"id": "notes"})).unwrap();
        assert_eq!(read.id, "notes");
        assert!(serde_json::from_value::<PanelIdArgs>(json!({})).is_err());
        let restore: RestorePanelArgs =
            serde_json::from_value(json!({"id": "notes", "version": 3})).unwrap();
        assert_eq!(
            restore,
            RestorePanelArgs {
                id: "notes".to_string(),
                version: 3,
            }
        );
        assert!(serde_json::from_value::<RestorePanelArgs>(json!({"id": "notes"})).is_err());
    }

    #[test]
    fn propose_project_has_no_tools_or_autonomy_by_default() {
        let args: ProposeProjectArgs = serde_json::from_value(json!({
            "name": "todo-web",
            "description": "A todo list",
            "kind": "static web app",
            "rationale": "Nothing to install",
            "starting_setup": "index.html, app.js and styles.css",
        }))
        .unwrap();
        assert_eq!(args.tools, Vec::<String>::new());
        assert_eq!(args.autonomy, None);

        // The words a proposal used before still read.
        let older: ProposeProjectArgs = serde_json::from_value(json!({
            "name": "n",
            "description": "d",
            "kind": "k",
            "stack": ["Rust"],
            "rationale": "r",
            "scaffold": "Cargo.toml and src/main.rs",
        }))
        .unwrap();
        assert_eq!(older.tools, ["Rust"]);
        assert_eq!(older.starting_setup, "Cargo.toml and src/main.rs");

        let args: ProposeProjectArgs = serde_json::from_value(json!({
            "name": "n",
            "description": "d",
            "kind": "k",
            "tools": ["html"],
            "rationale": "r",
            "autonomy": "guide_me",
            "starting_setup": "s",
        }))
        .unwrap();
        assert_eq!(args.tools, ["html"]);
        assert_eq!(args.autonomy, Some(AutonomyLevel::GuideMe));
    }

    #[test]
    fn propose_project_may_leave_the_scaffold_out() {
        let args: ProposeProjectArgs = serde_json::from_value(json!({
            "name": "n",
            "description": "d",
            "kind": "k",
            "rationale": "r",
        }))
        .unwrap();
        assert_eq!(args.starting_setup, "");
        assert_eq!(args.live_view, "", "no live view unless one is asked for");
        assert!(args.kinds.is_empty() && args.workflow.is_empty() && args.agents.is_empty());
    }

    #[test]
    fn a_proposal_s_kinds_workflow_and_agents_read() {
        let args: ProposeProjectArgs = serde_json::from_value(json!({
            "name": "n",
            "description": "d",
            "kind": "k",
            "rationale": "r",
            "kinds": [{
                "id": "sprite",
                "name": "Sprite",
                "fields": [{"name": "frames", "type": "integer"}],
                "parts": [{"name": "sheet", "accepts": "image/png"}],
                "refs": [{"name": "palette", "kind": "palette"}],
            }],
            "workflow": [
                {"step": "draw sprites", "to": ["sprite"], "by": "agent", "who": "pixel-artist"},
                {"step": "pack the atlas", "from": ["sprite"], "by": "command", "who": "packer"},
            ],
            "agents": [{
                "id": "pixel-artist",
                "name": "Pixel artist",
                "purpose": "Draws sprites.",
                "produces": [{"kind": "sprite", "slot": "sheet"}],
                "why": "It makes pictures.",
            }],
        }))
        .unwrap();
        let sprite = &args.kinds[0];
        assert_eq!(sprite.description, "");
        assert_eq!(
            (sprite.extends.as_ref(), sprite.folder.as_ref()),
            (None, None)
        );
        assert_eq!(sprite.fields[0].value, FieldType::Integer);
        assert!(!sprite.parts[0].many && !sprite.refs[0].many);
        assert_eq!(args.workflow[0].by, StepBy::Agent);
        assert!(args.workflow[0].from.is_empty() && args.workflow[1].to.is_empty());
        let artist = &args.agents[0];
        assert!(!artist.read_only && artist.consumes.is_empty());
        let create = artist.create_args();
        assert_eq!(
            create.purpose,
            "Draws sprites.\n\nWhy it needs an agent of its own: It makes pictures."
        );
        assert_eq!(create.produces, artist.produces);
        assert!(create.needs.is_empty() && !create.read_only);
    }

    #[test]
    fn a_bug_report_needs_only_a_title_and_a_description() {
        let args: ReportBugArgs = serde_json::from_value(json!({
            "title": "Crash on open",
            "description": "PolyWright quit when I opened a project.",
        }))
        .unwrap();
        assert_eq!(
            args,
            ReportBugArgs {
                title: "Crash on open".to_string(),
                description: "PolyWright quit when I opened a project.".to_string(),
                steps: Vec::new(),
                expected: None,
                actual: None,
                include_conversation: false,
                runs: Vec::new(),
            }
        );
        let filed: BugFiled =
            serde_json::from_value(json!({"issue_url": "https://github.com/o/r/issues/1"}))
                .unwrap();
        assert_eq!(filed.gist_url, None);
    }

    #[test]
    fn the_panel_designer_may_leave_out_its_notes() {
        let designed: PanelsDesigned =
            serde_json::from_value(json!({"panels": [], "failed": []})).unwrap();
        assert_eq!(designed, PanelsDesigned::default());
        let designed: PanelsDesigned = serde_json::from_value(json!({
            "panels": [{"id": "architecture", "title": "Architecture", "jobs": ["map"]}],
            "failed": [{"id": "tests", "why": "There are no tests yet."}],
            "notes": "The roadmap waits for docs/roadmap.json.",
        }))
        .unwrap();
        assert_eq!(
            designed.panels,
            [PanelNamed {
                id: "architecture".to_string(),
                title: "Architecture".to_string(),
                jobs: vec!["map".to_string()],
            }]
        );
        assert_eq!(designed.failed[0].why, "There are no tests yet.");
    }

    #[test]
    fn a_left_out_entry_names_its_thing_or_is_a_plain_line() {
        let said: Vec<LeftOut> = serde_json::from_value(json!([
            {"panel": "files", "what": "owner", "why": "no field"},
            {"what": "size"},
            "owner column: no field",
        ]))
        .unwrap();
        assert_eq!(
            said,
            [
                LeftOut::Entry {
                    panel: Some("files".to_string()),
                    what: "owner".to_string(),
                    why: "no field".to_string(),
                },
                LeftOut::Entry {
                    panel: None,
                    what: "size".to_string(),
                    why: String::new(),
                },
                LeftOut::Plain("owner column: no field".to_string()),
            ]
        );
        assert_eq!(
            serde_json::to_value(&said[1]).unwrap(),
            json!({"what": "size", "why": ""})
        );
    }

    #[test]
    fn the_conflict_resolver_says_how_it_settled_each_file() {
        let resolved: ConflictsResolved = serde_json::from_value(json!({"files": [
            {"path": "a.js", "outcome": "merged", "why": "kept both handlers"},
            {"path": "b.png", "outcome": "theirs", "why": "the task's logo is newer"},
            {"path": "c.md", "outcome": "ours", "why": "the user's edit supersedes it"},
            {"path": "d.ts", "outcome": "unresolved", "why": "both rewrote login"},
        ]}))
        .unwrap();
        let outcomes: Vec<Resolution> = resolved.files.iter().map(|file| file.outcome).collect();
        assert_eq!(
            outcomes,
            [
                Resolution::Merged,
                Resolution::Theirs,
                Resolution::Ours,
                Resolution::Unresolved
            ]
        );
        assert_eq!(resolved.files[0].path, "a.js");
        assert_eq!(resolved.files[3].why, "both rewrote login");
        assert_eq!(ConflictsResolved::default().files, []);
        assert_eq!(RESOLVE_FILE_STAGE, "resolve_file");
    }

    #[test]
    fn model_conflicts_settle_with_a_stated_loss() {
        let resolved: ConflictsResolved = serde_json::from_value(json!({"files": [
            {"path": "stale:sprite/hero#image", "outcome": "rebase", "why": "a small shift"},
            {"path": "stale:sprite/hero#icon", "outcome": "fork", "why": "both matter",
             "loses": "the icon splits in two"},
            {"path": "held:1", "outcome": "discard", "why": "the user's is newer"},
            {"path": "held:2", "outcome": "merged", "why": "kept both", "value": "Mira B"},
        ]}))
        .unwrap();
        let losses: Vec<Option<&str>> = resolved.files.iter().map(FileResolved::loss).collect();
        assert_eq!(losses[0], Resolution::Rebase.loss());
        assert_eq!(losses[1], Some("the icon splits in two"));
        assert_eq!(losses[2], Resolution::Discard.loss());
        assert_eq!(losses[3], None);
        assert_eq!(resolved.files[3].value, Some(json!("Mira B")));
        for outcome in [
            Resolution::Ours,
            Resolution::Theirs,
            Resolution::Rebase,
            Resolution::Fork,
            Resolution::Discard,
        ] {
            assert!(outcome.loss().is_some(), "{outcome:?}");
        }
        assert_eq!(Resolution::Unresolved.loss(), None);
        let back = serde_json::to_value(&resolved.files[0]).unwrap();
        assert!(back.get("loses").is_none() && back.get("value").is_none());
    }

    #[test]
    fn arguments_serialize_back_to_what_the_model_sent() {
        let args = DispatchArgs {
            copy: Vec::new(),
            repairing: None,
            specialist: "coder".to_string(),
            title: "t".to_string(),
            task: "do it".to_string(),
            constraints: vec!["no deps".to_string()],
            acceptance: vec!["tests pass".to_string()],
            live_view: true,
            items: vec!["shot/opening".to_string()],
            target: Some("shot/opening".to_string()),
            new_panels: vec!["level-editor".to_string()],
            focus: None,
            ambiguous: true,
            animation: Some(polywright_core::kind::animation::job::AnimationAsk {
                state: Some("walk".to_string()),
                frame: Some(2),
                redraw: None,
                ..polywright_core::kind::animation::job::AnimationAsk::default()
            }),
            slot: Some("frame".to_string()),
            count: None,
            missing: true,
            file: None,
            inputs: Default::default(),
        };
        let back: DispatchArgs =
            serde_json::from_value(serde_json::to_value(&args).unwrap()).unwrap();
        assert_eq!(back, args);
    }
}
