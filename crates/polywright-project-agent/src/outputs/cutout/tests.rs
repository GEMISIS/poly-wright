//! Cutting a picture out of its background and scaling it.

use super::*;

/// A real Muse Image answer, shrunk: a slime on a baked-in checkerboard.
const SLIME: &[u8] = include_bytes!("fixtures/slime-checkerboard.webp");

fn spec(size: &str, alpha: bool, pixel_art: bool) -> ImageSpec {
    let (width, height) = panel_spec::contract::sprite::dimensions(size).unwrap();
    ImageSpec {
        width,
        height,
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
    let fitted = fit(&slime(), &spec("64x64", true, true))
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
    let fitted = fit(&picture, &spec("20x20", true, false))
        .unwrap()
        .to_rgba8();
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
    let fitted = fit(&picture, &spec("20x20", true, false))
        .unwrap()
        .to_rgba8();
    assert_eq!(fitted.dimensions(), (20, 20));
    assert_eq!(fitted.get_pixel(10, 0)[3], 0, "centered, with room above");
    assert_eq!(fitted.get_pixel(10, 10)[3], 255);
    assert_eq!(fitted.get_pixel(10, 19)[3], 0);
    // Without alpha the whole picture is scaled to the size, background and all.
    let filled = fit(&picture, &spec("20x20", false, false))
        .unwrap()
        .to_rgba8();
    assert_eq!(filled.dimensions(), (20, 20));
    assert_eq!(filled.get_pixel(10, 0), &Rgba([255, 255, 255, 255]));
}

#[test]
fn a_picture_that_is_all_background_cannot_be_cut_out() {
    let blank = DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 8, Rgba([255, 255, 255, 255])));
    let problem = fit(&blank, &spec("8x8", true, false)).unwrap_err();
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
    let fitted = fit(
        &DynamicImage::ImageRgba8(pixels),
        &spec("41x40", true, false),
    )
    .unwrap()
    .to_rgba8();
    // Trimmed to the ring and the blended pixel left of it: (9, 10) is
    // now (0, 0).
    assert_eq!(fitted.dimensions(), (41, 40));
    assert_eq!(fitted.get_pixel(21, 20)[3], 0, "the pocket is cleared");
    assert_eq!(fitted.get_pixel(6, 5)[3], 255, "the subject stays");
    assert_eq!(
        fitted.get_pixel(10, 20)[3],
        255,
        "a color unlike the key stays"
    );
    // The blended pixel is mostly key: what is left of it is the subject's
    // own dark color, mostly see-through.
    let blended = fitted.get_pixel(0, 20);
    assert!(blended[3] < 100, "{blended:?}");
    let magenta = fitted
        .pixels()
        .filter(|pixel| pixel[3] > 0 && pixel[0] > 150 && pixel[2] > 150 && pixel[1] < 110)
        .count();
    assert_eq!(magenta, 0);
    // A pale background is no key: an inner patch of it stays.
    assert!(!keyed([250, 250, 250]));
    assert!(keyed([0, 255, 0]));
}

/// The share of magenta in `pixel`, as [`key_share`] reads it, in percent.
fn magenta_share(pixel: &Rgba<u8>) -> u32 {
    (key_share(pixel, [250, 1, 249]) * 100.0).round() as u32
}

/// Whether `pixel` shows magenta: visible, with red and blue well above
/// green, as a scaled-down sprite's fringe does.
fn shows_magenta(pixel: &Rgba<u8>) -> bool {
    let [r, g, b, a] = pixel.0.map(i32::from);
    a > 0
        && ((r > 180 && b > 180 && g < 100)
            || (r > 150 && b > 150 && g * 2 < r.min(b) && (r - b).abs() < 60))
}

