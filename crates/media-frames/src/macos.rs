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
//! - **Joining.** Each video is opened as for its frames (its tracks
//!   loaded, its first video track there) and its time range inserted at
//!   the end of an `AVMutableComposition`, cut short where the join stops;
//!   the composition is written by an `AVAssetExportSession` with the
//!   passthrough preset, so nothing is decoded or re-encoded, and its end
//!   waited for as a handler's answer is.
//!
//! - **Pages.** A PDF is opened with CoreGraphics (`CGPDFDocument`), the
//!   reader Preview and PDFKit draw with; a page is drawn on white into
//!   the same kind of bitmap a frame is, through the transform the page
//!   itself gives for its crop box and its turn. Nothing is kept between
//!   calls, and nothing waits on a handler.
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
use objc2_av_foundation::{
    AVAssetExportPresetPassthrough, AVAssetExportSession, AVAssetExportSessionStatus,
    AVAssetImageGenerator, AVAssetTrack, AVFileType, AVFileTypeMPEG4, AVFileTypeQuickTimeMovie,
    AVMediaType, AVMediaTypeVideo, AVMutableComposition, AVMutableCompositionTrack, AVURLAsset,
};
use objc2_core_foundation::{CFRetained, CFURL, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, CGPDFBox,
    CGPDFDocument, CGPDFPage, kCGColorSpaceSRGB,
};
use objc2_core_media::{CMTime, CMTimeFlags, CMTimeRange};
use objc2_foundation::{NSArray, NSError, NSURL};

use crate::{
    Frame, FrameError, JOIN_TIMEOUT, Joined, TIMEOUT, VideoInfo, bound, page_fit, page_missing,
    rgba_len, share, shown_at, to_ms, transformed, unpremultiply,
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
    let asset = asset_of(path)?;
    let track = load_track(&asset, path, deadline)?;
    // SAFETY: a property read on a live asset whose tracks are loaded.
    let duration = unsafe { asset.duration() };
    // SAFETY: `asset` is a live asset; the generator retains it.
    let generator = unsafe { AVAssetImageGenerator::assetImageGeneratorWithAsset(&asset) };
    // SAFETY: plain property setters on a generator no request uses yet.
    unsafe {
        generator.setAppliesPreferredTrackTransform(true);
        generator.setRequestedTimeToleranceBefore(millis(TOLERANCE_MS));
        generator.setRequestedTimeToleranceAfter(millis(TOLERANCE_MS));
    }
    Ok(Opened {
        duration_ms: length_ms(duration),
        track,
        generator,
    })
}

/// `path` as a file URL; a decode failure when it can't name one.
fn file_url(path: &Path) -> Result<Retained<NSURL>, FrameError> {
    std::path::absolute(path)
        .ok()
        .and_then(|absolute| NSURL::from_file_path(&absolute))
        .ok_or_else(|| FrameError::Decode(format!("{} can't be named as a file", path.display())))
}

/// The asset of the file at `path`, its tracks not loaded yet.
fn asset_of(path: &Path) -> Result<Retained<AVURLAsset>, FrameError> {
    let url = file_url(path)?;
    // SAFETY: a file URL and no options.
    Ok(unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) })
}

/// The first video track of `asset`, the file at `path`, its tracks loaded
/// waiting no later than `deadline`; [`FrameError::NoVideo`] with none.
fn load_track(asset: &AVURLAsset, path: &Path, deadline: Instant) -> Result<Track, FrameError> {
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
    video
        .and_then(|video| {
            // SAFETY: as in `frame_at`, the handler owns only `Send` state.
            unsafe { asset.loadTracksWithMediaType_completionHandler(video, &handler) };
            wait(&answer, deadline)
        })
        .and_then(identity)
        .and_then(|track| track.ok_or(FrameError::NoVideo(path.to_owned())))
}

/// The length of `duration` in ms; 0 for one that isn't a finite time.
fn length_ms(duration: CMTime) -> u64 {
    let finite = duration.flags.contains(CMTimeFlags::Valid)
        && !duration.flags.intersects(
            CMTimeFlags::PositiveInfinity | CMTimeFlags::NegativeInfinity | CMTimeFlags::Indefinite,
        );
    to_ms(duration.value, duration.timescale, finite)
}

/// See [`crate::join`].
pub(crate) fn join(
    segments: &[PathBuf],
    out: &Path,
    most_ms: Option<u64>,
) -> Result<Joined, FrameError> {
    autoreleasepool(|_| {
        let deadline = Instant::now() + JOIN_TIMEOUT;
        // SAFETY: an empty composition, owned and changed here only.
        let composition = unsafe { AVMutableComposition::composition() };
        let mut tracks = Vec::new();
        let mut lengths = Vec::new();
        let mut first: Option<Track> = None;
        let joined = segments
            .iter()
            .enumerate()
            .try_fold(0, |taken, (at, path)| {
                let asset = asset_of(path).and_then(|asset| {
                    load_track(&asset, path, deadline).map(|track| (asset, track))
                });
                asset
                    .and_then(|(asset, track)| {
                        turned_alike(*first.get_or_insert(track), track, at + 1).map(|()| asset)
                    })
                    .and_then(|asset| {
                        let joining = (&*composition, &mut tracks);
                        append(joining, &asset, (taken, most_ms))
                    })
                    .map(|(taken, whole)| {
                        lengths.push(whole);
                        taken
                    })
            });
        joined
            .and_then(|_| export(&composition, out, deadline))
            .and_then(|()| probe(out))
            .map(|info| Joined {
                info,
                segments_ms: lengths,
            })
    })
}

