//! A picture made to fit its slot's [`ImageSpec`]: cut out of its
//! background, trimmed to what is drawn and scaled to the size.
//!
//! An image model draws large, on a background of its own: Meta's Muse
//! Image answers 1600 by 1600 and has no transparency, so a "transparent"
//! sprite comes with a checkerboard pattern baked into its pixels. The
//! background is found from the picture's border (a flat color, or a
//! checkerboard of two or three), and only the part of it connected to the
//! border is removed, so an eye or a window inside the subject stays.
//!
//! A flat background in a strong color (magenta, a green screen) is a
//! chroma key: no subject is drawn in it, so it is removed wherever it is,
//! the pockets between an arm and a body too ([`keyed`]). The model blends
//! the key into the subject's edge over a few pixels, and a blend with a
//! dark outline is far from the key in every channel, so it isn't cleared
//! with it; once scaled down, such a pixel is a magenta fringe. So the
//! pixels near what was cleared are unmixed, as a keyer decontaminates an
//! edge ([`decontaminate`]): how much of the key each holds is read from
//! how far its key channels stand above the others, and that much is taken
//! out of its color and its opacity.

use image::imageops::FilterType;
use std::collections::HashMap;
use std::ops::Range;

use image::{DynamicImage, Rgba, RgbaImage};
use polywright_core::kind::ImageSpec;
use polywright_core::kind::pieces::PieceShape;

/// How far, per color channel, a pixel may be from a background color and
/// still be background.
const TOLERANCE: i32 = 28;

/// The width of the quantizing buckets border colors are counted in.
const BUCKET: i32 = 32;

/// The share of the border, in percent, a color needs to count as
/// background.
const MIN_SHARE: usize = 12;

/// How far apart, at least, the strongest and weakest channels of a flat
/// background are for it to be a chroma key.
const KEY_CHROMA: i32 = 128;

/// The fewest pixels from a cleared one a pixel may be and still hold the
/// key blended in: a model blends over two or three.
const MIN_BAND: u32 = 3;

/// A picture's longer side over this is how far from a cleared pixel the
/// key may be blended in, when that is more than [`MIN_BAND`]: four
/// pixels of a 1600 pixel picture.
const BAND_SHARE: u32 = 400;

/// The least share of the key (from 0 to 1) a pixel near a cleared one
/// holds for it to be unmixed: below it, a subject's own color near the
/// key's (a purple robe, a pink cheek beside magenta) is left as drawn.
const MIN_SPILL: f32 = 0.3;

/// The share of the key past which nothing of the subject is left to read,
/// and the pixel is cleared.
const ALL_KEY: f32 = 0.98;

/// The alpha at or above which a pixel is solid.
const SOLID: u8 = 128;

/// `picture`, made to fit `spec`; `Err` says why it can't be.
pub(crate) fn fit(picture: &DynamicImage, spec: &ImageSpec) -> Result<DynamicImage, String> {
    let cut = Cut {
        bands: &[],
        pockets: false,
        framing: frame,
    };
    fit_around(picture.to_rgba8(), spec, &cut)
}

/// How a picture is cut to fit its spec ([`fit_around`]).
struct Cut<'a> {
    /// Cut out, the colors of the bands round it ([`peel`]), background
    /// too.
    bands: &'a [Color],
    /// Cut out, the pockets of its background inside the subject too
    /// ([`clear_pockets`]).
    pockets: bool,
    /// Kept solid, how its tile is found in a frame round it.
    framing: fn(&RgbaImage) -> Option<Framed>,
}

/// A tile cut out of the bands round a picture, and its box in the
/// picture (left, top, width and height).
type Framed = (RgbaImage, (u32, u32, u32, u32));

/// `pixels`, made to fit `spec`, cut as `cut` says; `Err` says why it
/// can't be.
fn fit_around(
    mut pixels: RgbaImage,
    spec: &ImageSpec,
    cut: &Cut<'_>,
) -> Result<DynamicImage, String> {
    if spec.alpha {
        let around = background_colors(&pixels);
        clear_background(&mut pixels, cut.bands);
        if cut.pockets {
            clear_pockets(&mut pixels, &around);
        }
        pixels =
            trim(&pixels).ok_or("nothing is left of the picture once its background is removed")?;
    } else if let Some((tile, (left, top, width, height))) = (cut.framing)(&pixels) {
        // Pixel art reads the tile's own colors at its corners; a smooth
        // scale blends what is there, so it keeps the margin's few pixels.
        pixels = match spec.pixel_art {
            true => tile,
            false => image::imageops::crop_imm(&pixels, left, top, width, height).to_image(),
        };
    }
    let mut scaled = match spec.dimensions() {
        Some(size) => scale(&pixels, size, spec),
        None => pixels,
    };
    if !spec.alpha {
        fill_holes(&mut scaled);
    }
    Ok(DynamicImage::ImageRgba8(scaled))
}

/// Make every pixel of `pixels`, a picture without transparency, solid: a
/// clear one takes the color of a solid one beside it, in rings from the
/// solid ones in, and a part-clear one is made solid. A tile cut out of
/// its margin ([`frame`]) leaves its corners clear where a tuft of grass
/// stood above them.
fn fill_holes(pixels: &mut RgbaImage) {
    let (width, height) = pixels.dimensions();
    loop {
        let clear: Vec<(u32, u32)> = pixels
            .enumerate_pixels()
            .filter(|(_, _, pixel)| pixel[3] == 0)
            .map(|(x, y, _)| (x, y))
            .collect();
        let mut filled = Vec::new();
        for (x, y) in clear {
            let around = [(-1, 0), (1, 0), (0, -1), (0, 1)].into_iter();
            let near = around
                .map(|(dx, dy)| (i64::from(x) + dx, i64::from(y) + dy))
                .filter(|&(x, y)| x >= 0 && y >= 0 && x < i64::from(width) && y < i64::from(height))
                .map(|(x, y)| *pixels.get_pixel(x as u32, y as u32))
                .find(|near| near[3] > 0);
            if let Some(near) = near {
                filled.push((x, y, near));
            }
        }
        if filled.is_empty() {
            break;
        }
        for (x, y, near) in filled {
            pixels.put_pixel(x, y, near);
        }
    }
    for pixel in pixels.pixels_mut().filter(|pixel| pixel[3] > 0) {
        pixel[3] = 255;
    }
}

