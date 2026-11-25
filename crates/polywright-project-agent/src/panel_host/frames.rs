//! Videos' still frames for panels' views (a poster, a scrub position, a
//! gallery's thumbnail), decoded here through [`media_frames`] so the UI
//! never waits on a decoder.
//!
//! A paged document (a PDF) is read the same way, as a timeline of its
//! pages, [`PAGE_MS`] each: its frame at a page's time is that page,
//! drawn ([`decode`]).
//!
//! The UI asks at whole steps of its playhead, so the same few times come
//! back; the last [`MAX_KEPT`] frames are kept by the file's fingerprint
//! (its path, length and modification time) and the time, so an edited
//! file is decoded again and a thumbnail and a poster at the same time
//! share one decode. The lock is only held to look up and to keep, never
//! while decoding.

use std::collections::VecDeque;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use media_frames::{Frame, FrameError};
use panel_spec::address::PAGE_MS;
use polywright_context::Store;
use polywright_core::project_file;
use polywright_core::worker::{DecodedImage, VIDEO_NOT_HERE};

use super::lock;
use super::track::part_path;

/// The longest side of a decoded frame, in pixels: enough for a poster on
/// a Retina screen, small enough to keep a few.
pub(crate) const MAX_SIDE: u32 = 1280;

/// The most frames kept.
pub(crate) const MAX_KEPT: usize = 32;

/// How a frame is decoded: [`media_frames::frame_at`], or a test's fake.
pub(crate) type Decode =
    dyn Fn(&Path, u64, Option<(u32, u32)>) -> Result<Frame, FrameError> + Send + Sync;

/// A file as it was when a frame of it was decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Print {
    /// Where it is.
    path: PathBuf,
    /// How long it was.
    len: u64,
    /// When it was last changed, where the OS says.
    modified: Option<SystemTime>,
}

/// The frames kept, newest last, by fingerprint and time.
pub(crate) struct Frames {
    /// Each frame with the file and time it was decoded at.
    kept: Mutex<VecDeque<((Print, u64), DecodedImage)>>,
    /// The decoder.
    decode: Box<Decode>,
}

impl Default for Frames {
    fn default() -> Self {
        Self::with(Box::new(decode))
    }
}

/// The ending of a paged document's name PolyWright draws the pages of.
pub(crate) const PAGED: &str = "pdf";

/// Whether the file at `path` is a paged document, by its name.
pub(crate) fn is_paged(path: &Path) -> bool {
    let ending = path.extension().and_then(|ending| ending.to_str());
    ending.is_some_and(|ending| ending.eq_ignore_ascii_case(PAGED))
}

/// The frame `at_ms` into the file at `path`, fitted to `max`: a paged
/// document's page (the one at that time, [`PAGE_MS`] a page), any other
/// file's video frame.
pub(crate) fn decode(
    path: &Path,
    at_ms: u64,
    max: Option<(u32, u32)>,
) -> Result<Frame, FrameError> {
    match is_paged(path) {
        true => {
            let page = u32::try_from(at_ms / PAGE_MS).unwrap_or(u32::MAX);
            media_frames::page_at(path, page, max)
        }
        false => media_frames::frame_at(path, at_ms, max),
    }
}

impl Frames {
    /// Frames decoded by `decode`.
    pub(crate) fn with(decode: Box<Decode>) -> Self {
        Self {
            kept: Mutex::default(),
            decode,
        }
    }

    /// The frame `at_ms` into the video in `slot` of the item `item` in
    /// `store`, in the project at `root`; or why there is none.
    pub(crate) fn load(
        &self,
        root: &Path,
        store: &Store,
        item: &str,
        slot: &str,
        at_ms: u64,
    ) -> Result<DecodedImage, String> {
        let path = part_path(root, store, item, slot)?;
        self.load_path(root, &path, at_ms)
            .map_err(|(why, there)| match there {
                true => why,
                false => format!("{item}'s {slot} isn't made yet."),
            })
    }

    /// The frame `at_ms` into the video at `path` in the project at
    /// `root`; or why there is none, and whether the file is there (a path
    /// that isn't a place in the project is not).
    pub(crate) fn load_path(
        &self,
        root: &Path,
        path: &str,
        at_ms: u64,
    ) -> Result<DecodedImage, (String, bool)> {
        let full = project_file::contained(root, path).map_err(|why| (why, false))?;
        let meta = std::fs::metadata(&full).ok();
        let key = (
            Print {
                len: meta.as_ref().map_or(0, Metadata::len),
                modified: meta.and_then(|meta| meta.modified().ok()),
                path: full,
            },
            at_ms,
        );
        if let Some((_, kept)) = lock(&self.kept).iter().find(|(at, _)| *at == key) {
            return Ok(kept.clone());
        }
        let frame = (self.decode)(&key.0.path, at_ms, Some((MAX_SIDE, MAX_SIDE)))
            .map_err(|error| (frame_error(path, &error), true))?;
        let image = DecodedImage {
            width: frame.width,
            height: frame.height,
            rgba: frame.rgba.into(),
        };
        let mut kept = lock(&self.kept);
        kept.push_back((key, image.clone()));
        if kept.len() > MAX_KEPT {
            kept.pop_front();
        }
        Ok(image)
    }
}

/// Why a frame of the video at `path` couldn't be decoded, in words for
/// the user: a build that reads no video frames says so plainly, since the
/// file itself may be fine.
pub(crate) fn frame_error(path: &str, error: &FrameError) -> String {
    match error {
        FrameError::Unsupported => VIDEO_NOT_HERE.to_owned(),
        other => format!("{path}: {other}"),
    }
}

#[cfg(test)]
mod tests;
