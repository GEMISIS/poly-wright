//! The composer: an inset card holding a field that grows from one to
//! eight lines, the round Send button, and Stop while a turn runs.
//!
//! [`composer_card`] is the card on its own, for any flow that needs
//! somewhere to write; [`composer`] wires it to the open conversation, and
//! puts a way to connect a model in its place when there is none.
//!
//! ```ignore
//! let card = Composer { text: &mut draft, placeholder: "Reply…", focus: false, running, stopping };
//! match composer_card(ui, card) {
//!     Some(ComposerAction::Send(text)) => { /* send it */ }
//!     Some(ComposerAction::Stop) => { /* stop the turn */ }
//!     None => {}
//! }
//! ```

use eframe::egui::{
    self, Align, CornerRadius, Layout, Margin, Rect, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use polywright_core::Command;

use super::super::messages::{self, icon_tile};
use super::super::{Out, UiState};
use super::send;
use crate::icons::Icon;
use crate::model::Model;
use crate::screens::settings::SettingsSection;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{Button, IconButton, Size, TextArea, spinner};

/// What the composer's field says while it is empty.
pub(crate) const COMPOSER_HINT: &str = "Message the Project Agent…";

/// The hint under the composer.
pub(crate) const COMPOSER_KEYS: &str = "Enter to send · Shift+Enter for a new line";

/// What shows in the composer's place when no model is connected.
pub(crate) const CONNECT_TEXT: &str = "Connect a model to talk to the Project Agent.";

/// The button that opens Settings at the model, in the composer's place.
pub(crate) const CONNECT: &str = "Connect";

/// A composer card, before it is shown.
pub(crate) struct Composer<'a> {
    /// What is being written. Sending clears it.
    pub(crate) text: &'a mut String,
    /// What the field says while it is empty.
    pub(crate) placeholder: &'a str,
    /// Take keyboard focus this frame.
    pub(crate) focus: bool,
    /// Whether a turn runs, which offers Stop beside Send.
    pub(crate) running: bool,
    /// Whether Stop was asked for and the turn has not ended.
    pub(crate) stopping: bool,
}

/// What the user did with a composer this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ComposerAction {
    /// Send this text, trimmed. The field is already cleared.
    Send(String),
    /// Stop the running turn.
    Stop,
}

