//! Sound files for the tests: WAVs made in the test, and the few-KB
//! compressed tones the worker's tests keep.

use std::path::{Path, PathBuf};

/// A 16-bit PCM WAV of `frames` frames over `channels` channels at
/// `rate`, each frame's samples its index (so where it starts is read
/// off its first sample: the index over [`i16::MAX`], wrapping).
pub(crate) fn wav(frames: usize, channels: u16, rate: u32) -> Vec<u8> {
    let data = (frames * usize::from(channels) * 2) as u32;
    let block = channels * 2;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
    bytes.extend_from_slice(&block.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for frame in 0..frames {
        let level = (frame % 32_768) as i16;
        for _ in 0..channels {
            bytes.extend_from_slice(&level.to_le_bytes());
        }
    }
    bytes
}

/// The frame a sample of a [`wav`] says it is.
pub(crate) fn frame_of(sample: f32) -> usize {
    (sample * 32_768.0).round() as usize
}

/// The worker's committed tone `name`: about a second, a few KB.
pub(crate) fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../polywright-project-agent/src/panel_host/track/fixtures")
        .join(name);
    std::fs::read(path).unwrap()
}

/// `bytes` written as `name` in `folder`.
pub(crate) fn file(folder: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = folder.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}
