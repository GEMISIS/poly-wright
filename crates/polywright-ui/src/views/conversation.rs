//! The conversation, as the drawer's Chat tab and the Project Creator's
//! interview hold it: the message list that sticks to the bottom, the
//! streaming turn, and the composer.
//!
//! Before the first message the list shows the empty chat
//! ([`empty`]): the setup notice when something is missing, the project
//! at a glance, what the Project Agent can help with, and starter prompts.
//! The composer ([`composer`]) is its own piece, so a flow that only needs
//! somewhere to write can use [`composer::composer_card`].

pub(crate) mod composer;
pub(crate) mod empty;
pub(crate) mod panel_card;
pub(crate) mod start;

use std::collections::BTreeMap;
use std::time::SystemTime;

use eframe::egui::{self, Color32, Margin, Stroke, Ui};
use polywright_core::conversation::{Message, MessageContent, Role};
use polywright_core::{Command, ConversationId, QuestionId, TaskId, TaskStatus};

use super::messages::{self, AssumptionChip, QuestionCard, UserMeta};
use super::task_card::{self, TaskCard};
use super::{Out, Page, UiState, Unsent, agents, banners};
use crate::icons::{self, Icon};
use crate::model::Model;
use crate::model::conversation::{Conversation, Turn};
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{Button, Size, disclosure, edge_fade, spinner};

/// How many messages the list shows at first, and how many more each
/// "Show earlier messages" adds. Drawing is proportional to what is shown,
/// so a long history never slows a frame.
pub(crate) const HISTORY_PAGE: usize = 100;

/// What a message says while the worker has it and has not echoed it.
pub(crate) const SENDING: &str = "Sending…";

/// What a message written during a turn says until the turn ends.
pub(crate) const QUEUED: &str = "Queued — sends when the Project Agent is ready";

/// What a message says when the worker has stopped.
pub(crate) const NOT_SENT: &str = "Not sent: PolyWright's background worker has stopped";

/// What Help > Report a Bug with the Project Agent… starts the composer
/// with, for the user to finish.
pub(crate) const REPORT_BUG_PROMPT: &str = "I'd like to report a bug in PolyWright: ";

/// What a message written before the conversation opened says.
pub(crate) const WAITING_TO_OPEN: &str = "Waiting for the conversation to open";

/// What the conversation and the drawer's Tasks tab keep between frames.
#[derive(Debug, Default)]
pub(crate) struct ChatUi {
    /// The option chosen on each open question, until Answer sends it.
    pub(crate) choices: BTreeMap<QuestionId, usize>,
    /// Whether a running turn's reasoning shows open, as the drawer's menu
    /// sets, rather than behind its disclosure.
    pub(crate) show_reasoning: bool,
    /// The rooms this frame's cards left for the panels they show, until
    /// the project window draws the panels into them ([`panel_card`]).
    pub(crate) previews: Vec<panel_card::Preview>,
    /// The task the Tasks tab shows in detail, if one.
    pub(crate) task: Option<TaskId>,
    /// The running task whose Stop waits for its confirmation, if one.
    pub(crate) confirm_stop: Option<TaskId>,
    /// The running task whose card shows "Tell this task…", if one.
    pub(crate) telling: Option<TaskId>,
    /// What the user is writing to tell each task, until it is sent.
    pub(crate) tell: BTreeMap<TaskId, String>,
    /// What the Agents tree in a task's details keeps: the rows open, the
    /// reads asked for, the Stop waiting for its confirmation.
    pub(crate) agents: crate::screens::project::drawer::agents::TreeUi,
}

/// Draw the conversation: the list, and the composer under it. `backdrop` is
/// the color behind it, which the list fades into at its edges.
pub(crate) fn show(
    ui: &mut Ui,
    backdrop: Color32,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    wall: SystemTime,
) {
    egui::Panel::bottom("polywright-composer")
        .frame(egui::Frame::NONE.inner_margin(Margin {
            left: 0,
            right: 0,
            top: space::S12 as i8,
            bottom: 0,
        }))
        .show_separator_line(false)
        .show(ui, |ui| composer::composer(ui, model, ui_state, out));
    super::attachments::viewer(ui, model, &mut ui_state.attachments, out);
    if is_empty(model, ui_state) {
        // The empty chat reads from the top; only a conversation sticks to
        // its latest message.
        let output = egui::ScrollArea::vertical()
            .id_salt("polywright-empty-chat")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(space::S8);
                empty::show(ui, model, ui_state, out);
            });
        edge_fade(ui, &output, backdrop);
        return;
    }
    let output = egui::ScrollArea::vertical()
        .id_salt("polywright-messages")
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| list(ui, model, ui_state, out, wall));
    edge_fade(ui, &output, backdrop);
}

