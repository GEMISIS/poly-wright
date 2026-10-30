//! Pictures drawn as live run 9's image model drew its eight tiles, which
//! weren't kept: each a block or a subject on a margin of its own, some
//! inside a frame. Each is 320 pixels square, its pixel art's pixels 20
//! across, softened at its edges and speckled as a model's are.

use image::{DynamicImage, Rgba, RgbaImage};

/// The side of each picture.
pub(crate) const SIDE: u32 = 320;

/// One pixel-art pixel, in pixels.
const PX: u32 = 20;

/// The dark umber of run 9's outlines and frames.
const OUTLINE: [u8; 3] = [51, 36, 26];

/// The cream of run 9's highlights and outer frames.
const CREAM: [u8; 3] = [254, 244, 211];

/// A picture of `color` all over.
fn canvas(color: [u8; 3]) -> RgbaImage {
    RgbaImage::from_pixel(SIDE, SIDE, rgba(color))
}

fn rgba([r, g, b]: [u8; 3]) -> Rgba<u8> {
    Rgba([r, g, b, 255])
}

/// Fill the art pixels from (`x0`, `y0`) to just before (`x1`, `y1`), in
/// art pixels, with `color`.
fn block(pixels: &mut RgbaImage, (x0, y0): (u32, u32), (x1, y1): (u32, u32), color: [u8; 3]) {
    for y in y0 * PX..y1 * PX {
        for x in x0 * PX..x1 * PX {
            pixels.put_pixel(x, y, rgba(color));
        }
    }
}

/// Fill the art pixels inside the ellipse centered on (`cx`, `cy`) with
/// radii `rx` and `ry`, in art pixels, with `color`.
fn blob(pixels: &mut RgbaImage, (cx, cy): (f32, f32), (rx, ry): (f32, f32), color: [u8; 3]) {
    for ay in 0..SIDE / PX {
        for ax in 0..SIDE / PX {
            let (dx, dy) = ((ax as f32 + 0.5 - cx) / rx, (ay as f32 + 0.5 - cy) / ry);
            if dx * dx + dy * dy <= 1.0 {
                block(pixels, (ax, ay), (ax + 1, ay + 1), color);
            }
        }
    }
}

/// `pixels` as a model hands it back: its edges softened by a pixel or
/// two, and each pixel off by a few levels.
fn drawn(pixels: RgbaImage) -> DynamicImage {
    let mut soft = image::imageops::blur(&pixels, 1.2);
    for (x, y, pixel) in soft.enumerate_pixels_mut() {
        let noise = ((x.wrapping_mul(73) ^ y.wrapping_mul(151)) % 9) as i16 - 4;
        for channel in 0..3 {
            pixel[channel] = (i16::from(pixel[channel]) + noise).clamp(0, 255) as u8;
        }
        pixel[3] = 255;
    }
    DynamicImage::ImageRgba8(soft)
}

/// A framed block, as run 9's dirt and stone were: `outer` rings of the
/// cream frame, then `inner` of the dark outline, round `body`, its corners
/// rounded off into the frame.
fn framed(body: [u8; 3], speck: [u8; 3], (outer, inner): (u32, u32)) -> RgbaImage {
    let mut pixels = canvas(CREAM);
    let side = SIDE / PX;
    block(
        &mut pixels,
        (outer, outer),
        (side - outer, side - outer),
        OUTLINE,
    );
    let start = outer + inner;
    block(
        &mut pixels,
        (start, start),
        (side - start, side - start),
        body,
    );
    for corner in [
        (outer, outer),
        (side - outer - 1, outer),
        (outer, side - outer - 1),
    ] {
        block(&mut pixels, corner, (corner.0 + 1, corner.1 + 1), CREAM);
    }
    for at in [(4, 5), (9, 7), (6, 10), (11, 11)] {
        block(&mut pixels, at, (at.0 + 1, at.1 + 1), speck);
    }
    pixels
}

/// Run 9's sky: blue with two clouds on a beige margin, outlined dark,
/// bevelled as its brief asked: a cream highlight along its top and left,
/// a purple shade along its bottom and right.
pub(crate) fn sky() -> DynamicImage {
    let mut pixels = canvas([190, 180, 160]);
    let side = SIDE / PX;
    block(&mut pixels, (1, 1), (side - 1, side - 1), OUTLINE);
    block(&mut pixels, (2, 2), (side - 2, side - 2), [60, 40, 110]);
    block(&mut pixels, (2, 2), (side - 3, side - 3), CREAM);
    block(&mut pixels, (3, 3), (side - 3, side - 3), [94, 153, 226]);
    block(&mut pixels, (3, 9), (7, 10), [250, 250, 250]);
    block(&mut pixels, (4, 8), (6, 9), [250, 250, 250]);
    block(&mut pixels, (10, 5), (13, 6), [250, 250, 250]);
    drawn(pixels)
}

