//! Draws the `vision` tasks' synthetic screenshots, each with three seeded
//! layout defects (the tasks' answer keys name them):
//!
//! ```text
//! cargo run --manifest-path tools/bakeoff/Cargo.toml --example vision_fixtures
//! ```
//!
//! Text is drawn as grey bars; the PNGs land in `fixtures/vision/`.

use image::{Rgb, RgbImage};

/// The page background.
const PAGE: Rgb<u8> = Rgb([246, 247, 249]);
/// A card or field's fill.
const WHITE: Rgb<u8> = Rgb([255, 255, 255]);
/// Borders.
const BORDER: Rgb<u8> = Rgb([200, 204, 212]);
/// A "text" bar.
const TEXT: Rgb<u8> = Rgb([90, 96, 110]);
/// The header bar and primary button.
const ACCENT: Rgb<u8> = Rgb([37, 99, 235]);
/// A secondary button.
const GREY: Rgb<u8> = Rgb([225, 228, 234]);

/// Fill the rectangle at (`x`, `y`) of `w` × `h` with `color`, clipped to
/// the image.
fn fill(img: &mut RgbImage, x: i32, y: i32, w: i32, h: i32, color: Rgb<u8>) {
    for py in y.max(0)..(y + h).min(img.height() as i32) {
        for px in x.max(0)..(x + w).min(img.width() as i32) {
            img.put_pixel(px as u32, py as u32, color);
        }
    }
}

/// A bordered box.
fn boxed(img: &mut RgbImage, x: i32, y: i32, w: i32, h: i32, color: Rgb<u8>) {
    fill(img, x, y, w, h, BORDER);
    fill(img, x + 1, y + 1, w - 2, h - 2, color);
}

/// A settings form: row 2's field is indented (misaligned), Save overlaps
/// row 3's field, and Cancel is cut off by the right edge.
fn form() -> RgbImage {
    let mut img = RgbImage::from_pixel(800, 500, PAGE);
    fill(&mut img, 0, 0, 800, 56, ACCENT);
    fill(&mut img, 24, 20, 160, 16, WHITE);
    for (row, indent) in [(0, 0), (1, 22), (2, 0)] {
        let y = 100 + row * 90;
        fill(&mut img, 40, y, 120, 12, TEXT);
        boxed(&mut img, 40 + indent, y + 24, 520, 40, WHITE);
        fill(&mut img, 52 + indent, y + 38, 180, 10, Rgb([170, 175, 186]));
    }
    // Save rides up over row 3's field.
    fill(&mut img, 440, 328, 140, 44, ACCENT);
    fill(&mut img, 480, 345, 60, 10, WHITE);
    // Cancel runs off the right edge.
    boxed(&mut img, 720, 440, 140, 44, GREY);
    fill(&mut img, 750, 457, 60, 10, TEXT);
    img
}

/// A card grid: the middle card of row 2 sits lower than its row, the gap
/// before column 3 is much wider than before column 2, and a text line runs
/// out of its card.
fn cards() -> RgbImage {
    let mut img = RgbImage::from_pixel(800, 500, PAGE);
    fill(&mut img, 32, 24, 220, 20, TEXT);
    let xs = [32, 284, 590];
    for (row, top) in [(0, 72), (1, 270)] {
        for (col, &x) in xs.iter().enumerate() {
            let y = if row == 1 && col == 1 { top + 34 } else { top };
            boxed(&mut img, x, y, 200, 180, WHITE);
            fill(&mut img, x + 16, y + 16, 168, 80, Rgb([214, 226, 250]));
            fill(&mut img, x + 16, y + 112, 120, 12, TEXT);
            let line = if row == 0 && col == 0 { 270 } else { 150 };
            fill(&mut img, x + 16, y + 136, line, 10, Rgb([150, 156, 168]));
        }
    }
    img
}

fn main() -> Result<(), image::ImageError> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/vision");
    std::fs::create_dir_all(&dir)?;
    form().save(dir.join("form.png"))?;
    cards().save(dir.join("cards.png"))?;
    println!("wrote {}", dir.display());
    Ok(())
}
