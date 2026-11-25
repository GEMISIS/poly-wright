//! PolyWright's built-in agents.
//!
//! The Project Agent and the Project Creator run on PolyWright's own
//! reasoner; the specialists (coder, investigator, scaffolder, panel
//! designer and the rest) are Leviath run graphs. Each ships as a Leviath
//! blueprint ([`polywright_backend::AgentCatalog::blueprints`]) that
//! PolyWright installs into the user's Leviath the first time it runs, and
//! asks before it replaces; a run whose graph is exactly the blueprint's
//! starts by its name, and any other is sent inline.
//!
//! # The conversational agents
//!
//! Three run on PolyWright's own reasoner: the Project Agent, the Project
//! Creator, and the Panel Proposer ([`PANEL_PROPOSER_ID`]), which says what a panel
//! would be and drafts it, in a conversation of its own, before anything
//! is built.
//!
//! Each [`AgentDefinition`] carries its instructions and its tools. A tool's
//! `parameters` is a JSON Schema written to match its argument type in
//! [`polywright_backend::tools`] exactly: the same field names, the same
//! required fields, and the same snake_case enum values. The service
//! appends the specialist list and the user's preferences after the Project
//! Agent's instructions.
//!
//! # The specialists
//!
//! Each [`polywright_backend::SpecialistDefinition`]'s `graph` is the JSON
//! form of a Leviath
//! blueprint's `[graph]` table, embedded from `src/graphs/*.toml`. Every
//! graph declares the same text inputs, [`SPECIALIST_INPUTS`] (the coder and
//! the scaffolder also [`MAINTAINED_INPUT`], and the coder
//! [`LIVE_VIEW_PROTOCOL_INPUT`]), then [`AUTONOMY_INPUT`], and the four that
//! items can be dispatched to (the coder, investigator, scaffolder and panel
//! designer) the dispatch's [`ITEMS_INPUT`] and [`PANEL_INPUT`], the
//! [`LIVE_VIEW_PROTOCOL_INPUT`], and an [`ATTACHMENTS_REGION`] for the items'
//! files. Every piece of context a specialist is given is a declared input,
//! never text folded into the task. A graph also routes its tools' results
//! to regions of their own (`tool_routing`), so only its own turns fill the
//! conversation. It ends in an output stage that submits a Markdown
//! summary. PolyWright fills each built-in stage's `model.models` list from
//! its role at load time and never rewrites a project specialist's declared
//! list except to append media fallbacks and re-partition a declared review
//! stage. Leviath executes the listed choices using its configured
//! providers. PolyWright supplies declared inputs and only the integration
//! schemas and tools required by its own task interface.
//!
//! The panel designer is the one specialist with more: it also takes
//! `storage`, where its panels are kept, its `scope`, the project's `kinds`
//! and agents, its `workflow` and its `jobs`, and ends in JSON. Its plan
//! stage decides which panels serve which jobs; its `write` stage fans out
//! to [`PANEL_WRITER_STAGE`], one writer per panel, each writing its spec
//! through PolyWright's context tools and answering with `{id, title}`; and
//! it ends with a [`polywright_backend::tools::PanelsDesigned`].
//!
//! The media editor ([`media_editor`]) is the one dispatchable specialist
//! whose model is not a role's: it changes one picture, sound or video in
//! place, its one stage running on the models PolyWright finds take the
//! file's type in and give it out, and what its model makes is the change.
//! It takes no media, maintained files or panel, and its `items` input
//! describes its one file, attached in its own region.
//!
//! Five more graphs are not dispatchable, and answer in JSON rather than
//! Markdown, each against a schema written to match its type in
//! [`polywright_backend::tools`]: the agent creator, which designs a project
//! specialist ([`polywright_backend::tools::SpecialistDraft`]) when the
//! Project Agent calls `create_specialist`; the provider scout, which
//! researches the web for a model that handles some content
//! ([`polywright_backend::tools::ScoutReport`]) once the user consents; the
//! limit scout, which looks up the most audio or video a media model makes
//! per request ([`polywright_backend::tools::LimitReport`]), with the same
//! consent; the
//! bug filer, which files a bug report the user confirmed on GitHub
//! ([`polywright_backend::tools::BugFiled`]) through a GitHub MCP server the
//! user set up in Leviath (its graph names no GitHub tool: the service adds
//! the server's to its [`polywright_backend::tools::BUG_FILER_STAGE`] stage
//! when it starts it); and the conflict resolver, which settles the files a
//! landing task and the project both changed in ways that did not merge
//! ([`polywright_backend::tools::ConflictsResolved`]), fanning out to
//! [`polywright_backend::tools::RESOLVE_FILE_STAGE`], one worker per file,
//! when there are more than two. Its inputs are `task`, `conflicts`,
//! `original` and `project`, and it may write only the conflicted files.
//!
//! One more sets a project up, and only reads: the job deriver, which
//! lists the jobs that recur in it ([`polywright_core::jobs::JobsDerived`]),
//! which the panel designer then plans from (its [`JOBS_INPUT`]).
//!
//! And one arranges a panel: the panel builder ([`panel_builder`]), a
//! single output stage with no file tools, whose regions that never change
//! are sent first, and whose answer is an arrangement
//! ([`panel_spec::arrange::Arrangement`]) PolyWright compiles.
//!
//! And one sets a project agent up as a hookup of a block: the agent maker
//! ([`agent_maker`]), built the same way, whose answer is a hookup
//! ([`polywright_core::hookup::Hookup`]) PolyWright checks.