/// Whether the open conversation has nothing in it yet: no messages, no
/// turn, and nothing on its way.
fn is_empty(model: &Model, ui_state: &UiState) -> bool {
    let conversation = &model.conversation;
    conversation.id.is_some()
        && conversation.messages.is_empty()
        && conversation.turn.is_none()
        && conversation.outgoing.is_empty()
        && ui_state.unsent.is_empty()
        && !agents::any_cards(&model.agents)
}

/// The messages, the turn in progress, and what is on its way.
fn list(ui: &mut Ui, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>, wall: SystemTime) {
    let conversation = &model.conversation;
    let Some(id) = conversation.id.as_ref() else {
        ui.add_space(space::S8);
        banners::show(ui, &model.setup, ui_state);
        not_open(ui, model);
        pending(ui, model, ui_state);
        return;
    };
    ui.add_space(space::S4);
    let messages = &conversation.messages;
    let shown = (ui_state.history + 1) * HISTORY_PAGE;
    let start = messages.len().saturating_sub(shown);
    if start > 0 {
        ui.vertical_centered(|ui| {
            let earlier = Button::ghost("Show earlier messages").size(Size::Small);
            if earlier.show(ui).clicked() {
                ui_state.history += 1;
            }
        });
    }
    let name = messages::agent_name(conversation.kind);
    let mut after_agent = false;
    let mut first = true;
    for (index, message) in messages.iter().enumerate().skip(start) {
        // The agents' cards that arrived before this message, and before
        // the history shown for the first one.
        let at = if index == start {
            0..=start
        } else {
            index..=index
        };
        let mut flow = agents::Flow {
            first: &mut first,
            after_agent: &mut after_agent,
        };
        agents::cards(ui, model, ui_state, out, at, &mut flow);
        if folded_answer(message, conversation) {
            continue;
        }
        let agent_text = is_agent_text(message);
        if !first {
            ui.add_space(gap(after_agent, agent_text));
        }
        first = false;
        let shown = Shown {
            message,
            id,
            name,
            labelled: !(after_agent && agent_text),
            wall,
        };
        one(ui, &shown, model, ui_state, out);
        after_agent = agent_text;
    }
    let mut flow = agents::Flow {
        first: &mut first,
        after_agent: &mut after_agent,
    };
    agents::cards(
        ui,
        model,
        ui_state,
        out,
        messages.len()..=usize::MAX,
        &mut flow,
    );
    if let Some(turn) = &conversation.turn {
        ui.add_space(gap(after_agent, true));
        let stream = Stream {
            turn,
            name,
            labelled: !after_agent,
            stopping: conversation.stopping,
            open: ui_state.chat.show_reasoning,
        };
        streaming(ui, &stream);
    }
    pending(ui, model, ui_state);
    // Jobs asked for here wait last, where the user is reading.
    super::job_approval::cards(ui, model, out);
    // A project still blank can be planned whole: offered after what was
    // said, never in its way.
    start::plan_offer(ui, model, ui_state, out);
    // What is worth adding follows the conversation too, where the
    // Project Agent's own suggestions arrive.
    if model.conversation.kind == polywright_core::conversation::ConversationKind::ProjectAgent {
        start::suggested(ui, model, ui_state, out);
    }
    ui.add_space(space::S8);
}

/// The space before a message: replies in a row sit closer together.
fn gap(after_agent: bool, agent_text: bool) -> f32 {
    if after_agent && agent_text {
        space::S12
    } else {
        space::S20
    }
}

/// Whether `message` is the agent writing.
fn is_agent_text(message: &Message) -> bool {
    message.role == Role::Agent && matches!(message.content, MessageContent::Text { .. })
}

/// Whether `message` is an answer its question's card already shows.
fn folded_answer(message: &Message, conversation: &Conversation) -> bool {
    match &message.content {
        MessageContent::Answer { question, .. } => conversation.questions.contains_key(question),
        _ => false,
    }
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

/// One message, where it is shown.
struct Shown<'a> {
    message: &'a Message,
    id: &'a ConversationId,
    /// The agent's name.
    name: &'a str,
    /// Whether an agent's reply carries its name: not when it follows
    /// another reply.
    labelled: bool,
    wall: SystemTime,
}

