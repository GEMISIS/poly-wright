//! Still frames and basic facts from video files, decoded by the operating
//! system's own media stack.
//!
//! - [`probe`] reads a video's length and display size.
//! - [`frame_at`] decodes the frame shown at a time, as straight
//!   (unpremultiplied) RGBA8, optionally scaled down to fit a box.
//! - [`join`] writes several videos, one after another, as one file, cut
//!   to cut: no frame is decoded or re-encoded (a passthrough export).
//! - [`page_count`] and [`page_at`] read a PDF: how many pages it has,
//!   and one page drawn on white paper, as a frame is.
//!
//! All are synchronous and can take a while (a decoder may have to start
//! from the previous keyframe), so call them off any UI thread. Each waits
//! on the system at most [`TIMEOUT`] in all. They keep no frames, only the
//! last few files each thread opened, so scrubbing one video doesn't open
//! it again each time: keep frames you want to show again.
//!
//! # Platforms
//!
//! - **macOS**: AVFoundation (`AVURLAsset` and `AVAssetImageGenerator`),
//!   so every format the system plays works, with the track's preferred
//!   transform applied (a phone video shot upright comes out upright).
//!   CoreGraphics' PDF reader (`CGPDFDocument`) for pages, the one
//!   Preview and PDFKit draw with, a page's own turn applied.
//! - **Everything else**: [`FrameError::Unsupported`], for now. The crate
//!   compiles on every target, so callers need no `cfg` of their own.
//!
//! ```no_run
//! use std::path::Path;
//!
//! let path = Path::new("clip.mp4");
//! let info = media_frames::probe(path)?;
//! let poster = media_frames::frame_at(path, info.duration_ms / 2, Some((320, 180)))?;
//! assert_eq!(poster.rgba.len(), (poster.width * poster.height * 4) as usize);
//! # Ok::<(), media_frames::FrameError>(())
//! ```

use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as backend;

#[cfg(not(target_os = "macos"))]
mod other;
#[cfg(not(target_os = "macos"))]
use other as backend;

/// The longest one [`probe`] or [`frame_at`] may wait on the system, every
/// step together (loading the tracks, generating the image), before it
/// fails with [`FrameError::TimedOut`].
pub const TIMEOUT: Duration = Duration::from_secs(20);

/// The longest one [`join`] may wait on the system, every step together
/// (loading each video, writing the joined file), before it fails with
/// [`FrameError::TimedOut`].
pub const JOIN_TIMEOUT: Duration = Duration::from_secs(90);

/// The most pixels a decoded frame may hold, 8K (8192 by 4320): about
/// 140 MB of RGBA. A bigger frame is a [`FrameError::Decode`], never an
/// allocation that could abort the process; ask for a `max_size`.
pub const MAX_PIXELS: usize = 8192 * 4320;

/// One decoded frame: straight (unpremultiplied) RGBA8, rows top to bottom.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes: red, green, blue, alpha.
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("rgba", &format_args!("{} bytes", self.rgba.len()))
            .finish()
    }
}

/// What [`probe`] reads from a video file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoInfo {
    /// How long it runs, in milliseconds; 0 when the file doesn't say.
    pub duration_ms: u64,
    /// Its display width in pixels, after the track's transform.
    pub width: u32,
    /// Its display height in pixels, after the track's transform.
    pub height: u32,
}

/// Why there is no frame or no [`VideoInfo`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FrameError {
    /// This platform has no backend yet.
    #[error("video frames aren't supported on this platform yet")]
    Unsupported,
    /// There is no file at the path.
    #[error("no file at {}", .0.display())]
    NotFound(PathBuf),
    /// The file has no video track (it may be sound only, or not media).
    #[error("{} has no video in it", .0.display())]
    NoVideo(PathBuf),
    /// The system's decoder failed; its own words.
    #[error("couldn't decode the video: {0}")]
    Decode(String),
    /// Decoding took longer than [`TIMEOUT`].
    #[error("the video took too long to decode")]
    TimedOut,
}

/// The length and display size of the video at `path`.
///
/// # Errors
///
/// [`FrameError::NotFound`] when there is no file, [`FrameError::NoVideo`]
/// when it has no video track, [`FrameError::Decode`] when the system can't
/// read it, [`FrameError::TimedOut`] when it takes longer than [`TIMEOUT`],
/// [`FrameError::Unsupported`] off macOS.
pub fn probe(path: &Path) -> Result<VideoInfo, FrameError> {
    exists(path)?;
    backend::probe(path)
}

