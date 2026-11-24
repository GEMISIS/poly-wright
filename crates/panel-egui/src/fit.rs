//! Text that has to stay on one line: whitespace folded, the end cut with
//! an ellipsis where the room runs out.

use std::sync::Arc;

use egui::{FontId, Galley, TextWrapMode, Ui, WidgetText};

/// `text` on one line: every run of whitespace as a single space.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` laid out on one line in `font`, at most `width` wide, its end cut
/// when it is wider. Returns the line and whether it was cut.
pub fn line(ui: &Ui, text: &str, font: FontId, width: f32) -> (Arc<Galley>, bool) {
    let width = width.max(0.0);
    let galley =
        WidgetText::from(one_line(text)).into_galley(ui, Some(TextWrapMode::Truncate), width, font);
    let cut = galley.elided || galley.size().x > width + 0.5;
    (galley, cut)
}

/// `text` laid out in `font` on at most `rows` lines no wider than `width`,
/// its end cut when it needs more. Returns the lines and whether they were
/// cut. A caption that doesn't fit one line reads whole on two (a frame's
/// "Coastal lighthouse, approach and sheltered doorway", a tile's
/// `ground_inner_bottom_right`).
pub fn lines(ui: &Ui, text: &str, font: FontId, width: f32, rows: usize) -> (Arc<Galley>, bool) {
    let mut job = egui::text::LayoutJob::simple(
        one_line(text),
        font,
        egui::Color32::PLACEHOLDER,
        width.max(0.0),
    );
    job.wrap.max_rows = rows.max(1);
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let cut = galley.elided;
    (galley, cut)
}

/// How wide `text` is on one line in `font`, uncut.
pub fn natural(ui: &Ui, text: &str, font: FontId) -> f32 {
    line(ui, text, font, f32::INFINITY).0.size().x
}
