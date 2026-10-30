//! The macOS backend: AVFoundation. The crate's only `unsafe` code.
//!
//! - **Opening.** An `AVURLAsset` for the file; its video tracks are loaded
//!   with `loadTracksWithMediaType:completionHandler:` (the synchronous
//!   `tracksWithMediaType:` is deprecated) and the first one's natural size
//!   and preferred transform read inside the handler, so nothing that isn't
//!   `Send` crosses threads. Each thread keeps the last [`MAX_OPEN`] files
//!   it opened, with their image generators, by the file's path, length
//!   and modification time, so a scrub doesn't open its file again for
//!   every frame and an edited file is opened afresh.
//! - **Frames.** The file's `AVAssetImageGenerator`, which applies the
//!   track's transform with small tolerances, is asked for one `CGImage`
//!   with `generateCGImageAsynchronouslyForTime:completionHandler:`; the
//!   handler draws it into a CoreGraphics bitmap context over a buffer this
//!   side owns, as premultiplied RGBA8 in sRGB, which is then
//!   unpremultiplied.
//! - **Waiting.** Each handler sends its answer down a channel that this
//!   thread waits on until one deadline, [`TIMEOUT`] after the call began,
//!   shared by every step. A handler that fires after the wait gave up
//!   finds the request abandoned and does no drawing, and a send into the
//!   closed channel is harmless.
//!
//! Every call runs inside an autorelease pool, since the caller's thread
//! (a worker) has none of its own.

use std::cell::RefCell;
use std::convert::identity;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Instant, SystemTime};

use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2_av_foundation::{AVAssetImageGenerator, AVAssetTrack, AVMediaTypeVideo, AVURLAsset};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, kCGColorSpaceSRGB,
};
use objc2_core_media::{CMTime, CMTimeFlags};
use objc2_foundation::{NSArray, NSError, NSURL};

use crate::{
    Frame, FrameError, TIMEOUT, VideoInfo, bound, rgba_len, shown_at, to_ms, transformed,
    unpremultiply,
};

/// How far from the asked time a frame may be, either side, in ms: about
/// a frame at 60 fps, so a scrub lands on the frame shown then, without
/// decoding to the exact millisecond.
const TOLERANCE_MS: i64 = 16;

/// The most opened files each thread keeps.
const MAX_OPEN: usize = 4;

/// The first video track's natural size and preferred transform's linear
/// part, as plain numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Track {
    /// Width and height, before the transform.
    size: (f64, f64),
    /// `[a, b, c, d]` of the transform.
    transform: [f64; 4],
}

/// A file as it was when it was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Print {
    /// Where it is.
    path: PathBuf,
    /// How long it was.
    len: u64,
    /// When it was last changed, where the OS says.
    modified: Option<SystemTime>,
}

/// An opened file: its length in ms, its video track, and the generator
/// its frames come from (which keeps the asset).
struct Opened {
    /// Its length in ms.
    duration_ms: u64,
    /// Its first video track.
    track: Track,
    /// Its frames' generator, set up to apply the track's transform.
    generator: Retained<AVAssetImageGenerator>,
}

thread_local! {
    /// The files this thread opened, newest last, by fingerprint.
    static OPEN: RefCell<Vec<(Print, Rc<Opened>)>> = const { RefCell::new(Vec::new()) };
}

/// See [`crate::probe`].
pub(crate) fn probe(path: &Path) -> Result<VideoInfo, FrameError> {
    autoreleasepool(|_| {
        let opened = open(path, Instant::now() + TIMEOUT)?;
        let (width, height) = shown(opened.track);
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
        let deadline = Instant::now() + TIMEOUT;
        let opened = open(path, deadline)?;
        let generator = &opened.generator;
        let (width, height) = bound(max_size, shown(opened.track));
        // SAFETY: a plain property setter on a generator with no request
        // outstanding: each call below cancels its own before returning.
        unsafe { generator.setMaximumSize(CGSize::new(width, height)) };
        let (send, answer) = mpsc::channel();
        let abandoned = Arc::new(AtomicBool::new(false));
        let gave_up = Arc::clone(&abandoned);
        let handler = RcBlock::new(
            move |image: *mut CGImage, _actual: CMTime, error: *mut NSError| {
                // SAFETY: AVFoundation passes a valid image or null, and a
                // valid error or null, both alive for the handler's duration.
                let (image, error) = unsafe { (image.as_ref(), error.as_ref()) };
                deliver(&send, &gave_up, image, error);
            },
        );
        let at = shown_at(at_ms, opened.duration_ms);
        let requested = millis(i64::try_from(at).unwrap_or(i64::MAX));
        // SAFETY: the handler only touches what it owns (a `Send` sender and
        // flag) and the pointers it is given, so it may run on any queue.
        unsafe {
            generator.generateCGImageAsynchronouslyForTime_completionHandler(requested, &handler)
        };
        let frame = wait(&answer, deadline).and_then(identity);
        abandoned.store(true, Ordering::Release);
        // SAFETY: cancelling is always allowed. After an answer nothing is
        // outstanding and it does nothing; after a timeout the late request
        // ends with an error, or finds itself abandoned.
        unsafe { generator.cancelAllCGImageGeneration() };
        frame
    })
}

