//! The conversation, as the drawer's Chat tab holds it: setup banners, the
//! message list that sticks to the bottom, the streaming reply and the
//! composer.

use std::time::SystemTime;

use eframe::egui::{self, Align, CornerRadius, Layout, Margin, Stroke, Ui};
use polywright_core::conversation::{Message, MessageContent, Role};
use polywright_core::{Command, ConversationId};

use super::messages::{self, AssumptionChip, QuestionCard, Side};
use super::task_card::{self, TaskCard};
use super::{Out, UiState, Unsent, banners, common};
use crate::icons::Icon;
use crate::model::Model;
use crate::model::conversation::{Conversation, Turn};
use crate::theme::{Text, colors, radius, space};
use crate::widgets::{IconButton, TextArea, disclosure, empty_state, spinner};

/// How many messages the list shows at first, and how many more each
/// "Show earlier messages" adds. Drawing is proportional to what is shown,
/// so a long history never slows a frame.
pub(crate) const HISTORY_PAGE: usize = 100;

/// What the composer's field says while it is empty.
pub(crate) const COMPOSER_HINT: &str = "Ask the Project Agent anything about this project…";

/// The hint under the composer.
pub(crate) const COMPOSER_KEYS: &str = "Enter to send · Shift+Enter for a new line";

/// What the list says before the first message.
pub(crate) const EMPTY_TEXT: &str = "Tell the Project Agent what you want to build or change. \
    It reads your project, asks about anything that matters, and hands bounded work to \
    specialists whose changes wait in Changes for your review.";

/// Draw the conversation.
pub(crate) fn show(
    ui: &mut Ui,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    wall: SystemTime,
) {
    banners::show(ui, &model.setup, ui_state, out);
    egui::Panel::bottom("polywright-composer")
        .frame(egui::Frame::NONE.inner_margin(Margin {
            left: 0,
            right: 0,
            top: space::S8 as i8,
            bottom: 0,
        }))
        .show_separator_line(false)
        .show(ui, |ui| composer(ui, model, ui_state, out));
    egui::ScrollArea::vertical()
        .id_salt("polywright-messages")
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| list(ui, model, ui_state, out, wall));
}

/// The messages, the turn in progress, and what is on its way.
fn list(ui: &mut Ui, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>, wall: SystemTime) {
    let conversation = &model.conversation;
    let Some(id) = conversation.id.as_ref() else {
        not_open(ui, model);
        pending(ui, model, ui_state);
        return;
    };
    let messages = &conversation.messages;
    let shown = (ui_state.history + 1) * HISTORY_PAGE;
    let start = messages.len().saturating_sub(shown);
    if start > 0
        && crate::widgets::Button::ghost("Show earlier messages")
            .size(crate::widgets::Size::Small)
            .show(ui)
            .clicked()
    {
        ui_state.history += 1;
    }
    let quiet = conversation.turn.is_none() && conversation.outgoing.is_empty();
    if messages.is_empty() && quiet && ui_state.unsent.is_empty() {
        ui.add_space(space::S24);
        empty_state(ui, Icon::Sparkle, "Ask the Project Agent", EMPTY_TEXT, None);
    }
    for message in messages.iter().skip(start) {
        ui.add_space(space::S8);
        one(ui, message, id, model, ui_state, out, wall);
    }
    if let Some(turn) = &conversation.turn {
        streaming(ui, turn, conversation.stopping);
    }
    pending(ui, model, ui_state);
    ui.add_space(space::S8);
}

/// What the list says before a conversation is open.
fn not_open(ui: &mut Ui, model: &Model) {
    let p = colors(ui);
    if model.conversation.opening && !model.worker_stopped {
        ui.horizontal(|ui| {
            spinner(ui, 14.0);
            ui.label(Text::Callout.color("Opening the conversation…", p.text_secondary));
        });
    } else {
        ui.label(Text::Callout.color("No conversation is open.", p.text_tertiary));
    }
}

/// Draw one message.
fn one(
    ui: &mut Ui,
    message: &Message,
    id: &ConversationId,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    wall: SystemTime,
) {
    let conversation = &model.conversation;
    match (&message.content, message.role) {
        (MessageContent::Text { text }, Role::User) => {
            messages::bubble(ui, Side::User, &mut |ui| messages::markdown(ui, text));
        }
        (MessageContent::Text { text }, Role::Agent) => {
            messages::bubble(ui, Side::Agent, &mut |ui| messages::markdown(ui, text));
        }
        (MessageContent::Text { text }, Role::System) => messages::system(ui, text),
        (MessageContent::Question(question), _) => {
            let card = QuestionCard {
                conversation,
                id,
                ui_state,
            };
            messages::question(ui, question, card, out);
        }
        (MessageContent::Answer { question, answer }, _) => {
            let text = conversation.answer_text(question, answer);
            messages::bubble(ui, Side::User, &mut |ui| messages::markdown(ui, &text));
        }
        (MessageContent::Assumption { decision, text }, _) => {
            let chip = AssumptionChip {
                conversation,
                id,
                ledger: &model.ledger,
            };
            messages::assumption(ui, decision, text, chip, ui_state, out);
        }
        (
            MessageContent::TaskStarted {
                task,
                specialist,
                title,
            },
            _,
        ) => {
            let card = TaskCard {
                task,
                specialist,
                title,
                tasks: &model.tasks,
                finished: conversation.finished.get(task).copied(),
                wall,
            };
            task_card::show(ui, &card, ui_state, out);
        }
        (
            MessageContent::TaskFinished {
                status, summary, ..
            },
            _,
        ) => {
            let status = super::common::status_text(status);
            messages::bubble(ui, Side::Agent, &mut |ui| {
                ui.label(Text::BodyStrong.rich(format!("Task finished: {status}")));
                messages::markdown(ui, summary);
            });
        }
        (MessageContent::Notice { text }, _) => messages::notice(ui, text, ui_state),
    }
}

