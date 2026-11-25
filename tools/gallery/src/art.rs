//! Pictures and sounds drawn in code for the panels' scenes: a shoreline
//! photo, a logo, an app icon, a slime's frames, map tiles, a video's
//! frames and a sound's loudness. Deterministic, so the gallery's images
//! only change when the app does.

use image::{Rgba, RgbaImage};

/// How long the scenes' sounds run.
pub const SOUND_MS: u64 = 4_200;

/// `image` as PNG bytes.
pub fn png(image: &RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("a PNG");
    out.into_inner()
}

/// A mix of `a` and `b`, `t` of the way to `b`.
fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let one = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [one(a[0], b[0]), one(a[1], b[1]), one(a[2], b[2])]
}

fn rgb(c: [u8; 3]) -> Rgba<u8> {
    Rgba([c[0], c[1], c[2], 255])
}

/// A shoreline at dusk: sky, sun, sea with a glint, sand.
pub fn shoreline(w: u32, h: u32) -> RgbaImage {
    let horizon = h as f32 * 0.55;
    let shore = h as f32 * 0.78;
    let sun = (w as f32 * 0.68, horizon - h as f32 * 0.12, h as f32 * 0.09);
    RgbaImage::from_fn(w, h, |x, y| {
        let (fx, fy) = (x as f32, y as f32);
        let wave = (fx / 23.0).sin() * 2.5 + (fx / 7.0).cos();
        let c = if fy < horizon {
            let t = fy / horizon;
            let mut c = mix([58, 74, 140], [250, 170, 120], t);
            let d = ((fx - sun.0).powi(2) + (fy - sun.1).powi(2)).sqrt();
            if d < sun.2 {
                c = [255, 226, 160];
            } else if d < sun.2 * 2.2 {
                c = mix([255, 210, 150], c, (d - sun.2) / (sun.2 * 1.2));
            }
            c
        } else if fy < shore + wave {
            let t = (fy - horizon) / (shore - horizon);
            let mut c = mix([40, 90, 140], [30, 140, 160], t);
            if (fx - sun.0).abs() < 14.0 * (1.0 - t) + 2.0 && (fy as u32 / 3).is_multiple_of(2) {
                c = mix(c, [255, 220, 170], 0.6);
            }
            c
        } else {
            let t = (fy - shore) / (h as f32 - shore);
            mix([236, 214, 170], [205, 178, 130], t)
        };
        rgb(c)
    })
}

/// A round mark on clear: a ring with a star cut through it.
pub fn logo(side: u32) -> RgbaImage {
    let c = side as f32 / 2.0;
    RgbaImage::from_fn(side, side, |x, y| {
        let (dx, dy) = (x as f32 - c, y as f32 - c);
        let r = (dx * dx + dy * dy).sqrt() / c;
        let angle = dy.atan2(dx);
        let star = 0.42 + 0.16 * (angle * 5.0).cos();
        if r < star {
            Rgba([255, 196, 66, 255])
        } else if (0.72..0.9).contains(&r) {
            Rgba([92, 108, 255, 255])
        } else {
            Rgba([0, 0, 0, 0])
        }
    })
}

/// Frame `at` of a slime's bounce, 32 x 32 pixel art.
pub fn slime(at: u32) -> RgbaImage {
    let squash = [0.0, 0.12, 0.22, 0.1][at as usize % 4];
    let rise = [0.0, 2.0, 5.0, 2.0][at as usize % 4];
    RgbaImage::from_fn(32, 32, |x, y| {
        let w = 12.0 * (1.0 + squash);
        let h = 10.0 * (1.0 - squash);
        let (cx, base) = (16.0, 28.0 - rise);
        let (dx, dy) = (x as f32 + 0.5 - cx, base - (y as f32 + 0.5));
        let shadow = ((x as f32 - cx) / 11.0).powi(2) + ((y as f32 - 29.5) / 1.5).powi(2) < 1.0;
        if dy >= 0.0 && (dx / w).powi(2) + (dy / (2.0 * h)).powi(2) < 1.0 {
            let eye = (y as f32 - (base - h * 1.1)).abs() < 1.6 && (dx.abs() - 4.0).abs() < 1.2;
            if eye {
                Rgba([30, 40, 50, 255])
            } else if dy > h * 1.4 && dx < -2.0 {
                Rgba([190, 255, 190, 255])
            } else {
                rgb(mix([90, 210, 110], [40, 150, 80], dy / (2.0 * h)))
            }
        } else if shadow && rise > 0.0 {
            Rgba([0, 0, 0, 70])
        } else {
            Rgba([0, 0, 0, 0])
        }
    })
}

