//! The media editor's change of an item's part, among the part's files:
//! what it is held to, and where it goes.
//!
//! An animated part keeps its index, its sheet (or a file per frame) and
//! its key pose in one slot ([`files`]). A change of its sheet is the one
//! picture the sheet is: held to the part's contract, never cut out or
//! scaled to the slot's picture rules, which are one frame's. A change of
//! one frame's own picture (the key pose, a frame's file) is held as the
//! frames its maker draws are: made to fit those rules, at the frame's
//! size, and never to the sheet's contract. Either way it takes the place
//! of the file it changed, and the slot's other files keep theirs.

use std::io::Cursor;
use std::path::Path;

use panel_spec::contract::ContractError;
use panel_spec::path::ProjectPath;
use polywright_core::item::{ItemRecord, PartRef};
use polywright_core::kind::PartSpec;
use polywright_core::kind::animation::files;

/// What landing holds the media editor's change of an animated part's
/// picture to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::outputs) enum Held {
    /// The part's sheet: its contract, as it is.
    Sheet,
    /// One frame's picture: the frame's size, with what the change breaks
    /// of it (nothing when it holds).
    Frame(Vec<ContractError>),
}

/// What `bytes`, the media editor's change of the file at `path` in the
/// copy at `dir`, `record`'s `slot` of the spec `spec`, is held to: `None`
/// for a part that is no animation, held as any part. Its sheet is the
/// picture the part's index names.
pub(in crate::outputs) fn held(
    (dir, path): (&Path, &str),
    (record, slot, spec): (&ItemRecord, &str, Option<&PartSpec>),
    bytes: &[u8],
) -> Option<Held> {
    let animation = spec?.animation()?;
    let index = files::load_index(dir, record, slot);
    let sheet = index.and_then(|(at, index)| {
        let named = index.sheet;
        named.map(|sheet| Path::new(at.as_str()).with_file_name(sheet))
    });
    if sheet.is_some_and(|sheet| sheet == Path::new(path)) {
        return Some(Held::Sheet);
    }
    // A spec's frame size always reads: it is checked before it is kept.
    let frame = animation.frame_dimensions().unwrap_or_default();
    let reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format();
    let size = reader.ok().and_then(|reader| reader.into_dimensions().ok());
    if size == Some(frame) {
        return Some(Held::Frame(Vec::new()));
    }
    let found = size.map(|(width, height)| format!("{width}x{height} pixels"));
    let found = found.unwrap_or_default();
    let expected = format!("one frame of {}x{} pixels", frame.0, frame.1);
    let error = ContractError::new("", expected, found)
        .fix("keep the frame's size, and change only what was asked");
    Some(Held::Frame(vec![error]))
}

/// Where among `parts` the media editor's change (`edit`, the path of the
/// file it changed, landed at `landed` in `slot`) goes: the place of the
/// file it changed, which it replaces, so the slot's other files keep
/// theirs (an index first, as an address `slot#n` reads them). `None` for
/// any other output, or an item that held no such file.
pub(in crate::outputs) fn place_of(
    parts: &[PartRef],
    edit: Option<&str>,
    slot: &str,
    landed: &ProjectPath,
) -> Option<usize> {
    let at = edit?;
    parts
        .iter()
        .position(|kept| kept.slot == slot && (kept.path.as_str() == at || kept.path == *landed))
}
