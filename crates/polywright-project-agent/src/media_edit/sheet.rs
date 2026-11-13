//! A picture of an item's part that is laid out by its spec: what the
//! media editor's model is told of it, and which such pictures it never
//! changes in place.
//!
//! - **An animated part's sheet** is changed as the one picture it is. Its
//!   model is told the frames' size and layout, and that every frame stays
//!   where it is, so the item's record of its frames still reads the sheet
//!   after the change ([`rule`]). A sheet that is not the sheet its spec
//!   asks for is not changed: every change of it would be refused when it
//!   lands, so it has to be made again first, by the agent that makes it.
//! - **One frame's own picture** (its key pose, a frame's file) is changed
//!   at the frame's size, as its model is told.
//! - **A tile sheet** is packed by PolyWright from its tiles, each drawn
//!   alone ([`crate::outputs::packed`]): it is never changed as a whole.
//!
//! Landing holds what comes back as [`crate::outputs`] says.

use std::collections::BTreeSet;
use std::path::Path;

use panel_spec::contract::{ContractError, lines};
use polywright_core::conversation::FilePart;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::files::{Frame, Index, load_index};
use polywright_core::kind::contracts::files::{check_file, unlinked};

use super::EditFile;
use crate::service::Service;

/// Which picture of an animated part a file is.
enum Piece {
    /// Its sheet, laid out by the index.
    Sheet(Index),
    /// One frame's own picture, of the frame's size.
    Frame((u32, u32)),
}

impl Service {
    /// The item `part` names, and the project's kinds; `None` when either
    /// can't be read.
    fn owner(&self, part: &FilePart) -> Option<(ItemRecord, KindCatalog)> {
        let key = ItemKey::parse(&part.item).ok();
        let record = key.and_then(|key| self.item(&key).ok().flatten())?;
        let (catalog, _) = self.kinds().ok()?;
        Some((record, catalog))
    }

    /// Which picture of `record`'s animated `slot` the file at `path` is:
    /// the sheet its index names, else one frame's own picture; `None` for
    /// a part that is no animation.
    fn piece(
        &self,
        (record, catalog): (&ItemRecord, &KindCatalog),
        slot: &str,
        path: &str,
    ) -> Option<Piece> {
        let spec = catalog.part_spec(record.kind.as_str(), slot, &record.fields);
        let spec = spec.and_then(Result::ok);
        let animation = spec.and_then(|spec| spec.animation())?;
        let index = load_index(&self.project.root, record, slot).filter(|(at, index)| {
            let named = index.sheet.as_deref();
            named.is_some_and(|sheet| {
                Path::new(at.as_str()).with_file_name(sheet) == Path::new(path)
            })
        });
        match index {
            Some((_, index)) => Some(Piece::Sheet(index)),
            None => animation.frame_dimensions().map(Piece::Frame),
        }
    }

    /// What the media editor's model must keep when `file` is a picture of
    /// an item's animated part: for its sheet, the frames and their layout
    /// ([`rule`]); for one frame's own picture, the frame's size. `None`
    /// for any other file, or one whose item or kinds can't be read.
    pub(crate) fn sheet_rule(&self, file: &EditFile) -> Option<String> {
        let part = file.part.as_ref()?;
        let (record, catalog) = self.owner(part)?;
        match self.piece((&record, &catalog), &part.slot, &file.path)? {
            Piece::Sheet(index) => {
                let full = self.project.root.join(&file.path);
                rule(&index, image::image_dimensions(full).ok())
            }
            Piece::Frame((width, height)) => Some(format!(
                "The picture is one frame of an animation, {width}x{height} pixels: keep that \
                 size, and change only what is asked."
            )),
        }
    }

    /// Why the file at `path`, of the type `mime`, `part`, is never changed
    /// in place, said before any model runs: a tile sheet
    /// ([`crate::outputs::packed`]); or an animated part's sheet that is
    /// not the sheet its spec asks for, which has to be made again first.
    /// `None` for any other file.
    pub(crate) fn part_refusal(
        &self,
        path: &str,
        mime: &str,
        part: Option<&FilePart>,
    ) -> Option<String> {
        let part = part?;
        let (record, catalog) = self.owner(part)?;
        let FilePart { item, slot } = part;
        let found = catalog.slot(record.kind.as_str(), slot);
        if found.is_some_and(crate::outputs::packed) {
            return Some(format!(
                "{path} is the `{slot}` part of `{item}`, a tile sheet PolyWright packs from its \
                 tiles, each drawn alone, so it is never changed as a whole: a tile is changed, \
                 or made again, by the agent that makes them, with `target` and `slot`."
            ));
        }
        let Piece::Sheet(_) = self.piece((&record, &catalog), slot, path)? else {
            return None;
        };
        let bytes = std::fs::read(self.project.root.join(path)).ok()?;
        match check_file(&catalog, &record, slot, (&bytes, mime), None, &unlinked) {
            Some(Err(errors)) => Some(unlike(path, part, &errors)),
            _ => None,
        }
    }
}

/// Why `path`, the sheet of `part`, isn't changed in place: it breaks its
/// spec with `errors`, so it has to be made again first.
fn unlike(path: &str, FilePart { item, slot }: &FilePart, errors: &[ContractError]) -> String {
    format!(
        "{path} is the sheet of `{item}`'s `{slot}`, and it isn't the sheet that part asks for \
         ({}), so it can't be changed in place: it has to be made again first, by the agent that \
         makes it.",
        lines(errors).replace('\n', "; ")
    )
}

/// The sheet cells among `frames`, by their top left.
fn cells(frames: &[Frame]) -> impl Iterator<Item = (u32, u32)> + '_ {
    frames.iter().filter_map(|frame| match frame {
        Frame::Cell { x, y } => Some((*x, *y)),
        Frame::File { .. } => None,
    })
}

/// What a model changing the sheet `index` lays out, `size` pixels in all
/// when that reads, is told: how many frames (cells two states share
/// counted once), their size, the grid they are in, its states in order
/// with their frames in the sheet, and that every frame stays in its cell.
/// `None` when the index keeps no frame in a sheet.
pub(crate) fn rule(index: &Index, size: Option<(u32, u32)>) -> Option<String> {
    let all: BTreeSet<(u32, u32)> = index
        .states
        .iter()
        .flat_map(|state| cells(&state.frames))
        .collect();
    let columns: BTreeSet<u32> = all.iter().map(|cell| cell.0).collect();
    let rows: BTreeSet<u32> = all.iter().map(|cell| cell.1).collect();
    let whole = size.map_or_else(String::new, |(width, height)| {
        format!(", {width}x{height} pixels in all")
    });
    let states: Vec<String> = index
        .states
        .iter()
        .map(|state| format!("{} ({})", state.name, cells(&state.frames).count()))
        .collect();
    (!all.is_empty()).then(|| {
        format!(
            "The picture is a sheet of {} frames, each {} pixels, in {} columns and {} rows{whole}; \
             its states, in order, with their frames: {}. Keep the sheet's size and every frame \
             in its cell: make the change in each frame, and move, add or remove none.",
            all.len(),
            index.frame_size,
            columns.len(),
            rows.len(),
            states.join(", ")
        )
    })
}

#[cfg(test)]
mod tests;
