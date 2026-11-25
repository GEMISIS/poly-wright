//! A task's words and small conversions: what its activity and its record
//! say of how it stands and ended.

use polywright_core::ActivityOutcome;
use polywright_core::landing::FileChange as LandedChange;
use polywright_core::task::{ChangedFile, FileChange, TaskStatus};

use crate::context;
#[cfg(doc)]
use polywright_core::worker::Event;

/// What a task that never got a run is marked with.
pub(crate) const ORPHANED: &str = "PolyWright closed before the backend confirmed this task had \
    started, so it could not be followed. What it changed is kept in its workspace.";

/// What the user is told when a task could not be stopped.
pub(crate) const STOP_FAILED: &str = "PolyWright couldn't stop the task.";

/// What the user is told when a task's changes could not be read.
pub(crate) const NO_DIFF: &str = "PolyWright couldn't read what this task changed.";

/// A failed status saying `message`.
pub(crate) fn failed(message: String) -> TaskStatus {
    TaskStatus::Failed { message }
}

/// What a task's activity says on moving to `status`, in a sentence: why it
/// waits, or how it ended. Work still to do or under way says nothing here:
/// its stage arrives as [`Event::ActivityDoing`], for the UI to word.
pub(crate) fn status_detail(status: &TaskStatus) -> Option<String> {
    match status {
        TaskStatus::Queued | TaskStatus::Starting | TaskStatus::Running { .. } => None,
        other => Some(context::status_label(other)),
    }
}

/// A task's activity label, such as "coder: Make it blue".
pub(crate) fn task_label(specialist: &str, title: &str) -> String {
    format!("{specialist}: {title}")
}

/// A file a workspace changed, as a task's result lists it.
pub(crate) fn changed_file(change: &LandedChange) -> ChangedFile {
    let (path, change) = match change {
        LandedChange::Added(path) => (path, FileChange::Added),
        LandedChange::Modified(path) => (path, FileChange::Modified),
        LandedChange::Deleted(path) => (path, FileChange::Deleted),
    };
    ChangedFile {
        path: path.clone(),
        change,
    }
}

/// How a task's activity ended.
pub(crate) fn activity_outcome(status: &TaskStatus) -> ActivityOutcome {
    match status {
        TaskStatus::Succeeded => ActivityOutcome::Succeeded,
        TaskStatus::Cancelled => ActivityOutcome::Cancelled,
        other => ActivityOutcome::Failed {
            message: context::status_label(other),
        },
    }
}
