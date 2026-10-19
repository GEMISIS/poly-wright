//! The files open in the editor: what each holds, what the user changed,
//! and where its save, its reload and its comparison stand.
//!
//! A file is dirty while its text differs from what was last read or
//! saved. A change on disk reloads a clean file quietly, noting the task
//! that made it; over unsaved edits it waits as the newer version, for the
//! user to keep theirs, take it, or compare the two.

use std::collections::BTreeMap;

use polywright_core::project_file::FileContent;

use crate::diff::{self, DiffLine};

/// Where an open file's first read stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Load {
    /// Asked for.
    Loading,
    /// Read.
    Loaded,
    /// It could not be opened, for this reason.
    Failed(String),
}

/// Why a file opens read-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadOnly {
    /// It is larger than the editor changes: its size in bytes.
    TooLarge(u64),
    /// It is not text: its size in bytes.
    Binary(u64),
}

/// A version of the file on disk the editor has not taken, because the user
/// has unsaved edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Newer {
    /// What the file holds now.
    pub(crate) content: FileContent,
    /// The task whose landing changed it, if one did.
    pub(crate) by: Option<String>,
}

/// Where a comparison of the user's text with the newer version stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Compare {
    /// Asked for.
    Loading,
    /// The diff, from the user's text to the newer version.
    Loaded(Vec<DiffLine>),
}

/// A file open in the editor.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OpenFile {
    /// Where its first read stands.
    pub(crate) load: Load,
    /// What the editor shows, as the user changed it.
    pub(crate) text: String,
    /// The file as it was last read or saved.
    pub(crate) saved: String,
    /// Why it is read-only, when it is.
    pub(crate) read_only: Option<ReadOnly>,
    /// The text of a save on its way.
    pub(crate) saving: Option<String>,
    /// When the last save finished, in egui's time.
    pub(crate) saved_at: Option<f64>,
    /// A newer version on disk, waiting for the user.
    pub(crate) newer: Option<Newer>,
    /// The task whose landing changed the file last, and when the editor
    /// took the change.
    pub(crate) updated_by: Option<(String, f64)>,
    /// Why the last save or reload was refused.
    pub(crate) refusal: Option<String>,
    /// The comparison the user asked for.
    pub(crate) compare: Option<Compare>,
}

impl OpenFile {
    /// A file being read.
    fn loading() -> Self {
        Self {
            load: Load::Loading,
            text: String::new(),
            saved: String::new(),
            read_only: None,
            saving: None,
            saved_at: None,
            newer: None,
            updated_by: None,
            refusal: None,
            compare: None,
        }
    }

    /// Whether the user changed it since it was last read or saved.
    pub(crate) fn dirty(&self) -> bool {
        self.read_only.is_none() && self.text != self.saved
    }

    /// Show `content`, as read or saved.
    fn take(&mut self, content: FileContent) {
        let (text, read_only) = match content {
            FileContent::Text(text) => (text, None),
            FileContent::TooLarge { size, head } => (head, Some(ReadOnly::TooLarge(size))),
            FileContent::Binary { size } => (String::new(), Some(ReadOnly::Binary(size))),
            FileContent::Missing => (String::new(), None),
        };
        self.text.clone_from(&text);
        self.saved = text;
        self.read_only = read_only;
        self.newer = None;
        self.compare = None;
    }
}

/// Every file open in the editor, by path.
#[derive(Debug, Default)]
pub(crate) struct Files {
    /// The files.
    pub(crate) open: BTreeMap<String, OpenFile>,
}

impl Files {
    /// The file at `path`, if it is open.
    pub(crate) fn get(&self, path: &str) -> Option<&OpenFile> {
        self.open.get(path)
    }

    /// The file at `path` to change, if it is open.
    pub(crate) fn get_mut(&mut self, path: &str) -> Option<&mut OpenFile> {
        self.open.get_mut(path)
    }

