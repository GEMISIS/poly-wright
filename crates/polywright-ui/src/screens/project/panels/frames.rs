//! Videos' still frames, as the window has them: a `view.video`'s poster
//! and scrub position, a gallery's thumbnail.
//!
//! - **Steps.** The playhead is rounded down to a whole [`STEP_MS`], so a
//!   scrub asks for a few frames rather than one per millisecond, and the
//!   worker's cache, keyed by the same times, answers again.
//! - **Asking.** A frame not here yet is asked of the worker after the
//!   frame (the decode happens there), at most [`MAX_ASKED`] at a time per
//!   video, so a fast scrub doesn't queue a decode per step: the next
//!   frame drawn asks for where the playhead is then.
//! - **Playing.** A video playing in a webview over the view decodes
//!   nothing ([`Pace::Hidden`]); with no webview it plays as a slideshow,
//!   a frame per [`PLAYING_STEP_MS`], one asked at a time
//!   ([`Pace::Playing`]).
//! - **Showing.** Until the frame at the step arrives, the nearest one
//!   that did shows, so a scrub never flashes empty.
//! - **Keeping.** Each video keeps its [`MAX_KEPT`] frames nearest the
//!   last arrival, with the fingerprint they were asked at; a slice that
//!   shows another fingerprint starts the video over. A video that fails
//!   to decode is not asked again until its fingerprint changes.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BTreeMap;

use eframe::egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use polywright_core::worker::{DecodedImage, PanelCommand};

/// The playhead's step, in milliseconds.
pub(crate) const STEP_MS: u64 = 100;

/// The playhead's step while a video plays with no webview to play it: a
/// slideshow of at most one frame per step, never a decode per frame.
pub(crate) const PLAYING_STEP_MS: u64 = 500;

/// How a view wants a video's frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pace {
    /// Paused or scrubbing: the frame at each [`STEP_MS`].
    Still,
    /// Playing here: one at each [`PLAYING_STEP_MS`], one asked at a time.
    Playing,
    /// Playing in a webview over the view: nothing decoded, the frames
    /// here shown as they are.
    Hidden,
}

/// The most frames asked of the worker at a time, per video.
pub(crate) const MAX_ASKED: usize = 2;

/// The most frames kept, per video.
pub(crate) const MAX_KEPT: usize = 24;

/// One frame, as the window has it.
enum Shot {
    /// Asked for, not here yet.
    Asked,
    /// Uploaded.
    Ready(TextureHandle),
}

/// One video's frames, by step.
#[derive(Default)]
struct Clip {
    /// The fingerprint they were asked at.
    sha: Option<String>,
    /// Each step's frame.
    shots: BTreeMap<u64, Shot>,
    /// Whether the worker couldn't decode it.
    failed: bool,
    /// Whether a frame of it was ever decoded: it can be shown then, one
    /// step failing or not.
    decoded: bool,
}

impl Clip {
    /// How many frames are asked and not here.
    fn asked(&self) -> usize {
        self.shots
            .values()
            .filter(|shot| matches!(shot, Shot::Asked))
            .count()
    }

    /// The frame here nearest `step`.
    fn nearest(&self, step: u64) -> Option<TextureId> {
        self.shots
            .iter()
            .filter_map(|(at, shot)| match shot {
                Shot::Ready(texture) => Some((at.abs_diff(step), texture.id())),
                Shot::Asked => None,
            })
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, texture)| texture)
    }

    /// Let go of the frames here farthest from `step`, past [`MAX_KEPT`].
    fn trim(&mut self, step: u64) {
        let over = self.shots.len().saturating_sub(MAX_KEPT);
        let mut here: Vec<u64> = self
            .shots
            .iter()
            .filter(|(_, shot)| matches!(shot, Shot::Ready(_)))
            .map(|(at, _)| *at)
            .collect();
        here.sort_by_key(|at| Reverse(at.abs_diff(step)));
        for at in here.into_iter().take(over) {
            self.shots.remove(&at);
        }
    }
}