/// The colors the border of `pixels` is mostly made of, most common first:
/// one for a flat background, two or three for a checkerboard.
fn background_colors(pixels: &RgbaImage) -> Vec<[i32; 3]> {
    let (width, height) = pixels.dimensions();
    let mut buckets: Vec<([i32; 3], [i64; 3], usize)> = Vec::new();
    let mut border = 0;
    for (x, y, pixel) in pixels.enumerate_pixels() {
        if x != 0 && y != 0 && x != width - 1 && y != height - 1 {
            continue;
        }
        border += 1;
        let color = [
            i32::from(pixel[0]),
            i32::from(pixel[1]),
            i32::from(pixel[2]),
        ];
        let id = color.map(|channel| channel / BUCKET);
        match buckets.iter_mut().find(|bucket| bucket.0 == id) {
            Some(bucket) => {
                for (sum, channel) in bucket.1.iter_mut().zip(color) {
                    *sum += i64::from(channel);
                }
                bucket.2 += 1;
            }
            None => buckets.push((id, color.map(i64::from), 1)),
        }
    }
    buckets.sort_by_key(|bucket| std::cmp::Reverse(bucket.2));
    buckets
        .into_iter()
        .take(3)
        .filter(|bucket| bucket.2 * 100 >= border * MIN_SHARE)
        .map(|(_, sum, count)| sum.map(|channel| (channel / count as i64) as i32))
        .collect()
}

/// Whether `pixel` is see-through or within [`TOLERANCE`] of one of
/// `colors`.
fn is_background(pixel: &Rgba<u8>, colors: &[[i32; 3]]) -> bool {
    pixel[3] < SOLID
        || colors.iter().any(|color| {
            (0..3).all(|channel| (i32::from(pixel[channel]) - color[channel]).abs() <= TOLERANCE)
        })
}

/// Make the background of `pixels` transparent: every background-colored
/// pixel reachable from the border without crossing the subject, the
/// colors of `bands` round it too ([`peel`]).
fn clear_background(pixels: &mut RgbaImage, bands: &[Color]) {
    let colors = background_colors(pixels);
    let mut cleared = colors.clone();
    cleared.extend_from_slice(bands);
    clear_border(pixels, &cleared);
    if let [key] = colors.as_slice()
        && keyed(*key)
    {
        clear_key(pixels, *key);
    }
}

/// The least share, in percent, of each side of an opaque picture that a
/// subject on a margin spans for the margin to be a frame around a tile.
const MIN_FRAMED_SPAN: u32 = 50;

/// The least share, in percent, of the box of a subject on a margin that
/// it fills for it to be a tile drawn on a frame: a block, not a shape.
const MIN_FRAMED_FILL: usize = 85;

/// What makes a line of pixels round a picture a band ([`peel`]): the
/// least share of it, in percent, within [`TOLERANCE`] of its main color,
/// and the fewest sides whose outer lines are bands of one color.
#[derive(Debug, Clone, Copy)]
struct Bands {
    /// The share of a line.
    line: usize,
    /// The sides.
    sides: usize,
}

/// A margin or a frame round a picture: lines of one color by four in
/// five, round at least three sides. A drawn frame runs round the picture,
/// and a model sometimes leaves one side of it off (live run 9's sky). A
/// grass top, a band of one color on one side, is the tile's own; so is an
/// outline along two sides of a picture that is not said to be a fill.
const MARGIN: Bands = Bands { line: 80, sides: 3 };

/// The bands round a piece said to be a fill ([`fill_frame`]): lines of
/// one color by three in five, round at least two sides. An outline drawn
/// round a grass block runs beside its turf, not all along a side; and live
/// run 9's brief gave every tile a cream highlight along its top and left
/// and a dark shade along its bottom and right, a bevel that showed as a
/// grid once its sky, stone and grass were tiled side by side.
const OUTLINE: Bands = Bands { line: 60, sides: 2 };

/// A side of a picture is peeled ([`peel`]) by at most its length over
/// this: a third.
const MAX_PEEL: u32 = 3;

/// An RGB color, each channel from 0 to 255.
type Color = [i32; 3];

/// Whether `a` and `b` are within [`TOLERANCE`] of each other in every
/// channel.
fn near(a: Color, b: Color) -> bool {
    (0..3).all(|channel| (a[channel] - b[channel]).abs() <= TOLERANCE)
}

/// The color of `pixel`, its alpha aside.
fn rgb(pixel: &Rgba<u8>) -> Color {
    [0, 1, 2].map(|channel| i32::from(pixel[channel]))
}

/// The main color of `pixels` (the mean of the [`BUCKET`] most of them
/// fall in) and the share of them, in percent, within [`TOLERANCE`] of
/// it; `None` when there are none.
fn main_color(pixels: &[Color]) -> Option<(Color, usize)> {
    let mut buckets: Vec<(Color, [i64; 3], usize)> = Vec::new();
    for &color in pixels {
        let id = color.map(|channel| channel / BUCKET);
        match buckets.iter_mut().find(|bucket| bucket.0 == id) {
            Some(bucket) => {
                for (sum, channel) in bucket.1.iter_mut().zip(color) {
                    *sum += i64::from(channel);
                }
                bucket.2 += 1;
            }
            None => buckets.push((id, color.map(i64::from), 1)),
        }
    }
    let (_, sum, count) = buckets.into_iter().max_by_key(|bucket| bucket.2)?;
    let main = sum.map(|channel| (channel / count as i64) as i32);
    let close = pixels.iter().filter(|&&color| near(color, main)).count();
    Some((main, close * 100 / pixels.len()))
}

