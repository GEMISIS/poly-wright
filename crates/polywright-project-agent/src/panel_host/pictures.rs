//! Pictures for panels' views: the file in an item's asset slot, read and
//! decoded on the worker the way every picture PolyWright shows is
//! ([`crate::pictures`]), so the UI never waits on the disk or a decoder.

use std::path::Path;

use polywright_context::Store;
use polywright_context::item::ItemKey;
use polywright_core::project_file::PictureLoad;
use polywright_core::worker::DecodedImage;

use crate::pictures::{self as decode, MAX_PICTURE_BYTES};

/// The picture in `slot` of the item `item` in `store`, in the project at
/// `root`, decoded; or why there is none.
pub(crate) fn load(
    root: &Path,
    store: &Store,
    item: &str,
    slot: &str,
) -> Result<DecodedImage, String> {
    let key = ItemKey::parse(item).map_err(|error| error.to_string())?;
    let record = store
        .backend()
        .load_item(&key)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("There is no item {item}."))?;
    let part = record
        .parts
        .iter()
        .find(|part| part.slot == slot)
        .ok_or_else(|| format!("{item} has no {slot} yet."))?;
    match decode::load(root, part.path.as_str(), MAX_PICTURE_BYTES) {
        PictureLoad::Ready(picture) => Ok(DecodedImage {
            width: picture.width,
            height: picture.height,
            rgba: picture.rgba,
        }),
        PictureLoad::Missing => Err(format!("{item}'s {slot} isn't made yet.")),
        PictureLoad::Failed(why) => Err(why),
    }
}