    /// The paths of the files with unsaved edits.
    pub(crate) fn unsaved(&self) -> Vec<String> {
        self.open
            .iter()
            .filter(|(_, file)| file.dirty())
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// OpenFile was sent: the file is being read.
    pub(crate) fn opening(&mut self, path: &str) {
        self.open.insert(path.to_owned(), OpenFile::loading());
    }

    /// CloseFile was sent: forget the file.
    pub(crate) fn closed(&mut self, path: &str) {
        self.open.remove(path);
    }

    /// SaveFile was sent with `text`.
    pub(crate) fn saving(&mut self, path: &str, text: &str) {
        if let Some(file) = self.open.get_mut(path) {
            file.saving = Some(text.to_owned());
            file.refusal = None;
        }
    }

    /// CompareFile was sent.
    pub(crate) fn comparing(&mut self, path: &str) {
        if let Some(file) = self.open.get_mut(path) {
            file.compare = Some(Compare::Loading);
        }
    }

    /// The file at `path` was read.
    pub(crate) fn opened(&mut self, path: &str, content: FileContent) {
        if let Some(file) = self.open.get_mut(path) {
            file.load = Load::Loaded;
            file.take(content);
        }
    }

    /// The file at `path` changed on disk, by the task `by` if one, seen at
    /// `now`: taken quietly when the user has no unsaved edits, held as the
    /// newer version when they do or when it was removed.
    pub(crate) fn changed(
        &mut self,
        path: &str,
        content: FileContent,
        by: Option<String>,
        now: f64,
    ) {
        let Some(file) = self.open.get_mut(path) else {
            return;
        };
        if content == FileContent::Text(file.text.clone()) {
            file.saved.clone_from(&file.text);
            file.newer = None;
            file.compare = None;
            return;
        }
        if file.dirty() || content == FileContent::Missing {
            file.newer = Some(Newer { content, by });
            return;
        }
        file.take(content);
        file.updated_by = by.map(|title| (title, now));
    }

    /// The file at `path` was saved as `text`, at `now`.
    pub(crate) fn saved(&mut self, path: &str, text: String, now: f64) {
        if let Some(file) = self.open.get_mut(path) {
            file.saved = text;
            file.saving = None;
            file.saved_at = Some(now);
            file.refusal = None;
        }
    }

    /// The comparison of the file at `path` arrived.
    pub(crate) fn compared(&mut self, path: &str, diff: &str) {
        if let Some(file) = self.open.get_mut(path) {
            file.compare = Some(Compare::Loaded(diff::parse(diff)));
        }
    }

    /// A command about the file at `path` was refused: its first read
    /// failed, or a save or reload, which waits no longer.
    pub(crate) fn refused(&mut self, path: &str, message: String) {
        let Some(file) = self.open.get_mut(path) else {
            return;
        };
        match file.load {
            Load::Loading => file.load = Load::Failed(message),
            _ => {
                file.refusal = Some(message);
                file.saving = None;
            }
        }
    }

    /// Keep the user's text over the newer version: the next save writes
    /// it over that version, or puts back a file that was removed.
    pub(crate) fn keep_mine(&mut self, path: &str) {
        let Some(file) = self.open.get_mut(path) else {
            return;
        };
        if let Some(newer) = file.newer.take() {
            file.saved = match newer.content {
                FileContent::Text(text) => text,
                _ => String::new(),
            };
        }
        file.compare = None;
        file.refusal = None;
    }

    /// Take the newer version over the user's text.
    pub(crate) fn use_newer(&mut self, path: &str, now: f64) {
        let Some(file) = self.open.get_mut(path) else {
            return;
        };
        if let Some(newer) = file.newer.take() {
            file.take(newer.content);
            file.updated_by = newer.by.map(|title| (title, now));
        }
        file.refusal = None;
    }

    /// Stop showing the comparison.
    pub(crate) fn end_compare(&mut self, path: &str) {
        if let Some(file) = self.open.get_mut(path) {
            file.compare = None;
        }
    }

    /// The worker stopped: nothing that waits on it will arrive.
    pub(crate) fn worker_stopped(&mut self, message: &str) {
        for file in self.open.values_mut() {
            match file.load {
                Load::Loading => file.load = Load::Failed(message.to_owned()),
                _ if file.saving.is_some() => {
                    file.saving = None;
                    file.refusal = Some(message.to_owned());
                }
                _ => {}
            }
            if file.compare == Some(Compare::Loading) {
                file.compare = None;
            }
        }
    }
}

#[cfg(test)]
mod tests;