/// A box in a picture: its left, top, right and bottom edges, the right
/// and bottom ones just past it.
type Edges = (u32, u32, u32, u32);

/// What [`peel`] found around a picture.
#[derive(Debug, PartialEq)]
struct Peeled {
    /// The box left inside the bands.
    at: Edges,
    /// The colors of the bands, outermost first.
    colors: Vec<Color>,
    /// The main color of the picture's middle.
    center: Option<Color>,
}

impl Peeled {
    /// The colors of the bands that are background wherever they reach
    /// in from the border: all but those near the middle's color. A line
    /// where a margin blends into a frame can come out near the tile's
    /// own color (run 9's dirt), and clearing that from the border in
    /// would clear the tile.
    fn clearing(&self) -> Vec<Color> {
        let own = |color: &Color| self.center.is_some_and(|center| near(center, *color));
        self.colors
            .iter()
            .filter(|color| !own(color))
            .copied()
            .collect()
    }
}

/// The bands of one color each that run round `pixels` (a margin it was
/// drawn on, a frame or outline drawn round it), peeled off line by line
/// from each side: what is left inside them, and their colors.
///
/// A color is a band when the outer lines of at least `bands.sides` sides
/// are each, by `bands.line` percent ([`MARGIN`], [`OUTLINE`]), of it,
/// and it isn't the picture's own: the main color of its middle (a sky's
/// blue, a dirt's brown: a picture of a surface is that color through and
/// through) that the side keeps a few lines further in too ([`MIN_BAND`],
/// [`BAND_SHARE`]). A line where a margin blends into a dark frame can come
/// out the color of the tile's middle, and the frame follows it. Once
/// found, each side is peeled for as long as its outer line is a band of a
/// color found and not the picture's own, by at most [`MAX_PEEL`] of the
/// picture, and the colors inside are looked for in turn: a pastel margin,
/// then the dark frame inside it.
fn peel(pixels: &RgbaImage, bands: Bands) -> Peeled {
    let (width, height) = pixels.dimensions();
    let middle: Vec<Color> = pixels
        .enumerate_pixels()
        .filter(|(x, _, _)| (width / 4..=width * 3 / 4).contains(x))
        .filter(|(_, y, _)| (height / 4..=height * 3 / 4).contains(y))
        .map(|(_, _, pixel)| rgb(pixel))
        .collect();
    let center = main_color(&middle).map(|(color, _)| color);
    let deep = MIN_BAND.max(width.max(height) / BAND_SHARE);
    let (mut left, mut top, mut right, mut bottom) = (0, 0, width, height);
    let mut colors: Vec<Color> = Vec::new();
    loop {
        let line = |points: &mut dyn Iterator<Item = (u32, u32)>| {
            let line: Vec<Color> = points.map(|(x, y)| rgb(pixels.get_pixel(x, y))).collect();
            main_color(&line)
        };
        // Top, bottom, left and right, each inside what is peeled; and the
        // same a few lines further in.
        let (down, up) = (
            (top + deep).min(bottom - 1),
            (bottom - 1).saturating_sub(deep).max(top),
        );
        let (inward, back) = (
            (left + deep).min(right - 1),
            (right - 1).saturating_sub(deep).max(left),
        );
        let outer = [
            line(&mut (left..right).map(|x| (x, top))),
            line(&mut (left..right).map(|x| (x, bottom - 1))),
            line(&mut (top..bottom).map(|y| (left, y))),
            line(&mut (top..bottom).map(|y| (right - 1, y))),
        ];
        let further = [
            line(&mut (left..right).map(|x| (x, down))),
            line(&mut (left..right).map(|x| (x, up))),
            line(&mut (top..bottom).map(|y| (inward, y))),
            line(&mut (top..bottom).map(|y| (back, y))),
        ];
        let is_center = |color: Option<(Color, usize)>| {
            color
                .zip(center)
                .is_some_and(|((color, _), center)| near(color, center))
        };
        // Each side's band, when its outer line is one color by `bands.line`
        // and not the picture's own.
        let lines: Vec<Option<Color>> = outer
            .iter()
            .zip(further)
            .map(|(&line, further)| {
                let own = is_center(line) && is_center(further);
                line.filter(|(_, line)| *line >= bands.line && !own)
                    .map(|(color, _)| color)
            })
            .collect();
        let banded = lines.iter().flatten();
        for &color in banded.clone() {
            let sides = banded.clone().filter(|&&other| near(other, color)).count();
            let known = colors.iter().any(|&known| near(known, color));
            if sides >= bands.sides && !known {
                colors.push(color);
            }
        }
        let band = |at: usize| lines[at].is_some_and(|line| colors.iter().any(|&c| near(c, line)));
        let moved = [
            band(0) && top < height / MAX_PEEL,
            band(1) && height - bottom < height / MAX_PEEL,
            band(2) && left < width / MAX_PEEL,
            band(3) && width - right < width / MAX_PEEL,
        ];
        if !moved.contains(&true) {
            break;
        }
        top += u32::from(moved[0]);
        bottom -= u32::from(moved[1]);
        left += u32::from(moved[2]);
        right -= u32::from(moved[3]);
    }
    Peeled {
        at: (left, top, right, bottom),
        colors,
        center,
    }
}

/// The middle of a picture over this, in area, is the least of it that a
/// band's color cleared from the border in reaches for the color to be
/// the picture's pattern, not a frame ([`patterned`]): a hundredth.
const PATTERN_SHARE: usize = 100;

