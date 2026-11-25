//! A sheet's frames placed together, so they play as one motion.
//!
//! [`super::fit`] trims a picture to what is drawn, scales that to the
//! size and centres it: right for one picture, wrong for the frames of an
//! animation. The live run of 2026-11-19 drew a slime's run as six frames;
//! each was fitted on its own, so a squashed frame was blown up to fill its
//! cell and a stretched one shrunk, no two shared a ground line, and one
//! kept a second blob beside it that halved the slime's size.
//!
//! So a sheet's pictures are cut first ([`cut`]) and seated together
//! ([`seat`]):
//!
//! - **One scale.** The key pose is the subject's true size: it fits the
//!   cell, and every frame is scaled as it is, less only as far as a frame
//!   needs to fit too. With a key pose the part kept (a frame redrawn
//!   alone, a change, the frames a state lacks), the frames the part has
//!   are at their true size already, and the scale is read from them: the
//!   one that gives a new frame the height of the frame it replaces
//!   ([`Member::was`], the middle one of them all, so one frame drawn
//!   wrong moves nothing); for frames that replace none, the one that
//!   gives the new frame of middle height the middle height of the frames
//!   the part has. A model shown a picture cropped to its subject draws
//!   its own with room about it, so the size it drew at says little: only
//!   a part with a key pose and no frame at all falls back on that, the
//!   key pose having been shown at the cell's own size.
//! - **A frame that would not fit** at anything near that scale (over
//!   [`OVERSIZE`] times too large) is not allowed to shrink the others: it
//!   is fitted on its own, and said ([`Seated::over`]), so its state's
//!   repair redraws it.
//! - **Bottom centre.** Every frame stands on its cell's bottom edge, its
//!   weight ([`centre`]) on the cell's middle. A state whose frames travel
//!   (a jump: its highest frame at least [`TRAVEL`] of the subject's height
//!   above its lowest, as the model placed them in its pictures) keeps that
//!   travel above the line, as far as its cell has room over it, so a jump
//!   still rises in its cell; less than that is the model's drift from
//!   picture to picture, and is flattened.
//! - **Detached parts are removed** before anything is measured
//!   ([`shed_islands`]): what stands apart from the subject's main body by
//!   more than a small gap.

use image::{DynamicImage, Rgba, RgbaImage};
use polywright_core::kind::ImageSpec;

use super::edge::{smooth, unmix};
use super::{background_colors, bounds, clear_background, majority};

/// Why a picture with nothing drawn on its background can't be kept.
pub(super) const NOTHING_LEFT: &str =
    "nothing is left of the picture once its background is removed";

/// A picture's longer side over this is how far apart two of its parts
/// stand, at least, for them to be apart: 16 pixels of a 1024 pixel
/// picture.
const GAP_SHARE: u32 = 64;

/// The least that gap is, in pixels.
const MIN_GAP: u32 = 2;

/// A removed part is said when it is at least the main body over this.
const SAID_SHARE: usize = 50;

/// How many times too large for its cell, at the key pose's scale, a frame
/// is before it is fitted on its own and said.
pub(crate) const OVERSIZE: f64 = 1.3;

/// The share of the subject's height a state's frames travel, at least,
/// for the travel to be its motion.
const TRAVEL: f64 = 0.2;

/// A subject cut out of its background, as large as it was drawn.
#[derive(Debug, Clone)]
pub(crate) struct CutOut {
    /// Its pixels, trimmed to what is drawn.
    pixels: RgbaImage,
    /// Where its lowest row is in the picture it was drawn in, from 0 at
    /// the top to 1 at the bottom.
    bottom: f64,
    /// That picture's height, in pixels.
    canvas: f64,
    /// Whether a part standing apart from it was removed.
    pub(crate) shed: bool,
}

impl CutOut {
    /// What is drawn in `pixels`, a picture whose background is clear
    /// already (a key pose the part keeps); `None` when nothing is.
    pub(crate) fn of(pixels: &RgbaImage, shed: bool) -> Option<Self> {
        let (left, top, width, height) = bounds(pixels)?;
        let canvas = f64::from(pixels.height());
        Some(Self {
            pixels: image::imageops::crop_imm(pixels, left, top, width, height).to_image(),
            bottom: f64::from(top + height) / canvas,
            canvas,
            shed,
        })
    }

    /// How tall what is drawn is, in pixels.
    pub(crate) fn height(&self) -> u32 {
        self.pixels.height()
    }

    /// Its width, in heights of the picture it was drawn in.
    fn wide(&self) -> f64 {
        f64::from(self.pixels.width()) / self.canvas
    }

