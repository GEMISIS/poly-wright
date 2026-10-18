//! The left panel: the list of views, built-in then generated.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use super::ViewId;
use crate::model::workspace::Workspace;
use crate::widgets::{self, Feedback};

/// How wide the views list is, in points.
const WIDTH: f32 = 176.0;

/// What the Views list shows for a generated view: its title, marked when it
/// is only proposed.
pub(crate) fn generated_label(title: &str, accepted: bool) -> String {
    if accepted {
        title.to_string()
    } else {
        format!("{title} (Proposed)")
    }
}

/// Show the views list, switching `current` when another view is picked.
pub(crate) fn show(
    ui: &mut Ui,
    current: &mut ViewId,
    workspace: &Workspace,
    feedback: &mut Feedback,
) {
    let frame =
        egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(10, 8));
    egui::Panel::left("polywright-views")
        .frame(frame)
        .resizable(false)
        .exact_size(WIDTH)
        .show(ui, |ui| {
            ui.label(RichText::new("Views").small().weak());
            ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                for view in ViewId::BUILT_IN {
                    let selected = *current == view;
                    if widgets::selectable(ui, feedback, selected, view.label()).clicked() {
                        *current = view;
                    }
                }
                if !workspace.views.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Generated").small().weak());
                }
                for view in &workspace.views {
                    let id = ViewId::Generated(view.spec.id.clone());
                    let label = generated_label(&view.spec.title, view.spec.accepted);
                    if widgets::selectable(ui, feedback, *current == id, &label).clicked() {
                        *current = id;
                    }
                }
            });
        });
}
