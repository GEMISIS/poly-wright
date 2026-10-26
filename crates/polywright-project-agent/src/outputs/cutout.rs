//! A picture made to fit its slot's [`ImageSpec`]: cut out of its
//! background, trimmed to what is drawn and scaled to the size.
//!
//! An image model draws large, on a background of its own: Meta's Muse
//! Image answers 1600 by 1600 and has no transparency, so a "transparent"
//! sprite comes with a checkerboard pattern baked into its pixels. The
//! background is found from the picture's border (a flat color, or a
//! checkerboard of two or three), and only the part of it connected to the
//! border is removed, so an eye or a window inside the subject stays.
//!
//! A flat background in a strong color (magenta, a green screen) is a
//! chroma key: no subject is drawn in it, so it is removed wherever it is,
//! the pockets between an arm and a body too ([`keyed`]). The model blends
//! the key into the subject's edge over a few pixels, and a blend with a
//! dark outline is far from the key in every channel, so it isn't cleared
//! with it; once scaled down, such a pixel is a magenta fringe. So the
//! pixels near what was cleared are unmixed, as a keyer decontaminates an
//! edge ([`decontaminate`]): how much of the key each holds is read from
//! how far its key channels stand above the others, and that much is taken
//! out of its color and its opacity.

use image::imageops::FilterType;
use image::{DynamicImage, Rgba, RgbaImage};
use polywright_core::kind::ImageSpec;

/// How far, per color channel, a pixel may be from a background color and
/// still be background.
const TOLERANCE: i32 = 28;

/// The width of the quantizing buckets border colors are counted in.
const BUCKET: i32 = 32;

/// The share of the border, in percent, a color needs to count as
/// background.
const MIN_SHARE: usize = 12;

/// How far apart, at least, the strongest and weakest channels of a flat
/// background are for it to be a chroma key.
const KEY_CHROMA: i32 = 128;

/// The fewest pixels from a cleared one a pixel may be and still hold the
/// key blended in: a model blends over two or three.
const MIN_BAND: u32 = 3;

/// A picture's longer side over this is how far from a cleared pixel the
/// key may be blended in, when that is more than [`MIN_BAND`]: four
/// pixels of a 1600 pixel picture.
const BAND_SHARE: u32 = 400;

/// The least share of the key (from 0 to 1) a pixel near a cleared one
/// holds for it to be unmixed: below it, a subject's own color near the
/// key's (a purple robe, a pink cheek beside magenta) is left as drawn.
const MIN_SPILL: f32 = 0.3;

/// The share of the key past which nothing of the subject is left to read,
/// and the pixel is cleared.
const ALL_KEY: f32 = 0.98;

/// The alpha at or above which a pixel is solid.
const SOLID: u8 = 128;

/// `picture`, made to fit `spec`; `Err` says why it can't be.
pub(crate) fn fit(picture: &DynamicImage, spec: &ImageSpec) -> Result<DynamicImage, String> {
    let mut pixels = picture.to_rgba8();
    if spec.alpha {
        clear_background(&mut pixels);
        pixels =
            trim(&pixels).ok_or("nothing is left of the picture once its background is removed")?;
    }
    let scaled = match spec.dimensions() {
        Some(size) => scale(&pixels, size, spec),
        None => pixels,
    };
    Ok(DynamicImage::ImageRgba8(scaled))
}

/// The colors the border of `pixels` is mostly made of, most common first:
/// one for a flat background, two or three for a checkerboard.
fn background_colors(pixels: &RgbaImage) -> Vec<[i32; 3]> {
    let (width, height) = pixels.dimensions();
    let mut buckets: Vec<([i32; 3], [i64; 3], usize)> = Vec::new();
    let mut border = 0;
    for (x, y, pixel) in pixels.enumerate_pixels() {
        if x != 0 && y != 0 && x != width - 1 && y != height - 1 {
            continue;
        }
        border += 1;
        let color = [
            i32::from(pixel[0]),
            i32::from(pixel[1]),
            i32::from(pixel[2]),
        ];
        let id = color.map(|channel| channel / BUCKET);
        match buckets.iter_mut().find(|bucket| bucket.0 == id) {
            Some(bucket) => {
                for (sum, channel) in bucket.1.iter_mut().zip(color) {
                    *sum += i64::from(channel);
                }
                bucket.2 += 1;
            }
            None => buckets.push((id, color.map(i64::from), 1)),
        }
    }
    buckets.sort_by_key(|bucket| std::cmp::Reverse(bucket.2));
    buckets
        .into_iter()
        .take(3)
        .filter(|bucket| bucket.2 * 100 >= border * MIN_SHARE)
        .map(|(_, sum, count)| sum.map(|channel| (channel / count as i64) as i32))
        .collect()
}