/// The frame of the video at `path` shown at `at_ms` milliseconds, scaled
/// down (never up, keeping its aspect ratio) to fit `max_size` as
/// `(width, height)` when given; a 0 side leaves that side unbounded.
///
/// A time past the end gives the last frame.
///
/// # Errors
///
/// As [`probe`], plus [`FrameError::Decode`] when the frame would hold
/// more than [`MAX_PIXELS`].
pub fn frame_at(
    path: &Path,
    at_ms: u64,
    max_size: Option<(u32, u32)>,
) -> Result<Frame, FrameError> {
    exists(path)?;
    backend::frame_at(path, at_ms, max_size)
}

/// What [`join`] wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Joined {
    /// The joined file's length and display size.
    pub info: VideoInfo,
    /// How long each segment it read runs, in ms, in order.
    pub segments_ms: Vec<u64>,
}

/// The videos at `segments`, in their order, written one after another
/// as one file at `out` (QuickTime for a `.mov`, else MPEG-4), cut to cut
/// and never re-encoded: its length and display size, and each segment's
/// length. Every segment's video must be turned one way. With `most_ms`, the
/// joined file stops there: the last segment it reaches is cut short, and
/// any after it are left out. A file already at `out` is replaced.
///
/// # Errors
///
/// [`FrameError::Decode`] with no segments, or when the system can't read
/// one or write the joined file (two segments in formats one file can't
/// hold together, a segment turned otherwise than the first, a folder that
/// isn't there); [`FrameError::NotFound`] for
/// a segment that isn't there, [`FrameError::NoVideo`] for one with no
/// video track, [`FrameError::TimedOut`] past [`JOIN_TIMEOUT`],
/// [`FrameError::Unsupported`] off macOS.
pub fn join(segments: &[PathBuf], out: &Path, most_ms: Option<u64>) -> Result<Joined, FrameError> {
    if segments.is_empty() {
        return Err(FrameError::Decode("there are no videos to join".to_owned()));
    }
    segments.iter().try_for_each(|segment| exists(segment))?;
    backend::join(segments, out, most_ms)
}

/// The most a PDF's page is scaled up from its size in points (72 to the
/// inch) to fill the box asked for: four times is 288 pixels to the inch.
pub const MAX_PAGE_SCALE: f64 = 4.0;

/// How many pages the PDF at `path` has.
///
/// # Errors
///
/// [`FrameError::NotFound`] when there is no file, [`FrameError::Decode`]
/// when it is no PDF the system reads or is locked with a password,
/// [`FrameError::Unsupported`] off macOS.
pub fn page_count(path: &Path) -> Result<u32, FrameError> {
    exists(path)?;
    backend::page_count(path)
}

/// The page `index` (the first is 0) of the PDF at `path`, drawn on white
/// and turned as the page says, scaled to fit `max_size` as `(width,
/// height)` pixels when given (a 0 side leaves that side unbounded; up to
/// [`MAX_PAGE_SCALE`] times the page's size in points, and never past
/// [`MAX_PIXELS`]); with no box, a pixel to the point.
///
/// # Errors
///
/// As [`page_count`], plus [`FrameError::Decode`] for a page the PDF
/// doesn't have.
pub fn page_at(path: &Path, index: u32, max_size: Option<(u32, u32)>) -> Result<Frame, FrameError> {
    exists(path)?;
    backend::page_at(path, index, max_size)
}

/// How a page `width` by `height` points, turned `turned` degrees, is
/// drawn to fit `max_size`: its size as shown in points (the sides
/// swapped by a quarter turn), the scale from points to pixels, and its
/// size in pixels. See [`page_at`] for the rules.
#[cfg(any(target_os = "macos", test))]
fn page_fit(
    (width, height): (f64, f64),
    turned: i32,
    max_size: Option<(u32, u32)>,
) -> ((f64, f64), f64, (usize, usize)) {
    let side = |points: f64| match points.is_finite() && points >= 1.0 {
        true => points,
        false => 1.0,
    };
    let (width, height) = (side(width), side(height));
    let shown = match turned.rem_euclid(180) {
        90 => (height, width),
        _ => (width, height),
    };
    let fit = |asked: u32, points: f64| match asked {
        0 => f64::INFINITY,
        asked => f64::from(asked) / points,
    };
    let asked = match max_size {
        None | Some((0, 0)) => 1.0,
        Some((w, h)) => fit(w, shown.0).min(fit(h, shown.1)),
    };
    // Never more pixels than a frame may hold.
    let most = (MAX_PIXELS as f64 / (shown.0 * shown.1)).sqrt();
    let scale = asked.min(MAX_PAGE_SCALE).min(most);
    let pixels = |points: f64| ((points * scale).floor() as usize).max(1);
    (shown, scale, (pixels(shown.0), pixels(shown.1)))
}