/// Draw a composer card with the key hint under it. Enter or Send sends
/// what it holds, when that is more than white space.
pub(crate) fn composer_card(ui: &mut Ui, composer: Composer<'_>) -> Option<ComposerAction> {
    let p = colors(ui);
    let corner = CornerRadius::same(radius::CARD);
    let mut prepared = egui::Frame::NONE
        .fill(p.inset)
        .corner_radius(corner)
        .inner_margin(Margin {
            left: 14,
            right: space::S8 as i8,
            // The field's text sits high in its row; a little more room above
            // centers a single line in the card.
            top: 10,
            bottom: 6,
        })
        .begin(ui);
    let mut action = None;
    let focused;
    {
        let ui = &mut prepared.content_ui;
        let button = Size::Small.height();
        let buttons = if composer.running {
            2.0 * button + space::S8
        } else {
            button
        };
        let full = ui.available_width();
        let field_width = full - buttons - space::S8;
        let layout = Layout::top_down(Align::Min);
        let field = ui.allocate_ui_with_layout(vec2(field_width, 0.0), layout, |ui| {
            TextArea::new(composer.text, "Message")
                .placeholder(composer.placeholder)
                .rows(1, 8)
                .submit_on_enter()
                .frameless()
                .focus(composer.focus)
                .show(ui)
        });
        if field.inner.submitted {
            action = Some(ComposerAction::Send(String::new()));
        }
        focused = field.inner.response.has_focus();
        // Send and Stop sit at the field's bottom right, however tall it
        // grows.
        let area = field.response.rect;
        let bottom = field.inner.response.rect.bottom() - 2.0;
        let row = Rect::from_min_max(
            pos2(area.right(), bottom - button),
            pos2(area.left() + full, bottom),
        );
        let builder = UiBuilder::new()
            .max_rect(row)
            .layout(Layout::right_to_left(Align::Center));
        ui.scope_builder(builder, |ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            let ready = !composer.text.trim().is_empty();
            let send = IconButton::new(Icon::ArrowUp, "Send")
                .filled()
                .enabled(ready)
                .show(ui);
            if send.clicked() {
                action = Some(ComposerAction::Send(String::new()));
            }
            if composer.running {
                if composer.stopping {
                    spinner(ui, 14.0);
                } else if IconButton::new(Icon::Stop, "Stop")
                    .round()
                    .color(p.text)
                    .show(ui)
                    .clicked()
                {
                    action = Some(ComposerAction::Stop);
                }
            }
        });
    }
    let border = if focused { p.accent } else { p.border };
    prepared.frame.stroke = Stroke::new(1.0, border);
    let outer = prepared.end(ui);
    if focused {
        ui.painter().rect_stroke(
            outer.rect.expand(1.0),
            corner + 1,
            Stroke::new(3.0, p.accent.gamma_multiply(0.18)),
            StrokeKind::Outside,
        );
    }
    ui.add_space(space::S8);
    ui.horizontal(|ui| {
        ui.add_space(space::S4);
        ui.label(Text::Caption.color(COMPOSER_KEYS, p.text_tertiary));
    });
    match action {
        Some(ComposerAction::Send(_)) => {
            let text = composer.text.trim().to_string();
            composer.text.clear();
            (!text.is_empty()).then_some(ComposerAction::Send(text))
        }
        other => other,
    }
}

/// Whether a model is connected, as far as the shell knows: until the
/// first setup report arrives it assumes so, rather than flash a warning.
pub(crate) fn model_connected(model: &Model) -> bool {
    model
        .setup
        .report
        .as_ref()
        .is_none_or(|report| report.credentials.found.is_some())
}

/// The conversation's composer: the last refusal over it, then the card,
/// or the way to connect a model when none is.
pub(crate) fn composer(ui: &mut Ui, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>) {
    let conversation = &model.conversation;
    if let Some(refused) = &conversation.refusal {
        messages::refusal(ui, refused);
        ui.add_space(space::S8);
    }
    if !model_connected(model) {
        connect(ui, ui_state);
        return;
    }
    crate::views::editor::attached(ui, ui_state);
    let focus = std::mem::take(&mut ui_state.focus_composer);
    // Only a running turn of an open conversation can be stopped.
    let stoppable = conversation.turn.as_ref().and(conversation.id.as_ref());
    let placeholder = if conversation.kind.is_creator() {
        "Reply to the Project Creator…"
    } else {
        COMPOSER_HINT
    };
    let card = Composer {
        text: &mut ui_state.composer,
        placeholder,
        focus,
        running: stoppable.is_some(),
        stopping: conversation.stopping,
    };
    match composer_card(ui, card) {
        Some(ComposerAction::Send(text)) => send(model, ui_state, out, text),
        Some(ComposerAction::Stop) => out
            .outbox
            .extend(stoppable.map(|id| Command::StopTurn(id.clone()))),
        None => {}
    }
}

/// In the composer's place without a model: what is missing, and Connect,
/// which opens Settings at the model.
fn connect(ui: &mut Ui, ui_state: &mut UiState) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                icon_tile(ui, Icon::Sparkle, 28.0, Tone::Accent);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = Button::primary(CONNECT).size(Size::Small).show(ui);
                    if button.clicked() {
                        ui_state.open_settings = Some(SettingsSection::Model);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let text = Text::Callout.color(CONNECT_TEXT, p.text);
                        ui.add(egui::Label::new(text).wrap());
                    });
                });
            });
        });
    ui.add_space(space::S8);
}
