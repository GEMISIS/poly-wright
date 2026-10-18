//! The bridge from PolyWright's cues to rodio's mixer.
//!
//! `polywright-audio` never touches a device: its [`Player`] hands each cue to
//! an [`Output`] as a [`PlayRequest`] holding a shared `Arc<[f32]>`. This
//! module turns that request into a rodio [`Source`] that reads the shared
//! buffer in place (playing a cue clones an `Arc`, never the samples) and
//! adds it to the device's [`Mixer`].
//!
//! Nothing here runs before the window: the background audio thread opens the
//! device, then renders every cue once and publishes the [`Player`] through a
//! [`PlayerSlot`] ([`publish_player`]). Until it has, the window's
//! [`cue_sink`] drops every cue: an early click is silent rather than late,
//! and start-up never waits on synthesis or the device.
use std::num::NonZero;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use polywright_audio::{Cue, CueBank, Output, PlayRequest, Player};
use polywright_ui::CueSink;
use rodio::mixer::Mixer;
use rodio::{ChannelCount, Sample, SampleRate, Source};

/// The rate cues are rendered at. The mixer resamples to the device's rate,
/// so the bank does not depend on the device.
pub const CUE_SAMPLE_RATE: u32 = 48_000;

/// Cues are mono; the mixer spreads them across the device's channels.
const MONO: ChannelCount = rodio::nz!(1);

/// The rate used if a request ever claims zero Hz.
const FALLBACK_RATE: SampleRate = rodio::nz!(48_000);

/// Where the cue [`Player`] is published once the background audio thread
/// has opened the device and rendered the cues. Empty until then, and forever
/// if no device opens.
pub type PlayerSlot = Arc<OnceLock<Player>>;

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

/// An [`Output`] that adds each request to `mixer`, sharing its samples.
pub fn mix_into(mixer: Mixer) -> Output {
    Box::new(move |request| mixer.add(CueSource::new(request)))
}

/// Render every cue once and publish, in `slot`, a [`Player`] that mixes them
/// into `mixer`. A slot that already holds a player keeps it.
///
/// Called on the audio thread once the device is open: rendering takes tens
/// of milliseconds in an unoptimized build, and the window must not wait for
/// it.
pub fn publish_player(slot: &OnceLock<Player>, mixer: Mixer) {
    let _ = slot.set(Player::new(CueBank::new(CUE_SAMPLE_RATE), mix_into(mixer)));
}

/// The window's [`CueSink`]: plays each cue through the player in `slot`, or
/// drops it while the slot is still empty. Never synthesizes and never
/// blocks.
pub fn cue_sink(slot: PlayerSlot) -> CueSink {
    Box::new(move |cue, volume| play(&slot, cue, volume))
}

fn play(slot: &OnceLock<Player>, cue: Cue, volume: f32) {
    match slot.get() {
        Some(player) => player.play(cue, volume),
        None => tracing::trace!(?cue, "cue dropped: the audio player is not ready yet"),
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

    /// A mixer at the cue rate, so mixed samples come out unresampled.
    fn cue_rate_mixer() -> (Mixer, rodio::mixer::MixerSource) {
        rodio::mixer::mixer(MONO, NonZero::new(CUE_SAMPLE_RATE).unwrap())
    }

    #[test]
    fn the_mixer_output_shares_and_mixes_each_request() {
        let (mixer, mut mixed) = cue_rate_mixer();
        let out = mix_into(mixer);
        let samples: Arc<[f32]> = Arc::from([0.5, 0.25]);
        out(request(&samples, CUE_SAMPLE_RATE, 0.5));
        assert_eq!(Arc::strong_count(&samples), 2, "the mixer holds the buffer");
        let played: Vec<f32> = mixed.by_ref().take(2).collect();
        assert_eq!(played, [0.25, 0.125]);
        assert_eq!(mixed.next(), None);
    }

    #[test]
    fn cues_are_dropped_until_the_player_is_published_then_mixed() {
        let _trace = polywright_testkit::tracing_guard();
        let slot: PlayerSlot = Arc::new(OnceLock::new());
        let sink = cue_sink(Arc::clone(&slot));
        let (mixer, mut mixed) = cue_rate_mixer();

        sink(Cue::Click, 1.0);
        publish_player(&slot, mixer);
        sink(Cue::Click, 1.0);

        let click = polywright_audio::synth::render(Cue::Click, CUE_SAMPLE_RATE);
        let played: Vec<f32> = mixed.by_ref().take(click.len() + 1).collect();
        assert_eq!(played, click, "only the click after publishing plays, once");
    }

    #[test]
    fn a_published_player_is_kept() {
        let slot: PlayerSlot = Arc::new(OnceLock::new());
        let (first, mut first_mixed) = cue_rate_mixer();
        let (second, mut second_mixed) = cue_rate_mixer();
        publish_player(&slot, first);
        publish_player(&slot, second);
        cue_sink(slot)(Cue::Done, 1.0);
        assert!(first_mixed.next().is_some());
        assert_eq!(second_mixed.next(), None);
    }

    #[test]
    fn every_play_shares_one_prerendered_buffer() {
        let bank = CueBank::new(CUE_SAMPLE_RATE);
        let banked = bank.get(Cue::Confirm);
        let played = polywright_testkit::Recorder::new();
        let recorder = played.clone();
        let output: Output = Box::new(move |request| recorder.push(request));
        let slot: PlayerSlot = Arc::new(OnceLock::new());
        assert!(slot.set(Player::new(bank, output)).is_ok());

        let sink = cue_sink(slot);
        sink(Cue::Confirm, 0.4);
        sink(Cue::Confirm, 0.8);

        let requests = played.take();
        let gains: Vec<f32> = requests.iter().map(|r| r.gain).collect();
        assert_eq!(gains, [0.4, 0.8]);
        for request in &requests {
            assert!(
                Arc::ptr_eq(&request.samples, &banked),
                "no copy, no re-render"
            );
        }
    }
}
