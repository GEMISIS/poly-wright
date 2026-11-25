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
//! A cell of at most [`SMALL_TILE`] pixels is cut as pixel art whatever the
//! spec says, and a pixel-art sheet is given one palette across its tiles
//! ([`tiles::one_palette`]). The set is then measured as it is kept
//! ([`tiles::check`]): a tile drawn now that is nearly empty, mostly half
//! see-through, one flat color, or that does not meet the tile it is named
//! beside is a finding, so the part's agent is sent to draw that tile
//! again, and no other, into the sheet ([`crate::mend`]).
//!
//! The staging folder is removed, so only the part's files land; a task
//! that didn't succeed has it removed too ([`clear`]).

use std::path::Path;

use leviath_core::mime::MimeType;
use panel_spec::path::ProjectPath;
use polywright_core::item::{ItemKey, ItemRecord, PartRef};
use polywright_core::kind::ImageSpec;
use polywright_core::kind::pieces::{Piece, PieceShape, PiecesJob, SMALL_TILE, STAGING, Sheet};

use super::{
    Landing, STILL_FORMATS, cutout, draw, piece_fitted, piece_to_fit, pixels, record, redraw, tiles,
};
use crate::mend::{Checked, Finding, Repair};
use crate::sheet_look::{self, Cell};
use panel_spec::contract;
use panel_spec::contract::tile_sheet::SheetSpec;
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
            // A cell this small is pixel art, said or not.
            pixel_art: spec.is_some_and(|spec| spec.pixel_art) || width.max(height) <= SMALL_TILE,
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

    /// The tiles `spec` names, as the sheet holds them now.
    fn tiles<'a>(&self, spec: &'a SheetSpec) -> Vec<tiles::Tile<'a>> {
        let (width, height) = self.sheet.tile;
        spec.tiles
            .iter()
            .zip(1..)
            .map(|(tile, n)| {
                let (left, top) = self.sheet.cell(n);
                let cell = image::imageops::crop_imm(&self.pixels, left, top, width, height);
                tiles::Tile {
                    n,
                    name: &tile.name,
                    shape: tile.shape,
                    look: &tile.look,
                    pixels: cell.to_image(),
                }
            })
            .collect()
    }

    /// The sheet as a PNG.
    fn encoded(self) -> Result<Vec<u8>, String> {
        let png = MimeType::parse(STILL_FORMATS[0]).expect("a still format is a mime type");
        draw(image::DynamicImage::ImageRgba8(self.pixels), &png)
    }
}

/// `tile` as its set's review is shown it: under the pointer a finding
/// about it has, said as its set names it and, when it does, describes it.
fn shown(tile: &tiles::Tile<'_>) -> Cell {
    let (n, name) = (tile.n, tile.name);
    Cell {
        pointer: pixels::tile_pointer(n),
        label: match tile.look.trim() {
            "" => format!("tile {n} ({name})"),
            look => format!("tile {n} ({name}): {look}"),
        },
        picture: tile.pixels.clone(),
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
        checked: &mut Checked,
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
        let (kind, fields) = (job.kind.as_str(), &item.fields);
        let named = landing.catalog.sheet_spec(kind, &job.slot, fields).ok();
        let mut cells: Vec<tiles::Tile<'_>> = Vec::new();
        let mut measured = Vec::new();
        if let Some(mut packing) = packing.filter(|_| !placed.is_empty()) {
            // A pixel-art set keeps one palette across its tiles, and is
            // measured as it is kept.
            if packing.spec.pixel_art {
                let most = tiles::colors_for(job.count as usize);
                tiles::one_palette(&mut packing.pixels, most);
            }
            let named = named.as_ref();
            cells = named.map_or_else(Vec::new, |(spec, _)| packing.tiles(spec));
            measured = tiles::check(&cells);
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
        // Of a sheet's tiles, those drawn now that were found wrong, and
        // those a repair was sent to draw again and didn't.
        let now: Vec<String> = placed
            .iter()
            .map(|piece| pixels::tile_pointer(piece.n))
            .collect();
        measured.retain(|error| now.contains(&error.pointer));
        let ledger = self.repairs().get(&key, &job.slot);
        let ledger = ledger.filter(|_| landing.plan.repairing.is_some());
        let last = ledger.as_ref().map(Repair::last_diffs).unwrap_or_default();
        measured.extend(pixels::carried(&last, &|pointer| {
            now.iter().any(|drawn| drawn == pointer)
        }));
        // Measuring found something wrong, or this is the repair of what a
        // review found: the whole set is reviewed by eye, and what the
        // review finds is found too ([`crate::sheet_look`]).
        let look = !measured.is_empty() || ledger.as_ref().is_some_and(sheet_look::owed);
        if look && !cells.is_empty() {
            let columns = job.sheet.map_or(1, |sheet| sheet.columns().max(1));
            let shown: Vec<Cell> = cells.iter().map(shown).collect();
            let rows: Vec<Vec<Cell>> = shown
                .chunks(columns as usize)
                .map(<[Cell]>::to_vec)
                .collect();
            let what = format!(
                "The tiles of {key}'s {}, a tile set: every tile is one piece of one set, drawn \
                 in one look, and each is said below as its set names and describes it.",
                job.slot
            );
            let asked = (what.as_str(), landing.plan.prompt.as_str());
            match self.review_sheet(&landing.record.id, &rows, asked) {
                Ok(found) => measured.extend(found),
                Err(why) => notes.push(format!(
                    "{key}'s {} weren't reviewed by eye: {why}.",
                    job.slot
                )),
            }
        }
        let found = match (job.sheet.is_some(), measured.len()) {
            (false, _) => String::new(),
            (true, 0) => {
                checked.sound.push((key.clone(), job.slot.clone()));
                String::new()
            }
            (true, wrong) => {
                let said = crate::data_parts::said(&format!("{key}'s {}", job.slot), &measured);
                notes.push(format!(
                    "{key}'s {} doesn't hold to its contract yet:\n{said}",
                    job.slot
                ));
                let sheet = item.parts.iter().find(|part| part.slot == job.slot);
                checked.findings.push(Finding {
                    item: key.clone(),
                    slot: job.slot.clone(),
                    errors: std::mem::take(&mut measured),
                    file: None,
                    sha256: sheet.map(|part| part.blob.sha256.clone()),
                });
                format!(
                    " {wrong} of its tiles were found wrong, and are sent back to be drawn again."
                )
            }
        };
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
                "Kept as {key}: {count} of the {planned} pieces planned ({}).{short}{found}",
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
