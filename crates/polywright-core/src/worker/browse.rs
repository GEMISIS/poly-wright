//! What the file browser asks of the worker, and what it hears back.
//!
//! The browser lists a folder when it is opened and the worker watches it
//! while it stays open, sending a fresh [`BrowseEvent::Listed`] whenever
//! its entries change on disk, from whatever changed them. Paths are
//! relative to the project root, `/`-separated, `""` for the root itself,
//! and fenced to the project ([`crate::project_dir`]).

use crate::project_dir::Listing;

/// A request from the file browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowseCommand {
    /// List the folder (`""` for the project itself), and watch it until
    /// [`BrowseCommand::Forget`]. Answers with [`BrowseEvent::Listed`],
    /// then again each time its entries change.
    List(String),
    /// The folder was closed in the browser: stop watching it.
    Forget(String),
    /// Make an empty file, or a folder. Answers with
    /// [`BrowseEvent::Created`] and the folder's new listing.
    Create {
        /// Where, from the project root.
        path: String,
        /// Whether it is a folder.
        folder: bool,
    },
    /// Rename or move a file or folder. Answers with
    /// [`BrowseEvent::Renamed`] and the folders' new listings.
    Rename {
        /// Where it is.
        from: String,
        /// Where it goes.
        to: String,
    },
    /// Delete a file, or a folder with everything in it, for good. Answers
    /// with [`BrowseEvent::Deleted`] and the folder's new listing.
    Delete(String),
}

impl BrowseCommand {
    /// The path the command is about: the folder listed or forgotten, the
    /// file or folder made, renamed or deleted.
    pub fn path(&self) -> &str {
        match self {
            Self::List(path) | Self::Forget(path) | Self::Delete(path) => path,
            Self::Create { path, .. } => path,
            Self::Rename { from, .. } => from,
        }
    }
}

/// News for the file browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowseEvent {
    /// A folder's entries, or why it can't be listed.
    Listed {
        /// The folder.
        dir: String,
        /// Its entries, or why not, in words the user can act on.
        listing: Result<Listing, String>,
    },
    /// A file or folder was made.
    Created {
        /// Where.
        path: String,
        /// Whether it is a folder.
        folder: bool,
    },
    /// A file or folder was renamed or moved.
    Renamed {
        /// Where it was.
        from: String,
        /// Where it is now.
        to: String,
    },
    /// A file or folder was deleted.
    Deleted(String),
    /// A change was refused, or failed: nothing changed.
    Refused {
        /// The path of the command refused ([`BrowseCommand::path`]).
        path: String,
        /// Why, in words the user can act on.
        message: String,
    },
}
