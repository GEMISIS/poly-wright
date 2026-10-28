//! The macOS backend: AVFoundation. The crate's only `unsafe` code.
//!
//! - **Opening.** An `AVURLAsset` for the file; its video tracks are loaded
//!   with `loadTracksWithMediaType:completionHandler:` (the synchronous
//!   `tracksWithMediaType:` is deprecated) and the first one's natural size
//!   and preferred transform read inside the handler, so nothing that isn't
//!   `Send` crosses threads.
//! - **Frames.** An `AVAssetImageGenerator` that applies the track's
//!   transform, with small tolerances, is asked for one `CGImage` with
//!   `generateCGImageAsynchronouslyForTime:completionHandler:`; the handler
//!   draws it into a CoreGraphics bitmap context over a buffer this side
//!   owns, as premultiplied RGBA8 in sRGB, which is then unpremultiplied.
//! - **Waiting.** Each handler sends its answer down a channel that this
//!   thread waits on for at most [`TIMEOUT`]. A handler that fires after
//!   the wait gave up sends into a closed channel, which is harmless.
//!
//! Every call runs inside an autorelease pool, since the caller's thread
//! (a worker) has none of its own.

use std::convert::identity;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2_av_foundation::{AVAssetImageGenerator, AVAssetTrack, AVMediaTypeVideo, AVURLAsset};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, kCGColorSpaceSRGB,
};
use objc2_core_media::{CMTime, CMTimeFlags};
use objc2_foundation::{NSArray, NSError, NSURL};

use crate::{Frame, FrameError, TIMEOUT, VideoInfo, to_ms, transformed, unpremultiply};

/// How far from the asked time a frame may be, either side, in ms: about
/// a frame at 60 fps, so a scrub lands on the frame shown then, without
/// decoding to the exact millisecond.
const TOLERANCE_MS: i64 = 16;

/// The first video track's natural size and preferred transform's linear
/// part, as plain numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Track {
    /// Width and height, before the transform.
    size: (f64, f64),
    /// `[a, b, c, d]` of the transform.
    transform: [f64; 4],
}

/// An opened file: the asset, its length in ms, and its video track.
struct Opened {
    /// The asset.
    asset: objc2::rc::Retained<AVURLAsset>,
    /// Its length in ms.
    duration_ms: u64,
    /// Its first video track.
    track: Track,
}

/// See [`crate::probe`].
pub(crate) fn probe(path: &Path) -> Result<VideoInfo, FrameError> {
    autoreleasepool(|_| {
        let opened = open(path)?;
        let Track { size, transform } = opened.track;
        let (width, height) = transformed(size.0, size.1, transform);
        Ok(VideoInfo {
            duration_ms: opened.duration_ms,
            width,
            height,
        })
    })
}

/// See [`crate::frame_at`].
pub(crate) fn frame_at(
    path: &Path,
    at_ms: u64,
    max_size: Option<(u32, u32)>,
) -> Result<Frame, FrameError> {
    autoreleasepool(|_| {
        let opened = open(path)?;
        // Past the end there is nothing to show; the last frame is shown
        // until the end, so ask just before it.
        let at = at_ms.min(opened.duration_ms.saturating_sub(1));
        // SAFETY: `opened.asset` is a live asset; the generator retains it.
        let generator =
            unsafe { AVAssetImageGenerator::assetImageGeneratorWithAsset(&opened.asset) };
        let (width, height) = max_size.unwrap_or((0, 0));
        // SAFETY: plain property setters on a generator no request uses yet.
        unsafe {
            generator.setAppliesPreferredTrackTransform(true);
            generator.setRequestedTimeToleranceBefore(millis(TOLERANCE_MS));
            generator.setRequestedTimeToleranceAfter(millis(TOLERANCE_MS));
            generator.setMaximumSize(CGSize::new(f64::from(width), f64::from(height)));
        }
        let (send, answer) = mpsc::channel();
        let handler = RcBlock::new(
            move |image: *mut CGImage, _actual: CMTime, error: *mut NSError| {
                // SAFETY: AVFoundation passes a valid image or null, and a
                // valid error or null, both alive for the handler's duration.
                let (image, error) = unsafe { (image.as_ref(), error.as_ref()) };
                // The waiting side may have given up: nothing to tell then.
                let _ = send.send(image_answer(image, error));
            },
        );
        let requested = millis(i64::try_from(at).unwrap_or(i64::MAX));
        // SAFETY: the handler only touches what it owns (a `Send` sender)
        // and the pointers it is given, so it may run on any queue.
        unsafe {
            generator.generateCGImageAsynchronouslyForTime_completionHandler(requested, &handler)
        };
        let frame = wait(&answer, TIMEOUT).and_then(identity);
        // SAFETY: cancelling is always allowed. After an answer nothing is
        // outstanding and it does nothing; after a timeout the late request
        // ends with an error its handler sends into the closed channel.
        unsafe { generator.cancelAllCGImageGeneration() };
        frame
    })
}

