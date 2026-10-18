//! Plays cues through an output the binary supplies.

use std::sync::Arc;

use crate::{Cue, CueBank};

/// One sound for the output to play.
#[derive(Debug, Clone)]
pub struct PlayRequest {
    /// Mono samples in `[-1.0, 1.0]`, shared with the [`CueBank`].
    pub samples: Arc<[f32]>,
    /// The samples' rate in Hz.
    pub sample_rate: u32,
    /// The gain to apply while playing, in `[0.0, 1.0]`.
    pub gain: f32,
}

/// Where cues go: the binary's audio device, or a recorder in tests.
pub type Output = Box<dyn Fn(PlayRequest) + Send + Sync>;

/// Plays cues from a [`CueBank`] through an [`Output`].
pub struct Player {
    _private: (),
}

impl Player {
    /// A player for `bank` that sends every sound to `output`.
    pub fn new(bank: CueBank, output: Output) -> Self {
        let _ = (bank, output);
        unimplemented!("work package B2 implements the player")
    }

    /// Play `cue` at `volume` (clamped to `[0.0, 1.0]`). A volume of zero
    /// sends nothing to the output.
    pub fn play(&self, cue: Cue, volume: f32) {
        let _ = (cue, volume);
        unimplemented!("work package B2 implements the player")
    }
}
