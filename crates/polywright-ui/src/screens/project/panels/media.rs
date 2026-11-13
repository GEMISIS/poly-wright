//! What a panel's media views draw besides pictures, as the window has it:
//! working copies' image layers and sounds' and videos' timelines
//! ([`Media`]), and live previews' frames ([`LiveFrames`]).
//!
//! - **Layers and tracks** follow the pictures' pattern: the first ask
//!   answers `None` and asks the worker after the frame (decoding and file
//!   reads happen there); the answer is kept with the fingerprint it was
//!   asked at, and a slice showing another fingerprint asks again.
//! - **Sound.** The file the worker read for a timeline, when it has
//!   sound, is what its Play plays ([`listen`], [`crate::sound`]).
//! - **Previews.** The worker shares the project's live views
//!   ([`SurfaceRegistry`]) and says which surface each preview of a panel
//!   shows. A preview's newest frame is copied from its board (only ever
//!   `try_lock`ed: while the hub writes it the last frame shows, and the
//!   window draws again) into a texture, and reported on screen once the
//!   panel drew, so the app is paced to what is shown.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::Arc;

use eframe::egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use panel_egui::{FrameOutput, SurfaceKind};
use panel_spec::raster::Raster;
use panel_spec::slice::ViewState;
use pipeui_surface::SurfaceRegistry;
use polywright_core::worker::{DecodedImage, PanelCommand, TrackInfo};

use crate::sound::{Has, Place, Sound};

/// One thing asked of the worker, as the window has it.
#[derive(Debug, Clone)]
enum Loaded<T> {
    /// Asked for, not here yet.
    Asked,
    /// Here.
    Ready(T),
    /// The worker couldn't.
    Failed,
}

impl<T: Clone> Loaded<T> {
    /// What is here, if anything.
    fn ready(&self) -> Option<T> {
        match self {
            Self::Ready(value) => Some(value.clone()),
            Self::Asked | Self::Failed => None,
        }
    }
}

/// A layer's place: item, slot, layer.
type LayerAt = (String, String, String);

/// Each layer's pixels, with the payload fingerprint they were asked at.
type Layers = BTreeMap<LayerAt, (String, Loaded<Arc<Raster>>)>;

/// Each file's timeline by item and slot, with the fingerprint it was
/// asked at.
type Tracks = BTreeMap<(String, String), (Option<String>, Loaded<TrackInfo>)>;

/// One panel's layers and tracks, each with the fingerprint it was asked
/// at.
#[derive(Debug, Default)]
pub(crate) struct Media {
    /// Each image layer's pixels.
    layers: RefCell<Layers>,
    /// Each sound's or video's timeline, by item and slot.
    tracks: RefCell<Tracks>,
    /// What to ask for after the frame.
    wanted: RefCell<Vec<PanelCommand>>,
}

impl Media {
    /// The pixels of the layer `layer` of `item`'s working copy of `slot`,
    /// whose payload is fingerprinted `print`; asked for when there are
    /// none at that fingerprint.
    pub(crate) fn layer(
        &self,
        panel: &str,
        (item, slot, layer): (&str, &str, &str),
        print: String,
    ) -> Option<Arc<Raster>> {
        let at = (item.to_owned(), slot.to_owned(), layer.to_owned());
        let mut layers = self.layers.borrow_mut();
        let fresh = layers.get(&at).is_none_or(|(had, _)| *had != print);
        if fresh {
            layers.insert(at.clone(), (print, Loaded::Asked));
            self.wanted.borrow_mut().push(PanelCommand::LoadLayer {
                panel: panel.to_owned(),
                item: at.0,
                slot: at.1,
                layer: at.2,
            });
            return None;
        }
        layers.get(&at).and_then(|(_, loaded)| loaded.ready())
    }

