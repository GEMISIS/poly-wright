use egui::{Color32, ColorImage, Context, TextureFilter, TextureOptions};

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

#[test]
fn pixel_art_keeps_its_edges_when_drawn_larger_and_anything_else_is_smoothed() {
    let crisp = sampling([32, 32], false);
    assert_eq!(crisp.magnification, TextureFilter::Nearest);
    assert_eq!(crisp.minification, TextureFilter::Linear);
    assert_eq!(sampling([480, 300], false), TextureOptions::LINEAR);
    // Live: a 256 x 256 pixel-art reference was smoothed when zoomed.
    assert_eq!(
        sampling([256, 256], true).magnification,
        TextureFilter::Nearest
    );
}

#[test]
fn a_part_is_pixel_art_when_its_spec_says_or_cuts_it_small() {
    use panel_spec::contract::{Contract, ContractRef};
    use panel_spec::slice::SliceSpec;
    use serde_json::json;
    let with = |contract: Contract, spec: serde_json::Value| {
        let mut item = crate::tests::item("character", "wizard", json!({}));
        let held = SliceSpec {
            contract: ContractRef::current(contract),
            spec,
            problems: Vec::new(),
            unmet: Vec::new(),
        };
        item.specs.insert("art".to_owned(), held);
        item
    };
    let said = with(Contract::Image, json!({"width": 256, "pixel_art": true}));
    assert!(pixel_art(&said, "art"));
    assert!(pixel_art(&said, "art#2"), "one of the slot's files");
    assert!(!pixel_art(&said, "other"), "a slot with no spec");
    let photo = with(Contract::Image, json!({"width": 1280, "pixel_art": false}));
    assert!(!pixel_art(&photo, "art"));
    // A sheet of small tiles or frames, whatever its spec leaves unsaid.
    assert!(pixel_art(
        &with(Contract::TileSheet, json!({"tile_size": 16})),
        "art"
    ));
    assert!(!pixel_art(
        &with(Contract::TileSheet, json!({"tile_size": 256})),
        "art"
    ));
    assert!(!pixel_art(
        &with(Contract::TileSheet, json!({"tile_size": 0})),
        "art"
    ));
    let frames = |size: &str| with(Contract::SpriteAnimation, json!({"frame_size": size}));
    assert!(pixel_art(&frames("16x24"), "art"));
    assert!(!pixel_art(&frames("16x240"), "art"));
    assert!(!pixel_art(&frames("wide"), "art"));
    assert!(!pixel_art(&frames("16xtall"), "art"));
    assert!(!pixel_art(&frames("widex16"), "art"));
}