    /// Its height, in heights of the picture it was drawn in.
    fn tall(&self) -> f64 {
        f64::from(self.pixels.height()) / self.canvas
    }
}

/// The subject of `picture`, cut out of its background, its edge unmixed
/// from it ([`unmix`]) and its detached parts removed; `Err` says why
/// there is none.
pub(crate) fn cut(picture: &DynamicImage) -> Result<CutOut, String> {
    let mut pixels = picture.to_rgba8();
    let around = background_colors(&pixels);
    clear_background(&mut pixels, &[]);
    unmix(&mut pixels, &around);
    let shed = shed_islands(&mut pixels);
    CutOut::of(&pixels, shed).ok_or_else(|| NOTHING_LEFT.to_owned())
}

/// Clear every part of `pixels` that stands apart from its main body: the
/// picture is read in squares a gap wide ([`GAP_SHARE`], [`MIN_GAP`]),
/// squares with anything drawn that touch (corners too) are one part, and
/// only the part with the most drawn in it stays. Whether what was removed
/// is worth saying ([`SAID_SHARE`] of the main body, not a speck).
fn shed_islands(pixels: &mut RgbaImage) -> bool {
    let (width, height) = pixels.dimensions();
    let gap = MIN_GAP.max(width.max(height) / GAP_SHARE);
    let (across, down) = (width.div_ceil(gap), height.div_ceil(gap));
    let at = |x: u32, y: u32| ((y / gap) * across + x / gap) as usize;
    let mut mass = vec![0_usize; (across * down) as usize];
    for (x, y, _) in pixels.enumerate_pixels().filter(|(_, _, p)| p[3] > 0) {
        mass[at(x, y)] += 1;
    }
    let mut part = vec![usize::MAX; mass.len()];
    let mut totals: Vec<usize> = Vec::new();
    for start in (0..mass.len()).filter(|&square| mass[square] > 0) {
        if part[start] != usize::MAX {
            continue;
        }
        let mut total = 0;
        let mut queue = vec![start];
        part[start] = totals.len();
        while let Some(square) = queue.pop() {
            total += mass[square];
            let (x, y) = (square as u32 % across, square as u32 / across);
            let around = (-1..=1_i64).flat_map(|dy| (-1..=1_i64).map(move |dx| (dx, dy)));
            for (dx, dy) in around {
                let (x, y) = ((i64::from(x) + dx) as u32, (i64::from(y) + dy) as u32);
                let next = (y.wrapping_mul(across).wrapping_add(x)) as usize;
                if x < across && y < down && mass[next] > 0 && part[next] == usize::MAX {
                    part[next] = totals.len();
                    queue.push(next);
                }
            }
        }
        totals.push(total);
    }
    let main = (0..totals.len())
        .max_by_key(|&at| (totals[at], std::cmp::Reverse(at)))
        .unwrap_or_default();
    let mut shed = 0;
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        if pixel[3] > 0 && part[at(x, y)] != main {
            *pixel = Rgba([0, 0, 0, 0]);
            shed += 1;
        }
    }
    shed > 0 && shed * SAID_SHARE >= totals[main]
}

/// One picture of a sheet to seat.
pub(crate) struct Member<'a> {
    /// Its subject.
    pub(crate) cut: &'a CutOut,
    /// Which state it is a frame of; `None` for the key pose.
    pub(crate) state: Option<usize>,
    /// Whether its state is drawn in part, so the frames it stands beside
    /// are not among the members: its travel is measured from the key
    /// pose's ground line too.
    pub(crate) alone: bool,
    /// How tall what is drawn in the frame it replaces is, in pixels of
    /// its cell, when it replaces one.
    pub(crate) was: Option<u32>,
}

/// A picture seated in its cell.
pub(crate) struct Seated {
    /// The cell.
    pub(crate) picture: RgbaImage,
    /// How many times too large for its cell it was drawn, when it was
    /// fitted on its own ([`OVERSIZE`]).
    pub(crate) over: Option<f64>,
}

/// Where across `pixels` its weight is, from 0 at its left to 1 at its
/// right: the middle of what is drawn, each pixel counted by how solid it
/// is. A cape streaming behind a runner widens the box and hardly moves
/// the weight, so the body stays put from frame to frame.
fn centre(pixels: &RgbaImage) -> f64 {
    let (mut sum, mut weight) = (0.0, 0.0);
    for (x, _, pixel) in pixels.enumerate_pixels() {
        let solid = f64::from(pixel[3]);
        sum += (f64::from(x) + 0.5) * solid;
        weight += solid;
    }
    sum / weight.max(1.0) / f64::from(pixels.width())
}

