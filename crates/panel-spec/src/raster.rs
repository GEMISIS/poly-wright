//! Pixels and the working-copy composite: what a picture's edit layers
//! mean, in one place, so the canvas a person paints on and the commit
//! that flattens the layers into the file agree pixel for pixel.
//!
//! A [`Raster`] is straight-alpha RGBA, row by row. [`composite`] applies
//! a working copy's visible layers to its base, bottom first:
//!
//! | Layer kind | Payload | Effect |
//! |---|---|---|
//! | `strokes` | [`StrokesPayload`]: `{ops: [..]}` | each [`StrokeOp`] in order |
//! | `image` | [`ImagePayload`]: `{x, y, region?}` | the host's decoded pixels laid over at `x`, `y`, only inside `region` |
//! | `mask` | [`MaskPayload`]: `{region}` | outside `region`, the layers below are undone (the base shows) |
//! | `transform_op` | [`TransformPayload`]: `{op: flip_h \| flip_v}` | the whole picture flipped |
//!
//! A payload that does not parse, or an op this build does not know,
//! changes nothing: an edit is never half-applied.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::slice::{LayerInfo, LayerKind, Region, WorkingInfo};

/// One straight-alpha RGBA color.
pub type Rgba = [u8; 4];

/// Fully transparent.
pub const CLEAR: Rgba = [0, 0, 0, 0];

/// A picture's pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raster {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// Its pixels, row by row, `width * height` of them.
    pub pixels: Vec<Rgba>,
}

impl Raster {
    /// A transparent picture of `width` by `height`.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![CLEAR; width as usize * height as usize],
        }
    }

    /// A picture from straight RGBA bytes, row by row; `None` unless there
    /// are exactly `width * height * 4` of them.
    pub fn from_rgba(width: u32, height: u32, bytes: &[u8]) -> Option<Self> {
        if bytes.len() != width as usize * height as usize * 4 {
            return None;
        }
        let pixels = bytes
            .chunks_exact(4)
            .map(|px| [px[0], px[1], px[2], px[3]])
            .collect();
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    /// Its pixels as straight RGBA bytes, row by row.
    pub fn rgba(&self) -> Vec<u8> {
        self.pixels.iter().flatten().copied().collect()
    }

    /// The index of `[x, y]`, when it is on the picture.
    fn index(&self, [x, y]: [i64; 2]) -> Option<usize> {
        let x = u32::try_from(x).ok().filter(|x| *x < self.width)?;
        let y = u32::try_from(y).ok().filter(|y| *y < self.height)?;
        Some(y as usize * self.width as usize + x as usize)
    }

    /// The pixel at `at`, when it is on the picture.
    pub fn get(&self, at: [i64; 2]) -> Option<Rgba> {
        self.index(at).map(|index| self.pixels[index])
    }

    /// Set the pixel at `at`, when it is on the picture.
    pub fn put(&mut self, at: [i64; 2], color: Rgba) {
        if let Some(index) = self.index(at) {
            self.pixels[index] = color;
        }
    }

    /// Fill the area connected to `at` whose colors are within
    /// `tolerance` of its color, per channel, with `color`.
    pub fn fill(&mut self, at: [i64; 2], color: Rgba, tolerance: u8) {
        let Some(from) = self.get(at) else {
            return;
        };
        if from == color {
            return;
        }
        let mut done = vec![false; self.pixels.len()];
        let mut stack = vec![at];
        while let Some([x, y]) = stack.pop() {
            let Some(index) = self.index([x, y]) else {
                continue;
            };
            if done[index] || !near(self.pixels[index], from, tolerance) {
                continue;
            }
            done[index] = true;
            self.pixels[index] = color;
            stack.extend([[x - 1, y], [x + 1, y], [x, y - 1], [x, y + 1]]);
        }
    }

    /// Mirror it left to right.
    pub fn flip_h(&mut self) {
        let width = self.width as usize;
        for row in self.pixels.chunks_exact_mut(width.max(1)) {
            row.reverse();
        }
    }

    /// Mirror it top to bottom.
    pub fn flip_v(&mut self) {
        let width = self.width as usize;
        let rows: Vec<Vec<Rgba>> = self
            .pixels
            .chunks_exact(width.max(1))
            .rev()
            .map(<[Rgba]>::to_vec)
            .collect();
        self.pixels = rows.concat();
    }

    /// Lay `over` on it with its top left at `at`, alpha over, only where
    /// `inside` (when given) says.
    pub fn lay(&mut self, over: &Raster, at: [i64; 2], inside: Option<&[bool]>) {
        for y in 0..over.height as i64 {
            for x in 0..over.width as i64 {
                let to = [at[0] + x, at[1] + y];
                let Some(index) = self.index(to) else {
                    continue;
                };
                if inside.is_some_and(|mask| !mask[index]) {
                    continue;
                }
                let source = over.pixels[(y * over.width as i64 + x) as usize];
                self.pixels[index] = blend(source, self.pixels[index]);
            }
        }
    }
}

