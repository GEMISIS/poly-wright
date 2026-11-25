//! How alike two pictures of one size are, and which frames of a state
//! are the same picture again.
//!
//! Landing dropped a frame only when its file was, byte for byte, the
//! frame before. A model asked for the next pose often draws the last one
//! again, in a file of its own: the live run of 2026-11-24's wizard came
//! back with four idle frames that were one picture once fitted, and the
//! one of 2026-11-19 with two. A state like that does not move.
//!
//! [`difference`] compares what is drawn: the share of the pixels solid in
//! either picture that are solid in only one, or of another shade. It is
//! taken on frames as they are kept, so a difference too small to survive
//! the scale to a frame's size is none. Under [`SAME`] of them, the two
//! are the same picture ([`repeats`]). A pose held a little differently
//! is far above it: the live sheets' frames that read as motion differ by
//! 4% at the least, most by a quarter or more.

use image::RgbaImage;

/// The alpha at or above which a pixel is solid.
const SOLID: u8 = 128;

/// How far apart, in any channel, two solid pixels are before they are of
/// another shade.
const SHADE: i32 = 32;

/// The share of what is drawn (from 0 to 1) under which two pictures that
/// differ by it are the same picture.
pub(crate) const SAME: f32 = 0.02;

/// How much of what `a` and `b` draw differs, from 0 (the same picture) to
/// 1: of the pixels solid in either, the share solid in one alone or of
/// another shade. Pictures of two sizes are not alike at all; two with
/// nothing drawn are the same.
pub(crate) fn difference(a: &RgbaImage, b: &RgbaImage) -> f32 {
    if a.dimensions() != b.dimensions() {
        return 1.0;
    }
    let (mut either, mut differ) = (0_u32, 0_u32);
    for (p, q) in a.pixels().zip(b.pixels()) {
        let solid = (p[3] >= SOLID, q[3] >= SOLID);
        if solid == (false, false) {
            continue;
        }
        let shade = (0..3).any(|at| (i32::from(p[at]) - i32::from(q[at])).abs() > SHADE);
        either += 1;
        differ += u32::from(solid.0 != solid.1 || shade);
    }
    differ as f32 / either.max(1) as f32
}

/// The frames of `frames`, a state's in order, that are the same picture
/// as the frame before them, by number from 1.
pub(crate) fn repeats(frames: &[RgbaImage]) -> Vec<u32> {
    let pairs = frames.windows(2).zip(2..);
    pairs
        .filter(|(pair, _)| difference(&pair[0], &pair[1]) < SAME)
        .map(|(_, n)| n)
        .collect()
}

#[cfg(test)]
mod tests;
