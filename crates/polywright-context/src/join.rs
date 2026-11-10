//! Segments of one sound or clip, joined into one file: how a part longer
//! than its model makes in one request is made ("a music model makes 30 s
//! a request; the level's track is 90 s"). The agent that makes it asks
//! its model for the segments one after another, each told how the last
//! one ended, and hands them here, through the `media_join` tool PolyWright
//! serves its runs; the joined file is the part.
//!
//! The rules, the same for every agent:
//!
//! - **Sound.** Each segment is decoded (Symphonia, as sounds are measured
//!   in [`crate::measure`]) and the joined sound is written as one 16-bit
//!   WAV. Each seam is a linear crossfade of [`CROSSFADE_MS`], shortened to
//!   a quarter of the shorter segment beside it, so no seam clicks and a
//!   short segment is never faded away; a crossfade never rises above the
//!   louder of the two sounds it blends. Every segment keeps one rate and
//!   one channel count, or the join is refused saying which differs.
//! - **Clip.** Clips are written one after another, cut to cut, through
//!   the system's own video tools ([`media_frames::join`]), never decoded
//!   or re-encoded. Where the system has none (every platform but macOS
//!   for now) the join is refused saying so ([`UNSUPPORTED`]).
//! - **Length.** With a target length the joined file stops there: a sound
//!   is cut with a fade out of [`CROSSFADE_MS`] however little is cut, a
//!   clip at the cut. One that falls short
//!   is kept as it is and the report says by how much, so the part's own
//!   check (its contract) decides whether it lands.
//!
//! What was joined is said in a [`Report`]: each segment's length, where
//! each seam falls and how long its crossfade is, what was cut and what is
//! missing.

use std::fs::File;
use std::path::{Path, PathBuf};

use media_frames::FrameError;
use serde::{Deserialize, Serialize};
use symphonia::core::formats::probe::Hint;

use crate::measure::sound;

/// How long each seam's crossfade is at most, in milliseconds.
pub const CROSSFADE_MS: u64 = 50;

/// Why clips can't be joined on a platform with no video tools of its own.
pub const UNSUPPORTED: &str = "video segments can't be joined on this platform yet: PolyWright \
    joins clips through the system's own video tools, which it reaches on macOS only. Make the \
    clip within one request, or join it on a Mac";

/// What is being joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Media {
    /// Sounds: written as one WAV.
    Audio,
    /// Clips: written cut to cut, in the container the output is named for.
    Video,
}

/// One seam of a joined file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Seam {
    /// The segment it follows, counted from 1.
    pub after: usize,
    /// Where the next segment starts in the joined file, in seconds.
    pub at: f64,
    /// How long the two overlap, faded one into the other, in
    /// milliseconds: 0 for a cut.
    pub crossfade_ms: u64,
}

/// What a join made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// The joined file's type.
    pub mime: String,
    /// How long the joined file runs, in seconds.
    pub seconds: f64,
    /// How long each segment ran, in seconds, in order.
    pub segments: Vec<f64>,
    /// Each seam, in order.
    pub seams: Vec<Seam>,
    /// The length asked for, in seconds, when one was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<f64>,
    /// How much was cut off the end to stop at the target, in seconds.
    pub trimmed: f64,
    /// How much the joined file falls short of the target, in seconds.
    pub short: f64,
}

/// Join `segments`, in their order, as one file of `media` at `out`,
/// stopping at `target` seconds when given; what was made.
///
/// # Errors
///
/// No segments; a segment that can't be read (which, and why); sounds of
/// different rates or channel counts; a clip join the platform can't do
/// ([`UNSUPPORTED`]); the joined file couldn't be written.
pub fn join(
    media: Media,
    segments: &[PathBuf],
    out: &Path,
    target: Option<f64>,
) -> Result<Report, String> {
    if segments.is_empty() {
        return Err("there are no segments to join".to_owned());
    }
    match media {
        Media::Audio => audio(segments, out, target),
        Media::Video => video(segments, out, target),
    }
}

