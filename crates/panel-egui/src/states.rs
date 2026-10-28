//! What every view shows when there is nothing to show: an empty state
//! with a hint, a pending state, a slice of the wrong shape, and a
//! component's error, inline with its message and suggestion.

use egui::{Margin, Stroke, Ui};
use panel_spec::PanelError;
use panel_spec::slice::ModelSlice;

use crate::controls;
use crate::theme::Theme;

/// What a pending slice says.
pub const PENDING: &str = "Working on it...";

/// What a heavy transform says before anyone asked for it: nothing runs
/// until Refresh is pressed.
pub const NOT_COMPUTED: &str = "Not computed yet";

/// The line under [`NOT_COMPUTED`].
pub const NOT_COMPUTED_HINT: &str = "This takes a while to work out. Press Refresh to start it.";

/// The label of the button that starts a pending heavy transform.
pub const REFRESH: &str = "Refresh";

/// The hint for a selection-fed binding with nothing selected:
/// "Select a brand asset" for a selection of kind `brand_asset`.
pub fn select_hint(name: &str, kind: Option<&str>) -> String {
    let what = kind.unwrap_or(name).replace(['_', '-', '.'], " ");
    format!("Select a {}", what.trim().to_lowercase())
}

/// A quiet, centered line of text for an empty view.
pub fn empty(ui: &mut Ui, theme: &Theme, hint: &str) {
    ui.add_space(theme.gap);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(hint).color(theme.text_tertiary));
    });
    ui.add_space(theme.gap);
}

/// The pending state: a spinner and a line.
pub fn pending(ui: &mut Ui, theme: &Theme) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(egui::RichText::new(PENDING).color(theme.text_secondary));
    });
}

/// A heavy transform nobody has started: a calm title and hint, and the
/// Refresh button that starts it; `true` on a press. No spinner: nothing
/// runs yet.
pub fn not_computed(ui: &mut Ui, theme: &Theme) -> bool {
    let mut pressed = false;
    ui.add_space(theme.gap);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(NOT_COMPUTED).color(theme.text_secondary));
        ui.label(
            egui::RichText::new(NOT_COMPUTED_HINT)
                .size(theme.caption_size)
                .color(theme.text_tertiary),
        );
        ui.add_space(theme.gap / 2.0);
        pressed = refresh(ui);
    });
    ui.add_space(theme.gap);
    pressed
}

/// The Refresh button under a pending heavy transform; `true` on a press.
pub fn refresh(ui: &mut Ui) -> bool {
    controls::button(ui, REFRESH, controls::ButtonStyle::Secondary, true).clicked()
}

/// What a view that doesn't take this slice says.
pub fn unsupported(ui: &mut Ui, theme: &Theme, view: &str, slice: &ModelSlice) {
    let what = match slice {
        ModelSlice::Empty { .. } => "nothing",
        ModelSlice::Pending => "a pending result",
        ModelSlice::Item { .. } => "one item",
        ModelSlice::Asset { .. } => "one item's file",
        ModelSlice::Collection { .. } => "a list of items",
        ModelSlice::Field { .. } => "one field",
        ModelSlice::Log { .. } => "log entries",
        ModelSlice::Value { .. } => "a value",
    };
    ui.label(egui::RichText::new(format!("{view} cannot show {what}")).color(theme.text_tertiary));
}

/// Draw the empty or pending slice's state, returning `true` when it did
/// (so a view returns early). The hint of an empty slice wins over the
/// default.
pub fn stateful(ui: &mut Ui, theme: &Theme, slice: &ModelSlice, fallback: &str) -> bool {
    match slice {
        ModelSlice::Empty { hint } => {
            let hint = if hint.is_empty() { fallback } else { hint };
            empty(ui, theme, hint);
            true
        }
        ModelSlice::Pending => {
            pending(ui, theme);
            true
        }
        _ => false,
    }
}

/// A component's error, inline: its code and message, what it expected and
/// got, and the suggestions.
pub fn error(ui: &mut Ui, theme: &Theme, error: &PanelError) {
    egui::Frame::NONE
        .fill(theme.error.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, theme.error))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(format!("{}: {}", error.code, error.message))
                    .color(theme.error),
            );
            let detail = [
                error
                    .expected
                    .as_ref()
                    .map(|expected| format!("Expected {expected}")),
                error.actual.as_ref().map(|actual| format!("Got {actual}")),
            ];
            for line in detail.into_iter().flatten() {
                ui.label(egui::RichText::new(line).color(theme.text_secondary));
            }
            if !error.suggestions.is_empty() {
                ui.label(
                    egui::RichText::new(format!("Try: {}", error.suggestions.join(", ")))
                        .color(theme.text_secondary),
                );
            }
        });
}

#[cfg(test)]
mod tests;
