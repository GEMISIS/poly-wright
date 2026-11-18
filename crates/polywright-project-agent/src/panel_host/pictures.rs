//! Pictures for panels' views: the file in an item's asset slot, read and
//! decoded on the worker the way every picture PolyWright shows is
//! ([`crate::pictures`]), so the UI never waits on the disk or a decoder.

use std::path::Path;

use polywright_context::Store;
use polywright_core::project_file::PictureLoad;
use polywright_core::worker::DecodedImage;

use super::track::part_path;
use crate::pictures::{self as decode, MAX_PICTURE_BYTES};

/// The picture in `slot` of the item `item` in `store`, in the project at
/// `root`, decoded; or why there is none.
pub(crate) fn load(
    root: &Path,
    store: &Store,
    item: &str,
    slot: &str,
) -> Result<DecodedImage, String> {
    let path = part_path(root, store, item, slot)?;
    let missing = || format!("{item}'s {slot} isn't made yet.");
    decoded(decode::load(root, &path, MAX_PICTURE_BYTES), missing)
}

/// The pixels `load` came to, or why there are none: `missing` for a file
/// that isn't there.
pub(crate) fn decoded(
    load: PictureLoad,
    missing: impl FnOnce() -> String,
) -> Result<DecodedImage, String> {
    match load {
        PictureLoad::Ready(picture) => Ok(DecodedImage {
            width: picture.width,
            height: picture.height,
            rgba: picture.rgba,
        }),
        PictureLoad::Missing => Err(missing()),
        PictureLoad::Failed(why) => Err(why),
    }
}

#[cfg(test)]
mod tests;