#[test]
fn a_dark_outline_blended_into_the_key_leaves_no_magenta_fringe() {
    // As Muse Image draws a sprite on magenta: a green body, a dark
    // outline, and the outline blended into the key over three pixels,
    // 45%, 65% and 85% key. The middle ring is far from the key in every
    // channel and touches nothing cleared, so it stayed as a magenta
    // fringe once scaled down.
    const KEY: [u8; 3] = [250, 1, 249];
    const OUTLINE: [u8; 3] = [30, 20, 40];
    let blend = |key: f32| {
        let channel = |c: usize| f32::from(KEY[c]) * key + f32::from(OUTLINE[c]) * (1.0 - key);
        Rgba([channel(0) as u8, channel(1) as u8, channel(2) as u8, 255])
    };
    let picture = RgbaImage::from_fn(200, 200, |x, y| {
        let far = f32::hypot(x as f32 - 100.0, y as f32 - 100.0);
        match far as u32 {
            0..=63 => Rgba([60, 140, 80, 255]),
            64..=69 => Rgba([OUTLINE[0], OUTLINE[1], OUTLINE[2], 255]),
            70 => blend(0.45),
            71 => blend(0.65),
            72 => blend(0.85),
            _ => Rgba([KEY[0], KEY[1], KEY[2], 255]),
        }
    });
    assert!(shows_magenta(&blend(0.65)), "the case is the real one");
    let picture = DynamicImage::ImageRgba8(picture);
    // At full size (the disc's own 145 pixels), no solid pixel holds much
    // of the key, and none visible shows it.
    let cut = fit(&picture, &spec("145x145", true, false))
        .unwrap()
        .to_rgba8();
    let solid_key = cut
        .pixels()
        .filter(|pixel| pixel[3] >= SOLID && magenta_share(pixel) >= 30)
        .count();
    assert_eq!(solid_key, 0);
    assert_eq!(cut.pixels().filter(|pixel| shows_magenta(pixel)).count(), 0);
    // The body and the outline are as drawn.
    assert_eq!(
        cut.get_pixel(cut.width() / 2, cut.height() / 2),
        &Rgba([60, 140, 80, 255])
    );
    // Scaled down as a sprite's key frame is, it shows none either.
    let sprite = fit(&picture, &spec("64x64", true, true))
        .unwrap()
        .to_rgba8();
    assert_eq!(
        sprite.pixels().filter(|pixel| shows_magenta(pixel)).count(),
        0
    );
    assert!(sprite.pixels().filter(|pixel| pixel[3] == 255).count() > 2000);
}

/// Whether `pixel` is visible and tinted purple: red and blue both well
/// above green, as live run 7's leaf tile's dark fringe (`#560e51`,
/// `#321d2f`) was.
fn purplish(pixel: &Rgba<u8>) -> bool {
    let [r, g, b, a] = pixel.0.map(i32::from);
    a > 0 && r.min(b) >= g + 16 && (r - b).abs() < 48
}

/// A leaf on magenta as live run 7's tile model drew it: a green body, a
/// green-tinted dark outline, and that outline blended into the key over
/// a band `wide` pixels wide at under a third key, too little to read as
/// key against an outline greener than it is red or blue.
fn leaf(wide: u32) -> DynamicImage {
    const KEY: [u8; 3] = [255, 0, 255];
    const OUTLINE: [u8; 3] = [31, 40, 28];
    let blend = |key: f32| {
        let channel = |c: usize| f32::from(KEY[c]) * key + f32::from(OUTLINE[c]) * (1.0 - key);
        Rgba([channel(0) as u8, channel(1) as u8, channel(2) as u8, 255])
    };
    let picture = RgbaImage::from_fn(800, 800, |x, y| {
        let far = f32::hypot(x as f32 - 400.0, y as f32 - 400.0) as u32;
        match far {
            0..=279 => Rgba([112, 212, 74, 255]),
            280..=299 => Rgba([OUTLINE[0], OUTLINE[1], OUTLINE[2], 255]),
            far if far < 300 + wide => blend(0.3),
            _ => Rgba([KEY[0], KEY[1], KEY[2], 255]),
        }
    });
    DynamicImage::ImageRgba8(picture)
}

