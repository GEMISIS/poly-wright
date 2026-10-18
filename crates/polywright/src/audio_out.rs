//! The bridge from PolyWright's cues to rodio's mixer.
//!
//! `polywright-audio` never touches a device: its [`Player`] hands each cue to
//! an [`Output`] as a [`PlayRequest`] holding a shared `Arc<[f32]>`. This
//! module turns that request into a rodio [`Source`] that reads the shared
//! buffer in place (playing a cue clones an `Arc`, never the samples) and
//! adds it to the device's [`Mixer`].
//!
//! The device opens on a background thread, so the mixer arrives later than
//! the window. Until it does, [`output`] drops every request: an early click
//! is silent rather than late or blocking.
//!
//! [`Player`]: polywright_audio::Player

use std::num::NonZero;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use polywright_audio::{Output, PlayRequest};
use rodio::mixer::Mixer;
use rodio::{ChannelCount, Sample, SampleRate, Source};

/// The rate cues are rendered at. The mixer resamples to the device's rate,
/// so the bank can be built before the device has opened.
pub const CUE_SAMPLE_RATE: u32 = 48_000;

/// Cues are mono; the mixer spreads them across the device's channels.
const MONO: ChannelCount = rodio::nz!(1);

/// The rate used if a request ever claims zero Hz.
const FALLBACK_RATE: SampleRate = rodio::nz!(48_000);

/// Where the device's mixer is published once the background thread has
/// opened it. Empty until then, and forever if no device opens.
pub type MixerSlot = Arc<OnceLock<Mixer>>;

/// One cue playing: a shared buffer read from start to end, scaled by a gain.
#[derive(Debug, Clone)]
pub struct CueSource {
    samples: Arc<[f32]>,
    position: usize,
    gain: f32,
    sample_rate: SampleRate,
}

impl CueSource {
    /// A source that plays `request` once. Shares the request's buffer.
    pub fn new(request: PlayRequest) -> Self {
        Self {
            samples: request.samples,
            position: 0,
            gain: request.gain,
            sample_rate: NonZero::new(request.sample_rate).unwrap_or(FALLBACK_RATE),
        }
    }
}

impl Iterator for CueSource {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        let sample = self.samples.get(self.position)?;
        self.position += 1;
        Some(sample * self.gain)
    }
}

impl Source for CueSource {
    fn current_span_len(&self) -> Option<usize> {
        // The whole cue is one span, as rodio's own buffers report it; zero
        // once it has all been read.
        if self.position >= self.samples.len() {
            Some(0)
        } else {
            Some(self.samples.len())
        }
    }

    fn channels(&self) -> ChannelCount {
        MONO
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        let frames = self.samples.len() as f64;
        Some(Duration::from_secs_f64(
            frames / f64::from(self.sample_rate.get()),
        ))
    }
}

/// An [`Output`] that plays each request through the mixer in `slot`, or
/// drops it while the slot is still empty.
pub fn output(slot: MixerSlot) -> Output {
    Box::new(move |request| play(&slot, request))
}

fn play(slot: &OnceLock<Mixer>, request: PlayRequest) {
    match slot.get() {
        Some(mixer) => mixer.add(CueSource::new(request)),
        None => tracing::trace!("cue dropped: the audio device is not open yet"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(samples: &Arc<[f32]>, sample_rate: u32, gain: f32) -> PlayRequest {
        PlayRequest {
            samples: Arc::clone(samples),
            sample_rate,
            gain,
        }
    }

    #[test]
    fn a_cue_plays_its_samples_scaled_by_the_gain_then_ends() {
        let samples: Arc<[f32]> = Arc::from([0.5, -1.0, 0.25]);
        let mut source = CueSource::new(request(&samples, 24_000, 0.5));
        assert_eq!(source.channels().get(), 1);
        assert_eq!(source.sample_rate().get(), 24_000);
        assert_eq!(source.current_span_len(), Some(3));
        assert_eq!(
            source.total_duration(),
            Some(Duration::from_secs_f64(3.0 / 24_000.0))
        );
        let played: Vec<f32> = source.by_ref().collect();
        assert_eq!(played, [0.25, -0.5, 0.125]);
        assert_eq!(source.next(), None);
        assert_eq!(source.current_span_len(), Some(0));
    }

    #[test]
    fn playing_shares_the_buffer_instead_of_copying_it() {
        let samples: Arc<[f32]> = Arc::from([0.1; 4]);
        let source = CueSource::new(request(&samples, CUE_SAMPLE_RATE, 1.0));
        assert_eq!(Arc::strong_count(&samples), 2);
        drop(source);
        assert_eq!(Arc::strong_count(&samples), 1);
    }

    #[test]
    fn a_zero_rate_falls_back_instead_of_panicking() {
        let samples: Arc<[f32]> = Arc::from([0.0]);
        let source = CueSource::new(request(&samples, 0, 1.0));
        assert_eq!(source.sample_rate(), FALLBACK_RATE);
    }

    #[test]
    fn requests_are_dropped_until_the_mixer_arrives_then_mixed() {
        let _trace = polywright_testkit::tracing_guard();
        let slot: MixerSlot = Arc::new(OnceLock::new());
        let out = output(Arc::clone(&slot));
        let samples: Arc<[f32]> = Arc::from([0.5, 0.25]);

        out(request(&samples, CUE_SAMPLE_RATE, 1.0));
        assert_eq!(Arc::strong_count(&samples), 1, "nothing kept the cue");

        let (mixer, mut mixed) = rodio::mixer::mixer(MONO, FALLBACK_RATE);
        assert!(slot.set(mixer).is_ok());
        out(request(&samples, CUE_SAMPLE_RATE, 0.5));
        let played: Vec<f32> = mixed.by_ref().take(2).collect();
        assert_eq!(played, [0.25, 0.125]);
        assert_eq!(mixed.next(), None);
    }
}
