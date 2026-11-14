//! A picture of an item's part that is laid out by its spec: what the
//! media editor's model is told of it, and which such pictures it never
//! changes in place.
//!
//! - **An animated part's sheet** is never the editor's: no picture model
//!   gives a sheet back at its size with every frame in its cell (live run
//!   10: a 192x64 sheet came back 1792x576, four times). A change to it is
//!   made by the agent that makes the part, which redraws each frame from
//!   the one it has ([`crate::animate`]); the Project Agent is told whom to
//!   dispatch and how many pictures it draws, and a dispatch of the editor
//!   for it is refused before anything is spent ([`by_maker`]). A sheet
//!   that is not the sheet its spec asks for has to be made again first,
//!   by the agent that makes it.
//! - **One frame's own picture** (its key pose, a frame's file) is changed
//!   at the frame's size, as its model is told ([`Service::frame_rule`]).
//! - **A tile sheet** is packed by PolyWright from its tiles, each drawn
//!   alone ([`crate::outputs::packed`]): it is never changed as a whole.
//!
//! Landing holds what comes back as [`crate::outputs`] says.

use panel_spec::contract::{ContractError, lines};
use polywright_core::conversation::FilePart;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::animation::files::{Frame, Index, load_index};
use polywright_core::kind::animation::job::{AnimationAsk, AnimationJob};
use polywright_core::kind::contracts::files::unlinked;
use polywright_core::kind::{AnimationSpec, KindCatalog};
use std::path::Path;

use super::EditFile;
use super::words::{Redo, by_maker};
use crate::service::Service;

/// Which picture of an animated part a file is.
enum Piece {
    /// Its sheet, laid out by the index, of the spec.
    Sheet(Index, AnimationSpec),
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
            Some((_, index)) => Some(Piece::Sheet(index, animation)),
            None => animation.frame_dimensions().map(Piece::Frame),
        }
    }

    /// What the media editor's model must keep when `file` is one frame's
    /// own picture of an item's animated part (its key pose, a frame's
    /// file): the frame's size. `None` for any other file, or one whose
    /// item or kinds can't be read; a sheet never reaches the editor
    /// ([`Service::part_refusal`]).
    pub(crate) fn frame_rule(&self, file: &EditFile) -> Option<String> {
        let part = file.part.as_ref()?;
        let (record, catalog) = self.owner(part)?;
        match self.piece((&record, &catalog), &part.slot, &file.path)? {
            Piece::Sheet(..) => None,
            Piece::Frame((width, height)) => Some(format!(
                "The picture is one frame of an animation, {width}x{height} pixels: PolyWright \
                 scales what you make back to that size, so keep its shape and framing, and \
                 change only what is asked."
            )),
        }
    }

    /// What the agent that makes `part` can do for a change of its file at
    /// `path`: for a still part, make it again; for an animated part,
    /// redraw the frame that file is, when its index says which, else its
    /// frames ([`Redo`]).
    pub(crate) fn redo(&self, part: &FilePart, path: Option<&str>) -> Redo {
        let animated = self.owner(part).filter(|(record, catalog)| {
            let spec = catalog.part_spec(record.kind.as_str(), &part.slot, &record.fields);
            spec.and_then(Result::ok)
                .and_then(|spec| spec.animation())
                .is_some()
        });
        let Some((record, _)) = animated else {
            return Redo::Still;
        };
        let index = load_index(&self.project.root, &record, &part.slot);
        let found = path.zip(index).and_then(|(path, (at, index))| {
            let is = |file: &str| Path::new(at.as_str()).with_file_name(file) == Path::new(path);
            index.states.iter().find_map(|state| {
                let mut frames = state.frames.iter().zip(1..);
                frames.find_map(|(frame, n)| match frame {
                    Frame::File { file } if is(file) => Some(Redo::Frame(state.name.clone(), n)),
                    _ => None,
                })
            })
        });
        found.unwrap_or(Redo::Frames)
    }

    /// The project's agents that make `part`: those that produce its
    /// item's kind, that slot or every slot, by id.
    pub(crate) fn part_makers(&self, part: &FilePart) -> Vec<String> {
        let Ok(key) = ItemKey::parse(&part.item) else {
            return Vec::new();
        };
        let makes = |agent: &polywright_core::specialist::ProjectSpecialist| {
            agent.produces.iter().any(|named| {
                named.kind == key.kind && named.slot.as_ref().is_none_or(|slot| *slot == part.slot)
            })
        };
        let agents = self.project_specialists().into_iter();
        agents.filter(makes).map(|agent| agent.id).collect()
    }

    /// Why the file at `path`, of the type `mime`, `part`, is never changed
    /// in place by the media editor, said before any model runs: a tile
    /// sheet ([`crate::outputs::packed`]); an animated part's sheet that
    /// is not the sheet its spec asks for, which has to be made again
    /// first; or any other animated part's sheet, which its maker changes
    /// from the frames it has ([`by_maker`]). `None` for any other file,
    /// and for a sheet that can't be read.
    pub(crate) fn part_refusal(&self, path: &str, part: Option<&FilePart>) -> Option<String> {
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
        let Piece::Sheet(index, spec) = self.piece((&record, &catalog), slot, path)? else {
            return None;
        };
        // A sheet that can't be read is said as one when it is opened.
        std::fs::metadata(self.project.root.join(path)).ok()?;
        if let Some(why) = broken_part(&self.project.root, &catalog, &record, slot) {
            return Some(why);
        }
        // What a change of all of it draws, as its maker would plan it.
        let ask = AnimationAsk {
            change: true,
            ..AnimationAsk::default()
        };
        let job = AnimationJob::plan((&record.kind, slot), &spec, &ask, Some(&index));
        let cost = job.ok().map(|job| crate::animate::redraws(&job));
        Some(by_maker(path, part, &self.part_makers(part), cost))
    }
}

/// Why `record`'s animated `slot`, as the project at `root` holds it, of
/// `catalog`'s kinds, can't be changed, by the media editor or by its
/// maker redrawing its frames ([`crate::animate`]): it breaks its contract
/// as it stands, so a change of it would land breaking it still. `None`
/// when it holds. The one check both paths make, in the same words.
pub(crate) fn broken_part(
    root: &Path,
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
) -> Option<String> {
    let found = crate::data_parts::findings_of(root, catalog, record, Some(slot), &unlinked);
    let errors: Vec<ContractError> = found.into_iter().flat_map(|(_, errors)| errors).collect();
    (!errors.is_empty()).then(|| {
        format!(
            "`{}`'s `{slot}` doesn't hold to its contract as it stands ({}), so it can't be \
             changed: it has to be made again, or have its missing frames drawn, first, by the \
             agent that makes it.",
            record.key(),
            lines(&errors).replace('\n', "; ")
        )
    })
}

#[cfg(test)]
mod tests;
