//! PolyWright's domain core.
//!
//! Nothing here knows about the UI toolkit. It holds the project a window is
//! opened on, the activities the shell shows as running, and the background
//! worker that does every piece of I/O off the UI thread: the UI sends a
//! [`Command`] and gets [`Event`]s back, so a slow disk or network can never
//! freeze a frame.

pub mod activity;
pub mod project;
pub mod worker;

pub use activity::{ActivityId, ActivityIds, ActivityKind, ActivityOutcome};
pub use project::{
    Entry, EntryKind, MARKER_DIR, MAX_ENTRIES, Project, ProjectError, ProjectSummary,
};
pub use worker::{
    Command, Event, Repaint, WorkerEndpoint, WorkerLink, channel, run_worker, spawn_worker,
};
