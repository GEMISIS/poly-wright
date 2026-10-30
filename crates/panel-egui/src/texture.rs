//! Pictures made into textures no larger than the GPU takes.
//!
//! egui panics on a texture with a side longer than the renderer's
//! `max_texture_side` (2048 on some GPUs): a 2096×1184 brand photo in a
//! panel crashed the app every time the panel opened. Every picture is
//! uploaded through [`load`], which scales one that is too big down to fit,
//! keeping its shape. A picture drawn by its UV coordinates (a frame strip,
//! a raster) shows the same, only softer.

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::imageops::FilterType;
use image::{ImageBuffer, Rgba};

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
