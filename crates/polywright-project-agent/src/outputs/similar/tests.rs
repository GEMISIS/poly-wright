//! Frames that are the same picture, and frames that move.

use image::Rgba;

use super::*;

/// The live run of 2026-11-19's Fiona idle row, as it landed: four 32 by
/// 32 frames, the second and third one picture.
const FIONA_IDLE: &[u8] = include_bytes!("../cutout/fixtures/fiona-idle.png");

/// The same run's Fiona run row: six frames, each its own pose.
const FIONA_RUN: &[u8] = include_bytes!("../cutout/fixtures/fiona-run.png");

fn frames(strip: &[u8]) -> Vec<RgbaImage> {
    let strip = image::load_from_memory(strip).unwrap().to_rgba8();
    (0..strip.width() / 32)
        .map(|at| image::imageops::crop_imm(&strip, at * 32, 0, 32, 32).to_image())
        .collect()
}

/// A 10 pixel picture with a `width` wide red bar down its left.
fn bar(width: u32) -> RgbaImage {
    RgbaImage::from_fn(10, 10, |x, _| match x < width {
        true => Rgba([200, 30, 30, 255]),
        false => Rgba([0, 0, 0, 0]),
    })
}

#[test]
fn what_differs_is_the_share_of_what_is_drawn_that_is_not_the_same() {
    assert_eq!(difference(&bar(5), &bar(5)), 0.0);
    // One column of six drawn in either is drawn in one alone.
    assert_eq!(difference(&bar(5), &bar(6)), 1.0 / 6.0);
    // A shade a little off is the same; another color is not.
    let mut tinted = bar(5);
    let mut recolored = bar(5);
    for y in 0..10 {
        tinted.put_pixel(0, y, Rgba([190, 40, 20, 255]));
        recolored.put_pixel(0, y, Rgba([30, 30, 200, 255]));
    }
    assert_eq!(difference(&bar(5), &tinted), 0.0);
    assert_eq!(difference(&bar(5), &recolored), 0.2);
    // What is nearly see-through in both is not drawn in either.
    let mut ghost = bar(5);
    ghost.put_pixel(9, 9, Rgba([0, 255, 0, 40]));
    assert_eq!(difference(&bar(5), &ghost), 0.0);
    // Nothing drawn in either is the same nothing; two sizes never are.
    assert_eq!(difference(&bar(0), &bar(0)), 0.0);
    assert_eq!(difference(&bar(5), &RgbaImage::new(4, 4)), 1.0);
}

#[test]
fn a_frame_that_is_the_one_before_again_is_found_and_one_that_moves_is_not() {
    assert_eq!(
        repeats(&[bar(5), bar(5), bar(7), bar(7), bar(7)]),
        [2, 4, 5]
    );
    assert_eq!(repeats(&[bar(5)]), [0_u32; 0]);
    // The live run's idle: its third frame is its second again.
    assert_eq!(repeats(&frames(FIONA_IDLE)), [3]);
    // Its run: six poses.
    assert_eq!(repeats(&frames(FIONA_RUN)), [0_u32; 0]);
}
