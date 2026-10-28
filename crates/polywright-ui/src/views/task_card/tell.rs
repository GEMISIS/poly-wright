//! Telling a running task something, such as "use port 3000 instead":
//! "Tell this task…" in its card's ⋯ menu and in its details, and the
//! messages it was sent, with what became of each.
//!
//! It is offered only while the task runs and its current step does not
//! refuse messages; not knowing whether it takes them is not a no.

use eframe::egui::{self, Align, Key, Layout, Ui};
use polywright_core::task::TaskRecord;
use polywright_core::{Command, MessageDelivery, TaskId};

use crate::icons::Icon;
use crate::model::tasks::{MessageState, SentMessage, Tasks};
use crate::theme::{Text, Tone, colors, space};
use crate::views::{Out, UiState};
use crate::widgets::{Button, IconButton, Size, menu_item, more_menu, text_field};

/// The menu item that opens the field on a task's card.
pub(crate) const TELL: &str = "Tell this task…";

/// What the field is called, and its section in a task's details.
pub(crate) const TELL_FIELD: &str = "Tell this task";

/// What the field shows while it is empty.
pub(crate) const TELL_HINT: &str = "Such as: use port 3000 instead";

/// What sends it.
pub(crate) const SEND: &str = "Send";

/// What closes the field on a task's card.
pub(crate) const CLOSE_TELL: &str = "Close Tell this task";

/// The section of a task's details listing what it was told.
pub(crate) const MESSAGES: &str = "Messages";

/// What screen readers call the ⋯ menu of the task `title`'s card.
pub(crate) fn actions_name(title: &str) -> String {
    format!("Actions for {title}")
}

/// What screen readers call the Send of the task `title`.
pub(crate) fn send_name(title: &str) -> String {
    format!("{SEND} to {title}")
}

/// Whether `record` can be told something now: it is still going, and its
/// current step has not said it takes no messages.
pub(crate) fn can_tell(record: &TaskRecord, tasks: &Tasks) -> bool {
    !record.status.is_terminal() && tasks.takes(&record.id)
}

/// A running task's card's ⋯ menu: "Tell this task…", which opens the field
/// on the card.
pub(crate) fn menu(ui: &mut Ui, record: &TaskRecord, ui_state: &mut UiState) {
    more_menu(ui, &actions_name(&record.title), |ui| {
        if menu_item(ui, Some(Icon::Chat), TELL, false).clicked() {
            ui_state.chat.telling = Some(record.id.clone());
        }
    });
}

/// How wide the room must be for the field and its buttons to share a line.
const STACK_BELOW: f32 = 420.0;

/// The field to tell `record` something, with Send, which Enter presses
/// too, and on a card (`closable`) a way to close it. Sends
/// [`Command::MessageTask`] with the words, trimmed, and returns whether it
/// did.
pub(crate) fn field(
    ui: &mut Ui,
    record: &TaskRecord,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    closable: bool,
) -> bool {
    let task = &record.id;
    let mut draft = ui_state.chat.tell.remove(task).unwrap_or_default();
    let mut send = false;
    let ready = !draft.trim().is_empty();
    let name = send_name(&record.title);
    let mut buttons = |ui: &mut Ui| {
        if closable
            && IconButton::new(Icon::Close, CLOSE_TELL)
                .size(Size::Small)
                .show(ui)
                .clicked()
        {
            ui_state.chat.telling = None;
        }
        Button::primary(SEND)
            .size(Size::Small)
            .enabled(ready)
            .name(name.clone())
            .show(ui)
            .clicked()
    };
    let mut typed = |ui: &mut Ui| {
        let typed = text_field(ui, &mut draft, TELL_FIELD, TELL_HINT);
        typed.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter))
    };
    let entered;
    if ui.available_width() < STACK_BELOW {
        // Too narrow for the field and its buttons side by side, which
        // would squeeze the words: the field gets the whole line and the
        // buttons the one under it.
        entered = typed(ui);
        ui.add_space(space::S8);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            send = buttons(ui);
        });
    } else {
        let mut said = false;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                send = buttons(ui);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    said = typed(ui);
                });
            });
        });
        entered = said;
    }
    send |= entered && ready;
    if send {
        out.outbox.push(Command::MessageTask {
            task: task.clone(),
            text: draft.trim().to_string(),
        });
        draft.clear();
    }
    if !draft.is_empty() {
        ui_state.chat.tell.insert(task.clone(), draft);
    }
    send
}

/// What became of a message, in a few words.
pub(crate) fn state_words(state: MessageState) -> &'static str {
    match state {
        MessageState::Sending => "Sending…",
        MessageState::Done(delivery) => delivery.words(),
        MessageState::NotSent => "Not sent",
    }
}

/// One message as a line: "Told it: “…” · Delivered", quiet unless it did
/// not get there.
pub(crate) fn line_text(message: &SentMessage) -> String {
    format!(
        "Told it: “{}” · {}",
        message.text,
        state_words(message.state)
    )
}

/// The messages sent to `task`: on its card (`latest`) the last one, cut
/// to a line; in its details every one, whole.
pub(crate) fn sent(ui: &mut Ui, task: &TaskId, tasks: &Tasks, latest: bool) {
    let Some(list) = tasks.messages.get(task) else {
        return;
    };
    let p = colors(ui);
    let skip = if latest {
        list.len().saturating_sub(1)
    } else {
        0
    };
    for message in list.iter().skip(skip) {
        let color = match message.state {
            MessageState::Sending | MessageState::Done(MessageDelivery::Delivered) => {
                p.text_tertiary
            }
            _ => p.tone(Tone::Warning),
        };
        let label =
            egui::Label::new(Text::Caption.color(line_text(message), color)).selectable(true);
        ui.add(if latest {
            label.truncate()
        } else {
            label.wrap()
        });
    }
}
