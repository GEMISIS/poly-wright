//! Drawing one message: Markdown bubbles, question cards, assumption chips
//! and notices. Task cards live in [`super::task_card`].

use eframe::egui::{
    self, Align, FontSelection, Layout, Margin, RichText, TextStyle, Ui, text::LayoutJob,
};
use polywright_audio::Cue;
use polywright_core::conversation::{Answer, Question};
use polywright_core::decision::{Door, Impact};
use polywright_core::{Command, ConversationId, DecisionId};

use super::common::{self, badge, door_badge};
use super::{Out, UiState, ViewId};
use crate::markdown::{self, Block, Span};
use crate::model::conversation::Conversation;
use crate::model::ledger::Ledger;
use crate::theme;
use crate::widgets;

/// How much of the width a bubble may take.
const BUBBLE_SHARE: f32 = 0.82;

/// Who a bubble is from, which decides its side and fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// The user: on the right, in the accent's tint.
    User,
    /// The Project Agent: on the left, softly filled.
    Agent,
}

/// Draw `add` in a chat bubble on `side`, as wide as its contents up to
/// most of the width.
pub(crate) fn bubble(ui: &mut Ui, side: Side, add: &mut dyn FnMut(&mut Ui)) {
    let palette = theme::palette(ui.visuals());
    let (fill, align) = match side {
        Side::User => (palette.accent_muted, Align::Max),
        Side::Agent => (ui.visuals().faint_bg_color, Align::Min),
    };
    let max_width = ui.available_width() * BUBBLE_SHARE;
    ui.with_layout(Layout::top_down(align), |ui| {
        egui::Frame::new()
            .fill(fill)
            .corner_radius(10)
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_max_width(max_width);
                add(ui);
            });
    });
}

/// Draw `text` as Markdown.
pub(crate) fn markdown(ui: &mut Ui, text: &str) {
    for block in markdown::parse(text) {
        match block {
            Block::Paragraph(spans) => spans_label(ui, "", &spans, None),
            Block::Heading(spans) => spans_label(ui, "", &spans, Some(TextStyle::Heading)),
            Block::Bullet(spans) => spans_label(ui, "- ", &spans, None),
            Block::Numbered(number, spans) => {
                spans_label(ui, &format!("{number} "), &spans, None);
            }
            Block::Code(code) => code_block(ui, &code),
        }
    }
}

/// One wrapped line of runs, after `prefix`, in `style` (the body text by
/// default).
fn spans_label(ui: &mut Ui, prefix: &str, spans: &[Span], style: Option<TextStyle>) {
    let mut job = LayoutJob::default();
    let font = FontSelection::Style(style.unwrap_or(TextStyle::Body));
    let base = ui.style().clone();
    let mut append = |text: RichText| text.append_to(&mut job, &base, font.clone(), Align::Center);
    if !prefix.is_empty() {
        append(RichText::new(prefix));
    }
    for span in spans {
        append(match span {
            Span::Text(text) => RichText::new(text),
            Span::Code(code) => RichText::new(code).code(),
            Span::Strong(text) => RichText::new(text).strong(),
        });
    }
    ui.add(egui::Label::new(job).selectable(true));
}

/// A fenced code block: monospace, on the code background, selectable.
fn code_block(ui: &mut Ui, code: &str) {
    egui::Frame::new()
        .fill(ui.visuals().code_bg_color)
        .corner_radius(theme::CORNER_RADIUS)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(code).monospace()).selectable(true));
        });
}

/// What a question card reads and changes.
pub(crate) struct QuestionCard<'a> {
    /// The conversation it is in.
    pub(crate) conversation: &'a Conversation,
    /// Its id there.
    pub(crate) id: &'a ConversationId,
    /// The free-text answers being written.
    pub(crate) ui_state: &'a mut UiState,
}

/// A question: its prompt, how much it matters, and its options with the
/// recommended one marked, or the answer once it has one.
pub(crate) fn question(
    ui: &mut Ui,
    question: &Question,
    card: QuestionCard<'_>,
    out: &mut Out<'_>,
) {
    common::card(ui, &mut |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Question").small().strong());
            if question.door == Door::OneWay {
                door_badge(ui, Door::OneWay);
            }
            if question.impact == Impact::High {
                badge(ui, "High impact", theme::palette(ui.visuals()).text_weak);
            }
            ui.label(
                RichText::new(common::category_label(question.category))
                    .small()
                    .weak(),
            );
        });
        markdown(ui, &question.prompt);
        if let Some(refusal) = card.conversation.answer_refusals.get(&question.id) {
            common::refusal(ui, refusal);
        }
        match card.conversation.answer_to(&question.id) {
            Some((_, false)) => {
                ui.label(RichText::new("Answered").small().weak());
            }
            Some((answer, true)) => {
                let text = card.conversation.answer_text(&question.id, answer);
                ui.label(RichText::new(format!("Sending your answer: {text}")).weak());
            }
            None => options(ui, question, card.id, card.ui_state, out),
        }
    });
}

