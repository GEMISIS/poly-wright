//! Pure DSP: renders each cue into mono samples.
//!
//! Every cue is a recipe: a few decaying sine tones, for the click a short
//! burst of low-passed noise, a fade over the tail and a target peak. Times
//! are in seconds, so a cue lasts as long and sounds the same at any sample
//! rate. Nothing is random: the noise comes from a fixed seed, so every render
//! of a cue is identical.
//!
//! Each layer rises over a few milliseconds (10% to 90% in under half the
//! attack) and decays exponentially, and the whole cue fades out over its
//! last stretch. A cue therefore starts and ends on silence and cannot pop.
//! Peaks sit between 0.5 and 0.8, so several cues can overlap without
//! clipping. The click is the quietest because the ear is most sensitive
//! around its pitch; the low error tone is the loudest for the opposite
//! reason.

mod dsp;

use dsp::{Noise, Tone};

use crate::Cue;

/// How to synthesize one cue.
#[derive(Debug, PartialEq)]
struct Recipe {
    /// The cue's length in seconds.
    length: f64,
    /// How long every layer takes to rise, in seconds.
    attack: f64,
    /// How long the final fade-out lasts, in seconds.
    release: f64,
    /// The loudest sample, from zero.
    peak: f64,
    /// The sine partials, mixed together.
    tones: &'static [Tone],
    /// A noise burst mixed in with the tones, if the cue has one.
    noise: Option<Noise>,
}

/// A soft, crisp tick: a brief 2.4 kHz partial over a lower, slightly longer
/// body, plus a touch of low-passed noise.
static CLICK: Recipe = Recipe {
    length: 0.035,
    attack: 0.004,
    release: 0.010,
    peak: 0.5,
    tones: &[
        Tone {
            freq: 2_400.0,
            gain: 1.0,
            onset: 0.0,
            decay: 0.006,
        },
        Tone {
            freq: 1_150.0,
            gain: 0.4,
            onset: 0.0,
            decay: 0.009,
        },
    ],
    noise: Some(Noise {
        gain: 0.5,
        decay: 0.004,
        cutoff: 4_000.0,
        seed: 0x5EED_C11C,
    }),
};

/// A rising fifth, 660 Hz then 990 Hz, each note with a faint octave that
/// fades first.
static TOGGLE_ON: Recipe = Recipe {
    length: 0.11,
    attack: 0.004,
    release: 0.015,
    peak: 0.6,
    tones: &[
        Tone {
            freq: 660.0,
            gain: 1.0,
            onset: 0.0,
            decay: 0.022,
        },
        Tone {
            freq: 1_320.0,
            gain: 0.15,
            onset: 0.0,
            decay: 0.010,
        },
        Tone {
            freq: 990.0,
            gain: 1.0,
            onset: 0.045,
            decay: 0.025,
        },
        Tone {
            freq: 1_980.0,
            gain: 0.15,
            onset: 0.045,
            decay: 0.010,
        },
    ],
    noise: None,
};

/// [`TOGGLE_ON`]'s mirror image: the same fifth, falling.
static TOGGLE_OFF: Recipe = Recipe {
    length: 0.11,
    attack: 0.004,
    release: 0.015,
    peak: 0.6,
    tones: &[
        Tone {
            freq: 990.0,
            gain: 1.0,
            onset: 0.0,
            decay: 0.022,
        },
        Tone {
            freq: 1_980.0,
            gain: 0.15,
            onset: 0.0,
            decay: 0.010,
        },
        Tone {
            freq: 660.0,
            gain: 1.0,
            onset: 0.045,
            decay: 0.025,
        },
        Tone {
            freq: 1_320.0,
            gain: 0.15,
            onset: 0.045,
            decay: 0.010,
        },
    ],
    noise: None,
};

/// A gentle chime: A5 then C♯6, a rising major third. The first note is still
/// ringing when the second arrives, so the two blend.
static CONFIRM: Recipe = Recipe {
    length: 0.2,
    attack: 0.004,
    release: 0.03,
    peak: 0.6,
    tones: &[
        Tone {
            freq: 880.0,
            gain: 1.0,
            onset: 0.0,
            decay: 0.06,
        },
        Tone {
            freq: 1_760.0,
            gain: 0.2,
            onset: 0.0,
            decay: 0.025,
        },
        Tone {
            freq: 1_108.73,
            gain: 0.9,
            onset: 0.06,
            decay: 0.07,
        },
        Tone {
            freq: 2_217.46,
            gain: 0.18,
            onset: 0.06,
            decay: 0.025,
        },
    ],
    noise: None,
};