/// A sound, decoded: its samples interleaved.
struct Decoded {
    /// Its samples, every channel's in turn.
    samples: Vec<f32>,
    /// How many channels it has.
    channels: usize,
    /// Its rate, in frames a second.
    rate: u32,
}

impl Decoded {
    /// How many frames it holds.
    fn frames(&self) -> usize {
        self.samples.len() / self.channels
    }
}

/// The sound at `path`, decoded; segment `n` of the join, as an error
/// names it.
fn decode(n: usize, path: &Path) -> Result<Decoded, String> {
    let named = |why: String| format!("segment {n} ({}): {why}", path.display());
    let file = File::open(path).map_err(|error| named(error.to_string()))?;
    let mut hint = Hint::new();
    let extension = path.extension().and_then(|extension| extension.to_str());
    hint.with_extension(extension.unwrap_or_default());
    let mut samples = Vec::new();
    let read = sound::read(Box::new(file), &hint, sound::LIMITS, &mut |buffer, _| {
        samples.extend_from_slice(buffer);
    })
    .map_err(named)?;
    Ok(Decoded {
        samples,
        channels: usize::try_from(read.channels).unwrap_or(1),
        rate: read.rate,
    })
}

/// The rate and channel count every one of `sounds` shares; why not, when
/// one differs from the first.
fn shared(sounds: &[Decoded]) -> Result<(u32, usize), String> {
    let first = (sounds[0].rate, sounds[0].channels);
    match sounds
        .iter()
        .position(|sound| (sound.rate, sound.channels) != first)
    {
        None => Ok(first),
        Some(at) => Err(format!(
            "segment {} is {} Hz with {} channels where segment 1 is {} Hz with {}: a join \
             keeps one rate and channel count, so make every segment alike",
            at + 1,
            sounds[at].rate,
            sounds[at].channels,
            first.0,
            first.1
        )),
    }
}

/// How many frames a seam between sounds `left` and `right` frames long,
/// at `rate`, fades over: [`CROSSFADE_MS`], or a quarter of the shorter.
fn fade_frames(rate: u32, left: usize, right: usize) -> usize {
    let wanted = CROSSFADE_MS * u64::from(rate) / 1_000;
    usize::try_from(wanted)
        .unwrap_or(usize::MAX)
        .min(left / 4)
        .min(right / 4)
}

/// `next`, of `channels` channels, added to the end of `joined`, the two
/// overlapping by `fade` frames, the one faded linearly into the other.
fn splice(joined: &mut Vec<f32>, next: &[f32], channels: usize, fade: usize) {
    let overlap = fade * channels;
    let start = joined.len() - overlap;
    let tail = joined.iter_mut().skip(start);
    for (at, (old, new)) in tail.zip(next).enumerate() {
        let weight = ((at / channels) as f32 + 0.5) / fade as f32;
        *old = *old * (1.0 - weight) + new * weight;
    }
    joined.extend(next.iter().skip(overlap));
}

/// Cut `samples` of `channels` channels to `frames` frames, fading the
/// last `fade` of them out.
fn cut(samples: &mut Vec<f32>, channels: usize, frames: usize, fade: usize) {
    samples.truncate(frames * channels);
    let start = (frames - fade) * channels;
    for (at, sample) in samples.iter_mut().skip(start).enumerate() {
        let left = fade - at / channels;
        *sample *= left as f32 / fade as f32;
    }
}

/// `seconds` to the millisecond.
fn ms(seconds: f64) -> f64 {
    (seconds * 1_000.0).round() / 1_000.0
}

