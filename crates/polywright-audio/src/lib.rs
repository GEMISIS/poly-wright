//! Synthesized UI sound cues, and sound files played on request.
//!
//! Every cue is generated in code, so there are no audio files to license or
//! ship. Cues are rendered once into a [`CueBank`] at startup; playing one only
//! hands a shared buffer to the output, so a click never synthesizes or
//! allocates.
//!
//! A sound file the user plays is decoded a block at a time ([`Decoder`]) on
//! a thread of its own, and handed to the output as a [`TrackStream`] by a
//! [`TrackPlayer`], one track at a time.
//!
//! This crate never touches an audio device: the binary supplies the
//! [`Output`] and the [`TrackOutput`] that do.

mod bank;
mod cue;
mod decode;
#[cfg(test)]
mod fixtures;
mod player;
pub mod synth;
mod track;

pub use bank::CueBank;
pub use cue::Cue;
pub use decode::{Block, Clock, Decoder, Limits, Seeked};
pub use player::{Output, PlayRequest, Player};
/// What tells the reader which container a sound comes in.
pub use symphonia::core::formats::probe::Hint;
/// Where a sound is read from.
pub use symphonia::core::io::MediaSource;
pub use track::{AHEAD, Heard, NO_OUTPUT, TrackOutput, TrackPlayer, TrackStream};