    /// The worker decoded the layer `layer`, or couldn't.
    pub(crate) fn layer_arrived(
        &self,
        (item, slot, layer): (&str, &str, &str),
        picture: Result<DecodedImage, String>,
    ) {
        let at = (item.to_owned(), slot.to_owned(), layer.to_owned());
        if let Some((_, loaded)) = self.layers.borrow_mut().get_mut(&at) {
            *loaded = picture
                .ok()
                .and_then(|image| Raster::from_rgba(image.width, image.height, &image.rgba))
                .map_or(Loaded::Failed, |raster| Loaded::Ready(Arc::new(raster)));
        }
    }

    /// The timeline of the file in `slot` of `item`, fingerprinted `sha`;
    /// asked for when there is none at that fingerprint.
    pub(crate) fn track(
        &self,
        panel: &str,
        item: &str,
        slot: &str,
        sha: Option<String>,
    ) -> Option<TrackInfo> {
        let at = (item.to_owned(), slot.to_owned());
        let mut tracks = self.tracks.borrow_mut();
        let fresh = tracks.get(&at).is_none_or(|(had, _)| *had != sha);
        if fresh {
            tracks.insert(at.clone(), (sha.clone(), Loaded::Asked));
            self.wanted.borrow_mut().push(PanelCommand::LoadTrack {
                panel: panel.to_owned(),
                item: at.0,
                slot: at.1,
                sha256: sha,
            });
            return None;
        }
        tracks.get(&at).and_then(|(_, loaded)| loaded.ready())
    }

    /// The worker read the file in `slot` of `item` asked at `sha`, or
    /// couldn't. An answer to an ask at another fingerprint than the one
    /// kept is an older one, and is dropped.
    pub(crate) fn track_arrived(
        &self,
        (item, slot, sha): (&str, &str, Option<&str>),
        track: Result<TrackInfo, String>,
    ) {
        let at = (item.to_owned(), slot.to_owned());
        if let Some((asked, loaded)) = self.tracks.borrow_mut().get_mut(&at)
            && asked.as_deref() == sha
        {
            *loaded = track.map_or(Loaded::Failed, Loaded::Ready);
        }
    }

    /// What the timeline of `slot` of `item` has to play, as the worker
    /// read it: its file's sound (what Play plays), none, or not known
    /// while the worker reads it. Only looks; never asks.
    pub(crate) fn sound_of(&self, item: &str, slot: &str) -> Has {
        // A timeline drawn has asked for its file, so it is always kept.
        let tracks = self.tracks.borrow();
        let kept = tracks.get(&(item.to_owned(), slot.to_owned()));
        kept.map_or(Has::Unknown, |(print, loaded)| match loaded {
            Loaded::Ready(track) => track.sound.clone().map_or(Has::Silent, |path| {
                Has::Sound(Sound {
                    path,
                    print: print.clone(),
                })
            }),
            Loaded::Asked => Has::Unknown,
            Loaded::Failed => Has::Silent,
        })
    }

    /// What to ask the worker for.
    pub(crate) fn take_wanted(&self) -> Vec<PanelCommand> {
        std::mem::take(&mut *self.wanted.borrow_mut())
    }
}

/// Say which timelines a frame drew at `place` (a panel, the file page),
/// with their saved playheads in `state`, and the file each plays, from
/// `media`. A video playing in a live web view (`web_live`) is heard
/// there, so it has none here.
pub(crate) fn listen(
    egui: &Context,
    place: &Place,
    out: &FrameOutput,
    state: &ViewState,
    (media, web_live): (&Media, bool),
) {
    for shown in &out.sounds {
        let in_web = web_live
            && out.surfaces.iter().any(|surface| {
                surface.kind == SurfaceKind::Video && surface.component == shown.component
            });
        let has = match in_web {
            true => Has::Silent,
            false => media.sound_of(&shown.item, &shown.slot),
        };
        let saved = state
            .playback
            .get(&shown.component)
            .copied()
            .unwrap_or_default();
        // The last gesture on it this frame is what it does.
        let press = out
            .presses
            .iter()
            .rfind(|press| press.component == shown.component)
            .map(|press| press.press);
        let owner = (place.clone(), shown.component.clone());
        crate::sound::drawn(
            egui,
            crate::sound::Drawn {
                owner,
                saved,
                has,
                press,
            },
        );
    }
}

