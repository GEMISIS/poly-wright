//! A cut-out's edge, cleaned: no pale or dark fringe where its background
//! was.
//!
//! A model blends its subject into the background over a few pixels. On a
//! chroma key that blend is read from the key's own channels and taken out
//! ([`super::decontaminate`]). On a white or grey background it has no
//! channel of its own: the blend of a dark outline with white is a pale
//! grey, too far from white to be cleared with it, so it stayed, solid,
//! and the live run of 2026-11-19's slime kept a pale outline round one
//! frame.
//!
//! [`unmix`] reads such a pixel as what it is, the subject's own color
//! partly covering the background's. The subject's color is the one found
//! a few pixels further in, past the blend; how much of the pixel it
//! covers is where the pixel stands between that and the background; and
//! the pixel is kept as that color, that much see-through.
//!
//! [`smooth`] scales a picture down without bringing a fringe back. The
//! `image` crate's resize filters weigh each channel alone (checked on
//! 0.25: half a red pixel and half a clear one come out a dark red, the
//! clear pixel's black counted in), so a cleared pixel's color, whatever
//! it is, bleeds into the edge beside it. Colors are weighed by how solid
//! they are instead: premultiplied before the resize and divided back
//! after.

use image::imageops::FilterType;
use image::{ImageBuffer, Rgba, RgbaImage};

use super::{BAND_SHARE, Color, MIN_BAND, distances, keyed, near, rgb};

/// The share of a pixel (from 0 to 1) its subject covers at or past which
/// it is left as drawn.
const WHOLE: f32 = 0.95;

/// The share under which nothing of the subject is left to read, and the
/// pixel is cleared.
const NONE: f32 = 0.05;

/// Unmix the one flat background color in `around` from the edge of the
/// subject left in `pixels` once it was cleared, as the module docs say:
/// each pixel within a few of a clear one ([`MIN_BAND`], [`BAND_SHARE`]).
/// A background of several colors (a checkerboard) has no one color to
/// take out, and nothing is done; nor is a pixel with nothing solid past
/// the band beside it to read the subject's color from (a part thinner
/// than the band), nor one whose subject is the background's own color.
/// A chroma key is unmixed as it is cleared, by its own channels, which
/// tell a blend from a color of the subject's that only lies between the
/// two (a pink cheek at the edge of a green imp on magenta): nothing more
/// is done to it here.
pub(super) fn unmix(pixels: &mut RgbaImage, around: &[Color]) {
    let [back] = around else {
        return;
    };
    if keyed(*back) {
        return;
    }
    let (width, height) = pixels.dimensions();
    let band = MIN_BAND.max(width.max(height) / BAND_SHARE);
    let far = distances(pixels, band);
    let at = |x: u32, y: u32| (y * width + x) as usize;
    // Each pixel's subject color: its own past the band, and in it the
    // mean of those beside it one step further in, worked from the inside
    // out.
    let mut inner: Vec<Option<[f32; 3]>> = pixels
        .pixels()
        .zip(&far)
        .map(|(pixel, far)| (*far > band).then(|| rgb(pixel).map(|channel| channel as f32)))
        .collect();
    for depth in (1..=band).rev() {
        let mut found = Vec::new();
        for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
            if far[at(x, y)] != depth {
                continue;
            }
            let (mut sum, mut count) = ([0.0_f32; 3], 0.0_f32);
            let beside = (-1..=1_i64).flat_map(|dy| (-1..=1_i64).map(move |dx| (dx, dy)));
            for (dx, dy) in beside {
                let (x, y) = ((i64::from(x) + dx) as u32, (i64::from(y) + dy) as u32);
                if x >= width || y >= height || far[at(x, y)] <= depth {
                    continue;
                }
                if let Some(color) = inner[at(x, y)] {
                    sum = [0, 1, 2].map(|channel| sum[channel] + color[channel]);
                    count += 1.0;
                }
            }
            if count > 0.0 {
                found.push((at(x, y), sum.map(|channel| channel / count)));
            }
        }
        for (index, color) in found {
            inner[index] = Some(color);
        }
    }
    let back_f = back.map(|channel| channel as f32);
    for (index, pixel) in pixels.pixels_mut().enumerate() {
        let (Some(subject), true) = (inner[index], (1..=band).contains(&far[index])) else {
            continue;
        };
        if near(subject.map(|channel| channel.round() as i32), *back) {
            continue;
        }
        // Where the pixel stands from the background to the subject.
        let (mut along, mut length) = (0.0, 0.0);
        for channel in 0..3 {
            let reach = subject[channel] - back_f[channel];
            along += (f32::from(pixel[channel]) - back_f[channel]) * reach;
            length += reach * reach;
        }
        let share = (along / length).clamp(0.0, 1.0);
        if share >= WHOLE {
            continue;
        }
        if share < NONE {
            *pixel = Rgba([0, 0, 0, 0]);
            continue;
        }
        for channel in 0..3 {
            let mixed = f32::from(pixel[channel]) - (1.0 - share) * back_f[channel];
            pixel[channel] = (mixed / share).round().clamp(0.0, 255.0) as u8;
        }
        pixel[3] = (f32::from(pixel[3]) * share).round() as u8;
    }
}

/// `pixels` scaled smoothly to `size`, each color weighed by how solid it
/// is, so nothing of a clear pixel's color reaches the edge beside it.
pub(super) fn smooth(pixels: &RgbaImage, (width, height): (u32, u32)) -> RgbaImage {
    let weighed: ImageBuffer<Rgba<f32>, Vec<f32>> =
        ImageBuffer::from_fn(pixels.width(), pixels.height(), |x, y| {
            let pixel = pixels.get_pixel(x, y);
            let solid = f32::from(pixel[3]) / 255.0;
            let channel = |at: usize| f32::from(pixel[at]) / 255.0 * solid;
            Rgba([channel(0), channel(1), channel(2), solid])
        });
    let resized = image::imageops::resize(&weighed, width, height, FilterType::Lanczos3);
    RgbaImage::from_fn(width, height, |x, y| {
        let pixel = resized.get_pixel(x, y);
        let solid = pixel[3].clamp(0.0, 1.0);
        let channel = |at: usize| match solid > 0.0 {
            true => ((pixel[at] / solid).clamp(0.0, 1.0) * 255.0).round() as u8,
            false => 0,
        };
        Rgba([
            channel(0),
            channel(1),
            channel(2),
            (solid * 255.0).round() as u8,
        ])
    })
}

#[cfg(test)]
mod tests;