/// Whether `color`, a band round `pixels`, is its pattern: cleared from
/// its border in, it reaches at least [`PATTERN_SHARE`] of the middle
/// (the box half its width and height about its center). A frame or a
/// margin runs round a tile; live run 10's stone wall had mortar along
/// its top and left that ran on between its stones, and clearing it from
/// the border took all of it, leaving a flat grey tile.
fn patterned(pixels: &RgbaImage, color: Color) -> bool {
    let mut cleared = pixels.clone();
    clear_border(&mut cleared, &[color]);
    let (width, height) = pixels.dimensions();
    let middle = |x: u32, y: u32| {
        (width / 4..width * 3 / 4).contains(&x) && (height / 4..height * 3 / 4).contains(&y)
    };
    let reached = cleared
        .enumerate_pixels()
        .filter(|&(x, y, pixel)| middle(x, y) && pixel[3] == 0 && pixels.get_pixel(x, y)[3] > 0)
        .count();
    let area = ((width / 2) * (height / 2)) as usize;
    reached * PATTERN_SHARE >= area.max(1)
}

/// The tile an opaque `pixels` holds, cut out of the margin or frame it
/// was drawn in, when it was: what is left of the bands round it clear, so
/// a pixel-art scale reads none of them ([`majority`]) and the tile's own
/// colors fill where they were ([`fill_holes`]).
///
/// Live run 8's model drew each of its seven 16 by 16 tiles as a framed
/// block on a pastel margin, and the whole picture was scaled to the tile,
/// margin and all, so every tile kept a pastel border. Live run 9's sky,
/// dirt and stone tiles kept theirs still: a margin was the border's
/// colors, and the sky's blue reached the top of its picture, so it was
/// taken for background and nothing was left of the sky. So the bands
/// round the picture are peeled ([`peel`]), only those, and what of their
/// colors the box inside still holds from its border in is cleared (a
/// rounded corner, the tufts of a grass top). They are a frame when what
/// is left spans at least [`MIN_FRAMED_SPAN`] of each side and fills at
/// least [`MIN_FRAMED_FILL`] of its box: a tile. A cloud on a sky is no
/// block, and a small subject on a wide margin is a picture of its
/// background too: both keep it, as does a picture all of one color. With
/// the tile, its box in `pixels` (left, top, width and height).
fn frame(pixels: &RgbaImage) -> Option<Framed> {
    let (tile, at) = inside(pixels, MARGIN)?;
    let (width, height) = pixels.dimensions();
    let (across, down) = tile.dimensions();
    let spans = across * 100 >= width * MIN_FRAMED_SPAN && down * 100 >= height * MIN_FRAMED_SPAN;
    let drawn = tile.pixels().filter(|pixel| pixel[3] > 0).count();
    let filled = drawn * 100 >= (across * down) as usize * MIN_FRAMED_FILL;
    (spans && filled).then_some((tile, at))
}

/// The tile a piece said to be a fill holds ([`PieceShape::Fill`]): what
/// is inside the bands round it, peeled at [`OUTLINE_LINE`], whatever its
/// size and shape, for a fill is a surface the set repeats edge to edge
/// and any frame round it shows as a grid in a map. `None` when nothing
/// runs round it.
fn fill_frame(pixels: &RgbaImage) -> Option<Framed> {
    inside(pixels, OUTLINE)
}

/// What is inside the bands round `pixels`, peeled at `share` ([`peel`]),
/// what of their colors it holds from its border in cleared, cut to what
/// is left; `None` when no band runs round it, when every band to clear
/// is its pattern ([`patterned`]), or when nothing is left. A band that
/// is its pattern is never cleared.
fn inside(pixels: &RgbaImage, bands: Bands) -> Option<Framed> {
    let peeled = peel(pixels, bands);
    if peeled.colors.is_empty() {
        return None;
    }
    let (left, top, right, bottom) = peeled.at;
    let mut inside =
        image::imageops::crop_imm(pixels, left, top, right - left, bottom - top).to_image();
    let clearing = peeled.clearing();
    let framing: Vec<Color> = clearing
        .iter()
        .copied()
        .filter(|&color| !patterned(&inside, color))
        .collect();
    if framing.is_empty() && !clearing.is_empty() {
        return None;
    }
    clear_border(&mut inside, &framing);
    bounds(&inside).map(|at| {
        let tile = image::imageops::crop_imm(&inside, at.0, at.1, at.2, at.3).to_image();
        (tile, (left + at.0, top + at.1, at.2, at.3))
    })
}

/// What a piece of an opaque set ([`fit_piece`]) is, from its picture
/// alone, when the plan didn't say: a [`PieceShape::Fill`] when it is a
/// tile in a frame or on a margin ([`frame`]), when nothing runs round it
/// (it is drawn edge to edge), or when the color round it is its middle's
/// too (a sky with a cloud); else a [`PieceShape::Subject`] on a
/// background.
fn shape_of(pixels: &RgbaImage) -> PieceShape {
    if frame(pixels).is_some() {
        return PieceShape::Fill;
    }
    let colors = around(pixels);
    let (width, height) = pixels.dimensions();
    let center = rgb(pixels.get_pixel(width / 2, height / 2));
    match colors.iter().any(|&color| near(color, center)) || colors.is_empty() {
        true => PieceShape::Fill,
        false => PieceShape::Subject,
    }
}

/// The colors that run round `pixels`: those of its bands ([`peel`]),
/// else those of its border ([`background_colors`]) that at least
/// [`MARGIN`]'s sides hold some of.
fn around(pixels: &RgbaImage) -> Vec<Color> {
    let peeled = peel(pixels, MARGIN).colors;
    if !peeled.is_empty() {
        return peeled;
    }
    let (width, height) = pixels.dimensions();
    let sides: [Vec<Color>; 4] = [
        (0..width).map(|x| rgb(pixels.get_pixel(x, 0))).collect(),
        (0..width)
            .map(|x| rgb(pixels.get_pixel(x, height - 1)))
            .collect(),
        (0..height).map(|y| rgb(pixels.get_pixel(0, y))).collect(),
        (0..height)
            .map(|y| rgb(pixels.get_pixel(width - 1, y)))
            .collect(),
    ];
    let holds = |color: Color| {
        let holding = sides
            .iter()
            .filter(|side| side.iter().any(|&c| near(c, color)));
        holding.count() >= MARGIN.sides
    };
    background_colors(pixels)
        .into_iter()
        .filter(|&color| holds(color))
        .collect()
}