/// One preview's frame, as the window shows it.
struct Mirror {
    /// Its texture.
    texture: TextureHandle,
    /// Its size in pixels.
    size: [u32; 2],
    /// The newest frame shown, not yet reported on screen.
    unshown: Option<u64>,
}

/// The window's live previews: the worker's views, which surface each
/// panel's previews show, and each surface's frame.
#[derive(Default)]
pub(crate) struct LiveFrames {
    /// The worker's views, once it shared them.
    registry: Option<Arc<SurfaceRegistry>>,
    /// Each preview's surface, by panel and what it shows.
    shown: BTreeMap<(String, String), String>,
    /// Each surface's frame.
    mirrors: RefCell<BTreeMap<String, Mirror>>,
    /// The window, to upload frames into and to draw again.
    egui: Option<Context>,
}

impl LiveFrames {
    /// The worker's views, and which surface each preview shows, as the
    /// window knows them now; frames of surfaces gone are let go.
    pub(crate) fn sync(
        &mut self,
        egui: &Context,
        registry: Option<Arc<SurfaceRegistry>>,
        shown: &BTreeMap<(String, String), String>,
    ) {
        self.egui = Some(egui.clone());
        self.registry = registry;
        self.shown.clone_from(shown);
        let open: Vec<&String> = shown.values().collect();
        self.mirrors
            .borrow_mut()
            .retain(|surface, _| open.contains(&surface));
    }

    /// The newest frame of the preview of `source` on the panel `panel`,
    /// with its size, when it is running and has drawn one.
    pub(crate) fn frame(&self, panel: &str, source: &str) -> Option<(TextureId, [u32; 2])> {
        let surface = self.shown.get(&(panel.to_owned(), source.to_owned()))?;
        self.refresh(surface);
        let mirrors = self.mirrors.borrow();
        let mirror = mirrors.get(surface)?;
        Some((mirror.texture.id(), mirror.size))
    }

    /// Bring `surface`'s texture up to its newest frame, if the registry
    /// and the board are free; else ask to draw again.
    fn refresh(&self, surface: &str) {
        let (Some(registry), Some(egui)) = (&self.registry, &self.egui) else {
            return;
        };
        let Some(live) = registry.get(surface) else {
            egui.request_repaint();
            return;
        };
        let Some(canvas) = live.board().try_lock() else {
            egui.request_repaint();
            return;
        };
        let Some(ready) = live.take_frame() else {
            return;
        };
        let size = [canvas.width, canvas.height];
        let pixels = [size[0] as usize, size[1] as usize];
        let image = ColorImage::from_rgba_unmultiplied(pixels, &canvas.rgba);
        drop(canvas);
        match self.mirrors.borrow_mut().entry(surface.to_owned()) {
            Entry::Occupied(mut kept) => {
                let mirror = kept.get_mut();
                mirror.texture.set(image, TextureOptions::LINEAR);
                mirror.size = size;
                mirror.unshown = Some(ready.seq);
            }
            Entry::Vacant(slot) => {
                let name = format!("panel-preview:{surface}");
                slot.insert(Mirror {
                    texture: egui.load_texture(name, image, TextureOptions::LINEAR),
                    size,
                    unshown: Some(ready.seq),
                });
            }
        }
    }

    /// The window drew: report each frame it showed as on screen.
    pub(crate) fn presented(&self) {
        let Some(registry) = &self.registry else {
            return;
        };
        for (surface, mirror) in self.mirrors.borrow_mut().iter_mut() {
            let shown = mirror.unshown.take();
            if let (Some(seq), Some(live)) = (shown, registry.get(surface)) {
                live.post_presented(seq);
            }
        }
    }
}

#[cfg(test)]
mod tests;
