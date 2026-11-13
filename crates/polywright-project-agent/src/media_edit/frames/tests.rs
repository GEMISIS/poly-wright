//! Telling a picture that moves from a still one, in each format.

use std::io::Cursor;

use image::codecs::gif::GifEncoder;
use image::{Delay, Frame, RgbaImage};

use super::*;
use crate::tests::media_edit::picture;

const BLUE: [u8; 4] = [0, 0, 255, 255];
const ORANGE: [u8; 4] = [255, 128, 0, 255];

/// A GIF of `width` x `height` that moves: two frames.
pub(crate) fn moving_gif(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let frames = [BLUE, ORANGE].map(|color| {
        let image = RgbaImage::from_pixel(width, height, image::Rgba(color));
        Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1))
    });
    GifEncoder::new(&mut out).encode_frames(frames).unwrap();
    out
}

/// An animated PNG of `width` x `height`: two frames.
pub(crate) fn moving_png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_animated(2, 0).unwrap();
    let mut writer = encoder.write_header().unwrap();
    for color in [BLUE, ORANGE] {
        let frame: Vec<u8> = (0..width * height).flat_map(|_| color).collect();
        writer.write_image_data(&frame).unwrap();
    }
    writer.finish().unwrap();
    out
}

/// A RIFF chunk: its four-letter name, its size and its bytes, padded.
fn chunk(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = name.to_vec();
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    if body.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// A 24-bit little-endian number, as WebP's chunks keep sizes.
fn u24(value: u32) -> [u8; 3] {
    let [a, b, c, _] = value.to_le_bytes();
    [a, b, c]
}

/// An animated WebP of `width` x `height`: two lossless frames, each the
/// still a WebP encoder writes, in the animation's chunks.
pub(crate) fn moving_webp(width: u32, height: u32) -> Vec<u8> {
    let frame = |color: [u8; 4]| {
        let mut still = Cursor::new(Vec::new());
        image::load_from_memory(&picture(width, height, color))
            .unwrap()
            .write_to(&mut still, ImageFormat::WebP)
            .unwrap();
        // RIFF, its size, WEBP: then the one image chunk.
        still.into_inner()[12..].to_vec()
    };
    let mut vp8x = vec![0b0001_0010, 0, 0, 0];
    vp8x.extend(u24(width - 1));
    vp8x.extend(u24(height - 1));
    let mut body = b"WEBP".to_vec();
    body.extend(chunk(b"VP8X", &vp8x));
    body.extend(chunk(b"ANIM", &[0, 0, 0, 0, 0, 0]));
    for color in [BLUE, ORANGE] {
        let mut anmf = Vec::new();
        anmf.extend(u24(0));
        anmf.extend(u24(0));
        anmf.extend(u24(width - 1));
        anmf.extend(u24(height - 1));
        anmf.extend(u24(100));
        anmf.push(0);
        anmf.extend(frame(color));
        body.extend(chunk(b"ANMF", &anmf));
    }
    chunk(b"RIFF", &body)
}

#[test]
fn a_picture_moves_when_it_has_frames_and_a_still_does_not() {
    for (bytes, moving) in [
        (moving_gif(2, 2), true),
        (moving_png(2, 2), true),
        (moving_webp(2, 2), true),
        (picture(2, 2, BLUE), false),
    ] {
        assert_eq!(moves(&bytes), moving);
    }
    for format in [ImageFormat::Gif, ImageFormat::WebP, ImageFormat::Jpeg] {
        let mut still = Cursor::new(Vec::new());
        image::load_from_memory(&picture(2, 2, BLUE))
            .unwrap()
            .write_to(&mut still, format)
            .unwrap();
        assert!(!moves(still.get_ref()), "{format:?}");
    }
    assert!(!moves(b"not a picture"));
}

#[test]
fn a_file_s_frames_are_read_from_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, bytes: &[u8]| {
        let at = dir.path().join(name);
        std::fs::write(&at, bytes).unwrap();
        at
    };
    assert!(file_moves(&write("a.gif", &moving_gif(2, 2))));
    assert!(file_moves(&write("a.png", &moving_png(2, 2))));
    assert!(file_moves(&write("a.webp", &moving_webp(2, 2))));
    assert!(!file_moves(&write("b.png", &picture(2, 2, BLUE))));
    assert!(!file_moves(&dir.path().join("none.gif")));
}
