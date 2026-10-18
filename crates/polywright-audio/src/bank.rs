//! Cues pre-rendered once at startup.

use std::sync::Arc;

use crate::{Cue, synth};

/// Every [`Cue`] rendered once at one sample rate, shared without copying.
pub struct CueBank {
    /// The rate every buffer was rendered at.
    sample_rate: u32,
    /// One buffer per cue, in [`Cue::ALL`] order, which is also declaration
    /// order, so `cue as usize` indexes it.
    buffers: [Arc<[f32]>; Cue::ALL.len()],
}

impl CueBank {
    /// Render every cue at `sample_rate`.
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            buffers: Cue::ALL.map(|cue| Arc::from(synth::render(cue, sample_rate))),
        }
    }

    /// The sample rate every buffer was rendered at.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The rendered samples for `cue`. Cloning the `Arc` is all this costs.
    pub fn get(&self, cue: Cue) -> Arc<[f32]> {
        Arc::clone(&self.buffers[cue as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bank_holds_every_cue_at_its_rate() {
        for rate in [44_100, 48_000] {
            let bank = CueBank::new(rate);
            assert_eq!(bank.sample_rate(), rate);
            for cue in Cue::ALL {
                assert_eq!(*bank.get(cue), *synth::render(cue, rate), "{cue:?}");
            }
        }
    }

    #[test]
    fn getting_a_cue_shares_one_buffer() {
        let bank = CueBank::new(48_000);
        for cue in Cue::ALL {
            let first = bank.get(cue);
            assert!(Arc::ptr_eq(&first, &bank.get(cue)), "{cue:?}");
            // The bank's copy, plus `first`.
            assert_eq!(Arc::strong_count(&first), 2, "{cue:?}");
        }
    }

    #[test]
    fn all_lists_cues_in_declaration_order() {
        for (i, cue) in Cue::ALL.into_iter().enumerate() {
            assert_eq!(cue as usize, i);
        }
    }
}