#[test]
fn a_pixel_art_tile_shows_no_dark_purple_fringe() {
    // Run 7's leaf tile, 16x16, had nine purple pixels around its edge:
    // each output pixel was one source pixel, and some landed on the
    // band of outline blended with the key. A pixel of pixel art is what
    // most of its square of the drawing is.
    let picture = leaf(6);
    assert!(
        purplish(&picture.to_rgba8().get_pixel(400, 97).to_owned()),
        "the band is the real one"
    );
    let tile = fit(&picture, &spec("16x16", true, true))
        .unwrap()
        .to_rgba8();
    let fringe: Vec<_> = tile.pixels().filter(|pixel| purplish(pixel)).collect();
    assert!(fringe.is_empty(), "{fringe:?}");
    // The leaf is still there: its body, and its outline.
    assert_eq!(tile.get_pixel(8, 8), &Rgba([112, 212, 74, 255]));
    let outline = tile
        .pixels()
        .filter(|pixel| pixel[3] == 255 && pixel[1] < 60);
    assert!(outline.count() >= 8);
    // A large picture is never smaller than its pixel art: still 16x16.
    assert_eq!(tile.dimensions(), (16, 16));
}

/// A `columns` by `rows` sheet of `side` squares on magenta, `gap` apart,
/// each drawn with `drawn`.
fn sheet_of(
    columns: u32,
    rows: u32,
    side: u32,
    gap: u32,
    drawn: &dyn Fn(u32, u32) -> bool,
) -> DynamicImage {
    let width = columns * (side + gap) + gap;
    let height = rows * (side + gap) + gap;
    let picture = RgbaImage::from_fn(width, height, |x, y| {
        let (cx, cy) = (
            (x.saturating_sub(gap)) % (side + gap),
            (y.saturating_sub(gap)) % (side + gap),
        );
        let inside = x >= gap && y >= gap && cx < side && cy < side;
        match inside && drawn(x, y) {
            true => Rgba([90, 60, 30, 255]),
            false => Rgba([255, 0, 255, 255]),
        }
    });
    DynamicImage::ImageRgba8(picture)
}

#[test]
fn a_piece_drawn_as_a_sheet_of_pieces_is_found() {
    // Live run 7's dirt tile: a 3 by 2 sheet of all six tiles.
    let every = |_, _| true;
    assert_eq!(sheet(&sheet_of(3, 2, 40, 12, &every)), Some(6));
    assert_eq!(sheet(&sheet_of(2, 2, 40, 2, &every)), Some(4));
    // One piece, a row of parts (a fly's body and wings), a column, or
    // parts of uneven sizes, is no sheet.
    assert_eq!(sheet(&sheet_of(1, 1, 120, 12, &every)), None);
    assert_eq!(sheet(&sheet_of(3, 1, 40, 12, &every)), None);
    assert_eq!(sheet(&sheet_of(1, 3, 40, 12, &every)), None);
    let uneven = |x: u32, _| !(30..=62).contains(&x);
    assert_eq!(sheet(&sheet_of(2, 2, 40, 12, &uneven)), None);
    // Nor is a picture with nothing drawn, or with a cell all but empty.
    let blank = |_, _| false;
    assert_eq!(sheet(&sheet_of(2, 2, 40, 12, &blank)), None);
    let corner = |x: u32, y: u32| !(x > 52 && y > 52) || (x == 60 && y == 60);
    assert_eq!(sheet(&sheet_of(2, 2, 40, 12, &corner)), None);
    // A speck in the gap is no picture of the sheet.
    let mut specked = sheet_of(1, 1, 120, 12, &every).to_rgba8();
    specked.put_pixel(4, 70, Rgba([0, 0, 0, 255]));
    specked.put_pixel(70, 4, Rgba([0, 0, 0, 255]));
    assert_eq!(sheet(&DynamicImage::ImageRgba8(specked)), None);
}

