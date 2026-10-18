//! Synthesized UI sound cues.
//!
//! Every cue is generated in code, so there are no audio files to license or
//! ship. Cues are rendered once into a [`CueBank`] at startup; playing one only
//! hands a shared buffer to the output, so a click never synthesizes or
//! allocates. This crate never touches an audio device: the binary supplies the
//! [`Output`] that does.

mod bank;
mod cue;
mod player;
pub mod synth;

pub use bank::CueBank;
pub use cue::Cue;
pub use player::{Output, PlayRequest, Player};
