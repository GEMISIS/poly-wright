//! A part's still pieces, landed ([`crate::pieces`]).
//!
//! The run hands its pictures back in the staging folder of its copy
//! ([`STAGING`]), read straight from the folder (whatever the project's
//! ignore rules say), `<n>.png` for piece `n`. Only the pieces the job
//! planned are taken. Each is cut to the part's picture rules (a tile's
//! size, a transparent background) and written at its file, replacing the
//! file the item had there; the item's files of the part are then kept in
//! the pieces' order, so piece `n` is the part's `n`th file, which the
//! item's names for its pieces ([`TILE_NAMES`]) follow. A planned piece
//! that wasn't drawn is said, and the task is short, never taken as done.
//! The staging folder is removed, so only the part's files land; a task
//! that didn't succeed has it removed too ([`clear`]).
//!
//! [`TILE_NAMES`]: polywright_core::kind::pieces::TILE_NAMES

use std::path::Path;

use leviath_core::mime::MimeType;
use panel_spec::path::ProjectPath;
use polywright_core::item::{ItemRecord, PartRef};
use polywright_core::kind::pieces::{PiecesJob, STAGING};

use super::{Landing, STILL_FORMATS, made_to_fit, record, redraw};
use polywright_core::files;

/// Remove the staging folder of the copy at `dir` (gone already is as
/// good as removed).
pub(super) fn clear(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.join(STAGING));
}

/// The type a piece kept at `path` is: JPEG for a `.jpg`, else PNG.
fn kept_as(path: &str) -> MimeType {
    let mime = match path.ends_with(".jpg") {
        true => STILL_FORMATS[1],
        false => STILL_FORMATS[0],
    };
    MimeType::parse(mime).expect("a still format is a mime type")
}

/// What landing a job's pieces kept.
#[derive(Debug)]
pub(crate) struct Landed {
    /// What they were kept as, in a line.
    pub(crate) line: String,
    /// How many pieces landed.
    pub(crate) placed: usize,
}

impl crate::service::Service {
    /// Land the pieces `landing`'s run staged for `job` on the item they
    /// are for, its target; what was kept, or `None` (with a note on
    /// `notes`) when nothing was.
    pub(super) fn land_pieces(
        &self,
        landing: &Landing<'_>,
        job: &PiecesJob,
        notes: &mut Vec<String>,
    ) -> Option<Landed> {
        let dir = &landing.workspace.dir;
        let drawn = drawn(dir, job, notes);
        clear(dir);
        let Some(key) = landing.plan.target.clone() else {
            notes.push("The pieces have no item to land on.".to_owned());
            return None;
        };
        let spec = landing
            .catalog
            .slot(job.kind.as_str(), &job.slot)
            .and_then(|slot| slot.image.clone());
        let mut item = match landing.load(&key) {
            Ok(found) => found.unwrap_or_else(|| ItemRecord::new(key.kind.clone(), key.id.clone())),
            Err(error) => {
                notes.push(format!("PolyWright couldn't read {key}: {error}"));
                return None;
            }
        };
        let mut placed = Vec::new();
        for (n, bytes) in drawn {
            let Some(piece) = job.piece(n) else { continue };
            let called = PiecesJob::called(piece);
            let to = kept_as(&piece.path);
            let fitted = match &spec {
                Some(spec) => made_to_fit(&bytes, spec, &to),
                None => redraw(&bytes, &to),
            };
            let written = fitted.and_then(|bytes| {
                let path = ProjectPath::new(&piece.path)?;
                files::write_atomic(&dir.join(&piece.path), &bytes)
                    .map_err(|error| format!("PolyWright couldn't write {path}: {error}"))?;
                Ok(PartRef::detect(&job.slot, path, bytes, &landing.registry))
            });
            match written {
                Ok(part) => {
                    item.parts.retain(|kept| kept.path != part.path);
                    item.parts.push(part);
                    placed.push(called);
                }
                Err(problem) => notes.push(format!("{called} wasn't kept: {problem}")),
            }
        }
        if placed.is_empty() {
            notes.push(format!(
                "The run handed back none of the pieces of {key}'s {} (none in {STAGING}).",
                job.slot
            ));
            return None;
        }
        in_order(&mut item, job);
        let planned = job.pieces.len();
        let missing: Vec<String> = job
            .pieces
            .iter()
            .filter(|piece| !placed.contains(&PiecesJob::called(piece)))
            .map(PiecesJob::called)
            .collect();
        let short = match missing.is_empty() {
            true => String::new(),
            false => {
                let note = format!(
                    "Short: {} of the {planned} pieces asked for {key}'s {} were made; {} \
                     {} missing. Ask for the rest again with missing.",
                    placed.len(),
                    job.slot,
                    missing.join(", "),
                    if missing.len() == 1 { "is" } else { "are" },
                );
                notes.push(note.clone());
                format!(" {note}")
            }
        };
        let count = placed.len();
        record(landing, key.clone(), item, notes).then(|| Landed {
            line: format!(
                "Kept as {key}: {count} of the {planned} pieces planned ({}).{short}",
                placed.join(", ")
            ),
            placed: count,
        })
    }
}

/// The pictures staged in the copy at `dir` that `job` planned, by piece,
/// in order; what else is there, or can't be read, is said on `notes`.
fn drawn(dir: &Path, job: &PiecesJob, notes: &mut Vec<String>) -> Vec<(u32, Vec<u8>)> {
    let folder = dir.join(STAGING);
    let entries = std::fs::read_dir(&folder).into_iter().flatten().flatten();
    let mut found: Vec<(u32, Vec<u8>)> = Vec::new();
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{STAGING}/{name}");
        let Some(n) = PiecesJob::unstage(&path).filter(|n| job.piece(*n).is_some()) else {
            notes.push(format!(
                "{path} was left out: this task drew no such piece."
            ));
            continue;
        };
        match std::fs::read(entry.path()) {
            Ok(bytes) => found.push((n, bytes)),
            Err(error) => notes.push(format!("{path} wasn't kept: {error}")),
        }
    }
    found.sort_by_key(|(n, _)| *n);
    found
}

/// `item`'s files of `job`'s part in the pieces' order, each other file
/// after them as it was, and its other parts where they were.
fn in_order(item: &mut ItemRecord, job: &PiecesJob) {
    let place = |part: &PartRef| {
        let at = job.files.iter().position(|file| file == part.path.as_str());
        at.unwrap_or(job.files.len())
    };
    let (mut own, other): (Vec<PartRef>, Vec<PartRef>) = std::mem::take(&mut item.parts)
        .into_iter()
        .partition(|part| part.slot == job.slot);
    own.sort_by_key(|part| place(part));
    item.parts = other;
    item.parts.extend(own);
}

#[cfg(test)]
mod tests;
