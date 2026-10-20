//! Images for pipeui's `image` element, decoded to RGBA on the worker
//! the way a panel's pictures are ([`crate::pictures`]): a project file, or
//! the bytes a pipe delivered.

use std::path::Path;

use polywright_core::project_file::PictureLoad;
use polywright_core::worker::{DecodedImage, ImageSource};

use crate::pictures::{self, MAX_PICTURE_BYTES};

/// The image `source` names, in the project at `root`, decoded.
pub(crate) fn decode(root: &Path, source: &ImageSource) -> Result<DecodedImage, String> {
    let picture = match source {
        ImageSource::File(path) => pictures::load(root, path, MAX_PICTURE_BYTES),
        ImageSource::Bytes(payload) => {
            // The decoder goes by the kind of picture, as a file's extension
            // names it: `image/png` is a `.png`.
            let named = format!("image.{}", payload.mime.subtype());
            pictures::decode(&named, &payload.data)
        }
    };
    match picture {
        PictureLoad::Ready(picture) => Ok(DecodedImage {
            width: picture.width,
            height: picture.height,
            rgba: picture.rgba,
        }),
        PictureLoad::Missing => Err("There is no such picture.".to_owned()),
        PictureLoad::Failed(why) => Err(why),
    }
}

#[cfg(test)]
mod tests;
