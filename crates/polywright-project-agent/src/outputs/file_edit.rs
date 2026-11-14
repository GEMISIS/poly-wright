//! The media editor's file, landed over itself ([`crate::media_edit`]).
//!
//! The editor's task changes one file in place, and its landing says
//! which ([`FileEdit`]). When its run succeeds, the first file it handed
//! back of the file's medium is the change. Its type is read as the file's
//! was (its bytes, then its name, then what the run said), and kept in the
//! file's own format ([`fit`]): a picture the model made in another format
//! is redrawn; a sound or video can't be, so one of another format lands
//! nothing (one format spelled two ways is one format,
//! [`polywright_core::capability::formats`]). A still picture of the same
//! shape comes back at the file's own pixel size; one of another shape
//! keeps its own, and the result says the size changed. A moving picture
//! is never cut to one frame: of the file's type it is kept as made, said;
//! of another it lands nothing.
//!
//! - **An item's part** then lands as any part does
//!   ([`super::handed_back`]): the change is taken as written at the
//!   part's own path, in the part's own type, so it replaces the part
//!   there, held to its slot's contract and checks, and the item's record
//!   is updated, the file in the place it had. An animated part's sheet or
//!   one frame's picture is held as that picture is ([`held`]). The result
//!   says it was changed only once its contract keeps it; a change it
//!   refuses says what came back instead ([`Said`]).
//! - **A loose file** is written over itself in the task's workspace,
//!   before the workspace's changes are read, so it lands with them and
//!   History can undo it.
//!
//! Only the file lands: anything else the run left in its copy of the
//! project (a model may write what it made beside the file it was given)
//! is put back as the project has it first. A run that hands back nothing
//! of the file's medium, an empty file, or the file unchanged did not do
//! its job: the task fails, saying so.

use leviath_core::mime::{MimeType, sha256_hex};
use polywright_backend::RunFile;
use polywright_core::capability::{self, medium};
use polywright_core::files;
use polywright_core::landing::{FileChange, Workspace};
use polywright_core::task::{FileEdit, RunOutput, TaskRecord, TaskResult, TaskStatus};

use crate::service::Service;

mod fit;
mod held;

pub(crate) use fit::{enlarged, fit};
pub(super) use held::{Held, held, place_of};

/// The change the media editor's run made of an item's part: the part's
/// path, the bytes that land there, and what the result says of it.
pub(super) type Edited = Option<(String, Vec<u8>, Said)>;

/// What the result says of the media editor's change of an item's part,
/// which is held to the part's contract only after the change is made to
/// fit its file: that it was changed, only once it is kept; what came
/// back, when it is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Said {
    /// "Changed {path} in place.", with what was done to fit it.
    kept: String,
    /// What the model gave back, when its size was not the file's.
    came: Option<String>,
}

impl Said {
    /// Say it: when the change was `kept`, as the first of the task's
    /// `lines`, which its summary says once it has succeeded; else what
    /// came back, on its `notes`, beside why it was refused.
    pub(super) fn say(&self, kept: bool, (lines, notes): (&mut Vec<String>, &mut Vec<String>)) {
        match kept {
            true => lines.insert(0, self.kept.clone()),
            false => notes.extend(self.came.clone()),
        }
    }
}

impl Service {
    /// Before `record`'s outputs land, for the media editor's task that
    /// succeeded (`status`): its change, made to fit its file ([`fit`]).
    /// A loose file is written over in the task's workspace, and
    /// `result`'s summary says how it was kept; for an item's part, the
    /// change's output is taken as that part's, written in place, and its
    /// bytes are what lands there, with what the result says once the
    /// part's contract has kept or refused it ([`Said`]). Why the task did
    /// not do its job, when it did not; nothing for any other task.
    pub(super) fn land_edit(
        &self,
        record: &TaskRecord,
        status: &TaskStatus,
        result: &mut TaskResult,
    ) -> Result<Edited, String> {
        let landing = record.landing.as_ref();
        let Some(edit) = landing.and_then(|landing| landing.edit.as_ref()) else {
            return Ok(None);
        };
        if *status != TaskStatus::Succeeded {
            return Ok(None);
        }
        let kind = medium(&edit.mime);
        let family = format!("{kind}/*");
        let mut made = result.outputs.iter();
        let Some(at) = made.position(|output| capability::matches(&family, &output.mime)) else {
            return Err(format!(
                "Nothing landed: the run handed back no {kind} file, so {} was not changed.",
                edit.path
            ));
        };
        let (Some(run), Some(workspace)) = (&record.run_id, self.lander.find(&record.id)) else {
            return Err(format!(
                "Nothing landed: PolyWright lost track of the task's run, so {} was not changed.",
                edit.path
            ));
        };
        self.keep_only(&workspace, &edit.path);
        let output = &result.outputs[at];
        let (bytes, said) = self.edit_made((run, &workspace), edit, output)?;
        // An item's part lands as any part does, on its own path, and is
        // said to be changed only once its contract keeps it.
        if landing.is_some_and(|landing| landing.items.is_some()) {
            let output = &mut result.outputs[at];
            output.path.clone_from(&edit.path);
            output.mime.clone_from(&edit.mime);
            return Ok(Some((edit.path.clone(), bytes, said)));
        }
        let summary = result.summary.trim();
        result.summary = match summary.is_empty() {
            true => said.kept,
            false => format!("{summary}\n\n{}", said.kept),
        };
        files::write_atomic(&workspace.dir.join(&edit.path), &bytes)
            .map_err(|error| format!("PolyWright couldn't write {}: {error}", edit.path))?;
        Ok(None)
    }