/// `frames` frames of `frame` side by side in one row: a sprite sheet of
/// one state.
pub fn sheet(frames: u32, frame: fn(u32) -> RgbaImage) -> RgbaImage {
    let first = frame(0);
    let (w, h) = (first.width(), first.height());
    let mut sheet = RgbaImage::new(w * frames, h);
    for at in 0..frames {
        let one = frame(at);
        for (x, y, pixel) in one.enumerate_pixels() {
            sheet.put_pixel(at * w + x, y, *pixel);
        }
    }
    sheet
}

/// The tiles `names`, side by side in one row of 16 px cells: a tile
/// sheet exactly its spec's grid.
pub fn tile_sheet(names: &[&str]) -> RgbaImage {
    let mut sheet = RgbaImage::new(16 * names.len() as u32, 16);
    for (at, name) in names.iter().enumerate() {
        image::imageops::replace(&mut sheet, &tile(name), 16 * at as i64, 0);
    }
    sheet
}

/// A 16 x 16 map tile: grass, water, sand or stone.
pub fn tile(which: &str) -> RgbaImage {
    RgbaImage::from_fn(16, 16, |x, y| {
        let noise = ((x * 7 + y * 13) ^ (x * y)) % 5;
        let c = match which {
            "grass" => {
                if noise == 0 {
                    [70, 150, 60]
                } else {
                    [96, 176, 76]
                }
            }
            "water" => {
                if (y + x / 4) % 6 == 0 {
                    [140, 200, 240]
                } else {
                    [56, 130, 200]
                }
            }
            "sand" => {
                if noise == 1 {
                    [214, 190, 130]
                } else {
                    [232, 210, 150]
                }
            }
            _ => {
                if x % 8 == 0 || y % 8 == 0 {
                    [96, 96, 108]
                } else {
                    [140, 140, 152]
                }
            }
        };
        rgb(c)
    })
}

/// The video's frame `at_ms` in: a title card whose light moves.
pub fn video_frame(at_ms: u64) -> RgbaImage {
    let (w, h) = (320, 180);
    let shift = (at_ms % 4_000) as f32 / 4_000.0;
    RgbaImage::from_fn(w, h, |x, y| {
        let t = (x as f32 / w as f32 + shift).fract();
        let c = mix(
            [20, 24, 48],
            [120, 60, 160],
            t * (1.0 - y as f32 / h as f32),
        );
        rgb(c)
    })
}

/// A document's page `page` (from 0): white paper, a heading and lines
/// of grey text, fewer on each page after.
pub fn page(page: u64) -> RgbaImage {
    let (w, h) = (612, 792);
    let lines = 24_u32.saturating_sub(page as u32 * 6);
    RgbaImage::from_fn(w, h, |x, y| {
        let margin = (72..w - 72).contains(&x);
        let heading = (84..108).contains(&y) && x < 360;
        let row = y.saturating_sub(150) / 22;
        let text = y >= 150 && (y - 150) % 22 < 8 && row < lines && x < w - 72 - (row * 37) % 180;
        match margin && (heading || text) {
            true => rgb([70, 72, 82]),
            false => rgb([252, 252, 250]),
        }
    })
}

/// A sound's loudness, 96 spans, shaped by `key` so each sound differs.
pub fn peaks(key: &str) -> Vec<f32> {
    let seed = key
        .bytes()
        .fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    (0..96)
        .map(|i| {
            let x = i as f32 / 96.0;
            let envelope = (x * std::f32::consts::PI).sin().powf(0.6);
            let wobble = ((i as f32 * 0.9 + seed as f32 % 10.0).sin() * 0.5 + 0.5) * 0.6 + 0.4;
            (envelope * wobble).clamp(0.05, 1.0)
        })
        .collect()
}

/// A few bytes that read as a WAV file's header, for a sound's part.
pub fn wav() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&36u32.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&8_000u32.to_le_bytes());
    out.extend_from_slice(&16_000u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}
