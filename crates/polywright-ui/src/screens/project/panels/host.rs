//! The window's side of a panel's [`PanelHost`]: answers from what the
//! worker sent, never from the disk or the store, so a frame never waits.
//!
//! - **Slices** ([`SliceCache`]). A binding's slice is looked up by its key
//!   ([`slice_key`]). A miss answers [`ModelSlice::Pending`] and asks the
//!   worker for it after the frame; the answer replaces it and the panel
//!   resolves again. The worker pushes a slice again whenever what it shows
//!   changes; each push carries the generation it was read at, and one
//!   older than the slice kept for its key is dropped, so a slice in the
//!   cache is always the newest read. A slice the worker stops keeping
//!   live ([`SliceCache::untracked`]) is dropped too, and asked again
//!   when it is next drawn, so nothing kept here goes stale.
//! - **Pictures** ([`Pictures`]). A picture is asked of the worker once per
//!   item and slot at the fingerprint the newest slice showing the item
//!   has ([`SliceCache::part`]), decoded there, and uploaded here as a
//!   texture; an answer to an older ask is dropped, and a slice that shows
//!   the part with another fingerprint drops the picture, so an edited
//!   picture is asked for again.
//! - **Layers, sounds and videos** ([`Media`]): an image layer's pixels and
//!   a file's length and loudness, asked of the worker the same way, by
//!   fingerprint.
//! - **Videos' still frames** ([`VideoFrames`]): a poster, a scrub
//!   position or a thumbnail, decoded on the worker at the playhead's step.
//! - **Sound** ([`crate::sound::Here`]): where the sound a timeline plays
//!   is, and why one can't be heard.
//! - **Live previews** ([`LiveFrames`]): a running preview's newest frame.
//! - **The model** ([`ModelSnapshot`]): each kind's schema and edit policy,
//!   and the items a ref field can point at, as the worker last sent them.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use eframe::egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use panel_egui::{FrameRequest, PanelHost, SurfaceKind, ViewHost};
use panel_spec::raster::Raster;
use panel_spec::slice::{ModelSlice, SliceItem, SlicePart, ViewState};
use panel_spec::{Action, ActionState, Binding, EditPolicy};
use polywright_core::task::TaskRecord;
use polywright_core::worker::{
    DecodedImage, ModelSnapshot, PanelCommand, SliceRequest, TrackInfo, selections_for, slice_key,
};

use super::frames::{Pace, VideoFrames};
use super::media::{LiveFrames, Media};
use serde_json::Value;

/// The most slices one panel's cache keeps: as many as the worker keeps
/// live for a panel, so one kept here is one the worker still updates.
pub(crate) const MAX_CACHED: usize = 64;

/// How a picture `width` by `height` is sampled, `pixel_art` when its
/// part's spec says it is: the one rule every host of a panel draws by
/// ([`panel_egui::texture::sampling`]).
pub(crate) fn picture_options(width: u32, height: u32, pixel_art: bool) -> TextureOptions {
    panel_egui::texture::sampling([width, height], pixel_art)
}

