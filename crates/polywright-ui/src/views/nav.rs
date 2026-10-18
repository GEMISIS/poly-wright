//! The left panel: the list of views.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use super::ViewId;
use crate::widgets::{self, Feedback};

/// How wide the views list is, in points.
const WIDTH: f32 = 176.0;

/// Show the views list, switching `current` when another view is picked.
pub(crate) fn show(ui: &mut Ui, current: &mut ViewId, feedback: &mut Feedback) {
    let frame =
        egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(10, 8));
    egui::Panel::left("polywright-views")
        .frame(frame)
        .resizable(false)
        .exact_size(WIDTH)
        .show(ui, |ui| {
            ui.label(RichText::new("Views").small().weak());
            ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                for view in ViewId::ALL {
                    if widgets::selectable(ui, feedback, *current == view, view.label()).clicked() {
                        *current = view;
                    }
                }
            });
        });
}