/// Whether segment `n`'s video `track` turns as the first segment's
/// (`first`) does: a joined video plays every segment one way up, so one
/// turned otherwise is refused, named.
fn turned_alike(first: Track, track: Track, n: usize) -> Result<(), FrameError> {
    match first.transform == track.transform {
        true => Ok(()),
        false => Err(FrameError::Decode(format!(
            "segment {n} is turned differently from segment 1, and a joined video plays every \
             segment one way up: make the segments the same way up"
        ))),
    }
}

/// `ms` as CoreMedia's signed count.
fn ms_i64(ms: u64) -> i64 {
    i64::try_from(ms).unwrap_or(i64::MAX)
}

/// The composition's tracks so far, one for each media type, by type.
type Tracks = Vec<(Retained<AVMediaType>, Retained<AVMutableCompositionTrack>)>;

/// Insert as much of each of `asset`'s tracks as the join takes, with
/// `taken` ms joined before it and the join stopping at `most_ms`
/// ([`share`]), at the end of `composition`, on its track of the same
/// media type (`tracks`). How much is joined after it, and how long it
/// is.
fn append(
    (composition, tracks): (&AVMutableComposition, &mut Tracks),
    asset: &AVURLAsset,
    (taken, most_ms): (u64, Option<u64>),
) -> Result<(u64, u64), FrameError> {
    // SAFETY: property reads on the composition only this call changes,
    // and on an asset whose tracks are loaded.
    let (end, duration, sources) =
        unsafe { (composition.duration(), asset.duration(), asset.tracks()) };
    let whole = length_ms(duration);
    let part = share(whole, taken, most_ms);
    let range = CMTimeRange {
        start: millis(0),
        duration: match part == whole {
            true => duration,
            false => millis(ms_i64(part)),
        },
    };
    let sources = sources.to_vec().into_iter().filter(|_| part > 0);
    sources
        .map(|source| {
            track_for((composition, tracks), &source).and_then(|target| {
                // SAFETY: a loaded track of a live asset, inserted at the end
                // of a composition track nothing else holds.
                let inserted =
                    unsafe { target.insertTimeRange_ofTrack_atTime_error(range, &source, end) };
                inserted_answer(inserted.err().as_deref())
            })
        })
        .collect::<Result<Vec<()>, FrameError>>()
        .map(|_| (taken + part, whole))
}

/// The track of `composition` that takes `source`'s media type: the one
/// in `tracks`, else a new one, turned as `source` is.
fn track_for(
    (composition, tracks): (&AVMutableComposition, &mut Tracks),
    source: &AVAssetTrack,
) -> Result<Retained<AVMutableCompositionTrack>, FrameError> {
    // SAFETY: a property read on a live, loaded track.
    let kind = unsafe { source.mediaType() };
    if let Some((_, held)) = tracks.iter().find(|(held, _)| **held == *kind) {
        return Ok(held.clone());
    }
    // SAFETY: a new track of a composition nothing else holds, with no
    // preferred id (0 lets the composition pick one).
    let made = unsafe { composition.addMutableTrackWithMediaType_preferredTrackID(&kind, 0) };
    let refused = FrameError::Decode(format!("a joined video can't hold a {kind} track"));
    made.ok_or(refused).inspect(|made| {
        // SAFETY: plain property access on live tracks.
        unsafe { made.setPreferredTransform(source.preferredTransform()) };
        tracks.push((kind, made.clone()));
    })
}

/// What inserting a range answered, as a result: done, or why not.
fn inserted_answer(error: Option<&NSError>) -> Result<(), FrameError> {
    match error {
        None => Ok(()),
        Some(error) => Err(failure(Some(error))),
    }
}

/// Write `composition` at `out` with no re-encoding, waiting no later than
/// `deadline`; a file already there is replaced.
fn export(
    composition: &AVMutableComposition,
    out: &Path,
    deadline: Instant,
) -> Result<(), FrameError> {
    let url = file_url(out)?;
    // The session refuses to write over a file.
    let _ = std::fs::remove_file(out);
    // SAFETY: a constant AVFoundation defines, and a composition nothing
    // changes from here on.
    let session = unsafe {
        AVAssetExportSession::exportSessionWithAsset_presetName(
            composition,
            AVAssetExportPresetPassthrough,
        )
    };
    let none = FrameError::Decode("the system has no way to write these videos as one".to_owned());
    session.ok_or(none).and_then(|session| {
        // SAFETY: plain property setters on a session not started yet.
        unsafe {
            session.setOutputURL(Some(&url));
            session.setOutputFileType(container(out));
        }
        let (send, answer) = mpsc::channel();
        let handler = RcBlock::new(move || {
            // The waiting side may have given up: nothing to tell then.
            let _ = send.send(());
        });
        // SAFETY: the handler owns only a `Send` sender, so it may run on
        // any queue.
        unsafe { session.exportAsynchronouslyWithCompletionHandler(&handler) };
        let done = wait(&answer, deadline);
        // SAFETY: cancelling is always allowed: after the end it does
        // nothing, after a timeout it stops the write. Then plain property
        // reads.
        let (status, error) = unsafe {
            session.cancelExport();
            (session.status(), session.error())
        };
        exported(done, status, error.as_deref())
    })
}

