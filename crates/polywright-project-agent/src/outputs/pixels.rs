//! What landing finds by measuring the pictures a run drew, which no
//! contract of a file says: a frame drawn too large for its sheet, a frame
//! that is the frame before it again, a tile with next to nothing in it.
//! When it finds any, the part's pictures are also reviewed by a model
//! that reads pictures ([`crate::sheet_look`]), whose findings name their
//! pictures the same way.
//!
//! Each is a [`ContractError`] like any other, so it goes to the part's
//! agent through the same repair loop ([`crate::mend`]) and ends, when it
//! can't be fixed, in the same report to whoever asked. Its pointer names
//! the picture ([`frame_pointer`], [`tile_pointer`]), so the repair draws
//! that picture again and nothing else ([`frame_at`], [`tile_at`]).

use panel_spec::contract::ContractError;

use crate::mend::RepairDiff;

/// How the pointer of a finding about one frame begins.
const FRAME_LEAD: &str = "/drawn/frames/";

/// How the pointer of a finding about one tile of a set begins.
const TILE_LEAD: &str = "/drawn/tiles/";

/// The pointer of a finding about tile `n` (from 1) of a set.
pub(crate) fn tile_pointer(n: u32) -> String {
    format!("{TILE_LEAD}{n}")
}

/// The tile `check` (a repair's check, which ends with its pointer) is
/// about, by number; `None` when it is about no one tile.
pub(crate) fn tile_at(check: &str) -> Option<u32> {
    let (_, n) = check.split_once(TILE_LEAD)?;
    n.parse().ok()
}

/// How the pointer of every finding made here begins.
const LEAD: &str = "/drawn/";

/// The pictures `diffs`, what a part was found lacking, name to draw
/// again: a sprite's frames by state and number, a set's tiles by number
/// under no state.
pub(crate) fn redo(diffs: &[RepairDiff]) -> Vec<(String, u32)> {
    let named = |diff: &RepairDiff| {
        let tile = tile_at(&diff.check).map(|n| (String::new(), n));
        frame_at(&diff.check).or(tile)
    };
    diffs.iter().filter_map(named).collect()
}

/// Whether `pointer` is of a finding about a picture, made here or by the
/// review of the pictures ([`crate::sheet_look`]).
pub(crate) fn of_picture(pointer: &str) -> bool {
    pointer.starts_with(LEAD)
}

/// The findings among `last`, what a part's last attempt was found
/// lacking, that are about a picture (a frame, by its pointer) the repair
/// that just landed did not draw again (`redrawn`): each is still as it
/// was, so it is found again, as it was said.
pub(crate) fn carried(last: &[RepairDiff], redrawn: &dyn Fn(&str) -> bool) -> Vec<ContractError> {
    last.iter()
        .filter_map(|diff| {
            let at = diff.check.find(LEAD)?;
            let pointer = diff.check.get(at..).filter(|pointer| !redrawn(pointer))?;
            let still = ContractError::new(pointer, &diff.expected, &diff.found);
            Some(still.fix(&diff.repair_hint))
        })
        .collect()
}

/// The pointer of a finding about frame `n` (from 1) of `state`.
pub(crate) fn frame_pointer(state: &str, n: u32) -> String {
    format!("{FRAME_LEAD}{state}/{n}")
}

/// The frame `check` (a repair's check, which ends with its pointer) is
/// about, by state and number; `None` when it is about no one frame.
pub(crate) fn frame_at(check: &str) -> Option<(String, u32)> {
    let (_, rest) = check.split_once(FRAME_LEAD)?;
    let (state, n) = rest.rsplit_once('/')?;
    Some((state.to_owned(), n.parse().ok()?))
}

/// Frame `n` of `state` was drawn `over` times too large for its cell at
/// the scale the other frames keep.
pub(crate) fn oversized(state: &str, n: u32, over: f64) -> ContractError {
    ContractError::new(
        &frame_pointer(state, n),
        "the subject the size it is in the key pose, so every frame keeps one scale",
        format!("{state} frame {n} is {over:.1} times too large for its cell at that scale"),
    )
    .fix(format!(
        "draw {state} frame {n} again with the subject the same size as in the key pose, whole \
         inside the picture"
    ))
}

/// Frame `n` of `state`, a state that plays over and over, is the same
/// picture as the frame before it ([`super::similar`]).
pub(crate) fn still(state: &str, n: u32) -> ContractError {
    let before = n - 1;
    ContractError::new(
        &frame_pointer(state, n),
        "a frame that moves on from the one before it, so the state reads as motion",
        format!("{state} frame {n} is the same picture as frame {before}"),
    )
    .fix(format!(
        "draw {state} frame {n} again in its own pose, moved on from frame {before}"
    ))
}

#[cfg(test)]
mod tests;
