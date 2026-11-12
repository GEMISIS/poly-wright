//! What the window says when it asks the user to settle a landing
//! conflict or to keep a proposed panel, as plain text: the window's
//! conflict sheet and proposal banner draw these words, and `polywright
//! chat` prints them, so each reads the same wherever it is answered.

use polywright_core::task::{OpenConflict, TaskRecord};

/// What keeps the user's version of a file in conflict.
pub const KEEP_MINE: &str = "Keep mine";

/// What takes the task's version.
pub const USE_THEIRS: &str = "Use the task's";

/// What takes the version from before the task, for an undo.
pub const UNDO_ANYWAY: &str = "Undo it anyway";

/// What a binary file's conflict says.
pub const BINARY: &str = "This is a binary file, so one version has to win.";

/// What a conflict says when the resolver gave no reason.
pub const NO_REASON: &str =
    "The conflict resolver couldn't tell which version to keep, so it's your call.";

/// The last part of `path`: the file's own name.
pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether `record`'s conflicts come from undoing it.
pub fn undoing(record: &TaskRecord) -> bool {
    record
        .landing
        .as_ref()
        .is_some_and(|landing| landing.undoing)
}

/// The conflict sheet's title for `conflict` of `record`.
pub fn conflict_title(record: &TaskRecord, conflict: &OpenConflict) -> String {
    let name = file_name(&conflict.path);
    match undoing(record) {
        true => format!(
            "Undoing “{}” and your edits both changed {name}",
            record.title
        ),
        false => format!("This task and your edits both changed {name}"),
    }
}

/// What takes the task's side of `record`'s conflicts: its version, or for
/// an undo, the version from before it.
pub fn theirs_label(record: &TaskRecord) -> &'static str {
    match undoing(record) {
        true => UNDO_ANYWAY,
        false => USE_THEIRS,
    }
}

/// Why the resolver left `conflict` to the user, or [`NO_REASON`].
pub fn conflict_reason(conflict: &OpenConflict) -> &str {
    conflict
        .unresolved
        .as_deref()
        .filter(|why| !why.trim().is_empty())
        .unwrap_or(NO_REASON)
}

/// The files of `record` that wait for the user: those the resolver tried
/// and could not settle.
pub fn waiting(record: &TaskRecord) -> Vec<&OpenConflict> {
    record
        .open_conflicts()
        .iter()
        .filter(|conflict| conflict.unresolved.is_some())
        .collect()
}

/// What a proposed panel says about itself.
pub const PROPOSED_NOTE: &str = "The Project Agent proposed this panel.";

/// What a proposed panel says to do about it.
pub const PROPOSED_HINT: &str = "Keep it to add it to your workspace, or remove it.";

/// What keeps a proposed panel.
pub const KEEP_IT: &str = "Keep it";

/// What removes a proposed panel.
pub const REMOVE: &str = "Remove";
