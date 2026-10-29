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

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use polywright_context::Store;
use polywright_context::item::ItemKey;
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

/// The file in `slot` of the item `item` in `store`: its path. An
/// address `slot#n` names the slot's `n`th file.
pub(crate) fn part_path(store: &Store, item: &str, slot: &str) -> Result<String, String> {
    let key = ItemKey::parse(item).map_err(|error| error.to_string())?;
    let record = store
        .backend()
        .load_item(&key)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("There is no item {item}."))?;
    record
        .part_at(slot)
        .map(|at| record.parts[at].path.as_str().to_owned())
        .ok_or_else(|| format!("{item} has no {slot} yet."))
}

/// The sounds' extensions: decoded for their length and loudness.
const SOUNDS: &[&str] = &["wav", "wave", "mp3", "flac", "ogg", "oga", "aac"];

/// The movies' extensions: the length from the header, the loudness from
/// the soundtrack.
const MOVIES: &[&str] = &["mp4", "m4a", "m4v", "mov"];

/// The most files' timelines kept, by fingerprint.
const MAX_KEPT: usize = 32;

/// How much of a sound is read before giving up on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    /// The most packets read, of any track.
    pub(crate) packets: usize,
    /// The longest the reading may take.
    pub(crate) budget: Duration,
}

/// The limits every panel's sound is read within: about six hours of MP3
/// or AAC, and longer than any panel should wait.
pub(crate) const LIMITS: Limits = Limits {
    packets: 1_000_000,
    budget: Duration::from_secs(30),
};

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
    let path = part_path(store, item, slot)?;
    let kind = path
        .rsplit_once('.')
        .map(|(_, kind)| kind.to_ascii_lowercase())
        .unwrap_or_default();
    let movie = MOVIES.contains(&kind.as_str());
    if !movie && !SOUNDS.contains(&kind.as_str()) {
        return Ok(TrackInfo::default());
    }
    let full =
        project_file::contained(root, &path).map_err(|why| format!("{item}'s {slot}: {why}."))?;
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
    let mut kept = lock(&KEPT);
    kept.push_back((print, read.clone()));
    if kept.len() > MAX_KEPT {
        kept.pop_front();
    }
    read
}

/// How long the sound or video file at `path` runs, in milliseconds, read
/// as a timeline is ([`decode`], [`movie_info`]); `None` when it is no kind
/// PolyWright reads or can't be read.
pub(crate) fn length_ms(path: &Path) -> Option<u64> {
    let kind = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let file = File::open(path).ok()?;
    match MOVIES.contains(&kind.as_str()) {
        true => movie_info(Box::new(file), &kind).duration_ms,
        false => decode(Box::new(file), &kind, LIMITS).ok()?.duration_ms,
    }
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

/// Why a sound couldn't be read.
fn unreadable(error: SymphoniaError) -> String {
    format!("it isn't a sound PolyWright reads ({error})")
}

/// A sound's length and loudness, decoded packet by packet so the file is
/// never held whole: the loudest sample of each span of [`SPAN`] frames,
/// then folded down to at most [`PEAKS`] spans; the length counted at the
/// rate each buffer decodes at. `extension` hints the container. Err when
/// it has no readable audio track, when a read fails partway (only the end
/// of the file ends it), or when it runs past `limits`.
pub(crate) fn decode(
    source: Box<dyn MediaSource>,
    extension: &str,
    limits: Limits,
) -> Result<TrackInfo, String> {
    let started = Instant::now();
    let stream = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    hint.with_extension(extension);
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(unreadable)?;
    let (id, params) = format
        .default_track(TrackType::Audio)
        .and_then(|track| {
            let params = track.codec_params.as_ref();
            params
                .and_then(CodecParameters::audio)
                .map(|params| (track.id, params.clone()))
        })
        .ok_or("it has no sound")?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(unreadable)?;
    let mut spans: Vec<f32> = Vec::new();
    let mut frames = 0_usize;
    let mut clock = Clock::default();
    let mut samples: Vec<f32> = Vec::new();
    for read in 1.. {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            // The end, or a file cut short: the sound ends where it got to.
            Ok(None) => break,
            Err(SymphoniaError::IoError(error)) if error.kind() == io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(error) => return Err(format!("it couldn't be read to the end ({error})")),
        };
        if read > limits.packets || started.elapsed() > limits.budget {
            return Err("it is too long to read".to_owned());
        }
        if packet.track_id != id {
            continue;
        }
        // A corrupt packet gives no buffer and is skipped.
        for buffer in decoder.decode(&packet).iter() {
            let rate = buffer.spec().rate();
            if rate == 0 {
                return Err("it doesn't say how fast it plays".to_owned());
            }
            let channels = buffer.spec().channels().count().max(1);
            buffer.copy_to_vec_interleaved(&mut samples);
            let before = frames;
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
            clock.add((frames - before) as u64, rate);
        }
    }
    if frames == 0 {
        return Err("it has no sound".to_owned());
    }
    Ok(TrackInfo {
        duration_ms: Some(clock.ms()),
        peaks: fold(&spans),
    })
}

/// How long a sound has played, counted buffer by buffer at the rate each
/// one decoded at, so a stream whose rate changes, or a decoder that plays
/// at another rate than the container says, still adds up.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Clock {
    /// Whole milliseconds of the runs at earlier rates.
    before_ms: u64,
    /// The rate of the current run, in frames a second.
    rate: u32,
    /// The frames of the current run.
    frames: u64,
}

impl Clock {
    /// `frames` more played at `rate` (never 0).
    pub(crate) fn add(&mut self, frames: u64, rate: u32) {
        if rate != self.rate {
            self.before_ms = self.ms();
            self.rate = rate;
            self.frames = 0;
        }
        self.frames += frames;
    }

    /// The milliseconds played so far.
    pub(crate) fn ms(&self) -> u64 {
        match self.rate {
            0 => self.before_ms,
            rate => self.before_ms + self.frames * 1_000 / u64::from(rate),
        }
    }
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
