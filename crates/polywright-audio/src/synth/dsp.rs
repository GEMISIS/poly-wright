//! The pure building blocks every cue is made from.
//!
//! Times are in seconds and gains are linear. Everything works in `f64`, so a
//! tone's phase stays exact across a whole cue; [`super::render`] converts to
//! `f32` once at the end.

use std::f64::consts::{PI, TAU};

/// One decaying sine partial of a cue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Tone {
    /// Frequency in Hz.
    pub(super) freq: f64,
    /// Gain relative to the cue's other layers.
    pub(super) gain: f64,
    /// When the tone starts, in seconds from the start of the cue.
    pub(super) onset: f64,
    /// Exponential decay time constant: the tone falls to `1/e` this long
    /// after it starts.
    pub(super) decay: f64,
}

/// A burst of low-passed white noise at the start of a cue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Noise {
    /// Gain relative to the cue's other layers.
    pub(super) gain: f64,
    /// Exponential decay time constant, as for [`Tone::decay`].
    pub(super) decay: f64,
    /// The low-pass cutoff in Hz.
    pub(super) cutoff: f64,
    /// The noise generator's seed. A fixed seed makes every render identical.
    pub(super) seed: u32,
}

/// The whole number of samples in `seconds` at `rate` Hz, rounded to the
/// nearest.
pub(super) fn sample_count(seconds: f64, rate: u32) -> usize {
    (seconds * f64::from(rate)).round() as usize
}

/// A smooth rise from 0 at `x <= 0` to 1 at `x >= 1`: a squared raised cosine.
///
/// It leaves 0 and reaches 1 with zero slope, so nothing that starts or ends
/// on it can pop. Most of the rise happens in the middle of the span: 10% to
/// 90% takes under half of it.
pub(super) fn rise(x: f64) -> f64 {
    let half = 0.5 - 0.5 * (PI * x.clamp(0.0, 1.0)).cos();
    half * half
}

/// The gain `t` seconds after a sound starts: silent before it, a [`rise`]
/// over `attack` seconds, and an exponential decay with time constant `decay`
/// from the start. `attack` and `decay` must be positive.
pub(super) fn envelope(t: f64, attack: f64, decay: f64) -> f64 {
    rise(t / attack) * (-t.max(0.0) / decay).exp()
}

/// `tone` across `len` samples at `rate` Hz, rising over `attack` seconds.
pub(super) fn tone(tone: Tone, attack: f64, len: usize, rate: u32) -> Vec<f64> {
    let rate = f64::from(rate);
    (0..len)
        .map(|i| {
            let t = i as f64 / rate - tone.onset;
            tone.gain * envelope(t, attack, tone.decay) * (TAU * tone.freq * t).sin()
        })
        .collect()
}

/// `len` samples of white noise in `[-1, 1)` from a fixed-seed linear
/// congruential generator.
pub(super) fn white_noise(len: usize, seed: u32) -> Vec<f64> {
    let mut state = seed;
    (0..len)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            // The top 24 bits, scaled from [0, 2^24) onto [-1, 1).
            f64::from(state >> 8) / f64::from(1_u32 << 23) - 1.0
        })
        .collect()
}

/// A one-pole low-pass filter at `cutoff` Hz, applied in place.
pub(super) fn lowpass(samples: &mut [f64], cutoff: f64, rate: u32) {
    let alpha = 1.0 - (-TAU * cutoff / f64::from(rate)).exp();
    let mut state = 0.0;
    for sample in samples {
        state += alpha * (*sample - state);
        *sample = state;
    }
}

/// `noise` across `len` samples at `rate` Hz, rising over `attack` seconds.
pub(super) fn noise(noise: Noise, attack: f64, len: usize, rate: u32) -> Vec<f64> {
    let mut samples = white_noise(len, noise.seed);
    lowpass(&mut samples, noise.cutoff, rate);
    let rate = f64::from(rate);
    for (i, sample) in samples.iter_mut().enumerate() {
        *sample *= noise.gain * envelope(i as f64 / rate, attack, noise.decay);
    }
    samples
}

/// Add `layer` into `into`, sample by sample. A shorter layer only adds to the
/// start.
pub(super) fn mix(into: &mut [f64], layer: &[f64]) {
    for (sum, sample) in into.iter_mut().zip(layer) {
        *sum += sample;
    }
}

/// Fade the last `release` seconds out along [`rise`], so the final sample is
/// exactly zero. `release` must be positive.
pub(super) fn fade_out(samples: &mut [f64], release: f64, rate: u32) {
    let span = release * f64::from(rate);
    for (from_end, sample) in samples.iter_mut().rev().enumerate() {
        *sample *= rise(from_end as f64 / span);
    }
}

