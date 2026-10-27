//! Compositing a picture's working copy: each layer's payload read as a
//! [`Paint`], and the paints applied in order over the base.
//!
//! Payloads, by layer kind (places in pixels, colors `#rrggbb` or
//! `#rrggbbaa`; a picture is `{"blob": "<sha256>"}`, bytes the blob cache
//! keeps, or `{"base64": "..."}`, in any format the store decodes):
//!
//! - **strokes**: `{"ops": [..]}` (or the list itself), replayed onto the
//!   picture so far, as the raster editor's ops are: `set` and `erase`
//!   (`points` or `x`/`y`, with an optional square `size`), `line`
//!   (`from`, `to`, `size`), `rect` (`x`, `y`, `width`, `height`, `fill`),
//!   `clear` (an area, or everything), `fill` (a flood fill from the first
//!   point, with `tolerance`) and `replace` (`from` color to `to` color,
//!   with `tolerance`). Unknown ops do nothing.
//! - **image**: `{"picture", "x", "y", "region", "mask"}`: the picture
//!   placed with its top left at `x`, `y` and laid over what is below,
//!   only inside `region` (`{"x", "y", "width", "height"}` on the canvas)
//!   when given, and through `mask` (a picture the layer's size, its light
//!   opaque parts letting the layer through) when given.
//! - **mask**: `{"region", "picture", "invert"}`: what is below is kept
//!   inside the region and where the picture is light, and made
//!   transparent elsewhere (the other way round with `invert`).
//! - **transform_op**: `{"op": "flip_horizontal" | "flip_vertical" |
//!   "rotate90" | "rotate180" | "rotate270" | "crop" | "resize"}`, with an
//!   area for `crop` and `width`, `height` for `resize` (nearest
//!   neighbour, so pixel art stays crisp).

use base64::Engine;
use image::{GrayImage, Rgba, RgbaImage, imageops};
use panel_spec::slice::LayerKind;
use serde_json::Value;

/// A layer's payload, read and ready to apply.
#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    /// Ops replayed onto the picture so far.
    Strokes(Vec<Value>),
    /// A picture laid over it.
    Image {
        /// The picture.
        picture: RgbaImage,
        /// Where its top left goes.
        at: [i64; 2],
        /// The canvas area it is kept to.
        region: Option<[i64; 4]>,
        /// What of it shows, by lightness.
        mask: Option<GrayImage>,
    },
    /// What of the picture so far is kept.
    Mask {
        /// The canvas area kept.
        region: Option<[i64; 4]>,
        /// What is kept, by lightness.
        picture: Option<GrayImage>,
        /// Keep the rest instead.
        invert: bool,
    },
    /// A geometric change to the whole picture.
    Transform(Transform),
}

/// A geometric change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    /// Mirror left to right.
    FlipHorizontal,
    /// Mirror top to bottom.
    FlipVertical,
    /// A quarter turn clockwise.
    Rotate90,
    /// A half turn.
    Rotate180,
    /// Three quarter turns clockwise.
    Rotate270,
    /// Keep only the area `[x, y, w, h]`.
    Crop([i64; 4]),
    /// Scale to `[w, h]`.
    Resize([u32; 2]),
}

/// Reads a picture's bytes from the blob cache by SHA-256: `Ok(None)` when
/// it has none.
pub type Blobs<'a> = dyn Fn(&str) -> Result<Option<Vec<u8>>, String> + 'a;

