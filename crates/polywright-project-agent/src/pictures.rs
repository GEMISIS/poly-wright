//! The pictures panels show (contract §17.8), read and decoded on the
//! worker so the UI never waits on the disk or a decoder (see
//! [`crate::pipeui`]'s images). A picture larger than [`MAX_SIDE`] pixels
//! on a side is scaled down first: a panel never shows it larger, and the
//! texture stays small.

use std::path::Path;

use image::imageops::FilterType;
use pipeui_core::path::project_path_error;
use polywright_core::project_file::{self, Picture, PictureLoad};

/// The largest picture file read, in bytes.
pub(crate) const MAX_PICTURE_BYTES: u64 = 40 * 1024 * 1024;

/// The most pixels a decoded picture keeps on its longer side.
pub(crate) const MAX_SIDE: u32 = 2048;

/// The picture at `path` in the project at `root`, at most `max` bytes.
pub(crate) fn load(root: &Path, path: &str, max: u64) -> PictureLoad {
    if !is_project_image(path) {
        return PictureLoad::Failed(format!("{path} isn't a picture PolyWright shows."));
    }
    match project_file::read_bytes(root, path, max) {
        Ok(Some(bytes)) => decode(path, &bytes),
        Ok(None) => PictureLoad::Missing,
        Err(why) => PictureLoad::Failed(why),
    }
}

/// The kinds of picture decoded here: PNG, JPEG, GIF (its first frame) and
/// WebP.
pub(crate) const DECODED: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// Whether `path` names a picture in the project: a project path with a
/// picture's extension, in any letter case.
pub(crate) fn is_project_image(path: &str) -> bool {
    let kind = path
        .rsplit_once('.')
        .map(|(_, kind)| kind.to_ascii_lowercase());
    project_path_error(path).is_none() && kind.is_some_and(|kind| DECODED.contains(&kind.as_str()))
}

/// `bytes`, the file `path`, decoded and scaled down to [`MAX_SIDE`].
pub(crate) fn decode(path: &str, bytes: &[u8]) -> PictureLoad {
    let kind = path
        .rsplit_once('.')
        .map_or(String::new(), |(_, kind)| kind.to_ascii_lowercase());
    if !DECODED.contains(&kind.as_str()) {
        return PictureLoad::Failed(format!("PolyWright can't show .{kind} pictures yet."));
    }
    decode_image(path, bytes)
}

/// `bytes`, a picture called `name`, decoded whatever its kind and scaled
/// down to [`MAX_SIDE`].
pub(crate) fn decode_image(name: &str, bytes: &[u8]) -> PictureLoad {
    let decoded = match image::load_from_memory(bytes) {
        Ok(decoded) => decoded,
        Err(error) => {
            return PictureLoad::Failed(format!("{name} couldn't be read as a picture: {error}."));
        }
    };
    let fitted = match decoded.width().max(decoded.height()) > MAX_SIDE {
        true => decoded.resize(MAX_SIDE, MAX_SIDE, FilterType::Triangle),
        false => decoded,
    };
    let rgba = fitted.to_rgba8();
    PictureLoad::Ready(Picture {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw().into(),
    })
}

#[cfg(test)]
mod tests;
