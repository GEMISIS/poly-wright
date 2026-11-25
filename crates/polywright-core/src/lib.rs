//! PolyWright's domain core.
//!
//! Nothing here knows about the UI toolkit. It holds the project a window is
//! opened on, the activities the shell shows as running, and the background
//! worker that does every piece of I/O off the UI thread: the UI sends a
//! [`Command`] and gets [`Event`]s back, so a slow disk or network can never
//! freeze a frame.

pub mod activity;
pub mod agent_page;
pub mod agent_versions;
pub mod agents;
pub mod attachment;
pub mod blueprints;
pub mod capability;
pub use polywright_context::clock;
pub mod command;
pub mod contain;
pub mod conversation;
pub mod creation;
pub mod decision;
pub mod diagnostics;
pub mod evidence;
pub mod graph_inputs;
pub mod hookup;
pub use polywright_context::files;
pub mod ids;
pub mod inbox;
pub mod item;
pub mod jobs;
pub use polywright_context::kind;
pub mod chain;
pub mod landing;
pub mod launcher;
pub mod manifest;
pub mod open_targets;
pub mod panel;
pub mod panel_proposal;
pub mod panel_versions;
pub mod plan;
pub mod process;
pub mod profile;
pub mod programs;
pub mod progress;
pub mod project;
pub mod project_dir;
pub mod project_file;
pub mod project_map;
pub mod provider_commands;
pub mod provider_errors;
pub mod provider_view;
pub mod providers;
pub mod recents;
pub mod report;
pub mod saved_agents;
pub mod secret;
pub mod settings;
pub mod setup;
pub mod specialist;
pub mod spend;
pub mod store;
pub mod suggestion;
pub mod task;
pub mod timeline;
pub mod vcs;
pub mod worker;
pub mod workspace;

pub use activity::{ActivityId, ActivityIds, ActivityKind, ActivityOutcome};
pub use ids::{
    CapabilityRequestId, ConversationId, DecisionId, ItemId, MessageId, QuestionId,
    SpecialistProposalId, TaskId, TurnId, new_id,
};
pub use launcher::{
    CardStatus, LauncherCommand, LauncherEmitter, LauncherEndpoint, LauncherEvent, LauncherLink,
    LauncherSubject, PickPurpose, ProjectCard, UserSetup, WindowRequest, launcher_channel,
};
pub use project::{
    Entry, EntryKind, MARKER_DIR, MAX_ENTRIES, Project, ProjectError, ProjectSummary,
};
pub use secret::Secret;
pub use task::{AnswerChoice, MessageDelivery, TaskAnswer, TaskStatus, ToolCall};
pub use worker::{
    Command, CommandReceiver, CreationProgress, CreationStep, Event, EventSender, Repaint,
    StepState, Subject, WorkerEndpoint, WorkerLink, channel, run_worker, spawn_worker,
};