#[test]
fn a_key_s_share_is_read_from_its_strong_channels_over_its_weak_ones() {
    let magenta = [255, 0, 255];
    assert_eq!(key_share(&Rgba([255, 0, 255, 255]), magenta), 1.0);
    assert_eq!(key_share(&Rgba([40, 90, 40, 255]), magenta), 0.0);
    let half = key_share(&Rgba([140, 10, 140, 255]), magenta);
    assert!((half - 0.51).abs() < 0.01, "{half}");
    // A green screen reads green over red and blue.
    let green = [0, 255, 0];
    assert_eq!(key_share(&Rgba([0, 255, 0, 255]), green), 1.0);
    assert_eq!(key_share(&Rgba([200, 100, 200, 255]), green), 0.0);
    // Nearly all key is cleared outright; a subject's color is left alone.
    let mut pixels = RgbaImage::from_pixel(3, 1, Rgba([0, 0, 0, 0]));
    pixels.put_pixel(1, 0, Rgba([254, 1, 254, 255]));
    pixels.put_pixel(2, 0, Rgba([40, 90, 40, 255]));
    decontaminate(&mut pixels, [255, 0, 255]);
    assert_eq!(pixels.get_pixel(1, 0), &Rgba([0, 0, 0, 0]));
    assert_eq!(pixels.get_pixel(2, 0), &Rgba([40, 90, 40, 255]));
}

/// A 320 by 320 opaque tile as live run 8's model drew them: a dirt block
/// with a dark outline and a grass top, on a pastel margin, with its
/// corners rounded.
fn framed_tile() -> DynamicImage {
    let margin = [228, 211, 255, 255];
    let mut pixels = RgbaImage::from_pixel(320, 320, Rgba(margin));
    for y in 30..290 {
        for x in 30..290 {
            // Rounded corners, 12 pixels across: the margin shows there.
            let (dx, dy) = (x.min(289 - x) as i32 - 30, y.min(289 - y) as i32 - 30);
            let (rx, ry) = ((12 - dx).max(0), (12 - dy).max(0));
            if rx * rx + ry * ry > 144 {
                continue;
            }
            let edge = !(40..280).contains(&x) || !(40..280).contains(&y);
            let color = match (edge, y < 90) {
                (true, _) => [40, 30, 30, 255],
                (false, true) => [70, 170, 60, 255],
                (false, false) => [150, 90, 50, 255],
            };
            pixels.put_pixel(x, y, Rgba(color));
        }
    }
    DynamicImage::ImageRgba8(pixels)
}

#[test]
fn an_opaque_tile_drawn_on_a_margin_is_cropped_to_the_tile_before_it_is_scaled() {
    // Live run 8's seven tiles each kept a pastel border: the whole
    // picture, margin and all, was scaled to 16 by 16.
    let fitted = fit(&framed_tile(), &spec("16x16", false, true))
        .unwrap()
        .to_rgba8();
    assert_eq!(fitted.dimensions(), (16, 16));
    let pastel = |pixel: &Rgba<u8>| pixel[0] > 200 && pixel[2] > 200;
    assert!(!fitted.pixels().any(pastel), "a margin pixel is left");
    assert!(fitted.pixels().all(|pixel| pixel[3] == 255));
    // The outline along two of its sides is the tile's own (a frame runs
    // round three), the grass its top, the dirt its body.
    assert_eq!(fitted.get_pixel(0, 8), &Rgba([40, 30, 30, 255]));
    assert_eq!(fitted.get_pixel(8, 2), &Rgba([70, 170, 60, 255]));
    assert_eq!(fitted.get_pixel(8, 10), &Rgba([150, 90, 50, 255]));
    // Scaled smoothly, the margin is cut away just the same.
    let smooth = fit(&framed_tile(), &spec("16x16", false, false))
        .unwrap()
        .to_rgba8();
    assert!(!(1..15).any(|at| pastel(smooth.get_pixel(at, 0)) || pastel(smooth.get_pixel(0, at))));
}