/// Whether `pixel` is see-through or within [`TOLERANCE`] of one of
/// `colors`.
fn is_background(pixel: &Rgba<u8>, colors: &[[i32; 3]]) -> bool {
    pixel[3] < SOLID
        || colors.iter().any(|color| {
            (0..3).all(|channel| (i32::from(pixel[channel]) - color[channel]).abs() <= TOLERANCE)
        })
}

/// Make the background of `pixels` transparent: every background-colored
/// pixel reachable from the border without crossing the subject.
fn clear_background(pixels: &mut RgbaImage) {
    let colors = background_colors(pixels);
    let (width, height) = pixels.dimensions();
    let at = |x: u32, y: u32| (y * width + x) as usize;
    let mut seen = vec![false; (width * height) as usize];
    let mut queue: Vec<(u32, u32)> = Vec::new();
    for x in 0..width {
        queue.push((x, 0));
        queue.push((x, height - 1));
    }
    for y in 0..height {
        queue.push((0, y));
        queue.push((width - 1, y));
    }
    while let Some((x, y)) = queue.pop() {
        if seen[at(x, y)] || !is_background(pixels.get_pixel(x, y), &colors) {
            continue;
        }
        seen[at(x, y)] = true;
        pixels.put_pixel(x, y, Rgba([0, 0, 0, 0]));
        if x > 0 {
            queue.push((x - 1, y));
        }
        if y > 0 {
            queue.push((x, y - 1));
        }
        if x + 1 < width {
            queue.push((x + 1, y));
        }
        if y + 1 < height {
            queue.push((x, y + 1));
        }
    }
    if let [key] = colors.as_slice()
        && keyed(*key)
    {
        clear_key(pixels, *key);
    }
}

/// Whether a flat background of `color` is a chroma key: a strong color no
/// subject is drawn in.
fn keyed(color: [i32; 3]) -> bool {
    let strongest = color.iter().max().copied().unwrap_or_default();
    let weakest = color.iter().min().copied().unwrap_or_default();
    strongest - weakest >= KEY_CHROMA
}

/// Clear every pixel of `pixels` within [`TOLERANCE`] of the chroma `key`,
/// wherever it is, then unmix the key from the pixels near them
/// ([`decontaminate`]).
fn clear_key(pixels: &mut RgbaImage, key: [i32; 3]) {
    for pixel in pixels.pixels_mut() {
        let near =
            (0..3).all(|channel| (i32::from(pixel[channel]) - key[channel]).abs() <= TOLERANCE);
        if near {
            *pixel = Rgba([0, 0, 0, 0]);
        }
    }
    decontaminate(pixels, key);
}

