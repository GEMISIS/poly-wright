use image::{Rgba, RgbaImage};

use super::*;

/// A picture of `width` by `height` whose every pixel is its own colour.
fn checkered(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        Rgba([(x * 5) as u8, (y * 5) as u8, ((x + y) % 2 * 255) as u8, 255])
    })
}

#[test]
fn a_small_square_picture_comes_out_a_whole_multiple_each_pixel_a_square_of_one_colour() {
    let picture = checkered(48, 48);
    let by = factor(Some(picture.dimensions()));
    assert_eq!(by, 21);
    let copy = enlarged(&picture, by);
    assert_eq!(copy.dimensions(), (48 * 21, 48 * 21));
    assert!(copy.width() <= MODEL_SIZE);
    for (x, y, pixel) in copy.enumerate_pixels() {
        assert_eq!(pixel, picture.get_pixel(x / by, y / by), "at {x},{y}");
    }
}

#[test]
fn a_large_picture_is_handed_over_as_it_is() {
    assert_eq!(factor(Some((MODEL_SIZE / 2, 10))), 1);
    assert_eq!(factor(Some((1600, 1600))), 1);
    assert_eq!(factor(Some((10, MODEL_SIZE))), 1);
    let picture = checkered(4, 3);
    assert_eq!(enlarged(&picture, 1), picture);
    assert_eq!(enlarged(&picture, 0), picture);
    // Just under half the size is enlarged twice.
    assert_eq!(factor(Some((MODEL_SIZE / 2 - 1, 1))), 2);
}

#[test]
fn a_picture_that_is_not_square_keeps_its_shape() {
    let picture = checkered(48, 16);
    let by = factor(Some(picture.dimensions()));
    let copy = enlarged(&picture, by);
    assert_eq!(copy.dimensions(), (48 * by, 16 * by));
    assert_eq!(copy.width() / copy.height(), 3);
}

#[test]
fn a_one_pixel_picture_and_a_very_wide_one_never_overflow_or_pass_the_size() {
    assert_eq!(factor(Some((1, 1))), MODEL_SIZE);
    let dot = enlarged(&checkered(1, 1), factor(Some((1, 1))));
    assert_eq!(dot.dimensions(), (MODEL_SIZE, MODEL_SIZE));
    let wide = (300, 1);
    let by = factor(Some(wide));
    assert_eq!(by, 3);
    assert_eq!(enlarged(&checkered(300, 1), by).dimensions(), (900, 3));
    assert_eq!(factor(Some((u32::MAX, 1))), 1);
    assert_eq!(factor(Some((0, 0))), 1);
}

#[test]
fn a_picture_whose_size_can_t_be_read_is_handed_over_as_it_is() {
    assert_eq!(factor(None), 1);
}

#[test]
fn each_picture_gets_its_own_factor_so_a_32_and_a_48_pixel_one_come_out_about_alike() {
    let (key, frame) = (factor(Some((32, 32))), factor(Some((48, 48))));
    assert_eq!((key, frame), (32, 21));
    assert_eq!((32 * key, 48 * frame), (1024, 1008));
}
