//! The Conversation: banners, the message list that sticks to the bottom,
//! the streaming reply and the composer.

use std::time::SystemTime;

use eframe::egui::{self, Align, Layout, RichText, Ui};
use polywright_core::conversation::{Message, MessageContent, Role};
use polywright_core::{Command, ConversationId};

use super::messages::{self, AssumptionChip, QuestionCard, Side};
use super::task_card::{self, TaskCard};
use super::{Out, UiState, banners, common};
use crate::model::Model;
use crate::model::conversation::{Conversation, Turn};
use crate::widgets;

/// How many messages the list shows at first, and how many more each
/// "Show earlier messages" adds. Drawing is proportional to what is shown,
/// so a long history never slows a frame.
pub(crate) const HISTORY_PAGE: usize = 100;

/// What the composer's field says while it is empty.
pub(crate) const COMPOSER_HINT: &str =
    "Write to the Project Agent. Enter sends; Shift+Enter starts a new line.";

/// What the list says before the first message.
pub(crate) const EMPTY_TEXT: &str = "Tell the Project Agent what you want to build or change. \
    It reads your project, asks about anything that matters, and hands bounded work to \
    specialists whose changes wait in Changes for your review.";

/// Draw the Conversation.
pub(crate) fn show(
    ui: &mut Ui,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    wall: SystemTime,
) {
    banners::show(ui, &model.setup, ui_state, out);
    header(ui, model, out);
    egui::Panel::bottom("polywright-composer")
        .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 8)))
        .show(ui, |ui| composer(ui, model, ui_state, out));
    egui::ScrollArea::vertical()
        .id_salt("polywright-messages")
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| list(ui, model, ui_state, out, wall));
}

/// Who the user is talking to, and a way to start over.
fn header(ui: &mut Ui, model: &Model, out: &mut Out<'_>) {
    let conversation = &model.conversation;
    ui.horizontal(|ui| {
        let title = if conversation.creator {
            "Project Creator"
        } else {
            "Project Agent"
        };
        ui.heading(title);
        let can_restart = conversation.id.is_some() && !conversation.creator;
        if can_restart {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, out.feedback, "New conversation").clicked() {
                    out.outbox.push(Command::NewConversation);
                }
            });
        }
    });
    ui.add_space(4.0);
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
    if start > 0 && widgets::button(ui, out.feedback, "Show earlier messages").clicked() {
        ui_state.history += 1;
    }
    let quiet = conversation.turn.is_none() && conversation.outgoing.is_empty();
    if messages.is_empty() && quiet && ui_state.unsent.is_empty() {
        ui.label(RichText::new(EMPTY_TEXT).weak());
    }
    for message in messages.iter().skip(start) {
        ui.add_space(4.0);
        one(ui, message, id, model, ui_state, out, wall);
    }
    if let Some(turn) = &conversation.turn {
        streaming(ui, turn, conversation.stopping, out);
    }
    pending(ui, model, ui_state);
}

/// What the list says before a conversation is open.
fn not_open(ui: &mut Ui, model: &Model) {
    if model.conversation.opening && !model.worker_stopped {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Opening the conversation...");
        });
    } else {
        ui.label(RichText::new("No conversation is open.").weak());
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
            messages::bubble(ui, Side::User, &mut |ui| {
                ui.label(&text);
            });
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
                ui.label(RichText::new(format!("Task finished: {status}")).strong());
                messages::markdown(ui, summary);
            });
        }
        (MessageContent::Notice { text }, _) => messages::notice(ui, text, ui_state, out),
    }
}

/// The turn in progress: the thinking line, the reasoning so far, and the
/// reply as it streams in.
fn streaming(ui: &mut Ui, turn: &Turn, stopping: bool, out: &mut Out<'_>) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spinner();
        let line = messages::thinking_line(&turn.thinking);
        ui.label(RichText::new(line).italics().weak());
    });
    if !turn.thinking.is_empty() {
        widgets::collapsing(ui, out.feedback, "Reasoning", &mut |ui| {
            ui.label(RichText::new(&turn.thinking).italics().weak());
        });
    }
    if !turn.reply.is_empty() {
        messages::bubble(ui, Side::Agent, &mut |ui| {
            messages::markdown(ui, &turn.reply)
        });
    }
    if stopping {
        ui.label(RichText::new("Stopping...").weak());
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
        "Sending..."
    };
    for text in &conversation.outgoing {
        pending_bubble(ui, text, state);
    }
    for text in &ui_state.unsent {
        pending_bubble(ui, text, "Waiting for the conversation to open");
    }
}

fn pending_bubble(ui: &mut Ui, text: &str, state: &str) {
    ui.add_space(4.0);
    messages::bubble(ui, Side::User, &mut |ui| {
        messages::markdown(ui, text);
        ui.label(RichText::new(state).small().weak());
    });
}

/// The message field, Send, and Stop while a turn runs. It is never
/// disabled: what is written while the Project Agent works is queued.
fn composer(ui: &mut Ui, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>) {
    if let Some(refusal) = &model.conversation.refusal {
        common::refusal(ui, refusal);
    }
    let (_, entered) =
        widgets::submit_area(ui, &mut ui_state.composer, "Message", COMPOSER_HINT, 3);
    let mut send = entered;
    ui.horizontal(|ui| {
        send |= widgets::button(ui, out.feedback, "Send").clicked();
        let conversation = &model.conversation;
        if let (Some(_), Some(id)) = (&conversation.turn, &conversation.id) {
            if conversation.stopping {
                ui.label(RichText::new("Stopping...").weak());
            } else if widgets::button(ui, out.feedback, "Stop").clicked() {
                out.outbox.push(Command::StopTurn(id.clone()));
            }
        }
    });
    if entered {
        out.feedback.push(polywright_audio::Cue::Click);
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
        None => ui_state.unsent.push(text),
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
        for text in ui_state.unsent.drain(..) {
            outbox.push(Command::SendMessage {
                conversation: id.clone(),
                text,
                panel: None,
            });
        }
    }
}
