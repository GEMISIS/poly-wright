//! A sound file decoded block by block ([`Decoder`]): opened, moved to a
//! time, then read one decoded packet at a time, so a long track is never
//! held whole in memory. Reads WAV, MP3, FLAC, Ogg Vorbis, AAC and M4A,
//! and the soundtrack of an MP4, M4V or QuickTime movie. Nothing here
//! touches an audio device.
//!
//! It is the one reading of a sound PolyWright has: what plays, and what
//! is measured of a sound (its length, its loudness), are read by it, so
//! the length shown and the length heard are the same. Measuring reads it
//! within [`Limits`]; playing streams it with none.

use std::fs::File;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::{Error as SymphoniaError, SeekErrorKind};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

/// One stretch of decoded sound.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// Its samples in `[-1.0, 1.0]`, interleaved: one per channel per
    /// frame.
    pub samples: Vec<f32>,
    /// Its rate, in frames a second (never 0).
    pub rate: u32,
    /// How many channels it has (at least 1).
    pub channels: u16,
}

impl Block {
    /// How many frames it holds.
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }
}

/// How much of a sound is read before giving up on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most packets read, of any track.
    pub packets: usize,
    /// The longest the reading may take, from opening it.
    pub budget: Duration,
}

/// Where a seek landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seeked {
    /// At the time asked: the next block starts there.
    There,
    /// At or past the sound's end: there is nothing left to read.
    PastTheEnd,
}

/// A sound being read.
pub struct Decoder {
    /// The container.
    format: Box<dyn FormatReader>,
    /// The sound track's decoder.
    decoder: Box<dyn AudioDecoder>,
    /// The sound track's id.
    track: u32,
    /// How many seconds of what decodes next lie before the time last
    /// sought, to be dropped.
    skip: f64,
    /// What it is read within, and when it was opened; `None` for no
    /// limits.
    limits: Option<(Limits, Instant)>,
    /// The packets read so far, of any track.
    packets: usize,
}

/// Why a source isn't a sound PolyWright reads.
fn unreadable(error: SymphoniaError) -> String {
    format!("it isn't a sound PolyWright reads ({error})")
}

impl Decoder {
    /// The sound file at `path`, its kind told by its extension, read with
    /// no limits (to play it); or why it can't be read.
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|error| format!("it couldn't be opened ({error})"))?;
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default();
        let mut hint = Hint::new();
        hint.with_extension(extension);
        Self::new(Box::new(file), &hint, None)
    }

    /// The sound in `source`, whose container `hint` hints at, read within
    /// `limits` when there are any; or why it can't be read.
    pub fn new(
        source: Box<dyn MediaSource>,
        hint: &Hint,
        limits: Option<Limits>,
    ) -> Result<Self, String> {
        let opened = Instant::now();
        let stream = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
        let format = symphonia::default::get_probe()
            .probe(
                hint,
                stream,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(unreadable)?;
        let (track, params) = format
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
            .map_err(unreadable)?;
        Ok(Self {
            format,
            decoder,
            track,
            skip: 0.0,
            limits: limits.map(|limits| (limits, opened)),
            packets: 0,
        })
    }

    /// Move to `ms` milliseconds in: the next block starts there (within
    /// a frame), or, at or past the sound's end, there is none. Err when
    /// the sound can't be read from there.
    pub fn seek(&mut self, ms: u64) -> Result<Seeked, String> {
        let time = Time::from_millis(i64::try_from(ms).unwrap_or(i64::MAX));
        let to = SeekTo::Time {
            time,
            track_id: Some(self.track),
        };
        let seeked = match self.format.seek(SeekMode::Accurate, to) {
            Ok(seeked) => seeked,
            Err(SymphoniaError::SeekError(SeekErrorKind::OutOfRange)) => {
                return Ok(Seeked::PastTheEnd);
            }
            Err(error) => return Err(format!("it can't be played from there ({error})")),
        };
        self.decoder.reset();
        let base = self
            .format
            .tracks()
            .iter()
            .find(|track| track.id == self.track)
            .and_then(|track| track.time_base);
        let early = seeked.required_ts.get() - seeked.actual_ts.get();
        self.skip = base.map_or(0.0, |base| {
            early.max(0) as f64 * f64::from(base.numer.get()) / f64::from(base.denom.get())
        });
        Ok(Seeked::There)
    }

    /// The next block of sound, `None` at the end. A packet that doesn't
    /// decode is skipped; a file cut short ends where it got to. Err when
    /// a read fails partway, when a block doesn't say how fast it plays,
    /// or past the limits it is read within.
    pub fn next_block(&mut self) -> Result<Option<Block>, String> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(None),
                Err(SymphoniaError::IoError(error))
                    if error.kind() == io::ErrorKind::UnexpectedEof =>
                {
                    return Ok(None);
                }
                Err(error) => return Err(format!("it couldn't be read to the end ({error})")),
            };
            self.packets += 1;
            if let Some((limits, opened)) = self.limits
                && (self.packets > limits.packets || opened.elapsed() > limits.budget)
            {
                return Err("it is too long to read".to_owned());
            }
            // Another track's packet, or one that doesn't decode, gives
            // nothing; so does one wholly before the time sought.
            if packet.track_id == self.track
                && let Ok(buffer) = self.decoder.decode(&packet)
            {
                let rate = buffer.spec().rate();
                if rate == 0 {
                    return Err("it doesn't say how fast it plays".to_owned());
                }
                let channels = buffer.spec().channels().count().max(1);
                let channels = u16::try_from(channels).unwrap_or(u16::MAX);
                let mut samples = Vec::new();
                buffer.copy_to_vec_interleaved(&mut samples);
                let block = self.trim(Block {
                    samples,
                    rate,
                    channels,
                });
                if !block.samples.is_empty() {
                    return Ok(Some(block));
                }
            }
        }
    }

    /// `block` without what lies before the time last sought.
    fn trim(&mut self, mut block: Block) -> Block {
        let rate = f64::from(block.rate);
        let early = (self.skip * rate).round() as usize;
        let frames = early.min(block.frames());
        self.skip = (self.skip - frames as f64 / rate).max(0.0);
        block.samples.drain(..frames * usize::from(block.channels));
        block
    }
}

/// How long a sound has played, counted block by block at the rate each
/// one decoded at, so a stream whose rate changes, or a decoder that plays
/// at another rate than the container says, still adds up.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    /// Whole milliseconds of the runs at earlier rates.
    before_ms: u64,
    /// The rate of the current run, in frames a second.
    rate: u32,
    /// The frames of the current run.
    frames: u64,
}

impl Clock {
    /// `frames` more played at `rate` (never 0).
    pub fn add(&mut self, frames: u64, rate: u32) {
        if rate != self.rate {
            self.before_ms = self.ms();
            self.rate = rate;
            self.frames = 0;
        }
        self.frames += frames;
    }

    /// The milliseconds played so far.
    pub fn ms(&self) -> u64 {
        match self.rate {
            0 => self.before_ms,
            rate => self.before_ms + self.frames * 1_000 / u64::from(rate),
        }
    }
}

#[cfg(test)]
mod tests;
