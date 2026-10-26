//! How far a piece of work has come: a bar that fills, and a row of dots
//! for the steps of a flow.
//!
//! ```ignore
//! progress_bar(ui, 0.4, "Setting up");
//! progress_dots(ui, 1, 7);
//! ```

use eframe::egui::{self, Ui};

use crate::theme::colors;

/// The progress: a short bar per step, the current one longer, those done
/// in the accent.
pub fn progress_dots(ui: &mut Ui, at: usize, total: usize) {
    let p = colors(ui);
    let (dot, wide, gap) = (6.0, 22.0, 5.0);
    let width = wide + (total - 1) as f32 * (dot + gap);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, dot), egui::Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::accesskit::Role::ProgressIndicator,
            true,
            format!("Step {} of {total}", at + 1),
        )
    });
    let mut x = rect.left();
    for index in 0..total {
        let w = if index == at { wide } else { dot };
        let color = if index <= at {
            p.accent
        } else {
            p.border_strong
        };
        let bar = egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, dot));
        ui.painter().rect_filled(bar, dot / 2.0, color);
        x += w + gap;
    }
}

/// A bar across the available width, filled in the accent to `fraction`
/// (0 to 1). Screen readers hear `label` and the percentage.
pub fn progress_bar(ui: &mut Ui, fraction: f32, label: &str) {
    let p = colors(ui);
    let height = 6.0;
    let fraction = fraction.clamp(0.0, 1.0);
    let size = egui::vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let percent = (fraction * 100.0).round();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::accesskit::Role::ProgressIndicator,
            true,
            format!("{label}: {percent}%"),
        )
    });
    ui.painter()
        .rect_filled(rect, height / 2.0, p.border_strong);
    let mut filled = rect;
    filled.set_width(rect.width() * fraction);
    ui.painter().rect_filled(filled, height / 2.0, p.accent);
}
