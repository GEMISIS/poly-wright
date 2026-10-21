//! What `raster` edits: a picture of one or more equal frames side by side
//! (an animation strip), and the edits its tools and ops make. Edits that
//! name cells off the picture leave those cells alone.

use egui::{Color32, ColorImage};

use super::view::{line, line_between, span};

/// The largest side a picture may have, in pixels.
pub const MAX_SIDE: usize = 1024;

/// A picture of `frames` frames, each `width` by `height` pixels.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Sheet {
    /// One frame's width in pixels.
    pub width: usize,
    /// Its height in pixels.
    pub height: usize,
    /// Each frame's pixels, row by row.
    pub frames: Vec<Vec<Color32>>,
}

impl Sheet {
    /// A transparent picture of `frames` frames of `size`.
    pub fn blank([width, height]: [usize; 2], frames: usize) -> Self {
        Self {
            width,
            height,
            frames: vec![vec![Color32::TRANSPARENT; width * height]; frames.max(1)],
        }
    }

    /// `image` read as a strip of `frames` equal frames side by side, or as
    /// one frame when its width doesn't divide.
    pub fn from_strip(image: &ColorImage, frames: usize) -> Self {
        let [total, height] = image.size;
        let frames = match frames > 0 && total % frames == 0 {
            true => frames,
            false => 1,
        };
        let width = total / frames;
        let frames = (0..frames)
            .map(|frame| {
                (0..height)
                    .flat_map(|y| {
                        let start = y * total + frame * width;
                        image.pixels[start..start + width].iter().copied()
                    })
                    .collect()
            })
            .collect();
        Self {
            width,
            height,
            frames,
        }
    }

    /// The whole strip, every frame side by side, as an image.
    pub fn strip(&self) -> ColorImage {
        let total = self.width * self.frames.len();
        let mut pixels = Vec::with_capacity(total * self.height);
        for y in 0..self.height {
            for frame in &self.frames {
                pixels.extend_from_slice(&frame[y * self.width..(y + 1) * self.width]);
            }
        }
        ColorImage::new([total, self.height], pixels)
    }

    /// The strip as straight-alpha RGBA bytes, for encoding.
    pub fn rgba(&self) -> Vec<u8> {
        self.strip()
            .pixels
            .iter()
            .flat_map(|pixel| pixel.to_srgba_unmultiplied())
            .collect()
    }

    /// The pixel of `frame` at `at`.
    pub fn get(&self, frame: usize, [x, y]: [usize; 2]) -> Color32 {
        self.frames[frame][y * self.width + x]
    }

    /// Set the pixel of `frame` at `at`.
    pub fn set(&mut self, frame: usize, [x, y]: [usize; 2], color: Color32) {
        self.frames[frame][y * self.width + x] = color;
    }

    /// Draw a line from `a` to `b` in `frame`.
    pub fn line(&mut self, frame: usize, a: [usize; 2], b: [usize; 2], color: Color32) {
        for at in line(a, b) {
            self.set(frame, at, color);
        }
    }

    /// The outline of the rectangle with corners `a` and `b`.
    pub fn outline(a: [usize; 2], b: [usize; 2]) -> Vec<[usize; 2]> {
        let [x, y, w, h] = span(a, b);
        let (right, bottom) = (x + w - 1, y + h - 1);
        let mut cells = line([x, y], [right, y]);
        cells.extend(line([right, y], [right, bottom]));
        cells.extend(line([x, bottom], [right, bottom]));
        cells.extend(line([x, y], [x, bottom]));
        cells
    }

    /// The cell `at` names, when it is on the picture.
    pub fn inside(&self, [x, y]: [i64; 2]) -> Option<[usize; 2]> {
        let fits = |v: i64, n: usize| usize::try_from(v).ok().filter(|v| *v < n);
        Some([fits(x, self.width)?, fits(y, self.height)?])
    }

    /// Set the pixel of `frame` at `at`, when it is on the picture.
    pub fn put(&mut self, frame: usize, at: [i64; 2], color: Color32) {
        if let Some(at) = self.inside(at) {
            self.set(frame, at, color);
        }
    }

    /// Draw a line from `a` to `b` in `frame`, either end maybe off it.
    pub fn line_any(&mut self, frame: usize, a: [i64; 2], b: [i64; 2], color: Color32) {
        for at in line_between(a, b) {
            self.put(frame, at, color);
        }
    }