/// One panel's slices, by key, and what it asks the worker for.
#[derive(Debug, Default)]
pub(crate) struct SliceCache {
    /// Each slice the worker sent, by key, with the generation it was read
    /// at; newest last in `order`.
    slices: BTreeMap<String, (u64, u64, ModelSlice)>,
    /// How many slices have arrived: each kept slice's arrival number,
    /// so the latest of equal generations is known.
    arrivals: u64,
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
        if let Some((_, _, slice)) = self.slices.get(&key) {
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

    /// The worker sent `slices`, read at `generation`. One older than the
    /// slice kept for its key is dropped; an equal one replaces it.
    pub(crate) fn arrived(&mut self, generation: u64, slices: Vec<(String, ModelSlice)>) {
        for (key, slice) in slices {
            self.asked.borrow_mut().remove(&key);
            if self
                .slices
                .get(&key)
                .is_some_and(|(kept, _, _)| *kept > generation)
            {
                continue;
            }
            self.arrivals += 1;
            self.order.retain(|known| known != &key);
            self.order.push(key.clone());
            self.slices.insert(key, (generation, self.arrivals, slice));
        }
        while self.order.len() > MAX_CACHED {
            let oldest = self.order.remove(0);
            self.slices.remove(&oldest);
        }
    }

    /// The worker no longer keeps `keys` live: drop them, so they are
    /// asked for again when next drawn. Whether any was here.
    pub(crate) fn untracked(&mut self, keys: &[String]) -> bool {
        let mut dropped = false;
        for key in keys {
            self.asked.borrow_mut().remove(key);
            dropped |= self.slices.remove(key).is_some();
            self.order.retain(|known| known != key);
        }
        dropped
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
        self.part(item, slot).and_then(|part| part.path.clone())
    }

    /// `item` as the newest slice showing it has it: the one read at the
    /// highest generation, the latest to arrive among equals. Every
    /// question about an item's parts reads this one copy, so two cached
    /// slices showing it at different fingerprints never disagree.
    pub(crate) fn item(&self, item: &str) -> Option<&SliceItem> {
        self.slices
            .values()
            .filter_map(|(generation, arrival, slice)| {
                let shown = shown_in(slice).find(|shown| shown.key == item)?;
                Some(((*generation, *arrival), shown))
            })
            .max_by_key(|(newness, _)| *newness)
            .map(|(_, shown)| shown)
    }

    /// The part in `slot` of `item` that media views show (its picture,
    /// not an index kept beside it), as [`SliceCache::item`] has it.
    pub(crate) fn part(&self, item: &str, slot: &str) -> Option<&SlicePart> {
        self.item(item)?.media_part(slot)
    }
}

/// The items `slice` shows.
fn shown_in(slice: &ModelSlice) -> impl Iterator<Item = &SliceItem> {
    let items: Vec<&SliceItem> = match slice {
        ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => vec![item],
        ModelSlice::Collection { items } => items.iter().collect(),
        _ => Vec::new(),
    };
    items.into_iter()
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
    /// The worker could not load it, with its reason, in its words.
    Failed(String),
}

/// Each picture by item and slot, with the fingerprint it was asked at.
type Kept = BTreeMap<(String, String), (Option<String>, Picture)>;

/// One panel's pictures, by item and slot.
#[derive(Default)]
pub(crate) struct Pictures {
    /// Each picture, with the fingerprint it was asked at.
    pictures: RefCell<Kept>,
    /// What to ask for after the frame: item, slot, fingerprint.
    wanted: RefCell<Vec<(String, String, Option<String>)>>,
    /// The pictures whose part's spec makes them pixel art, by item and
    /// slot ([`Pictures::told`]): uploaded to keep their hard edges.
    pixel_art: BTreeSet<(String, String)>,
}

impl Pictures {
    /// The picture in `slot` of `item`, about to arrive, is pixel art by
    /// its part's spec as `shown` has it (the item as the newest slice
    /// shows it; `None` leaves it to its size).
    pub(crate) fn told(&mut self, item: &str, slot: &str, shown: Option<&SliceItem>) {
        if shown.is_some_and(|shown| panel_egui::texture::pixel_art(shown, slot)) {
            self.pixel_art.insert((item.to_owned(), slot.to_owned()));
        }
    }

    /// The worker decoded the picture in `slot` of `item` asked at `sha`,
    /// or could not. An answer to an ask at another fingerprint than the
    /// one waited on is an older one, and is dropped.
    pub(crate) fn arrived(
        &mut self,
        egui: &Context,
        (item, slot, sha): (&str, &str, Option<&str>),
        picture: Result<DecodedImage, String>,
    ) {
        let mut pictures = self.pictures.borrow_mut();
        let Some((asked, entry)) = pictures.get_mut(&(item.to_owned(), slot.to_owned())) else {
            return;
        };
        if asked.as_deref() != sha {
            return;
        }
        let ready = picture.and_then(|image| {
            let raster = Raster::from_rgba(image.width, image.height, &image.rgba)
                .ok_or_else(|| "Its pixels don't fit its size.".to_owned())?;
            Ok((image, raster))
        });
        *entry = match ready {
            Ok((image, raster)) => {
                let size = [image.width as usize, image.height as usize];
                let pixels = ColorImage::from_rgba_unmultiplied(size, &image.rgba);
                let name = format!("panel-picture:{item}#{slot}");
                let crisp = self.pixel_art.contains(&(item.to_owned(), slot.to_owned()));
                let options = picture_options(image.width, image.height, crisp);
                let texture = panel_egui::texture::load(egui, name, pixels, options);
                Picture::Ready {
                    texture,
                    raster: Arc::new(raster),
                }
            }
            Err(why) => Picture::Failed(why),
        };
    }

    /// Forget the pictures whose part the newest slice showing their item
    /// ([`SliceCache::part`]) has at another fingerprint than the one they
    /// were asked at, and the ones that failed whenever a slice shows their
    /// item (a file read mid-write fails once and is fine a moment later):
    /// each is asked again, at the rate the model changes and never per
    /// frame. A picture no slice shows is kept.
    pub(crate) fn follow(&mut self, cache: &SliceCache) {
        self.pictures
            .borrow_mut()
            .retain(|(item, slot), (sha, picture)| {
                let shown = cache.item(item).is_some();
                if shown && matches!(picture, Picture::Failed(_)) {
                    return false;
                }
                cache
                    .part(item, slot)
                    .is_none_or(|part| part.sha256 == *sha)
            });
    }

