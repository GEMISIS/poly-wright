//! A read-only view of source code: every line, numbered in a gutter, in
//! mono on the inset surface, scrolling both ways inside a fixed height, so
//! a long script can be read whole without the card growing past the
//! window.

use eframe::egui::{self, Margin, Stroke, Ui};

use crate::theme::{Text, colors, radius, space};

/// How tall the view is at most before it scrolls.
pub(crate) const MAX_HEIGHT: f32 = 280.0;

/// How tall a line of code is.
const LINE: f32 = 17.0;

/// The gutter's numbers for `source`: one per line, right-aligned to the
/// widest.
pub(crate) fn gutter(source: &str) -> String {
    let count = source.lines().count().max(1);
    let width = count.to_string().len();
    (1..=count)
        .map(|number| format!("{number:>width$}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Show `source` with line numbers; `name` keeps its scroll position apart
/// from any other view's.
pub(crate) fn code_view(ui: &mut Ui, source: &str, name: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(0, space::S8 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let lines = source.lines().count().max(1) as f32;
            let height = (lines * LINE).min(MAX_HEIGHT);
            egui::ScrollArea::both()
                .id_salt(("polywright-code", name))
                .max_height(MAX_HEIGHT)
                .min_scrolled_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S12;
                        ui.add_space(space::S12);
                        let numbers = Text::MonoSmall
                            .color(gutter(source), p.text_tertiary)
                            .line_height(Some(LINE));
                        ui.add(egui::Label::new(numbers).extend().selectable(false));
                        let code = Text::MonoSmall
                            .color(source, p.text)
                            .line_height(Some(LINE));
                        ui.add(egui::Label::new(code).extend().selectable(true));
                        ui.add_space(space::S12);
                    });
                });
        });
}
