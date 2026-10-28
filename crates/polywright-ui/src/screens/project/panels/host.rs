//! The window's side of a panel's [`PanelHost`]: answers from what the
//! worker sent, never from the disk or the store, so a frame never waits.
//!
//! - **Slices** ([`SliceCache`]). A binding's slice is looked up by its key
//!   ([`slice_key`]). A miss answers [`ModelSlice::Pending`] and asks the
//!   worker for it after the frame; the answer replaces it and the panel
//!   resolves again. The worker pushes a slice again whenever what it shows
//!   changes, so a slice in the cache is always the latest one sent.
//! - **Pictures** ([`Pictures`]). A picture is asked of the worker once per
//!   item and slot, decoded there, and uploaded here as a texture; a slice
//!   that shows the part with another fingerprint drops it, so an edited
//!   picture is asked for again.
//! - **Layers, sounds and videos** ([`Media`]): an image layer's pixels and
//!   a file's length and loudness, asked of the worker the same way, by
//!   fingerprint.
//! - **Videos' still frames** ([`VideoFrames`]): a poster, a scrub
//!   position or a thumbnail, decoded on the worker at the playhead's step.
//! - **Live previews** ([`LiveFrames`]): a running preview's newest frame.
//! - **The model** ([`ModelSnapshot`]): each kind's schema and edit policy,
//!   and the items a ref field can point at, as the worker last sent them.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use eframe::egui::{ColorImage, Context, TextureFilter, TextureHandle, TextureId, TextureOptions};
use panel_egui::{FrameRequest, PanelHost, SurfaceKind, ViewHost};
use panel_spec::raster::Raster;
use panel_spec::slice::{ModelSlice, SliceItem, ViewState};
use panel_spec::{Binding, EditPolicy};
use polywright_core::worker::{
    DecodedImage, ModelSnapshot, PanelCommand, SliceRequest, TrackInfo, selections_for, slice_key,
};

use super::frames::{Pace, VideoFrames};
use super::media::{LiveFrames, Media};
use serde_json::Value;

/// The most slices one panel's cache keeps.
pub(crate) const MAX_CACHED: usize = 128;

/// The longest side of a picture drawn as pixel art: crisp, not smoothed,
/// when it is shown larger (a sprite frame, a map tile).
pub(crate) const PIXEL_ART: u32 = 128;

/// How a picture `width` by `height` is sampled: a small one (pixel art)
/// keeps its hard edges when drawn larger; anything else is smoothed.
pub(crate) fn picture_options(width: u32, height: u32) -> TextureOptions {
    match width.max(height) <= PIXEL_ART {
        true => TextureOptions {
            magnification: TextureFilter::Nearest,
            ..TextureOptions::LINEAR
        },
        false => TextureOptions::LINEAR,
    }
}

/// One panel's slices, by key, and what it asks the worker for.
#[derive(Debug, Default)]
pub(crate) struct SliceCache {
    /// Each slice the worker sent, by key, newest last in `order`.
    slices: BTreeMap<String, ModelSlice>,
    /// The keys, oldest first.
    order: Vec<String>,
    /// The keys asked for and not answered yet.
    asked: RefCell<BTreeSet<String>>,
    /// What to ask for after the frame.
    wanted: RefCell<Vec<SliceRequest>>,
}

impl SliceCache {
    /// The slice of `binding` with the selections in `state`: the one the
    /// worker sent, or pending (and asked for) when there is none yet.
    pub(crate) fn resolve(&self, binding: &Binding, state: &ViewState) -> ModelSlice {
        let key = slice_key(binding, state);
        if let Some(slice) = self.slices.get(&key) {
            return slice.clone();
        }
        if self.asked.borrow_mut().insert(key.clone()) {
            self.wanted.borrow_mut().push(SliceRequest {
                key,
                binding: binding.clone(),
                state: selections_for(binding, state),
            });
        }
        ModelSlice::Pending
    }

    /// The worker sent `slices`.
    pub(crate) fn arrived(&mut self, slices: Vec<(String, ModelSlice)>) {
        for (key, slice) in slices {
            self.asked.borrow_mut().remove(&key);
            self.order.retain(|known| known != &key);
            self.order.push(key.clone());
            self.slices.insert(key, slice);
        }
        while self.order.len() > MAX_CACHED {
            let oldest = self.order.remove(0);
            self.slices.remove(&oldest);
        }
    }

    /// What to ask the worker for, as one command for the panel `panel`.
    pub(crate) fn take_wanted(&self, panel: &str) -> Option<PanelCommand> {
        let requests = std::mem::take(&mut *self.wanted.borrow_mut());
        (!requests.is_empty()).then(|| PanelCommand::Resolve {
            panel: panel.to_owned(),
            requests,
        })
    }

