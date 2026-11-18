//! The copy of a small picture an image model is handed, to change or to
//! keep to: enlarged by a whole factor, nearest neighbour, so each pixel
//! of the picture is a crisp square of one colour.
//!
//! An image model draws at about [`MODEL_SIZE`] pixels a side and reads
//! next to nothing from a picture a few dozen pixels across: handed a
//! 48x48 frame to change, it draws a new picture (live run 11, issue
//! #356). So the copy it sees is enlarged to about its own size
//! ([`factor`], [`enlarged`]). Each picture is enlarged by its own factor,
//! so pictures handed over together come out about the same size side by
//! side, whatever sizes they are kept at. Only copies are enlarged: a
//! project's own files never are, and what a model hands back is fitted to
//! the part's size where it lands, as before.
//!
//! This lives beside the kinds' pictures ([`super::animation`],
//! [`super::pieces`]) because the jobs that stage pictures for a model are
//! planned here, and the media editor reaches it through
//! `polywright_core::kind` as they do.

use image::RgbaImage;

/// About the size, in pixels along its longer side, an image model works
/// at, which a small picture is enlarged towards. The picture models
/// PolyWright runs on draw at 1024 to 1600 pixels a side, and Leviath's
/// catalog gives no model's working size, so one size stands for them
/// all: the smallest of them, so no copy is larger than a model draws.
pub const MODEL_SIZE: u32 = 1024;

/// How many times a picture of `size` (width and height) is enlarged: the
/// most whole times that keeps its longer side within [`MODEL_SIZE`].
/// Once, so as it is, when that side is already at least half
/// [`MODEL_SIZE`], or its size could not be read (`None`).
#[must_use]
pub fn factor(size: Option<(u32, u32)>) -> u32 {
    let longest = size.map_or(0, |(width, height)| width.max(height));
    match longest {
        0 => 1,
        side if side >= MODEL_SIZE / 2 => 1,
        side => MODEL_SIZE / side,
    }
}

/// `picture` enlarged `by` times, nearest neighbour: each of its pixels a
/// square of `by` by `by` pixels of its colour. As it is when `by` is one
/// or less.
#[must_use]
pub fn enlarged(picture: &RgbaImage, by: u32) -> RgbaImage {
    let by = by.max(1);
    let (width, height) = picture.dimensions();
    RgbaImage::from_fn(width * by, height * by, |x, y| {
        *picture.get_pixel(x / by, y / by)
    })
}

#[cfg(test)]
mod tests;