/// The turn in progress: the thinking line, the reasoning so far behind a
/// disclosure, and the reply as it streams in.
fn streaming(ui: &mut Ui, turn: &Turn, stopping: bool) {
    let p = colors(ui);
    ui.add_space(space::S8);
    ui.horizontal(|ui| {
        spinner(ui, 14.0);
        let line = messages::thinking_line(&turn.thinking);
        ui.label(Text::Callout.color(line, p.text_secondary));
    });
    if !turn.thinking.is_empty() {
        disclosure(ui, "Show reasoning", |ui| {
            ui.add(egui::Label::new(Text::Callout.color(&turn.thinking, p.text_tertiary)).wrap());
        });
    }
    if !turn.reply.is_empty() {
        messages::bubble(ui, Side::Agent, &mut |ui| {
            messages::markdown(ui, &turn.reply)
        });
    }
    if stopping {
        ui.label(Text::Callout.color("Stopping…", p.text_tertiary));
    }
}

/// Messages the worker has not echoed yet, each saying where it is.
fn pending(ui: &mut Ui, model: &Model, ui_state: &UiState) {
    let conversation = &model.conversation;
    let state = if model.worker_stopped {
        "Not sent: PolyWright's background worker has stopped"
    } else if conversation.turn.is_some() {
        "Queued: sent when the Project Agent is ready"
    } else {
        "Sending…"
    };
    for text in &conversation.outgoing {
        pending_bubble(ui, text, state);
    }
    for unsent in &ui_state.unsent {
        pending_bubble(ui, &unsent.text, "Waiting for the conversation to open");
    }
}

fn pending_bubble(ui: &mut Ui, text: &str, state: &str) {
    let p = colors(ui);
    ui.add_space(space::S8);
    messages::bubble(ui, Side::User, &mut |ui| {
        messages::markdown(ui, text);
        ui.label(Text::Caption.color(state, p.text_tertiary));
    });
}

/// The composer: a card holding the message field, Send, and Stop while a
/// turn runs. It is never disabled: what is written while the Project
/// Agent works is queued.
fn composer(ui: &mut Ui, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>) {
    let p = colors(ui);
    if let Some(refusal) = &model.conversation.refusal {
        common::refusal(ui, refusal);
        ui.add_space(space::S4);
    }
    let focus = std::mem::take(&mut ui_state.focus_composer);
    let card = egui::Frame::NONE
        .fill(p.inset)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::same(space::S12 as i8));
    let mut send = false;
    let inner = card.show(ui, |ui| {
        let field = TextArea::new(&mut ui_state.composer, "Message")
            .placeholder(COMPOSER_HINT)
            .rows(1, 8)
            .submit_on_enter()
            .frameless()
            .focus(focus)
            .show(ui);
        send |= field.submitted;
        ui.horizontal(|ui| {
            ui.label(Text::Caption.color(COMPOSER_KEYS, p.text_tertiary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready = !ui_state.composer.trim().is_empty();
                send |= IconButton::new(Icon::ArrowUp, "Send")
                    .filled()
                    .enabled(ready)
                    .show(ui)
                    .clicked();
                let conversation = &model.conversation;
                if let (Some(_), Some(id)) = (&conversation.turn, &conversation.id) {
                    if conversation.stopping {
                        ui.label(Text::Caption.color("Stopping…", p.text_tertiary));
                    } else if IconButton::new(Icon::Stop, "Stop").show(ui).clicked() {
                        out.outbox.push(Command::StopTurn(id.clone()));
                    }
                }
            });
        });
        field.response.has_focus()
    });
    if inner.inner {
        ui.painter().rect_stroke(
            inner.response.rect,
            CornerRadius::same(radius::CARD),
            Stroke::new(1.0, p.accent),
            egui::StrokeKind::Inside,
        );
    }
    if send {
        submit(model, ui_state, out);
    }
}

/// Send what the composer holds, or keep it until a conversation opens.
fn submit(model: &Model, ui_state: &mut UiState, out: &mut Out<'_>) {
    let text = ui_state.composer.trim().to_string();
    if text.is_empty() {
        return;
    }
    ui_state.composer.clear();
    match &model.conversation.id {
        Some(id) => out.outbox.push(Command::SendMessage {
            conversation: id.clone(),
            text,
            panel: None,
        }),
        None => ui_state.unsent.push(Unsent { text, panel: None }),
    }
}

/// Put the messages the worker refused back into the composer, ahead of
/// anything written since, so they can be sent again.
pub(crate) fn return_refused(conversation: &mut Conversation, ui_state: &mut UiState) {
    let mut texts = std::mem::take(&mut conversation.returned);
    if texts.is_empty() {
        return;
    }
    if !ui_state.composer.trim().is_empty() {
        texts.push(std::mem::take(&mut ui_state.composer));
    }
    ui_state.composer = texts.join("\n\n");
}

/// The messages written before a conversation opened, as commands for the
/// one that is open now.
pub(crate) fn flush_unsent(model: &Model, ui_state: &mut UiState, outbox: &mut Vec<Command>) {
    if let Some(id) = &model.conversation.id {
        for unsent in ui_state.unsent.drain(..) {
            outbox.push(Command::SendMessage {
                conversation: id.clone(),
                text: unsent.text,
                panel: unsent.panel,
            });
        }
    }
}
