//! Sounds and videos for panels' timelines, read on the worker: how long
//! the file runs and, for a sound, its loudness ([`TrackInfo`]).
//!
//! - **WAV** (PCM at 8, 16, 24 or 32 bits, or 32-bit float, extensible
//!   headers included) is decoded here: its length from its header, its
//!   loudness as the peak of each of [`PEAKS`] equal spans.
//! - **MP4 and QuickTime** (`.mp4`, `.m4a`, `.m4v`, `.mov`): only the
//!   length, from the movie header, read box by box without loading the
//!   media.
//! - Anything else has neither: the view says its waveform isn't there
//!   and falls back to the item's own `duration_ms`.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use polywright_context::Store;
use polywright_context::item::ItemKey;
use polywright_core::project_file;
use polywright_core::worker::{DecodedImage, TrackInfo};

/// How many spans a sound's loudness is kept in.
pub(crate) const PEAKS: usize = 1024;

/// The largest WAV file decoded, in bytes.
pub(crate) const MAX_WAV_BYTES: u64 = 256 * 1024 * 1024;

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
    match kind.as_str() {
        "wav" | "wave" => match project_file::read_bytes(root, &path, MAX_WAV_BYTES)? {
            Some(bytes) => {
                wav(&bytes).ok_or_else(|| format!("{path} isn't a WAV PolyWright reads."))
            }
            None => Err(format!("{item}'s {slot} isn't made yet.")),
        },
        "mp4" | "m4a" | "m4v" | "mov" => {
            let full = project_file::contained(root, &path)?;
            let read = File::open(&full).and_then(|mut file| movie_duration(&mut file));
            let duration_ms = read.map_err(|error| format!("{path}: {error}"))?;
            Ok(TrackInfo {
                duration_ms,
                peaks: Vec::new(),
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

/// How a WAV's samples are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Format {
    /// Whether they are floats (else signed integers, or unsigned bytes).
    float: bool,
    /// How many channels each frame holds.
    channels: usize,
    /// Frames a second.
    rate: u32,
    /// Bits a sample.
    bits: u16,
}

impl Format {
    /// The sample at `bytes`, from -1 to 1.
    fn sample(self, bytes: &[u8]) -> f32 {
        match (self.float, self.bits) {
            (true, _) => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            (false, 8) => (f32::from(bytes[0]) - 128.0) / 128.0,
            (false, 16) => f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32_768.0,
            (false, 24) => {
                let value = i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) >> 8;
                value as f32 / 8_388_608.0
            }
            (false, _) => {
                i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32
                    / 2_147_483_648.0
            }
        }
    }
}

/// The `fmt ` chunk's format, when this build reads it.
fn format(chunk: &[u8]) -> Option<Format> {
    let tag = u16::from_le_bytes(bytes_at(chunk, 0)?);
    let channels = u16::from_le_bytes(bytes_at(chunk, 2)?);
    let rate = u32::from_le_bytes(bytes_at(chunk, 4)?);
    let bits = u16::from_le_bytes(bytes_at(chunk, 14)?);
    // An extensible header names its real format first in its sub-format.
    let tag = match tag {
        0xFFFE => u16::from_le_bytes(bytes_at(chunk, 24)?),
        tag => tag,
    };
    let float = match (tag, bits) {
        (1, 8 | 16 | 24 | 32) => false,
        (3, 32) => true,
        _ => return None,
    };
    (channels > 0 && rate > 0).then_some(Format {
        float,
        channels: usize::from(channels),
        rate,
        bits,
    })
}

/// A WAV file's length and loudness, when this build reads it.
pub(crate) fn wav(bytes: &[u8]) -> Option<TrackInfo> {
    if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut at = 12;
    let mut found = None;
    let mut data = None;
    while let Some(id) = bytes.get(at..at + 4) {
        let size = u32::from_le_bytes(bytes_at(bytes, at + 4)?) as usize;
        let body = at + 8;
        let end = body.saturating_add(size).min(bytes.len());
        match id {
            b"fmt " => found = format(&bytes[body..end]),
            b"data" => data = Some(&bytes[body..end]),
            _ => {}
        }
        // Chunks are padded to an even length.
        at = body.saturating_add(size).saturating_add(size % 2);
    }
    let (format, data) = (found?, data?);
    let width = usize::from(format.bits / 8);
    let frame = width * format.channels;
    let frames = data.len() / frame;
    let duration_ms = (frames as u64 * 1_000) / u64::from(format.rate);
    let mut peaks = vec![0.0_f32; PEAKS.min(frames.max(1))];
    let spans = peaks.len();
    for (index, samples) in data.chunks_exact(frame).enumerate() {
        let loudest = samples
            .chunks_exact(width)
            .map(|sample| format.sample(sample).abs())
            .fold(0.0_f32, f32::max);
        let span = &mut peaks[index * spans / frames];
        *span = span.max(loudest.min(1.0));
    }
    Some(TrackInfo {
        duration_ms: Some(duration_ms),
        peaks,
    })
}

/// A big-endian `u32` at `at` in `bytes`.
fn be32(bytes: &[u8], at: usize) -> Option<u64> {
    bytes_at::<4>(bytes, at).map(|raw| u64::from(u32::from_be_bytes(raw)))
}

/// A big-endian `u64` at `at` in `bytes`.
fn be64(bytes: &[u8], at: usize) -> Option<u64> {
    bytes_at::<8>(bytes, at).map(u64::from_be_bytes)
}

/// The length of an MP4 or QuickTime movie, from its `moov/mvhd` box,
/// read box by box; `None` when it has no header.
pub(crate) fn movie_duration<R: Read + Seek>(file: &mut R) -> io::Result<Option<u64>> {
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
