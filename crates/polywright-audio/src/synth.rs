//! Pure DSP: renders each cue into mono samples.

use crate::Cue;

/// Render `cue` as mono `f32` samples in `[-1.0, 1.0]` at `sample_rate` Hz.
pub fn render(cue: Cue, sample_rate: u32) -> Vec<f32> {
    let _ = (cue, sample_rate);
    unimplemented!("work package B2 implements the synthesizer")
}