/// The payload of a layer of `kind`, read as a [`Paint`], or why it can't
/// be; pictures it names by `blob` are read through `blobs`.
pub fn paint(kind: LayerKind, payload: &Value, blobs: &Blobs<'_>) -> Result<Paint, String> {
    match kind {
        LayerKind::Strokes => {
            let ops = payload.get("ops").unwrap_or(payload);
            ops.as_array()
                .map(|ops| Paint::Strokes(ops.clone()))
                .ok_or_else(|| "a strokes layer's payload is a list of ops, or {\"ops\": [..]}".to_owned())
        }
        LayerKind::Image => {
            let source = payload.get("picture").unwrap_or(payload);
            let picture = picture(source, blobs)?
                .ok_or("an image layer's payload names its picture: {\"picture\": {\"blob\": ..}}")?;
            let mask = match payload.get("mask") {
                Some(mask) => Some(gray(mask, blobs)?),
                None => None,
            };
            Ok(Paint::Image {
                picture: picture.to_rgba8(),
                at: [coord(payload, "x"), coord(payload, "y")],
                region: payload.get("region").and_then(area),
                mask,
            })
        }
        LayerKind::Mask => {
            let region = payload.get("region").and_then(area);
            let picture = match payload.get("picture") {
                Some(source) => Some(gray(source, blobs)?),
                None => None,
            };
            if region.is_none() && picture.is_none() {
                return Err("a mask layer's payload names a region or a picture".to_owned());
            }
            Ok(Paint::Mask {
                region,
                picture,
                invert: payload.get("invert").and_then(Value::as_bool) == Some(true),
            })
        }
        LayerKind::TransformOp => transform(payload).map(Paint::Transform),
    }
}

/// The transform `payload` names.
fn transform(payload: &Value) -> Result<Transform, String> {
    let op = payload.get("op").and_then(Value::as_str).unwrap_or_default();
    let size = |key| {
        payload
            .get(key)
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| *v > 0)
    };
    match op {
        "flip_horizontal" => Ok(Transform::FlipHorizontal),
        "flip_vertical" => Ok(Transform::FlipVertical),
        "rotate90" => Ok(Transform::Rotate90),
        "rotate180" => Ok(Transform::Rotate180),
        "rotate270" => Ok(Transform::Rotate270),
        "crop" => area(payload)
            .map(Transform::Crop)
            .ok_or_else(|| "a crop names x, y, width and height".to_owned()),
        "resize" => match (size("width"), size("height")) {
            (Some(w), Some(h)) => Ok(Transform::Resize([w, h])),
            _ => Err("a resize names a width and height above 0".to_owned()),
        },
        other => Err(format!(
            "{other:?} is not a transform: use flip_horizontal, flip_vertical, rotate90, rotate180, rotate270, crop or resize"
        )),
    }
}

/// The picture `source` names, decoded; `None` when it names none.
fn picture(source: &Value, blobs: &Blobs<'_>) -> Result<Option<image::DynamicImage>, String> {
    let bytes = match (source.get("blob").and_then(Value::as_str), source.get("base64").and_then(Value::as_str)) {
        (Some(sha), _) => blobs(sha)?.ok_or_else(|| format!("the blob cache has no {sha}"))?,
        (None, Some(text)) => base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .map_err(|error| format!("the picture's base64 doesn't decode: {error}"))?,
        (None, None) => return Ok(None),
    };
    decode(&bytes).map(Some)
}

/// The picture `source` names as lightness: light opaque parts high.
fn gray(source: &Value, blobs: &Blobs<'_>) -> Result<GrayImage, String> {
    let found = picture(source, blobs)?.ok_or("a mask names its picture: {\"blob\": ..}")?;
    let shades = found.to_luma_alpha8();
    Ok(GrayImage::from_fn(shades.width(), shades.height(), |x, y| {
        let [luma, alpha] = shades.get_pixel(x, y).0;
        image::Luma([scale(luma, alpha)])
    }))
}

/// `bytes`, decoded as a picture.
pub fn decode(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    image::load_from_memory(bytes).map_err(|error| format!("not a picture the store reads: {error}"))
}