    /// The project path of the file in `slot` of `item`, as the slices
    /// show it.
    pub(crate) fn part_path(&self, item: &str, slot: &str) -> Option<String> {
        self.items()
            .find(|shown| shown.key == item)
            .and_then(|shown| shown.part(slot))
            .and_then(|part| part.path.clone())
    }

    /// The items the cached slices show.
    fn items(&self) -> impl Iterator<Item = &SliceItem> {
        self.slices.values().flat_map(|slice| match slice {
            ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => vec![item],
            ModelSlice::Collection { items } => items.iter().collect(),
            _ => Vec::new(),
        })
    }
}

/// One picture, as the window has it.
enum Picture {
    /// Asked for, not here yet.
    Asked,
    /// Uploaded.
    Ready {
        /// Its texture.
        texture: TextureHandle,
        /// Its pixels, for a canvas that composites over it.
        raster: Arc<Raster>,
    },
    /// The worker could not decode it.
    Failed,
}

/// Each picture by item and slot, with the fingerprint it was asked at.
type Kept = BTreeMap<(String, String), (Option<String>, Picture)>;

/// One panel's pictures, by item and slot.
#[derive(Default)]
pub(crate) struct Pictures {
    /// Each picture, with the fingerprint it was asked at.
    pictures: RefCell<Kept>,
    /// What to ask for after the frame.
    wanted: RefCell<Vec<(String, String)>>,
}

impl Pictures {
    /// The worker decoded the picture in `slot` of `item`, or could not.
    pub(crate) fn arrived(
        &mut self,
        egui: &Context,
        item: &str,
        slot: &str,
        picture: Result<DecodedImage, String>,
    ) {
        let mut pictures = self.pictures.borrow_mut();
        let Some((_, entry)) = pictures.get_mut(&(item.to_owned(), slot.to_owned())) else {
            return;
        };
        *entry = match picture.ok().and_then(|image| {
            let raster = Raster::from_rgba(image.width, image.height, &image.rgba)?;
            Some((image, raster))
        }) {
            Some((image, raster)) => {
                let size = [image.width as usize, image.height as usize];
                let pixels = ColorImage::from_rgba_unmultiplied(size, &image.rgba);
                let name = format!("panel-picture:{item}#{slot}");
                let options = picture_options(image.width, image.height);
                let texture = panel_egui::texture::load(egui, name, pixels, options);
                Picture::Ready {
                    texture,
                    raster: Arc::new(raster),
                }
            }
            None => Picture::Failed,
        };
    }

    /// Forget the pictures `cache`'s items show with another fingerprint
    /// than the one they were asked at.
    pub(crate) fn follow(&mut self, cache: &SliceCache) {
        let mut pictures = self.pictures.borrow_mut();
        for item in cache.items() {
            for part in &item.parts {
                let at = (item.key.clone(), part.slot.clone());
                if pictures
                    .get(&at)
                    .is_some_and(|(sha, _)| *sha != part.sha256)
                {
                    pictures.remove(&at);
                }
            }
        }
    }

    /// The picture in `slot` of `item`, asked for when there is none yet.
    fn with<T>(
        &self,
        item: &str,
        slot: &str,
        sha: Option<String>,
        f: impl Fn(&Picture) -> Option<T>,
    ) -> Option<T> {
        let at = (item.to_owned(), slot.to_owned());
        let mut pictures = self.pictures.borrow_mut();
        let (_, picture) = pictures.entry(at.clone()).or_insert_with(|| {
            self.wanted.borrow_mut().push(at);
            (sha, Picture::Asked)
        });
        f(picture)
    }

    /// What to ask the worker for, for the panel `panel`.
    pub(crate) fn take_wanted(&self, panel: &str) -> Vec<PanelCommand> {
        std::mem::take(&mut *self.wanted.borrow_mut())
            .into_iter()
            .map(|(item, slot)| PanelCommand::LoadPicture {
                panel: panel.to_owned(),
                item,
                slot,
                sha256: None,
            })
            .collect()
    }
}

/// A panel's host for one frame.
pub(crate) struct UiHost<'a> {
    /// The panel's id.
    pub(crate) panel: &'a str,
    /// Its slices.
    pub(crate) cache: &'a SliceCache,
    /// Its pictures.
    pub(crate) pictures: &'a Pictures,
    /// Its layers, sounds and videos.
    pub(crate) media: &'a Media,
    /// Its videos' still frames.
    pub(crate) frames: &'a VideoFrames,
    /// Whether web views are live, so a playing video plays in one.
    pub(crate) web_live: bool,
    /// The window's live previews.
    pub(crate) live: &'a LiveFrames,
    /// The model, as views need it.
    pub(crate) model: &'a ModelSnapshot,
}

