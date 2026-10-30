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

/// How wide `text` is on one line in `font`, uncut.
pub fn natural(ui: &Ui, text: &str, font: FontId) -> f32 {
    line(ui, text, font, f32::INFINITY).0.size().x
}