/// Run 9's grass top: an outlined dirt block capped with turf and tufts,
/// on a grey margin.
pub(crate) fn grass_top() -> DynamicImage {
    let mut pixels = canvas([153, 163, 175]);
    block(&mut pixels, (3, 5), (13, 14), OUTLINE);
    block(&mut pixels, (4, 6), (12, 13), [141, 107, 80]);
    block(&mut pixels, (3, 4), (13, 7), [110, 190, 80]);
    for x in [4, 7, 11] {
        block(&mut pixels, (x, 3), (x + 1, 4), [110, 190, 80]);
    }
    drawn(pixels)
}

/// Run 9's dirt: brown with specks, in a cream frame and a dark outline.
pub(crate) fn dirt() -> DynamicImage {
    drawn(framed([137, 106, 78], [96, 72, 52], (1, 1)))
}

/// Run 9's floating platform: a plank with turf and hanging vines, on a
/// lavender margin.
pub(crate) fn platform() -> DynamicImage {
    let mut pixels = canvas([165, 160, 182]);
    block(&mut pixels, (2, 6), (14, 9), OUTLINE);
    block(&mut pixels, (3, 7), (13, 8), [180, 113, 63]);
    block(&mut pixels, (4, 5), (12, 6), [90, 160, 70]);
    block(&mut pixels, (5, 9), (6, 12), [70, 120, 50]);
    block(&mut pixels, (10, 9), (11, 11), [70, 120, 50]);
    drawn(pixels)
}

/// Run 9's stone block: grey with cracks, in a cream frame and a dark
/// outline two pixels thick.
pub(crate) fn stone() -> DynamicImage {
    drawn(framed([150, 150, 146], [75, 56, 79], (1, 2)))
}

/// Run 9's leaf: three leaves on a stem, on a grey margin.
pub(crate) fn leaf() -> DynamicImage {
    let mut pixels = canvas([166, 158, 152]);
    block(&mut pixels, (7, 6), (8, 14), [90, 80, 40]);
    blob(&mut pixels, (8.0, 5.0), (2.0, 2.5), OUTLINE);
    blob(&mut pixels, (8.0, 5.0), (1.4, 1.9), [100, 180, 70]);
    blob(&mut pixels, (5.0, 9.0), (2.5, 1.8), OUTLINE);
    blob(&mut pixels, (5.0, 9.0), (1.9, 1.2), [100, 180, 70]);
    blob(&mut pixels, (11.0, 10.0), (2.5, 1.8), OUTLINE);
    blob(&mut pixels, (11.0, 10.0), (1.9, 1.2), [100, 180, 70]);
    drawn(pixels)
}

/// Run 9's flower: a bloom on a stem, on a mint margin.
pub(crate) fn flower() -> DynamicImage {
    let mut pixels = canvas([164, 185, 182]);
    block(&mut pixels, (7, 8), (8, 14), [70, 120, 50]);
    blob(&mut pixels, (8.0, 6.0), (3.0, 3.0), OUTLINE);
    blob(&mut pixels, (8.0, 6.0), (2.3, 2.3), [230, 120, 160]);
    blob(&mut pixels, (8.0, 6.0), (1.0, 1.0), [250, 210, 80]);
    drawn(pixels)
}

/// Run 9's exit sign: an arrow board on a post, on a grey-green margin.
pub(crate) fn sign() -> DynamicImage {
    let mut pixels = canvas([137, 151, 133]);
    block(&mut pixels, (7, 8), (9, 15), [119, 86, 65]);
    block(&mut pixels, (3, 3), (12, 8), OUTLINE);
    block(&mut pixels, (4, 4), (11, 7), [160, 110, 80]);
    block(&mut pixels, (12, 4), (13, 7), OUTLINE);
    block(&mut pixels, (13, 5), (14, 6), OUTLINE);
    drawn(pixels)
}

/// A dirt surface drawn edge to edge, as the brief now asks: brown with
/// specks all over, nothing round it.
pub(crate) fn bare_dirt() -> DynamicImage {
    let mut pixels = canvas([137, 106, 78]);
    for at in [(0, 3), (4, 5), (9, 7), (6, 10), (11, 11), (15, 14), (2, 15)] {
        block(&mut pixels, at, (at.0 + 1, at.1 + 1), [96, 72, 52]);
    }
    drawn(pixels)
}

/// Run 9's eight tiles in order, each with its name and whether it is a
/// fill (a surface that tiles edge to edge) rather than a subject.
pub(crate) fn run9() -> [(&'static str, bool, DynamicImage); 8] {
    [
        ("sky", true, sky()),
        ("grass-top", true, grass_top()),
        ("dirt", true, dirt()),
        ("floating-platform", false, platform()),
        ("stone-block", true, stone()),
        ("leaf-decor", false, leaf()),
        ("flower-decor", false, flower()),
        ("exit-sign", false, sign()),
    ]
}