    /// Why the picture in `slot` of `item` failed, when it has: only looks,
    /// and asks for nothing (a picture never asked for has not failed).
    fn failure(&self, item: &str, slot: &str) -> Option<String> {
        match self
            .pictures
            .borrow()
            .get(&(item.to_owned(), slot.to_owned()))
        {
            Some((_, Picture::Failed(why))) => Some(why.clone()),
            _ => None,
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
            self.wanted.borrow_mut().push((at.0, at.1, sha.clone()));
            (sha, Picture::Asked)
        });
        f(picture)
    }

    /// What to ask the worker for, for the panel `panel`.
    pub(crate) fn take_wanted(&self, panel: &str) -> Vec<PanelCommand> {
        std::mem::take(&mut *self.wanted.borrow_mut())
            .into_iter()
            .map(|(item, slot, sha256)| PanelCommand::LoadPicture {
                panel: panel.to_owned(),
                item,
                slot,
                sha256,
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
    /// Where its buttons' work stands, as shown this frame.
    pub(crate) actions: &'a [Action],
    /// Every task, as the worker last told them: where each agent stands.
    pub(crate) tasks: &'a [TaskRecord],
    /// What its timelines hear of the sound they play.
    pub(crate) sound: crate::sound::Here,
}

impl UiHost<'_> {
    /// The fingerprint of the part in `slot` of `item`, as the newest
    /// slice showing it has it.
    fn sha(&self, item: &str, slot: &str) -> Option<String> {
        self.cache
            .part(item, slot)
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

    /// The agent `agent`'s newest task as this panel tells it: one that
    /// failed about items the panel shows none of is another panel's
    /// ([`polywright_core::task::newest_task_shown`]).
    fn newest_here(&self, agent: &str) -> Option<&TaskRecord> {
        let shows = |key: &str| self.cache.item(key).is_some();
        polywright_core::task::newest_task_shown(self.tasks, agent, &shows)
    }

    /// The timeline of the file in `slot` of `item`.
    fn track(&self, item: &str, slot: &str) -> Option<TrackInfo> {
        self.media
            .track(self.panel, item, slot, self.sha(item, slot))
    }
}

impl ViewHost for UiHost<'_> {
    fn actions(&self) -> &[Action] {
        self.actions
    }

    fn agent_state(&self, agent: &str) -> Option<ActionState> {
        self.newest_here(agent)
            .map(|task| task.status.action_state())
    }

    fn agent_last_task(&self, agent: &str) -> Option<String> {
        self.newest_here(agent).map(|task| task.title.clone())
    }

    fn agent_unavailable(&self, agent: &str) -> Option<String> {
        self.model.unavailable.get(agent).cloned()
    }

    fn command_unavailable(&self, command: &str) -> Option<String> {
        self.model.unavailable.get(command).cloned()
    }

    fn kind_schema(&self, kind: &str) -> Option<Value> {
        self.model.kinds.get(kind)?.schema.clone()
    }

    fn kind_extends(&self, kind: &str) -> Option<String> {
        self.model.kinds.get(kind)?.extends.clone()
    }

    fn pickable(
        &self,
        kind: &str,
        filter: &serde_json::Map<String, Value>,
    ) -> std::sync::Arc<Vec<panel_spec::Pick>> {
        self.model.pickable.picks(kind, filter)
    }

    fn pick_misfit(
        &self,
        kind: &str,
        filter: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Option<String> {
        self.model.pickable.misfit(kind, filter, key)
    }

    fn image(&self, item: &str, slot: &str, _max_side: u32) -> Option<TextureId> {
        self.picture(item, slot, |picture| match picture {
            Picture::Ready { texture, .. } => Some(texture.id()),
            Picture::Asked | Picture::Failed(_) => None,
        })
    }

    fn image_failure(&self, item: &str, slot: &str) -> Option<String> {
        self.pictures.failure(item, slot)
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
            Picture::Asked | Picture::Failed(_) => None,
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
            .part(item, slot)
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

    fn frames_failed(&self, item: &str, slot: &str) -> bool {
        // A live web view plays the video whatever the decoder says.
        !self.web_live && self.frames.failed((item, slot))
    }

    fn heard(&self, instance: &str) -> Option<panel_egui::Heard> {
        self.sound.heard.get(instance).copied()
    }

    fn playback_note(&self, instance: &str) -> Option<String> {
        self.sound.notes.get(instance).cloned()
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
