//! A cut-out's edge unmixed from its background, and scaled without a
//! fringe.

use super::super::{background_colors, clear_background};
use super::*;

const NAVY: [u8; 3] = [20, 40, 120];

/// A 160 pixel picture of `back` with a navy disc in its middle, its edge
/// blended into the background over three pixels, as a model draws one.
fn disc(back: [u8; 3]) -> RgbaImage {
    RgbaImage::from_fn(160, 160, |x, y| {
        let (dx, dy) = (f32::from(x as u16) - 79.5, f32::from(y as u16) - 79.5);
        let cover = ((50.0 - (dx * dx + dy * dy).sqrt()) / 3.0 + 0.5).clamp(0.0, 1.0);
        let mix = |at: usize| {
            (f32::from(NAVY[at]) * cover + f32::from(back[at]) * (1.0 - cover)).round() as u8
        };
        Rgba([mix(0), mix(1), mix(2), 255])
    })
}

/// `picture` with its background cleared; its edge unmixed too when
/// `clean`.
fn cut(mut picture: RgbaImage, clean: bool) -> RgbaImage {
    let around = background_colors(&picture);
    clear_background(&mut picture, &[]);
    if clean {
        unmix(&mut picture, &around);
    }
    picture
}

/// How far the color of the pixel of `pixels` farthest from navy is from
/// it, in its worst channel, among those at least a tenth solid: how much
/// of a fringe shows.
fn fringe(pixels: &RgbaImage) -> i32 {
    let seen = pixels.pixels().filter(|pixel| pixel[3] >= 26);
    let off = |pixel: &Rgba<u8>| {
        let channels = [0, 1, 2].map(|at| (i32::from(pixel[at]) - i32::from(NAVY[at])).abs());
        channels.into_iter().max().unwrap_or_default()
    };
    seen.map(off).max().unwrap_or_default()
}

#[test]
fn a_subject_blended_into_white_or_grey_keeps_no_pale_fringe() {
    for back in [[255, 255, 255], [128, 128, 128], [236, 236, 230]] {
        // Cleared alone, the blend stays: solid pixels well on the way to
        // the background's color.
        let rough = cut(disc(back), false);
        assert!(fringe(&rough) > 60, "{back:?}: {}", fringe(&rough));
        // Unmixed, every pixel left is the disc's own color, the edge
        // partly see-through.
        let clean = cut(disc(back), true);
        assert!(fringe(&clean) <= 12, "{back:?}: {}", fringe(&clean));
        assert!(clean.pixels().any(|pixel| (1..255).contains(&pixel[3])));
        // The disc itself is whole.
        assert_eq!(clean.get_pixel(80, 80), &Rgba([20, 40, 120, 255]));
        let solid = clean.pixels().filter(|pixel| pixel[3] == 255).count();
        assert!(solid > 7000, "{solid}");
    }
}

#[test]
fn a_chroma_key_s_edge_is_the_key_s_own_to_unmix() {
    // The key is taken out of the edge as the picture is cleared, by its
    // own channels; nothing more is done to it here.
    let rough = cut(disc([255, 0, 255]), false);
    let clean = cut(disc([255, 0, 255]), true);
    assert_eq!(rough, clean);
    // No pixel left is magenta: at most a tint of it on the navy.
    let magenta = clean
        .pixels()
        .filter(|pixel| pixel[3] > 0 && pixel[0] > 150 && pixel[2] > 150 && pixel[1] < 110)
        .count();
    assert_eq!(magenta, 0);
}

#[test]
fn a_background_of_several_colors_has_none_to_unmix() {
    let mut board = RgbaImage::from_fn(40, 40, |x, y| match (x / 4 + y / 4) % 2 {
        0 => Rgba([255, 255, 255, 255]),
        _ => Rgba([200, 200, 200, 255]),
    });
    for (x, y) in (10..30).flat_map(|y| (10..30).map(move |x| (x, y))) {
        board.put_pixel(x, y, Rgba([20, 40, 120, 255]));
    }
    assert_eq!(cut(board.clone(), true), cut(board, false));
}

#[test]
fn what_can_t_be_read_as_a_blend_is_left_as_drawn() {
    let white = Rgba([255, 255, 255, 255]);
    let mut picture = RgbaImage::from_pixel(60, 60, white);
    let mut paint = |left: u32, top: u32, width: u32, height: u32, color: [u8; 3]| {
        for (x, y) in (top..top + height).flat_map(|y| (left..left + width).map(move |x| (x, y))) {
            picture.put_pixel(x, y, Rgba([color[0], color[1], color[2], 255]));
        }
    };
    // A solid block; a line two pixels thin beside it, with nothing past
    // the band to read its color from; and a block of a pale color, the
    // background's own, inside a dark outline.
    paint(5, 5, 20, 20, NAVY);
    paint(30, 5, 2, 20, [90, 90, 90]);
    paint(5, 35, 20, 20, [10, 10, 10]);
    paint(6, 36, 18, 18, [250, 250, 250]);
    // A speck of the background's color just inside the block's edge is
    // background showing through, and is cleared.
    paint(6, 12, 1, 1, [255, 255, 255]);
    let rough = cut(picture.clone(), false);
    let clean = cut(picture, true);
    assert_eq!(clean.get_pixel(6, 12)[3], 0);
    let differs = clean
        .enumerate_pixels()
        .filter(|(x, y, pixel)| rough.get_pixel(*x, *y) != *pixel)
        .count();
    assert_eq!(differs, 1);
}

#[test]
fn scaling_down_brings_no_color_of_a_clear_pixel_into_the_edge() {
    // Half the picture solid red, half clear, the clear half holding
    // green, as a cleared pixel may hold anything.
    let picture = RgbaImage::from_fn(8, 8, |x, _| match x < 4 {
        true => Rgba([255, 0, 0, 255]),
        false => Rgba([0, 255, 0, 0]),
    });
    // The `image` crate's own resize weighs each channel alone: the edge
    // comes out part green.
    let plain = image::imageops::resize(&picture, 2, 2, FilterType::Lanczos3);
    let edge = (0..2).map(|x| *plain.get_pixel(x, 0));
    assert!(edge.clone().any(|pixel| pixel[3] > 0 && pixel[1] > 20));
    // Weighed by how solid each is, it stays red.
    let scaled = smooth(&picture, (2, 2));
    let corner = scaled.get_pixel(0, 0);
    assert_eq!((corner[0], corner[1], corner[2]), (255, 0, 0));
    assert!(corner[3] > 200, "{corner:?}");
    assert!(
        scaled
            .pixels()
            .all(|pixel| pixel[3] == 0 || (pixel[0] >= 250 && pixel[1] <= 5)),
        "{:?}",
        scaled.pixels().collect::<Vec<_>>()
    );
    // A picture all clear scales to one all clear.
    let clear = smooth(&RgbaImage::new(8, 8), (2, 2));
    assert!(clear.pixels().all(|pixel| *pixel == Rgba([0, 0, 0, 0])));
}
