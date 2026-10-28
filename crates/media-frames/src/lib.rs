//! Still frames and basic facts from video files, decoded by the operating
//! system's own media stack.
//!
//! - [`probe`] reads a video's length and display size.
//! - [`frame_at`] decodes the frame shown at a time, as straight
//!   (unpremultiplied) RGBA8, optionally scaled down to fit a box.
//!
//! Both are synchronous and can take a while (a decoder may have to start
//! from the previous keyframe), so call them off any UI thread. They do no
//! caching: keep frames you want to show again.
//!
//! # Platforms
//!
//! - **macOS**: AVFoundation (`AVURLAsset` and `AVAssetImageGenerator`),
//!   so every format the system plays works, with the track's preferred
//!   transform applied (a phone video shot upright comes out upright).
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

/// The longest one step of a decode (loading the tracks, generating the
/// image) may take before it fails with [`FrameError::TimedOut`].
pub const TIMEOUT: Duration = Duration::from_secs(20);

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
    /// A step took longer than [`TIMEOUT`].
    #[error("the video took too long to decode")]
    TimedOut,
}

/// The length and display size of the video at `path`.
///
/// # Errors
///
/// [`FrameError::NotFound`] when there is no file, [`FrameError::NoVideo`]
/// when it has no video track, [`FrameError::Decode`] when the system can't
/// read it, [`FrameError::Unsupported`] off macOS.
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
/// As [`probe`], plus [`FrameError::TimedOut`] when decoding takes longer
/// than [`TIMEOUT`].
pub fn frame_at(
    path: &Path,
    at_ms: u64,
    max_size: Option<(u32, u32)>,
) -> Result<Frame, FrameError> {
    exists(path)?;
    backend::frame_at(path, at_ms, max_size)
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

#[cfg(test)]
mod tests;