use polywright_backend::{AgentCatalog, AgentDefinition};

pub mod agent_maker;
pub mod blocks;
pub mod diagram;
mod explorer;
pub mod guide;
mod instructions;
pub mod media_editor;
pub mod media_reader;
mod model;
pub mod model_tools;
pub mod panel_builder;
mod panels;
mod proposer;
pub use proposer::PANEL_PROPOSER_ID;
mod setup;
mod specialists;
#[cfg(test)]
mod tests;
mod tools;

/// The Project Agent's id.
pub const PROJECT_AGENT_ID: &str = "project-agent";
/// The Project Creator's id.
pub const PROJECT_CREATOR_ID: &str = "project-creator";
/// The coder specialist's id: one bounded code change, with tests.
pub const CODER_ID: &str = "coder";
/// The investigator specialist's id: read-only answers about the project.
pub const INVESTIGATOR_ID: &str = "investigator";
/// The item writer's id: makes and changes the project's items from other
/// items or from words, through the store alone.
pub const ITEM_WRITER_ID: &str = "item-writer";
/// The project setup specialist's id: a new project's starting setup, for
/// any kind of project.
pub const SCAFFOLDER_ID: &str = "scaffolder";
/// The panel designer's id: plans workspace panels and writes them in
/// parallel.
pub const PANEL_DESIGNER_ID: &str = "panel_designer";
/// The panel designer's stage that writes one panel, run once per panel by
/// its fan-out.
pub const PANEL_WRITER_STAGE: &str = "write_panel";
/// What a panel writer submits when no write of its panel went through:
/// the panel's id and title, `written` false, and `why`, the errors left.
/// Every text that tells a writer to say so quotes this, and its output
/// schema takes it.
pub const NOT_WRITTEN_ANSWER: &str = r#"{"id", "title", "written": false, "why"}"#;
/// The agent creator's id: designs a specialist for one project.
pub const AGENT_CREATOR_ID: &str = "agent-creator";
/// The agent maker's id: sets a project agent up as a hookup of a block
/// ([`agent_maker`]).
pub const AGENT_MAKER_ID: &str = "agent-maker";
/// The provider scout's id: finds a model that handles some content.
pub const PROVIDER_SCOUT_ID: &str = "provider-scout";
/// The limit scout's id: looks up the most a media model makes per request.
pub const LIMIT_SCOUT_ID: &str = "limit-scout";
/// The bug filer's id: files a confirmed bug report on GitHub.
pub const BUG_FILER_ID: &str = "bug-filer";
/// The conflict resolver's id: settles the files a landing task and the
/// project both changed in ways that did not merge.
pub const CONFLICT_RESOLVER_ID: &str = "conflict_resolver";
/// The project explorer's id: maps a project that already has files before
/// it is set up.
pub const PROJECT_EXPLORER_ID: &str = "project-explorer";
/// The job deriver's id: lists the jobs that recur in a project, which its
/// panels are planned from.
pub const JOB_DERIVER_ID: &str = "job-deriver";

/// The model designer's id.
pub const MODEL_DESIGNER_ID: &str = "model-designer";
/// The panel builder's id: arranges one panel for a request
/// ([`panel_builder`]).
pub const PANEL_BUILDER_ID: &str = "panel-builder";
/// The media reader's id: reads a picture or recording for a heavy
/// transform.
pub const MEDIA_READER_ID: &str = "media-reader";
/// The media editor's id: changes one picture, sound or video in place
/// ([`media_editor`]).
pub const MEDIA_EDITOR_ID: &str = "media-editor";
/// One more input of the panel designer: the jobs that recur in the project
/// and its real items ([`polywright_core::jobs`]), in words.
pub const JOBS_INPUT: &str = "jobs";

/// One more input of the panel designer and the agent creator: the project
/// map the explorer made ([`polywright_core::project_map`]), in words.
pub const PROJECT_MAP_INPUT: &str = "project_map";

