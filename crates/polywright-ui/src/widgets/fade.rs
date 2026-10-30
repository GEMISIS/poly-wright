//! The soft edge of a scrolling list: where more lies beyond the top or
//! bottom, the content melts into the background instead of being cut off by
//! a hard line.
//!
//! ```ignore
//! let output = egui::ScrollArea::vertical().show(ui, |ui| list(ui));
//! edge_fade(ui, &output, p.sidebar);
//! ```

use eframe::egui::scroll_area::ScrollAreaOutput;
use eframe::egui::{Color32, Mesh, Rect, Shape, Ui, pos2};

/// How tall the fade is at full strength.
const FADE: f32 = 28.0;

/// Fade the top and bottom of `output`'s viewport into `backdrop`, the
/// color behind the list, wherever the list goes on beyond them. Each edge
/// eases in over its first 28 points of scrolling, so a list at rest
/// at either end has no veil at all.
pub fn edge_fade<R>(ui: &Ui, output: &ScrollAreaOutput<R>, backdrop: Color32) {
    let view = output.inner_rect;
    let (top, bottom) = strengths(
        output.state.clamped_offset().y,
        output.content_size.y,
        view.height(),
    );
    if top > 0.0 {
        let band = Rect::from_min_size(view.min, eframe::egui::vec2(view.width(), FADE));
        veil(
            ui,
            band,
            backdrop.gamma_multiply(top),
            Color32::TRANSPARENT,
            true,
        );
    }
    if bottom > 0.0 {
        let band = Rect::from_min_size(
            pos2(view.left(), view.bottom() - FADE),
            eframe::egui::vec2(view.width(), FADE),
        );
        veil(
            ui,
            band,
            backdrop.gamma_multiply(bottom),
            Color32::TRANSPARENT,
            false,
        );
    }
}

/// How strong the top and bottom fades are, 0 to 1, for a list `content`
/// tall in a `view` tall viewport scrolled `offset` down.
pub(crate) fn strengths(offset: f32, content: f32, view: f32) -> (f32, f32) {
    let beyond_bottom = (content - view - offset).max(0.0);
    (
        (offset / FADE).clamp(0.0, 1.0),
        (beyond_bottom / FADE).clamp(0.0, 1.0),
    )
}

/// Paint `band` as a vertical gradient from `solid` at its outer edge (the
/// top when `solid_on_top`) to `clear` at the other.
fn veil(ui: &Ui, band: Rect, solid: Color32, clear: Color32, solid_on_top: bool) {
    let (upper, lower) = if solid_on_top {
        (solid, clear)
    } else {
        (clear, solid)
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(band.left_top(), upper);
    mesh.colored_vertex(band.right_top(), upper);
    mesh.colored_vertex(band.right_bottom(), lower);
    mesh.colored_vertex(band.left_bottom(), lower);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}