/// `picture`, a piece of a part that keeps several still pictures (a tile
/// set's tiles), made to fit `spec`, cut as what it is: `shape`, the word
/// its plan wrote for it, else what its picture shows ([`shape_of`]).
///
/// A [`PieceShape::Fill`] (a sky, dirt, stone, water) tiles edge to edge,
/// so it is never made see-through: it is cropped of any margin, frame or
/// outline drawn round it ([`fill_frame`]) and kept solid. A [`PieceShape::Subject`]
/// (a leaf, a flower, a sign, a platform) is cut out of its background,
/// the bands round it too, though its slot keeps no transparency: live run
/// 9's five decoration tiles each sat on a pastel square that showed as a
/// grid in the map. It is kept see-through only when `clear` (it is kept
/// as a PNG); a JPEG keeps it solid. A piece of a slot that keeps
/// transparency, with no word for it, is cut out as any picture is
/// ([`fit`]).
pub(crate) fn fit_piece(
    picture: &DynamicImage,
    spec: &ImageSpec,
    (shape, clear): (Option<PieceShape>, bool),
) -> Result<DynamicImage, String> {
    let pixels = picture.to_rgba8();
    let shape = match (shape, spec.alpha) {
        (Some(shape), _) => shape,
        (None, true) => PieceShape::Subject,
        (None, false) => shape_of(&pixels),
    };
    let alpha = shape == PieceShape::Subject && clear;
    let bands = match alpha {
        true => peel(&pixels, MARGIN).clearing(),
        false => Vec::new(),
    };
    let cut = Cut {
        bands: &bands,
        pockets: alpha,
        framing: match shape {
            PieceShape::Fill => fill_frame,
            PieceShape::Subject => frame,
        },
    };
    let spec = ImageSpec {
        alpha,
        ..spec.clone()
    };
    fit_around(pixels, &spec, &cut)
}

/// A picture's longer side over this is the side of the smallest pocket of
/// its background inside a subject that is cleared ([`clear_pockets`]): a
/// fiftieth, the size of a third of a 16 pixel tile's pixel.
const POCKET_SHARE: u32 = 50;

/// Clear each pocket of the background `colors` left inside the subject of
/// `pixels`, once what of them reaches the border is cleared: each patch of
/// them, its pixels side by side, at least [`POCKET_SHARE`] across in area.
/// A piece is drawn on a background of a color it doesn't use, so what of
/// it shows between a leaf and its stem is background too: live run 9's
/// leaf would keep a grey pixel there. A speck of a near color in the
/// subject's own drawing is smaller, and stays.
fn clear_pockets(pixels: &mut RgbaImage, colors: &[Color]) {
    let (width, height) = pixels.dimensions();
    let side = (width.max(height) / POCKET_SHARE).max(1);
    let least = (side * side) as usize;
    let at = |x: u32, y: u32| (y * width + x) as usize;
    let inside =
        |pixel: &Rgba<u8>| pixel[3] >= SOLID && colors.iter().any(|&color| near(rgb(pixel), color));
    let mut seen = vec![false; (width * height) as usize];
    for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
        if seen[at(x, y)] || !inside(pixels.get_pixel(x, y)) {
            continue;
        }
        let mut patch = vec![(x, y)];
        let mut queue = vec![(x, y)];
        seen[at(x, y)] = true;
        while let Some((x, y)) = queue.pop() {
            let around = [(-1, 0), (1, 0), (0, -1), (0, 1)].into_iter();
            for (dx, dy) in around {
                let (x, y) = ((i64::from(x) + dx) as u32, (i64::from(y) + dy) as u32);
                if x < width && y < height && !seen[at(x, y)] && inside(pixels.get_pixel(x, y)) {
                    seen[at(x, y)] = true;
                    patch.push((x, y));
                    queue.push((x, y));
                }
            }
        }
        if patch.len() >= least {
            for (x, y) in patch {
                pixels.put_pixel(x, y, Rgba([0, 0, 0, 0]));
            }
        }
    }
}

/// Clear every pixel of `pixels` of one of the background `colors`
/// reachable from the border without crossing the subject.
fn clear_border(pixels: &mut RgbaImage, colors: &[[i32; 3]]) {
    let (width, height) = pixels.dimensions();
    let at = |x: u32, y: u32| (y * width + x) as usize;
    let mut seen = vec![false; (width * height) as usize];
    let mut queue: Vec<(u32, u32)> = Vec::new();
    for x in 0..width {
        queue.push((x, 0));
        queue.push((x, height - 1));
    }
    for y in 0..height {
        queue.push((0, y));
        queue.push((width - 1, y));
    }
    while let Some((x, y)) = queue.pop() {
        if seen[at(x, y)] || !is_background(pixels.get_pixel(x, y), colors) {
            continue;
        }
        seen[at(x, y)] = true;
        pixels.put_pixel(x, y, Rgba([0, 0, 0, 0]));
        if x > 0 {
            queue.push((x - 1, y));
        }
        if y > 0 {
            queue.push((x, y - 1));
        }
        if x + 1 < width {
            queue.push((x + 1, y));
        }
        if y + 1 < height {
            queue.push((x, y + 1));
        }
    }
}

/// Whether a flat background of `color` is a chroma key: a strong color no
/// subject is drawn in.
fn keyed(color: [i32; 3]) -> bool {
    let strongest = color.iter().max().copied().unwrap_or_default();
    let weakest = color.iter().min().copied().unwrap_or_default();
    strongest - weakest >= KEY_CHROMA
}

/// Clear every pixel of `pixels` within [`TOLERANCE`] of the chroma `key`,
/// wherever it is, then unmix the key from the pixels near them
/// ([`decontaminate`]).
fn clear_key(pixels: &mut RgbaImage, key: [i32; 3]) {
    for pixel in pixels.pixels_mut() {
        let near =
            (0..3).all(|channel| (i32::from(pixel[channel]) - key[channel]).abs() <= TOLERANCE);
        if near {
            *pixel = Rgba([0, 0, 0, 0]);
        }
    }
    decontaminate(pixels, key);
}