/// The option buttons and the free-text answer of an open question.
fn options(
    ui: &mut Ui,
    question: &Question,
    conversation: &ConversationId,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        for (index, option) in question.options.iter().enumerate() {
            let mut response = if question.recommended == Some(index) {
                let label = format!("{} (recommended)", option.label);
                widgets::primary_button(ui, out.feedback, &label, Cue::Confirm)
            } else {
                widgets::cue_button(ui, out.feedback, &option.label, Cue::Confirm)
            };
            if !option.description.is_empty() {
                response = response.on_hover_text(&option.description);
            }
            if response.clicked() {
                chosen = Some(Answer::Option(index));
            }
        }
    });
    if question.allow_free_text {
        let draft = ui_state
            .answer_drafts
            .entry(question.id.clone())
            .or_default();
        let hint = "Or answer in your own words";
        widgets::text_input(ui, draft, "Your answer", hint);
        let text = draft.trim().to_string();
        let sent = ui
            .add_enabled_ui(!text.is_empty(), |ui| {
                widgets::cue_button(ui, out.feedback, "Send answer", Cue::Confirm)
            })
            .inner
            .clicked();
        if sent {
            ui_state.answer_drafts.remove(&question.id);
            chosen = Some(Answer::Text(text));
        }
    }
    if let Some(answer) = chosen {
        out.outbox.push(Command::AnswerQuestion {
            conversation: conversation.clone(),
            question: question.id.clone(),
            answer,
        });
    }
}

/// What an assumption chip reads.
pub(crate) struct AssumptionChip<'a> {
    /// The conversation it is in.
    pub(crate) conversation: &'a Conversation,
    /// Its id there.
    pub(crate) id: &'a ConversationId,
    /// The ledger, which says whether it was changed.
    pub(crate) ledger: &'a Ledger,
}

/// An assumption the Project Agent made, with a way to change it.
pub(crate) fn assumption(
    ui: &mut Ui,
    decision: &DecisionId,
    text: &str,
    chip: AssumptionChip<'_>,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let accent = theme::palette(ui.visuals()).accent;
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, accent))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Assumed: {text}"));
                if chip.ledger.is_superseded(decision) {
                    ui.label(RichText::new("(changed)").weak());
                } else if chip.conversation.changing.contains(decision) {
                    ui.label(RichText::new("Change sent").weak());
                } else if !editing(ui_state, decision)
                    && widgets::button(ui, out.feedback, "Change").clicked()
                {
                    ui_state.assumption_edit = Some((decision.clone(), String::new()));
                }
            });
            if let Some(refusal) = chip.conversation.change_refusals.get(decision) {
                common::refusal(ui, refusal);
            }
            let outcome = match ui_state.assumption_edit.as_mut() {
                Some((editing, text)) if editing == decision => correction(ui, text, out),
                _ => None,
            };
            if let Some(sent) = outcome {
                ui_state.assumption_edit = None;
                if let Some(correction) = sent {
                    out.outbox.push(Command::ChangeAssumption {
                        conversation: chip.id.clone(),
                        decision: decision.clone(),
                        correction,
                    });
                }
            }
        });
}

/// Whether the user is writing a correction to `decision`.
fn editing(ui_state: &UiState, decision: &DecisionId) -> bool {
    ui_state
        .assumption_edit
        .as_ref()
        .is_some_and(|(editing, _)| editing == decision)
}

/// The inline correction of an assumption. Returns `None` while it is being
/// written, and once it is done, the correction to send or `None` when it
/// was cancelled.
fn correction(ui: &mut Ui, text: &mut String, out: &mut Out<'_>) -> Option<Option<String>> {
    widgets::text_input(ui, text, "Correction", "What should it be instead?");
    let correction = text.trim().to_string();
    let mut outcome = None;
    ui.horizontal(|ui| {
        let ready = !correction.is_empty();
        let clicked = ui
            .add_enabled_ui(ready, |ui| widgets::button(ui, out.feedback, "Send change"))
            .inner
            .clicked();
        if clicked {
            outcome = Some(Some(correction.clone()));
        }
        if widgets::button(ui, out.feedback, "Cancel").clicked() {
            outcome = Some(None);
        }
    });
    outcome
}

/// A notice from PolyWright in the conversation, such as a turn that hit
/// its step limit or a missing key. One that mentions Settings offers to
/// open them.
pub(crate) fn notice(ui: &mut Ui, text: &str, ui_state: &mut UiState, out: &mut Out<'_>) {
    let warn = theme::palette(ui.visuals()).warn;
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, warn))
        .corner_radius(theme::CORNER_RADIUS)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(warn));
            if text.contains("Settings")
                && widgets::button(ui, out.feedback, "Open Settings").clicked()
            {
                ui_state.view = ViewId::Settings;
            }
        });
}

/// Something PolyWright says in passing, quietly.
pub(crate) fn system(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).italics().weak());
}

/// The line that shows what the Project Agent is thinking: the latest line
/// of its reasoning summary, cut short, or `Thinking...` before there is
/// one.
pub(crate) fn thinking_line(thinking: &str) -> String {
    match thinking
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
    {
        Some(line) => super::top_bar::truncate_end(line, THINKING_CHARS),
        None => "Thinking...".to_string(),
    }
}

/// The most characters of reasoning the thinking line shows.
pub(crate) const THINKING_CHARS: usize = 120;

#[cfg(test)]
mod tests;
