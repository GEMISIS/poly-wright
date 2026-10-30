//! A part's still pieces, landed ([`crate::pieces`]).
//!
//! The run hands its pictures back in the staging folder of its copy
//! ([`STAGING`]), read straight from the folder (whatever the project's
//! ignore rules say), `<n>.png` for piece `n`. Only the pieces the job
//! planned are taken. Each is cut to the part's picture rules, from the
//! item's spec (a tile's size, a transparent background), and written at
//! its file, replacing the file the item had there; the item's files of
//! the part are then kept in the pieces' order, so piece `n` is the part's
//! `n`th file. A planned piece that wasn't drawn is said, and the task is
//! short, never taken as done; so is one drawn as a sheet of several
//! pictures ([`cutout::sheet`]), which is never kept (a fill, a surface
//! edge to edge, is never taken for one: its pattern is its own).
//!
//! **A sheet.** A `tile_sheet@1` job ([`Sheet`]) packs its pieces into the
//! sheet instead: each is cut to its cell as its spec's shape says (a fill
//! edge to edge, a subject cut out) and put in its cell, over the sheet the
//! item has when it is that size, else a clear one; the sheet is written
//! once, at the part's file, exactly the spec's grid. The tiles' names are
//! the spec's, which named the pieces, so nothing is learnt from the run.
//!
//! The staging folder is removed, so only the part's files land; a task
//! that didn't succeed has it removed too ([`clear`]).

use std::path::Path;

use leviath_core::mime::MimeType;
use panel_spec::path::ProjectPath;
use polywright_core::item::{ItemKey, ItemRecord, PartRef};
use polywright_core::kind::ImageSpec;
use polywright_core::kind::pieces::{Piece, PieceShape, PiecesJob, STAGING, Sheet};

use super::{Landing, STILL_FORMATS, cutout, draw, piece_fitted, piece_to_fit, record, redraw};
use panel_spec::contract;
use polywright_core::files;
use polywright_core::kind::contracts::files::check_pieces;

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

/// The sheet a job's pieces are packed into, as it is filled.
struct Packing {
    /// Its cells.
    sheet: Sheet,
    /// Its file.
    path: String,
    /// The rules a piece is cut to: the part's, at the size of a cell.
    spec: ImageSpec,
    /// Its pixels so far.
    pixels: image::RgbaImage,
}

impl Packing {
    /// The sheet `sheet` at `path` in the copy at `dir`, of a part whose
    /// pictures follow `spec`: the picture there when it is the sheet's
    /// size, else a clear one.
    fn start(dir: &Path, path: &str, sheet: Sheet, spec: Option<&ImageSpec>) -> Self {
        let (width, height) = sheet.size;
        let there = std::fs::read(dir.join(path)).ok();
        let pixels = there
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
            .map(|picture| picture.to_rgba8())
            .filter(|pixels| pixels.dimensions() == sheet.size)
            .unwrap_or_else(|| image::RgbaImage::new(width, height));
        let (width, height) = sheet.tile;
        let spec = ImageSpec {
            width,
            height,
            alpha: spec.is_some_and(|spec| spec.alpha),
            pixel_art: spec.is_some_and(|spec| spec.pixel_art),
        };
        Self {
            sheet,
            path: path.to_owned(),
            spec,
            pixels,
        }
    }

    /// Put piece `n`, the picture `bytes` (`shape`, what its plan says it
    /// is) cut to its cell, in its cell.
    fn put(&mut self, n: u32, bytes: &[u8], shape: Option<PieceShape>) -> Result<(), String> {
        let piece = piece_fitted(bytes, &self.spec, (shape, &kept_as(&self.path)))?;
        let (left, top) = self.sheet.cell(n);
        image::imageops::replace(
            &mut self.pixels,
            &piece.to_rgba8(),
            i64::from(left),
            i64::from(top),
        );
        Ok(())
    }