/// How far each pixel of `pixels` is from a clear one, stepping across
/// sides and corners alike (a blend runs as wide on a diagonal edge), up
/// to `band`; farther is `u32::MAX`.
fn distances(pixels: &RgbaImage, band: u32) -> Vec<u32> {
    let (width, height) = pixels.dimensions();
    let at = |x: u32, y: u32| (y * width + x) as usize;
    let mut far = vec![u32::MAX; (width * height) as usize];
    let mut queue = std::collections::VecDeque::new();
    for (x, y, pixel) in pixels.enumerate_pixels() {
        if pixel[3] == 0 {
            far[at(x, y)] = 0;
            queue.push_back((x, y));
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        let next = far[at(x, y)] + 1;
        if next > band {
            continue;
        }
        let around = (-1..=1_i64).flat_map(|dy| (-1..=1_i64).map(move |dx| (dx, dy)));
        for (dx, dy) in around {
            let (x, y) = ((i64::from(x) + dx) as u32, (i64::from(y) + dy) as u32);
            if x < width && y < height && far[at(x, y)] == u32::MAX {
                far[at(x, y)] = next;
                queue.push_back((x, y));
            }
        }
    }
    far
}

/// How much of the chroma `key` `pixel` holds, from 0 to 1: how far its key
/// channels (those the key is strong in) stand above its others, against
/// how far the key's own do.
fn key_share(pixel: &Rgba<u8>, key: [i32; 3]) -> f32 {
    let strongest = key.iter().max().copied().unwrap_or_default();
    let weakest = key.iter().min().copied().unwrap_or_default();
    let middle = (strongest + weakest) / 2;
    let (mut low, mut high) = (i32::MAX, i32::MIN);
    let (mut key_low, mut key_high) = (i32::MAX, i32::MIN);
    for channel in 0..3 {
        let value = i32::from(pixel[channel]);
        match key[channel] > middle {
            true => {
                low = low.min(value);
                key_low = key_low.min(key[channel]);
            }
            false => {
                high = high.max(value);
                key_high = key_high.max(key[channel]);
            }
        }
    }
    let contrast = (key_low - key_high).max(1) as f32;
    ((low - high) as f32 / contrast).clamp(0.0, 1.0)
}

/// Take the chroma `key` blended into the subject's edge out of `pixels`:
/// each pixel within a few of a clear one ([`MIN_BAND`], [`BAND_SHARE`])
/// that holds at least [`MIN_SPILL`] of the key has that share taken out of
/// its opacity, and its color unmixed from the key's, so what is left is
/// the subject's own color, partly see-through.
fn decontaminate(pixels: &mut RgbaImage, key: [i32; 3]) {
    let (width, height) = pixels.dimensions();
    let band = MIN_BAND.max(width.max(height) / BAND_SHARE);
    let far = distances(pixels, band);
    for (index, pixel) in pixels.pixels_mut().enumerate() {
        if far[index] == 0 || far[index] > band {
            continue;
        }
        let share = key_share(pixel, key);
        if share < MIN_SPILL {
            continue;
        }
        if share >= ALL_KEY {
            *pixel = Rgba([0, 0, 0, 0]);
            continue;
        }
        let left = 1.0 - share;
        for channel in 0..3 {
            let mixed = f32::from(pixel[channel]) - share * key[channel] as f32;
            pixel[channel] = (mixed / left).round().clamp(0.0, 255.0) as u8;
        }
        pixel[3] = (f32::from(pixel[3]) * left).round() as u8;
    }
}

/// The box of the visible pixels of `pixels`, as its left, top, width and
/// height; `None` when none is.
fn bounds(pixels: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let mut found: Option<(u32, u32, u32, u32)> = None;
    for (x, y, _) in pixels.enumerate_pixels().filter(|(_, _, p)| p[3] > 0) {
        let (left, top, right, bottom) = found.unwrap_or((x, y, x, y));
        found = Some((left.min(x), top.min(y), right.max(x), bottom.max(y)));
    }
    let (left, top, right, bottom) = found?;
    Some((left, top, right - left + 1, bottom - top + 1))
}

/// `pixels` cut down to the box of its visible pixels; `None` when none is.
fn trim(pixels: &RgbaImage) -> Option<RgbaImage> {
    let (left, top, width, height) = bounds(pixels)?;
    Some(image::imageops::crop_imm(pixels, left, top, width, height).to_image())
}

/// A band of drawn columns (or rows) narrower than the picture's width
/// (or height) over this is a speck, not a picture of a sheet.
const SPECK_SHARE: usize = 20;

/// The most a sheet's largest picture is, over its smallest, across or
/// down: twice.
const UNEVEN: usize = 2;

/// The least share, in percent, of a picture's cell of a sheet that is
/// drawn.
const MIN_CELL_FILL: usize = 5;

/// How `picture`, drawn as one piece, is a sheet of several instead: how
/// many pictures it holds, when it is.
///
/// Once its background is cleared, a sheet's pictures stand apart. Live
/// run 7's dirt and stone tiles each came back as a 3 by 2 sheet of all
/// six tiles on the magenta key: rows of nothing ran between its two rows
/// of tiles, and columns of nothing between the tiles of each row (not
/// always down the whole sheet: a wide leaf below reached under the next
/// column's gap). A picture is a sheet when such gaps split what is drawn
/// into at least two rows, each of at least two pictures (or the same
/// down its columns), specks narrower than [`SPECK_SHARE`] of their line
/// aside, the pictures of a size ([`UNEVEN`]) and each drawn in
/// ([`MIN_CELL_FILL`]). A single subject in parts (a fly's body and
/// wings, tufts of grass in a row) is one row or one column, so it is
/// never taken for one; one whose parts stand in a grid of their own
/// could be, and nothing else is.
pub(crate) fn sheet(picture: &DynamicImage) -> Option<usize> {
    let mut pixels = picture.to_rgba8();
    clear_background(&mut pixels, &[]);
    let pixels = trim(&pixels)?;
    let solid = |x: usize, y: usize| pixels.get_pixel(x as u32, y as u32)[3] >= SOLID;
    let (width, height) = pixels.dimensions();
    let (width, height) = (width as usize, height as usize);
    // Rows of pictures first, then columns of them.
    let across = |x: usize, y: usize| solid(x, y);
    let down = |x: usize, y: usize| solid(y, x);
    [
        (&across as &dyn Fn(usize, usize) -> bool, width, height),
        (&down, height, width),
    ]
    .into_iter()
    .find_map(|(solid, long, short)| cells(solid, (long, short)))
}

/// One picture of a sheet: its lines along its row, and its row's lines.
type Cell = (Range<usize>, Range<usize>);

/// The pictures of a sheet `solid` (at `x` along a row and `y` down it)
/// holds, `size` its length along and down: its rows of pictures, split
/// by lines of nothing, then each row's pictures; `None` unless there are
/// two rows or more, each of two pictures or more, of a size, each drawn
/// in.
fn cells(solid: &dyn Fn(usize, usize) -> bool, (long, short): (usize, usize)) -> Option<usize> {
    let lines: Vec<bool> = (0..short).map(|y| (0..long).any(|x| solid(x, y))).collect();
    let rows = bands(&lines);
    let mut found: Vec<Cell> = Vec::new();
    for row in rows.iter().filter(|_| rows.len() >= 2) {
        let drawn: Vec<bool> = (0..long)
            .map(|x| row.clone().any(|y| solid(x, y)))
            .collect();
        let pictures = bands(&drawn);
        if pictures.len() < 2 {
            return None;
        }
        found.extend(pictures.into_iter().map(|along| (along, row.clone())));
    }
    let even = |side: &dyn Fn(&Cell) -> usize| {
        let largest = found.iter().map(side).max().unwrap_or_default();
        let smallest = found.iter().map(side).min().unwrap_or_default();
        largest <= smallest * UNEVEN
    };
    let filled = |(along, row): &Cell| {
        let area = along.len() * row.len();
        let cell = row.clone().flat_map(|y| along.clone().map(move |x| (x, y)));
        cell.filter(|&(x, y)| solid(x, y)).count() * 100 >= area * MIN_CELL_FILL
    };
    let sheet = !found.is_empty()
        && even(&|(along, _)| along.len())
        && even(&|(_, row)| row.len())
        && found.iter().all(filled);
    sheet.then_some(found.len())
}

/// The runs of `drawn` lines (columns or rows) between lines of nothing,
/// each at least [`SPECK_SHARE`] of them wide.
fn bands(drawn: &[bool]) -> Vec<Range<usize>> {
    let least = (drawn.len() / SPECK_SHARE).max(1);
    let mut found = Vec::new();
    let mut start = None;
    for (at, &line) in drawn.iter().chain([&false]).enumerate() {
        match (line, start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                if at - from >= least {
                    found.push(from..at);
                }
                start = None;
            }
            _ => {}
        }
    }
    found
}