#[test]
fn an_opaque_picture_whose_subject_is_small_or_not_a_block_keeps_its_background() {
    // A cloud on a sky is a picture of the sky: its border is no frame.
    let mut sky = RgbaImage::from_pixel(100, 100, Rgba([90, 150, 230, 255]));
    for y in 20..80 {
        for x in 20..80 {
            let (dx, dy) = (x as i32 - 50, y as i32 - 50);
            if dx * dx + dy * dy < 900 {
                sky.put_pixel(x, y, Rgba([250, 250, 250, 255]));
            }
        }
    }
    let sky = DynamicImage::ImageRgba8(sky);
    assert_eq!(frame(&sky.to_rgba8()), None);
    let fitted = fit(&sky, &spec("10x10", false, true)).unwrap().to_rgba8();
    assert_eq!(fitted.get_pixel(0, 0), &Rgba([90, 150, 230, 255]));
    // A small block on a margin is a subject on a background too.
    let small = square(100, 100, [255, 255, 255, 255], [0, 0, 0, 255], (40, 40), 20);
    assert_eq!(frame(&small.to_rgba8()), None);
    // A picture all one color has no frame.
    let flat = RgbaImage::from_pixel(10, 10, Rgba([1, 2, 3, 255]));
    assert_eq!(frame(&flat), None);
}

#[test]
fn a_picture_without_transparency_has_its_holes_filled_from_beside_them() {
    let mut pixels = RgbaImage::new(3, 1);
    pixels.put_pixel(2, 0, Rgba([9, 9, 9, 100]));
    fill_holes(&mut pixels);
    assert!(pixels.pixels().all(|pixel| pixel == &Rgba([9, 9, 9, 255])));
    // With nothing solid, nothing is filled.
    let mut clear = RgbaImage::new(2, 2);
    fill_holes(&mut clear);
    assert!(clear.pixels().all(|pixel| pixel[3] == 0));
}

mod drawn;

/// The margin each of run 9's tiles was drawn on, by name.
const MARGINS: [(&str, Color); 8] = [
    ("sky", [190, 180, 160]),
    ("grass-top", [153, 163, 175]),
    ("dirt", [254, 244, 211]),
    ("floating-platform", [165, 160, 182]),
    ("stone-block", [254, 244, 211]),
    ("leaf-decor", [166, 158, 152]),
    ("flower-decor", [164, 185, 182]),
    ("exit-sign", [137, 151, 133]),
];

/// The body color of each of run 9's fills: the color most of it is.
const BODIES: [(&str, Color); 4] = [
    ("sky", [94, 153, 226]),
    ("grass-top", [141, 107, 80]),
    ("dirt", [137, 106, 78]),
    ("stone-block", [150, 150, 146]),
];

fn margin_of(name: &str) -> Color {
    MARGINS.iter().find(|(own, _)| *own == name).unwrap().1
}

fn shape(fill: bool) -> PieceShape {
    match fill {
        true => PieceShape::Fill,
        false => PieceShape::Subject,
    }
}