/// How far each pixel of `pixels` is from a clear one, stepping across
/// sides and corners alike (a blend runs as wide on a diagonal edge), up
/// to `band`; farther is `u32::MAX`.
fn distances(pixels: &RgbaImage, band: u32) -> Vec<u32> {
    let (width, height) = pixels.dimensions();
    let at = |x: u32, y: u32| (y * width + x) as usize;
    let mut far = vec![u32::MAX; (width * height) as usize];
    let mut queue = std::collections::VecDeque::new();
    for (x, y, pixel) in pixels.enumerate_pixels() {
        if pixel[3] == 0 {
            far[at(x, y)] = 0;
            queue.push_back((x, y));
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        let next = far[at(x, y)] + 1;
        if next > band {
            continue;
        }
        let around = (-1..=1_i64).flat_map(|dy| (-1..=1_i64).map(move |dx| (dx, dy)));
        for (dx, dy) in around {
            let (x, y) = ((i64::from(x) + dx) as u32, (i64::from(y) + dy) as u32);
            if x < width && y < height && far[at(x, y)] == u32::MAX {
                far[at(x, y)] = next;
                queue.push_back((x, y));
            }
        }
    }
    far
}

/// How much of the chroma `key` `pixel` holds, from 0 to 1: how far its key
/// channels (those the key is strong in) stand above its others, against
/// how far the key's own do.
fn key_share(pixel: &Rgba<u8>, key: [i32; 3]) -> f32 {
    let strongest = key.iter().max().copied().unwrap_or_default();
    let weakest = key.iter().min().copied().unwrap_or_default();
    let middle = (strongest + weakest) / 2;
    let (mut low, mut high) = (i32::MAX, i32::MIN);
    let (mut key_low, mut key_high) = (i32::MAX, i32::MIN);
    for channel in 0..3 {
        let value = i32::from(pixel[channel]);
        match key[channel] > middle {
            true => {
                low = low.min(value);
                key_low = key_low.min(key[channel]);
            }
            false => {
                high = high.max(value);
                key_high = key_high.max(key[channel]);
            }
        }
    }
    let contrast = (key_low - key_high).max(1) as f32;
    ((low - high) as f32 / contrast).clamp(0.0, 1.0)
}

/// Take the chroma `key` blended into the subject's edge out of `pixels`:
/// each pixel within a few of a clear one ([`MIN_BAND`], [`BAND_SHARE`])
/// that holds at least [`MIN_SPILL`] of the key has that share taken out of
/// its opacity, and its color unmixed from the key's, so what is left is
/// the subject's own color, partly see-through.
fn decontaminate(pixels: &mut RgbaImage, key: [i32; 3]) {
    let (width, height) = pixels.dimensions();
    let band = MIN_BAND.max(width.max(height) / BAND_SHARE);
    let far = distances(pixels, band);
    for (index, pixel) in pixels.pixels_mut().enumerate() {
        if far[index] == 0 || far[index] > band {
            continue;
        }
        let share = key_share(pixel, key);
        if share < MIN_SPILL {
            continue;
        }
        if share >= ALL_KEY {
            *pixel = Rgba([0, 0, 0, 0]);
            continue;
        }
        let left = 1.0 - share;
        for channel in 0..3 {
            let mixed = f32::from(pixel[channel]) - share * key[channel] as f32;
            pixel[channel] = (mixed / left).round().clamp(0.0, 255.0) as u8;
        }
        pixel[3] = (f32::from(pixel[3]) * left).round() as u8;
    }
}

/// `pixels` cut down to the box of its visible pixels; `None` when none is.
fn trim(pixels: &RgbaImage) -> Option<RgbaImage> {
    let mut found: Option<(u32, u32, u32, u32)> = None;
    for (x, y, _) in pixels.enumerate_pixels().filter(|(_, _, p)| p[3] > 0) {
        let (left, top, right, bottom) = found.unwrap_or((x, y, x, y));
        found = Some((left.min(x), top.min(y), right.max(x), bottom.max(y)));
    }
    let (left, top, right, bottom) = found?;
    Some(
        image::imageops::crop_imm(pixels, left, top, right - left + 1, bottom - top + 1).to_image(),
    )
}

/// `pixels` scaled to `size`: a cut-out picture fits it, centered on a
/// transparent canvas, and any other fills it. Pixel art keeps hard edges.
fn scale(pixels: &RgbaImage, size: (u32, u32), spec: &ImageSpec) -> RgbaImage {
    let (width, height) = size;
    let filter = match spec.pixel_art {
        true => FilterType::Nearest,
        false => FilterType::Lanczos3,
    };
    let (source_width, source_height) = pixels.dimensions();
    let (fit_width, fit_height) = match spec.alpha {
        true => {
            let ratio = f64::min(
                f64::from(width) / f64::from(source_width),
                f64::from(height) / f64::from(source_height),
            );
            let side = |length: u32, limit: u32| {
                ((f64::from(length) * ratio).round() as u32).clamp(1, limit)
            };
            (side(source_width, width), side(source_height, height))
        }
        false => (width, height),
    };
    let mut resized = image::imageops::resize(pixels, fit_width, fit_height, filter);
    if spec.pixel_art {
        for pixel in resized.pixels_mut() {
            pixel[3] = if pixel[3] >= SOLID { 255 } else { 0 };
        }
    }
    let mut canvas = RgbaImage::new(width, height);
    image::imageops::overlay(
        &mut canvas,
        &resized,
        i64::from((width - fit_width) / 2),
        i64::from((height - fit_height) / 2),
    );
    canvas
}

#[cfg(test)]
mod tests;
