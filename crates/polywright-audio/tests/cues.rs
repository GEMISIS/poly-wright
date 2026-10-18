//! Every cue, measured at the two rates audio devices commonly run at: its
//! length, level, edges, determinism, and what makes it sound like itself.

use polywright_audio::{Cue, synth};

const RATES: [u32; 2] = [44_100, 48_000];

/// The length each cue must fall within, in seconds.
fn window(cue: Cue) -> (f64, f64) {
    match cue {
        Cue::Click => (0.025, 0.045),
        Cue::ToggleOn | Cue::ToggleOff => (0.09, 0.13),
        Cue::Confirm => (0.15, 0.22),
        Cue::Error => (0.18, 0.26),
        Cue::Done => (0.25, 0.40),
    }
}

/// What a cue measures as.
#[derive(Debug)]
struct Stats {
    /// Length in seconds.
    seconds: f64,
    /// The loudest sample, from zero.
    peak: f64,
    /// Root-mean-square level.
    rms: f64,
    /// Zero crossings per second over the first half, then the second half:
    /// roughly twice the dominant pitch, and its direction.
    crossings: (f64, f64),
    /// The loudest sample in the first millisecond.
    head: f64,
    /// The loudest sample in the last millisecond.
    tail: f64,
}

fn loudest(samples: &[f32]) -> f64 {
    samples
        .iter()
        .fold(0.0, |max, s| max.max(f64::from(s.abs())))
}

fn crossings_per_second(samples: &[f32], rate: u32) -> f64 {
    let crossings = samples
        .windows(2)
        .filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0))
        .count();
    crossings as f64 * f64::from(rate) / samples.len() as f64
}

fn stats(samples: &[f32], rate: u32) -> Stats {
    let len = samples.len();
    let ms = (rate / 1_000) as usize;
    let energy: f64 = samples.iter().map(|s| f64::from(s * s)).sum();
    let (first, second) = samples.split_at(len / 2);
    Stats {
        seconds: len as f64 / f64::from(rate),
        peak: loudest(samples),
        rms: (energy / len as f64).sqrt(),
        crossings: (
            crossings_per_second(first, rate),
            crossings_per_second(second, rate),
        ),
        head: loudest(&samples[..ms]),
        tail: loudest(&samples[len - ms..]),
    }
}

/// Every cue's stats at `rate`, in [`Cue::ALL`] order.
fn all_stats(rate: u32) -> Vec<Stats> {
    Cue::ALL
        .iter()
        .map(|&cue| stats(&synth::render(cue, rate), rate))
        .collect()
}

/// Whether `a` and `b` differ by more than `fraction` of the larger.
fn apart(a: f64, b: f64, fraction: f64) -> bool {
    (a - b).abs() > fraction * a.max(b)
}

#[test]
fn every_cue_lasts_as_long_as_intended() {
    for rate in RATES {
        for (cue, stats) in Cue::ALL.into_iter().zip(all_stats(rate)) {
            let (shortest, longest) = window(cue);
            assert!(
                (shortest..=longest).contains(&stats.seconds),
                "{cue:?} at {rate} Hz lasts {}s",
                stats.seconds
            );
        }
    }
}

#[test]
fn lengths_scale_with_the_rate() {
    for cue in Cue::ALL {
        let at_44 = synth::render(cue, 44_100).len() as f64 / 44_100.0;
        let at_48 = synth::render(cue, 48_000).len() as f64 / 48_000.0;
        assert!((at_44 - at_48).abs() <= 1.0 / 44_100.0, "{cue:?}");
        let at_96 = synth::render(cue, 96_000).len();
        assert_eq!(at_96, 2 * synth::render(cue, 48_000).len(), "{cue:?}");
    }
}

#[test]
fn every_sample_is_finite_and_in_range() {
    for rate in RATES {
        for cue in Cue::ALL {
            let samples = synth::render(cue, rate);
            assert!(
                samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0),
                "{cue:?} at {rate} Hz"
            );
        }
    }
}