/// The display size of `track`, after its transform.
fn shown(Track { size, transform }: Track) -> (u32, u32) {
    transformed(size.0, size.1, transform)
}

/// The image handler's answer sent down `send`, unless the wait for it
/// gave up (`abandoned`): then it isn't drawn at all, since nobody would
/// see it.
fn deliver(
    send: &mpsc::Sender<Result<Frame, FrameError>>,
    abandoned: &AtomicBool,
    image: Option<&CGImage>,
    error: Option<&NSError>,
) {
    if !abandoned.load(Ordering::Acquire) {
        // The waiting side may have given up since: nothing to tell then.
        let _ = send.send(image_answer(image, error));
    }
}

/// The file at `path`, opened by this thread before when it hasn't
/// changed since, or opened now, waiting no later than `deadline`.
fn open(path: &Path, deadline: Instant) -> Result<Rc<Opened>, FrameError> {
    let meta = std::fs::metadata(path).ok();
    let print = Print {
        path: path.to_owned(),
        len: meta.as_ref().map_or(0, std::fs::Metadata::len),
        modified: meta.and_then(|meta| meta.modified().ok()),
    };
    let kept = OPEN.with_borrow(|open| {
        open.iter()
            .find(|(at, _)| *at == print)
            .map(|(_, opened)| Rc::clone(opened))
    });
    if let Some(opened) = kept {
        return Ok(opened);
    }
    let opened = Rc::new(open_new(path, deadline)?);
    OPEN.with_borrow_mut(|open| {
        open.push((print, Rc::clone(&opened)));
        if open.len() > MAX_OPEN {
            open.remove(0);
        }
    });
    Ok(opened)
}

/// Open the file at `path`, read its first video track and set up its
/// generator, waiting no later than `deadline`. A relative path is taken
/// from the working directory.
fn open_new(path: &Path, deadline: Instant) -> Result<Opened, FrameError> {
    let url = std::path::absolute(path)
        .ok()
        .and_then(|absolute| NSURL::from_file_path(&absolute))
        .ok_or_else(|| {
            FrameError::Decode(format!("{} can't be named as a file", path.display()))
        })?;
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
            wait(&answer, deadline)
        })
        .and_then(identity)
        .and_then(|track| track.ok_or(FrameError::NoVideo(path.to_owned())))?;
    // SAFETY: a property read on a live asset whose tracks are loaded.
    let duration = unsafe { asset.duration() };
    let finite = duration.flags.contains(CMTimeFlags::Valid)
        && !duration.flags.intersects(
            CMTimeFlags::PositiveInfinity | CMTimeFlags::NegativeInfinity | CMTimeFlags::Indefinite,
        );
    // SAFETY: `asset` is a live asset; the generator retains it.
    let generator = unsafe { AVAssetImageGenerator::assetImageGeneratorWithAsset(&asset) };
    // SAFETY: plain property setters on a generator no request uses yet.
    unsafe {
        generator.setAppliesPreferredTrackTransform(true);
        generator.setRequestedTimeToleranceBefore(millis(TOLERANCE_MS));
        generator.setRequestedTimeToleranceAfter(millis(TOLERANCE_MS));
    }
    Ok(Opened {
        duration_ms: to_ms(duration.value, duration.timescale, finite),
        track,
        generator,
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

/// The pixels of `image`, as straight RGBA8 in sRGB; a decode failure for
/// one over [`crate::MAX_PIXELS`].
fn pixels(image: &CGImage) -> Result<Frame, FrameError> {
    let width = CGImage::width(Some(image));
    let height = CGImage::height(Some(image));
    rgba_len(width, height).and_then(|len| draw(image, (width, height), vec![0u8; len]))
}

/// `image` drawn into `rgba`, which holds `width` by `height` RGBA pixels.
fn draw(
    image: &CGImage,
    (width, height): (usize, usize),
    mut rgba: Vec<u8>,
) -> Result<Frame, FrameError> {
    let stride = width * 4;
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

/// The answer on `answer`, waiting no later than `deadline`: every step of
/// one call shares it, so the call as a whole is bounded.
fn wait<T>(answer: &mpsc::Receiver<T>, deadline: Instant) -> Result<T, FrameError> {
    answer
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| FrameError::TimedOut)
}

#[cfg(test)]
mod tests;
