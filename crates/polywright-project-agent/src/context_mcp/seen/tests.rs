//! A picture as a run is shown it.

use super::*;

/// A PNG of noise, which does not compress, `side` pixels square.
fn noise(side: u32) -> Vec<u8> {
    let mut seed = 7u32;
    let picture = image::RgbImage::from_fn(side, side, |_, _| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [r, g, b, _] = seed.to_be_bytes();
        image::Rgb([r, g, b])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// A storyboard picture over the line limit never reached its filmmaker:
/// one too large is shown smaller, and one that fits goes as it is.
#[test]
fn a_picture_too_large_for_an_answer_is_shown_scaled_down() {
    let png = noise(64);
    assert!(png.len() > 4_000, "{}", png.len());
    // It fits: as it is.
    assert_eq!(fitting(png.clone(), png.len()), (png.clone(), None));
    // It doesn't: halved in area until it does.
    let (small, shown) = fitting(png.clone(), 4_000);
    assert!(small.len() <= 4_000, "{}", small.len());
    let (width, height) = shown.unwrap();
    assert!(width < 64 && width == height, "{width}x{height}");
    let read = image::load_from_memory(&small).unwrap();
    assert_eq!((read.width(), read.height()), (width, height));
    // No room at all ends at one pixel, never in a loop.
    assert_eq!(fitting(png, 1).1, Some((1, 1)));
    assert_eq!(said(None), "");
    assert_eq!(
        said(Some((627, 352))),
        ", shown here at 627x352 to fit this answer"
    );
    // What is no picture is left alone.
    let other = vec![0u8; 64];
    assert_eq!(fitting(other.clone(), 8), (other, None));
}