/// The title of the panel `panel` was asked from, or its id once the panel
/// is gone.
fn panel_title<'a>(model: &'a Model, panel: Option<&'a str>) -> Option<&'a str> {
    let panel = panel?;
    Some(
        model
            .workspace
            .get(panel)
            .map_or(panel, |view| view.spec.title.as_str()),
    )
}

/// Draw one message.
fn one(ui: &mut Ui, shown: &Shown<'_>, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>) {
    let conversation = &model.conversation;
    let message = shown.message;
    match (&message.content, message.role) {
        (MessageContent::Text { text }, Role::User) => {
            let meta = UserMeta {
                panel: panel_title(model, message.panel.as_deref()),
                file: message.file.as_deref(),
                state: None,
            };
            if !text.is_empty() || message.attachments.is_empty() {
                messages::user_message(ui, text, meta);
            }
            let attachments = &message.attachments;
            super::attachments::in_message(ui, model, &mut ui_state.attachments, out, attachments);
        }
        (MessageContent::Text { text }, Role::Agent) if shown.labelled => {
            messages::agent_message(ui, shown.name, &mut |ui| messages::markdown(ui, text));
        }
        (MessageContent::Text { text }, Role::Agent) => messages::markdown(ui, text),
        (MessageContent::Text { text }, Role::System) => messages::system(ui, text),
        (MessageContent::Question(question), _) => {
            // The Project Creator's plan reads as a plan, not as a wall of
            // question text.
            let review = crate::screens::creator::proposal::Review {
                conversation,
                id: shown.id,
                change: &mut ui_state.plan_change,
                outbox: &mut *out.outbox,
                parts: model.plan.as_ref(),
                left_out: &mut ui_state.plan_left_out,
            };
            if crate::screens::creator::proposal::in_chat(ui, question, review) {
                return;
            }
            let card = QuestionCard {
                conversation,
                id: shown.id,
                ui_state,
            };
            messages::question(ui, question, card, out);
        }
        (MessageContent::Answer { question, answer }, _) => {
            let text = conversation.answer_text(question, answer);
            messages::user_message(ui, &text, UserMeta::default());
        }
        (MessageContent::Assumption { decision, text }, _) => {
            let chip = AssumptionChip {
                conversation,
                id: shown.id,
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
                wall: shown.wall,
            };
            task_card::show(ui, &card, ui_state, out);
        }
        (
            MessageContent::TaskFinished {
                task,
                status,
                summary,
                details,
            },
            _,
        ) => {
            let title = model
                .tasks
                .get(task)
                .map_or("A task", |record| record.title.as_str());
            messages::agent_message(ui, shown.name, &mut |ui| {
                finished(ui, title, status, (summary, details.as_deref()));
            });
        }
        (MessageContent::Notice { text, tone }, _) => messages::notice(ui, text, *tone, ui_state),
        (MessageContent::PanelMade(made), _) => {
            // Only the last card of a panel draws it: the ones before say
            // it changed since.
            let of_panel = |other: &&Message| matches!(&other.content, MessageContent::PanelMade(again) if again.panel == made.panel);
            let last = conversation.messages.iter().rev().find(of_panel);
            let card = panel_card::PanelCard {
                made,
                latest: last.is_some_and(|last| last.id == message.id),
            };
            panel_card::show(ui, &card, model, ui_state);
        }
    }
}

/// A task's result, posted when it ends: how it ended and what the
/// specialist says it did, an answer in JSON behind Details.
fn finished(
    ui: &mut Ui,
    title: &str,
    status: &TaskStatus,
    (summary, details): (&str, Option<&str>),
) {
    let p = colors(ui);
    let (_, tone) = task_card::status_word(status);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let icon = match tone {
            Tone::Success => Icon::Check,
            Tone::Danger => Icon::Close,
            _ => Icon::Dot,
        };
        icons::show(ui, icon, 14.0, p.tone_dot(tone));
        ui.label(Text::BodyStrong.color(finished_line(status, title), p.text));
    });
    if !summary.trim().is_empty() || details.is_some() {
        ui.add_space(space::S4);
        messages::summary(ui, summary, details);
    }
}

