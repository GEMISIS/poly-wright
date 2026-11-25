//! Sounds and videos for panels' timelines, read on the worker: how long
//! the file runs and, for a sound, its loudness ([`TrackInfo`]).
//!
//! - **WAV, MP3, FLAC, Ogg Vorbis, AAC** are decoded with Symphonia,
//!   packet by packet: the length from the samples, the loudness as the
//!   peak of each of up to [`PEAKS`] spans.
//! - **MP4 and QuickTime** (`.mp4`, `.m4a`, `.m4v`, `.mov`): the length
//!   from the movie header, read box by box without loading the media;
//!   the loudness from the soundtrack, when there is one to decode.
//! - Anything else has neither: the view says its waveform isn't there
//!   and falls back to the item's own `duration_ms`.
//!
//! What has a waveform has sound that plays: the answer names the file
//! read ([`TrackInfo::sound`]), and that is the only file the window's
//! Play plays.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSource;

use panel_spec::address::PAGE_MS;
use polywright_context::Store;
use polywright_context::item::ItemKey;
use polywright_context::kind::animation::files::media_part;
use polywright_context::measure::sound;
use polywright_core::project_file;
use polywright_core::worker::{DecodedImage, TrackInfo};

use super::lock;

/// How many spans a sound's loudness is kept in.
pub(crate) const PEAKS: usize = 1024;

/// How many frames each span of loudness covers before it is folded down
/// to [`PEAKS`]; an hour of sound at 48 kHz is about 700,000 spans.
const SPAN: usize = 256;

/// The most boxes looked at while finding a movie's header.
const MAX_BOXES: usize = 4096;

/// The file in `slot` of the item `item` in `store`, in the project at
/// `root`: its path. The address is read the way the panel's slice reads
/// it ([`media_part`]): `slot#n` names the slot's `n`th file, a bare slot
/// the file its views show (a sprite's sheet, not its index).
pub(crate) fn part_path(
    root: &Path,
    store: &Store,
    item: &str,
    slot: &str,
) -> Result<String, String> {
    let key = ItemKey::parse(item).map_err(|error| error.to_string())?;
    let record = store
        .backend()
        .load_item(&key)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("There is no item {item}."))?;
    media_part(Some(root), &record, slot)
        .map(|at| record.parts[at].path.as_str().to_owned())
        .ok_or_else(|| format!("{item} has no {slot} yet."))
}

/// The sounds' extensions: decoded for their length and loudness.
pub(crate) const SOUNDS: &[&str] = &["wav", "wave", "mp3", "flac", "ogg", "oga", "aac"];

/// The movies' extensions: the length from the header, the loudness from
/// the soundtrack.
pub(crate) const MOVIES: &[&str] = &["mp4", "m4a", "m4v", "mov"];

/// A paged document as a timeline of its `pages`, [`PAGE_MS`] each, so
/// its length says how many it has. One whose pages can't be counted (no
/// reader on this system, a file that is no PDF after all, a locked one)
/// has none: its view is then the plain file.
pub(crate) fn paged(pages: Result<u32, media_frames::FrameError>) -> TrackInfo {
    let pages = u64::from(pages.unwrap_or(0));
    TrackInfo {
        duration_ms: Some(pages * PAGE_MS),
        ..TrackInfo::default()
    }
}

/// The most files' timelines kept, by fingerprint.
const MAX_KEPT: usize = 32;

/// How much of a sound is read before giving up on it, and the limits
/// every panel's sound is read within ([`sound`]).
pub(crate) use sound::{LIMITS, Limits};

/// A file as it was when its timeline was read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Print {
    /// Where it is.
    path: PathBuf,
    /// How long it was.
    len: u64,
    /// When it was last changed, where the OS says.
    modified: Option<SystemTime>,
}

/// The timelines read, newest last, by fingerprint: what reading the file
/// gave, so an unchanged file is never read twice. The lock is only held
/// to look up and to keep, never while reading.
static KEPT: Mutex<VecDeque<(Print, Result<TrackInfo, String>)>> = Mutex::new(VecDeque::new());