    /// The part of the area `[x, y, w, h]` on the picture, if any.
    pub fn clip(&self, [x, y, w, h]: [i64; 4]) -> Option<[usize; 4]> {
        let (right, bottom) = (x.saturating_add(w), y.saturating_add(h));
        let (x, y) = (x.max(0), y.max(0));
        let right = right.min(self.width as i64);
        let bottom = bottom.min(self.height as i64);
        (right > x && bottom > y)
            .then(|| [x, y, right - x, bottom - y].map(|v| usize::try_from(v).unwrap_or_default()))
    }

    /// Paint the area `[x, y, w, h]` of `frame` with `color`.
    pub fn paint(&mut self, frame: usize, [x, y, w, h]: [usize; 4], color: Color32) {
        for row in y..y + h {
            for column in x..x + w {
                self.set(frame, [column, row], color);
            }
        }
    }

    /// The pixels of the area `[x, y, w, h]` of `frame`, row by row.
    pub fn region(&self, frame: usize, [x, y, w, h]: [usize; 4]) -> Vec<Color32> {
        (y..y + h)
            .flat_map(|row| (x..x + w).map(move |column| [column, row]))
            .map(|at| self.get(frame, at))
            .collect()
    }

    /// Put `pixels`, rows `width` long, with their top left at `at` in
    /// `frame`.
    pub fn stamp(&mut self, frame: usize, at: [i64; 2], width: usize, pixels: &[Color32]) {
        for (index, color) in pixels.iter().enumerate() {
            let (dx, dy) = ((index % width.max(1)) as i64, (index / width.max(1)) as i64);
            self.put(frame, [at[0] + dx, at[1] + dy], *color);
        }
    }

    /// Fill the area of `frame` connected to `at` whose colors are within
    /// `tolerance` of its color with `color`.
    pub fn fill(&mut self, frame: usize, at: [usize; 2], color: Color32, tolerance: u8) {
        let from = self.get(frame, at);
        if from == color {
            return;
        }
        let mut done = vec![false; self.width * self.height];
        let mut stack = vec![at];
        while let Some([x, y]) = stack.pop() {
            let cell = y * self.width + x;
            if done[cell] || !near(self.get(frame, [x, y]), from, tolerance) {
                continue;
            }
            done[cell] = true;
            self.set(frame, [x, y], color);
            if x > 0 {
                stack.push([x - 1, y]);
            }
            if y > 0 {
                stack.push([x, y - 1]);
            }
            if x + 1 < self.width {
                stack.push([x + 1, y]);
            }
            if y + 1 < self.height {
                stack.push([x, y + 1]);
            }
        }
    }

    /// Replace every pixel of `frame` within `tolerance` of `from` with
    /// `to`.
    pub fn replace(&mut self, frame: usize, from: Color32, to: Color32, tolerance: u8) {
        for pixel in &mut self.frames[frame] {
            if near(*pixel, from, tolerance) {
                *pixel = to;
            }
        }
    }

    /// Add a copy of frame `at` after it; the new frame's index.
    pub fn add_frame(&mut self, at: usize) -> usize {
        let copy = self.frames[at].clone();
        self.frames.insert(at + 1, copy);
        at + 1
    }

    /// Remove frame `at`, unless it is the only one; the frame to show.
    pub fn remove_frame(&mut self, at: usize) -> usize {
        if self.frames.len() > 1 {
            self.frames.remove(at);
        }
        at.min(self.frames.len() - 1)
    }
}

/// Whether `a` and `b` differ by at most `tolerance` in every channel.
pub fn near(a: Color32, b: Color32, tolerance: u8) -> bool {
    let (a, b) = (a.to_srgba_unmultiplied(), b.to_srgba_unmultiplied());
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
}

/// A color as `#rrggbb`, or `#rrggbbaa` when not opaque.
pub fn hex(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    match a {
        255 => format!("#{r:02x}{g:02x}{b:02x}"),
        _ => format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
    }
}

/// The color `#rrggbb` or `#rrggbbaa` names.
pub fn parse_hex(text: &str) -> Option<Color32> {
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
    Some(Color32::from_rgba_unmultiplied(
        channel(0)?,
        channel(2)?,
        channel(4)?,
        alpha,
    ))
}
