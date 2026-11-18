//! A sound decoded block by block, so the file is never held whole: its
//! length counted at the rate each block decodes at, its channels and
//! rate, and its samples handed to whoever wants them (a panel's waveform
//! takes each block's peaks; a measurement takes none).
//!
//! It is read by the same decoder that plays it
//! ([`polywright_audio::Decoder`]), so the length measured and the length
//! heard are one reading of the file.

use std::time::Duration;

use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSource;

pub use polywright_audio::{Clock, Limits};

/// The limits every sound is read within: about six hours of MP3 or AAC,
/// and longer than any panel should wait.
pub const LIMITS: Limits = Limits {
    packets: 1_000_000,
    budget: Duration::from_secs(30),
};

/// What reading a sound found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sound {
    /// How long it runs, in milliseconds.
    pub ms: u64,
    /// How many channels it has.
    pub channels: u32,
    /// Its sample rate, in frames a second, of its first block.
    pub rate: u32,
}

/// `source`, a sound `hint` says the container of, decoded block by
/// block: each block's samples, interleaved, go to `sink` with how many
/// channels they hold, and the length is counted at the rate each block
/// decodes at. Err when it has no readable audio track, when a read fails
/// partway (only the end of the file ends it), or when it runs past
/// `limits`.
pub fn read(
    source: Box<dyn MediaSource>,
    hint: &Hint,
    limits: Limits,
    sink: &mut dyn FnMut(&[f32], usize),
) -> Result<Sound, String> {
    let mut decoder = polywright_audio::Decoder::new(source, hint, Some(limits))?;
    let mut found: Option<(u32, u32)> = None;
    let mut clock = Clock::default();
    while let Some(block) = decoder.next_block()? {
        found.get_or_insert((u32::from(block.channels), block.rate));
        sink(&block.samples, usize::from(block.channels));
        clock.add(block.frames() as u64, block.rate);
    }
    let (channels, rate) = found.ok_or("it has no sound")?;
    Ok(Sound {
        ms: clock.ms(),
        channels,
        rate,
    })
}
