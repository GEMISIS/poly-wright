//! "New panel": what the panel is for, asked in a small dialog over the
//! workspace.
//!
//! The user's words go to the panel builder ([`PanelCommand::Build`]),
//! which arranges the panel from the project's kinds: its task shows in
//! the chat, and the panel is shown when it is made. Cancelling sends
//! nothing.

use eframe::egui::{self, Align, Align2, Id, Layout, Margin, Stroke, Ui, vec2};
use polywright_core::Command;
use polywright_core::worker::PanelCommand;

use super::Ctx;
use crate::theme::{Text, colors, radius, space};
use crate::widgets::field::TextArea;
use crate::widgets::{Button, Size, dialog_close};

/// The dialog's title.
pub(crate) const NEW_PANEL: &str = "New panel";
/// What it says under that title.
pub(crate) const NEW_PANEL_ABOUT: &str = "Say what you want to do in it. PolyWright arranges the \
    panel from what your project keeps and shows it to you; how it is going shows in the chat.";
/// What the field says while it is empty, and what it is called.
pub(crate) const NEW_PANEL_HINT: &str = "A place to…";
/// The button that has the panel made.
pub(crate) const CREATE: &str = "Create";
/// The way out of asking.
pub(crate) const CANCEL: &str = "Cancel";
/// The dialog's close button.
pub(crate) const CLOSE: &str = "Close new panel";

/// How wide the dialog is.
const ASK_WIDTH: f32 = 520.0;
/// How far below the window's top the dialog sits.
const TOP: f32 = 96.0;

/// What the dialog remembers between frames.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NewPanelUi {
    /// What a new panel is for, as typed so far, while the dialog asks:
    /// `None` when it is not asking.
    pub(crate) asking: Option<String>,
}

impl NewPanelUi {
    /// Ask what a new panel is for ("New panel").
    pub(crate) fn ask(&mut self) {
        self.asking.get_or_insert_with(String::new);
    }
}

/// The dialog's frame.
fn frame(ui: &Ui) -> egui::Frame {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.overlay)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().window_shadow)
        .inner_margin(Margin::same(space::S24 as i8))
}

/// Draw the dialog while it asks what a new panel is for.
pub(crate) fn show(ui: &Ui, ctx: &mut Ctx<'_>) {
    let Some(mut words) = ctx.ui_state.new_panel.asking.take() else {
        return;
    };
    let p = colors(ui);
    let (mut create, mut cancel) = (false, false);
    let id = Id::unique("polywright-new-panel");
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, TOP));
    let response = egui::Modal::new(id)
        .area(area)
        .frame(frame(ui))
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            ui.set_width(ASK_WIDTH - 2.0 * space::S24);
            ui.add_space(space::S20);
            ui.label(Text::Headline.color(NEW_PANEL, p.text));
            ui.add_space(space::S4);
            ui.add(egui::Label::new(Text::Callout.color(NEW_PANEL_ABOUT, p.text_secondary)).wrap());
            ui.add_space(space::S12);
            let field = TextArea::new(&mut words, NEW_PANEL)
                .placeholder(NEW_PANEL_HINT)
                .rows(3, 8)
                .submit_on_enter()
                .show(ui);
            create |= field.submitted;
            ui.add_space(space::S20);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready = !words.trim().is_empty();
                create |= Button::primary(CREATE).enabled(ready).show(ui).clicked();
                cancel |= Button::ghost(CANCEL).size(Size::Small).show(ui).clicked();
            });
            let dialog = ui.min_rect().expand(space::S24);
            cancel |= dialog_close(ui, dialog, CLOSE).clicked();
        });
    cancel |= response.should_close();
    let asked = words.trim().to_owned();
    if create && !asked.is_empty() {
        ctx.outbox.push(Command::Panel(PanelCommand::Build {
            request: asked,
            panel: None,
        }));
    } else if !cancel {
        ctx.ui_state.new_panel.asking = Some(words);
    }
}
