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

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use polywright_context::Store;
use polywright_context::item::ItemKey;
use polywright_core::project_file;
use polywright_core::worker::{DecodedImage, TrackInfo};

/// How many spans a sound's loudness is kept in.
pub(crate) const PEAKS: usize = 1024;

/// How many frames each span of loudness covers before it is folded down
/// to [`PEAKS`]; an hour of sound at 48 kHz is about 700,000 spans.
const SPAN: usize = 256;

/// The most boxes looked at while finding a movie's header.
const MAX_BOXES: usize = 4096;

/// The file in `slot` of the item `item` in `store`: its path.
pub(crate) fn part_path(store: &Store, item: &str, slot: &str) -> Result<String, String> {
    let key = ItemKey::parse(item).map_err(|error| error.to_string())?;
    let record = store
        .backend()
        .load_item(&key)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("There is no item {item}."))?;
    record
        .parts
        .iter()
        .find(|part| part.slot == slot)
        .map(|part| part.path.as_str().to_owned())
        .ok_or_else(|| format!("{item} has no {slot} yet."))
}

/// The sound or video in `slot` of the item `item` in `store`, in the
/// project at `root`; or why it can't be read.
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
    let full =
        project_file::contained(root, &path).map_err(|why| format!("{item}'s {slot}: {why}."))?;
    let mut file = File::open(&full).map_err(|error| format!("{path}: {error}"))?;
    match kind.as_str() {
        "wav" | "wave" | "mp3" | "flac" | "ogg" | "oga" | "aac" => {
            decode(file, &kind).map_err(|why| format!("{path}: {why}."))
        }
        // A movie's length is its header's; its soundtrack, when it has
        // one PolyWright reads, gives the waveform.
        "mp4" | "m4a" | "m4v" | "mov" => {
            let duration_ms = movie_duration(&mut file)
                .and_then(|length| file.rewind().map(|()| length))
                .map_err(|error| format!("{path}: {error}"))?;
            let sound = decode(file, &kind).ok();
            Ok(TrackInfo {
                duration_ms: duration_ms.or(sound.as_ref().and_then(|sound| sound.duration_ms)),
                peaks: sound.map(|sound| sound.peaks).unwrap_or_default(),
            })
        }
        _ => Ok(TrackInfo::default()),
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
/// then folded down to at most [`PEAKS`] spans. `extension` hints the
/// container. Err when it has no readable audio track.
pub(crate) fn decode(file: File, extension: &str) -> Result<TrackInfo, String> {
    let stream = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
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
    let decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(unreadable);
    let rate = params
        .sample_rate
        .filter(|rate| *rate > 0)
        .ok_or_else(|| "it doesn't say how fast it plays".to_owned());
    let (mut decoder, rate) = decoder.and_then(|decoder| rate.map(|rate| (decoder, rate)))?;
    let mut spans: Vec<f32> = Vec::new();
    let mut frames = 0_usize;
    let mut samples: Vec<f32> = Vec::new();
    // The end, or a read that can't go on, ends the sound where it got to.
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != id {
            continue;
        }
        // A corrupt packet gives no buffer and is skipped.
        for buffer in decoder.decode(&packet).iter() {
            let channels = buffer.spec().channels().count().max(1);
            buffer.copy_to_vec_interleaved(&mut samples);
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
        }
    }
    if frames == 0 {
        return Err("it has no sound".to_owned());
    }
    Ok(TrackInfo {
        duration_ms: Some(frames as u64 * 1_000 / u64::from(rate)),
        peaks: fold(&spans),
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
/// read box by box; `None` when it has no header.
pub(crate) fn movie_duration(file: &mut dyn Source) -> io::Result<Option<u64>> {
    let end = file.seek(SeekFrom::End(0))?;
    let mut at = 0;
    let mut stop = end;
    for _ in 0..MAX_BOXES {
        if at + 8 > stop {
            return Ok(None);
        }
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0_u8; 16];
        let read = file.read(&mut head)?;
        let size = be32(&head, 0).unwrap_or(0);
        let (size, header) = match size {
            1 if read >= 16 => (be64(&head, 8).unwrap_or(0), 16),
            0 => (stop - at, 8),
            size => (size, 8),
        };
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
                    (Some(scale), Some(length)) if scale > 0 => Some(length * 1_000 / scale),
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