impl UiHost<'_> {
    /// The fingerprint of the part in `slot` of `item`, as the slices show.
    fn sha(&self, item: &str, slot: &str) -> Option<String> {
        self.cache
            .items()
            .find(|shown| shown.key == item)
            .and_then(|shown| shown.part(slot))
            .and_then(|part| part.sha256.clone())
    }

    /// The picture in `slot` of `item`, read with `f`. A preview's frame
    /// has no slot, and is never asked for as a picture.
    fn picture<T>(&self, item: &str, slot: &str, f: impl Fn(&Picture) -> Option<T>) -> Option<T> {
        if slot.is_empty() {
            return None;
        }
        self.pictures.with(item, slot, self.sha(item, slot), f)
    }

    /// The timeline of the file in `slot` of `item`.
    fn track(&self, item: &str, slot: &str) -> Option<TrackInfo> {
        self.media
            .track(self.panel, item, slot, self.sha(item, slot))
    }
}

impl ViewHost for UiHost<'_> {
    fn kind_schema(&self, kind: &str) -> Option<Value> {
        self.model.kinds.get(kind)?.schema.clone()
    }

    fn pickable(&self, kind: &str) -> Vec<(String, String)> {
        self.model.pickable.get(kind).cloned().unwrap_or_default()
    }

    fn image(&self, item: &str, slot: &str, _max_side: u32) -> Option<TextureId> {
        self.picture(item, slot, |picture| match picture {
            Picture::Ready { texture, .. } => Some(texture.id()),
            Picture::Asked | Picture::Failed => None,
        })
    }

    fn kind_policy(&self, kind: &str) -> EditPolicy {
        self.model
            .kinds
            .get(kind)
            .map_or(EditPolicy::Authored, |view| view.policy)
    }

    fn raster(&self, item: &str, slot: &str) -> Option<Arc<Raster>> {
        self.picture(item, slot, |picture| match picture {
            Picture::Ready { raster, .. } => Some(Arc::clone(raster)),
            Picture::Asked | Picture::Failed => None,
        })
    }

    fn image_size(&self, item: &str, slot: &str) -> Option<[u32; 2]> {
        if slot.is_empty() {
            return self.live.frame(self.panel, item).map(|(_, size)| size);
        }
        self.raster(item, slot)
            .map(|raster| [raster.width, raster.height])
    }

    fn layer_raster(&self, item: &str, slot: &str, layer: &str) -> Option<Arc<Raster>> {
        let print = self
            .cache
            .items()
            .find(|shown| shown.key == item)
            .and_then(|shown| shown.part(slot))
            .and_then(|part| part.working.as_ref())
            .and_then(|working| working.layers.iter().find(|known| known.id == layer))
            .map(|known| known.payload.to_string())?;
        self.media.layer(self.panel, (item, slot, layer), print)
    }

    fn waveform(&self, item: &str, slot: &str, buckets: usize) -> Option<Vec<f32>> {
        self.track(item, slot)?.peaks_in(buckets)
    }

    fn duration_ms(&self, item: &str, slot: &str) -> Option<u64> {
        self.track(item, slot)?.duration_ms
    }

    fn frame(&self, request: &FrameRequest<'_>) -> Option<TextureId> {
        match request.kind {
            SurfaceKind::Preview => self
                .live
                .frame(self.panel, request.source)
                .map(|(texture, _)| texture),
            // A video's still frame at the playhead: its poster, where a
            // scrub is, a thumbnail. Playing, it plays in a webview over
            // the view and nothing is decoded; with no webview, as a
            // slideshow.
            SurfaceKind::Video => request.slot.and_then(|slot| {
                let sha = self.sha(request.source, slot);
                let at = (request.source, slot);
                let pace = match (request.playing, self.web_live) {
                    (false, _) => Pace::Still,
                    (true, true) => Pace::Hidden,
                    (true, false) => Pace::Playing,
                };
                let when = (request.position_ms, pace);
                self.frames.frame(self.panel, at, sha, when)
            }),
            // A model turns and a page runs in a webview over the view's
            // rectangle; with none, the view says what would be there.
            SurfaceKind::Model | SurfaceKind::Web => None,
        }
    }
}

impl PanelHost for UiHost<'_> {
    fn resolve(&self, binding: &Binding, state: &ViewState) -> ModelSlice {
        self.cache.resolve(binding, state)
    }
}

#[cfg(test)]
mod tests;