/// `members`, the pictures one run drew for a sheet, each seated in a cell
/// of `spec`'s size as the module docs say, in their order. `kept` is the
/// key pose the part keeps, when the run drew none, and `had` how tall
/// what is drawn in each frame the part has is, in pixels.
pub(crate) fn seat(
    members: &[Member<'_>],
    (kept, had): (Option<&CutOut>, &[u32]),
    spec: &ImageSpec,
) -> Vec<Seated> {
    let (cell_width, cell_height) = (f64::from(spec.width), f64::from(spec.height));
    let fit = |cut: &CutOut| f64::min(cell_width / cut.wide(), cell_height / cut.tall());
    // The scale the subject's true size is kept at (cell pixels to a
    // picture's height), that size's height, and its ground line.
    let drawn = members.iter().find(|member| member.state.is_none());
    let mut by_height: Vec<&CutOut> = members.iter().map(|member| member.cut).collect();
    by_height.sort_by(|a, b| a.tall().total_cmp(&b.tall()));
    let Some(middle) = by_height.get(by_height.len() / 2) else {
        return Vec::new();
    };
    // The scale that gives a frame the height of the one it replaces: the
    // middle one of them all.
    let replaced = members.iter().filter_map(|member| {
        let was = f64::from(member.was?);
        Some(was / member.cut.tall())
    });
    let mut replaced: Vec<f64> = replaced.collect();
    replaced.sort_by(f64::total_cmp);
    // Else the one that gives the new frame of middle height the middle
    // height of the frames the part has.
    let mut had: Vec<u32> = had.to_vec();
    had.sort_unstable();
    let beside = had.get(had.len() / 2);
    let beside = beside.map(|height| f64::from(*height) / middle.tall());
    let old = replaced.get(replaced.len() / 2).copied().or(beside);
    let (scale, tall, ground) = match (drawn, kept) {
        (Some(key), _) => (fit(key.cut), key.cut.tall(), Some(key.cut.bottom)),
        (None, Some(key)) => (old.unwrap_or(key.canvas), key.tall(), Some(key.bottom)),
        (None, None) => (old.unwrap_or(fit(middle)), middle.tall(), None),
    };
    // How far above its state's lowest frame each stands.
    let rise = |member: &Member<'_>| {
        let peers = members.iter().filter(|other| other.state == member.state);
        let beside = ground.filter(|_| member.alone);
        let line = peers
            .map(|other| other.cut.bottom)
            .chain(beside)
            .fold(member.cut.bottom, f64::max);
        line - member.cut.bottom
    };
    let drawn_at: Vec<f64> = members.iter().map(rise).collect();
    let travels = |state: Option<usize>| {
        let of_state = members.iter().zip(&drawn_at);
        let rises = of_state.filter(|(member, _)| member.state == state);
        let most = rises.map(|(_, rise)| *rise).fold(0.0, f64::max);
        state.is_some() && most >= TRAVEL * tall
    };
    let rises: Vec<f64> = members
        .iter()
        .zip(&drawn_at)
        .map(|(member, rise)| match travels(member.state) {
            true => *rise,
            false => 0.0,
        })
        .collect();
    let needs: Vec<f64> = members.iter().map(|member| fit(member.cut)).collect();
    let over = |need: f64| need * OVERSIZE < scale;
    let shared = needs
        .iter()
        .copied()
        .filter(|need| !over(*need))
        .fold(scale, f64::min);
    members
        .iter()
        .zip(needs.iter().zip(&rises))
        .map(|(member, (need, rise))| {
            let by = match over(*need) {
                true => *need,
                false => shared,
            };
            let side = |length: f64, limit: u32| ((length * by).round() as u32).clamp(1, limit);
            let width = side(member.cut.wide(), spec.width);
            let height = side(member.cut.tall(), spec.height);
            let resized = match spec.pixel_art {
                true => majority(&member.cut.pixels, (width, height), false),
                false => smooth(&member.cut.pixels, (width, height)),
            };
            let lift = ((rise * by).round() as u32).min(spec.height - height);
            let middle = centre(&member.cut.pixels) * f64::from(width);
            let left = (cell_width / 2.0 - middle).round().max(0.0) as u32;
            let mut picture = RgbaImage::new(spec.width, spec.height);
            image::imageops::overlay(
                &mut picture,
                &resized,
                i64::from(left.min(spec.width - width)),
                i64::from(spec.height - height - lift),
            );
            Seated {
                picture,
                over: over(*need).then_some(scale / need),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
