//! A part made in segments and joined, landed (the long blocks' runs:
//! [`crate::run`]).
//!
//! The join writes the part's one file in the run's copy, in [`JOINED`],
//! under the item it is for and named for its part
//! (`.pw-joined/level/one/music.wav`).
//! Each lands on that item's part, read straight from the copy rather than
//! fetched from the run ([`staged`]): held to the part's contract, moved to
//! where the kind keeps the part, the item recorded
//! ([`Service::land_joined`]). The segments never land: they are the run's
//! own, in a region of their own that no landing reads. The folder is
//! removed however landing ends ([`Cleared`]).

use std::path::Path;

use leviath_core::mime::MimeType;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::task::RunOutput;

use super::{Landing, record};
use crate::mend::Checked;
use crate::service::Service;

/// Where, in a run's copy, a joined part is written, under its item and
/// named for its slot (`.pw-joined/level/one/music.wav`): never a project
/// file of its own, since landing moves it to where its kind keeps the
/// part.
pub(crate) const JOINED: &str = ".pw-joined";

/// The type a joined file named `name` is: a WAV, a QuickTime movie, else
/// an MPEG-4 clip, as the join writes them.
fn mime_of(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("wav") => "audio/wav",
        Some("mov") => "video/quicktime",
        _ => "video/mp4",
    }
}

/// The names of the entries of the folder `dir`, in order; none when it
/// can't be read.
fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Each joined file in the copy at `dir`, with the item it is for, as a
/// file the run handed back; a folder that names no item is passed over.
pub(super) fn outputs(dir: &Path) -> Vec<(ItemKey, RunOutput)> {
    let root = dir.join(JOINED);
    let mut found = Vec::new();
    for kind in names(&root) {
        for id in names(&root.join(&kind)) {
            let Ok(key) = ItemKey::parse(&format!("{kind}/{id}")) else {
                continue;
            };
            for name in names(&root.join(&kind).join(&id)) {
                let output = RunOutput {
                    path: format!("{JOINED}/{kind}/{id}/{name}"),
                    mime: mime_of(&name).to_owned(),
                    name,
                    sha256: None,
                    size: None,
                    part: false,
                };
                found.push((key.clone(), output));
            }
        }
    }
    found
}

/// The bytes of `output` read from the copy at `dir`, when it is a joined
/// file; `None` for a file to fetch from the run.
pub(super) fn staged(dir: &Path, output: &RunOutput) -> Option<Result<Vec<u8>, String>> {
    let joined = output.path.starts_with(&format!("{JOINED}/"));
    joined.then(|| {
        std::fs::read(dir.join(&output.path))
            .map_err(|error| format!("PolyWright couldn't read the joined file: {error}"))
    })
}

/// Remove the joined files' folder from the copy at `dir` (gone already is
/// as good as removed).
pub(super) fn clear(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.join(JOINED));
}

/// The joined files' folder of a copy, removed when this is dropped: on
/// every way landing ends.
pub(super) struct Cleared<'a>(pub(super) &'a Path);

impl Drop for Cleared<'_> {
    fn drop(&mut self) {
        clear(self.0);
    }
}

impl Service {
    /// Land each joined file in `landing`'s copy on the item and part it
    /// was joined for: a line for each item kept, and how many landed. Why
    /// one wasn't kept is a note on `notes`; each part held to its
    /// contract is in `checked`.
    pub(super) fn land_joined(
        &self,
        landing: &Landing<'_>,
        (notes, checked): (&mut Vec<String>, &mut Checked),
    ) -> (Vec<String>, usize) {
        let mut lines = Vec::new();
        let mut landed = 0;
        for (key, output) in outputs(&landing.workspace.dir) {
            let slot = output.name.rsplit_once('.').map_or("", |(stem, _)| stem);
            let mime = MimeType::parse(&output.mime).expect("a joined file's type parses");
            let kept = landing
                .catalog
                .slot(key.kind.as_str(), slot)
                .ok_or_else(|| format!("{} has no part {slot:?}", key.kind))
                .and_then(|_| {
                    self.land_output(landing, &output, (&key, slot, None, false), mime, checked)
                        .map(super::handed_back::Landed::into_part)
                        .map_err(super::handed_back::Unkept::said)
                });
            let part = match kept {
                Ok(part) => part,
                Err(problem) => {
                    notes.push(format!("{key}'s joined {slot} wasn't kept: {problem}"));
                    continue;
                }
            };
            let found = landing.load(&key).ok().flatten();
            let mut item =
                found.unwrap_or_else(|| ItemRecord::new(key.kind.clone(), key.id.clone()));
            item.parts.retain(|held| held.slot != slot);
            item.parts.push(part);
            landed += 1;
            let line = format!("Kept as {key}: its {slot}, joined from segments.");
            lines.extend(record(landing, key, item, notes).then_some(line));
        }
        (lines, landed)
    }
}

#[cfg(test)]
mod tests;