/// One panel's videos' frames, by item and slot.
#[derive(Default)]
pub(crate) struct VideoFrames {
    /// Each video's frames.
    clips: RefCell<BTreeMap<(String, String), Clip>>,
    /// What to ask for after the frame.
    wanted: RefCell<Vec<PanelCommand>>,
}

impl VideoFrames {
    /// The frame `at_ms` into the video in `slot` of `item`, fingerprinted
    /// `sha`, at `pace`, or the nearest one here while it is asked for.
    pub(crate) fn frame(
        &self,
        panel: &str,
        (item, slot): (&str, &str),
        sha: Option<String>,
        (at_ms, pace): (u64, Pace),
    ) -> Option<TextureId> {
        let (every, most) = match pace {
            Pace::Playing => (PLAYING_STEP_MS, 1),
            Pace::Still | Pace::Hidden => (STEP_MS, MAX_ASKED),
        };
        let step = at_ms / every * every;
        let mut clips = self.clips.borrow_mut();
        let clip = clips.entry((item.to_owned(), slot.to_owned())).or_default();
        if clip.sha != sha {
            *clip = Clip {
                sha,
                ..Clip::default()
            };
        }
        let wants = pace != Pace::Hidden && !clip.failed;
        if wants && !clip.shots.contains_key(&step) && clip.asked() < most {
            clip.shots.insert(step, Shot::Asked);
            self.wanted.borrow_mut().push(PanelCommand::LoadFrame {
                panel: panel.to_owned(),
                item: item.to_owned(),
                slot: slot.to_owned(),
                at_ms: step,
                sha256: clip.sha.clone(),
            });
        }
        clip.nearest(step)
    }

    /// The worker decoded the frame `at_ms` into the video in `slot` of
    /// `item` asked at `sha`, or couldn't. An answer for another
    /// fingerprint than the clip's is an older one, and is dropped, as is
    /// one for a frame not waited on. Returns whether it was taken.
    pub(crate) fn arrived(
        &self,
        egui: &Context,
        (item, slot, sha): (&str, &str, Option<&str>),
        at_ms: u64,
        picture: Result<DecodedImage, String>,
    ) -> bool {
        let mut clips = self.clips.borrow_mut();
        let Some(clip) = clips.get_mut(&(item.to_owned(), slot.to_owned())) else {
            return false;
        };
        if clip.sha.as_deref() != sha || !matches!(clip.shots.get(&at_ms), Some(Shot::Asked)) {
            return false;
        }
        let image = picture.ok().filter(|image| {
            image.width > 0 && image.rgba.len() == image.width as usize * image.height as usize * 4
        });
        match image {
            Some(image) => {
                let size = [image.width as usize, image.height as usize];
                let pixels = ColorImage::from_rgba_unmultiplied(size, &image.rgba);
                let name = format!("panel-frame:{item}#{slot}@{at_ms}");
                let texture = panel_egui::texture::load(egui, name, pixels, TextureOptions::LINEAR);
                clip.shots.insert(at_ms, Shot::Ready(texture));
                clip.decoded = true;
                clip.trim(at_ms);
            }
            None => {
                clip.shots.remove(&at_ms);
                clip.failed = true;
            }
        }
        true
    }

    /// Whether the worker answered for the video in `slot` of `item` and
    /// no frame of it was ever decoded: one that showed a frame and then
    /// failed a step can still be shown.
    pub(crate) fn failed(&self, (item, slot): (&str, &str)) -> bool {
        let clips = self.clips.borrow();
        let clip = clips.get(&(item.to_owned(), slot.to_owned()));
        clip.is_some_and(|clip| clip.failed && !clip.decoded)
    }

    /// What to ask the worker for.
    pub(crate) fn take_wanted(&self) -> Vec<PanelCommand> {
        std::mem::take(&mut *self.wanted.borrow_mut())
    }
}

#[cfg(test)]
mod tests;
