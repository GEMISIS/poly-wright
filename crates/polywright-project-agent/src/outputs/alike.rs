//! A picture that came back as one it was shown.
//!
//! A task that draws one piece is handed the pieces like it already made,
//! for continuity ([`crate::items::roles`]). Live (2026-11-19) the frame
//! "A Real Conversation" came back as "To the Porch" again: the same
//! porch, the same pose, the same framing, a few pixels apart. Each held
//! to its contract, so nothing said a word.
//!
//! Landing now compares the picture it keeps with the picture each
//! sibling the task was handed keeps in the same part: the items of the
//! plan's `from` that are of the kind it fills. Both are scaled to
//! [`SIDE`] pixels a side, where what is left is the composition, and
//! compared as frames of a sprite are ([`similar::difference`]). Of the
//! eight storyboard frames the live runs kept, the copied pair differ in
//! 0.2% of that picture and every other pair in 38% or more, so under
//! [`COPY`] of it the picture is its sibling again.
//!
//! It is kept, since it is a picture the part takes and the user sees
//! what was made, and it is a finding on the part ([`super::made`]): its
//! agent is sent back to draw it as a picture of its own. Once: a picture
//! that is still a sibling after that ends in the report to whoever asked
//! ([`spent`]), since two pieces meant to look alike (a held shot) are the
//! asker's to say.

use image::imageops::FilterType;
use panel_spec::contract::ContractError;
use polywright_core::item::ItemKey;

use super::{Landing, similar};
use crate::mend::Repair;

/// The side, in pixels, pictures are scaled to before they are compared.
const SIDE: u32 = 32;

/// The share of the scaled picture (from 0 to 1) under which two pictures
/// that differ by it are the same picture drawn again.
pub(crate) const COPY: f32 = 0.10;

/// The pointer of a finding that a picture is a sibling's again.
pub(crate) const POINTER: &str = "/drawn/alike";

/// Why repairing stops when a picture drawn again is still a sibling's.
pub(crate) const SPENT: &str = "it came back as a picture already made, was drawn again once, and \
    is still one already made";

/// `bytes`, a picture, as it is compared: `None` when it is not one.
fn scaled(bytes: &[u8]) -> Option<image::RgbaImage> {
    let picture = image::load_from_memory(bytes).ok()?;
    Some(
        picture
            .resize_exact(SIDE, SIDE, FilterType::Triangle)
            .to_rgba8(),
    )
}

/// Whether the pictures `a` and `b` are one picture drawn again.
pub(crate) fn same_picture(a: &[u8], b: &[u8]) -> bool {
    match (scaled(a), scaled(b)) {
        (Some(a), Some(b)) => similar::difference(&a, &b) < COPY,
        _ => false,
    }
}

/// The finding that `key`'s `slot` is the picture `sibling` keeps there.
pub(crate) fn copied(key: &ItemKey, slot: &str, sibling: &ItemKey) -> ContractError {
    ContractError::new(
        POINTER,
        format!("a picture of its own, not one already made ({sibling}'s {slot})"),
        format!("nearly the same picture as {sibling}'s {slot}"),
    )
    .fix(format!(
        "draw {key}'s {slot} again from its own fields, as another picture than {sibling}'s: \
         {sibling} shows what is already drawn"
    ))
}

/// The findings that `bytes`, the picture kept as `slot` of `key`, is the
/// picture a sibling the task was handed keeps there (see the module
/// docs), one for each such sibling: none when it is a picture of its own
/// or no picture at all.
pub(super) fn copies(
    landing: &Landing<'_>,
    (key, slot): (&ItemKey, &str),
    bytes: &[u8],
) -> Vec<ContractError> {
    let siblings = landing
        .plan
        .from
        .iter()
        .filter(|from| from.kind == key.kind && *from != key);
    siblings
        .filter(|sibling| {
            let record = landing.load(sibling).ok().flatten();
            let parts = record.into_iter().flat_map(|record| record.parts);
            parts.filter(|part| part.slot == slot).any(|part| {
                let kept = std::fs::read(landing.workspace.dir.join(part.path.as_str()));
                kept.is_ok_and(|kept| same_picture(bytes, &kept))
            })
        })
        .map(|sibling| copied(key, slot, sibling))
        .collect()
}

/// Whether `repair`'s part was sent back once for being a picture already
/// made and came back as one again: it is not sent a second time.
pub(crate) fn spent(repair: &Repair) -> bool {
    let again = repair
        .failures
        .last()
        .is_some_and(|last| last.diffs.iter().any(|diff| diff.check.ends_with(POINTER)));
    again && !repair.repairs.is_empty()
}

#[cfg(test)]
mod tests;
