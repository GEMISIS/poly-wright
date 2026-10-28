//! A project file's text saved from a panel after the file changed on
//! disk under the edit (refused as stale, [`ErrorCode::StaleWorkingCopy`]):
//! what the user wrote is kept here, on this machine in
//! `.polywright/local/text-conflicts.json`, and shown as a decision card
//! on the file's item with the ways to settle it, each with what it
//! loses: save it over the file as it is now, or keep the file. Choosing
//! is carried out through the store, as the user, once the file is
//! checked to still be the version the card was shown with; one that
//! changed again stays open, on its new version.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use leviath_core::mime::sha256_hex;
use panel_spec::ErrorCode;
use panel_spec::path::ProjectPath;
use panel_spec::slice::{Actor, Mutation, Origin};
use polywright_context::Envelope;
use polywright_core::MARKER_DIR;
use polywright_core::worker::{ConflictCard, SettleOption};
use serde::{Deserialize, Serialize};

use crate::resolve::model::{CHANGED_AGAIN, NOT_A_CHOICE};
use crate::service::Service;

/// The file, relative to `.polywright/`.
pub(crate) const TEXTS_FILE: &str = "local/text-conflicts.json";

/// How a text conflict's id starts: `text:<item>`.
pub(crate) const PREFIX: &str = "text:";

/// Save the user's text over the file as it is now.
pub(crate) const MINE: &str = "mine";

/// Keep the file as it is, dropping the user's text.
pub(crate) const THEIRS: &str = "theirs";

/// Why a text conflict is open when it is first kept.
pub(crate) const CHANGED: &str =
    "The file changed on disk after you started editing, so saving would lose that change.";

/// One user's text a file changed under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TextConflict {
    /// The file's item, `file/<path>`.
    pub(crate) item: String,
    /// What the user wrote.
    pub(crate) text: String,
    /// The SHA-256 of the file as the card shows it.
    pub(crate) now_sha256: String,
    /// Why it is open.
    pub(crate) why: String,
}

/// The open text conflicts of one project.
#[derive(Debug)]
pub(crate) struct Texts {
    /// The file.
    path: PathBuf,
    /// Held across a read and the write after it.
    writing: Mutex<()>,
}

impl Texts {
    /// The text conflicts kept in the project at `root`.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            path: root.join(MARKER_DIR).join(TEXTS_FILE),
            writing: Mutex::new(()),
        }
    }

    /// Every open one, by id; none when the file is missing or broken.
    pub(crate) fn read(&self) -> BTreeMap<String, TextConflict> {
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Change the open ones with `change`, and keep what it leaves.
    fn update(&self, change: impl FnOnce(&mut BTreeMap<String, TextConflict>)) {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut open = self.read();
        change(&mut open);
        let text = serde_json::to_string_pretty(&open).unwrap_or_default();
        let written = polywright_core::files::write_atomic(&self.path, text.as_bytes());
        super::logged("keeping the text conflicts", written);
    }
}

/// The card `conflict`, open as `id`, shows.
fn card(id: &str, conflict: &TextConflict) -> ConflictCard {
    let path = conflict
        .item
        .strip_prefix("file/")
        .unwrap_or(&conflict.item);
    let option = |choice: &str, label: &str, loses: &str| SettleOption {
        choice: choice.to_owned(),
        label: label.to_owned(),
        loses: loses.to_owned(),
    };
    ConflictCard {
        id: id.to_owned(),
        item: conflict.item.clone(),
        title: format!("{path} changed on disk under your unsaved edit"),
        why: conflict.why.clone(),
        options: vec![
            option(
                MINE,
                "Save my text over it",
                "The change made on disk is replaced.",
            ),
            option(THEIRS, "Keep the file as it is", "Your edit is dropped."),
        ],
    }
}

impl Service {
    /// The SHA-256 of the file `item` (`file/<path>`) is now; empty when
    /// it can't be read.
    fn file_sha256(&self, item: &str) -> String {
        let path = item
            .strip_prefix("file/")
            .and_then(|path| ProjectPath::new(path).ok());
        let bytes = path.and_then(|path| self.model().backend().read_file(&path).ok().flatten());
        bytes.map(|bytes| sha256_hex(&bytes)).unwrap_or_default()
    }

    /// The user's `text` for the file `item` was refused: the file changed
    /// on disk under it. Kept, and shown as a card.
    pub(crate) fn text_refused(&self, item: &str, text: &str) {
        let conflict = TextConflict {
            item: item.to_owned(),
            text: text.to_owned(),
            now_sha256: self.file_sha256(item),
            why: CHANGED.to_owned(),
        };
        self.panels.texts.update(|open| {
            open.insert(format!("{PREFIX}{item}"), conflict);
        });
        self.emit_model();
    }

    /// The open text conflicts, as their items' decision cards.
    pub(crate) fn text_cards(&self) -> Vec<ConflictCard> {
        self.panels
            .texts
            .read()
            .iter()
            .map(|(id, conflict)| card(id, conflict))
            .collect()
    }

    /// The user chose `choice` for the open text conflict `id`.
    pub(crate) fn settle_text(&self, id: &str, choice: &str) {
        let Some(conflict) = self.panels.texts.read().remove(id) else {
            return;
        };
        let outcome = match choice {
            MINE => self.save_over(&conflict),
            THEIRS => Ok(()),
            _ => Err((NOT_A_CHOICE.to_owned(), conflict.now_sha256.clone())),
        };
        self.panels.texts.update(|open| match outcome {
            Ok(()) => {
                open.remove(id);
            }
            Err((why, now_sha256)) => {
                open.insert(
                    id.to_owned(),
                    TextConflict {
                        why,
                        now_sha256,
                        ..conflict
                    },
                );
            }
        });
        self.emit_model();
    }

    /// Save `conflict`'s text over its file, still the version its card
    /// shows; `Err` with why it stays open and the version it is on.
    fn save_over(&self, conflict: &TextConflict) -> Result<(), (String, String)> {
        let mutation = Mutation::SetFileText {
            item: conflict.item.clone(),
            text: conflict.text.clone(),
            base_sha256: conflict.now_sha256.clone(),
        };
        let envelope = Envelope::new(mutation, Actor::User, Origin::System);
        match self.model().apply(envelope) {
            Ok(_) => Ok(()),
            Err(refusal) if refusal.code() == ErrorCode::StaleWorkingCopy => {
                Err((CHANGED_AGAIN.to_owned(), self.file_sha256(&conflict.item)))
            }
            Err(refusal) => Err((refusal.to_string(), conflict.now_sha256.clone())),
        }
    }
}

#[cfg(test)]
mod tests;
