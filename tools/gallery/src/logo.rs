//! `--logo DIR`: the app icon, rendered from the painter-drawn logo mark
//! (`polywright_ui::icons::paint_logo`), so the icon has one source of truth.
//!
//! Every size in [`SIZES`] is written twice, on a transparent background:
//!
//! - `full-<n>.png`: the tile filling the square, for Windows and Linux;
//! - `mac-<n>.png`: the tile on Apple's icon grid (an 824-unit tile centered
//!   on a 1024-unit canvas), so it sits among the other icons in the Dock.
//!
//! `cargo xtask icons` runs this and turns the PNGs into `PolyWright.icns`,
//! `PolyWright.ico` and the hicolor tree under `packaging/icons/`.

use std::path::Path;

use anyhow::{Context, Result};
use eframe::egui::{self, Color32, Theme};
use egui_kittest::Harness;

/// Every pixel size the icons need: hicolor's sizes, Windows' and the
/// `.iconset`'s, 16 to 1024.
pub const SIZES: [u32; 10] = [16, 22, 24, 32, 48, 64, 128, 256, 512, 1024];

/// How much of the canvas the tile covers on Apple's grid.
const MAC_TILE: f32 = 824.0 / 1024.0;

/// Render every size, both layouts, into `dir`.
pub fn render_all(dir: &Path) -> Result<usize> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut written = 0;
    for size in SIZES {
        for (prefix, coverage) in [("full", 1.0), ("mac", MAC_TILE)] {
            let image = render(size, coverage)?;
            let path = dir.join(format!("{prefix}-{size}.png"));
            image
                .save(&path)
                .with_context(|| format!("writing {}", path.display()))?;
            println!("  {}", path.display());
            written += 1;
        }
    }
    Ok(written)
}

/// The mark on a transparent `size`-pixel square, its tile covering
/// `coverage` of the side, in the light palette (the accent the brand uses).
fn render(size: u32, coverage: f32) -> Result<image::RgbaImage> {
    let side = size as f32;
    let mut harness = Harness::builder()
        .with_size(egui::vec2(side, side))
        .with_pixels_per_point(1.0)
        .with_theme(Theme::Light)
        .with_max_steps(8)
        .with_render_cursor(false)
        .wgpu()
        .with_context_setup(|ctx| {
            polywright_ui::theme::install(ctx, polywright_ui::theme::Appearance::Light);
            // The harness draws a panel behind the ui; clear it, so only the
            // mark is opaque.
            ctx.all_styles_mut(|style| {
                style.visuals.panel_fill = Color32::TRANSPARENT;
                style.visuals.window_fill = Color32::TRANSPARENT;
            });
        })
        .build_ui(move |ui| {
            let canvas = ui.ctx().content_rect();
            let tile = egui::Rect::from_center_size(canvas.center(), canvas.size() * coverage);
            let layer =
                egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("polywright-logo"));
            polywright_ui::icons::paint_logo(&ui.ctx().layer_painter(layer), tile);
        });
    harness.remove_cursor();
    harness.run_steps(4);
    let mut image = harness.render().map_err(anyhow::Error::msg)?;
    unpremultiply(&mut image);
    Ok(image)
}

/// egui blends with premultiplied alpha, so a pixel the mark only partly
/// covers comes back darkened by its own alpha; a PNG stores straight alpha.
fn unpremultiply(image: &mut image::RgbaImage) {
    for pixel in image.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        if a == 0 {
            pixel.0 = [0, 0, 0, 0];
        } else if a < 255 {
            let lift =
                |c: u8| ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
            pixel.0 = [lift(r), lift(g), lift(b), a];
        }
    }
}