/// `top` over `bottom`, straight alpha.
pub fn blend(top: Rgba, bottom: Rgba) -> Rgba {
    let ta = f32::from(top[3]) / 255.0;
    let ba = f32::from(bottom[3]) / 255.0;
    let out = ta + ba * (1.0 - ta);
    if out <= 0.0 {
        return CLEAR;
    }
    let channel = |at: usize| {
        let mixed = (f32::from(top[at]) * ta + f32::from(bottom[at]) * ba * (1.0 - ta)) / out;
        mixed.round() as u8
    };
    [
        channel(0),
        channel(1),
        channel(2),
        (out * 255.0).round() as u8,
    ]
}

/// Whether `a` and `b` differ by at most `tolerance` in every channel.
pub fn near(a: Rgba, b: Rgba, tolerance: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
}

/// A color as `#rrggbb`, or `#rrggbbaa` when not opaque.
pub fn hex([r, g, b, a]: Rgba) -> String {
    match a {
        255 => format!("#{r:02x}{g:02x}{b:02x}"),
        _ => format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
    }
}

/// The color `#rrggbb` or `#rrggbbaa` names.
pub fn parse_hex(text: &str) -> Option<Rgba> {
    let digits = text.trim().strip_prefix('#')?;
    let channel = |at: usize| {
        digits
            .get(at..at + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
    };
    let alpha = match digits.len() {
        6 => Some(255),
        8 => channel(6),
        _ => None,
    }?;
    Some([channel(0)?, channel(2)?, channel(4)?, alpha])
}

/// The pixels on the straight line from `a` to `b`, both ends included.
pub fn line_between(a: [i64; 2], b: [i64; 2]) -> Vec<[i64; 2]> {
    let (dx, dy) = ((b[0] - a[0]).abs(), -(b[1] - a[1]).abs());
    let (sx, sy) = ((b[0] - a[0]).signum(), (b[1] - a[1]).signum());
    let (mut x, mut y, mut error) = (a[0], a[1], dx + dy);
    let mut out = Vec::new();
    loop {
        out.push([x, y]);
        if [x, y] == b {
            return out;
        }
        let twice = 2 * error;
        if twice >= dy {
            error += dy;
            x += sx;
        }
        if twice <= dx {
            error += dx;
            y += sy;
        }
    }
}

/// Which pixels of a `width` by `height` picture `region` covers, row by
/// row: a rectangle or a mask; `None` for a shape that is not an area.
pub fn coverage(region: &Region, width: u32, height: u32) -> Option<Vec<bool>> {
    let count = width as usize * height as usize;
    match region {
        Region::Rect { x, y, w, h } => Some(
            (0..count)
                .map(|index| {
                    let px = (index % width.max(1) as usize) as f64 + 0.5;
                    let py = (index / width.max(1) as usize) as f64 + 0.5;
                    px >= *x && px < x + w && py >= *y && py < y + h
                })
                .collect(),
        ),
        Region::Mask {
            width: mw,
            height: mh,
            runs,
        } => {
            let mut bits = Vec::with_capacity(*mw as usize * *mh as usize);
            for (at, run) in runs.iter().enumerate() {
                bits.extend(std::iter::repeat_n(at % 2 == 1, *run as usize));
            }
            Some(
                (0..count)
                    .map(|index| {
                        let (px, py) =
                            (index % width.max(1) as usize, index / width.max(1) as usize);
                        px < *mw as usize
                            && bits.get(py * *mw as usize + px).copied().unwrap_or(false)
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}

/// One edit in a strokes layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum StrokeOp {
    /// Paint `color` along `points` (each joined to the last), a square
    /// brush `size` pixels across.
    Set {
        /// The pointer's path, in pixels.
        points: Vec<[i64; 2]>,
        /// `#rrggbb` or `#rrggbbaa`.
        color: String,
        /// The brush's side, in pixels.
        #[serde(default = "one")]
        size: u32,
    },
    /// Make the pixels along `points` transparent.
    Erase {
        /// The pointer's path, in pixels.
        points: Vec<[i64; 2]>,
        /// The brush's side, in pixels.
        #[serde(default = "one")]
        size: u32,
    },
    /// Fill the area connected to `at` with `color`.
    Fill {
        /// Where the fill starts.
        at: [i64; 2],
        /// `#rrggbb` or `#rrggbbaa`.
        color: String,
        /// How far it spreads into nearby colors, per channel.
        #[serde(default)]
        tolerance: u8,
    },
}

/// `1`, for serde defaults.
fn one() -> u32 {
    1
}

/// What a strokes layer holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrokesPayload {
    /// Its edits, in order.
    #[serde(default)]
    pub ops: Vec<StrokeOp>,
}

impl StrokesPayload {
    /// The payload a layer holds: the ops that parse, the rest skipped.
    pub fn of(payload: &Value) -> Self {
        let ops = payload
            .get("ops")
            .and_then(Value::as_array)
            .map(|ops| {
                ops.iter()
                    .filter_map(|op| serde_json::from_value(op.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        Self { ops }
    }

    /// As a layer's payload.
    pub fn to_value(&self) -> Value {
        serde_json::json!({ "ops": self.ops })
    }
}

/// What an image layer holds besides its pixels.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ImagePayload {
    /// Where its left edge goes.
    #[serde(default)]
    pub x: i64,
    /// Where its top edge goes.
    #[serde(default)]
    pub y: i64,
    /// Only this area of the picture changes (an agent's answer to a
    /// selection).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<Region>,
}

/// What a mask layer holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaskPayload {
    /// The area the layers below may change.
    pub region: Region,
}

/// What a transform layer holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransformPayload {
    /// `flip_h` or `flip_v`.
    pub op: String,
}

/// A square brush `size` across, centered on `at`.
fn dab(raster: &mut Raster, at: [i64; 2], size: u32, color: Rgba) {
    let size = i64::from(size.max(1));
    let start = -(size - 1) / 2;
    for dy in start..start + size {
        for dx in start..start + size {
            raster.put([at[0] + dx, at[1] + dy], color);
        }
    }
}

/// Paint along `points`, each joined to the last.
fn trace(raster: &mut Raster, points: &[[i64; 2]], size: u32, color: Rgba) {
    let mut last: Option<[i64; 2]> = None;
    for point in points {
        let from = last.unwrap_or(*point);
        for at in line_between(from, *point) {
            dab(raster, at, size, color);
        }
        last = Some(*point);
    }
}

/// Apply one stroke op.
pub fn apply_op(raster: &mut Raster, op: &StrokeOp) {
    match op {
        StrokeOp::Set {
            points,
            color,
            size,
        } => {
            if let Some(color) = parse_hex(color) {
                trace(raster, points, *size, color);
            }
        }
        StrokeOp::Erase { points, size } => trace(raster, points, *size, CLEAR),
        StrokeOp::Fill {
            at,
            color,
            tolerance,
        } => {
            if let Some(color) = parse_hex(color) {
                raster.fill(*at, color, *tolerance);
            }
        }
    }
}

/// Apply one layer to `raster`, which holds everything below it. `base`
/// is the file's picture (what a mask restores); `pixels` is an image
/// layer's decoded picture.
pub fn apply_layer(raster: &mut Raster, base: &Raster, layer: &LayerInfo, pixels: Option<&Raster>) {
    match layer.kind {
        LayerKind::Strokes => {
            for op in StrokesPayload::of(&layer.payload).ops {
                apply_op(raster, &op);
            }
        }
        LayerKind::Image => {
            let Some(over) = pixels else {
                return;
            };
            let Ok(placed) = serde_json::from_value::<ImagePayload>(layer.payload.clone()) else {
                return;
            };
            let inside = placed
                .region
                .as_ref()
                .and_then(|region| coverage(region, raster.width, raster.height));
            raster.lay(over, [placed.x, placed.y], inside.as_deref());
        }
        LayerKind::Mask => {
            let Ok(mask) = serde_json::from_value::<MaskPayload>(layer.payload.clone()) else {
                return;
            };
            let Some(inside) = coverage(&mask.region, raster.width, raster.height) else {
                return;
            };
            for ((pixel, keep), under) in raster.pixels.iter_mut().zip(inside).zip(&base.pixels) {
                if !keep {
                    *pixel = *under;
                }
            }
        }
        LayerKind::TransformOp => {
            match serde_json::from_value::<TransformPayload>(layer.payload.clone())
                .map(|t| t.op)
                .as_deref()
            {
                Ok("flip_h") => raster.flip_h(),
                Ok("flip_v") => raster.flip_v(),
                _ => {}
            }
        }
    }
}

/// The picture a working copy shows: `base` with its visible layers
/// applied in order. `pixels` gives an image layer's decoded picture
/// (`None` while the host has none: that layer is skipped).
pub fn composite(
    base: &Raster,
    working: &WorkingInfo,
    pixels: &dyn Fn(&LayerInfo) -> Option<std::sync::Arc<Raster>>,
) -> Raster {
    let mut out = base.clone();
    for layer in working.visible() {
        let decoded = match layer.kind {
            LayerKind::Image => pixels(layer),
            _ => None,
        };
        apply_layer(&mut out, base, layer, decoded.as_deref());
    }
    out
}

#[cfg(test)]
mod tests;
