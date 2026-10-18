//! Cues pre-rendered once at startup.

use std::sync::Arc;

use crate::Cue;

/// Every [`Cue`] rendered once at one sample rate, shared without copying.
pub struct CueBank {
    _private: (),
}

impl CueBank {
    /// Render every cue at `sample_rate`.
    pub fn new(sample_rate: u32) -> Self {
        let _ = sample_rate;
        unimplemented!("work package B2 implements the cue bank")
    }

    /// The sample rate every buffer was rendered at.
    pub fn sample_rate(&self) -> u32 {
        unimplemented!("work package B2 implements the cue bank")
    }

    /// The rendered samples for `cue`. Cloning the `Arc` is all this costs.
    pub fn get(&self, cue: Cue) -> Arc<[f32]> {
        let _ = cue;
        unimplemented!("work package B2 implements the cue bank")
    }
}
