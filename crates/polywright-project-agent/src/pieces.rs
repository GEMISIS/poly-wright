//! Parts that keep several still pictures: how an agent that fills one
//! draws its pieces.
//!
//! A tile set's tiles are six files, each one tile. Left to its own
//! design, an agent drew them as its design said, and a design that makes
//! two kinds in one line ran both kinds' picture stages: live run 6's
//! Sprite Artist drew a character sheet for a tile set's task, then one
//! picture of all six tiles, and failed its own check. So when a dispatch
//! aims at an item and fills a part of it that keeps many still pictures,
//! the task gets a [`PiecesJob`] on its plan, worked out in code
//! ([`prepare`]): how many pieces, which to draw, what each is called and
//! the file it lands as. Its run follows a graph built here from the
//! agent's design ([`graph`]), which keeps the design's inputs, references
//! and models and none of its picture stages, so a task for one kind never
//! runs another kind's:
//!
//! ```mermaid
//! flowchart LR
//!   plan["plan (open role)"] -->|brief, and each piece_n the spec leaves open| draw_1["draw_1 (image model)"]
//!   draw_1 -->|drawn| keep_1["keep_1: export .pw-pieces/1.png"]
//!   draw_1 -.->|not drawn| load_2
//!   keep_1 --> load_2["load_2: attach the pieces drawn so far"]
//!   load_2 -->|look| draw_2["draw_2"]
//!   draw_2 --> more["... each piece in turn"]
//!   more --> report["report: say what was saved"]
//! ```
//!
//! Each piece has its own two steps, one after another, so the run draws
//! every planned piece in order and no model chooses whether to go round
//! again (as [`crate::animate`]'s frames do). The plan, the one open step,
//! writes the look every piece shares to `brief` (never the pieces
//! themselves: live run 7's brief listed every tile's colours, and two of
//! its six tiles came back as sheets of all six) and what each piece
//! alone shows to its own region (`piece_3`), which PolyWright seeds with
//! the piece's name ([`inputs`]), beginning with that name, or one the
//! plan gives it, which the set keeps once it lands. A piece whose spec
//! already gives its look ([`Piece::described`]: a tile set's tiles,
//! planned first by [`crate::spec_first`]) is left as PolyWright seeded
//! it, and a plan with no other piece writes the brief alone
//! ([`plan_stage`]). A piece's image step
//! is prompted with PolyWright's word that it draws that one piece alone
//! (`alone_3`, [`PiecesJob::alone`]), the brief and its own region, and
//! nothing else, shown the design's references (the
//! set's tiles already made, a character it must match), into a `drawn`
//! region emptied as it starts; its keep step, on Spark with none of the
//! store's tools ([`OWN_TOOLS`]), exports that picture as the piece's
//! staging file. A piece the image step doesn't draw skips its keep step,
//! so an earlier picture is never saved as a later piece. What lands is
//! put in place in code ([`crate::outputs`]): each piece cut to the part's
//! picture rules, at its file, the part's files in their order.

use std::path::Path;

use leviath_core::mime::MimeType;
use panel_spec::contract::image;
use polywright_backend::tools::DispatchArgs;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::pieces::PiecesJob;
use polywright_core::kind::{
    Contract, DEFAULT_LAYOUT_FILE, KindCatalog, Layout, PartSlot, PartSpec,
};
use polywright_core::specialist::ProjectSpecialist;

use crate::spec_first::Unplanned;

/// Whether `slot` keeps several still pictures: many files, each an
/// `image@1` (a deck's cards).
pub(crate) fn many_stills(slot: &PartSlot) -> bool {
    slot.many && slot.holds(Contract::Image) && pictures(slot)
}

fn pictures(slot: &PartSlot) -> bool {
    slot.accepts.iter().any(|mime| mime.starts_with("image/"))
}

/// The extension a piece of `slot` is kept with: PNG, which keeps a cut-out
/// background, when it takes it, else JPEG; `None` when it takes neither.
fn extension(slot: &PartSlot) -> Option<&'static str> {
    [("image/png", "png"), ("image/jpeg", "jpg")]
        .into_iter()
        .find(|(mime, _)| MimeType::parse(mime).is_ok_and(|mime| mime.matches_any(&slot.accepts)))
        .map(|(_, ext)| ext)
}