    /// Put back in `workspace` everything its run changed but `path`, as
    /// the project has it: what it added goes, what it changed or removed
    /// comes back. A file that can't be put back stays, and lands.
    fn keep_only(&self, workspace: &Workspace, path: &str) {
        let changes = self.lander.changes(workspace).unwrap_or_default();
        for change in changes {
            let (FileChange::Added(other)
            | FileChange::Modified(other)
            | FileChange::Deleted(other)) = &change;
            if other == path {
                continue;
            }
            let copy = workspace.dir.join(other);
            match change {
                FileChange::Added(_) => {
                    let _ = std::fs::remove_file(copy);
                }
                FileChange::Modified(_) | FileChange::Deleted(_) => {
                    let _ = copy.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::copy(self.project.root.join(other), copy);
                }
            }
        }
    }

    /// Fetch `output`, the change `run` made of `edit`'s file, and make it
    /// fit the file as `workspace` holds it ([`fit`]): the bytes to land,
    /// and what the result says of them; or why nothing lands.
    fn edit_made(
        &self,
        (run, workspace): (&str, &Workspace),
        edit: &FileEdit,
        output: &RunOutput,
    ) -> Result<(Vec<u8>, Said), String> {
        let path = edit.path.as_str();
        let file = match (&output.sha256, output.part) {
            (Some(sha256), true) => RunFile::Blob(sha256.clone()),
            _ => RunFile::Artifact(output.name.clone()),
        };
        let fetched = self.backend.run_file(run.to_owned(), file);
        let fetched = self.runtime.block_on(fetched).map_err(|error| {
            format!("Nothing landed: PolyWright couldn't fetch the changed {path}: {error}")
        })?;
        let before = std::fs::read(workspace.dir.join(path))
            .map_err(|error| format!("Nothing landed: PolyWright couldn't read {path}: {error}"))?;
        // The enlarged copy it was handed, handed back as it was, is the
        // file unchanged too.
        let handed_back = || edit.handed.as_deref() == Some(sha256_hex(&fetched).as_str());
        if fetched.is_empty() || fetched == before || handed_back() {
            return Err(format!(
                "Nothing landed: the model handed {path} back empty or unchanged."
            ));
        }
        let to = MimeType::parse(&edit.mime)
            .map_err(|error| format!("Nothing landed: {path}'s type doesn't read: {error}"))?;
        let made = self.answer_type(&fetched, output, &to);
        let (bytes, notes) = fit(path, (&fetched, &made), (&before, &to))?;
        let mut kept = format!("Changed {path} in place.");
        for note in notes {
            kept.push(' ');
            kept.push_str(&note);
        }
        let sizes = fit::dimensions(&fetched).zip(fit::dimensions(&before));
        let came = sizes.filter(|(now, was)| now != was).map(|(now, was)| {
            format!(
                "The change came back {}x{}, and {path} is {}x{}.",
                now.0, now.1, was.0, was.1
            )
        });
        Ok((bytes, Said { kept, came }))
    }

    /// The type of `bytes`, the change `output` stands for, read as the
    /// file's own was: its bytes, then the name the run gave it, then the
    /// type it said; the file's type `to` when none of them reads.
    fn answer_type(&self, bytes: &[u8], output: &RunOutput, to: &MimeType) -> MimeType {
        let registry = self.edit_registry();
        let named = [&output.name, &output.path];
        let by_name = || named.iter().find_map(|name| registry.from_name(name));
        let said = || MimeType::parse(&output.mime).ok();
        let read = registry.sniff(bytes).or_else(by_name).or_else(said);
        read.unwrap_or_else(|| to.clone())
    }
}

#[cfg(test)]
mod tests;
