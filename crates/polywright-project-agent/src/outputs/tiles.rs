//! A tile set held together once its tiles are cut to their cells: one
//! palette across the set, and each tile measured.
//!
//! Each tile of a sheet is drawn alone and cut on its own, so each had
//! its own shades: the live run that drew a 21 tile, 16 pixel forest set
//! landed a sheet of 1,516 colors, four tiles of it little more than a
//! haze of half see-through pixels, and edges that met their neighbours
//! in different rows. Nothing looked, so nothing was sent back.
//!
//! [`one_palette`] gives a pixel-art set one palette: the colors of every
//! tile together are cut down to a few ([`colors_for`]) by median cut, and
//! each pixel takes the one its color fell in. Median cut is written here,
//! a few dozen lines, rather than taken from a crate: the `color_quant`
//! the lockfile has through `image` is NeuQuant, which fits a net to
//! sampled pixels and gives no promise that a sheet already within its
//! palette comes back as it is. This one does.
//!
//! [`check`] measures each tile as it is kept: a subject with next to
//! nothing drawn, a tile that is mostly half see-through, a fill of one
//! flat color, a fill whose right edge does not meet its own left (lit
//! from one side, so it shows a line each time it repeats), and a
//! tile named as another's neighbour (`platform-left`, `platform-middle`,
//! `platform-right`) whose edge does not meet it. Each finding names its
//! tile, so its repair draws that tile again and no other
//! ([`super::pixels`]).

use std::collections::BTreeMap;

use image::{Rgba, RgbaImage};
use panel_spec::contract::ContractError;
use polywright_core::kind::pieces::PieceShape;

use super::pixels::tile_pointer;

/// The alpha at or above which a pixel is solid.
const SOLID: u8 = 128;

/// A sheet of at most this many tiles keeps [`FEW_COLORS`]; a larger one
/// [`MANY_COLORS`].
const FEW_TILES: usize = 8;

/// The colors a small set keeps.
const FEW_COLORS: usize = 16;

/// The colors a large set keeps.
const MANY_COLORS: usize = 32;

/// The least share of its cell, over this, a subject draws: a tenth.
const DRAWN_SHARE: usize = 10;

/// How far apart, in luma from 0 to 255, a fill's lightest and darkest
/// pixels are, at least, for it to be more than one flat color.
const FLAT: i64 = 12;

/// How far apart, in luma, two pixels that meet across an edge may be and
/// still join.
const JOIN: i64 = 48;

/// The share of an edge's rows, in percent, that don't join at or past
/// which the edge doesn't.
const SEAM: usize = 40;

/// A tile's width over this is how many columns apart, at most, two of
/// its columns are compared for the sharpest edge inside it (two at the
/// least).
const REACH: u32 = 32;

/// Words in a fill's look that say it is meant to be one flat color.
const MEANT_FLAT: [&str; 6] = ["flat", "plain", "solid", "blank", "empty", "clear"];

/// What a tile's name calls the piece between a left and a right one.
const MIDDLE: [&str; 3] = ["middle", "center", "mid"];

/// How many colors a pixel-art sheet of `tiles` tiles keeps.
pub(crate) fn colors_for(tiles: usize) -> usize {
    match tiles <= FEW_TILES {
        true => FEW_COLORS,
        false => MANY_COLORS,
    }
}

/// A color, and how many pixels have it.
type Counted = ([u8; 3], u64);

/// How far apart the colors of `colors` are in the channel they are
/// farthest apart in, with that channel.
fn widest(colors: &[Counted]) -> (u8, usize) {
    let spread = |at: usize| {
        let values = colors.iter().map(|(color, _)| color[at]);
        let (low, high) = values.fold((u8::MAX, u8::MIN), |(low, high), value| {
            (low.min(value), high.max(value))
        });
        (high - low, at)
    };
    [0, 1, 2].map(spread).into_iter().max().unwrap_or_default()
}