/// The sound or video in `slot` of the item `item` in `store`, in the
/// project at `root`; or why it can't be read. Only a plain file of a
/// kind PolyWright reads is opened, and each version of it once.
pub(crate) fn load(
    root: &Path,
    store: &Store,
    item: &str,
    slot: &str,
) -> Result<TrackInfo, String> {
    let path = part_path(root, store, item, slot)?;
    load_path(root, &path, &format!("{item}'s {slot}"))
}

/// The sound or video at `path` in the project at `root`, called `named`
/// when it isn't a place in the project; or why it can't be read. Only a
/// plain file of a kind PolyWright reads is opened, and each version of
/// it once.
pub(crate) fn load_path(root: &Path, path: &str, named: &str) -> Result<TrackInfo, String> {
    let kind = path
        .rsplit_once('.')
        .map(|(_, kind)| kind.to_ascii_lowercase())
        .unwrap_or_default();
    let movie = MOVIES.contains(&kind.as_str());
    let pages = kind == super::frames::PAGED;
    if !movie && !pages && !SOUNDS.contains(&kind.as_str()) {
        return Ok(TrackInfo::default());
    }
    let full = project_file::contained(root, path).map_err(|why| format!("{named}: {why}."))?;
    if pages {
        return Ok(paged(media_frames::page_count(&full)));
    }
    // A FIFO or a device would block the open or the read for good.
    let meta = std::fs::metadata(&full)
        .ok()
        .filter(std::fs::Metadata::is_file)
        .ok_or_else(|| format!("{path}: it isn't a file."))?;
    let print = Print {
        len: meta.len(),
        modified: meta.modified().ok(),
        path: full,
    };
    if let Some((_, kept)) = lock(&KEPT).iter().find(|(at, _)| *at == print) {
        return kept.clone();
    }
    let file = File::open(&print.path).map_err(|error| format!("{path}: {error}"))?;
    let read = match movie {
        true => Ok(movie_info(Box::new(file), &kind)),
        false => decode(Box::new(file), &kind, LIMITS).map_err(|why| format!("{path}: {why}.")),
    };
    // What has a waveform has sound that plays: this file, as read.
    let read = read.map(|info| TrackInfo {
        sound: (!info.peaks.is_empty()).then(|| print.path.clone()),
        ..info
    });
    let mut kept = lock(&KEPT);
    kept.push_back((print, read.clone()));
    if kept.len() > MAX_KEPT {
        kept.pop_front();
    }
    read
}

/// A movie's timeline: its length from its header, or from its soundtrack
/// when the header can't be read, and the soundtrack's loudness when it
/// has one PolyWright reads. A header that fails to read never hides a
/// soundtrack that doesn't.
pub(crate) fn movie_info(mut file: Box<dyn MediaSource>, kind: &str) -> TrackInfo {
    let duration_ms = movie_duration(&mut file).ok().flatten();
    let sound = file
        .rewind()
        .ok()
        .and_then(|()| decode(file, kind, LIMITS).ok());
    TrackInfo {
        duration_ms: duration_ms.or(sound.as_ref().and_then(|sound| sound.duration_ms)),
        peaks: sound.map(|sound| sound.peaks).unwrap_or_default(),
        sound: None,
    }
}

/// The image layer `layer` of the working copy of `slot` of `item` in
/// `store`, decoded; or why there is none.
pub(crate) fn layer(
    store: &Store,
    item: &str,
    slot: &str,
    layer: &str,
) -> Result<DecodedImage, String> {
    let copy = store
        .working_copy(item, slot)
        .map_err(|refusal| refusal.panel_error().message)?
        .ok_or_else(|| format!("{item} has no edits to its {slot}."))?;
    let info = copy
        .layers
        .iter()
        .find(|known| known.id == layer)
        .ok_or_else(|| format!("{item}'s {slot} has no layer {layer}."))?;
    let raster = store
        .layer_picture(info)
        .map_err(|refusal| refusal.panel_error().message)?;
    Ok(DecodedImage {
        width: raster.width,
        height: raster.height,
        rgba: raster.rgba().into(),
    })
}

/// The `N` bytes at `at` in `bytes`.
fn bytes_at<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    let mut out = [0; N];
    out.copy_from_slice(bytes.get(at..at + N)?);
    Some(out)
}

