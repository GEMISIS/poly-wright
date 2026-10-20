//! Mermaid's style properties, of which only `fill` and `stroke` matter:
//! their color picks the nearest [`Tone`], so a styled node keeps a hint of
//! its author's color in the app's own palette, and they are kept as
//! written for a [`crate::Graph`]'s node style.

use crate::Tone;

/// The CSS color names a style may use, with their RGB.
const NAMED: [(&str, [u8; 3]); 20] = [
    ("red", [255, 0, 0]),
    ("crimson", [220, 20, 60]),
    ("orange", [255, 165, 0]),
    ("coral", [255, 127, 80]),
    ("yellow", [255, 255, 0]),
    ("gold", [255, 215, 0]),
    ("green", [0, 128, 0]),
    ("lime", [0, 255, 0]),
    ("teal", [0, 128, 128]),
    ("cyan", [0, 255, 255]),
    ("blue", [0, 0, 255]),
    ("navy", [0, 0, 128]),
    ("lightblue", [173, 216, 230]),
    ("purple", [128, 0, 128]),
    ("violet", [238, 130, 238]),
    ("magenta", [255, 0, 255]),
    ("pink", [255, 192, 203]),
    ("white", [255, 255, 255]),
    ("black", [0, 0, 0]),
    ("gray", [128, 128, 128]),
];

/// A style's `fill` and `stroke` colors, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Paint {
    /// The `fill` color.
    pub(crate) fill: Option<String>,
    /// The `stroke` color.
    pub(crate) stroke: Option<String>,
}

/// The `fill` and `stroke` a style names, trimmed and without
/// `!important`. The last of each wins.
pub(super) fn paint(style: &str) -> Paint {
    let mut paint = Paint::default();
    for property in properties(style) {
        if let Some((key, value)) = property.split_once(':') {
            let value = value.trim().trim_end_matches("!important").trim();
            let slot = match key.trim() {
                "fill" => &mut paint.fill,
                "stroke" => &mut paint.stroke,
                _ => continue,
            };
            if !value.is_empty() {
                *slot = Some(value.to_owned());
            }
        }
    }
    paint
}

/// The tone a style's `stroke` gives, or its `fill` when the stroke gives
/// none. Grays, unknown colors and other properties give none.
pub(super) fn tone(style: &str) -> Option<Tone> {
    let mut fill = None;
    let mut stroke = None;
    for property in properties(style) {
        if let Some((key, value)) = property.split_once(':') {
            match key.trim() {
                "fill" => fill = color(value).and_then(hue),
                "stroke" => stroke = color(value).and_then(hue),
                _ => {}
            }
        }
    }
    stroke.or(fill)
}

/// `style`'s properties: split at commas, except inside parentheses, as in
/// `rgb(1, 2, 3)`.
fn properties(style: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0_i32;
    let mut start = 0;
    for (at, c) in style.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(style.split_at(at).0.split_at(start).1);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(style.split_at(start).1);
    parts
}

/// The RGB of a CSS color: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`,
/// `rgb(…)`, `rgba(…)` or a common name.
fn color(value: &str) -> Option<[u8; 3]> {
    let value = value.trim().trim_end_matches("!important").trim();
    let lower = value.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix('#') {
        return hex_color(hex);
    }
    if let Some(args) = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let channels: Vec<u8> = args
            .split(',')
            .take(3)
            .filter_map(|part| part.trim().parse::<f32>().ok())
            .map(|channel| channel.clamp(0.0, 255.0) as u8)
            .collect();
        return <[u8; 3]>::try_from(channels).ok();
    }
    NAMED
        .iter()
        .find(|(name, _)| *name == lower)
        .map(|&(_, rgb)| rgb)
}

/// The RGB of a hex color's digits, short or long, with or without alpha.
fn hex_color(hex: &str) -> Option<[u8; 3]> {
    let digits: Vec<u8> = hex
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    match digits.len() {
        3 | 4 => Some([digits[0] * 17, digits[1] * 17, digits[2] * 17]),
        6 | 8 => Some([
            digits[0] * 16 + digits[1],
            digits[2] * 16 + digits[3],
            digits[4] * 16 + digits[5],
        ]),
        _ => None,
    }
}

/// The tone nearest `rgb`'s hue, or `None` for a gray, black or white.
fn hue([r, g, b]: [u8; 3]) -> Option<Tone> {
    let [r, g, b] = [r, g, b].map(|c| f32::from(c) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let chroma = max - min;
    let lightness = (max + min) / 2.0;
    let saturation = chroma / (1.0 - (2.0 * lightness - 1.0).abs()).max(f32::EPSILON);
    if chroma < 0.06 || saturation < 0.15 {
        return None;
    }
    let sector = if max == r {
        ((g - b) / chroma).rem_euclid(6.0)
    } else if max == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    };
    let degrees = sector * 60.0;
    Some(match degrees {
        d if d < 15.0 => Tone::Red,
        d if d < 45.0 => Tone::Orange,
        d if d < 70.0 => Tone::Yellow,
        d if d < 170.0 => Tone::Green,
        d if d < 255.0 => Tone::Blue,
        d if d < 335.0 => Tone::Purple,
        _ => Tone::Red,
    })
}

#[cfg(test)]
mod tests;