/// `picture` encoded as `like` was (PNG when `like` is not a picture the
/// store writes): what a commit writes to the file.
pub fn encode(picture: &RgbaImage, like: &[u8]) -> Vec<u8> {
    let format = image::guess_format(like).unwrap_or(image::ImageFormat::Png);
    let whole = image::DynamicImage::ImageRgba8(picture.clone());
    let written = match format {
        image::ImageFormat::Jpeg => image::DynamicImage::ImageRgb8(whole.to_rgb8()),
        _ => whole,
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let wrote = written.write_to(&mut out, format);
    if wrote.is_err() {
        out = std::io::Cursor::new(Vec::new());
        written
            .write_to(&mut out, image::ImageFormat::Png)
            .expect("a picture always encodes as PNG in memory");
    }
    out.into_inner()
}

/// `base` with `paints` applied in order.
pub fn composite(mut base: RgbaImage, paints: &[Paint]) -> RgbaImage {
    for paint in paints {
        match paint {
            Paint::Strokes(ops) => ops.iter().for_each(|op| stroke(&mut base, op)),
            Paint::Image {
                picture,
                at,
                region,
                mask,
            } => lay(&mut base, picture, *at, *region, mask.as_ref()),
            Paint::Mask {
                region,
                picture,
                invert,
            } => keep(&mut base, *region, picture.as_ref(), *invert),
            Paint::Transform(op) => base = transformed(&base, *op),
        }
    }
    base
}

/// `picture` laid over `base` with its top left at `at`, inside `region`
/// and through `mask`.
fn lay(base: &mut RgbaImage, picture: &RgbaImage, at: [i64; 2], region: Option<[i64; 4]>, mask: Option<&GrayImage>) {
    for (x, y, pixel) in picture.enumerate_pixels() {
        let to = [at[0] + i64::from(x), at[1] + i64::from(y)];
        if region.is_some_and(|r| !contains(r, to)) {
            continue;
        }
        let through = mask.map_or(255, |mask| shade(mask, [i64::from(x), i64::from(y)]));
        if let Some(below) = cell(base, to) {
            let mut above = *pixel;
            above.0[3] = scale(above.0[3], through);
            *below = over(above, *below);
        }
    }
}

/// `base` kept inside `region` and where `picture` is light (the rest kept
/// instead, with `invert`).
fn keep(base: &mut RgbaImage, region: Option<[i64; 4]>, picture: Option<&GrayImage>, invert: bool) {
    for (x, y, pixel) in base.enumerate_pixels_mut() {
        let at = [i64::from(x), i64::from(y)];
        let inside = region.is_none_or(|r| contains(r, at));
        let light = picture.map_or(255, |picture| shade(picture, at));
        let kept = if inside { light } else { 0 };
        let kept = if invert { 255 - kept } else { kept };
        pixel.0[3] = scale(pixel.0[3], kept);
    }
}

/// `base` changed by `op`.
fn transformed(base: &RgbaImage, op: Transform) -> RgbaImage {
    match op {
        Transform::FlipHorizontal => imageops::flip_horizontal(base),
        Transform::FlipVertical => imageops::flip_vertical(base),
        Transform::Rotate90 => imageops::rotate90(base),
        Transform::Rotate180 => imageops::rotate180(base),
        Transform::Rotate270 => imageops::rotate270(base),
        Transform::Crop(asked) => match clip(base, asked) {
            Some([x, y, w, h]) => imageops::crop_imm(base, x, y, w, h).to_image(),
            None => base.clone(),
        },
        Transform::Resize([w, h]) => imageops::resize(base, w, h, imageops::FilterType::Nearest),
    }
}

/// Replay the strokes op `op` onto `base`.
fn stroke(base: &mut RgbaImage, op: &Value) {
    let color = named(op, "color").unwrap_or(Rgba([0, 0, 0, 255]));
    let size = op.get("size").and_then(Value::as_u64).unwrap_or(1).clamp(1, 256) as i64;
    let clear = Rgba([0, 0, 0, 0]);
    match op.get("op").and_then(Value::as_str).unwrap_or_default() {
        "set" => points(op).into_iter().for_each(|at| dab(base, at, size, color)),
        "erase" => points(op).into_iter().for_each(|at| dab(base, at, size, clear)),
        "line" => {
            if let (Some(a), Some(b)) = (op.get("from").and_then(pair), op.get("to").and_then(pair)) {
                line(a, b).into_iter().for_each(|at| dab(base, at, size, color));
            }
        }
        "rect" => rect(base, op, color),
        "clear" => {
            let whole = [0, 0, i64::from(base.width()), i64::from(base.height())];
            paint_area(base, area(op).unwrap_or(whole), clear);
        }
        "fill" => {
            if let Some(at) = points(op).first().copied() {
                flood(base, at, color, tolerance(op));
            }
        }
        "replace" => {
            if let (Some(from), Some(to)) = (named(op, "from"), named(op, "to")) {
                let tolerance = tolerance(op);
                base.pixels_mut()
                    .filter(|pixel| near(**pixel, from, tolerance))
                    .for_each(|pixel| *pixel = to);
            }
        }
        _ => {}
    }
}

/// A rectangle: its outline, or filled with `"fill": true`.
fn rect(base: &mut RgbaImage, op: &Value, color: Rgba<u8>) {
    let Some([x, y, w, h]) = area(op).filter(|[_, _, w, h]| *w > 0 && *h > 0) else {
        return;
    };
    if op.get("fill").and_then(Value::as_bool) == Some(true) {
        paint_area(base, [x, y, w, h], color);
        return;
    }
    let (right, bottom) = (x + w - 1, y + h - 1);
    for (a, b) in [
        ([x, y], [right, y]),
        ([right, y], [right, bottom]),
        ([x, bottom], [right, bottom]),
        ([x, y], [x, bottom]),
    ] {
        line(a, b).into_iter().for_each(|at| put(base, at, color));
    }
}

/// Paint a `size`-wide square brush dab centered on `at`.
fn dab(base: &mut RgbaImage, at: [i64; 2], size: i64, color: Rgba<u8>) {
    let half = (size - 1) / 2;
    paint_area(base, [at[0] - half, at[1] - half, size, size], color);
}

/// Paint the canvas part of the area `[x, y, w, h]`.
fn paint_area(base: &mut RgbaImage, asked: [i64; 4], color: Rgba<u8>) {
    if let Some([x, y, w, h]) = clip(base, asked) {
        for row in y..y + h {
            for column in x..x + w {
                base.put_pixel(column, row, color);
            }
        }
    }
}

/// Flood fill from `at` with `color`, spreading into colors within
/// `tolerance` of the one there.
fn flood(base: &mut RgbaImage, at: [i64; 2], color: Rgba<u8>, tolerance: u8) {
    let Some(from) = cell(base, at).map(|pixel| *pixel) else {
        return;
    };
    if from == color {
        return;
    }
    let (width, height) = (base.width(), base.height());
    let mut done = vec![false; width as usize * height as usize];
    let mut stack = vec![[at[0] as u32, at[1] as u32]];
    while let Some([x, y]) = stack.pop() {
        let index = y as usize * width as usize + x as usize;
        if done[index] || !near(*base.get_pixel(x, y), from, tolerance) {
            continue;
        }
        done[index] = true;
        base.put_pixel(x, y, color);
        stack.extend(
            [
                x.checked_sub(1).map(|x| [x, y]),
                y.checked_sub(1).map(|y| [x, y]),
                (x + 1 < width).then_some([x + 1, y]),
                (y + 1 < height).then_some([x, y + 1]),
            ]
            .into_iter()
            .flatten(),
        );
    }
}

/// Set the pixel at `at`, when it is on the canvas.
fn put(base: &mut RgbaImage, at: [i64; 2], color: Rgba<u8>) {
    if let Some(pixel) = cell(base, at) {
        *pixel = color;
    }
}

/// The pixel at `at`, when it is on the canvas.
fn cell(base: &mut RgbaImage, [x, y]: [i64; 2]) -> Option<&mut Rgba<u8>> {
    let x = u32::try_from(x).ok()?;
    let y = u32::try_from(y).ok()?;
    base.get_pixel_mut_checked(x, y)
}

/// The lightness of `picture` at `at`; 0 off its edge.
fn shade(picture: &GrayImage, [x, y]: [i64; 2]) -> u8 {
    let x = u32::try_from(x).unwrap_or(u32::MAX);
    let y = u32::try_from(y).unwrap_or(u32::MAX);
    picture.get_pixel_checked(x, y).map_or(0, |pixel| pixel.0[0])
}

/// The canvas part of the area `[x, y, w, h]`, if any.
fn clip(base: &RgbaImage, [x, y, w, h]: [i64; 4]) -> Option<[u32; 4]> {
    let (right, bottom) = (x.saturating_add(w), y.saturating_add(h));
    let (x, y) = (x.max(0), y.max(0));
    let right = right.min(i64::from(base.width()));
    let bottom = bottom.min(i64::from(base.height()));
    (right > x && bottom > y).then(|| [x, y, right - x, bottom - y].map(|v| v as u32))
}

/// Whether the area `[x, y, w, h]` holds `at`.
fn contains([x, y, w, h]: [i64; 4], [px, py]: [i64; 2]) -> bool {
    px >= x && py >= y && px < x.saturating_add(w) && py < y.saturating_add(h)
}

/// `above` laid over `below` (straight alpha).
fn over(above: Rgba<u8>, below: Rgba<u8>) -> Rgba<u8> {
    let a = f32::from(above.0[3]) / 255.0;
    let b = f32::from(below.0[3]) / 255.0 * (1.0 - a);
    let out = a + b;
    if out <= 0.0 {
        return Rgba([0, 0, 0, 0]);
    }
    let mix = |i: usize| ((f32::from(above.0[i]) * a + f32::from(below.0[i]) * b) / out).round() as u8;
    Rgba([mix(0), mix(1), mix(2), (out * 255.0).round() as u8])
}

/// `value` scaled by `by` out of 255.
fn scale(value: u8, by: u8) -> u8 {
    ((u16::from(value) * u16::from(by) + 127) / 255) as u8
}

/// Whether `a` is within `tolerance` of `b` in every channel.
fn near(a: Rgba<u8>, b: Rgba<u8>, tolerance: u8) -> bool {
    a.0.iter().zip(b.0).all(|(x, y)| x.abs_diff(y) <= tolerance)
}

/// The tolerance an op names, 0 when none.
fn tolerance(op: &Value) -> u8 {
    op.get("tolerance").and_then(Value::as_u64).unwrap_or(0).min(255) as u8
}

/// The color an op names as `key`.
fn named(op: &Value, key: &str) -> Option<Rgba<u8>> {
    op.get(key).and_then(Value::as_str).and_then(parse_hex)
}

/// A `#rrggbb` or `#rrggbbaa` color.
pub fn parse_hex(text: &str) -> Option<Rgba<u8>> {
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
    Some(Rgba([channel(0)?, channel(2)?, channel(4)?, alpha]))
}

/// What `value` names as `key`, floored to a whole pixel; 0 when absent.
fn coord(value: &Value, key: &str) -> i64 {
    value.get(key).and_then(Value::as_f64).map_or(0, |v| v.floor() as i64)
}

/// A point `[x, y]` or `{"x", "y"}`, floored to whole pixels.
fn pair(value: &Value) -> Option<[i64; 2]> {
    let pair = match value.as_array() {
        Some(pair) => [pair.first()?.as_f64()?, pair.get(1)?.as_f64()?],
        None => [value.get("x")?.as_f64()?, value.get("y")?.as_f64()?],
    };
    Some(pair.map(|v| v.floor() as i64))
}

/// The points an op names: its `points` list, or its own `x` and `y`.
fn points(op: &Value) -> Vec<[i64; 2]> {
    match op.get("points").and_then(Value::as_array) {
        Some(list) => list.iter().filter_map(pair).collect(),
        None => pair(op).into_iter().collect(),
    }
}

/// The area `{"x", "y", "width", "height"}` `value` names.
fn area(value: &Value) -> Option<[i64; 4]> {
    let read = |key: &str| value.get(key)?.as_f64().map(|v| v.floor() as i64);
    Some([read("x")?, read("y")?, read("width")?, read("height")?])
}

/// The pixels from `a` to `b`, inclusive (Bresenham).
fn line(a: [i64; 2], b: [i64; 2]) -> Vec<[i64; 2]> {
    let [mut x, mut y] = a;
    let [x1, y1] = b;
    let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs());
    let (sx, sy) = ((x1 - x).signum(), (y1 - y).signum());
    let mut error = dx + dy;
    let mut cells = vec![[x, y]];
    while x != x1 || y != y1 {
        let twice = 2 * error;
        if twice >= dy {
            error += dy;
            x += sx;
        }
        if twice <= dx {
            error += dx;
            y += sy;
        }
        cells.push([x, y]);
    }
    cells
}

#[cfg(test)]
mod tests;