/// A sound's length and loudness, decoded packet by packet so the file is
/// never held whole ([`sound::read`]): the loudest sample of each span of
/// [`SPAN`] frames, then folded down to at most [`PEAKS`] spans; the length
/// counted at the rate each buffer decodes at. `extension` hints the
/// container. Err when it has no readable audio track, when a read fails
/// partway (only the end of the file ends it), or when it runs past
/// `limits`.
pub(crate) fn decode(
    source: Box<dyn MediaSource>,
    extension: &str,
    limits: Limits,
) -> Result<TrackInfo, String> {
    let mut hint = Hint::new();
    hint.with_extension(extension);
    let mut spans: Vec<f32> = Vec::new();
    let mut frames = 0_usize;
    let read = sound::read(source, &hint, limits, &mut |samples, channels| {
        for frame in samples.chunks_exact(channels) {
            let loudest = frame
                .iter()
                .fold(0.0_f32, |most, sample| most.max(sample.abs()));
            if frames.is_multiple_of(SPAN) {
                spans.push(0.0);
            }
            spans
                .last_mut()
                .into_iter()
                .for_each(|span| *span = span.max(loudest.min(1.0)));
            frames += 1;
        }
    })?;
    Ok(TrackInfo {
        duration_ms: Some(read.ms),
        peaks: fold(&spans),
        sound: None,
    })
}

/// `spans` folded to at most [`PEAKS`], keeping the loudest of each group.
fn fold(spans: &[f32]) -> Vec<f32> {
    if spans.len() <= PEAKS {
        return spans.to_vec();
    }
    let mut peaks = vec![0.0_f32; PEAKS];
    for (index, span) in spans.iter().enumerate() {
        let peak = &mut peaks[index * PEAKS / spans.len()];
        *peak = peak.max(*span);
    }
    peaks
}

/// A big-endian `u32` at `at` in `bytes`.
fn be32(bytes: &[u8], at: usize) -> Option<u64> {
    bytes_at::<4>(bytes, at).map(|raw| u64::from(u32::from_be_bytes(raw)))
}

/// A big-endian `u64` at `at` in `bytes`.
fn be64(bytes: &[u8], at: usize) -> Option<u64> {
    bytes_at::<8>(bytes, at).map(u64::from_be_bytes)
}

/// Anything a movie's header can be read from: one function reads them all,
/// so a file and a test's stand-in share every line of it.
pub(crate) trait Source: Read + Seek {}

impl<T: Read + Seek> Source for T {}

/// The length of an MP4 or QuickTime movie, from its `moov/mvhd` box,
/// read box by box; `None` when it has no header. Every size is the file's
/// say, so each is held inside the box around it and no sum can overflow:
/// a box claiming more than is left ends at its parent's end, and a length
/// too long to count in milliseconds is no header.
pub(crate) fn movie_duration(file: &mut dyn Source) -> io::Result<Option<u64>> {
    let end = file.seek(SeekFrom::End(0))?;
    let mut at = 0;
    let mut stop = end;
    for _ in 0..MAX_BOXES {
        let room = stop.saturating_sub(at);
        if room < 8 {
            return Ok(None);
        }
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0_u8; 16];
        let read = file.read(&mut head)?;
        let size = be32(&head, 0).unwrap_or(0);
        let (size, header) = match size {
            1 if read >= 16 => (be64(&head, 8).unwrap_or(0), 16),
            0 => (room, 8),
            size => (size, 8),
        };
        let size = size.min(room);
        if size < header {
            return Ok(None);
        }
        match &head[4..8] {
            b"moov" => {
                // Look inside it.
                stop = at + size;
                at += header;
            }
            b"mvhd" => {
                let mut body = vec![0_u8; 32];
                file.seek(SeekFrom::Start(at + header))?;
                let read = file.read(&mut body)?;
                body.truncate(read);
                let (scale, length) = match body.first() {
                    Some(1) => (be32(&body, 20), be64(&body, 24)),
                    _ => (be32(&body, 12), be32(&body, 16)),
                };
                return Ok(match (scale, length) {
                    (Some(scale), Some(length)) if scale > 0 => {
                        length.checked_mul(1_000).map(|ms| ms / scale)
                    }
                    _ => None,
                });
            }
            _ => at += size,
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