/// The inputs every specialist graph declares, all Leviath `text` inputs. A
/// spawn may send any of them and no others:
///
/// - `task` (required): the task's instructions; for the scaffolder, the
///   accepted proposal's `scaffold`.
/// - `constraints`: the task's constraints, one per line.
/// - `acceptance`: the task's acceptance criteria, one per line.
/// - `project`: the `project` context block (the manifest TOML).
/// - `request`: the `request` context block (the user's latest messages).
///
/// The panel designer also takes `storage`, `committed` or `local`.
pub const SPECIALIST_INPUTS: [&str; 5] =
    ["task", "constraints", "acceptance", "project", "request"];

/// The input every graph declares last: how much the user wants to be
/// consulted (their autonomy level and per-category rules, in words), which
/// the dispatcher fills for every task. The stages that decide how the work
/// goes ask the user under it (`ask_user_choice`, `ask_user_text`,
/// `ask_user_confirm`); the rest never ask.
pub const AUTONOMY_INPUT: &str = "autonomy";

/// One more input of the specialists that change the project (the coder
/// and the scaffolder): the files PolyWright's panels show, one per line as
/// `path — what it shows`, which a task that changes what one of them
/// describes updates too.
pub const MAINTAINED_INPUT: &str = "maintained";

/// One more input of the coder: the live view protocol (and how to run its
/// check), given only to a task that adds or fixes the client an app uses
/// to render live into a panel's `live_view`.
pub const LIVE_VIEW_PROTOCOL_INPUT: &str = "live_view_protocol";

/// One more input of the specialists items are dispatched to: the items the
/// task works on, one per line, whose files are in [`ATTACHMENTS_REGION`].
pub const ITEMS_INPUT: &str = "items";

/// One more input of the same specialists: the title of the panel a
/// dispatch came from, when one did.
pub const PANEL_INPUT: &str = "panel";

/// The region, taking files of any media type, where the files of the items
/// a task works on land, in the graphs items are dispatched to.
pub const ATTACHMENTS_REGION: &str = "attachments";

/// One more input of the agent creator: the project's kinds, each with its
/// slots and the file types they take, its links and where its files are
/// kept, for a specialist that consumes or produces them.
pub const KINDS_INPUT: &str = "kinds";

/// One more input of the agent creator: the models the user can reach, with
/// what each takes and makes, and the user's provider order, for choosing
/// the model of a stage that makes a file.
pub const MODELS_INPUT: &str = "models";

/// One more input of the agent creator: the model PolyWright finds for
/// each media type the project's kinds keep, read and made, which its design
/// uses as evidence.
pub const RESOLVED_MODELS_INPUT: &str = "resolved_models";

/// One more input of the coder, the investigator, the scaffolder and the
/// panel designer: which models make and read the project's media, which
/// agents make each kind's media, and the rule never to make media as text
/// or code.
pub const MEDIA_INPUT: &str = "media";

/// Every built-in agent.
pub fn catalog() -> AgentCatalog {
    let specialists = specialists::all();
    // The panel designer is no longer dispatched: panels are arrangements.
    let ids = specialists.iter().map(|s| s.id.as_str());
    let ids: Vec<&str> = ids.filter(|id| *id != PANEL_DESIGNER_ID).collect();
    let project_agent = AgentDefinition {
        id: PROJECT_AGENT_ID.to_string(),
        name: "Project Agent".to_string(),
        instructions: instructions::project_agent(),
        tools: tools::project_agent(&ids),
    };
    let project_creator = AgentDefinition {
        id: PROJECT_CREATOR_ID.to_string(),
        name: "Project Creator".to_string(),
        instructions: instructions::project_creator(),
        tools: tools::project_creator(),
    };
    let existing_project_creator = AgentDefinition {
        id: PROJECT_CREATOR_ID.to_string(),
        name: "Project Creator".to_string(),
        instructions: instructions::existing_project_creator(),
        tools: tools::existing_project_creator(),
    };
    AgentCatalog {
        project_agent,
        project_creator,
        existing_project_creator,
        panel_proposer: proposer::panel_proposer(),
        specialists,
        agent_creator: specialists::agent_creator(),
        agent_maker: agent_maker::agent_maker(),
        provider_scout: specialists::provider_scout(),
        limit_scout: specialists::limit_scout(),
        bug_filer: specialists::bug_filer(),
        conflict_resolver: specialists::conflict_resolver(),
        project_explorer: explorer::project_explorer(),
        job_deriver: setup::job_deriver(),
        model_designer: model::model_designer(),
        panel_builder: panel_builder::panel_builder(),
        legacy_panels: false,
    }
}
