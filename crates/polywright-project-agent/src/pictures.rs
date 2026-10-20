//! The pictures panels show (contract §17.8): a panel's `Image` asks for its
//! file with [`Command::LoadPicture`](polywright_core::Command::LoadPicture),
//! and the worker reads and decodes it on a thread of its own, so the UI
//! never waits on the disk or a decoder. A picture larger than
//! [`MAX_SIDE`] pixels on a side is scaled down first: a panel never shows
//! it larger, and the texture stays small.

use std::path::Path;
use std::sync::Arc;

use image::imageops::FilterType;
use polywright_core::project_file::{self, Picture, PictureLoad};
use polywright_core::worker::Event;

use crate::service::Service;

/// The largest picture file read, in bytes.
pub(crate) const MAX_PICTURE_BYTES: u64 = 40 * 1024 * 1024;

/// The most pixels a decoded picture keeps on its longer side.
pub(crate) const MAX_SIDE: u32 = 2048;

impl Service {
    /// LoadPicture: read and decode `path` on a thread of its own, and say
    /// what came of it.
    pub(crate) fn load_picture(self: &Arc<Self>, path: String) {
        let root = self.project.root.clone();
        self.spawn(Box::new(move |service| {
            let picture = load(&root, &path, MAX_PICTURE_BYTES);
            service.emit(Event::PictureLoaded { path, picture });
        }));
    }
}

/// The picture at `path` in the project at `root`, at most `max` bytes.
pub(crate) fn load(root: &Path, path: &str, max: u64) -> PictureLoad {
    if !polywright_a2ui::media::is_project_image(path) {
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

/// `bytes`, the file `path`, decoded and scaled down to [`MAX_SIDE`].
pub(crate) fn decode(path: &str, bytes: &[u8]) -> PictureLoad {
    let kind = path
        .rsplit_once('.')
        .map_or(String::new(), |(_, kind)| kind.to_ascii_lowercase());
    if !DECODED.contains(&kind.as_str()) {
        return PictureLoad::Failed(format!("PolyWright can't show .{kind} pictures yet."));
    }
    let decoded = match image::load_from_memory(bytes) {
        Ok(decoded) => decoded,
        Err(error) => {
            return PictureLoad::Failed(format!("{path} couldn't be read as a picture: {error}."));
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