/// The container a joined file is written in, by its name: QuickTime for
/// a `.mov`, else MPEG-4.
fn container(out: &Path) -> Option<&'static AVFileType> {
    let mov = out
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mov"));
    // SAFETY: constants AVFoundation defines.
    unsafe {
        match mov {
            true => AVFileTypeQuickTimeMovie,
            false => AVFileTypeMPEG4,
        }
    }
}

/// How an export ended, as an answer: the wait for it (`done`), then its
/// `status` and `error`.
fn exported(
    done: Result<(), FrameError>,
    status: AVAssetExportSessionStatus,
    error: Option<&NSError>,
) -> Result<(), FrameError> {
    done.and_then(|()| match status == AVAssetExportSessionStatus::Completed {
        true => Ok(()),
        false => Err(failure(error)),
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
    rgba: Vec<u8>,
) -> Result<Frame, FrameError> {
    paint((width, height), rgba, &|context| {
        let all = CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64));
        CGContext::draw_image(Some(context), all, Some(image));
    })
}

/// The PDF at `path`, opened: a decode failure when no URL can name the
/// file, when it is no PDF the system reads, or when it is locked.
fn paged(path: &Path) -> Result<CFRetained<CGPDFDocument>, FrameError> {
    let url = std::path::absolute(path)
        .ok()
        .and_then(|absolute| CFURL::from_file_path(&absolute))
        .ok_or_else(|| {
            FrameError::Decode(format!("{} can't be named as a file", path.display()))
        })?;
    let document = CGPDFDocument::with_url(Some(&url))
        .ok_or_else(|| FrameError::Decode(format!("{} isn't a PDF", path.display())))?;
    unlocked(path, CGPDFDocument::is_unlocked(Some(&document))).map(|()| document)
}

/// A decode failure unless the PDF at `path` is `open` to read: one
/// locked with a password can't be shown.
fn unlocked(path: &Path, open: bool) -> Result<(), FrameError> {
    match open {
        true => Ok(()),
        false => Err(FrameError::Decode(format!(
            "{} is locked with a password",
            path.display()
        ))),
    }
}

/// See [`crate::page_count`].
pub(crate) fn page_count(path: &Path) -> Result<u32, FrameError> {
    autoreleasepool(|_| {
        let document = paged(path)?;
        let pages = CGPDFDocument::number_of_pages(Some(&document));
        Ok(u32::try_from(pages).unwrap_or(u32::MAX))
    })
}

/// See [`crate::page_at`].
pub(crate) fn page_at(
    path: &Path,
    index: u32,
    max_size: Option<(u32, u32)>,
) -> Result<Frame, FrameError> {
    autoreleasepool(|_| {
        let document = paged(path)?;
        let pages = CGPDFDocument::number_of_pages(Some(&document));
        // CoreGraphics numbers pages from 1.
        let page = CGPDFDocument::page(Some(&document), index as usize + 1)
            .ok_or_else(|| FrameError::Decode(page_missing(path, index, pages)))?;
        let paper = CGPDFPage::box_rect(Some(&page), CGPDFBox::CropBox);
        let turned = CGPDFPage::rotation_angle(Some(&page));
        let (shown, scale, (width, height)) =
            page_fit((paper.size.width, paper.size.height), turned, max_size);
        // `page_fit` keeps it within what a frame may hold.
        let rgba = vec![0u8; width * height * 4];
        paint((width, height), rgba, &|context| {
            // Paper is white: a page's own content is drawn over nothing.
            CGContext::set_rgb_fill_color(Some(context), 1.0, 1.0, 1.0, 1.0);
            let all = CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64));
            CGContext::fill_rect(Some(context), all);
            CGContext::scale_ctm(Some(context), scale, scale);
            // The page's own box, turned as it says, onto its shown size.
            let onto = CGRect::new(CGPoint::ZERO, CGSize::new(shown.0, shown.1));
            let placed =
                CGPDFPage::drawing_transform(Some(&page), CGPDFBox::CropBox, onto, 0, true);
            CGContext::concat_ctm(Some(context), placed);
            CGContext::draw_pdf_page(Some(context), Some(&page));
        })
    })
}

/// What `painted` draws, into `rgba`, which holds `width` by `height`
/// RGBA pixels.
fn paint(
    (width, height): (usize, usize),
    mut rgba: Vec<u8>,
    painted: &dyn Fn(&CGContext),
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
    .map(|context| painted(&context));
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