/// Give the solid pixels of `pixels` one palette of at most `most` colors:
/// by median cut, the colors there are split again and again where they
/// are farthest apart, each half holding as many pixels as the other,
/// until there are `most` groups, and every pixel takes the mean color of
/// its group. A picture of no more colors than that is left as it is.
pub(crate) fn one_palette(pixels: &mut RgbaImage, most: usize) {
    let mut counts: BTreeMap<[u8; 3], u64> = BTreeMap::new();
    for pixel in pixels.pixels().filter(|pixel| pixel[3] >= SOLID) {
        *counts.entry([pixel[0], pixel[1], pixel[2]]).or_default() += 1;
    }
    let mut groups: Vec<Vec<Counted>> = vec![counts.into_iter().collect()];
    while groups.len() < most {
        // The group whose colors are farthest apart, when any has two.
        let split = (0..groups.len())
            .filter(|&at| groups[at].len() > 1)
            .max_by_key(|&at| (widest(&groups[at]).0, std::cmp::Reverse(at)));
        let Some(at) = split else {
            break;
        };
        let mut group = groups.swap_remove(at);
        let (_, channel) = widest(&group);
        group.sort_by_key(|(color, _)| (color[channel], *color));
        let half = group.iter().map(|(_, count)| count).sum::<u64>() / 2;
        let mut before = 0;
        let cut = group.iter().position(|(_, count)| {
            before += count;
            before > half
        });
        // Each half keeps a color at least.
        let cut = cut.unwrap_or_default().clamp(1, group.len() - 1);
        let upper = group.split_off(cut);
        groups.push(group);
        groups.push(upper);
    }
    let mut becomes: BTreeMap<[u8; 3], [u8; 3]> = BTreeMap::new();
    for group in groups {
        let all: u64 = group.iter().map(|(_, count)| count).sum();
        let mean = [0, 1, 2].map(|at| {
            let sum: u64 = group
                .iter()
                .map(|(c, count)| u64::from(c[at]) * count)
                .sum();
            ((sum + all / 2) / all.max(1)) as u8
        });
        becomes.extend(group.into_iter().map(|(color, _)| (color, mean)));
    }
    for pixel in pixels.pixels_mut().filter(|pixel| pixel[3] >= SOLID) {
        let [r, g, b] = becomes[&[pixel[0], pixel[1], pixel[2]]];
        *pixel = Rgba([r, g, b, pixel[3]]);
    }
}

/// One tile of a set, as it is kept.
pub(crate) struct Tile<'a> {
    /// Its place in the set, from 1.
    pub(crate) n: u32,
    /// What the set calls it.
    pub(crate) name: &'a str,
    /// Whether it fills its cell or stands on it.
    pub(crate) shape: PieceShape,
    /// How its spec says it looks.
    pub(crate) look: &'a str,
    /// Its cell.
    pub(crate) pixels: RgbaImage,
}

/// The luma of `pixel`, from 0 to 255.
fn luma(pixel: &Rgba<u8>) -> i64 {
    let [r, g, b] = [0, 1, 2].map(|at| i64::from(pixel[at]));
    (299 * r + 587 * g + 114 * b) / 1000
}

/// How many of the rows where column `at` of `left` meets column `beside`
/// of `right` don't join (one solid and one not, or their shades far
/// apart), and how many rows either draws in.
fn columns((left, at): (&RgbaImage, u32), (right, beside): (&RgbaImage, u32)) -> (usize, usize) {
    let rows = 0..left.height().min(right.height());
    let (mut apart, mut drawn) = (0, 0);
    for y in rows {
        let (a, b) = (left.get_pixel(at, y), right.get_pixel(beside, y));
        let solid = (a[3] >= SOLID, b[3] >= SOLID);
        if solid == (false, false) {
            continue;
        }
        drawn += 1;
        apart += usize::from(solid != (true, true) || (luma(a) - luma(b)).abs() > JOIN);
    }
    (apart, drawn)
}

/// How `left`'s right edge meets `right`'s left edge ([`columns`]).
fn seam(left: &RgbaImage, right: &RgbaImage) -> (usize, usize) {
    columns((left, left.width() - 1), (right, 0))
}

/// Whether an edge of which `apart` of `drawn` rows don't join doesn't.
fn parted((apart, drawn): (usize, usize)) -> bool {
    apart > 0 && apart * 100 >= drawn * SEAM
}

/// The words of a tile's `name`, split at its dashes and underscores.
fn words(name: &str) -> Vec<&str> {
    name.split(['-', '_']).collect()
}

