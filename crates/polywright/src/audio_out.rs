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
//!
//! A sound file the user plays goes to the same mixer, through no second
//! device: the audio thread publishes a [`TrackPlayer`] beside the cue
//! player ([`publish_tracks`]), whose streams are added to the mixer as
//! [`TrackSource`]s. The window plays through the [`Speaker`] over it;
//! with no device, the player says there is no sound output.
use std::num::NonZero;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use polywright_audio::{
    Cue, CueBank, Heard, Output, PlayRequest, Player, TrackOutput, TrackPlayer, TrackStream,
};
use polywright_ui::{CueSink, SoundOut};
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

/// Where the [`TrackPlayer`] for the sound files the user plays is
/// published once the background audio thread has opened the device, or
/// found none. Empty until then.
pub type TrackSlot = Arc<OnceLock<TrackPlayer>>;

/// What a play says before the audio thread has opened the device (the
/// window waits for [`SoundOut::ready`] instead of asking).
pub const NOT_READY: &str = "The sound output isn't ready yet.";

/// One sound file playing: its stream's samples, as the mixer takes them.
/// It plays at its stream's rate and channels; the mixer converts.
pub struct TrackSource(pub TrackStream);

impl Iterator for TrackSource {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        self.0.next_sample()
    }
}

impl Source for TrackSource {
    /// The current span (a block, or a frame of silence) holds its rate
    /// and channels; the next may change them.
    fn current_span_len(&self) -> Option<usize> {
        Some(self.0.span_left())
    }

    fn channels(&self) -> ChannelCount {
        NonZero::new(self.0.channels()).unwrap_or(MONO)
    }

    fn sample_rate(&self) -> SampleRate {
        NonZero::new(self.0.rate()).unwrap_or(FALLBACK_RATE)
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// A [`TrackOutput`] that adds each stream to `mixer`, beside the cues.
pub fn track_output(mixer: Mixer) -> TrackOutput {
    Arc::new(move |stream| mixer.add(TrackSource(stream)))
}

/// Publish, in `slot`, the player for the sound files the user plays:
/// through `mixer` when the device opened, else one that says there is no
/// sound output. A slot that already holds a player keeps it.
pub fn publish_tracks(slot: &OnceLock<TrackPlayer>, mixer: Option<Mixer>) {
    let player = match mixer {
        Some(mixer) => TrackPlayer::new(track_output(mixer)),
        None => TrackPlayer::silent(),
    };
    let _ = slot.set(player);
}

/// The window's [`SoundOut`]: the player in its slot, once published.
pub struct Speaker(pub TrackSlot);

impl SoundOut for Speaker {
    fn ready(&self) -> bool {
        self.0.get().is_some()
    }

    fn play(&self, path: &Path, from_ms: u64) -> Result<(), String> {
        match self.0.get() {
            Some(player) => player.play(path, from_ms),
            None => Err(NOT_READY.to_owned()),
        }
    }

    fn stop(&self) {
        if let Some(player) = self.0.get() {
            player.stop();
        }
    }

    fn heard(&self) -> Heard {
        self.0.get().map_or(Heard::Quiet, TrackPlayer::heard)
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

    /// A mono 16-bit WAV of `frames` frames at the cue rate, each sample
    /// a quarter-scale ramp step (`frame` / 32768).
    fn wav(frames: u32) -> Vec<u8> {
        let data = frames * 2;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(36 + data).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&CUE_SAMPLE_RATE.to_le_bytes());
        bytes.extend_from_slice(&(CUE_SAMPLE_RATE * 2).to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        for frame in 0..frames {
            bytes.extend_from_slice(&(frame as i16).to_le_bytes());
        }
        bytes
    }

    /// `frames` frames of [`wav`], written in `folder`.
    fn wav_file(folder: &tempfile::TempDir, frames: u32) -> std::path::PathBuf {
        let path = folder.path().join("take.wav");
        std::fs::write(&path, wav(frames)).unwrap();
        path
    }

    #[test]
    fn a_track_plays_its_samples_at_its_rate_and_channels() {
        let folder = tempfile::tempdir().unwrap();
        let path = wav_file(&folder, 64);
        let (sent, streams) = std::sync::mpsc::channel();
        let sent = std::sync::Mutex::new(sent);
        let player = TrackPlayer::new(Arc::new(move |stream| {
            let _ = sent.lock().unwrap().send(stream);
        }));
        player.play(&path, 0).unwrap();
        let source = TrackSource(streams.recv().unwrap());
        assert_eq!(source.channels(), MONO);
        assert_eq!(source.sample_rate().get(), CUE_SAMPLE_RATE);
        assert_eq!(source.current_span_len(), Some(64), "one block, one span");
        assert_eq!(source.total_duration(), None);
        let played: Vec<f32> = source.take(4).collect();
        assert_eq!(
            played,
            [0.0, 1.0 / 32_768.0, 2.0 / 32_768.0, 3.0 / 32_768.0]
        );
    }

    #[test]
    fn tracks_go_to_the_cues_mixer_and_the_speaker_follows_them() {
        let folder = tempfile::tempdir().unwrap();
        let path = wav_file(&folder, 64);
        let slot: TrackSlot = Arc::new(OnceLock::new());
        let speaker = Speaker(Arc::clone(&slot));
        // Before the device opens it isn't ready, and a play says so.
        assert!(!speaker.ready());
        assert_eq!(speaker.play(&path, 0), Err(NOT_READY.to_owned()));
        speaker.stop();
        assert_eq!(speaker.heard(), Heard::Quiet);
        let (mixer, mut mixed) = cue_rate_mixer();
        publish_tracks(&slot, Some(mixer));
        assert!(speaker.ready());
        speaker.play(&path, 0).unwrap();
        // The mixer is handed the stream once its first block is decoded;
        // so short a file is then decoded whole.
        slot.get().unwrap().wait();
        let first: Vec<f32> = mixed.by_ref().take(3).collect();
        assert_eq!(first, [0.0, 1.0 / 32_768.0, 2.0 / 32_768.0]);
        assert_eq!(speaker.heard(), Heard::Playing(0));
        speaker.stop();
        assert_eq!(speaker.heard(), Heard::Quiet);
        // A published player is kept.
        publish_tracks(&slot, None);
        assert!(speaker.play(&path, 0).is_ok());
        speaker.stop();
    }

    #[test]
    fn with_no_device_a_play_says_there_is_no_sound_output() {
        let slot: TrackSlot = Arc::new(OnceLock::new());
        publish_tracks(&slot, None);
        let speaker = Speaker(slot);
        let path = std::path::Path::new("take.wav");
        assert_eq!(
            speaker.play(path, 0),
            Err(polywright_audio::NO_OUTPUT.to_owned())
        );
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