/// Two low notes stepping down, D4 then B3. Each has a quieter twin 2% sharp,
/// so it wavers gently instead of ringing true, and a soft third harmonic
/// that makes it hollow rather than bright. No attack is sharp and no
/// partial is high, so it reads as "no" without being harsh.
static ERROR: Recipe = Recipe {
    length: 0.24,
    attack: 0.006,
    release: 0.03,
    peak: 0.7,
    tones: &[
        Tone {
            freq: 293.66,
            gain: 1.0,
            onset: 0.0,
            decay: 0.05,
        },
        Tone {
            freq: 299.53,
            gain: 0.5,
            onset: 0.0,
            decay: 0.05,
        },
        Tone {
            freq: 880.98,
            gain: 0.12,
            onset: 0.0,
            decay: 0.03,
        },
        Tone {
            freq: 246.94,
            gain: 1.0,
            onset: 0.09,
            decay: 0.06,
        },
        Tone {
            freq: 251.88,
            gain: 0.5,
            onset: 0.09,
            decay: 0.06,
        },
        Tone {
            freq: 740.82,
            gain: 0.12,
            onset: 0.09,
            decay: 0.03,
        },
    ],
    noise: None,
};

/// A soft bell on C5: the inharmonic partials of a struck bar (1, 2.76 and
/// 5.4 times the fundamental), each higher one dying away sooner.
static DONE: Recipe = Recipe {
    length: 0.36,
    attack: 0.004,
    release: 0.05,
    peak: 0.65,
    tones: &[
        Tone {
            freq: 523.25,
            gain: 1.0,
            onset: 0.0,
            decay: 0.11,
        },
        Tone {
            freq: 1_444.17,
            gain: 0.4,
            onset: 0.0,
            decay: 0.06,
        },
        Tone {
            freq: 2_825.55,
            gain: 0.12,
            onset: 0.0,
            decay: 0.03,
        },
    ],
    noise: None,
};

/// The recipe for `cue`.
fn recipe(cue: Cue) -> &'static Recipe {
    match cue {
        Cue::Click => &CLICK,
        Cue::ToggleOn => &TOGGLE_ON,
        Cue::ToggleOff => &TOGGLE_OFF,
        Cue::Confirm => &CONFIRM,
        Cue::Error => &ERROR,
        Cue::Done => &DONE,
    }
}

impl Recipe {
    /// Mix every layer, fade the tail and normalize to the peak.
    fn render(&self, sample_rate: u32) -> Vec<f32> {
        let len = dsp::sample_count(self.length, sample_rate);
        let mut samples = vec![0.0; len];
        for &tone in self.tones {
            dsp::mix(
                &mut samples,
                &dsp::tone(tone, self.attack, len, sample_rate),
            );
        }
        if let Some(noise) = self.noise {
            dsp::mix(
                &mut samples,
                &dsp::noise(noise, self.attack, len, sample_rate),
            );
        }
        dsp::fade_out(&mut samples, self.release, sample_rate);
        dsp::normalize(&mut samples, self.peak);
        samples.into_iter().map(|s| s as f32).collect()
    }
}

/// Render `cue` as mono `f32` samples in `[-1.0, 1.0]` at `sample_rate` Hz.
///
/// The same cue and rate always give the same samples. A rate of zero gives
/// no samples.
pub fn render(cue: Cue, sample_rate: u32) -> Vec<f32> {
    recipe(cue).render(sample_rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cue_has_its_own_recipe() {
        let recipes = Cue::ALL.map(recipe);
        for (i, a) in recipes.iter().enumerate() {
            for b in recipes.iter().skip(i + 1) {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn recipes_are_well_formed() {
        for cue in Cue::ALL {
            let r = recipe(cue);
            assert!(r.attack > 0.0 && r.release > 0.0, "{cue:?}");
            assert!(r.release < r.length / 2.0, "{cue:?}");
            assert!((0.5..=0.8).contains(&r.peak), "{cue:?}");
            for tone in r.tones {
                assert!(tone.decay > 0.0 && tone.gain > 0.0, "{cue:?}");
                assert!(tone.onset + r.attack < r.length - r.release, "{cue:?}");
                // Never rumbling, never shrill, and far below the Nyquist
                // limit of any rate an audio device runs at.
                assert!(tone.freq > 200.0 && tone.freq < 4_000.0, "{cue:?}");
            }
        }
    }

    #[test]
    fn the_toggles_mirror_each_other() {
        let notes =
            |r: &Recipe| -> Vec<(f64, f64)> { r.tones.iter().map(|t| (t.freq, t.onset)).collect() };
        assert_eq!(
            notes(&TOGGLE_ON),
            [
                (660.0, 0.0),
                (1_320.0, 0.0),
                (990.0, 0.045),
                (1_980.0, 0.045)
            ]
        );
        assert_eq!(
            notes(&TOGGLE_OFF),
            [
                (990.0, 0.0),
                (1_980.0, 0.0),
                (660.0, 0.045),
                (1_320.0, 0.045)
            ]
        );
        assert_eq!(TOGGLE_ON.length, TOGGLE_OFF.length);
    }

    #[test]
    fn a_zero_rate_renders_nothing() {
        for cue in Cue::ALL {
            assert_eq!(render(cue, 0), Vec::<f32>::new());
        }
    }
}
