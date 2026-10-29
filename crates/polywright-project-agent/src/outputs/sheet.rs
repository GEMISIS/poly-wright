//! A part that keeps an item's sheet of tiles, held to its grid as it
//! lands.
//!
//! A sheet's tiles are drawn a piece at a time and packed in code
//! ([`crate::pieces`]); any other picture handed back for a sheet (a run
//! whose design draws no pieces, an agent that drew the sheet itself) is
//! kept only when it is the item's grid of tiles ([`sheet_fit`]), else it
//! is refused and the task's notes say why.

use leviath_core::mime::MimeType;
use polywright_core::item::ItemKey;
use polywright_core::kind::pieces::{TILE_SIZE, sheet_fit, tile_of};
use polywright_core::kind::{ImageSpec, PartSlot};
use serde_json::Value;

use super::{Landing, STILL_FORMATS, draw, load};

/// Whether `slot`, of `landing`'s item `key`, keeps the item's sheet of
/// tiles when the item says a tile size: it keeps one still picture, and
/// it is the part the task's plan aims at or its kind's only part that
/// takes pictures, the part a sheet's tiles are drawn for
/// ([`crate::pieces::prepare`]).
pub(super) fn is_sheet(landing: &Landing<'_>, key: &ItemKey, slot: &PartSlot) -> bool {
    let plan = landing.plan;
    let aimed = plan.target.as_ref() == Some(key) && plan.slot.as_deref() == Some(&slot.name);
    let kind = landing.catalog.get(key.kind.as_str());
    let parts = kind.map(|kind| kind.parts.as_slice()).unwrap_or_default();
    let pictures = parts.iter().filter(|part| crate::pieces::pictures(part));
    crate::pieces::one_still(slot) && (aimed || pictures.count() == 1)
}

/// `bytes`, a picture handed back as the sheet of an item whose fields are
/// `fields`, in a part whose picture rules are `spec`, held to the item's
/// grid of tiles ([`sheet_fit`]) and kept as `to` (`None`: as it is): as it
/// is when it is the sheet, scaled down when it is the sheet drawn whole
/// times as big (with hard edges, for pixel art). `None` when the item
/// keeps no sheet; `Err` saying why, for a picture that isn't its grid,
/// which is never kept: live run 14's picture model drew a 4752x528 strip
/// of eight tiles for a sheet of 16 pixel tiles, and every tool that cut it
/// by its tile size (the tile editor, the game) cut nonsense.
pub(super) fn fit(
    bytes: &[u8],
    (fields, spec): (&serde_json::Map<String, Value>, Option<&ImageSpec>),
    to: Option<&MimeType>,
) -> Option<Result<Vec<u8>, String>> {
    fields.get(TILE_SIZE).and_then(tile_of)?;
    let declared = spec.and_then(ImageSpec::dimensions);
    let png = MimeType::parse(STILL_FORMATS[0]).expect("a still format is a mime type");
    let picture = match load(bytes, to.unwrap_or(&png)) {
        Ok(picture) => picture,
        Err(problem) => return Some(Err(problem)),
    };
    let (width, height) = (picture.width(), picture.height());
    let fit = sheet_fit(fields, declared, (width, height))?;
    let kept = fit.map_err(|why| {
        format!(
            "it isn't the item's sheet of tiles: {why}. PolyWright draws a sheet's tiles one at \
             a time and packs them, so ask for the part again"
        )
    });
    Some(kept.and_then(|times| {
        let Some(to) = to else {
            return match times {
                1 => Ok(bytes.to_vec()),
                _ => Err(format!(
                    "it is its sheet drawn {times} times as big, and its part keeps no PNG or \
                     JPEG to scale it down in"
                )),
            };
        };
        let filter = match spec.is_some_and(|spec| spec.pixel_art) {
            true => image::imageops::FilterType::Nearest,
            false => image::imageops::FilterType::Lanczos3,
        };
        let picture = match times {
            1 => picture,
            times => picture.resize_exact(width / times, height / times, filter),
        };
        draw(picture, to)
    }))
}

#[cfg(test)]
mod tests;