/// `fitted`, a tile landed as `fill` or not, checked: a fill solid edge to
/// edge with nothing of its margin or frame left; a subject clear at its
/// background, solid somewhere, and none of its margin left solid.
fn landed_as(name: &str, fill: bool, fitted: &RgbaImage) {
    let margin = margin_of(name);
    let solid: Vec<&Rgba<u8>> = fitted.pixels().filter(|pixel| pixel[3] == 255).collect();
    let marginal = solid
        .iter()
        .filter(|pixel| near(rgb(pixel), margin))
        .count();
    assert_eq!(
        marginal, 0,
        "{name}: {marginal} pixels of its margin are left"
    );
    match fill {
        true => {
            assert_eq!(solid.len(), 256, "{name}: a fill is solid edge to edge");
            // Nothing of a frame, an outline or a bevel round it is left.
            for frame in [[51, 36, 26], [254, 244, 211], [60, 40, 110]] {
                let left = solid.iter().filter(|p| near(rgb(p), frame)).count();
                assert!(
                    left <= 2,
                    "{name}: {left} pixels of its frame {frame:?} are left"
                );
            }
            // Most of it is its own body, not what is left of its specks.
            let body = BODIES.iter().find(|(own, _)| *own == name).unwrap().1;
            let own = solid.iter().filter(|p| near(rgb(p), body)).count();
            assert!(own >= 128, "{name}: only {own} pixels of its body are left");
        }
        false => {
            let clear = fitted.pixels().filter(|pixel| pixel[3] == 0).count();
            assert!(clear >= 32, "{name}: only {clear} pixels are clear");
            assert!(
                solid.len() >= 24,
                "{name}: only {} pixels drawn",
                solid.len()
            );
        }
    }
}

#[test]
fn run_9s_tiles_land_as_fills_edge_to_edge_and_subjects_cut_out() {
    // Live run 9's eight tiles were opaque: five kept the pastel square
    // each was drawn on, and the sky, dirt and stone their drawn frames.
    let tile = spec("16x16", false, true);
    for (name, fill, picture) in drawn::run9() {
        // As the plan says what each is.
        let fitted = fit_piece(&picture, &tile, (Some(shape(fill)), true))
            .unwrap()
            .to_rgba8();
        assert_eq!(fitted.dimensions(), (16, 16), "{name}");
        landed_as(name, fill, &fitted);
        // And from the picture alone, when it doesn't.
        assert_eq!(shape_of(&picture.to_rgba8()), shape(fill), "{name}");
        let unsaid = fit_piece(&picture, &tile, (None, true)).unwrap().to_rgba8();
        assert_eq!(unsaid, fitted, "{name}");
    }
}

#[test]
fn a_surface_drawn_edge_to_edge_is_kept_as_drawn() {
    // A dirt tile drawn as the brief asks, specks and all: its brown is
    // its middle's, so it is no margin, and nothing of it is cleared.
    let dirt = drawn::bare_dirt();
    assert_eq!(peel(&dirt.to_rgba8(), OUTLINE).colors, Vec::<Color>::new());
    assert_eq!(shape_of(&dirt.to_rgba8()), PieceShape::Fill);
    let tile = spec("16x16", false, true);
    let fitted = fit_piece(&dirt, &tile, (None, true)).unwrap().to_rgba8();
    assert!(fitted.pixels().all(|pixel| pixel[3] == 255));
    // Its specks reach its edges: one is at the left.
    assert!(near(rgb(fitted.get_pixel(0, 3)), [96, 72, 52]));
}

#[test]
fn a_subject_kept_as_a_jpeg_or_said_to_be_a_fill_stays_solid() {
    let tile = spec("16x16", false, true);
    let leaf = drawn::leaf();
    let solid = fit_piece(&leaf, &tile, (Some(PieceShape::Subject), false))
        .unwrap()
        .to_rgba8();
    assert!(solid.pixels().all(|pixel| pixel[3] == 255));
    // A fill in a slot that keeps transparency is solid all the same.
    let clear = spec("16x16", true, true);
    let fill = fit_piece(&drawn::dirt(), &clear, (Some(PieceShape::Fill), true))
        .unwrap()
        .to_rgba8();
    assert!(fill.pixels().all(|pixel| pixel[3] == 255));
    // With no word, such a slot's piece is cut out as a subject.
    let cut = fit_piece(&leaf, &clear, (None, true)).unwrap().to_rgba8();
    let said = fit_piece(&leaf, &clear, (Some(PieceShape::Subject), true));
    assert_eq!(cut, said.unwrap().to_rgba8());
    assert_eq!(cut.get_pixel(0, 0)[3], 0);
    // A subject that is all background can't be cut out.
    let blank = DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 8, Rgba([9, 9, 9, 255])));
    let problem = fit_piece(&blank, &tile, (Some(PieceShape::Subject), true)).unwrap_err();
    assert!(problem.contains("nothing is left"), "{problem}");
}

