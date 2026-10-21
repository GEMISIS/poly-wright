//! `capture`: the current frame as a PNG, encoded off the UI thread.

use std::sync::mpsc::{self, Receiver, TryRecvError};

use egui::ColorImage;
use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};

use super::upload;
use crate::frame::{Frame, FrameHost, FrameImage};

/// Where a snapshot is.
#[derive(Debug, Default)]
pub(crate) enum Snapshot {
    /// None asked for.
    #[default]
    Idle,
    /// Asked for; the pixels aren't in hand yet.
    Wanted,
    /// Encoding on its own thread.
    Encoding(Receiver<Option<Vec<u8>>>),
}

/// What polling a snapshot gave.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Polled {
    /// Nothing to do.
    Idle,
    /// Still working: draw again soon.
    Busy,
    /// The PNG.
    Done(Vec<u8>),
}

impl Snapshot {
    /// Move a wanted snapshot on: take `surface`'s pixels from `frames`
    /// (the CPU frame, or a GPU readback) and start encoding, or hand over
    /// a finished PNG. A host with no frames can't take one.
    pub(crate) fn poll(&mut self, frames: Option<&mut dyn FrameHost>, surface: &str) -> Polled {
        match self {
            Self::Idle => Polled::Idle,
            Self::Wanted => {
                let Some(frames) = frames else {
                    *self = Self::Idle;
                    return Polled::Idle;
                };
                if let Some((size, rgba)) = pixels(frames, surface) {
                    *self = Self::Encoding(start(size, rgba));
                }
                Polled::Busy
            }
            Self::Encoding(done) => match done.try_recv() {
                Ok(Some(png)) => {
                    *self = Self::Idle;
                    Polled::Done(png)
                }
                Err(TryRecvError::Empty) => Polled::Busy,
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    *self = Self::Idle;
                    Polled::Idle
                }
            },
        }
    }
}

/// `surface`'s current pixels as tight straight-alpha RGBA, with their
/// size: a CPU frame's own, or a GPU frame's readback.
fn pixels(frames: &mut dyn FrameHost, surface: &str) -> Option<([usize; 2], Vec<u8>)> {
    let cpu = match frames.frame(surface) {
        Some(Frame {
            size,
            image: FrameImage::Cpu(image),
            ..
        }) => Some((size, upload::bytes(&image, [0, 0, size[0], size[1]]))),
        Some(_) => None,
        None => return None,
    };
    cpu.or_else(|| frames.readback(surface).map(|image| unmultiplied(&image)))
}

/// A readback's pixels as straight-alpha RGBA, with its size.
fn unmultiplied(image: &ColorImage) -> ([usize; 2], Vec<u8>) {
    let rgba = image
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_srgba_unmultiplied())
        .collect();
    (image.size, rgba)
}

/// Encode on a thread of its own; the answer comes on the receiver.
fn start(size: [usize; 2], rgba: Vec<u8>) -> Receiver<Option<Vec<u8>>> {
    let (done, answer) = mpsc::channel();
    std::thread::spawn(move || done.send(encode(size, &rgba)));
    answer
}

/// `rgba` of `size` as a PNG, or `None` when they don't agree.
pub(crate) fn encode([width, height]: [usize; 2], rgba: &[u8]) -> Option<Vec<u8>> {
    let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    if u64::from(width) * u64::from(height) * 4 != rgba.len() as u64 {
        return None;
    }
    let mut png = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive);
    let written = encoder.write_image(rgba, width, height, image::ExtendedColorType::Rgba8);
    written.ok().map(|()| png)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_needs_pixels_that_fit() {
        let png = encode([1, 1], &[1, 2, 3, 255]).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        assert_eq!(encode([2, 2], &[0; 4]), None);
        assert_eq!(encode([usize::MAX, 1], &[0; 4]), None);
        assert_eq!(encode([1, usize::MAX], &[0; 4]), None);
    }

    #[test]
    fn a_failed_encoding_ends_the_snapshot() {
        let (done, answer) = mpsc::channel();
        done.send(None).unwrap();
        let mut snapshot = Snapshot::Encoding(answer);
        assert_eq!(snapshot.poll(None, "s"), Polled::Idle);
        assert_eq!(snapshot.poll(None, "s"), Polled::Idle);
        let (done, answer) = mpsc::channel::<Option<Vec<u8>>>();
        let mut snapshot = Snapshot::Encoding(answer);
        assert_eq!(snapshot.poll(None, "s"), Polled::Busy);
        drop(done);
        assert_eq!(snapshot.poll(None, "s"), Polled::Idle);
        let mut wanted = Snapshot::Wanted;
        assert_eq!(wanted.poll(None, "s"), Polled::Idle);
        assert_eq!(wanted.poll(None, "s"), Polled::Idle);
    }
}