/// [`prepare`]'s job, whatever runs it: the pieces block's run, which
/// draws each piece by a worker of its own ([`crate::run::sets`]), has no
/// stage of its own to build a graph from.
pub(crate) fn planned(
    specialist: &ProjectSpecialist,
    args: &DispatchArgs,
    (catalog, aim, target): (&KindCatalog, Option<&ItemKey>, Option<&ItemRecord>),
    root: &Path,
) -> Result<Option<PiecesJob>, Unplanned> {
    let Some(aim) = aim else {
        return Ok(None);
    };
    let own = specialist
        .produces
        .iter()
        .filter(|kind| kind.kind == aim.kind);
    let slots: Vec<&PartSlot> = own.flat_map(|kind| kind.slots(catalog)).collect();
    let found = match &args.slot {
        Some(named) => slots.into_iter().find(|slot| slot.name == *named),
        None => match slots
            .into_iter()
            .filter(|slot| pictures(slot))
            .collect::<Vec<_>>()[..]
        {
            [only] => Some(only),
            _ => None,
        },
    };
    let Some((slot, ext)) = found.and_then(|slot| extension(slot).map(|ext| (slot, ext))) else {
        return Ok(None);
    };
    let kind = aim.kind.as_str();
    let layout = catalog.get(kind).and_then(|def| def.layout.clone());
    let layout = layout.unwrap_or_else(|| Layout::new(kind, DEFAULT_LAYOUT_FILE));
    let target = target.filter(|record| record.key() == *aim);
    // The background a subject is drawn on is not the model's to pick.
    let backdrop = crate::key_color::for_item(root, target, &args.task);
    if slot.holds(Contract::TileSheet) {
        let mut job = packed((aim, slot), (catalog, target), &layout)?;
        job.backdrop = backdrop;
        // The repair of tiles found wrong draws those again, into the
        // sheet the item has ([`crate::outputs::pixels`]).
        let again = args.animation.iter().flat_map(|ask| &ask.redo);
        job.only(&again.map(|(_, n)| *n).collect::<Vec<u32>>());
        return Ok(Some(job));
    }
    if !many_stills(slot) {
        return Ok(None);
    }
    let fields = target
        .map(|record| record.fields.clone())
        .unwrap_or_default();
    let spec = match catalog.part_spec(kind, &slot.name, &fields) {
        Some(Err(errors)) => return Err(Unplanned::gap(aim, &slot.name, errors)),
        found => found.and_then(Result::ok),
    };
    let rules = spec.as_ref().and_then(PartSpec::picture_rules);
    let named = spec
        .map(|spec| image::pieces_of(&spec.spec))
        .unwrap_or_default();
    let on_disk = |path: &str| {
        let held =
            target.is_some_and(|record| record.parts.iter().any(|part| part.path.as_str() == path));
        held && root.join(path).is_file()
    };
    let have = args.missing.then_some(&on_disk as &dyn Fn(&str) -> bool);
    let part = (&aim.kind, slot.name.as_str());
    let mut job = PiecesJob::named(part, (&aim.id.0, &layout, ext), &named, have)?;
    job.rules = rules.map(|rules| rules.describe()).unwrap_or_default();
    job.backdrop = backdrop;
    Ok(Some(job))
}

/// The job for the tile sheet `slot` of the item `aim`, whose record is
/// `target`: each tile its spec names drawn alone as a piece, then packed
/// into the sheet's grid ([`SheetSpec`], always, whatever the kind's other
/// values) at its file (the item's own PNG, else the one `layout` names).
/// [`Unplanned::Gap`] when the item's spec is not complete (it names no
/// tiles, say).
fn packed(
    (aim, slot): (&ItemKey, &PartSlot),
    (catalog, target): (&KindCatalog, Option<&ItemRecord>),
    layout: &Layout,
) -> Result<PiecesJob, Unplanned> {
    let fields = target
        .map(|record| record.fields.clone())
        .unwrap_or_default();
    let (sheet, rules) = catalog
        .sheet_spec(aim.kind.as_str(), &slot.name, &fields)
        .map_err(|errors| Unplanned::gap(aim, &slot.name, errors))?;
    let held = target.and_then(|record| {
        record
            .parts
            .iter()
            .find(|part| part.slot == slot.name && part.path.as_str().ends_with(".png"))
            .map(|part| part.path.as_str().to_owned())
    });
    let path = match held {
        Some(path) => path,
        None => layout
            .path_for(&aim.id.0, &slot.name, 1, "png")?
            .as_str()
            .to_owned(),
    };
    let mut job = PiecesJob::packed((&aim.kind, &slot.name), &path, &sheet);
    job.rules = rules.map(|rules| rules.describe()).unwrap_or_default();
    Ok(job)
}

#[cfg(test)]
pub(crate) mod tests;
