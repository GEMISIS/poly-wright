//! What a panel drawn headless shows of its items' files, answered at once
//! from the store, for its visual check and its preview.
//!
//! In the window, a view's picture, layer, sound or video frame is asked
//! for and decoded on the worker, and the view shows "Loading..." until it
//! arrives. A panel drawn headless gets one picture of each state, so a
//! view still waiting would be judged by its placeholder: here each is read
//! and decoded when it is asked for, synchronously ([`StoreMedia`]).
//!
//! A slot can hold several files (a sprite sheet beside its JSON index):
//! its picture is the sheet its index names, else the first picture.

use std::path::{Path, PathBuf};

use panel_spec::raster::Raster;
use polywright_context::Store;
use polywright_context::item::ItemKey;
use polywright_context::kind::animation::files::picture_part;
use polywright_core::project_file::PictureLoad;
use polywright_core::worker::{DecodedImage, TrackInfo};

use crate::panel_host::frames::Frames;
use crate::panel_host::track;
use crate::pictures::{self, MAX_PICTURE_BYTES};

/// What a panel drawn headless shows of its items' files. Each answer is
/// had at once; `None` when there is none.
pub trait SceneMedia: Send + Sync {
    /// The picture in `slot` of `item`, decoded: the sheet the slot's index
    /// names, else the first of its files that is a picture.
    fn picture(&self, _item: &str, _slot: &str) -> Option<Raster> {
        None
    }

    /// The image layer `layer` of `item`'s working copy of `slot`, decoded.
    fn layer(&self, _item: &str, _slot: &str, _layer: &str) -> Option<Raster> {
        None
    }

    /// The sound's or video's length and loudness, in `slot` of `item`.
    fn track(&self, _item: &str, _slot: &str) -> Option<TrackInfo> {
        None
    }

    /// The frame `at_ms` into the video in `slot` of `item`, decoded.
    fn frame(&self, _item: &str, _slot: &str, _at_ms: u64) -> Option<Raster> {
        None
    }
}

/// No files at all: what a panel with no items shows.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMedia;

impl SceneMedia for NoMedia {}

/// The files of the items in a project's store, read as they are asked
/// for.
pub struct StoreMedia<'a> {
    /// The project.
    root: PathBuf,
    /// Its items.
    store: &'a Store,
    /// Decodes a video's frames.
    frames: Frames,
}

impl<'a> StoreMedia<'a> {
    /// The files of the items in `store`, of the project at `root`.
    pub fn new(root: &Path, store: &'a Store) -> Self {
        Self {
            root: root.to_path_buf(),
            store,
            frames: Frames::default(),
        }
    }
}

impl SceneMedia for StoreMedia<'_> {
    fn picture(&self, item: &str, slot: &str) -> Option<Raster> {
        let key = ItemKey::parse(item).ok()?;
        let record = self.store.backend().load_item(&key).ok().flatten()?;
        // The slot's picture: the sheet its index names, not the key pose.
        let at = picture_part(Some(&self.root), &record, slot, "image/")?;
        match pictures::load(
            &self.root,
            record.parts[at].path.as_str(),
            MAX_PICTURE_BYTES,
        ) {
            PictureLoad::Ready(picture) => {
                Raster::from_rgba(picture.width, picture.height, &picture.rgba)
            }
            PictureLoad::Missing | PictureLoad::Failed(_) => None,
        }
    }

    fn layer(&self, item: &str, slot: &str, layer: &str) -> Option<Raster> {
        track::layer(self.store, item, slot, layer)
            .ok()
            .and_then(raster)
    }

    fn track(&self, item: &str, slot: &str) -> Option<TrackInfo> {
        track::load(&self.root, self.store, item, slot).ok()
    }

    fn frame(&self, item: &str, slot: &str, at_ms: u64) -> Option<Raster> {
        let frame = self.frames.load(&self.root, self.store, item, slot, at_ms);
        frame.ok().and_then(raster)
    }
}

/// `image` as a raster.
fn raster(image: DecodedImage) -> Option<Raster> {
    Raster::from_rgba(image.width, image.height, &image.rgba)
}

#[cfg(test)]
mod tests;