/// What is wrong with tile `tile` on its own, when anything is.
fn alone(tile: &Tile<'_>) -> Option<ContractError> {
    let (n, name) = (tile.n, tile.name);
    let area = (tile.pixels.width() * tile.pixels.height()) as usize;
    let solid: Vec<&Rgba<u8>> = tile.pixels.pixels().filter(|p| p[3] >= SOLID).collect();
    let seen = tile.pixels.pixels().filter(|pixel| pixel[3] > 0).count();
    let found = |expected: &str, actual: String, fix: String| {
        Some(ContractError::new(&tile_pointer(n), expected, actual).fix(fix))
    };
    let subject = tile.shape == PieceShape::Subject;
    if solid.is_empty() || (subject && solid.len() * DRAWN_SHARE < area) {
        return found(
            "a tile drawn clearly in its cell",
            format!(
                "tile {n} ({name}) is nearly empty: {} of its {area} pixels are drawn",
                solid.len()
            ),
            format!("draw tile {n} ({name}) again, larger and solid, filling most of its picture"),
        );
    }
    if solid.len() * 2 < seen {
        return found(
            "a tile drawn in solid pixels",
            format!(
                "tile {n} ({name}) is mostly half see-through: {} of the {seen} pixels it draws \
                 are solid",
                solid.len()
            ),
            format!(
                "draw tile {n} ({name}) again in solid colors with a hard edge, on a plain flat \
                 background it doesn't use"
            ),
        );
    }
    if tile.shape != PieceShape::Fill {
        return None;
    }
    let lumas = solid.iter().map(|pixel| luma(pixel));
    let (dark, light) = lumas.fold((i64::MAX, i64::MIN), |(dark, light), luma| {
        (dark.min(luma), light.max(luma))
    });
    let look = tile.look.to_lowercase();
    let meant = MEANT_FLAT.iter().any(|word| look.contains(word));
    if light - dark < FLAT && !meant {
        return found(
            "a surface with some texture to it",
            format!("tile {n} ({name}) is one flat color"),
            format!("draw tile {n} ({name}) again with the texture its look describes"),
        );
    }
    // Its right edge beside its own left, as the set repeats it: parted
    // when more rows differ there than between any two columns inside it
    // a step or a few apart ([`REACH`]: a tile scaled smoothly spreads an
    // edge over that many). A pattern has edges of its own (a brick's
    // mortar, a checker's squares), and a seam no sharper than those is
    // the pattern's.
    let met = seam(&tile.pixels, &tile.pixels);
    let width = tile.pixels.width();
    let reach = (width / REACH).max(2);
    let within = (1..=reach)
        .flat_map(|step| (step..width).map(move |x| (x - step, x)))
        .map(|(a, b)| columns((&tile.pixels, a), (&tile.pixels, b)).0)
        .max();
    (parted(met) && met.0 > within.unwrap_or(0)).then(|| {
        ContractError::new(
            &tile_pointer(n),
            "a fill whose right edge meets its own left edge, so it repeats side by side",
            format!(
                "tile {n} ({name}) does not tile: {} of its {} rows differ from one side to the \
                 other",
                met.0, met.1
            ),
        )
        .fix(format!(
            "draw tile {n} ({name}) again edge to edge, with nothing lit or shaded from one \
             side, so it repeats seamlessly"
        ))
    })
}

/// What is wrong with the tiles of `tiles`, a whole set as it is kept:
/// each on its own ([`alone`]), then each named as the neighbour to the
/// right of another (`<base>-left`, then `<base>-middle` or `<base>`, then
/// `<base>-right`) whose left edge does not meet that one's right edge.
/// One finding a tile at most.
pub(crate) fn check(tiles: &[Tile<'_>]) -> Vec<ContractError> {
    let mut found: Vec<(u32, ContractError)> = tiles
        .iter()
        .filter_map(|tile| Some((tile.n, alone(tile)?)))
        .collect();
    let named = |wanted: &[&str]| tiles.iter().find(|tile| words(tile.name) == wanted);
    for left in tiles {
        let all = words(left.name);
        let Some((&"left", base)) = all.split_last() else {
            continue;
        };
        let with = |last: &'static str| [base, &[last]].concat();
        let middle = MIDDLE
            .iter()
            .find_map(|word| named(&with(word)))
            .or_else(|| named(base));
        let Some(middle) = middle else {
            continue;
        };
        let right = named(&with("right"));
        let pairs = [Some((left, middle)), right.map(|right| (middle, right))];
        for (a, b) in pairs.into_iter().flatten() {
            let met = seam(&a.pixels, &b.pixels);
            let known = found.iter().any(|(n, _)| *n == b.n);
            if parted(met) && !known {
                let (n, name, beside) = (b.n, b.name, a.name);
                let error = ContractError::new(
                    &tile_pointer(n),
                    format!("its left edge meeting {beside}'s right edge, row for row"),
                    format!(
                        "tile {n} ({name}) does not join {beside}: {} of the {} rows where they \
                         meet differ",
                        met.0, met.1
                    ),
                )
                .fix(format!(
                    "draw tile {n} ({name}) again so its left edge carries on from {beside}'s \
                     right edge: the same rows drawn, in the same shades"
                ));
                found.push((n, error));
            }
        }
    }
    found.sort_by_key(|(n, _)| *n);
    found.into_iter().map(|(_, error)| error).collect()
}

#[cfg(test)]
mod tests;
