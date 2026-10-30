//! A sound decoded packet by packet, so the file is never held whole: its
//! length counted at the rate each buffer decodes at, its channels and
//! rate, and its samples handed to whoever wants them (a panel's waveform
//! takes each buffer's peaks; a measurement takes none).

use std::io;
use std::time::{Duration, Instant};

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

/// How much of a sound is read before giving up on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most packets read, of any track.
    pub packets: usize,
    /// The longest the reading may take.
    pub budget: Duration,
}

/// The limits every sound is read within: about six hours of MP3 or AAC,
/// and longer than any panel should wait.
pub const LIMITS: Limits = Limits {
    packets: 1_000_000,
    budget: Duration::from_secs(30),
};

/// What reading a sound found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sound {
    /// How long it runs, in milliseconds.
    pub ms: u64,
    /// How many channels it has.
    pub channels: u32,
    /// Its sample rate, in frames a second, of its first buffer.
    pub rate: u32,
}

/// Why a sound couldn't be read.
fn unreadable(error: SymphoniaError) -> String {
    format!("it isn't a sound PolyWright reads ({error})")
}

/// `source`, a sound `hint` says the container of, decoded packet by
/// packet: each buffer's samples, interleaved, go to `sink` with how many
/// channels they hold, and the length is counted at the rate each buffer
/// decodes at. Err when it has no readable audio track, when a read fails
/// partway (only the end of the file ends it), or when it runs past
/// `limits`.
pub fn read(
    source: Box<dyn MediaSource>,
    hint: &Hint,
    limits: Limits,
    sink: &mut dyn FnMut(&[f32], usize),
) -> Result<Sound, String> {
    let started = Instant::now();
    let stream = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            hint,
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
    let mut found: Option<(u32, u32)> = None;
    let mut frames = 0_u64;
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
            found.get_or_insert((u32::try_from(channels).unwrap_or(u32::MAX), rate));
            buffer.copy_to_vec_interleaved(&mut samples);
            sink(&samples, channels);
            let played = (samples.len() / channels) as u64;
            frames += played;
            clock.add(played, rate);
        }
    }
    let Some((channels, rate)) = found.filter(|_| frames > 0) else {
        return Err("it has no sound".to_owned());
    };
    Ok(Sound {
        ms: clock.ms(),
        channels,
        rate,
    })
}

/// How long a sound has played, counted buffer by buffer at the rate each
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