#[test]
fn peaks_leave_headroom_for_mixing() {
    for rate in RATES {
        for (cue, stats) in Cue::ALL.into_iter().zip(all_stats(rate)) {
            assert!(
                (0.5..=0.8).contains(&stats.peak),
                "{cue:?} at {rate} Hz peaks at {}",
                stats.peak
            );
        }
    }
}

#[test]
fn cues_start_and_end_on_silence() {
    for rate in RATES {
        for cue in Cue::ALL {
            let samples = synth::render(cue, rate);
            assert_eq!(samples.first(), Some(&0.0), "{cue:?} at {rate} Hz");
            assert_eq!(samples.last(), Some(&0.0), "{cue:?} at {rate} Hz");
            let stats = stats(&samples, rate);
            // The first millisecond is inside the attack: under -26 dB of the
            // peak. The last is the end of the fade: under -60 dB.
            assert!(stats.head < 0.05 * stats.peak, "{cue:?}: {stats:?}");
            assert!(stats.tail < 0.001 * stats.peak, "{cue:?}: {stats:?}");
        }
    }
}

#[test]
fn rendering_is_deterministic() {
    for rate in RATES {
        for cue in Cue::ALL {
            assert_eq!(
                synth::render(cue, rate),
                synth::render(cue, rate),
                "{cue:?} at {rate} Hz"
            );
        }
    }
}

#[test]
fn cues_are_pairwise_distinguishable() {
    for rate in RATES {
        let stats = all_stats(rate);
        for (i, a) in stats.iter().enumerate() {
            for (j, b) in stats.iter().enumerate().skip(i + 1) {
                let distinct = apart(a.seconds, b.seconds, 0.1)
                    || apart(a.crossings.0, b.crossings.0, 0.15)
                    || apart(a.crossings.1, b.crossings.1, 0.15);
                assert!(
                    distinct,
                    "{:?} and {:?} at {rate} Hz: {a:?} vs {b:?}",
                    Cue::ALL[i],
                    Cue::ALL[j]
                );
            }
        }
    }
}

#[test]
fn a_cue_sounds_the_same_at_either_rate() {
    let at_44 = all_stats(44_100);
    let at_48 = all_stats(48_000);
    for ((cue, a), b) in Cue::ALL.into_iter().zip(&at_44).zip(&at_48) {
        assert!(!apart(a.crossings.0, b.crossings.0, 0.03), "{cue:?}");
        assert!(!apart(a.crossings.1, b.crossings.1, 0.03), "{cue:?}");
        assert!(!apart(a.rms, b.rms, 0.1), "{cue:?}");
    }
}

#[test]
fn each_cue_has_its_character() {
    for rate in RATES {
        let stats = all_stats(rate);
        let of = |cue: Cue| &stats[cue as usize];
        let pitch = |cue: Cue| of(cue).crossings.0 + of(cue).crossings.1;

        // The click is the shortest and brightest: a tick, not a tone.
        for cue in Cue::ALL.into_iter().skip(1) {
            assert!(of(Cue::Click).seconds < of(cue).seconds, "{cue:?}");
            assert!(of(Cue::Click).crossings.0 > of(cue).crossings.0, "{cue:?}");
        }
        // The toggles move in opposite directions over the same two notes.
        let on = of(Cue::ToggleOn).crossings;
        let off = of(Cue::ToggleOff).crossings;
        assert!(on.0 < on.1 && off.0 > off.1, "{on:?} {off:?}");
        // Confirm rises too, but rings for longer.
        let confirm = of(Cue::Confirm);
        assert!(confirm.crossings.0 < confirm.crossings.1, "{confirm:?}");
        assert!(confirm.seconds > of(Cue::ToggleOn).seconds);
        // The error is the lowest cue; the bell is the longest.
        for cue in Cue::ALL {
            assert!(pitch(Cue::Error) <= pitch(cue), "{cue:?}");
            assert!(of(Cue::Done).seconds >= of(cue).seconds, "{cue:?}");
        }
        // The error sits low, in the 200-300 Hz band, so it cannot be shrill.
        let error = of(Cue::Error).crossings;
        assert!(error.0 < 700.0 && error.1 < 700.0, "{error:?}");
    }
}
