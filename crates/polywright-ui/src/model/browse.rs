//! What the file browser knows of the project's folders: each folder's
//! entries as last listed, the folders the worker watches, and the changes
//! on their way.
//!
//! Listings are kept once read, even for a folder closed since, so
//! filtering finds what the user has opened before; a folder is listed
//! again each time it opens.

use std::collections::{BTreeMap, BTreeSet};

use polywright_core::project_dir::{Listing, moved, within};
use polywright_core::worker::{BrowseCommand, BrowseEvent};

use super::alerts::Alert;

/// The file browser's folders.
#[derive(Debug, Default)]
pub(crate) struct Browse {
    /// Each folder's entries as last listed, by folder (`""` for the
    /// project itself).
    pub(crate) listed: BTreeMap<String, Listing>,
    /// Why each folder that couldn't be listed couldn't.
    pub(crate) failed: BTreeMap<String, String>,
    /// The folders the worker lists and watches: asked for, not forgotten.
    pub(crate) live: BTreeSet<String>,
    /// The paths with a change on its way.
    pub(crate) pending: BTreeSet<String>,
    /// Counts every change, so what is worked out from the listings is
    /// worked out again only when they change.
    pub(crate) generation: u64,
    /// What changed since the window last looked, for the browser to
    /// follow.
    done: Vec<Done>,
}

/// A change the worker made, for the browser to follow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Done {
    /// A file, or a folder, was made at `path`.
    Created {
        /// Where.
        path: String,
        /// Whether it is a folder.
        folder: bool,
    },
    /// What was at `from` is at `to` now.
    Renamed {
        /// Where it was.
        from: String,
        /// Where it is.
        to: String,
    },
    /// What was at the path is gone.
    Deleted(String),
}

impl Browse {
    /// Show what `command` does at once.
    pub(crate) fn sent(&mut self, command: &BrowseCommand) {
        match command {
            BrowseCommand::List(dir) => {
                self.live.insert(dir.clone());
            }
            BrowseCommand::Forget(dir) => {
                self.live.remove(dir);
            }
            BrowseCommand::Create { .. }
            | BrowseCommand::Rename { .. }
            | BrowseCommand::Delete(_) => {
                self.pending.insert(command.path().to_owned());
            }
        }
    }

    /// Take the worker's news, saying in `alerts` why a change was refused.
    pub(crate) fn apply(&mut self, event: BrowseEvent, alerts: &mut Vec<Alert>) {
        self.generation += 1;
        match event {
            BrowseEvent::Listed { dir, listing } => match listing {
                Ok(listing) => {
                    self.failed.remove(&dir);
                    self.listed.insert(dir, listing);
                }
                Err(why) => {
                    // The worker no longer watches it.
                    self.live.remove(&dir);
                    self.listed.remove(&dir);
                    self.failed.insert(dir, why);
                }
            },
            BrowseEvent::Created { path, folder } => {
                self.pending.remove(&path);
                self.done.push(Done::Created { path, folder });
            }
            BrowseEvent::Renamed { from, to } => {
                self.pending.remove(&from);
                self.moved(&from, &to);
                self.done.push(Done::Renamed { from, to });
            }
            BrowseEvent::Deleted(path) => {
                self.pending.remove(&path);
                self.gone(&path);
                self.done.push(Done::Deleted(path));
            }
            BrowseEvent::Refused { path, message } => {
                self.pending.remove(&path);
                alerts.push(Alert::CantChange { why: message });
            }
        }
    }

    /// `from` and everything in it moved to `to`: the worker watches none
    /// of it any more, and the listings move with it.
    fn moved(&mut self, from: &str, to: &str) {
        let inside: Vec<String> = self
            .listed
            .keys()
            .filter(|dir| within(dir, from))
            .cloned()
            .collect();
        for dir in inside {
            let listing = self.listed.remove(&dir).unwrap_or_default();
            self.listed.insert(moved(&dir, from, to), listing);
        }
        self.live.retain(|dir| !within(dir, from));
    }

    /// `path` and everything in it are gone.
    fn gone(&mut self, path: &str) {
        self.listed.retain(|dir, _| !within(dir, path));
        self.failed.retain(|dir, _| !within(dir, path));
        self.live.retain(|dir| !within(dir, path));
    }

    /// The worker has stopped: nothing on its way will arrive.
    pub(crate) fn worker_stopped(&mut self) {
        self.pending.clear();
    }

    /// What was made, renamed and deleted since the last call.
    pub(crate) fn take_done(&mut self) -> Vec<Done> {
        std::mem::take(&mut self.done)
    }
}