/// Open the file at `path` and read its first video track.
fn open(path: &Path) -> Result<Opened, FrameError> {
    let url = NSURL::from_file_path(path).ok_or(FrameError::NotFound(path.to_owned()))?;
    // SAFETY: a file URL and no options.
    let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
    let (send, answer) = mpsc::channel();
    let handler = RcBlock::new(
        move |tracks: *mut NSArray<AVAssetTrack>, error: *mut NSError| {
            // SAFETY: AVFoundation passes a valid array or null, and a valid
            // error or null, alive for the handler's duration.
            let (tracks, error) = unsafe { (tracks.as_ref(), error.as_ref()) };
            let _ = send.send(tracks_answer(tracks, error));
        },
    );
    // SAFETY: `AVMediaTypeVideo` is a constant AVFoundation defines on every
    // macOS it runs on.
    let video = unsafe { AVMediaTypeVideo }.ok_or(FrameError::Unsupported);
    let track = video
        .and_then(|video| {
            // SAFETY: as in `frame_at`, the handler owns only `Send` state.
            unsafe { asset.loadTracksWithMediaType_completionHandler(video, &handler) };
            wait(&answer, TIMEOUT)
        })
        .and_then(identity)
        .and_then(|track| track.ok_or(FrameError::NoVideo(path.to_owned())))?;
    // SAFETY: a property read on a live asset whose tracks are loaded.
    let duration = unsafe { asset.duration() };
    let finite = duration.flags.contains(CMTimeFlags::Valid)
        && !duration.flags.intersects(
            CMTimeFlags::PositiveInfinity | CMTimeFlags::NegativeInfinity | CMTimeFlags::Indefinite,
        );
    Ok(Opened {
        asset,
        duration_ms: to_ms(duration.value, duration.timescale, finite),
        track,
    })
}

/// What the tracks handler was given, as an answer: the first video
/// track, none, or why loading failed.
fn tracks_answer(
    tracks: Option<&NSArray<AVAssetTrack>>,
    error: Option<&NSError>,
) -> Result<Option<Track>, FrameError> {
    match tracks {
        Some(tracks) => Ok(tracks.firstObject().as_deref().map(track_of)),
        None => Err(failure(error)),
    }
}

/// A video track's size and transform.
fn track_of(track: &AVAssetTrack) -> Track {
    // SAFETY: property reads on a live, loaded track.
    let (size, t) = unsafe { (track.naturalSize(), track.preferredTransform()) };
    Track {
        size: (size.width, size.height),
        transform: [t.a, t.b, t.c, t.d],
    }
}

/// What the image handler was given, as an answer: the frame, or why
/// there is none.
fn image_answer(image: Option<&CGImage>, error: Option<&NSError>) -> Result<Frame, FrameError> {
    match image {
        Some(image) => pixels(image),
        None => Err(failure(error)),
    }
}

/// The pixels of `image`, as straight RGBA8 in sRGB.
fn pixels(image: &CGImage) -> Result<Frame, FrameError> {
    let width = CGImage::width(Some(image));
    let height = CGImage::height(Some(image));
    let stride = width * 4;
    let mut rgba = vec![0u8; stride * height];
    // SAFETY: reading a constant CoreGraphics defines.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
    // SAFETY: `rgba` holds `height` rows of `stride` bytes, outlives the
    // context (dropped at the end of this statement) and nothing else
    // touches it meanwhile; 8 bits per component, 4 with alpha last.
    let drawn = unsafe {
        CGBitmapContextCreate(
            rgba.as_mut_ptr().cast(),
            width,
            height,
            8,
            stride,
            space.as_deref(),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }
    .map(|context| {
        let all = CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64));
        CGContext::draw_image(Some(&context), all, Some(image));
    });
    finish(drawn, (width, height), rgba)
}

/// The frame drawn into `rgba` at `size`, unpremultiplied; or, when there
/// was no bitmap to draw into (`drawn` is `None`), why.
fn finish(
    drawn: Option<()>,
    (width, height): (usize, usize),
    mut rgba: Vec<u8>,
) -> Result<Frame, FrameError> {
    match drawn {
        Some(()) => {
            unpremultiply(&mut rgba);
            Ok(Frame {
                width: u32::try_from(width).unwrap_or(u32::MAX),
                height: u32::try_from(height).unwrap_or(u32::MAX),
                rgba,
            })
        }
        None => Err(FrameError::Decode(format!(
            "no {width}x{height} bitmap to draw into"
        ))),
    }
}

/// A time of `ms` milliseconds.
fn millis(ms: i64) -> CMTime {
    CMTime {
        value: ms,
        timescale: 1000,
        flags: CMTimeFlags::Valid,
        epoch: 0,
    }
}

/// What AVFoundation said went wrong, if it said.
fn failure(error: Option<&NSError>) -> FrameError {
    FrameError::Decode(error.map_or_else(
        || "the system gave no reason".to_owned(),
        |error| error.localizedDescription().to_string(),
    ))
}

/// The answer on `answer`, waiting at most `timeout`.
fn wait<T>(answer: &mpsc::Receiver<T>, timeout: Duration) -> Result<T, FrameError> {
    answer
        .recv_timeout(timeout)
        .map_err(|_| FrameError::TimedOut)
}

#[cfg(test)]
mod tests;