/// Scale `samples` so the loudest is `peak` from zero. Silence stays silent.
pub(super) fn normalize(samples: &mut [f64], peak: f64) {
    let loudest = samples.iter().fold(0.0_f64, |max, s| max.max(s.abs()));
    if loudest > 0.0 {
        let scale = peak / loudest;
        for sample in samples {
            *sample *= scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    fn loudest(samples: &[f64]) -> f64 {
        samples.iter().fold(0.0, |max, s| max.max(s.abs()))
    }

    fn sign_changes(samples: &[f64]) -> usize {
        samples
            .windows(2)
            .filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0))
            .count()
    }

    #[test]
    fn sample_count_rounds_seconds_at_the_rate() {
        assert_eq!(sample_count(0.5, RATE), 24_000);
        assert_eq!(sample_count(0.01, 44_100), 441);
        assert_eq!(sample_count(0.0001, RATE), 5);
        assert_eq!(sample_count(0.4 / 48_000.0, RATE), 0);
        assert_eq!(sample_count(1.0, 0), 0);
    }

    #[test]
    fn rise_runs_smoothly_from_zero_to_one() {
        assert_eq!(rise(-1.0), 0.0);
        assert_eq!(rise(0.0), 0.0);
        assert!(close(rise(0.5), 0.25));
        assert_eq!(rise(1.0), 1.0);
        assert_eq!(rise(2.0), 1.0);
        let steps: Vec<f64> = (0..=100).map(|i| rise(f64::from(i) / 100.0)).collect();
        assert!(steps.windows(2).all(|pair| pair[0] <= pair[1]));
        // The first quarter barely moves, which is what keeps an onset quiet.
        let (quarter, three_quarters) = (rise(0.25), rise(0.75));
        assert!(quarter < 0.025, "{quarter}");
        assert!(three_quarters > 0.7, "{three_quarters}");
    }

    #[test]
    fn envelope_rises_then_decays() {
        let (attack, decay) = (0.004, 0.02);
        assert_eq!(envelope(-0.01, attack, decay), 0.0);
        assert_eq!(envelope(0.0, attack, decay), 0.0);
        assert!(close(envelope(attack, attack, decay), (-0.2_f64).exp()));
        assert!(close(envelope(0.1, attack, decay), (-5.0_f64).exp()));
        assert!(envelope(0.002, attack, decay) < envelope(0.004, attack, decay));
        assert!(envelope(0.01, attack, decay) > envelope(0.03, attack, decay));
    }

    #[test]
    fn a_tone_is_silent_before_its_onset_and_rings_at_its_frequency() {
        let shape = Tone {
            freq: 1_000.0,
            gain: 0.5,
            onset: 0.01,
            decay: 1.0,
        };
        let samples = tone(shape, 0.004, sample_count(0.11, RATE), RATE);
        assert_eq!(samples.len(), 5_280);
        let onset = sample_count(0.01, RATE);
        assert!(samples.iter().take(onset + 1).all(|s| *s == 0.0));
        // 0.1 s at 1 kHz is 100 cycles, so 200 sign changes give or take one.
        let changes = sign_changes(&samples[onset + 1..]);
        assert!((199..=201).contains(&changes), "{changes}");
        let peak = loudest(&samples);
        assert!(peak > 0.45 && peak <= 0.5, "{peak}");
    }

    #[test]
    fn white_noise_is_repeatable_bounded_and_centred() {
        let a = white_noise(10_000, 7);
        assert_eq!(a, white_noise(10_000, 7));
        assert_ne!(a, white_noise(10_000, 8));
        assert!(a.iter().all(|s| (-1.0..1.0).contains(s)));
        let mean = a.iter().sum::<f64>() / 10_000.0;
        assert!(mean.abs() < 0.05, "{mean}");
        assert!(loudest(&a) > 0.99);
    }

    #[test]
    fn lowpass_passes_steady_levels_and_damps_the_highest_frequency() {
        let mut steady = vec![1.0; 2_000];
        lowpass(&mut steady, 1_000.0, RATE);
        // The first output moves `alpha` of the way to the input.
        let alpha = 1.0 - (-TAU * 1_000.0 / 48_000.0).exp();
        assert!(close(steady[0], alpha));
        assert!(close(steady[1_999], 1.0));

        let mut nyquist: Vec<f64> = (0..2_000).map(|i| f64::from(1 - 2 * (i % 2))).collect();
        lowpass(&mut nyquist, 1_000.0, RATE);
        let tail = loudest(&nyquist[1_000..]);
        assert!(tail < 0.1, "{tail}");
    }

    #[test]
    fn a_noise_burst_starts_silent_and_dies_away() {
        let burst = Noise {
            gain: 1.0,
            decay: 0.004,
            cutoff: 4_000.0,
            seed: 1,
        };
        let samples = noise(burst, 0.002, sample_count(0.05, RATE), RATE);
        assert_eq!(samples.len(), 2_400);
        assert_eq!(samples[0], 0.0);
        let head = loudest(&samples[..480]);
        let tail = loudest(&samples[1_920..]);
        assert!(head > 0.05 && head <= 1.0, "{head}");
        assert!(tail < 1e-3, "{tail}");
        assert_eq!(samples, noise(burst, 0.002, 2_400, RATE));
    }

    #[test]
    fn mix_adds_sample_by_sample() {
        let mut sum = vec![1.0, 2.0, 3.0];
        mix(&mut sum, &[0.5, -2.0]);
        assert_eq!(sum, [1.5, 0.0, 3.0]);
        mix(&mut sum, &[1.0, 1.0, 1.0, 1.0]);
        assert_eq!(sum, [2.5, 1.0, 4.0]);
    }

    #[test]
    fn fade_out_ends_on_zero_and_leaves_the_start_alone() {
        let mut samples = vec![1.0; 1_000];
        fade_out(&mut samples, 0.001, RATE);
        assert_eq!(samples[999], 0.0);
        assert!(samples.iter().take(952).all(|s| *s == 1.0));
        assert!(close(samples[975], 0.25));
        assert!(samples.windows(2).all(|pair| pair[0] >= pair[1]));

        let mut empty: Vec<f64> = Vec::new();
        fade_out(&mut empty, 0.001, RATE);
        assert!(empty.is_empty());
    }

    #[test]
    fn normalize_scales_the_loudest_sample_to_the_peak() {
        let mut samples = vec![0.1, -0.4, 0.2];
        normalize(&mut samples, 0.8);
        assert!(close(samples[0], 0.2));
        assert!(close(samples[1], -0.8));
        assert!(close(samples[2], 0.4));

        let mut silence = vec![0.0; 4];
        normalize(&mut silence, 0.8);
        assert_eq!(silence, [0.0; 4]);
    }
}
