//! Cutting a picture out of its background and scaling it.

use super::*;

/// A real Muse Image answer, shrunk: a slime on a baked-in checkerboard.
const SLIME: &[u8] = include_bytes!("fixtures/slime-checkerboard.webp");

fn spec(size: Option<&str>, alpha: bool, pixel_art: bool) -> ImageSpec {
    ImageSpec {
        size: size.map(str::to_string),
        alpha,
        pixel_art,
    }
}

fn slime() -> DynamicImage {
    image::load_from_memory(SLIME).unwrap()
}

/// A `w` by `h` picture of `back` with a `size` square of `fore` at `at`.
fn square(w: u32, h: u32, back: [u8; 4], fore: [u8; 4], at: (u32, u32), size: u32) -> DynamicImage {
    let mut pixels = RgbaImage::from_pixel(w, h, Rgba(back));
    for y in at.1..at.1 + size {
        for x in at.0..at.0 + size {
            pixels.put_pixel(x, y, Rgba(fore));
        }
    }
    DynamicImage::ImageRgba8(pixels)
}

#[test]
fn a_baked_checkerboard_becomes_transparent_and_the_subject_is_scaled_to_the_size() {
    let fitted = fit(&slime(), &spec(Some("64x64"), true, true))
        .unwrap()
        .to_rgba8();
    assert_eq!(fitted.dimensions(), (64, 64));
    // The corners were background; the middle is the slime.
    assert_eq!(fitted.get_pixel(0, 0)[3], 0);
    assert_eq!(fitted.get_pixel(63, 63)[3], 0);
    assert_eq!(fitted.get_pixel(32, 40)[3], 255);
    // Pixel art keeps hard edges: every pixel is solid or clear.
    assert!(
        fitted
            .pixels()
            .all(|pixel| pixel[3] == 0 || pixel[3] == 255)
    );
    // The slime fills the frame once trimmed: something solid touches
    // every side's middle band.
    let solid = |x: u32, y: u32| fitted.get_pixel(x, y)[3] == 255;
    assert!(
        (0..64).any(|x| solid(x, 0) || solid(x, 63))
            || (0..64).any(|y| solid(0, y) || solid(63, y))
    );
}

#[test]
fn an_inner_patch_the_color_of_the_background_stays() {
    let mut picture = square(40, 40, [255, 255, 255, 255], [200, 0, 0, 255], (10, 10), 20);
    if let DynamicImage::ImageRgba8(pixels) = &mut picture {
        pixels.put_pixel(20, 20, Rgba([255, 255, 255, 255]));
    }
    let fitted = fit(&picture, &spec(None, true, false)).unwrap().to_rgba8();
    assert_eq!(fitted.dimensions(), (20, 20));
    assert_eq!(fitted.get_pixel(10, 10), &Rgba([255, 255, 255, 255]));
    assert_eq!(fitted.get_pixel(0, 0), &Rgba([200, 0, 0, 255]));
}

#[test]
fn a_wide_subject_fits_the_size_centered_and_a_picture_without_alpha_fills_it() {
    let mut picture = RgbaImage::from_pixel(40, 40, Rgba([255, 255, 255, 255]));
    for x in 5..35 {
        for y in 15..25 {
            picture.put_pixel(x, y, Rgba([0, 0, 0, 255]));
        }
    }
    let picture = DynamicImage::ImageRgba8(picture);
    let fitted = fit(&picture, &spec(Some("20x20"), true, false))
        .unwrap()
        .to_rgba8();
    assert_eq!(fitted.dimensions(), (20, 20));
    assert_eq!(fitted.get_pixel(10, 0)[3], 0, "centered, with room above");
    assert_eq!(fitted.get_pixel(10, 10)[3], 255);
    assert_eq!(fitted.get_pixel(10, 19)[3], 0);
    // Without alpha the whole picture is scaled to the size, background and all.
    let filled = fit(&picture, &spec(Some("20x20"), false, false))
        .unwrap()
        .to_rgba8();
    assert_eq!(filled.dimensions(), (20, 20));
    assert_eq!(filled.get_pixel(10, 0), &Rgba([255, 255, 255, 255]));
}

#[test]
fn a_picture_that_is_all_background_cannot_be_cut_out() {
    let blank = DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 8, Rgba([255, 255, 255, 255])));
    let problem = fit(&blank, &spec(None, true, false)).unwrap_err();
    assert!(problem.contains("nothing is left"), "{problem}");
}

#[test]
fn only_the_colors_most_of_the_border_has_count_as_background() {
    // A one-pixel speck on the border is not background.
    let mut picture = RgbaImage::from_pixel(20, 20, Rgba([255, 255, 255, 255]));
    picture.put_pixel(5, 0, Rgba([0, 0, 255, 255]));
    let colors = background_colors(&picture);
    assert_eq!(colors, vec![[255, 255, 255]]);
    assert!(is_background(&Rgba([250, 250, 250, 255]), &colors));
    assert!(!is_background(&Rgba([0, 0, 255, 255]), &colors));
    assert!(is_background(&Rgba([0, 0, 255, 0]), &colors));
}

#[test]
fn a_chroma_key_is_removed_wherever_it_is_and_its_fringe_with_it() {
    // An imp drawn on magenta: a dark ring holds a pocket of the key between
    // its arm and body, and the ring's outer edge is blended into the key.
    const KEY: [u8; 4] = [255, 0, 255, 255];
    let mut pixels = RgbaImage::from_pixel(60, 60, Rgba(KEY));
    for y in 10..50 {
        for x in 10..50 {
            pixels.put_pixel(x, y, Rgba([40, 90, 40, 255]));
        }
    }
    for y in 20..40 {
        for x in 20..40 {
            pixels.put_pixel(x, y, Rgba(KEY));
        }
    }
    // A blended edge pixel, and a solid one of the subject beside the pocket.
    pixels.put_pixel(9, 30, Rgba([215, 35, 220, 255]));
    pixels.put_pixel(19, 30, Rgba([200, 60, 120, 255]));
    let fitted = fit(&DynamicImage::ImageRgba8(pixels), &spec(None, true, false))
        .unwrap()
        .to_rgba8();
    // Trimmed to the ring: (10, 10) is now (0, 0).
    assert_eq!(fitted.dimensions(), (40, 40));
    assert_eq!(fitted.get_pixel(20, 20)[3], 0, "the pocket is cleared");
    assert_eq!(fitted.get_pixel(5, 5)[3], 255, "the subject stays");
    assert_eq!(
        fitted.get_pixel(9, 20)[3],
        255,
        "a color unlike the key stays"
    );
    let magenta = fitted
        .pixels()
        .filter(|pixel| pixel[3] > 0 && pixel[0] > 150 && pixel[2] > 150 && pixel[1] < 110)
        .count();
    assert_eq!(magenta, 0);
    // A pale background is no key: an inner patch of it stays.
    assert!(!keyed([250, 250, 250]));
    assert!(keyed([0, 255, 0]));
}