    /// The sheet as a PNG.
    fn encoded(self) -> Result<Vec<u8>, String> {
        let png = MimeType::parse(STILL_FORMATS[0]).expect("a still format is a mime type");
        draw(image::DynamicImage::ImageRgba8(self.pixels), &png)
    }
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
    /// Land the pieces `landing`'s run staged for `job` on the item `key`
    /// they are for, its target; what was kept, or `None` (with a note on
    /// `notes`) when nothing was.
    pub(super) fn land_pieces(
        &self,
        landing: &Landing<'_>,
        (job, key): (&PiecesJob, &ItemKey),
        notes: &mut Vec<String>,
    ) -> Option<Landed> {
        let dir = &landing.workspace.dir;
        let drawn = drawn(dir, job, notes);
        clear(dir);
        let key = key.clone();
        let mut item = match landing.load(&key) {
            Ok(found) => found.unwrap_or_else(|| ItemRecord::new(key.kind.clone(), key.id.clone())),
            Err(error) => {
                notes.push(format!("PolyWright couldn't read {key}: {error}"));
                return None;
            }
        };
        let spec = landing
            .catalog
            .part_spec(job.kind.as_str(), &job.slot, &item.fields)
            .and_then(Result::ok)
            .and_then(|spec| spec.picture_rules());
        let mut packing = job
            .sheet
            .zip(job.files.first())
            .map(|(sheet, path)| Packing::start(dir, path, sheet, spec.as_ref()));
        let mut placed: Vec<&Piece> = Vec::new();
        for (piece, bytes) in drawn {
            let called = PiecesJob::called(piece);
            let shape = piece.shape;
            // A fill is a surface edge to edge: its pattern (live run 10's
            // dirt, pebbles strewn in rows) is never a sheet of pictures.
            let several = (shape != Some(PieceShape::Fill))
                .then(|| image::load_from_memory(&bytes).ok())
                .flatten()
                .and_then(|picture| cutout::sheet(&picture));
            if let Some(count) = several {
                notes.push(format!(
                    "{called} wasn't kept: it was drawn as a sheet of {count} pictures, not one \
                     piece. Ask for it again with missing."
                ));
                continue;
            }
            let to = kept_as(&piece.path);
            let written = match &mut packing {
                Some(packing) => packing.put(piece.n, &bytes, shape),
                None => {
                    let fitted = match &spec {
                        Some(spec) => piece_to_fit(&bytes, spec, (shape, &to)),
                        None => redraw(&bytes, &to),
                    };
                    fitted.and_then(|bytes| {
                        let part = write_part(landing, &job.slot, &piece.path, bytes)?;
                        item.parts.retain(|kept| kept.path != part.path);
                        item.parts.push(part);
                        Ok(())
                    })
                }
            };
            match written {
                Ok(()) => placed.push(piece),
                Err(problem) => notes.push(format!("{called} wasn't kept: {problem}")),
            }
        }
        if let Some(packing) = packing.filter(|_| !placed.is_empty()) {
            let path = packing.path.clone();
            let written = packing
                .encoded()
                .and_then(|bytes| write_part(landing, &job.slot, &path, bytes));
            match written {
                Ok(part) => {
                    item.parts.retain(|kept| kept.slot != job.slot);
                    item.parts.push(part);
                }
                Err(problem) => {
                    notes.push(format!("{key}'s {} sheet wasn't kept: {problem}", job.slot));
                    return None;
                }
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
        // The set holds to the pieces its spec names, as every other path
        // checks it ([`files::check_pieces`]): a piece still missing is
        // said as the contract says it.
        if let Some(Err(errors)) = check_pieces(&landing.catalog, &item, &job.slot, &[]) {
            notes.push(format!(
                "{key}'s {} isn't the whole set yet:\n{}",
                job.slot,
                contract::lines(&errors)
            ));
        }
        let planned = job.pieces.len();
        let missing: Vec<String> = job
            .pieces
            .iter()
            .filter(|piece| !placed.contains(piece))
            .map(PiecesJob::called)
            .collect();
        let placed: Vec<String> = placed.into_iter().map(PiecesJob::called).collect();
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

/// Write `bytes` at `path` in `landing`'s copy, as a file of its part
/// `slot`.
fn write_part(
    landing: &Landing<'_>,
    slot: &str,
    path: &str,
    bytes: Vec<u8>,
) -> Result<PartRef, String> {
    let at = ProjectPath::new(path)?;
    files::write_atomic(&landing.workspace.dir.join(path), &bytes)
        .map_err(|error| format!("PolyWright couldn't write {at}: {error}"))?;
    Ok(PartRef::detect(slot, at, bytes, &landing.registry))
}

/// The pictures staged in the copy at `dir` that `job` planned, by piece,
/// in order; what else is there, or can't be read, is said on `notes`.
fn drawn<'a>(dir: &Path, job: &'a PiecesJob, notes: &mut Vec<String>) -> Vec<(&'a Piece, Vec<u8>)> {
    let folder = dir.join(STAGING);
    let entries = std::fs::read_dir(&folder).into_iter().flatten().flatten();
    let mut found: Vec<(&Piece, Vec<u8>)> = Vec::new();
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{STAGING}/{name}");
        let Some(piece) = PiecesJob::unstage(&path).and_then(|n| job.piece(n)) else {
            notes.push(format!(
                "{path} was left out: this task drew no such piece."
            ));
            continue;
        };
        match std::fs::read(entry.path()) {
            Ok(bytes) => found.push((piece, bytes)),
            Err(error) => notes.push(format!("{path} wasn't kept: {error}")),
        }
    }
    found.sort_by_key(|(piece, _)| piece.n);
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