/// What is wrong with asking for page `index` (from 0) of the PDF at
/// `path`, which has `pages`.
#[cfg(any(target_os = "macos", test))]
fn page_missing(path: &Path, index: u32, pages: usize) -> String {
    let has = match pages {
        1 => "1 page".to_owned(),
        pages => format!("{pages} pages"),
    };
    let asked = u64::from(index) + 1;
    format!("{} has {has}; there is no page {asked}", path.display())
}

/// How much of a segment `length_ms` long a join takes when `taken_ms` are
/// joined before it and the joined file stops at `most_ms`: all of it,
/// what is left to the stop, or none once it is reached.
#[cfg(any(target_os = "macos", test))]
fn share(length_ms: u64, taken_ms: u64, most_ms: Option<u64>) -> u64 {
    most_ms.map_or(length_ms, |most| {
        length_ms.min(most.saturating_sub(taken_ms))
    })
}

/// [`FrameError::NotFound`] unless there is a file at `path`.
fn exists(path: &Path) -> Result<(), FrameError> {
    match path.is_file() {
        true => Ok(()),
        false => Err(FrameError::NotFound(path.to_owned())),
    }
}

/// Undo premultiplied alpha in place: each colour channel of a pixel whose
/// alpha is neither 0 nor 255 is divided by it, rounding to nearest.
#[cfg(any(target_os = "macos", test))]
fn unpremultiply(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for channel in &mut pixel[..3] {
            let straight = (u16::from(*channel) * 255 + alpha / 2) / alpha;
            *channel = straight.min(255) as u8;
        }
    }
}

/// Milliseconds from a time as `value / timescale` seconds; 0 for a time
/// that isn't a finite, non-negative number.
#[cfg(any(target_os = "macos", test))]
fn to_ms(value: i64, timescale: i32, finite: bool) -> u64 {
    if !finite || timescale <= 0 || value < 0 {
        return 0;
    }
    let ms = i128::from(value) * 1000 / i128::from(timescale);
    u64::try_from(ms).unwrap_or(u64::MAX)
}

/// The display size of a `width` by `height` picture under the transform
/// whose linear part is `[a, b, c, d]` (a rotation or flip swaps or keeps
/// the sides), rounded to whole pixels.
#[cfg(any(target_os = "macos", test))]
fn transformed(width: f64, height: f64, [a, b, c, d]: [f64; 4]) -> (u32, u32) {
    let w = (a * width + c * height).abs().round();
    let h = (b * width + d * height).abs().round();
    (w as u32, h as u32)
}

/// The time to ask for when `at_ms` is asked of a video `duration_ms`
/// long: past the end there is nothing to show, and the last frame is
/// shown until the end, so just before it. A video that doesn't say how
/// long it is (0) is asked the time itself.
#[cfg(any(target_os = "macos", test))]
fn shown_at(at_ms: u64, duration_ms: u64) -> u64 {
    match duration_ms {
        0 => at_ms,
        duration => at_ms.min(duration - 1),
    }
}

/// The box a frame of a video shown at `size` is fitted to for
/// `max_size`, as the system takes it: no box (all zeros) when nothing
/// bounds it, and otherwise both sides, a 0 side being the video's own,
/// since the system only documents an all-zero box as unbounded.
#[cfg(any(target_os = "macos", test))]
fn bound(max_size: Option<(u32, u32)>, (width, height): (u32, u32)) -> (f64, f64) {
    let side = |asked: u32, shown: u32| match asked {
        0 => f64::from(shown.max(1)),
        asked => f64::from(asked),
    };
    match max_size {
        None | Some((0, 0)) => (0.0, 0.0),
        Some((w, h)) => (side(w, width), side(h, height)),
    }
}

/// How many bytes of RGBA a `width` by `height` frame takes; a
/// [`FrameError::Decode`] when it holds more than [`MAX_PIXELS`].
#[cfg(any(target_os = "macos", test))]
fn rgba_len(width: usize, height: usize) -> Result<usize, FrameError> {
    width
        .checked_mul(height)
        .filter(|pixels| *pixels <= MAX_PIXELS)
        .map(|pixels| pixels * 4)
        .ok_or_else(|| {
            FrameError::Decode(format!(
                "a {width}x{height} frame is over the {MAX_PIXELS} pixel limit"
            ))
        })
}

#[cfg(test)]
mod tests;
