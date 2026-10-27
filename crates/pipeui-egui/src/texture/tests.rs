use egui::{Color32, ColorImage, Context, TextureOptions};

use super::*;

#[test]
fn a_size_that_fits_stays_and_one_too_big_shrinks_keeping_its_shape() {
    assert_eq!(fitted([2048, 1024], 2048), [2048, 1024]);
    assert_eq!(fitted([10, 10], 2048), [10, 10]);
    // The brand photo that crashed the app.
    assert_eq!(fitted([2096, 1184], 2048), [2048, 1156]);
    assert_eq!(fitted([1184, 2096], 2048), [1156, 2048]);
    // A frame strip far wider than tall keeps at least one row.
    assert_eq!(fitted([40_000, 1], 2048), [2048, 1]);
    // No limit known yet: nothing to fit.
    assert_eq!(fitted([4096, 4096], 0), [4096, 4096]);
}

#[test]
fn a_picture_that_fits_is_kept_as_it_is() {
    let image = ColorImage::filled([4, 2], Color32::RED);
    assert_eq!(fit(image.clone(), 2048), image);
}

#[test]
fn a_picture_too_big_is_scaled_down_with_its_colours() {
    let image = ColorImage::filled([300, 100], Color32::from_rgb(10, 200, 30));
    let small = fit(image, 150);
    assert_eq!(small.size, [150, 50]);
    assert!(
        small
            .pixels
            .iter()
            .all(|pixel| *pixel == Color32::from_rgb(10, 200, 30))
    );
}

#[test]
fn a_texture_larger_than_the_gpu_takes_loads_scaled_instead_of_panicking() {
    let ctx = Context::default();
    let limit = max_side(&ctx);
    let image = ColorImage::filled([limit + 48, limit / 2], Color32::BLUE);
    let handle = load(&ctx, "too-big", image, TextureOptions::LINEAR);
    let [width, height] = handle.size();
    assert_eq!(width, limit);
    assert!(height <= limit);
}

/// The crash in the field: a panel's 2096×1184 brand photo, on a context
/// that takes 2048 a side, panicked in egui. It now shows, scaled down.
#[test]
fn a_panel_picture_wider_than_the_gpu_takes_is_cached_scaled() {
    let ctx = Context::default();
    let mut cache = crate::host::ImageCache::new();
    let path = "assets/brand/shoreline.webp";
    let key = crate::host::ImageKey::Path(path.to_owned());
    let photo = ColorImage::filled([2096, 1184], Color32::GRAY);
    cache.insert(&ctx, key, photo);
    let request = crate::host::ImageRequest {
        node: None,
        source: crate::host::ImageSource::Path(path),
        pixels: false,
    };
    let picture = cache.get(&request);
    let ready =
        matches!(picture, crate::host::Picture::Ready(_, size) if size.x <= max_side(&ctx) as f32);
    assert!(ready, "{picture:?}");
}