#[test]
fn a_band_is_peeled_only_round_three_sides_and_never_past_a_third() {
    // A grass top is one side's band: the tile's own.
    let mut grass = RgbaImage::from_pixel(30, 30, Rgba([140, 100, 70, 255]));
    for y in 0..6 {
        for x in 0..30 {
            grass.put_pixel(x, y, Rgba([90, 180, 70, 255]));
        }
    }
    assert_eq!(peel(&grass, OUTLINE).colors, Vec::<Color>::new());
    // A block on a margin is peeled to the block, side by side as each
    // side reaches it.
    let block = square(30, 30, [255, 255, 255, 255], [0, 0, 0, 255], (6, 9), 14);
    assert_eq!(peel(&block.to_rgba8(), MARGIN).at, (6, 9, 20, 23));
    // A picture too small to peel keeps all of itself, and a line of
    // nothing has no main color.
    let tiny = square(2, 2, [255, 255, 255, 255], [0, 0, 0, 255], (0, 0), 1);
    assert_eq!(peel(&tiny.to_rgba8(), MARGIN).at, (0, 0, 2, 2));
    assert_eq!(main_color(&[]), None);
}

#[test]
fn a_pocket_of_background_is_cleared_and_a_speck_of_its_color_stays() {
    // A 100 by 100 ring round a pocket of the background's grey, with a
    // one-pixel speck of that grey in the ring itself.
    let grey = Rgba([150, 160, 170, 255]);
    let mut pixels = RgbaImage::from_fn(100, 100, |x, y| {
        let ring = (20..80).contains(&x) && (20..80).contains(&y);
        let pocket = (40..60).contains(&x) && (40..60).contains(&y);
        match ring && !pocket {
            true => Rgba([200, 30, 30, 255]),
            false => grey,
        }
    });
    pixels.put_pixel(25, 25, grey);
    clear_border(&mut pixels, &[[150, 160, 170]]);
    clear_pockets(&mut pixels, &[[150, 160, 170]]);
    assert_eq!(pixels.get_pixel(50, 50)[3], 0, "the pocket is background");
    assert_eq!(
        pixels.get_pixel(25, 25),
        &grey,
        "the speck is the subject's"
    );
}

/// A wall of grey stones mottled in shades a little apart, drawn ten
/// times its 16 pixels: dark mortar four of its pixels wide runs along
/// row 1 and down column 5 of the 16 (the 40% of each that a pixel of
/// the 16 holds), as live run 10's stone tile was drawn.
fn brick_wall() -> RgbaImage {
    RgbaImage::from_fn(160, 160, |x, y| {
        let mortar = (12..16).contains(&y) || (52..56).contains(&x);
        let shade = ((x * 7 + y * 13) % 19) as u8;
        match mortar {
            true => Rgba([30, 28, 20, 255]),
            false => Rgba([100 + shade, 96 + shade, 90 + shade, 255]),
        }
    })
}