/// The width of the buckets colors are counted in when pixel art is
/// scaled down ([`majority`]).
const ART_BUCKET: u8 = 24;

/// Two shades of a pixel-art picture whose means are within this of each
/// other in every channel are one ([`shades`]).
const SAME_SHADE: i32 = 16;

/// The least share of a pixel's square, over this, a dark line through
/// a surface needs to be kept in place of the surface ([`majority`]): a
/// fifth.
const LINE_SHARE: u64 = 5;

/// The least share of a pixel's square, over this, a light line through a
/// surface needs to be kept in place of the surface ([`majority`]): a
/// third. A highlight is as thin as a line, and keeping each would speckle
/// a wall; a band of foam along water's top is broader.
const LIGHT_SHARE: u64 = 3;

/// How much darker or lighter (in luma, from 0 to 255) a line is than the
/// surface it runs through, at least, for it to be kept ([`majority`]).
const LINE_CONTRAST: i64 = 40;

/// The luma of `color`, from 0 to 255.
fn luma(color: [u8; 3]) -> i64 {
    let [r, g, b] = color.map(i64::from);
    (299 * r + 587 * g + 114 * b) / 1000
}

/// How many pixels, and the sums of their red, green and blue.
type Tally = (u64, [u64; 3]);

/// The shades of a pixel-art picture ([`shades`]).
struct Shades {
    /// Each shade's color.
    colors: Vec<[u8; 3]>,
    /// The shade each bucket of [`ART_BUCKET`] is.
    of: HashMap<[u8; 3], usize>,
    /// The shade most of the picture is: its surface.
    surface: usize,
}

/// The shades of the solid pixels of `pixels`: colors counted in buckets
/// of [`ART_BUCKET`], the most common first, a bucket whose mean is within
/// [`SAME_SHADE`] of a shade's in every channel taken as that shade; each
/// shade the mean color of its pixels.
fn shades(pixels: &RgbaImage) -> Shades {
    let mut buckets: HashMap<[u8; 3], Tally> = HashMap::new();
    for pixel in pixels.pixels().filter(|pixel| pixel[3] >= SOLID) {
        let (count, sum) = buckets.entry(bucket(pixel)).or_default();
        *count += 1;
        for (total, channel) in sum.iter_mut().zip([0, 1, 2]) {
            *total += u64::from(pixel[channel]);
        }
    }
    let mut ordered: Vec<([u8; 3], Tally)> = buckets.into_iter().collect();
    ordered.sort_by(|(a, (a_count, _)), (b, (b_count, _))| b_count.cmp(a_count).then(a.cmp(b)));
    let mean = |count: u64, sum: [u64; 3]| sum.map(|total| ((total + count / 2) / count) as u8);
    let mut found: Vec<Tally> = Vec::new();
    let mut of = HashMap::new();
    for (key, (count, sum)) in ordered {
        let color = mean(count, sum).map(i32::from);
        let same = |(kept, total): &Tally| {
            let kept = mean(*kept, *total).map(i32::from);
            (0..3).all(|channel| (kept[channel] - color[channel]).abs() <= SAME_SHADE)
        };
        let at = found.iter().position(same).unwrap_or_else(|| {
            found.push((0, [0; 3]));
            found.len() - 1
        });
        let (kept, total) = &mut found[at];
        *kept += count;
        for (into, add) in total.iter_mut().zip(sum) {
            *into += add;
        }
        of.insert(key, at);
    }
    let surface = (0..found.len())
        .max_by_key(|&at| found[at].0)
        .unwrap_or_default();
    let colors = found
        .into_iter()
        .map(|(count, sum)| mean(count, sum))
        .collect();
    Shades {
        colors,
        of,
        surface,
    }
}

