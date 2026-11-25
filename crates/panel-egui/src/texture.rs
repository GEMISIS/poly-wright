//! Pictures made into textures no larger than the GPU takes.
//!
//! egui panics on a texture with a side longer than the renderer's
//! `max_texture_side` (2048 on some GPUs): a 2096×1184 brand photo in a
//! panel crashed the app every time the panel opened. Every picture is
//! uploaded through [`load`], which scales one that is too big down to fit,
//! keeping its shape. A picture drawn by its UV coordinates (a frame strip,
//! a raster) shows the same, only softer.
//!
//! How a picture is sampled is one rule for every host ([`sampling`]):
//! pixel art keeps its hard edges when it is drawn larger, in a gallery's
//! card, a tile's cell or a canvas alike, and anything else is smoothed.
//! Pixel art is what its part's spec says is ([`pixel_art`]), or what is
//! too small to be anything else.

use egui::{ColorImage, Context, TextureFilter, TextureHandle, TextureOptions};
use image::imageops::FilterType;
use image::{ImageBuffer, Rgba};
use panel_spec::slice::{SliceItem, split_slot};
use serde_json::Value;

/// The longest side a texture may have in `ctx`.
pub fn max_side(ctx: &Context) -> usize {
    ctx.input(|input| input.max_texture_side)
}

/// `size` scaled down, keeping its shape, so neither side passes `max`;
/// `size` itself when it already fits.
pub fn fitted([width, height]: [usize; 2], max: usize) -> [usize; 2] {
    let longest = width.max(height);
    if longest <= max || max == 0 {
        return [width, height];
    }
    let scale = |side: usize| ((side * max) / longest).max(1);
    [scale(width), scale(height)]
}

/// `image`, scaled down so neither side passes `max`.
pub fn fit(image: ColorImage, max: usize) -> ColorImage {
    let [width, height] = fitted(image.size, max);
    if [width, height] == image.size {
        return image;
    }
    let [w, h] = image.size.map(|side| side as u32);
    let buffer = ImageBuffer::from_fn(w, h, |x, y| {
        let pixel = image.pixels[y as usize * image.size[0] + x as usize];
        Rgba(pixel.to_srgba_unmultiplied())
    });
    let small = image::imageops::resize(&buffer, width as u32, height as u32, FilterType::Triangle);
    ColorImage::from_rgba_unmultiplied([width, height], small.as_raw())
}

/// The longest side of a picture taken for pixel art by its size alone:
/// drawn larger it keeps its hard edges (a sprite frame, a small sheet).
pub const PIXEL_ART: u32 = 128;

/// The longest side of one tile or frame of a sheet taken for pixel art
/// by its size alone, however large the sheet of them is.
pub const PIXEL_CELL: u64 = 64;

/// How a picture `size` pixels big is sampled when it is drawn at another
/// size: pixel art (its spec says so, `pixel_art`, or no side of it is
/// over [`PIXEL_ART`]) keeps its hard edges when drawn larger; anything
/// else is smoothed. Drawn smaller, every picture is smoothed.
pub fn sampling([width, height]: [u32; 2], pixel_art: bool) -> TextureOptions {
    match pixel_art || width.max(height) <= PIXEL_ART {
        true => TextureOptions {
            magnification: TextureFilter::Nearest,
            ..TextureOptions::LINEAR
        },
        false => TextureOptions::LINEAR,
    }
}

/// Whether the picture at `slot` of `item` (a slot, or one of its files,
/// `sheet#2`) is pixel art by its part's spec: the spec says `pixel_art`,
/// or cuts it into tiles or frames no larger than [`PIXEL_CELL`] a side
/// (a 16 x 16 tile sheet is pixel art whatever its spec left unsaid, and
/// however many tiles wide it is).
pub fn pixel_art(item: &SliceItem, slot: &str) -> bool {
    let Some(spec) = item.specs.get(split_slot(slot).0).map(|held| &held.spec) else {
        return false;
    };
    let small = |side: u64| side > 0 && side <= PIXEL_CELL;
    let frame = spec["frame_size"].as_str().and_then(|size| {
        let (width, height) = size.split_once('x')?;
        Some(width.parse::<u64>().ok()?.max(height.parse::<u64>().ok()?))
    });
    spec["pixel_art"] == Value::Bool(true)
        || spec["tile_size"].as_u64().is_some_and(small)
        || frame.is_some_and(small)
}

/// `image` as a texture named `name` in `ctx`, scaled down first when it is
/// larger than `ctx` takes.
pub fn load(
    ctx: &Context,
    name: impl Into<String>,
    image: ColorImage,
    options: TextureOptions,
) -> TextureHandle {
    ctx.load_texture(name, fit(image, max_side(ctx)), options)
}

#[cfg(test)]
mod tests;
