//! Whether a picture moves: a GIF of more than one frame, an animated
//! WebP or an animated PNG. The models that change pictures answer with one
//! still frame, so a picture that moves is never theirs to change, and a
//! change of one never lands as a still.
//!
//! Each format is read only as far as it says: a GIF to its second frame,
//! a WebP and a PNG to the header that marks them animated.

use std::io::{BufRead, BufReader, Cursor, Seek};
use std::path::Path;

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder as _, ImageFormat};

/// Whether the picture of `format` that `reader` reads moves.
fn moving<R: BufRead + Seek>(format: Option<ImageFormat>, reader: R) -> bool {
    match format {
        Some(ImageFormat::Gif) => {
            GifDecoder::new(reader).is_ok_and(|gif| gif.into_frames().take(2).count() > 1)
        }
        Some(ImageFormat::WebP) => WebPDecoder::new(reader).is_ok_and(|webp| webp.has_animation()),
        Some(ImageFormat::Png) => {
            PngDecoder::new(reader).is_ok_and(|png| png.is_apng().unwrap_or(false))
        }
        _ => false,
    }
}

/// Whether the picture `bytes` moves.
pub(crate) fn moves(bytes: &[u8]) -> bool {
    moving(image::guess_format(bytes).ok(), Cursor::new(bytes))
}

/// Whether the picture in the file at `full` moves, read only as far as
/// its format needs; not when it can't be read.
pub(crate) fn file_moves(full: &Path) -> bool {
    let open = || std::fs::File::open(full).map(BufReader::new);
    let reader = open().ok().map(image::ImageReader::new);
    let guessed = reader.and_then(|reader| reader.with_guessed_format().ok());
    let format = guessed.and_then(|reader| reader.format());
    open().is_ok_and(|reader| moving(format, reader))
}

#[cfg(test)]
pub(crate) mod tests;