/// The bucket of [`ART_BUCKET`] `pixel`'s color falls in.
fn bucket(pixel: &Rgba<u8>) -> [u8; 3] {
    [0, 1, 2].map(|channel| pixel[channel] / ART_BUCKET)
}

/// `pixels` scaled to `size` as pixel art: each pixel is what most of its
/// square of `pixels` is, see-through or a shade ([`shades`]), never a
/// mix. A model draws pixel art large, each of its pixels a square of
/// many, with a band where the subject meets the background blended into
/// it: a pixel taken from one point of each square (nearest) sometimes
/// landed on that band, and live run 7's leaf tile kept nine dark purple
/// pixels of outline blended with the magenta key.
///
/// It also draws finer than the size it is kept at: live run 10's stone
/// wall, its mortar a third of a pixel of its 16 wide, came out a flat
/// grey, the mortar never most of a square, in seven grey shades a little
/// apart, each pixel the mean of its own square's colors. So a shade is
/// one color through the picture, and with `lines` (a surface drawn edge
/// to edge, not a cut-out subject, whose small light features a dark
/// outline round them would swallow) a square most of which is the
/// picture's surface is a line through it instead when a shade at least
/// [`LINE_CONTRAST`] darker holds at least [`LINE_SHARE`] of it, or one as
/// much lighter at least [`LIGHT_SHARE`] (the one that stands out most, by
/// contrast and area, when several do): the mortar of a wall, the foam
/// along water's top. Detail on what is not the surface (a tuft of grass)
/// keeps what most of its square is, as does a cut-out subject's.
fn majority(pixels: &RgbaImage, (width, height): (u32, u32), lines: bool) -> RgbaImage {
    let shades = shades(pixels);
    let colors = &shades.colors;
    let (source_width, source_height) = pixels.dimensions();
    let span = |at: u32, of: u32, from: u32| {
        let start = u64::from(at) * u64::from(from) / u64::from(of);
        let end = (u64::from(at) + 1) * u64::from(from) / u64::from(of);
        (start as u32)..(end as u32).max(start as u32 + 1).min(from)
    };
    RgbaImage::from_fn(width, height, |x, y| {
        let mut counts: Vec<(Option<usize>, u64)> = Vec::new();
        let mut all = 0;
        for sy in span(y, height, source_height) {
            for sx in span(x, width, source_width) {
                let pixel = pixels.get_pixel(sx, sy);
                let shade = (pixel[3] >= SOLID).then(|| shades.of[&bucket(pixel)]);
                all += 1;
                match counts.iter_mut().find(|(known, _)| *known == shade) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((shade, 1)),
                }
            }
        }
        let won = counts
            .iter()
            .max_by_key(|(_, count)| *count)
            .and_then(|(shade, _)| *shade);
        let Some(won) = won else {
            return Rgba([0, 0, 0, 0]);
        };
        let darker = |shade: usize| luma(colors[won]) - luma(colors[shade]);
        let stands_out = |shade: usize, count: u64| match darker(shade) {
            dark if dark >= LINE_CONTRAST => count * LINE_SHARE >= all,
            light if -light >= LINE_CONTRAST => count * LIGHT_SHARE >= all,
            _ => false,
        };
        let line = counts
            .iter()
            .filter(|_| lines && won == shades.surface)
            .filter_map(|&(shade, count)| Some((shade?, count)))
            .filter(|&(shade, count)| stands_out(shade, count))
            .max_by_key(|&(shade, count)| darker(shade).abs() * count as i64);
        let [r, g, b] = colors[line.map_or(won, |(shade, _)| shade)];
        Rgba([r, g, b, 255])
    })
}

/// `pixels` scaled to `size`: a cut-out picture fits it, centered on a
/// transparent canvas, and any other fills it. Pixel art keeps hard edges
/// ([`majority`]).
fn scale(pixels: &RgbaImage, size: (u32, u32), spec: &ImageSpec) -> RgbaImage {
    let (width, height) = size;
    let (source_width, source_height) = pixels.dimensions();
    let (fit_width, fit_height) = match spec.alpha {
        true => {
            let ratio = f64::min(
                f64::from(width) / f64::from(source_width),
                f64::from(height) / f64::from(source_height),
            );
            let side = |length: u32, limit: u32| {
                ((f64::from(length) * ratio).round() as u32).clamp(1, limit)
            };
            (side(source_width, width), side(source_height, height))
        }
        false => (width, height),
    };
    let resized = match spec.pixel_art {
        true => majority(pixels, (fit_width, fit_height), !spec.alpha),
        false => image::imageops::resize(pixels, fit_width, fit_height, FilterType::Lanczos3),
    };
    let mut canvas = RgbaImage::new(width, height);
    image::imageops::overlay(
        &mut canvas,
        &resized,
        i64::from((width - fit_width) / 2),
        i64::from((height - fit_height) / 2),
    );
    canvas
}

#[cfg(test)]
mod tests;