/// The sounds at `segments`, joined at `out` as one WAV.
fn audio(segments: &[PathBuf], out: &Path, target: Option<f64>) -> Result<Report, String> {
    let sounds = segments
        .iter()
        .enumerate()
        .map(|(at, path)| decode(at + 1, path))
        .collect::<Result<Vec<_>, String>>()?;
    let (rate, channels) = shared(&sounds)?;
    let seconds = |frames: usize| ms(frames as f64 / f64::from(rate));
    let mut joined = sounds[0].samples.clone();
    let mut seams = Vec::new();
    for (at, pair) in sounds.windows(2).enumerate() {
        let fade = fade_frames(rate, pair[0].frames(), pair[1].frames());
        let starts = joined.len() / channels - fade;
        splice(&mut joined, &pair[1].samples, channels, fade);
        seams.push(Seam {
            after: at + 1,
            at: seconds(starts),
            crossfade_ms: (fade as u64 * 1_000) / u64::from(rate),
        });
    }
    let frames = joined.len() / channels;
    let most = target.map_or(frames, |target| {
        let wanted = (target * f64::from(rate)).round() as usize;
        wanted.min(frames)
    });
    // Anything cut, however little, fades out over a whole crossfade: a
    // fade only as long as the cut would click.
    let fade = match frames > most {
        true => fade_frames(rate, most, most),
        false => 0,
    };
    cut(&mut joined, channels, most, fade);
    let written = wav(&joined, channels, rate);
    std::fs::write(out, written)
        .map_err(|error| format!("the joined sound couldn't be written: {error}"))?;
    let lengths = sounds.iter().map(|sound| seconds(sound.frames())).collect();
    Ok(report(
        "audio/wav",
        (seconds(most), lengths, seams),
        target,
        seconds(frames - most),
    ))
}

/// `samples`, interleaved over `channels` channels at `rate`, as a 16-bit
/// PCM WAV file.
pub fn wav(samples: &[f32], channels: usize, rate: u32) -> Vec<u8> {
    let channels = u16::try_from(channels).unwrap_or(u16::MAX);
    let data = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX);
    let block = channels * 2;
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
    bytes.extend_from_slice(&block.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        let level = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        bytes.extend_from_slice(&level.to_le_bytes());
    }
    bytes
}

/// What the platform's video tools said, as the join says it: that it has
/// none ([`UNSUPPORTED`]), or what went wrong.
fn said(error: FrameError) -> String {
    match error {
        FrameError::Unsupported => UNSUPPORTED.to_owned(),
        other => other.to_string(),
    }
}

/// The clips at `segments`, joined at `out` cut to cut.
fn video(segments: &[PathBuf], out: &Path, target: Option<f64>) -> Result<Report, String> {
    let most_ms = target.map(|target| (target * 1_000.0).round() as u64);
    let joined = media_frames::join(segments, out, most_ms).map_err(said)?;
    let lengths: Vec<f64> = joined
        .segments_ms
        .iter()
        .map(|length| ms(*length as f64 / 1_000.0))
        .collect();
    let seconds = ms(joined.info.duration_ms as f64 / 1_000.0);
    let mut seams = Vec::new();
    let mut end = 0.0;
    for (at, length) in lengths.iter().enumerate().take(lengths.len() - 1) {
        end = ms(end + length);
        if end < seconds {
            seams.push(Seam {
                after: at + 1,
                at: end,
                crossfade_ms: 0,
            });
        }
    }
    let whole = ms(lengths.iter().sum());
    let mime = match out
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mov"))
    {
        true => "video/quicktime",
        false => "video/mp4",
    };
    let trimmed = ms((whole - seconds).max(0.0));
    Ok(report(mime, (seconds, lengths, seams), target, trimmed))
}

/// The report of a join of `mime` that ran `seconds`, of segments
/// `lengths` long meeting at `seams`, asked for `target` seconds, with
/// `trimmed` seconds cut off its end.
fn report(
    mime: &str,
    (seconds, lengths, seams): (f64, Vec<f64>, Vec<Seam>),
    target: Option<f64>,
    trimmed: f64,
) -> Report {
    let short = target.map_or(0.0, |target| ms((target - seconds).max(0.0)));
    Report {
        mime: mime.to_owned(),
        seconds,
        segments: lengths,
        seams,
        target,
        trimmed,
        short,
    }
}

#[cfg(test)]
mod tests;