#[test]
fn pixel_art_scaled_down_keeps_its_dark_lines_and_one_color_per_shade() {
    // Live run 10's stone came out flat grey in seven near-identical
    // colors: each pixel was what most of its square was, so mortar a
    // third or more of a square never won one, and each kept the mean of
    // its own square's bucket.
    let scaled = majority(&brick_wall(), (16, 16), true);
    let dark = Rgba([30, 28, 20, 255]);
    for x in 0..16 {
        assert_eq!(scaled.get_pixel(x, 1), &dark, "mortar along row 1 at {x}");
    }
    for y in 0..16 {
        assert_eq!(scaled.get_pixel(5, y), &dark, "mortar down column 5 at {y}");
    }
    assert_ne!(scaled.get_pixel(0, 0), &dark, "a stone stays a stone");
    assert_eq!(scaled.get_pixel(0, 2), scaled.get_pixel(0, 0));
    let colors: std::collections::HashSet<[u8; 4]> = scaled.pixels().map(|p| p.0).collect();
    assert_eq!(colors.len(), 2, "stone and mortar: {colors:?}");
    // A cut-out subject keeps what most of each square is: an outline
    // round a small light feature would swallow it.
    let subject = majority(&brick_wall(), (16, 16), false);
    assert_ne!(subject.get_pixel(0, 1), &dark);
    assert_eq!(
        subject.get_pixel(5, 1),
        &dark,
        "where it is most of a square"
    );
}

#[test]
fn a_light_band_on_a_surface_is_kept_when_broad_and_a_thin_one_is_not() {
    // Live run 10's water-top: foam along its top, a third and more of
    // the pixels of the top row. A highlight a fifth of a square is not.
    let foam = Rgba([240, 235, 200, 255]);
    let water = RgbaImage::from_fn(160, 160, |x, y| match (y < 4, (40..42).contains(&x)) {
        (true, _) | (_, true) => foam,
        _ => Rgba([20, 140, 170, 255]),
    });
    let scaled = majority(&water, (16, 16), true);
    assert_eq!(scaled.get_pixel(0, 0), &foam, "the band along the top");
    assert_ne!(
        scaled.get_pixel(4, 8),
        &foam,
        "the thin line down the middle"
    );
    // A shade too near the surface's is no line, however broad.
    let mut near = water.clone();
    for (x, y) in (60..64).flat_map(|x| (60..70).map(move |y| (x, y))) {
        near.put_pixel(x, y, Rgba([60, 150, 150, 255]));
    }
    assert_eq!(
        majority(&near, (16, 16), true).get_pixel(6, 6).0,
        [20, 140, 170, 255]
    );
}

#[test]
fn a_fill_whose_pattern_runs_to_its_border_keeps_it() {
    // Live run 10's stone: mortar ran along its top and left as it ran
    // between its stones, so it was taken for an outline round the tile,
    // cleared from the border in (the whole network of it), and the holes
    // filled with stone: a flat grey tile.
    let mortar = Rgba([30, 28, 20, 255]);
    let wall = RgbaImage::from_fn(160, 160, |x, y| match x % 40 < 4 || y % 40 < 4 {
        true => mortar,
        false => Rgba([110, 100, 95, 255]),
    });
    let fitted = fit_piece(
        &DynamicImage::ImageRgba8(wall),
        &spec("16x16", false, true),
        (Some(PieceShape::Fill), true),
    )
    .unwrap()
    .to_rgba8();
    for at in 0..16 {
        assert_eq!(fitted.get_pixel(at, 4), &mortar, "along row 4 at {at}");
        assert_eq!(fitted.get_pixel(8, at), &mortar, "down column 8 at {at}");
    }
    assert_ne!(fitted.get_pixel(6, 6), &mortar, "a stone stays a stone");
    // A frame drawn round a tile is still cut away: it runs round the
    // border, never through the middle.
    let framed = RgbaImage::from_fn(160, 160, |x, y| {
        match x.min(y).min(159 - x).min(159 - y) < 8 {
            true => mortar,
            false => Rgba([110, 100, 95, 255]),
        }
    });
    let fitted = fit_piece(
        &DynamicImage::ImageRgba8(framed),
        &spec("16x16", false, true),
        (Some(PieceShape::Fill), true),
    )
    .unwrap()
    .to_rgba8();
    assert!(
        fitted.pixels().all(|pixel| pixel != &mortar),
        "the frame is gone"
    );
}
