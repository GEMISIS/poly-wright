//! What the worker said about attachments: each one the composer staged,
//! by the window's id for it, and the pictures attachments hold, by their
//! bytes' SHA-256. Which attachments the composer holds is the window's own
//! ([`crate::views::UiState::chips`]).

use std::collections::BTreeMap;

use polywright_core::attachment::StagedAttachment;
use polywright_core::project_file::PictureLoad;

/// Attachments as the worker reports them.
#[derive(Debug, Default)]
pub(crate) struct Attachments {
    /// What the worker kept of each staged attachment, or why it couldn't.
    pub(crate) staged: BTreeMap<u64, Result<StagedAttachment, String>>,
    /// The pictures asked for, by SHA-256: `None` until decoded.
    pub(crate) pictures: BTreeMap<String, Option<PictureLoad>>,
}

impl Attachments {
    /// The worker staged the attachment `id`, or couldn't.
    pub(crate) fn staged(&mut self, id: u64, attachment: Result<StagedAttachment, String>) {
        self.staged.insert(id, attachment);
    }

    /// The picture `sha256` holds was decoded, or couldn't be.
    pub(crate) fn picture(&mut self, sha256: String, picture: PictureLoad) {
        self.pictures.insert(sha256, Some(picture));
    }

    /// The picture `sha256` holds was asked for.
    pub(crate) fn asked(&mut self, sha256: &str) {
        self.pictures.entry(sha256.to_string()).or_insert(None);
    }
}