/// What a finished task's line says, such as `Done: Add a footer`.
pub(crate) fn finished_line(status: &TaskStatus, title: &str) -> String {
    format!("{}: {title}", task_card::status_word(status).0)
}

/// The turn in progress, as the list shows it.
struct Stream<'a> {
    turn: &'a Turn,
    /// The agent's name.
    name: &'a str,
    /// Whether it carries the name: not right after another reply.
    labelled: bool,
    /// Whether Stop was asked for.
    stopping: bool,
    /// Whether the reasoning shows open.
    open: bool,
}

/// The turn in progress: the agent's name, the thinking line, its
/// reasoning so far behind a disclosure (or open, if the user asked), and
/// the reply as it streams in.
fn streaming(ui: &mut Ui, stream: &Stream<'_>) {
    let (turn, open) = (stream.turn, stream.open);
    if stream.labelled {
        messages::agent_label(ui, stream.name);
        ui.add_space(space::S8);
    }
    let line = if stream.stopping {
        "Stopping…".to_string()
    } else {
        messages::thinking_line(&turn.thinking)
    };
    messages::thinking(ui, &line);
    if !turn.thinking.is_empty() {
        ui.add_space(space::S4);
        if open {
            reasoning(ui, &turn.thinking);
        } else {
            disclosure(ui, "Show reasoning", |ui| reasoning(ui, &turn.thinking));
        }
    }
    if !turn.reply.is_empty() {
        ui.add_space(space::S8);
        messages::markdown(ui, &turn.reply);
    }
}

/// The reasoning so far: quiet text beside a hairline.
fn reasoning(ui: &mut Ui, text: &str) {
    let p = colors(ui);
    let inner = egui::Frame::NONE
        .inner_margin(Margin {
            left: space::S12 as i8,
            right: 0,
            top: space::S2 as i8,
            bottom: space::S2 as i8,
        })
        .show(ui, |ui| {
            ui.add(egui::Label::new(Text::Callout.color(text, p.text_tertiary)).wrap());
        });
    let rect = inner.response.rect;
    ui.painter().vline(
        rect.left() + 1.0,
        rect.y_range(),
        Stroke::new(2.0, p.hairline),
    );
}

/// Messages the worker has not echoed yet, each saying where it is.
fn pending(ui: &mut Ui, model: &Model, ui_state: &UiState) {
    let conversation = &model.conversation;
    let state = if model.worker_stopped {
        NOT_SENT
    } else if conversation.turn.is_some() {
        QUEUED
    } else {
        SENDING
    };
    for text in &conversation.outgoing {
        ui.add_space(space::S20);
        messages::user_message(
            ui,
            text,
            UserMeta {
                state: Some(state),
                ..UserMeta::default()
            },
        );
    }
    for unsent in &ui_state.unsent {
        ui.add_space(space::S20);
        let meta = UserMeta {
            panel: panel_title(model, unsent.panel.as_deref()),
            file: unsent.file.as_ref(),
            state: Some(WAITING_TO_OPEN),
        };
        messages::user_message(ui, &unsent.text, meta);
    }
}

/// Send `text` in the open conversation, about the part of a file
/// attached to it if one is, else from the panel the page shows if it
/// shows one, or keep it until a conversation opens.
pub(crate) fn send(model: &Model, ui_state: &mut UiState, out: &mut Out<'_>, text: String) {
    let file = ui_state.attached.take();
    let attachments = super::attachments::take(model, &mut ui_state.attachments);
    let panel = match &ui_state.page {
        Page::Panel(id) => Some(id.clone()),
        _ => None,
    };
    match &model.conversation.id {
        Some(id) => out.outbox.push(message(
            id,
            Unsent {
                text,
                panel,
                file,
                attachments,
            },
        )),
        None => ui_state.unsent.push(Unsent {
            text,
            panel,
            file,
            attachments,
        }),
    }
}

/// The command that sends `unsent` in the conversation `id`: from its
/// panel, or about its file, or neither, with what it attached.
fn message(id: &ConversationId, unsent: Unsent) -> Command {
    let Unsent {
        text,
        panel,
        file,
        attachments,
    } = unsent;
    match file {
        Some(file) => Command::AskAboutFile {
            conversation: id.clone(),
            text,
            file,
            attachments,
        },
        None => Command::SendMessage {
            conversation: id.clone(),
            text,
            panel,
            attachments,
        },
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
            outbox.push(message(id, unsent));
        }
    }
}
